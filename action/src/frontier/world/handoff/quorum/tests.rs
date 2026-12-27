use super::{
    network::Network,
    replica::{Chosen, Replica, Vote},
    *,
};
use crate::{
    frontier::{Journal, Mission, SAMPLE},
    publication::faults,
    space3::{METRE, Position, WorldAnchor, WorldTick},
};
use serde_json::{Value, json};
use std::{
    env, fs, io,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

mod ports;
#[cfg(feature = "region-tls")]
mod region_tls;

const GROUP: &str = "fa564ee7e282445aa46fa7fc010e74ef";
const EAST: Change = Change::Step([14, 14, 4, 4]);

pub(super) struct Scratch(pub(super) PathBuf);

impl Scratch {
    pub(super) fn new() -> Self {
        static RUN: AtomicUsize = AtomicUsize::new(0);
        let dir = env::temp_dir().join(format!(
            "taktvale-vote-{}-{}",
            std::process::id(),
            RUN.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn create(&self, member: Member) -> Replica {
        Replica::bootstrap(&self.0.join(format!("{member:?}")), member, GROUP, seed()).unwrap()
    }

    fn reopen(&self, member: Member) -> Replica {
        Replica::open(&self.0.join(format!("{member:?}")), member, GROUP).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

pub(super) fn seed() -> WorldSave {
    let mut mission = Mission::read(SAMPLE.as_bytes()).unwrap();
    mission.spawn[0] = [3, 14];
    mission.spawn[1] = [3, 15];
    WorldJournal::new(
        Journal::new(mission).unwrap(),
        WorldAnchor::new(Position::new([3 * METRE - 1, 0, 0]).unwrap()),
        WorldTick(1_u64 << 54),
    )
    .unwrap()
    .save()
    .unwrap()
}

fn east(a: &Replica) -> Entry {
    a.active
        .run(&mut seed().verify().unwrap(), Member::A, EAST, Member::B)
        .unwrap()
        .0
}

#[test]
fn voting_images_are_exclusive_bound_to_one_identity_and_checked_on_restart() {
    let dir = Scratch::new();
    let a = dir.create(Member::A);
    let root = dir.0.join("A");
    assert!(Replica::open(&root, Member::A, GROUP).is_err());
    assert!(Network::new(Member::A, [1, 1, 2], a).is_err());
    assert!(Replica::open(&root, Member::B, GROUP).is_err());
    assert!(Replica::open(&root, Member::A, "other").is_err());
    assert!(Replica::bootstrap(&root, Member::A, GROUP, seed()).is_err());
    fs::write(root.join("voter.json"), b"[]").unwrap();
    assert!(Replica::open(&root, Member::A, GROUP).is_err());
    assert!(Replica::open(&dir.0.join("missing"), Member::A, GROUP).is_err());
}

#[test]
fn persisted_votes_reject_delayed_ballots_invalid_tips_and_truncated_history() {
    let dir = Scratch::new();
    let mut a = dir.create(Member::A);
    let mut b = dir.create(Member::B);
    let mut c = dir.create(Member::C);
    let entry = east(&a);
    let (ballot, _) = a.start(&entry.parent).unwrap();
    b.prepare(&entry.parent, ballot).unwrap();
    let mut vote = Vote { ballot, entry };
    let head = vote.entry.parent.clone();
    let mut forged = vote.clone();
    forged.entry.tip = head.clone();
    assert!(b.accept(&forged).is_err());
    forged = vote.clone();
    forged.entry.owner = Member::A;
    assert!(b.accept(&forged).is_err());
    b.accept(&vote).unwrap();
    drop(b);
    let mut b = dir.reopen(Member::B);
    b.accept(&vote).unwrap();
    assert!(b.accept(&forged).is_err());
    let (higher, own) = c.start(&head).unwrap();
    assert!(higher > ballot);
    let other = b.prepare(&head, higher).unwrap();
    assert_eq!(own.select(other).unwrap().unwrap(), vote.entry);
    drop(b);
    let mut b = dir.reopen(Member::B);
    assert_eq!(b.prepare(&head, ballot).unwrap().promised, Some(higher));
    assert!(b.accept(&vote).is_err());
    vote.ballot = higher;
    b.accept(&vote).unwrap();
    c.accept(&vote).unwrap();
    let mut decision = Chosen {
        vote,
        witness: Member::C,
    };
    assert!(c.learn(&[decision.clone()]).is_err());
    decision.witness = Member::B;
    let batch = std::slice::from_ref(&decision);
    c.learn(batch).unwrap();
    let before = a.status();
    assert!(a.learn(&[decision.clone(), decision.clone()]).is_err());
    assert_eq!(a.status(), before);
    a.learn(batch).unwrap();
    assert_eq!(a.active.head, c.active.head);
    assert!(a.suffix(1, &head).is_err());
    let current = a.active.head.clone();
    let (new_ballot, _) = a.start(&current).unwrap();
    assert!(a.learn(batch).is_err());
    assert_eq!(
        a.prepare(&current, new_ballot).unwrap().promised,
        Some(new_ballot)
    );
    drop(a);
    assert_eq!(dir.reopen(Member::A).active.head, current);
}

#[test]
fn ambiguous_publication_stops_voting_until_reload() {
    for cut in ["partial", "flushed", "verified", "replaced"] {
        let dir = Scratch::new();
        let mut a = dir.create(Member::A);
        let head = a.active.head.clone();
        faults::install("voter.json", cut, None);
        assert!(a.start(&head).is_err());
        assert!(a.healthy().is_err());
        assert!(a.start(&head).is_err());
        drop(a);
        let mut a = dir.reopen(Member::A);
        let (ballot, _) = a.start(&head).unwrap();
        assert_eq!(
            serde_json::to_value(ballot).unwrap()["number"],
            if cut == "replaced" { 2 } else { 1 }
        );

        let vote = Vote {
            ballot,
            entry: east(&a),
        };
        faults::install("voter.json", cut, None);
        assert!(a.accept(&vote).is_err());
        assert!(a.healthy().is_err());
        drop(a);
        let mut a = dir.reopen(Member::A);
        assert_eq!(a.status()["accepted"], cut == "replaced");
        assert_eq!(a.active.tape, seed());
        a.accept(&vote).unwrap();
        faults::install("voter.json", cut, None);
        assert!(
            a.learn(&[Chosen {
                vote,
                witness: Member::B
            }])
            .is_err()
        );
        assert!(a.healthy().is_err());
        drop(a);
        let a = dir.reopen(Member::A);
        assert_eq!(a.len(), usize::from(cut == "replaced"));
        assert_eq!(a.status()["accepted"], cut != "replaced");
    }
}

const PORTS: &str = "TAKTVALE_TEST_REGION_MAJORITY";

// The child runs the real peer listener and votes, then parks after both
// accepts are durable but before any learned prefix or success response.
#[test]
fn lost_coordinator_after_quorum() {
    if let Ok(config) = env::var(PORTS) {
        let (ports, head): ([u16; 3], String) = serde_json::from_str(&config).unwrap();
        faults::install("region-quorum", "majority", Some(PathBuf::from("accepted")));
        let command = json!({"op":"propose","head":head,"change":EAST}).to_string();
        serve(
            Path::new("A"),
            "a",
            GROUP,
            ports,
            command.as_bytes(),
            io::sink(),
        )
        .unwrap();
        panic!("expected majority before learning");
    }
    interrupted_round(false);
}

#[test]
fn unattended_successor_preserves_a_chosen_crossing_after_process_loss() {
    interrupted_round(true);
}

pub(super) fn reserve<const N: usize>() -> ([u16; N], [TcpListener; N]) {
    let sockets = std::array::from_fn(|_| ports::listener());
    let ports = sockets.each_ref().map(|s| s.local_addr().unwrap().port());
    (ports, sockets)
}

fn interrupted_round(automatic: bool) {
    let dir = Scratch::new();
    let a = dir.create(Member::A);
    let expected = east(&a);
    let head = a.active.head.clone();
    drop(a);
    let (ports, [a_in, b_in, c_in]) = reserve();
    let b = Network::new(Member::B, ports, dir.create(Member::B)).unwrap();
    let c = Network::new(Member::C, ports, dir.create(Member::C)).unwrap();
    b.listen(b_in, || {
        c.listen(c_in, || {
            // Only the child needs to bind its own address.
            drop(a_in);
            let test = concat!(module_path!(), "::lost_coordinator_after_quorum");
            let mut child = Command::new(env::current_exe()?)
                .current_dir(&dir.0)
                .arg("--exact")
                .arg(test.split_once("::").unwrap().1)
                .env(PORTS, serde_json::to_string(&(ports, &head))?)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .spawn()?;
            let end = Instant::now() + Duration::from_secs(20);
            while !dir.0.join("accepted").is_file() && Instant::now() < end {
                if let Some(status) = child.try_wait()? {
                    panic!("coordinator exited early {status}");
                }
                thread::sleep(Duration::from_millis(10));
            }
            child.kill()?;
            child.wait()?;
            assert!(dir.0.join("accepted").is_file());
            assert_eq!(b.local()?.status()["accepted"], true);
            assert_eq!(b.local()?.len(), 0);
            assert_eq!(c.local()?.len(), 0);
            if automatic {
                return Ok(());
            }
            let recovered = c.propose(&head, Change::Claim)?;
            assert_eq!(recovered["applied"], false);
            assert_eq!(recovered["outcome"], "recovered");
            assert_eq!(recovered["head"], expected.head());
            assert_eq!(b.local()?.active.owner, Member::B);
            let a = Network::new(Member::A, ports, dir.reopen(Member::A))?;
            assert_eq!(a.local()?.len(), 0);
            assert_eq!(a.local()?.status()["accepted"], true);
            // The caller retries directly on the restarted source. Discovery
            // of the decision during prepare must also return its receipt.
            let listener = TcpListener::bind(crate::party::address(ports[0]))?;
            a.listen(listener, || {
                let retry = a.propose(&head, EAST)?;
                assert_eq!(retry["outcome"], "duplicate");
                assert_eq!(retry["head"], recovered["head"]);
                Ok(())
            })?;
            assert_eq!(a.local()?.active.tape, c.local()?.active.tape);
            assert_eq!(a.local()?.active.tape.digest(), expected.tip);
            Ok(())
        })
    })
    .unwrap();
    if automatic {
        drop((b, c));
        let ([a, b, c], [a_in, b_in, c_in]) = restart(&dir);
        b.listen(b_in, || {
            c.listen(c_in, || {
                // The aborted source already won this slot. B must adopt the
                // crossing itself, with no extra claim or duplicate game tick.
                await_head(&b, &expected)?;
                await_head(&c, &expected)?;
                a.listen(a_in, || {
                    await_head(&a, &expected)?;
                    let receipt = a.propose(&head, EAST)?;
                    assert_eq!(receipt["outcome"], "duplicate");
                    assert_eq!(receipt["head"], expected.head());
                    Ok(())
                })
            })
        })
        .unwrap();
    }
}

fn restart(dir: &Scratch) -> ([Network; 3], [TcpListener; 3]) {
    let (ports, listeners) = reserve();
    let nodes = [Member::A, Member::B, Member::C].map(|member| {
        let mut node = Network::new(member, ports, dir.reopen(member)).unwrap();
        node.watch = Some(Default::default());
        node
    });
    (nodes, listeners)
}

fn await_slots(node: &Network, slots: usize) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(20);
    while node.local()?.len() < slots {
        assert!(Instant::now() < deadline, "missing choice on {:?}", node.me);
        thread::sleep(Duration::from_millis(30));
    }
    assert_eq!(node.local()?.len(), slots);
    Ok(())
}

fn await_head(node: &Network, expected: &Entry) -> Result<()> {
    await_slots(node, 1)?;
    let replica = node.local()?;
    assert!(!replica.pending());
    assert_eq!(replica.active.head, expected.head());
    assert_eq!(replica.active.tape.digest(), expected.tip);
    Ok(())
}

fn pending_step(dir: &Scratch) -> Entry {
    let mut a = dir.create(Member::A);
    let mut b = dir.create(Member::B);
    dir.create(Member::C);
    let parent = a.active.head.clone();
    let (ballot, _) = a.start(&parent).unwrap();
    b.prepare(&parent, ballot).unwrap();
    let entry = a
        .nominate(&parent, Change::Step([4; 4]), Member::B)
        .unwrap();
    let vote = Vote { ballot, entry };
    b.accept(&vote).unwrap();
    a.accept(&vote).unwrap();
    vote.entry
}

#[test]
fn an_interrupted_step_precedes_the_claim_when_the_owner_stays_down() {
    let dir = Scratch::new();
    let input = pending_step(&dir);
    let ([a, b, c], [a_in, b_in, c_in]) = restart(&dir);
    b.listen(b_in, || {
        c.listen(c_in, || {
            let check = |node: &Network| -> Result<()> {
                await_slots(node, 2)?;
                let replica = node.local()?;
                let log = replica.suffix(0, &input.parent)?;
                assert_eq!(log[0].vote.entry, input);
                let claim = &log[1].vote.entry;
                assert_eq!(claim.parent, input.head());
                assert_eq!(claim.change, Change::Claim);
                assert_eq!(claim.owner, Member::B);
                assert_eq!(claim.tip, input.tip);
                assert_eq!(claim.writer, input.writer);
                assert_eq!(replica.active.tape.digest(), input.tip);
                Ok(())
            };
            check(&b)?;
            check(&c)?;
            a.listen(a_in, || {
                check(&a)?;
                let retry = a.propose(&input.parent, input.change.clone())?;
                assert_eq!(retry["outcome"], "duplicate");
                assert_eq!(retry["head"], input.head());
                assert_ne!(retry["head"], a.local()?.active.head);
                Ok(())
            })
        })
    })
    .unwrap();
}

#[test]
fn a_restarted_owner_finishes_pending_input_without_a_takeover_or_retry() {
    let dir = Scratch::new();
    let expected = pending_step(&dir);
    let ([a, b, c], [a_in, b_in, c_in]) = restart(&dir);
    a.listen(a_in, || {
        b.listen(b_in, || {
            c.listen(c_in, || {
                for node in [&a, &b, &c] {
                    await_head(node, &expected)?;
                    assert_eq!(node.local()?.active.owner, Member::A);
                }
                Ok(())
            })
        })
    })
    .unwrap();
}

#[test]
fn interrupted_rejoin_resumes_at_a_verified_page_and_never_rewinds() -> Result<()> {
    use network::PAGE;
    let dir = Scratch::new();
    let [mut a, mut b, c] = [Member::A, Member::B, Member::C].map(|m| dir.create(m));
    let cluster = a.cluster.clone();
    let (mut active, mut journal) = Active::seed(&cluster, &seed())?;
    let (ballot, _) = a.start(&cluster)?;
    let mut history = Vec::new();
    for i in 0..(2 * PAGE + 7) {
        let (actor, change) = match i {
            0 => (Member::B, Change::Claim),
            PAGE => (Member::A, Change::Claim),
            _ => (active.owner, Change::Step([4; 4])),
        };
        let (entry, next) = active.run(&mut journal, actor, change, actor.peers()[0])?;
        history.push(Chosen {
            vote: Vote { ballot, entry },
            witness: Member::B,
        });
        active = next;
    }
    a.learn(&history)?;
    b.learn(&history)?;
    let (ports, [a_in, b_in, spare]) = reserve();
    drop(spare);
    let mut c = Network::new(Member::C, ports, c)?;
    c.watch = Some(Default::default());
    let target = history.len();
    let sources = [(target, Member::A), (target, Member::B)];
    Network::new(Member::B, ports, b)?.listen(b_in, || -> Result<()> {
        assert!(c.catch_up(sources)?);
        let r = c.local()?;
        assert_eq!(r.len(), PAGE);
        assert_eq!(r.active.head, history[PAGE - 1].vote.entry.head());
        let status = c.snapshot(&r)?;
        assert_eq!(status["rejoin"]["state"], "catching_up");
        assert_eq!(status["rejoin"]["remaining"], target - PAGE);
        Ok(())
    })?;
    assert!(c.catch_up(sources).is_err());
    drop(c);

    let mut partial = dir.reopen(Member::C);
    let restored = partial.status();
    let mut bad = history[PAGE..2 * PAGE].to_vec();
    bad.last_mut().unwrap().vote.entry.tip = cluster;
    assert!(partial.learn(&bad).is_err());
    assert_eq!(partial.status(), restored);
    let mut c = Network::new(Member::C, ports, partial)?;
    c.watch = Some(Default::default());
    let a = Network::new(Member::A, ports, a)?;
    a.listen(a_in, || -> Result<()> {
        assert!(c.pull_page(Member::A, Some(target + 1)).is_err());
        assert_eq!(c.local()?.len(), PAGE);
        assert!(c.catch_up(sources)?);
        assert_eq!(c.local()?.len(), 2 * PAGE);
        // A manual fetch can also stop at an earlier observed target.
        assert_eq!(c.pull_page(Member::A, Some(target - 1))?, None);
        assert_eq!(c.local()?.len(), target - 1);
        c.pull(Member::A)?;
        assert!(!c.catch_up(sources)?);
        let r = c.local()?;
        assert_eq!(r.active.head, active.head);
        assert_eq!(r.active.tape, journal.save().map_err(invalid)?);
        assert_eq!(c.snapshot(&r)?["rejoin"]["remaining"], 0);
        Ok(())
    })?;
    drop(c);
    assert_eq!(dir.reopen(Member::C).active.head, active.head);
    Ok(())
}

#[test]
fn a_direct_controller_cannot_export_after_the_owner_loses_its_witness() -> Result<()> {
    use std::net::TcpStream;
    let dir = Scratch::new();
    let ([a, b, c, client], [a_in, b_in, spare, requests]) = reserve();
    drop(spare);
    let ports = [a, b, c];
    let owner = Network::new(Member::A, ports, dir.create(Member::A))?;
    let witness = Network::new(Member::B, ports, dir.create(Member::B))?;
    let root = owner.local()?.cluster.clone();
    let frame = json!({"version":1, "member":"a", "cluster":root, "build":env!("ACTION_SOURCE"),
        "body":{"Execute":{"at":root, "request":{"op":"export"}}}});
    let read = || -> Result<Value> {
        let tcp = TcpStream::connect(crate::party::address(client))?;
        let end = Instant::now() + Duration::from_secs(3);
        let mut wire = transport::Transport::Loopback.connect(tcp, Member::A, end)?;
        wire.request(&frame, 8192, end)?;
        wire.read(1 << 20)
    };
    owner.listen(a_in, || {
        owner.listen_at(requests, Network::client_request, || {
            witness.listen(b_in, || -> Result<()> {
                assert_eq!(read()?["body"]["Done"]["world_save"], json!(seed()));
                Ok(())
            })?;
            assert_eq!(read()?["body"], "Retry");
            Ok(())
        })
    })
}

#[test]
fn rejoin_tries_the_other_verified_source_after_a_successful_probe() {
    let dir = Scratch::new();
    let (ports, [a_in, b_in, c_in]) = reserve();
    let [a, b, c] =
        [Member::A, Member::B, Member::C].map(|m| Network::new(m, ports, dir.create(m)).unwrap());
    let parent = a.local().unwrap().active.head.clone();
    drop(c_in);
    a.listen(a_in, || {
        b.listen(b_in, || {
            a.propose(&parent, EAST)?;
            assert!(c.probe(Member::A).is_some() && c.probe(Member::B).is_some());
            Ok(())
        })?;
        assert_eq!(c.local()?.len(), 0);
        // B wins the tie between equal heights but vanished before fetch.
        let sources = [(1, Member::A), (1, Member::B)];
        assert!(c.catch_up(sources)?);
        assert_eq!(c.local()?.active.head, a.local()?.active.head);
        assert_eq!(c.local()?.active.tape, a.local()?.active.tape);
        assert!(!c.catch_up(sources)?);
        assert!(c.catch_up([(1, Member::A), (2, Member::B)]).is_err());
        assert_eq!(c.local()?.len(), 1);
        Ok(())
    })
    .unwrap();
}
