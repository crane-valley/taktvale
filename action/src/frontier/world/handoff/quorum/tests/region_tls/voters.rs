use super::*;

#[test]
fn stale_and_open_voter_connections_cannot_read_after_a_local_revocation() -> Result<()> {
    let scratch = Scratch::new();
    let b = scratch.create(Member::B);
    let cluster = b.cluster.clone();
    let keys = scratch.0.join("keys");
    let trust = scratch.0.join("local");
    let stale = scratch.0.join("remote");
    provision_players(&keys, &cluster)?;
    for path in [&trust, &stale] {
        create_voter_trust(path, &cluster, &keys.join("b"))?;
    }
    let ([pa, pb, pc], [_, listener, _]) = reserve();
    let local = Network::configured(
        Member::B,
        [pa, pb, pc],
        b,
        Some(&keys.join("b")),
        Some(&trust),
    )?;
    let remote = Transport::configured(&keys.join("a"), &cluster, Some(Member::A), Some(&stale))?;
    let plain_profile = Transport::load(&keys.join("a"), &cluster, Some(Member::A))?;
    let query =
        json!({"cluster":cluster,"build":env!("ACTION_SOURCE"),"from":"a","to":"b","body":"Probe"});
    local.listen(listener, || {
        assert!(rpc(&plain_profile, pb, Member::B, &query).is_err());
        let pulse = rpc(&remote, pb, Member::B, &query)?;
        assert_eq!(pulse["body"]["Pulse"]["head"], cluster);
        let end = Instant::now() + WAIT;
        let mut open = remote.connect(TcpStream::connect(address(pb))?, Member::B, end)?;
        let file = trust.join("voters.json");
        let original = fs::read(&file)?;
        let rejected = change_voter_trust(&trust, 0, "a", None)?;
        assert!(
            open.request(&query, 2048, end)
                .and_then(|_| open.read::<Value>(2048))
                .is_err()
        );
        assert!(rpc(&remote, pb, Member::B, &query).is_err());
        let state = local.transport.trust_status().unwrap();
        assert_eq!(state["digest"], rejected["digest"]);
        assert_eq!(state["revision"], 1);
        assert_eq!(state["loaded"], true);
        let withdrawn = fs::read(&file)?;
        fs::write(&file, &original)?;
        assert!(rpc(&remote, pb, Member::B, &query).is_err());
        assert_eq!(local.transport.trust_status().unwrap()["loaded"], false);
        let mut damaged: Value = serde_json::from_slice(&withdrawn)?;
        damaged[0]["revision"] = json!(2);
        fs::write(&file, serde_json::to_vec(&damaged)?)?;
        assert!(change_voter_trust(&trust, 2, "b", None).is_err());
        assert!(rpc(&remote, pb, Member::B, &query).is_err());
        fs::remove_file(&file)?;
        assert!(rpc(&remote, pb, Member::B, &query).is_err());
        fs::write(&file, &withdrawn)?;
        assert!(rpc(&remote, pb, Member::B, &query).is_err());
        assert_eq!(local.local()?.len(), 0);
        Ok(())
    })
}

#[test]
fn untrusted_directories_wrong_keys_and_wrong_subjects_fail_closed() -> Result<()> {
    let scratch = Scratch::new();
    let dir = scratch.0.join("issued");
    let base = dir.join("a");
    let cluster = "b".repeat(64);
    let trust = scratch.0.join("trust");
    provision_players(&dir, &cluster)?;
    let other = scratch.0.join("other");
    provision_players(&other, &cluster)?;
    create_voter_trust(&trust, &cluster, &base)?;
    assert!(
        Transport::configured(&other.join("a"), &cluster, Some(Member::A), Some(&trust)).is_err()
    );
    let slot = base.join("1");
    let mut report = renew_identity(&slot, &cluster, "a", &base)?;
    report["ok"] = json!(true);
    report["op"] = json!("renew");
    let path = scratch.0.join("report");
    let approval = Some((std::num::NonZeroU32::new(1).unwrap(), path.as_path()));
    assert!(Transport::load(&slot, &cluster, Some(Member::A)).is_err());
    let mut changed = report.clone();
    changed["member"] = json!("b");
    fs::write(&path, serde_json::to_vec(&changed)?)?;
    assert!(change_voter_trust(&trust, 0, "b", approval).is_err());
    fs::write(&path, serde_json::to_vec(&report)?)?;
    change_voter_trust(&trust, 0, "a", approval)?;
    let load = || Transport::configured(&base, &cluster, Some(Member::A), Some(&trust));
    load()?;
    fs::copy(base.join("region-key.pk8"), slot.join("region-key.pk8"))?;
    assert!(load().is_err());
    change_voter_trust(&trust, 1, "a", None)?;
    assert!(load().is_err());
    assert!(change_voter_trust(&trust, 2, "a", approval).is_err());
    Ok(())
}
