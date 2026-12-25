use super::super::{Answer, Poll, Source};
use super::*;
use crate::frontier::world::handoff::quorum::{
    change_voter_trust, create_voter_trust, provision_distribution, provision_players,
    renew_identity, tests::Scratch, transport::Transport,
};
use crate::publication::faults;
use std::{fs, num::NonZeroU32, path::PathBuf};

struct Lab {
    scratch: Scratch,
    source: PathBuf,
    keys: PathBuf,
    mirror: PathBuf,
    bundle: PathBuf,
    cluster: String,
    feed: Feed,
}

impl Lab {
    fn new() -> Result<Self> {
        Self::enroll(false)
    }
    fn enroll(managed: bool) -> Result<Self> {
        let scratch = Scratch::new();
        let keys = scratch.0.join("private");
        let cluster = "a".repeat(64);
        provision_players(&keys, &cluster)?;
        let source = scratch.0.join("source");
        create_voter_trust(&source, &cluster, &keys.join("a"))?;
        let bundle = scratch.0.join("bundle");
        let publisher = if managed {
            super::super::provision_managed_distribution(&bundle, &source, 2)?;
            "publisher-1"
        } else {
            provision_distribution(&bundle, &source, 2)?;
            "publisher"
        };
        let feed = tls::distribution::Publisher::open(&bundle.join(publisher))?.feed;
        let mirror = bundle.join("mirror-1");
        Ok(Self {
            scratch,
            source,
            keys,
            mirror,
            bundle,
            cluster,
            feed,
        })
    }

    fn subscriber(&self) -> Result<Mirror> {
        Mirror::open(&self.mirror, &self.feed, 1)
    }
    fn policy(&self) -> Result<Manifest> {
        super::super::read_source(&self.source.join(FILE))
    }
    fn game(&self, host: usize) -> Result<Transport> {
        Transport::configured(
            &self.keys.join("a"),
            &self.cluster,
            Some(Member::A),
            Some(&self.bundle.join(format!("mirror-{host}"))),
        )
    }
    fn install(&self, member: &str, revision: u32, slot: u32) -> Result<()> {
        let root = self.keys.join(member);
        let mut report =
            renew_identity(&root.join(slot.to_string()), &self.cluster, member, &root)?;
        report["op"] = serde_json::json!("renew");
        report["ok"] = true.into();
        let file = self.scratch.0.join("report");
        fs::write(&file, serde_json::to_vec(&report)?)?;
        change_voter_trust(
            &self.source,
            revision,
            member,
            Some((NonZeroU32::new(slot).unwrap(), &file)),
        )?;
        Ok(())
    }
}

#[test]
fn evidence_is_bound_to_a_host_and_policy_and_expires_without_changing_the_snapshot() -> Result<()>
{
    let lab = Lab::new()?;
    let mut receiver = lab.subscriber()?;
    let lease = lab.mirror.join(LEASE);
    let path = lab.mirror.join(FILE);
    let original = fs::read(&path)?;
    assert!(lab.game(1).is_err());
    let clock = now()?;
    assert!(!recent(clock, clock - 1));
    assert!(recent(clock, clock + MAX_AGE_MS - 1));
    assert!(!recent(clock, clock + MAX_AGE_MS));
    assert!(receiver.apply(None, clock - MAX_AGE_MS).is_err());
    receiver.apply(None, now()?)?;
    let game = lab.game(1)?;
    let ok = || game.trust_status().unwrap()["loaded"] == true;
    assert!(ok());
    let valid = fs::read(&lease)?;
    fs::write(lab.bundle.join("mirror-2").join(LEASE), &valid)?;
    assert!(lab.game(2).is_err());
    let (mut proof, _): (Confirmation, String) = serde_json::from_slice(&valid)?;
    for stamp in [now()? - MAX_AGE_MS, now()? + 60_000] {
        proof.observed_ms = stamp;
        fs::write(&lease, proof.encode()?)?;
        assert!(!ok());
        assert!(lab.game(1).is_err());
    }
    fs::write(&lease, b"invalid")?;
    assert!(!ok());
    fs::remove_file(&lease)?;
    assert!(!ok());
    fs::write(&lease, &valid)?;
    assert!(ok());
    assert_eq!(fs::read(&path)?, original);
    change_voter_trust(&lab.source, 0, "b", None)?;
    receiver.apply(Some(lab.policy()?), now()?)?;
    assert!(!ok());
    lab.game(1)?;
    fs::write(&lease, &valid)?;
    assert!(lab.game(1).is_err());
    Ok(())
}

