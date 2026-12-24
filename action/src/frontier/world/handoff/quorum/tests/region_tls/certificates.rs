use super::*;
use crate::frontier::world::handoff::quorum::{
    certificates::{Access, Credential, Public, Subject, bytes, fingerprint},
    roster::Grant,
};

fn issue(dir: &Path, cluster: &str, subject: &str, base: &Path) -> Result<Update> {
    let reply = renew_identity(dir, cluster, subject, base)?;
    Ok(serde_json::from_value(reply["update"].clone())?)
}

fn revoke(subject: Subject) -> Change {
    Change::Certificate(Update {
        subject,
        credential: Credential::Revoke,
    })
}

#[test]
fn the_last_installation_leaves_room_to_revoke_and_keeps_the_seat_disabled() -> Result<()> {
    let mut access = std::sync::Arc::new(Certificates::default());
    let mut active = Roster::default();
    active.0[0] = Grant::Observer { export: true };
    let mut roster = Some(active);
    // Exercise log replay independently of certificate parsing and clocks.
    let entry = |i: u32| Update {
        subject: Subject::One,
        credential: Credential::Install(Public {
            anchor: "a".repeat(64),
            issuer: "ab".repeat(640),
            leaf: format!("{i:01280x}"),
        }),
    };
    for i in 0..128 {
        access = access.apply(&entry(i), &mut roster)?;
    }
    assert_eq!(roster, Some(active));
    assert_eq!(
        access
            .apply(&entry(128), &mut roster)
            .unwrap_err()
            .to_string(),
        "replacement_limit"
    );
    assert_eq!(roster, Some(active));
    let retired = access.apply(
        &Update {
            subject: Subject::One,
            credential: Credential::Revoke,
        },
        &mut roster,
    )?;
    assert_eq!(retired.get(Subject::One), &Access::Revoked);
    assert_eq!(roster, Some(Roster::default()));
    assert!(retired.check_grants(active).is_err());
    assert!(retired.apply(&entry(129), &mut roster).is_err());
    Ok(())
}

#[test]
fn only_a_new_credential_for_the_declared_subject_can_be_installed() -> Result<()> {
    let scratch = Scratch::new();
    let cluster = "2".repeat(64);
    let keys = scratch.0.join("keys");
    let base = keys.join("player-1");
    let first = base.join("1");
    provision_players(&keys, &cluster)?;
    let admin = Transport::load(&keys.join("a"), &cluster, Some(Member::A))?;
    let client = Transport::load(&base, &cluster, None)?;
    let update = issue(&first, &cluster, "player-1", &base)?;
    assert!(issue(&first, &cluster, "player-1", &base).is_err());
    assert!(issue(&base.join("2"), &cluster, "client-1", &base).is_err());
    let current = Transport::load(&first, &cluster, None)?;
    client.check_replacement(&current)?;
    assert!(current.check_replacement(&client).is_err());
    assert!(Transport::Loopback.check_update(&update).is_err());
    admin.check_update(&update)?;
    let Credential::Install(pair) = update.credential.clone() else {
        unreachable!()
    };
    assert_eq!(bytes(&pair.issuer)?, fs::read(first.join("authority.der"))?);
    assert_eq!(bytes(&pair.leaf)?, fs::read(first.join("identity.der"))?);
    assert_eq!(
        pair.fingerprint()?,
        fingerprint(&fs::read(first.join("identity.der"))?)
    );
    assert_eq!(fs::read_dir(&first)?.count(), 4);
    let for_player = |public: Public| Update {
        subject: Subject::One,
        credential: Credential::Install(public),
    };
    for invalid in ["", "F0", "a", "zz", "01", &"ab".repeat(641)] {
        for name in ["issuer", "leaf"] {
            let mut p = pair.clone();
            if name == "issuer" {
                p.issuer = invalid.to_string();
            } else {
                p.leaf = invalid.to_string();
            }
            assert!(admin.check_update(&for_player(p)).is_err());
        }
    }
    let mut changed = update.clone();
    changed.subject = Subject::Steward;
    assert!(admin.check_update(&changed).is_err());
    let wrong_trust = issue(&base.join("4"), &cluster, "player-1", &first)?;
    assert_eq!(
        admin.check_update(&wrong_trust).unwrap_err().to_string(),
        "wrong_voter_trust"
    );
    let other = keys.join("player-2/1");
    issue(&other, &cluster, "player-2", &base)?;
    let someone = Transport::load(&other, &cluster, None)?;
    assert!(client.check_replacement(&someone).is_err());
    let second = issue(&base.join("3"), &"3".repeat(64), "player-1", &base)?;
    assert!(admin.check_update(&second).is_err());
    let Credential::Install(second) = second.credential else {
        unreachable!()
    };
    assert!(
        admin
            .check_update(&for_player(Public {
                leaf: pair.leaf,
                issuer: second.issuer,
                anchor: pair.anchor
            }))
            .is_err()
    );
    fs::copy(other.join("authority.der"), first.join("voters.der"))?;
    assert!(
        client
            .check_replacement(&Transport::load(&first, &cluster, None)?)
            .is_err()
    );
    Ok(())
}

