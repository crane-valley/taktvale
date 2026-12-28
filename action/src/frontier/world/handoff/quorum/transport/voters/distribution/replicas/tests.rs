use super::super::{Answer, Origin, agreement, provision_redundant_distribution};
use super::*;
use crate::{
    frontier::world::handoff::quorum::{
        change_voter_trust, create_voter_trust, provision_players,
        tests::Scratch,
        transport::tls::distribution::{HOSTS, Publisher},
    },
    publication::faults,
};
use std::{fs, path::PathBuf};

struct Setup {
    _scratch: Scratch,
    source: PathBuf,
    keys: PathBuf,
    feed: Feed,
}

impl Setup {
    fn new(hosts: usize) -> Result<Self> {
        let scratch = Scratch::new();
        let cluster = "c".repeat(64);
        let voters = scratch.0.join("voters");
        let source = scratch.0.join("source");
        let keys = scratch.0.join("keys");
        provision_players(&voters, &cluster)?;
        create_voter_trust(&source, &cluster, &voters.join("a"))?;
        provision_redundant_distribution(&keys, &source, hosts)?;
        let feed = Publisher::open(&keys.join("publisher-1"))?.feed;
        Ok(Self {
            _scratch: scratch,
            source,
            keys,
            feed,
        })
    }

    fn open(&self, number: usize) -> Result<Source> {
        let dir = self.keys.join(format!("replica-{number}"));
        let (store, trust) = Replica::open(&dir, &self.feed, number)?;
        Source::new(Origin::Replica(store), trust, &self.feed)
    }

    fn snapshot(&self) -> Result<Update> {
        let local = Source::open(&self.source, &self.feed)?;
        Ok(Update {
            feed: self.feed.id(),
            at: local.position,
            snapshot: Some(String::from_utf8(local.trust.encode()?).unwrap()),
        })
    }
}

#[test]
fn only_matching_answers_from_distinct_slots_in_one_poll_count() {
    let reply = |n| match n {
        0 => None,
        1 => Some(Answer::Refused),
        2 | 3 => Some(Answer::Snapshot(format!("v{n}"))),
        4 | 5 => Some(Answer::Current(Position {
            revision: 7,
            digest: format!("d{n}"),
        })),
        _ => unreachable!(),
    };
    for sample in 0..216 {
        let codes = [sample / 36, sample / 6 % 6, sample % 6];
        let majority = (1..6).find(|k| codes.iter().filter(|v| *v == k).count() >= 2);
        for preferred in [None, Some(1), Some(2), Some(3)] {
            let actual = agreement(codes.map(reply), preferred);
            let Some(wanted) = majority else {
                assert!(actual.is_none());
                continue;
            };
            let (answer, confirmed, selected) = actual.unwrap();
            assert_eq!(Some(answer), reply(wanted));
            let ids: Vec<_> = (1..=3).filter(|i| codes[i - 1] == wanted).collect();
            assert_eq!(confirmed, ids);
            assert_eq!(
                selected,
                preferred.filter(|p| ids.contains(p)).unwrap_or(ids[0])
            );
        }
    }
}

#[test]
fn only_the_enrolled_keys_and_their_own_stores_can_be_used() -> Result<()> {
    let lab = Setup::new(HOSTS)?;
    for n in 1..=3 {
        let dir = lab.keys.join(format!("publisher-{n}"));
        let p = Publisher::open(&dir)?;
        assert_eq!(p.number, n);
        assert_eq!(p.feed.id(), lab.feed.id());
        assert!(Client::open(&dir).is_err());
        let path = lab.keys.join(format!("replica-{n}"));
        assert!(Replica::open(&path, &lab.feed, n % 3 + 1).is_err());
        assert!(change_voter_trust(&path, 0, "a", None).is_err());
    }
    for n in 1..=2 {
        let dir = lab.keys.join(format!("forwarder-{n}"));
        assert_eq!(Client::open(&dir)?.caller, Caller::Forwarder(n));
        assert!(Publisher::open(&dir).is_err());
    }
    let host = Client::open(&lab.keys.join(format!("host-{HOSTS}")))?;
    assert_eq!(host.caller, Caller::Host(HOSTS));
    let _one = lab.open(1)?;
    assert!(lab.open(1).is_err());
    let other = Setup::new(1)?;
    assert!(Replica::open(&lab.keys.join("replica-2"), &other.feed, 2).is_err());
    Ok(())
}