#[test]
fn live_confirmation_survives_a_restart_and_is_repaired_only_after_a_poll() -> Result<()> {
    let lab = Lab::new()?;
    let lease = lab.mirror.join(LEASE);
    let mut receiver = lab.subscriber()?;
    receiver.apply(None, now()?)?;
    assert!(receiver.fresh());
    drop(receiver);
    let mut receiver = lab.subscriber()?;
    assert!(receiver.fresh());
    let game = lab.game(1)?;
    for damage in [Some(b"bad receipt".as_slice()), None] {
        if let Some(bytes) = damage {
            fs::write(&lease, bytes)?;
        } else {
            fs::remove_file(&lease)?;
        }
        assert!(!receiver.fresh());
        assert_eq!(game.trust_status().unwrap()["loaded"], false);
        receiver.apply(None, now()?)?;
        assert!(receiver.fresh());
        assert_eq!(game.trust_status().unwrap()["loaded"], true);
    }
    receiver.invalidate()?;
    assert!(!receiver.fresh());
    assert_eq!(game.trust_status().unwrap()["loaded"], false);
    Ok(())
}

#[test]
fn a_managed_gap_invalidates_an_old_connection_even_at_the_same_revision() -> Result<()> {
    use super::super::Epoch;
    let lab = Lab::enroll(true)?;
    let mut receiver = lab.subscriber()?;
    let file = lab.mirror.join(FILE);
    let first = now()? - MAX_AGE_MS / 2;
    receiver.apply(None, first)?;
    let game = lab.game(1)?;
    let prior = Epoch::read(file.clone())?;
    receiver.apply(None, now()?)?;
    assert!(prior.current()?);
    receiver.invalidate()?;
    assert!(prior.current().is_err());
    receiver.apply(None, now()?)?;
    assert!(!prior.current()?);
    assert!(game.can_probe());
    assert!(Epoch::read(file)?.current()?);
    Ok(())
}

#[test]
fn a_small_real_advance_near_expiry_does_not_force_a_new_session() -> Result<()> {
    let lab = Lab::enroll(true)?;
    let mut receiver = lab.subscriber()?;
    let first = now()? - 11_000;
    receiver.apply(None, first)?;
    let next = first + 2_000;
    receiver.apply(None, next)?;
    receiver.apply(None, first)?;
    let latest = receiver.confirmed().unwrap();
    assert_eq!(latest.observed_ms, next);
    assert_eq!(latest.continuous_from_ms, Some(first));
    Ok(())
}

#[test]
fn missed_updates_must_account_for_installations_and_withdrawals() -> Result<()> {
    let lab = Lab::new()?;
    let original = lab.policy()?;
    let mut skewed = original.clone();
    skewed.revision = 1;
    assert!(original.check_next(&skewed).is_err());
    change_voter_trust(&lab.source, 0, "a", None)?;
    let withdrawn = lab.policy()?;
    lab.install("a", 1, 1)?;
    let installed = lab.policy()?;
    original.check_next(&installed)?;
    change_voter_trust(&lab.source, 2, "a", None)?;
    let again = lab.policy()?;
    withdrawn.check_next(&again)?;
    original.check_next(&again)?;
    let mut bad = again.clone();
    bad.revision = 1;
    assert!(original.check_next(&bad).is_err());
    bad.revision = u32::MAX;
    assert!(withdrawn.check_next(&bad).is_err());
    bad.revision = 3;
    bad.members[2] = Authority::Revoked;
    assert!(original.check_next(&bad).is_ok());
    bad.revision = 2;
    assert!(original.check_next(&bad).is_err());
    Ok(())
}

