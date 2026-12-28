use super::*;

fn initial() -> Config {
    Config::initial(12, [10001, 10002, 10003]).unwrap()
}

#[test]
fn strict_majorities_intersect_and_require_distinct_eligible_voters() {
    let mut config = initial();
    for size in MIN..=MAX {
        if size > MIN {
            config
                .edit(&Edit::Add(Site {
                    id: size as u8,
                    port: 10000 + size as u16,
                }))
                .unwrap();
        }
        let mut quorums = vec![];
        for mask in 0_u32..1 << size {
            let ids: Vec<u8> = (1..=size as u8)
                .filter(|id| mask & (1 << (id - 1)) != 0)
                .collect();
            assert_eq!(config.quorum(&ids), ids.len() * 2 > size);
            if config.quorum(&ids) {
                for previous in &quorums {
                    assert_ne!(mask & previous, 0);
                }
                quorums.push(mask);
                let mut invalid = ids.clone();
                invalid[0] = 0;
                assert!(!config.quorum(&invalid));
                invalid[0] = invalid[1];
                assert!(!config.quorum(&invalid));
                invalid[0] = 12;
                invalid.sort_unstable();
                assert!(!config.quorum(&invalid));
            }
        }
    }
}

#[test]
fn a_newer_vote_cannot_mask_a_conflict_in_any_prepare_order() {
    let report = |number, member, entry| Round {
        promised: Some(Ticket {
            number: 3,
            member: 2,
        }),
        accepted: Some(Vote {
            ballot: Ticket { number, member },
            entry,
        }),
    };
    let a = report(1, 1, 7u8);
    let b = report(1, 1, 8);
    let c = report(2, 3, 9);
    let empty = Round {
        promised: a.promised,
        accepted: None,
    };
    let mut four = [a.clone(), b, c.clone(), empty.clone()];
    for _ in 0..4 {
        for _ in 0..3 {
            for _ in 0..2 {
                assert!(Round::highest(four.clone()).is_err());
                four.swap(2, 3);
            }
            four[1..].rotate_left(1);
        }
        four.rotate_left(1);
    }
    assert_eq!(Round::highest([c, a.clone(), empty, a]).unwrap(), Some(9));
}

#[test]
fn retiring_an_identity_is_permanent_and_frees_only_the_route() {
    let mut c = initial();
    let site = Site { id: 4, port: 10004 };
    for edit in [
        Edit::Add(Site { id: 0, ..site }),
        Edit::Add(Site { id: 13, ..site }),
        Edit::Add(Site { id: 2, ..site }),
        Edit::Add(Site {
            port: 10001,
            ..site
        }),
        Edit::Add(Site { port: 0, ..site }),
        Edit::Remove(2),
    ] {
        assert!(c.edit(&edit).is_err());
    }
    assert_eq!(c.epoch, 0);
    c.edit(&Edit::Add(site)).unwrap();
    assert!(!c.quorum(&[1, 2]));
    assert!(c.edit(&Edit::Remove(5)).is_err());
    c.edit(&Edit::Remove(1)).unwrap();
    assert!(c.quorum(&[2, 4]));
    assert!(!c.quorum(&[1, 2]));
    assert!(c.edit(&Edit::Add(Site { id: 1, port: 10001 })).is_err());
    c.edit(&Edit::Add(Site { id: 5, port: 10001 })).unwrap();
    assert_eq!(c.epoch, 3);
}

use super::super::tests::{Scratch, seed};
use crate::publication::faults;
use ledger::{Ledger, initialize};

const PORTS: [u16; 3] = [10001, 10002, 10003];
const FOUR: Site = Site { id: 4, port: 10004 };

fn setup() -> Scratch {
    let dir = Scratch::new();
    let tape = seed();
    for id in 1..=5 {
        initialize(&dir.0.join(id.to_string()), id, "anchor", PORTS, &tape).unwrap();
    }
    dir
}

fn open(dir: &Scratch, id: u8) -> Ledger {
    Ledger::open(
        &dir.0.join(id.to_string()),
        id,
        10000 + u16::from(id),
        5,
        "anchor",
    )
    .unwrap()
}

fn proposal(server: &mut Ledger, edit: Edit) -> Acceptance {
    let entry = server.edit(edit).unwrap();
    let ballot = server.next(None).unwrap();
    server.prepare(entry.parent(), ballot).unwrap();
    let vote = Acceptance { ballot, entry };
    server.accept(vote.clone()).unwrap();
    vote
}