#[test]
fn a_receipt_requires_the_exact_feed_position_and_monotone_snapshot() -> Result<()> {
    let lab = Setup::new(1)?;
    let mut first = lab.open(1)?;
    let original = lab.snapshot()?;
    let mut local = Source::open(&lab.source, &lab.feed)?;
    assert!(local.store_update(lab.snapshot()?).is_err());
    change_voter_trust(&lab.source, 0, "b", None)?;
    for cause in 0..4 {
        let mut bad = lab.snapshot()?;
        match cause {
            0 => bad.feed = "d".repeat(64),
            1 => bad.at.digest = "e".repeat(64),
            2 => bad.snapshot = None,
            _ => bad.snapshot = Some("incomplete".into()),
        }
        assert!(first.store_update(bad).is_err());
        assert_eq!(first.position, original.at);
    }
    let new = lab.snapshot()?.at;
    assert!(matches!(first.store_update(lab.snapshot()?)?,Receipt::Stored(at) if at==new));
    let mut unchanged = lab.snapshot()?;
    unchanged.snapshot = None;
    assert!(matches!(first.store_update(unchanged)?,Receipt::Stored(at) if at==new));
    let path = lab.keys.join("replica-1").join(RECORD);
    let data = fs::read(&path)?;
    fs::write(&path, b"incomplete")?;
    assert!(first.refresh().is_err());
    assert!(first.store_update(lab.snapshot()?).is_err());
    drop(first);
    assert!(lab.open(1).is_err());
    fs::write(&path, data)?;
    let mut restart = lab.open(1)?;
    assert_eq!(restart.position, new);
    assert!(restart.store_update(original).is_err());
    assert_eq!(restart.position, new);
    Ok(())
}

#[test]
fn two_different_withdrawals_at_the_same_revision_cannot_replace_one_another() -> Result<()> {
    let lab = Setup::new(1)?;
    let mut publisher = lab.open(2)?;
    let path = lab.source.join(super::super::FILE);
    let before = fs::read(&path)?;
    change_voter_trust(&lab.source, 0, "a", None)?;
    let first = lab.snapshot()?;
    let accepted = first.at.clone();
    publisher.store_update(first)?;
    fs::write(&path, before)?;
    change_voter_trust(&lab.source, 0, "b", None)?;
    let conflicting = lab.snapshot()?;
    assert_eq!(conflicting.at.revision, accepted.revision);
    assert_ne!(conflicting.at.digest, accepted.digest);
    assert!(publisher.store_update(conflicting).is_err());
    assert_eq!(publisher.position, accepted);
    drop(publisher);
    assert_eq!(lab.open(2)?.position, accepted);
    Ok(())
}

#[test]
fn an_interrupted_replica_write_is_never_acknowledged() -> Result<()> {
    for stage in ["partial", "flushed", "verified", "replaced"] {
        let lab = Setup::new(1)?;
        let mut node = lab.open(2)?;
        change_voter_trust(&lab.source, 0, "b", None)?;
        let wanted = lab.snapshot()?;
        faults::install(RECORD, stage, None);
        assert!(node.store_update(wanted).is_err());
        assert!(node.refresh().is_err());
        assert!(node.store_update(lab.snapshot()?).is_err());
        drop(node);
        let mut restart = lab.open(2)?;
        assert_eq!(restart.position.revision, u32::from(stage == "replaced"));
        assert!(
            matches!(restart.store_update(lab.snapshot()?)?,Receipt::Stored(at) if at==lab.snapshot()?.at)
        );
        drop(restart);
        assert_eq!(lab.open(2)?.position, lab.snapshot()?.at);
    }
    Ok(())
}