#[test]
fn bootstrap_identity_and_administrative_boundaries_are_distinct() -> Result<()> {
    use tls::distribution::{Client, Publisher};
    let lab = Lab::new()?;
    for n in [0, tls::distribution::HOSTS + 1] {
        assert!(provision_distribution(&lab.scratch.0.join("bad"), &lab.source, n).is_err());
    }
    assert!(Publisher::open(&lab.bundle.join("host-1")).is_err());
    assert!(Client::open(&lab.bundle.join("publisher")).is_err());
    assert!(Publisher::open(&lab.keys.join("a")).is_err());
    assert!(Client::open(&lab.keys.join("steward")).is_err());
    assert!(Transport::configured(&lab.bundle.join("host-1"), &lab.cluster, None, None).is_err());
    assert!(Mirror::open(&lab.mirror, &lab.feed, 2).is_err());
    assert!(Mirror::open(&lab.source, &lab.feed, 1).is_err());
    assert!(Source::open(&lab.mirror, &lab.feed).is_err());
    assert!(change_voter_trust(&lab.mirror, 0, "c", None).is_err());
    let another = lab.scratch.0.join("other");
    provision_distribution(&another, &lab.source, 1)?;
    let foreign = Publisher::open(&another.join("publisher"))?;
    assert!(Mirror::open(&lab.mirror, &foreign.feed, 1).is_err());
    let _held = lab.subscriber()?;
    assert!(lab.subscriber().is_err());
    let other_keys = lab.scratch.0.join("other-keys");
    provision_players(&other_keys, &lab.cluster)?;
    let other_trust = lab.scratch.0.join("other-trust");
    create_voter_trust(&other_trust, &lab.cluster, &other_keys.join("a"))?;
    assert!(Source::open(&other_trust, &lab.feed).is_err());
    Ok(())
}

#[test]
fn the_last_enrolled_host_can_open_its_own_bounded_feed() -> Result<()> {
    use tls::distribution::{Caller, Client, HOSTS, Publisher};
    let lab = Lab::new()?;
    let all = lab.scratch.0.join("full");
    provision_distribution(&all, &lab.source, HOSTS)?;
    let publisher = Publisher::open(&all.join("publisher"))?;
    let last = Client::open(&all.join(format!("host-{HOSTS}")))?;
    assert_eq!(last.caller, Caller::Host(HOSTS));
    assert_eq!(publisher.feed.id(), last.feed.id());
    let local = Mirror::open(&all.join(format!("mirror-{HOSTS}")), &last.feed, HOSTS)?;
    assert!(!local.fresh());
    Ok(())
}

#[test]
fn restoring_identical_source_bytes_cannot_restore_old_host_reports() -> Result<()> {
    let lab = Lab::new()?;
    let mut publisher = Source::open(&lab.source, &lab.feed)?;
    let file = lab.source.join(FILE);
    let original = fs::read(&file)?;
    let at = publisher.position.clone();
    let poll = |confirmed| Poll {
        feed: lab.feed.id(),
        at: at.clone(),
        confirmed,
    };
    let reports = |source: &mut Source| source.status(&lab.feed, 1)["reported_current"].clone();

    publisher.serve(1, poll(true))?;
    assert_eq!(reports(&mut publisher), serde_json::json!([1]));
    fs::write(&file, b"incomplete")?;
    assert!(publisher.serve(1, poll(true)).is_err());
    fs::write(&file, &original)?;
    assert_eq!(reports(&mut publisher), serde_json::json!([]));
    publisher.serve(1, poll(false))?;
    assert_eq!(reports(&mut publisher), serde_json::json!([]));
    publisher.serve(1, poll(true))?;
    assert_eq!(reports(&mut publisher), serde_json::json!([1]));

    fs::write(&file, b"incomplete")?;
    assert_eq!(reports(&mut publisher), serde_json::json!([]));
    fs::write(&file, original)?;
    assert_eq!(reports(&mut publisher), serde_json::json!([]));
    Ok(())
}

