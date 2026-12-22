use super::*;
use crate::Source;
use taktvale_action::frontier::Button;

fn sample() -> Result<Take> {
    Take::load(&Source::Sample)
}
fn job(role: Role, mode: Mode, prefix: Save) -> Job {
    Job {
        role,
        mode,
        prefix,
        output: String::new(),
        until: None,
        fast: true,
    }
}
fn open_host(take: &Take, seats: u8) -> Result<(Job, Peer, u16)> {
    let cfg = job(
        Role::Host { port: 0, seats },
        Mode::Guide,
        point(take, false)?,
    );
    let host = Host::bind(Log::restore(&cfg.prefix)?, 0, seats, true)?;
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
        ("join", "4 0 --guide"),
    ] {
        assert!(parse(op, line).is_err(), "{line}");
    }
    let plan = include_bytes!("../../examples/evade.json");
    assert!(Orders::read(&take, 1, plan).is_err());
    let cfg = parse("host", "0 4 unused.json --guide --until 970 --fast")?;
    assert_eq!(cfg.prefix.tick, 901);
    let mut p = Playback::new(&take)?;
    p.seek(&take, 944)?;
    let middle = Take::index(p.trip.save())?;
    assert_eq!(point(&middle, true)?.tick, 944);
    assert_eq!(point(&middle, false)?, cfg.prefix);
    assert_eq!(parse("join", "1069 0 unused.json --guide")?.seat(), 0);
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
            assert_eq!(
                taktvale_action::frontier::crew::stamp(self.0.trip.game()),
                log.stamp()
            );
        }
    }
}
#[test]
fn four_independent_seats_follow_one_changed_attack_and_agree_on_every_checkpoint() -> Result<()> {
    let take = sample()?;
    let (cfg, mut host, port) = open_host(&take, 4)?;
    let plans = Orders::read(&take, 3, include_bytes!("../../examples/evade.json"))?;
    thread::scope(|scope| -> Result<()> {
        let mut workers = Vec::new();
        let mut plans = Some(plans);
        for slot in 1..4 {
            let role = Role::Join { port, slot };
            let mode = if slot == 3 {
                Mode::Plan(plans.take().unwrap())
            } else {
                Mode::Guide
            };
            let guest = job(role, mode, cfg.prefix.clone());
            let mut mirror = Mirror(Playback::new(&take)?);
            workers.push(scope.spawn(move || -> Result<_> {
                let mut link = Peer::open(Log::restore(&guest.prefix)?, guest.role)?;
                let mut record = Record::default();
                guest.play(&mut link, &Cancel::default(), &mut mirror, &mut record)?;
                assert_eq!(mirror.0.trip.save(), link.log().save());
                assert_eq!(record.submitted, if slot == 3 { 73 } else { 0 });
                assert_eq!(link.traffic().receipts, 1);
                Ok(link.log().save())
            }));
        }
        let mut record = Record::default();
        cfg.play(
            &mut host,
            &Cancel::default(),
            &mut Mirror(Playback::new(&take)?),
            &mut record,
        )?;
        assert_eq!(record.players, 15);
        assert_eq!(host.traffic().receipts, 3);
        assert_eq!(host.traffic().lost, 0);
        let save = host.log().save();
        assert_eq!(save.at(954).unwrap()[3].button, Button::Light);
        assert_eq!(save.at(1016).unwrap()[3].button, Button::Dodge);
        for t in workers {
            assert_eq!(t.join().unwrap()?, save);
        }
        Ok(())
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
            let mut guest = Peer::open(Log::restore(&cfg.prefix)?, cfg.role)?;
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
        assert_eq!(t.join().unwrap()?, cfg.prefix);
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
            let mut peer = Peer::open(Log::restore(&guest.prefix)?, role)?;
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
        let guest = job(role, Mode::Guide, prefix);
        let mut view = Mirror(Playback::new(&take)?);
        let t = scope.spawn(move || -> Result<_> {
            let mut peer = Peer::open(Log::restore(&guest.prefix)?, role)?;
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