#[test]
fn lost_admission_reply_reopens_under_the_old_quorum_and_recovers_the_original_edit() {
    let dir = setup();
    let mut a = open(&dir, 1);
    let mut b = open(&dir, 2);
    let c = open(&dir, 3);
    let mut d = open(&dir, 4);
    let base = a.cursor();
    let vote = proposal(&mut a, Edit::Add(FOUR));
    b.prepare(&base.head, vote.ballot).unwrap();
    b.accept(vote.clone()).unwrap();
    assert!(d.prepare(&base.head, vote.ballot).is_err());
    assert!(d.accept(vote.clone()).is_err());
    drop((a, b, c));
    let mut b = open(&dir, 2);
    let mut c = open(&dir, 3);
    assert_eq!(b.cursor(), base);
    let ballot = b.next(None).unwrap();
    let reports = [
        c.prepare(&base.head, ballot).unwrap(),
        b.prepare(&base.head, ballot).unwrap(),
    ];
    let entry = Promise::highest(reports).unwrap().unwrap();
    assert_eq!(entry, vote.entry);
    let recovered = Acceptance { ballot, entry };
    b.accept(recovered.clone()).unwrap();
    c.accept(recovered.clone()).unwrap();
    let chosen = Decision {
        vote: recovered,
        witnesses: vec![2, 3],
    };
    let end = b.learn(&base, vec![chosen.clone()]).unwrap();
    let old = Decision {
        vote: vote.clone(),
        witnesses: vec![1, 2],
    };
    assert_eq!(d.learn(&base, vec![old]).unwrap(), end);
    assert!(b.prepare(&base.head, ballot).is_err());
    assert!(d.accept(vote).is_err());
    assert!(!d.state.config.quorum(&[1, 2]));
    let first_promise = d.next(None).unwrap();
    d.prepare(&end.head, first_promise).unwrap();
    assert_eq!(c.learn(&base, vec![chosen]).unwrap(), end);
    drop(d);
    let reopened = open(&dir, 4);
    assert_eq!(reopened.cursor(), end);
    assert_eq!(reopened.promised(), Some(first_promise));
    if let Some(dest) = std::env::var_os("TAKTVALE_CONSENSUS_EVIDENCE") {
        // This fixture has fixed ports and a synthetic enrollment. It
        // carries the admission and the first promise at the new head.
        use std::io::Write;
        let image = std::fs::read(dir.0.join("4/voter.json")).unwrap();
        let target = std::path::PathBuf::from(dest).join("pool-voter.json");
        std::fs::File::create_new(target)
            .unwrap()
            .write_all(&image)
            .unwrap();
    }
}

#[test]
fn rejecting_a_bad_suffix_preserves_the_first_round_and_the_prior_electorate() {
    let dir = setup();
    let mut a = open(&dir, 1);
    let mut b = open(&dir, 2);
    let base = a.cursor();
    let vote = proposal(&mut a, Edit::Add(FOUR));
    b.prepare(&base.head, vote.ballot).unwrap();
    b.accept(vote.clone()).unwrap();
    let first = Decision {
        vote,
        witnesses: vec![1, 2],
    };
    for ids in [vec![1, 1], vec![1, 4], vec![2, 3], vec![1, 2, 4]] {
        let mut bad = first.clone();
        bad.witnesses = ids;
        assert!(b.learn(&base, vec![bad]).is_err());
    }
    let mut conflict = first.clone();
    conflict.vote.entry = a.edit(Edit::Add(Site { id: 5, port: 10005 })).unwrap();
    assert!(b.learn(&base, vec![conflict]).is_err());
    a.learn(&base, vec![first.clone()]).unwrap();
    let mut second = Decision {
        vote: proposal(&mut a, Edit::Remove(2)),
        witnesses: vec![1, 2],
    };
    assert!(b.learn(&base, vec![first.clone(), second.clone()]).is_err());
    assert_eq!(b.status()["accepted"], true);
    assert_eq!(b.state.config.epoch, 0);
    drop(b);
    let mut b = open(&dir, 2);
    assert_eq!(b.cursor(), base);
    assert_eq!(b.status()["accepted"], true);
    second.witnesses.push(3);
    let end = b.learn(&base, vec![first, second]).unwrap();
    assert!(
        b.prepare(
            &end.head,
            Ticket {
                number: 10,
                member: 1
            }
        )
        .is_err()
    );
    assert_eq!(b.status()["role"], "retired");
}

#[test]
fn interrupted_membership_publication_requires_a_clean_reopen() {
    for cut in ["partial", "flushed", "verified", "replaced"] {
        let dir = setup();
        let mut a = open(&dir, 1);
        let base = a.cursor();
        let first = Decision {
            vote: proposal(&mut a, Edit::Add(FOUR)),
            witnesses: vec![1, 2],
        };
        faults::install("voter.json", cut, None);
        assert!(a.learn(&base, vec![first.clone()]).is_err());
        assert!(a.healthy().is_err());
        assert!(
            a.prepare(
                &base.head,
                Ticket {
                    number: 7,
                    member: 3
                }
            )
            .is_err()
        );
        drop(a);
        let mut a = open(&dir, 1);
        let published = cut == "replaced";
        assert_eq!(a.cursor().slots, usize::from(published));
        assert_eq!(a.state.config.site(4).is_some(), published);
        assert_eq!(a.status()["accepted"], !published);
        if !published {
            a.learn(&base, vec![first]).unwrap();
        }
        assert_eq!(a.state.config.epoch, 1);
    }
}

