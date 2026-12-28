use super::super::tests::{Setup, revoke};
use super::*;

fn record(setup: &Setup, n: usize, ballot: Ballot, change: &Change) -> Result<()> {
    let mut store = setup.open(n)?;
    store.prepare(&change.parent, ballot)?;
    store.accept(Vote::fresh(ballot, change.clone()))
}

// Serve only the second manager. The first can call it, but the reverse
// connection is unavailable. Calls to the lost third manager are dropped.
fn one_way<T>(setup: &Setup, run: impl FnOnce(&Manager, &Manager) -> Result<T>) -> Result<T> {
    let dead = TcpListener::bind(address(0))?;
    let peer = TcpListener::bind(address(0))?;
    let slot = peer.local_addr()?.port();
    let down = dead.local_addr()?.port();
    let open = |number: usize| -> Result<Manager> {
        let path = setup.root.join(format!("manager-{number}"));
        Ok(Manager {
            server: Publisher::open(&path)?,
            client: Client::open(&path)?,
            ports: [down, slot, down],
            store: Mutex::new(setup.open(number)?),
            proposer: Mutex::new(()),
        })
    };
    let first = open(1)?;
    let second = open(2)?;
    connections(
        dead,
        |_| Ok(()),
        || connections(peer, |tcp| second.handle(tcp), || run(&first, &second)),
    )
}

#[test]
fn a_stalled_acceptance_is_completed_even_when_only_the_other_node_can_connect() -> Result<()> {
    let setup = Setup::new()?;
    let head = setup.open(1)?.read()?.head.clone();
    let at = head.at()?;
    let chosen = revoke(&at, "c")?;
    let ballot = Ballot {
        round: 8,
        manager: 3,
    };
    for n in [2, 3] {
        record(&setup, n, ballot, &chosen)?;
    }
    let expected = head.advance(&chosen)?.at()?;
    one_way(&setup, |one, two| {
        // An unlearned withdrawal fences both a snapshot and a renewal.
        let mut recovery = Recovery::default();
        one.maintain(&mut recovery)?;
        assert_eq!(one.local()?.read()?.head.at()?, at);
        assert!(matches!(two.public(None)?, Answer::Refused));
        assert!(matches!(two.public(Some(at.clone()))?, Answer::Refused));
        assert_eq!(two.local()?.read()?.head.at()?, at);
        for _ in 0..6 {
            one.maintain(&mut recovery)?;
            if one.local()?.read()?.head.at()? == expected {
                break;
            }
        }
        assert_eq!(one.local()?.read()?.head.at()?, expected);
        assert_eq!(two.local()?.read()?.head.at()?, expected);
        assert!(matches!(two.public(None)?, Answer::Snapshot(_)));
        Ok(())
    })?;
    for n in [1, 2] {
        let store = setup.open(n)?;
        assert_eq!(store.read()?.head.recorded(&chosen), Some(expected.clone()));
        assert!(store.read()?.accepted.is_none());
    }
    Ok(())
}

#[test]
fn expiry_blocks_new_approval_but_cannot_strand_a_chosen_installation() -> Result<()> {
    use crate::frontier::world::handoff::quorum::transport::{identity, voters::Issued};
    use rcgen::ExtendedKeyUsagePurpose::{ClientAuth, ServerAuth};
    use std::num::NonZeroU32;
    use time::{Duration, OffsetDateTime};

    let setup = Setup::new()?;
    let seed = setup.open(1)?.read()?.head.clone();
    let at = seed.at()?;
    let then = OffsetDateTime::now_utc() - Duration::days(91);
    let member = Member::B;
    let cluster = &setup.feed.cluster;
    let names = identity::Names::new(cluster)?;
    let mut pair = identity::issue(then, |root, issuer| {
        identity::write_leaf(
            &setup.root.join("past-voter"),
            root,
            issuer,
            then,
            "renewed-b",
            &names.replacement(member),
            vec![ClientAuth, ServerAuth],
        )
    })?;
    pair.anchor = setup.feed.anchor.clone();
    let report = Issued {
        version: 1,
        ok: true,
        op: "renew".into(),
        cluster: cluster.clone(),
        member,
        fingerprint: pair.fingerprint()?,
        pair,
        valid_days: 90,
    };
    let change = Change {
        parent: at.clone(),
        edit: Edit {
            member,
            install: Some((NonZeroU32::new(7).unwrap(), report)),
        },
    };
    assert!(seed.advance(&change).is_err());
    let ballot = Ballot {
        round: 3,
        manager: 3,
    };
    let vote = Vote {
        ballot,
        change: change.clone(),
        checked_at: then.unix_timestamp() as u64,
    };
    let chosen = seed.replay(&vote)?;
    assert!(seed.policy.check_next(&chosen.policy).is_err());
    for n in [2, 3] {
        let mut store = setup.open(n)?;
        store.prepare(&at, ballot)?;
        store.accept(vote.clone())?;
    }
    one_way(&setup, |one, two| {
        let other = revoke(&at, "c")?;
        assert!(matches!(one.decide(other)?, Outcome::Conflict));
        let committed = chosen.at()?;
        for node in [one, two] {
            let local = node.local()?;
            assert_eq!(local.read()?.head.at()?, committed);
            assert_eq!(
                local.read()?.head.recorded(&change),
                Some(committed.clone())
            );
        }
        assert!(matches!(
            one.decide(revoke(&committed, "b")?)?,
            Outcome::Confirmed {
                repeated: false,
                ..
            }
        ));
        Ok(())
    })?;
    let mut late = setup.open(3)?;
    late.learn(chosen.clone(), &setup.feed)?;
    let current = setup.open(1)?.read()?.head.clone();
    assert_eq!(late.learn(current.clone(), &setup.feed)?, current.at()?);
    assert_eq!(current.policy.revision, 2);
    Ok(())
}