fn direct(cluster: &str, head: &str) -> Value {
    json!({"version":1,"member":"a","cluster":cluster,"build":env!("ACTION_SOURCE"),
        "body":{"Execute":{"at":head,"request":{"op":"export"}}}})
}

#[test]
fn handshake_before_a_replacement_cannot_authorize_a_later_read() -> Result<()> {
    let scratch = Scratch::new();
    let a = scratch.create(Member::A);
    let cluster = a.cluster.clone();
    let keys = scratch.0.join("keys");
    provision_players(&keys, &cluster)?;
    let ([pa, pb, pc, client], [a_in, b_in, spare, requests]) = reserve();
    drop(spare);
    let ports = [pa, pb, pc];
    let owner = Network::open(Member::A, ports, a, Some(&keys.join("a")))?;
    let witness = Network::open(
        Member::B,
        ports,
        scratch.create(Member::B),
        Some(&keys.join("b")),
    )?;
    let base = keys.join("player-1");
    let next = base.join("1");
    let change = Change::Certificate(issue(&next, &cluster, "player-1", &base)?);
    let before = Transport::load(&base, &cluster, None)?;
    let after = Transport::load(&next, &cluster, None)?;
    let admin = Transport::load(&keys.join("steward"), &cluster, None)?;
    let mut grants = Roster::default();
    grants.0[0] = Grant::Observer { export: true };
    let locate = json!({"version":1,"member":"a","cluster":cluster,
        "build":env!("ACTION_SOURCE"),"body":"Locate"});
    let request = |identity: &Transport, body: &Value| rpc(identity, client, Member::A, body);
    let exercise = || -> Result<String> {
        owner.propose(&cluster, Change::Roster(grants))?;
        let head = owner.local()?.active.head.clone();
        assert!(request(&after, &locate).is_err());
        let old = request(&before, &direct(&cluster, &head))?;
        assert!(old["body"]["Done"]["world_save"].is_object());
        let end = Instant::now() + WAIT;
        let mut early = before.connect(TcpStream::connect(address(client))?, Member::A, end)?;
        let installed = owner.propose(&head, change)?;
        assert_eq!(installed["outcome"], "committed");
        let tip = owner.local()?.active.head.clone();
        assert!(
            early
                .request(&direct(&cluster, &tip), 8192, end)
                .and_then(|_| early.read::<Value>(1 << 20))
                .is_err()
        );
        for command in [&locate, &direct(&cluster, &tip)] {
            assert!(request(&before, command).is_err());
        }
        let current = request(&after, &direct(&cluster, &tip))?;
        assert_eq!(current["body"]["Done"]["world_save"], json!(seed()));
        assert!(rpc(&after, pa, Member::A, &locate).is_err());
        owner.propose(&tip, revoke(Subject::One))?;
        let revoked = owner.local()?.active.head.clone();
        assert!(request(&after, &locate).is_err());
        assert!(request(&before, &locate).is_err());
        assert!(request(&after, &direct(&cluster, &revoked)).is_err());
        assert_eq!(request(&admin, &locate)?["body"]["Here"]["head"], revoked);
        Ok(revoked)
    };
    owner.listen(a_in, || {
        owner.listen_at(requests, Network::client_request, || {
            let revoked = witness.listen(b_in, exercise)?;
            for command in [&locate, &direct(&cluster, &revoked)] {
                assert_eq!(request(&admin, command)?["body"], "Retry");
            }
            Ok(())
        })
    })
}

#[test]
fn renewal_requires_the_player_profile_and_retired_certificates_stay_retired() -> Result<()> {
    let scratch = Scratch::new();
    let mut a = scratch.create(Member::A);
    let keys = scratch.0.join("group");
    let head = a.cluster.clone();
    provision_players(&keys, &head)?;
    let first = Change::Certificate(issue(
        &keys.join("replacement"),
        &head,
        "steward",
        &keys.join("a"),
    )?);
    for version in [1, 2] {
        if version == 2 {
            a.require_transport(true, false)?;
        }
        assert!(a.nominate(&head, first.clone(), Member::B).is_err());
        assert!(a.nominate(&head, revoke(Subject::One), Member::B).is_err());
    }
    a.require_transport(true, true)?;
    for change in [first.clone(), revoke(Subject::Steward)] {
        let head = a.active.head.clone();
        let (ballot, _) = a.start(&head)?;
        let entry = a.nominate(&head, change, Member::B)?;
        a.learn(&[Chosen {
            vote: Vote { ballot, entry },
            witness: Member::B,
        }])?;
    }
    drop(a);
    let mut a = scratch.reopen(Member::A);
    let current = a.active.head.clone();
    assert_eq!(
        a.active.certificates.get(Subject::Steward),
        &Access::Revoked
    );
    assert!(
        a.nominate(&current, revoke(Subject::Steward), Member::B)
            .is_err()
    );
    assert!(a.nominate(&current, first.clone(), Member::B).is_err());
    assert_eq!(
        a.routed_retry(&head, first)?.unwrap()["outcome"],
        "duplicate"
    );
    assert_eq!(
        a.active.certificates.get(Subject::Steward),
        &Access::Revoked
    );
    assert_eq!(a.active.tape.digest(), seed().digest());
    Ok(())
}
