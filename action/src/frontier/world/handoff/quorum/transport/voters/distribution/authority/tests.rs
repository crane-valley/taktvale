use super::super::provision_managed_distribution;
use super::*;
use crate::{
    frontier::world::handoff::quorum::{create_voter_trust, provision_players, tests::Scratch},
    publication::faults,
};
use std::path::PathBuf;

pub(super) struct Setup {
    _scratch: Scratch,
    pub(super) root: PathBuf,
    pub(super) feed: Feed,
}

impl Setup {
    pub(super) fn new() -> Result<Self> {
        let scratch = Scratch::new();
        let cluster = "a".repeat(64);
        let voters = scratch.0.join("voters");
        let source = scratch.0.join("source");
        let keys = scratch.0.join("keys");
        provision_players(&voters, &cluster)?;
        create_voter_trust(&source, &cluster, &voters.join("a"))?;
        provision_managed_distribution(&keys, &source, 1)?;
        let root = keys.join("management");
        let feed = Publisher::open(&root.join("manager-1"))?.feed;
        Ok(Self {
            _scratch: scratch,
            root,
            feed,
        })
    }
    pub(super) fn open(&self, number: usize) -> Result<Store> {
        Store::open(
            &self.root.join(format!("state-{number}")),
            &self.feed,
            number,
        )
    }
}

pub(super) fn revoke(parent: &Position, name: &str) -> Result<Change> {
    Ok(Change {
        parent: parent.clone(),
        edit: Edit::read(Member::parse(name)?, None)?,
    })
}

#[test]
fn promises_and_votes_survive_restart_and_only_one_history_advances() -> Result<()> {
    let setup = Setup::new()?;
    let mut first = setup.open(1)?;
    assert!(setup.open(1).is_err());
    let head = first.read()?.head.clone();
    let at = head.at()?;
    let a = revoke(&at, "a")?;
    let b = revoke(&at, "b")?;
    let ballot = Ballot {
        round: 7,
        manager: 2,
    };
    let vote = Vote::fresh(ballot, b.clone());
    assert!(first.accept(vote.clone()).is_err());
    assert!(
        first
            .prepare(
                &at,
                Ballot {
                    round: 0,
                    manager: 2
                }
            )
            .is_err()
    );
    assert!(first.prepare(&at, ballot)?.is_none());
    drop(first);
    assert!(Store::open(&setup.root.join("state-1"), &setup.feed, 2).is_err());
    let mut first = setup.open(1)?;
    assert!(first.prepare(&at, ballot).is_err());
    first.accept(vote.clone())?;
    drop(first);
    let mut first = setup.open(1)?;
    first.accept(vote.clone())?;
    assert!(first.accept(Vote::fresh(ballot, a.clone())).is_err());
    let higher = Ballot {
        round: 8,
        manager: 1,
    };
    assert!(first.prepare(&at, higher)? == Some(vote.clone()));
    assert!(first.accept(vote).is_err());
    assert!(first.read()?.head.at()? == at);
    let next = head.advance(&b)?;
    assert!(next.advance(&a).is_err());
    assert!(next.advance(&revoke(&next.at()?, "b")?).is_err());
    first.learn(next.clone(), &setup.feed)?;
    drop(first);
    let mut first = setup.open(1)?;
    assert!(first.read()?.promise.is_none());
    assert!(first.read()?.accepted.is_none());
    assert!(first.prepare(&at, higher).is_err());
    assert!(first.learn(head.clone(), &setup.feed).is_err());
    assert!(first.learn(head.advance(&a)?, &setup.feed).is_err());
    let latest = next.advance(&revoke(&next.at()?, "a")?)?;
    let mut third = setup.open(3)?;
    third.learn(latest.clone(), &setup.feed)?;
    let stored = &third.read()?.head;
    assert!(stored.recorded(&b) == Some(next.at()?));
    assert!(stored.recorded(&a).is_none());
    assert!(stored.at()? == latest.at()?);
    Ok(())
}

#[test]
fn uncertain_publication_requires_a_reopen_at_every_phase() -> Result<()> {
    for op in 0..3 {
        for stage in ["partial", "flushed", "verified", "replaced"] {
            let setup = Setup::new()?;
            let mut store = setup.open(2)?;
            let at = store.read()?.head.at()?;
            let ballot = Ballot {
                round: 1,
                manager: 1,
            };
            let vote = Vote::fresh(ballot, revoke(&at, "a")?);
            let next = store.read()?.head.advance(&vote.change)?;
            if op >= 1 {
                store.prepare(&at, ballot)?;
            }
            if op >= 2 {
                store.accept(vote.clone())?;
            }
            faults::install("manager.json", stage, None);
            assert!(match op {
                0 => store.prepare(&at, ballot).is_err(),
                1 => store.accept(vote.clone()).is_err(),
                _ => store.learn(next.clone(), &setup.feed).is_err(),
            });
            assert!(store.read().is_err());
            drop(store);
            let reopened = setup.open(2)?;
            let state = reopened.read()?;
            let reached = op + usize::from(stage == "replaced");
            assert_eq!(state.promise.is_some(), matches!(reached, 1 | 2));
            assert_eq!(state.accepted.is_some(), reached == 2);
            assert_eq!(state.head.policy.revision, u32::from(reached == 3));
        }
    }
    Ok(())
}
