use super::*;
use crate::Source;
use taktvale_action::frontier::{Button, Save};

fn sample() -> Result<Take> {
    Take::load(&Source::Sample)
}
fn job(role: Role, mode: Mode, prefix: Recording) -> Job {
    Job {
        listen: None,
        role,
        mode,
        prefix,
        output: String::new(),
        until: None,
        fast: true,
        expedition: false,
    }
}
fn open_host(take: &Take, seats: u8) -> Result<(Job, Peer, u16)> {
    let cfg = job(
        Role::Host { port: 0, seats },
        Mode::Guide,
        point(take, false)?,
    );
    let host = Host::bind(cfg.prefix.restore()?, 0, seats, true)?;
    let port = host.port()?;
    Ok((cfg, Peer::Host(host), port))
}

#[test]
fn validate_roles_limits_orders_and_resume_boundary() -> Result<()> {
    let take = sample()?;
    let parse = |op, line: &str| {
        Job::parse(
            &take,
            op,
            &line
                .split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>(),
        )
    };
    for (op, line) in [
        ("host", "0 1 test.json"),
        ("host", "0 5 test.json"),
        ("join", "0 2 test.json"),
        ("join", "2 4 test.json"),
        ("host", "4 3 test.json --fast"),
        ("join", "4 1 test.json --guide --fast"),
        ("host", "4 3 test.json --guide --until 901"),
        ("host", "4 3 test.json --guide --until 999999"),
        ("join", "4 1 test.json --guide --guide"),
        ("join", "4 1 test.json --buffered --buffered"),
        ("host", "4 3 test.json --buffered"),
        ("join", "4 0 --guide"),
    ] {
        assert!(parse(op, line).is_err(), "{line}");
    }
    let plan = include_bytes!("../../examples/evade.json");
    assert!(Orders::read(&take, 1, plan).is_err());
    let cfg = parse("host", "0 4 unused.json --guide --until 970 --fast")?;
    assert_eq!(cfg.prefix.local().tick, 901);
    let mut p = Playback::new(&take)?;
    p.seek(&take, 944)?;
    let middle = Take::index(p.trip.save())?;
    assert_eq!(point(&middle, true)?.local().tick, 944);
    assert_eq!(point(&middle, false)?, cfg.prefix);
    assert_eq!(parse("join", "1069 0 unused.json --guide")?.seat(), 0);
    assert!(matches!(
        parse("join", "1069 1 unused.json --buffered --guide")?.role,
        Role::Buffered { slot: 1, .. }
    ));
    Ok(())
}

struct Mirror(Playback);
impl Observer for Mirror {
    fn ready(&mut self, log: &Log) {
        let save = log.save();
        while self.0.boundary() < save.tick {
            self.0.advance(save.at(self.0.boundary()).unwrap()).unwrap();
        }
        assert_eq!(self.0.trip.save(), save);
    }
    fn committed(&mut self, log: &Log, turn: Turn) {
        self.0.advance(turn.commands).unwrap();
        assert_eq!(self.0.boundary(), log.boundary());
        if log.checkpoint() {
            assert_eq!(self.0.stamp(), log.stamp());
        }
    }
}
#[test]
fn four_independent_seats_follow_one_changed_attack_and_agree_on_every_checkpoint() -> Result<()> {
    let take = sample()?;
    let plans = Orders::read(&take, 3, include_bytes!("../../examples/evade.json"))?;
    let save = exercise_party(&take, 3, plans, 73)?;
    assert_eq!(save.at(954).unwrap()[3].button, Button::Light);
    assert_eq!(save.at(1016).unwrap()[3].button, Button::Dodge);
    Ok(())
}

#[test]
fn host_and_three_guests_repeat_a_delayed_gather_from_departure() -> Result<()> {
    let take = Take::expedition(&Source::Sample)?;
    let orders = include_bytes!("../../examples/harvest.json");
    let plan = Orders::read(&take, 0, orders)?;
    let save = exercise_party(&take, 0, plan, 25)?;
    assert_eq!(save.at(136).unwrap()[0].button, Button::Wait);
    assert_eq!(save.at(160).unwrap()[0].button, Button::Use);
    let changed = Take::scan(save, true)?;
    assert_eq!(changed.stage, Stage::Won);
    assert_eq!(changed.marks.at(crate::take::Event::Forge), Some(402));
    assert_eq!(point(&changed, true)?.local().tick, 0);
    let mut before = Playback::new(&changed)?;
    for boundary in [160, 1358] {
        before.seek(&changed, boundary)?;
        let prefix = Take::scan(before.trip.save(), true)?;
        assert_eq!(point(&prefix, true)?, prefix.recording);
        assert_eq!(point(&prefix, false)?.local().tick, 0);
    }
    Ok(())
}

