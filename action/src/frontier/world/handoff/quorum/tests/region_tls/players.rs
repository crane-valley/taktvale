use super::*;
use crate::frontier::world::handoff::quorum::{
    certificates::{Access, Credential, Subject},
    roster::Grant,
};

fn raw(cluster: &str, head: &str, request: Value) -> Value {
    json!({"version":1,"member":"a","cluster":cluster,"build":env!("ACTION_SOURCE"),
        "body":{"Execute":{"at":head,"request":request}}})
}

#[test]
fn voter_upgrade_keeps_an_outstanding_vote_and_refuses_either_downgrade() -> Result<()> {
    let scratch = Scratch::new();
    let mut a = scratch.create(Member::A);
    let cluster = a.cluster.clone();
    let keys = scratch.0.join("players");
    let old = scratch.0.join("controllers");
    let record = scratch.0.join("A/voter.json");
    provision_tls(&old, &cluster)?;
    provision_players(&keys, &cluster)?;
    a.require_transport(true, false)?;
    let (ballot, _) = a.start(&cluster)?;
    a.accept(&Vote {
        ballot,
        entry: east(&a),
    })?;
    drop(a);
    let original = fs::read(&record)?;
    let (ports, _held) = reserve();
    let open = |dir: Option<&Path>| Network::open(Member::A, ports, scratch.reopen(Member::A), dir);
    for dir in ["player-1", "steward", "b"] {
        assert!(open(Some(&keys.join(dir))).is_err());
        assert_eq!(fs::read(&record)?, original);
    }
    drop(open(Some(&keys.join("a")))?);
    let protected = fs::read(&record)?;
    let mut before: Value = serde_json::from_slice(&original)?;
    let after: Value = serde_json::from_slice(&protected)?;
    assert_eq!(before[0]["version"], 2);
    assert_eq!(after[0]["version"], 3);
    before[0]["version"] = json!(3);
    assert_eq!(before[0], after[0]);
    assert_ne!(before[1], after[1]);
    for dir in [None, Some(old.join("a").as_path())] {
        let error = open(dir).err().expect("accepted a profile downgrade");
        assert_eq!(error.to_string(), "player_profile_required");
        assert_eq!(fs::read(&record)?, protected);
    }
    assert!(open(Some(&keys.join("a")))?.local()?.pending());
    Ok(())
}

#[test]
fn player_traffic_cannot_replace_a_voter_a_manager_or_another_identity() -> Result<()> {
    let scratch = Scratch::new();
    let a = scratch.create(Member::A);
    let cluster = a.cluster.clone();
    let keys = scratch.0.join("keys");
    let old = scratch.0.join("old");
    provision_players(&keys, &cluster)?;
    provision_tls(&old, &cluster)?;
    let player = Transport::load(&keys.join("player-1"), &cluster, None)?;
    let steward = Transport::load(&keys.join("steward"), &cluster, None)?;
    let controller = Transport::load(&old.join("client-1"), &cluster, None)?;
    let ([voter, b, c, client], [listener, _, _, requests]) = reserve();
    let node = Network::open(Member::A, [voter, b, c], a, Some(&keys.join("a")))?;
    let frame = |request| raw(&cluster, &cluster, request);
    let status = frame(json!({"op":"status"}));
    let update = json!({"op":"roster","head":cluster,"grants":Roster::default()});
    let proposal =
        frame(json!({"op":"propose","head":cluster,"change":{"roster":Roster::default()}}));
    let forged = frame(json!({"op":"input","head":cluster,"seat":0,"code":4,"player":"player-2"}));
    let claim = frame(json!({"op":"propose","head":cluster,"change":"claim"}));
    node.listen(listener, || {
        node.listen_at(requests, Network::client_request, || {
            assert!(rpc(&controller, client, Member::A, &status).is_err());
            assert!(rpc(&player, client, Member::A, &forged).is_err());
            for peer in [&player, &steward] {
                assert!(rpc(peer, voter, Member::A, &status).is_err());
                for command in [&claim, &proposal] {
                    assert_eq!(
                        rpc(peer, client, Member::A, command)?["body"]["Rejected"],
                        "access_denied"
                    );
                }
            }
            for command in [status, frame(update), frame(json!({"op":"export"}))] {
                assert_eq!(
                    rpc(&player, client, Member::A, &command)?["body"]["Rejected"],
                    "access_denied"
                );
            }
            assert_eq!(node.local()?.len(), 0);
            assert!(node.local()?.status()["promised"].is_null());
            Ok(())
        })
    })
}

#[test]
fn a_direct_client_cannot_read_from_an_isolated_or_uncertain_owner() -> Result<()> {
    let scratch = Scratch::new();
    let a = scratch.create(Member::A);
    let cluster = a.cluster.clone();
    let keys = scratch.0.join("keys");
    provision_players(&keys, &cluster)?;
    let player = Transport::load(&keys.join("player-1"), &cluster, None)?;
    let ([a_port, b_port, c_port, client], [a_in, b_in, spare, requests]) = reserve();
    drop(spare);
    let ports = [a_port, b_port, c_port];
    let owner = Network::open(Member::A, ports, a, Some(&keys.join("a")))?;
    let witness = Network::open(
        Member::B,
        ports,
        scratch.create(Member::B),
        Some(&keys.join("b")),
    )?;
    let mut roster = Roster::default();
    roster.0[0] = Grant::Observer { export: true };
    owner.listen(a_in, || {
        owner.listen_at(requests, Network::client_request, || {
            let check = |head: &str| -> Result<Value> {
                let reply = rpc(
                    &player,
                    client,
                    Member::A,
                    &raw(&cluster, head, json!({"op":"export"})),
                )?;
                Ok(reply["body"].clone())
            };
            let head = witness.listen(b_in, || -> Result<String> {
                owner.propose(&cluster, Change::Roster(roster))?;
                let head = owner.local()?.active.head.clone();
                assert_eq!(check(&head)?["Done"]["world_save"], json!(seed()));
                // B's acceptance could already have a second vote at C. It is
                // unsafe for A to treat a matching learned head as sufficient.
                let (ballot, _) = witness.local()?.start(&head)?;
                let entry = witness.local()?.nominate(&head, Change::Claim, Member::C)?;
                witness.local()?.accept(&Vote { ballot, entry })?;
                assert_eq!(check(&head)?, "Retry");
                Ok(head)
            })?;
            assert_eq!(check(&head)?, "Retry");
            Ok(())
        })
    })
}