#[test]
fn a_fresh_connection_cannot_roll_back_or_branch_the_last_published_revision() -> Result<()> {
    let lab = Lab::new()?;
    let mut publisher = Source::open(&lab.source, &lab.feed)?;
    let mut receiver = lab.subscriber()?;
    let original = lab.policy()?;
    change_voter_trust(&lab.source, 0, "b", None)?;
    let first = lab.policy()?;
    publisher.refresh()?;
    receiver.apply(Some(first.clone()), now()?)?;
    let position = receiver.position.clone();
    for bad in [original.clone(), first.clone(), {
        let mut branch = original.clone();
        branch.members[2] = Authority::Revoked;
        branch.revision = 1;
        branch
    }] {
        assert!(receiver.apply(Some(bad), now()?).is_err());
        assert_eq!(receiver.position, position);
    }
    let file = lab.source.join(FILE);
    fs::write(&file, original.encode()?)?;
    assert!(publisher.refresh().is_err());
    drop(receiver);
    let receiver = lab.subscriber()?;
    assert_eq!(receiver.position, position);
    let mut restarted = Source::open(&lab.source, &lab.feed)?;
    let poll = || Poll {
        feed: lab.feed.id(),
        at: position.clone(),
        confirmed: false,
    };
    assert!(matches!(restarted.serve(1, poll())?, Answer::Refused));
    change_voter_trust(&lab.source, 0, "c", None)?;
    assert!(matches!(restarted.serve(1, poll())?, Answer::Refused));
    assert!(publisher.refresh().is_err());
    fs::write(&file, first.encode()?)?;
    assert!(matches!(publisher.serve(1, poll())?, Answer::Current(_)));
    Ok(())
}

#[test]
fn skipping_revisions_preserves_retired_keys_and_the_voter_anchor() -> Result<()> {
    let lab = Lab::new()?;
    let mut receiver = lab.subscriber()?;
    lab.install("b", 0, 1)?;
    let first = lab.policy()?;
    receiver.apply(Some(first.clone()), now()?)?;
    change_voter_trust(&lab.source, 1, "b", None)?;
    let second = lab.policy()?;
    receiver.apply(Some(second.clone()), now()?)?;
    lab.install("b", 2, 2)?;
    change_voter_trust(&lab.source, 3, "c", None)?;
    let fourth = lab.policy()?;
    let mut bad = second;
    bad.revision = 3;
    bad.members[1] = first.members[1].clone();
    assert!(receiver.apply(Some(bad.clone()), now()?).is_err());
    bad.members[1] = Authority::Original;
    assert!(receiver.apply(Some(bad), now()?).is_err());
    for cause in 0..4 {
        let mut bad = fourth.clone();
        match cause {
            0 => bad.anchor = "d".repeat(64),
            1 => bad.cluster = "c".repeat(64),
            2 => bad.used.clear(),
            _ => bad.members.swap(1, 2),
        }
        assert!(receiver.apply(Some(bad), now()?).is_err());
    }
    receiver.apply(Some(fourth.clone()), now()?)?;
    assert_eq!(receiver.position, fourth.position()?);
    assert_eq!(
        lab.game(1)?.trust_status().unwrap()["digest"],
        fourth.position()?.digest
    );
    Ok(())
}

#[test]
fn interrupted_publication_never_authorizes_an_unconfirmed_new_policy() -> Result<()> {
    for (file, stage) in [
        (FILE, "partial"),
        (FILE, "verified"),
        (FILE, "replaced"),
        (LEASE, "partial"),
        (LEASE, "verified"),
    ] {
        let lab = Lab::new()?;
        let mut receiver = lab.subscriber()?;
        receiver.apply(None, now()?)?;
        change_voter_trust(&lab.source, 0, "c", None)?;
        let update = lab.policy()?;
        faults::install(file, stage, None);
        assert!(receiver.apply(Some(update.clone()), now()?).is_err());
        if file == LEASE || stage == "replaced" {
            assert!(lab.game(1).is_err());
        } else {
            assert_eq!(lab.game(1)?.trust_status().unwrap()["revision"], 0);
        }
        if stage == "replaced" {
            assert_eq!(receiver.position.revision, 1);
            receiver.apply(None, now()?)?;
            lab.game(1)?;
        }
        drop(receiver);
        let mut repaired = lab.subscriber()?;
        let next = (repaired.position.revision == 0).then_some(update);
        repaired.apply(next, now()?)?;
        assert_eq!(lab.game(1)?.trust_status().unwrap()["revision"], 1);
    }
    Ok(())
}
