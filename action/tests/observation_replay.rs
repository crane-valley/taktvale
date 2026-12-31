use sha2::{Digest, Sha256};
use std::io;
use taktvale_expedition::{frontier, observe::SCOPE as EMBERFORD};
use taktvale_host::{
    invalid,
    replication::{
        Channel, MAX_BYTES, Publisher, Receiver, Scene, Scope, Subscription, Update, View,
    },
};
use taktvale_settlement::{
    Camp, History, Plan,
    observe::{SCOPE as ALDER, Snapshot},
};

struct Link {
    subscription: Subscription,
    tx: Publisher,
    rx: Receiver,
}

impl Link {
    fn new(scope: &'static Scope, seat: u8, id: u64, budget: usize) -> Self {
        let subscription = Subscription::new(scope, seat, budget).unwrap();
        let ch = Channel::new(subscription, id).unwrap();
        Self {
            subscription,
            tx: Publisher::new(ch),
            rx: Receiver::new(ch),
        }
    }

    fn compare(&self, target: &View) {
        let displayed = self.rx.view().unwrap();
        assert_eq!(displayed.phase, target.phase);
        assert_eq!(displayed.actors, target.actors);
    }
}

struct Trial {
    scope: &'static Scope,
    peers: [Link; 2],
    impaired: Link,
    hash: Sha256,
    polls: usize,
    full: usize,
    changed: usize,
    wire: usize,
    images: usize,
    patches: usize,
}

impl Trial {
    fn new(scope: &'static Scope) -> Self {
        Self {
            scope,
            peers: [
                Link::new(scope, 1, 1, MAX_BYTES),
                Link::new(scope, 4, 2, MAX_BYTES),
            ],
            impaired: Link::new(scope, 3, 3, 160),
            hash: Sha256::new(),
            polls: 0,
            full: 0,
            changed: 0,
            wire: 0,
            images: 0,
            patches: 0,
        }
    }

    fn sample(&mut self, source: &dyn Scene) -> io::Result<()> {
        for peer in &mut self.peers {
            let target = peer.subscription.project(source)?;
            self.polls += 1;
            if let Some(packet) = peer.tx.publish(source)? {
                self.wire += packet.len();
                self.hash.update((packet.len() as u16).to_le_bytes());
                self.hash.update(&packet);
                let Update::Applied { baseline, .. } = peer.rx.receive(&packet)? else {
                    panic!()
                };
                if baseline == 0 {
                    self.images += 1;
                } else {
                    self.patches += 1;
                }
                assert_eq!(peer.rx.view(), Some(&target));
                let full = peer.rx.full_bytes();
                self.changed += full;
                assert!(packet.len() <= full && full <= MAX_BYTES);
                assert!(baseline == 0 || packet.len() < full);
                peer.tx.acknowledge(&peer.rx.acknowledgement())?;
            }
            peer.compare(&target);
            self.full += peer.rx.full_bytes();
        }
        let n = self.polls / self.peers.len();
        let peer = &mut self.impaired;
        if n.is_multiple_of(37) {
            *peer = Link::new(self.scope, 3, 3 + n as u64 / 37, 160);
        }
        if n.is_multiple_of(29) {
            peer.rx.request_full();
            peer.tx.acknowledge(&peer.rx.acknowledgement())?;
        }
        let target = peer.subscription.project(source)?;
        if let Some(packet) = peer.tx.publish(source)? {
            if n.is_multiple_of(5) {
                return Ok(());
            }
            assert!(matches!(peer.rx.receive(&packet)?, Update::Applied { .. }));
            assert_eq!(peer.rx.receive(&packet)?, Update::Stale);
            if !n.is_multiple_of(3) {
                peer.tx.acknowledge(&peer.rx.acknowledgement())?;
            }
        }
        peer.compare(&target);
        Ok(())
    }

