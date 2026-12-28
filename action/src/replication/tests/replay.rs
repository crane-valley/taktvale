//! Compare identical projected samples with full delivery and perturb a
//! separate observer while replaying the original command and receipt lanes.
use super::*;
use sha2::{Digest, Sha256};

struct Link {
    tx: Publisher,
    rx: Receiver,
}

impl Link {
    fn new(game: Game, seat: u8, id: u64, budget: usize) -> Self {
        let ch = Channel::new(Subscription::new(game, seat, budget).unwrap(), id).unwrap();
        Self {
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
    fn new(game: Game) -> Self {
        Self {
            peers: [
                Link::new(game, 1, 1, MAX_BYTES),
                Link::new(game, 4, 2, MAX_BYTES),
            ],
            impaired: Link::new(game, 3, 3, 160),
            hash: Sha256::new(),
            polls: 0,
            full: 0,
            changed: 0,
            wire: 0,
            images: 0,
            patches: 0,
        }
    }

    fn sample(&mut self, source: Source<'_>) -> io::Result<()> {
        for peer in &mut self.peers {
            let ch = peer.tx.channel;
            let target = ch.subscription.project(source)?;
            let full = wire::HEADER + wire::ROW * target.actors.len();
            self.full += full;
            self.polls += 1;
            if let Some(packet) = peer.tx.publish(source)? {
                self.changed += full;
                self.wire += packet.len();
                assert!(packet.len() <= full && full <= MAX_BYTES);
                self.hash.update((packet.len() as u16).to_le_bytes());
                self.hash.update(&packet);
                let Update::Applied { baseline, .. } = peer.rx.receive(&packet)? else {
                    panic!()
                };
                if baseline == 0 {
                    self.images += 1;
                } else {
                    self.patches += 1;
                    assert!(packet.len() < full);
                }
                assert_eq!(peer.rx.view(), Some(&target));
                peer.tx.acknowledge(&peer.rx.acknowledgement())?;
            }
            peer.compare(&target);
        }
        let n = self.polls / self.peers.len();
        let peer = &mut self.impaired;
        let ch = peer.tx.channel;
        if n.is_multiple_of(37) {
            *peer = Link::new(ch.subscription.game, 3, ch.id + 1, 160);
        }
        if n.is_multiple_of(29) {
            peer.rx.request_full();
            peer.tx.acknowledge(&peer.rx.acknowledgement())?;
        }
        let target = ch.subscription.project(source)?;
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

    fn finish(mut self, source: Source<'_>) -> io::Result<()> {
        let peer = &mut self.impaired;
        peer.rx.request_full();
        peer.tx.acknowledge(&peer.rx.acknowledgement())?;
        let packet = peer.tx.publish(source)?.unwrap();
        assert!(matches!(
            peer.rx.receive(&packet)?,
            Update::Applied { baseline: 0, .. }
        ));
        assert_eq!(
            peer.rx.view(),
            Some(&peer.tx.channel.subscription.project(source)?)
        );
        assert!(self.patches > 0 && self.wire < self.changed && self.changed <= self.full);
        let digest = format!("{:x}", self.hash.finalize());
        let expected = match peer.tx.channel.subscription.game {
            Game::Emberford => "110b73393c21e23f7b10aff6fbd364366b9b3844011f057c86124160d2bcfafd",
            Game::Alder => "c7a324cf1bad2636db503b14a635b947eeadef25f80d1e59b40f9c678a6da796",
        };
        assert_eq!(digest, expected);
        println!(
            "{:?} polls={} full={} changed_full={} masked={} images={} patches={} sha256={digest}",
            peer.tx.channel.subscription.game,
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
        "../../../tests/frame_schema/published/emberford.json"
    ))
    .map_err(invalid)?;
    let mut log = frontier::Journal::new(save.mission.clone()).map_err(invalid)?;
    let mut trial = Trial::new(Game::Emberford);
    trial.sample(Source::Emberford(log.game()))?;
    for tick in 0..save.tick {
        log.step(save.at(tick).map_err(invalid)?).map_err(invalid)?;
        if (tick + 1).is_multiple_of(3) || tick + 1 == save.tick {
            trial.sample(Source::Emberford(log.game()))?;
        }
    }
    assert_eq!(save.tick, 3518);
    assert!(trial.images >= 6);
    trial.finish(Source::Emberford(log.game()))?;
    assert_eq!(log.save(), save);
    Ok(())
}

#[test]
fn alder_filtered_observations_preserve_every_order_and_receipt() -> io::Result<()> {
    let plan = Plan::read(include_bytes!(
        "../../../tests/frame_schema/published/hearthstead.json"
    ))
    .map_err(invalid)?;
    let mut game = Camp::new(plan.map).map_err(invalid)?;
    let mut trial = Trial::new(Game::Alder);
    trial.sample(Source::Alder(&game, 0))?;
    let mut history = camp::History::new(&game);
    for (i, &input) in plan.inputs.iter().enumerate() {
        let reply = game.apply(input);
        history.record(&game, input, &reply).map_err(invalid)?;
        trial.sample(Source::Alder(&game, i as u64 + 1))?;
    }
    assert_eq!(plan.inputs.len(), 83);
    trial.finish(Source::Alder(&game, 83))?;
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