fn node(root: &std::path::Path, id: u8, port: u16) -> Result<network::Node> {
    let folder = root.join(format!("server-{id}"));
    let keys = super::super::transport::PoolKeys::open(&folder)?;
    let state = Ledger::open(
        &folder.join("ledger"),
        id,
        port,
        keys.count(),
        &keys.anchor(),
    )?;
    network::Node::new(keys, port, None, state)
}

// Stop the owner between the durable third acceptance at four voters and
// the first learned removal. Its replacement must consult the old electorate.
#[test]
fn new_voter_recovers_an_unannounced_removal_after_the_owner_dies() -> Result<()> {
    use std::{
        env,
        path::Path,
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };
    const SIGNAL: &str = "TAKTVALE_TEST_POOL_MAJORITY";
    if let Ok(config) = env::var(SIGNAL) {
        let [port, fourth]: [u16; 2] = serde_json::from_str(&config)?;
        let owner = node(Path::new("pool"), 1, port)?;
        let add = owner.lock()?.edit(Edit::Add(Site {
            id: 4,
            port: fourth,
        }))?;
        owner.decide(
            add.parent(),
            Some(add.clone()),
            &mut network::Misses::default(),
        )?;
        let removal = owner.lock()?.edit(Edit::Remove(1))?;
        faults::install("pool", "majority", Some("accepted".into()));
        owner.decide(
            removal.parent(),
            Some(removal.clone()),
            &mut network::Misses::default(),
        )?;
        panic!("expected process stop");
    }
    let dir = Scratch::new();
    let root = dir.0.join("pool");
    let ([p1, p2, p3, p4], [a, b, c, d]) = super::super::tests::reserve();
    create(&root, seed(), 4, [p1, p2, p3])?;
    let second = node(&root, 2, p2)?;
    let third = node(&root, 3, p3)?;
    let joining = node(&root, 4, p4)?;
    second.listen(b, || {
        third.listen(c, || {
            joining.listen(d, || {
                drop(a);
                let name = concat!(
                    module_path!(),
                    "::new_voter_recovers_an_unannounced_removal_after_the_owner_dies"
                );
                let mut child = Command::new(env::current_exe()?)
                    .current_dir(&dir.0)
                    .arg("--exact")
                    .arg(name.split_once("::").unwrap().1)
                    .env(SIGNAL, serde_json::to_string(&[p1, p4])?)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .spawn()?;
                let end = Instant::now() + Duration::from_secs(45);
                while !dir.0.join("accepted").is_file() && Instant::now() < end {
                    if let Some(status) = child.try_wait()? {
                        panic!("coordinator exited before removal {status}");
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                child.kill()?;
                child.wait()?;
                assert!(dir.0.join("accepted").is_file());
                assert_eq!(second.lock()?.status()["accepted"], true);
                assert_eq!(third.lock()?.status()["accepted"], true);
                assert_eq!(joining.lock()?.status()["accepted"], false);
                let prior = joining.lock()?.cursor();
                assert_eq!(prior.slots, 1);
                let recovered = joining
                    .decide(&prior.head, None, &mut network::Misses::default())?
                    .unwrap();
                assert_eq!(recovered.witnesses, vec![2, 3, 4]);
                assert!(matches!(
                    recovered.vote.entry,
                    Item::Configure {
                        edit: Edit::Remove(1),
                        ..
                    }
                ));
                let old = node(&root, 1, p1)?;
                assert_eq!(old.lock()?.cursor(), prior);
                let final_cursor = old.sync(second.me)?;
                assert_eq!(old.lock()?.status()["role"], "retired");
                for voter in [&second, &third, &joining] {
                    assert_eq!(voter.lock()?.cursor(), final_cursor);
                    assert_eq!(voter.lock()?.status()["owner"], 2);
                    assert_eq!(voter.lock()?.status()["boundary"], 0);
                }
                Ok(())
            })
        })
    })
}

#[test]
fn restarting_requires_the_right_key_set_identity_route_and_canonical_image() {
    let dir = setup();
    let path = dir.0.join("1");
    let first = open(&dir, 1);
    assert!(Ledger::open(&path, 1, 10001, 5, "anchor").is_err());
    drop(first);
    assert!(Ledger::open(&path, 2, 10002, 5, "anchor").is_err());
    assert!(Ledger::open(&path, 1, 10001, 5, "different").is_err());
    assert!(Ledger::open(&path, 1, 10002, 5, "anchor").is_err());
    let file = path.join("voter.json");
    let mut bytes = std::fs::read(&file).unwrap();
    bytes.push(b'\n');
    std::fs::write(&file, bytes).unwrap();
    assert!(Ledger::open(&path, 1, 10001, 5, "anchor").is_err());
}