#[test]
fn accepted_revocation_survives_owner_loss_before_any_member_learns_it() -> Result<()> {
    recover_revocation(false)
}

#[test]
fn certificate_revocation_survives_owner_loss_before_any_member_learns_it() -> Result<()> {
    recover_revocation(true)
}

fn recover_revocation(certificate: bool) -> Result<()> {
    let scratch = Scratch::new();
    let [mut a, mut b, mut c] = [Member::A, Member::B, Member::C].map(|m| scratch.create(m));
    for r in [&mut a, &mut b, &mut c] {
        r.require_transport(true, true)?;
    }
    let cluster = a.cluster.clone();
    let keys = scratch.0.join("keys");
    provision_players(&keys, &cluster)?;
    let reader = Transport::load(&keys.join("player-1"), &cluster, None)?;
    let mut granted = Roster::default();
    granted.0[0] = Grant::Observer { export: true };
    let (ballot, _) = a.start(&cluster)?;
    let entry = a.nominate(&cluster, Change::Roster(granted), Member::B)?;
    let head = entry.head();
    let initial = [Chosen {
        vote: Vote { ballot, entry },
        witness: Member::B,
    }];
    for r in [&mut a, &mut b, &mut c] {
        r.learn(&initial)?;
    }

    // Stop after two durable accepts, before publishing a decision or
    // replying to the steward. C still sees the old export permission.
    let (ballot, _) = a.start(&head)?;
    b.prepare(&head, ballot)?;
    let change = if certificate {
        Change::Certificate(Update {
            subject: Subject::One,
            credential: Credential::Revoke,
        })
    } else {
        Change::Roster(Roster::default())
    };
    let entry = a.nominate(&head, change, Member::B)?;
    let vote = Vote { ballot, entry };
    b.accept(&vote)?;
    a.accept(&vote)?;
    drop((a, b, c));

    let ([pa, pb, pc, client], [spare, b_in, c_in, requests]) = reserve();
    drop(spare);
    let reopen = |member, id| {
        Network::open(
            member,
            [pa, pb, pc],
            scratch.reopen(member),
            Some(&keys.join(id)),
        )
    };
    let b = reopen(Member::B, "b")?;
    let c = reopen(Member::C, "c")?;
    b.listen(b_in, || {
        c.listen(c_in, || {
            // Exercise the same selection as takeover without relying on a timer.
            let recovered = b.propose(&head, Change::Claim)?;
            assert_eq!(recovered["outcome"], "recovered");
            assert_eq!(recovered["head"], vote.entry.head());
            let claim = b.propose(&vote.entry.head(), Change::Claim)?;
            assert_eq!(claim["applied"], true);
            let tip = b.local()?.active.head.clone();
            b.listen_at(requests, Network::client_request, || -> Result<()> {
                let mut frame = raw(&cluster, &tip, json!({"op":"export"}));
                frame["member"] = json!("b");
                let reply = rpc(&reader, client, Member::B, &frame);
                if certificate {
                    assert!(reply.is_err());
                } else {
                    assert_eq!(reply?["body"]["Rejected"], "access_denied");
                }
                Ok(())
            })?;
            let a = reopen(Member::A, "a")?;
            a.pull(Member::B)?;
            for node in [&a, &b, &c] {
                let r = node.local()?;
                assert!(!r.pending());
                assert_eq!(r.len(), 3);
                assert_eq!(r.active.roster, Some(Roster::default()));
                if certificate {
                    assert_eq!(r.active.certificates.get(Subject::One), &Access::Revoked);
                }
                assert_eq!(r.active.head, tip);
                assert_eq!(r.active.tape, seed());
            }
            Ok(())
        })
    })
}

#[test]
fn replay_checks_the_roster_and_vacant_lanes() {
    let scratch = Scratch::new();
    let mut a = scratch.create(Member::A);
    let head = a.active.head.clone();
    let mut roster = Roster::default();
    roster.0[0] = Grant::Player {
        seat: 0,
        export: false,
    };
    assert!(
        a.nominate(&head, Change::Roster(roster), Member::B)
            .is_err()
    );
    a.require_transport(true, true).unwrap();
    let (ballot, _) = a.start(&head).unwrap();
    let entry = a
        .nominate(&head, Change::Roster(roster), Member::B)
        .unwrap();
    a.learn(&[Chosen {
        vote: Vote { ballot, entry },
        witness: Member::B,
    }])
    .unwrap();
    drop(a);
    let mut a = scratch.reopen(Member::A);
    assert_eq!(a.active.roster, Some(roster));
    let head = a.active.head.clone();
    for change in [
        Change::Advance(4),
        Change::Step([4, 5, 4, 4]),
        Change::Step([4, 4, 4, 63]),
    ] {
        assert!(a.nominate(&head, change, Member::B).is_err());
    }
    assert!(
        a.nominate(&head, Change::Step([5, 4, 4, 4]), Member::B)
            .is_ok()
    );
    assert!(Roster::default().check_step([4; 4]).is_err());
}