    fn finish(mut self, source: &dyn Scene, expected: &str) -> io::Result<()> {
        let peer = &mut self.impaired;
        peer.rx.request_full();
        peer.tx.acknowledge(&peer.rx.acknowledgement())?;
        let packet = peer.tx.publish(source)?.unwrap();
        assert!(matches!(
            peer.rx.receive(&packet)?,
            Update::Applied { baseline: 0, .. }
        ));
        assert_eq!(peer.rx.view(), Some(&peer.subscription.project(source)?));
        assert!(self.patches > 0 && self.wire < self.changed && self.changed <= self.full);
        let digest = format!("{:x}", self.hash.finalize());
        assert_eq!(digest, expected);
        println!(
            "wire={} polls={} full={} changed_full={} masked={} images={} patches={} sha256={digest}",
            self.scope.wire,
            self.polls,
            self.full,
            self.changed,
            self.wire,
            self.images,
            self.patches,
        );
        Ok(())
    }
}

#[test]
fn emberford_original_commands_remain_exact_through_encounter_and_return() -> io::Result<()> {
    let save = frontier::Save::read(include_bytes!(
        "../expedition/tests/published/emberford.json"
    ))
    .map_err(invalid)?;
    let mut log = frontier::Journal::new(save.mission.clone()).map_err(invalid)?;
    let mut trial = Trial::new(&EMBERFORD);
    trial.sample(log.game())?;
    for tick in 0..save.tick {
        log.step(save.at(tick).map_err(invalid)?).map_err(invalid)?;
        if (tick + 1).is_multiple_of(3) || tick + 1 == save.tick {
            trial.sample(log.game())?;
        }
    }
    assert_eq!(save.tick, 3518);
    assert!(trial.images >= 6);
    trial.finish(
        log.game(),
        "110b73393c21e23f7b10aff6fbd364366b9b3844011f057c86124160d2bcfafd",
    )?;
    assert_eq!(log.save(), save);
    Ok(())
}

fn shot(camp: &Camp, cursor: u64) -> Snapshot<'_> {
    Snapshot { camp, cursor }
}

#[test]
fn a_feed_refuses_the_other_game() -> io::Result<()> {
    let expedition = frontier::Journal::new(
        frontier::Mission::read(frontier::SAMPLE.as_bytes()).map_err(invalid)?,
    )
    .map_err(invalid)?;
    let camp = Camp::new(
        Plan::read(taktvale_settlement::SAMPLE.as_bytes())
            .map_err(invalid)?
            .map,
    )
    .map_err(invalid)?;
    let camp = shot(&camp, 0);
    assert_ne!(EMBERFORD.wire, ALDER.wire);
    for (own, other, scope) in [
        (
            expedition.game() as &dyn Scene,
            &camp as &dyn Scene,
            &EMBERFORD,
        ),
        (&camp, expedition.game(), &ALDER),
    ] {
        let mut link = Link::new(scope, 1, 1, MAX_BYTES);
        assert!(link.subscription.project(other).is_err());
        assert!(link.tx.publish(other).is_err());
        assert!(link.tx.publish(own)?.is_some());
    }
    let ember = Link::new(&EMBERFORD, 1, 1, MAX_BYTES)
        .tx
        .publish(expedition.game())?;
    let mut reader = Link::new(&ALDER, 1, 1, MAX_BYTES).rx;
    assert!(reader.receive(&ember.unwrap()).is_err());
    Ok(())
}

#[test]
fn alder_filtered_observations_preserve_every_order_and_receipt() -> io::Result<()> {
    let plan = Plan::read(include_bytes!(
        "../settlement/tests/published/hearthstead.json"
    ))
    .map_err(invalid)?;
    let mut game = Camp::new(plan.map).map_err(invalid)?;
    let mut trial = Trial::new(&ALDER);
    trial.sample(&shot(&game, 0))?;
    let mut history = History::new(&game);
    for (i, &input) in plan.inputs.iter().enumerate() {
        let reply = game.apply(input);
        history.record(&game, input, &reply).map_err(invalid)?;
        trial.sample(&shot(&game, i as u64 + 1))?;
    }
    assert_eq!(plan.inputs.len(), 83);
    trial.finish(
        &shot(&game, 83),
        "c7a324cf1bad2636db503b14a635b947eeadef25f80d1e59b40f9c678a6da796",
    )?;
    assert_eq!(
        game.digest(),
        "15b7654a4174e4e32731cca0bdca1297163ed44fede35705f327b4365b2c969d"
    );
    assert_eq!(
        history.digest(),
        "9b84d74edb7041d34cc73f5c54224f9f2918f2f5d50060242f6a8688b0d61986"
    );
    Ok(())
}