#[test]
fn the_highest_accepted_edit_survives_an_opposing_operator_and_lost_proposer() -> Result<()> {
    // The higher ballot can break a tie on its proposer. Recover with
    // either the older or the newer vote local and the third manager lost.
    for (older, round) in [(1, 2), (1, 1), (2, 1)] {
        recover_pair(older, round)?;
    }
    Ok(())
}

fn recover_pair(older: usize, round: u64) -> Result<()> {
    let setup = Setup::new()?;
    let head = setup.open(1)?.read()?.head.clone();
    let at = head.at()?;
    let old = revoke(&at, "a")?;
    let chosen = revoke(&at, "b")?;
    record(
        &setup,
        older,
        Ballot {
            round: 1,
            manager: older,
        },
        &old,
    )?;
    for n in [3 - older, 3] {
        record(&setup, n, Ballot { round, manager: 3 }, &chosen)?;
    }
    one_way(&setup, |one, two| {
        assert!(matches!(one.decide(old)?, Outcome::Conflict));
        let next = head.advance(&chosen)?.at()?;
        for node in [one, two] {
            assert_eq!(node.local()?.read()?.head.at()?, next);
        }
        assert!(matches!(
            one.decide(chosen)?,
            Outcome::Confirmed { repeated: true, .. }
        ));
        Ok(())
    })
}

#[test]
fn read_access_does_not_authorize_edits_and_only_peers_can_vote() -> Result<()> {
    let setup = Setup::new()?;
    let at = setup.open(1)?.read()?.head.at()?;
    let change = revoke(&at, "b")?;
    one_way(&setup, |one, two| {
        let end = Instant::now() + TIMEOUT;
        let reader = Client::open(&setup.root.join("reader-1"))?;
        let mut session = connect(&reader, one.ports[1], 1, end)?;
        let request = Message {
            management: setup.feed.id(),
            request: Request::Decide(Box::new(change.clone())),
        };
        session.request(&request, POLL, end)?;
        assert!(session.read::<Outcome>(LIMIT_EDIT).is_err());
        let operator = Client::open(&setup.root.join("operator-1"))?;
        let mut session = connect(&operator, one.ports[1], 1, end)?;
        let ballot = Ballot {
            round: 2,
            manager: 1,
        };
        let request = PeerRequest::Prepare(at.clone(), ballot);
        session.request(
            &Message {
                management: setup.feed.id(),
                request,
            },
            LIMIT_EDIT,
            end,
        )?;
        assert!(session.read::<PeerReply>(LIMIT_RPC).is_err());
        let other = Ballot {
            round: 2,
            manager: 3,
        };
        let reply = one.exchange(1, end, &PeerRequest::Prepare(at.clone(), other))?;
        assert!(matches!(reply, PeerReply::Unavailable));
        assert!(two.local()?.read()?.promise.is_none());
        assert_eq!(two.local()?.read()?.head.at()?, at);
        Ok(())
    })
}

#[test]
fn a_manager_can_repair_a_peer_that_cannot_call_back() -> Result<()> {
    let setup = Setup::new()?;
    let head = setup.open(1)?.read()?.head.clone();
    let learned = head.advance(&revoke(&head.at()?, "b")?)?;
    setup.open(1)?.learn(learned.clone(), &setup.feed)?;
    setup.open(3)?.learn(learned.clone(), &setup.feed)?;
    one_way(&setup, |one, two| {
        one.maintain(&mut Recovery::default())?;
        assert_eq!(two.local()?.read()?.head.at()?, learned.at()?);
        Ok(())
    })
}