fn exercise_party(take: &Take, slot_with_plan: u8, plans: Orders, expected: u32) -> Result<Save> {
    let (mut cfg, mut host, port) = open_host(take, 4)?;
    cfg.expedition = take.marks.route.is_some();
    thread::scope(|scope| -> Result<Save> {
        let mut workers = Vec::new();
        let mut plans = Some(plans);
        if slot_with_plan == 0 {
            cfg.mode = Mode::Plan(plans.take().unwrap());
        }
        for slot in 1..4 {
            let role = Role::Join { port, slot };
            let mode = if slot == slot_with_plan {
                Mode::Plan(plans.take().unwrap())
            } else {
                Mode::Guide
            };
            let mut guest = job(role, mode, cfg.prefix.clone());
            guest.expedition = cfg.expedition;
            let mut mirror = Mirror(Playback::new(take)?);
            workers.push(scope.spawn(move || -> Result<_> {
                let mut link = Peer::open(guest.prefix.restore()?, guest.role)?;
                let mut record = Record::default();
                guest.play(&mut link, &Cancel::default(), &mut mirror, &mut record)?;
                assert_eq!(mirror.0.trip.save(), link.log().save());
                assert_eq!(
                    record.submitted,
                    if slot == slot_with_plan { expected } else { 0 }
                );
                assert_eq!(link.traffic().receipts, 1);
                Ok(link.log().save())
            }));
        }
        let mut record = Record::default();
        cfg.play(
            &mut host,
            &Cancel::default(),
            &mut Mirror(Playback::new(take)?),
            &mut record,
        )?;
        assert_eq!(record.players, 15);
        assert_eq!(host.traffic().receipts, 3);
        assert_eq!(host.traffic().lost, 0);
        let save = host.log().save();
        assert_eq!(
            record.submitted,
            if slot_with_plan == 0 { expected } else { 0 }
        );
        for t in workers {
            assert_eq!(t.join().unwrap()?, save);
        }
        Ok(save)
    })
}

#[test]
fn interrupt_an_idle_guest_before_the_host_has_all_players() -> Result<()> {
    let take = sample()?;
    let (host_cfg, mut peer, port) = open_host(&take, 3)?;
    let stop = Cancel::default();
    let cfg = job(Role::Join { port, slot: 1 }, Mode::Live, host_cfg.prefix);
    let Peer::Host(host) = &mut peer else {
        unreachable!()
    };
    thread::scope(|scope| -> Result<()> {
        let t = scope.spawn(|| -> Result<_> {
            let mut guest = Peer::open(cfg.prefix.restore()?, cfg.role)?;
            cfg.play(&mut guest, &stop, &mut (), &mut Record::default())?;
            Ok(guest.log().save())
        });
        let start = Instant::now();
        while host.connected() == 0 {
            ensure!(
                start.elapsed() < Duration::from_secs(5),
                "Guest never joined"
            );
            host.poll()?;
            thread::sleep(Duration::from_millis(1));
        }
        thread::sleep(Duration::from_millis(60));
        let requested = Instant::now();
        stop.request();
        assert_eq!(&t.join().unwrap()?, cfg.prefix.local());
        assert!(requested.elapsed() < Duration::from_secs(2));
        Ok(())
    })
}

#[test]
fn reconnect_uses_only_the_missing_suffix_after_an_exact_exit() -> Result<()> {
    let take = sample()?;
    let (mut cfg, mut host, port) = open_host(&take, 2)?;
    let role = Role::Join { port, slot: 1 };
    let prefix = thread::scope(|scope| -> Result<_> {
        let mut guest = job(role, Mode::Guide, cfg.prefix.clone());
        guest.until = Some(933);
        let t = scope.spawn(move || -> Result<_> {
            let mut peer = Peer::open(guest.prefix.restore()?, role)?;
            guest.play(
                &mut peer,
                &Cancel::default(),
                &mut (),
                &mut Record::default(),
            )?;
            Ok(peer.log().save())
        });
        cfg.until = Some(950);
        cfg.play(
            &mut host,
            &Cancel::default(),
            &mut (),
            &mut Record::default(),
        )?;
        t.join().unwrap()
    })?;
    assert_eq!(prefix.tick, 933);
    assert_eq!(host.traffic().fallback[1], 17);
    thread::scope(|scope| -> Result<()> {
        let guest = job(role, Mode::Guide, Recording::Local(prefix));
        let mut view = Mirror(Playback::new(&take)?);
        let t = scope.spawn(move || -> Result<_> {
            let mut peer = Peer::open(guest.prefix.restore()?, role)?;
            guest.play(
                &mut peer,
                &Cancel::default(),
                &mut view,
                &mut Record::default(),
            )?;
            assert_eq!(peer.traffic().catchup, 17);
            Ok(peer.log().save())
        });
        cfg.until = None;
        cfg.play(
            &mut host,
            &Cancel::default(),
            &mut (),
            &mut Record::default(),
        )?;
        assert_eq!(t.join().unwrap()?, host.log().save());
        assert_eq!(host.traffic().joined, 2);
        Ok(())
    })
}
