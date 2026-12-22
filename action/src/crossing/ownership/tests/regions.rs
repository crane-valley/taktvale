use super::*;

const INDEX: &str = "resident-index.json";

fn split(trial: &Trial, op: Operation<'_>) -> io::Result<Value> {
    trial.partitioned(op, Schedule::default(), 1)
}

fn token(v: &Value) -> &str {
    v["storage"]["index_sha256"].as_str().unwrap()
}

fn visible(residents: &[Resident; 5], id: u8, metres: u8, radius: u8) -> Value {
    let side = i64::from(metres) * METRE;
    let p = residents[usize::from(id - 1)].feet.world();
    let low = [0, 2].map(|i| p[i] - p[i].rem_euclid(side) - i64::from(radius) * side);
    let span = (2 * i64::from(radius) + 1) * side;
    json!(
        residents
            .iter()
            .filter(|r| {
                let [x, _, z] = r.feet.world();
                (low[0]..low[0] + span).contains(&x) && (low[1]..low[1] + span).contains(&z)
            })
            .collect::<Vec<_>>()
    )
}

#[test]
fn independent_storage_and_view_squares_preserve_all_movement() -> io::Result<()> {
    let trial = Trial::read(CEDAR.as_bytes(), PLACEMENT)?;
    let transfer = trial.handoff(57)?;
    let schedule = Schedule::default();
    let expected = trial.run(Operation::Run, schedule)?;
    for metres in [1, 2, 4, 16, 64] {
        let tmp = Scratch::new()?;
        let dir = &tmp.0.join("split");
        let before = trial.partitioned(Operation::Create { dir, stop: 57 }, schedule, metres)?;
        let tip = before["state"]["tip"].as_str().unwrap();
        let after =
            trial.partitioned(Operation::Advance { dir, tip, stop: 58 }, schedule, metres)?;
        assert_ne!(token(&before), token(&after));
        assert!(watch(dir, token(&before), 1, 2, 0).is_err());
        assert_eq!(
            after["state"]["owners"]["residents"],
            json!(transfer.after.residents)
        );
        assert_eq!(after["state"]["tip"], transfer.after.tip);
        for (size, radius) in [(1, 0), (1, 1), (2, 0), (4, 2), (8, 0), (64, 1)] {
            for entity in 1..=5 {
                let view = watch(dir, token(&after), entity, size, radius)?;
                assert_eq!(
                    view["residents"],
                    visible(&transfer.after.residents, entity, size, radius)
                );
                assert_eq!(view["boundary"], 58);
            }
        }
        let resumed = trial.partitioned(Operation::Resume(dir), schedule, metres)?;
        assert_eq!(resumed["state"], expected["state"]);
        assert_eq!(resumed["storage"]["boundary"], 58);
        assert!(trial.run(Operation::Resume(dir), schedule).is_err());
    }
    Ok(())
}

fn read_index(dir: &Path) -> io::Result<Value> {
    Ok(serde_json::from_slice(&fs::read(dir.join(INDEX))?)?)
}

fn chunk(dir: &Path, meta: &Value) -> PathBuf {
    dir.join(format!("chunk-{}.json", meta["slot"].as_u64().unwrap()))
}

#[test]
fn a_local_view_skips_unrelated_damage_but_authority_checks_every_chunk() -> io::Result<()> {
    let trial = Trial::read(CEDAR.as_bytes(), PLACEMENT)?;
    let tmp = Scratch::new()?;
    let dir = &tmp.0.join("subset");
    let receipt = split(&trial, Operation::Create { dir, stop: 58 })?;
    let pin = token(&receipt);
    let expected = watch(dir, pin, 1, 1, 0)?;
    assert_eq!(expected["read_pages"], 1);
    let index = read_index(dir)?;
    let mut skipped = 0;
    for page in index["pages"].as_array().unwrap() {
        let path = chunk(dir, &page["blob"]);
        let bytes = fs::read(&path)?;
        fs::write(&path, &bytes[..bytes.len() - 1])?;
        let seen = watch(dir, pin, 1, 1, 0);
        if page["entities"].as_array().unwrap().contains(&json!(1)) {
            assert!(seen.is_err());
        } else {
            assert_eq!(seen?, expected);
            skipped += 1;
        }
        assert!(watch(dir, pin, 1, 64, 1).is_err());
        assert!(split(&trial, Operation::Inspect(dir)).is_err());
        fs::write(&path, &bytes)?;
    }
    assert!(skipped > 0);
    let path = chunk(dir, &index["simulation"]);
    let bytes = fs::read(&path)?;
    fs::remove_file(&path)?;
    assert_eq!(watch(dir, pin, 1, 1, 0)?, expected);
    assert!(split(&trial, Operation::Resume(dir)).is_err());
    fs::write(&path, &bytes)?;
    assert_eq!(
        split(&trial, Operation::Inspect(dir))?["state"],
        receipt["state"]
    );
    Ok(())
}

#[test]
fn forged_tables_and_rehashed_payloads_do_not_change_the_authority() -> io::Result<()> {
    let trial = Trial::read(CEDAR.as_bytes(), PLACEMENT)?;
    let tmp = Scratch::new()?;
    let dir = &tmp.0.join("altered");
    let created = split(&trial, Operation::Create { dir, stop: 58 })?;
    let pin = token(&created);
    let path = dir.join(INDEX);
    let pristine = fs::read(&path)?;
    let index = read_index(dir)?;
    for (key, value) in [
        ("/version", json!(0)),
        ("/boundary", json!(57)),
        ("/tip", json!("unknown")),
        ("/storage_metres", json!(2)),
        (
            "/pages/1/blob/slot",
            index["pages"][0]["blob"]["slot"].clone(),
        ),
        ("/pages/0/entities", json!([1, 1])),
        ("/pages/0/cell", json!([i64::MIN, 0])),
        ("/simulation/slot", json!(4)),
        ("/pages/0/blob/bytes", json!(u64::MAX)),
        ("/pages/0/blob/sha256", json!("0")),
    ] {
        // Preserve the canonical field order so this reaches the structural checks.
        let name = key.rsplit('/').next().unwrap();
        let old = index.pointer(key).unwrap();
        let doc = std::str::from_utf8(&pristine).unwrap().replacen(
            &format!("\"{name}\":{old}"),
            &format!("\"{name}\":{value}"),
            1,
        );
        assert_ne!(doc.as_bytes(), pristine);
        assert_eq!(
            serde_json::from_str::<Value>(&doc)?.pointer(key),
            Some(&value)
        );
        fs::write(&path, doc)?;
        assert!(watch(dir, pin, 1, 4, 0).is_err(), "{key}");
        assert!(split(&trial, Operation::Inspect(dir)).is_err(), "{key}");
    }
    let mut forged = index.clone();
    let page = forged["pages"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|p| p["entities"].as_array().unwrap().contains(&json!(1)))
        .unwrap();
    let data = chunk(dir, &page["blob"]);
    let rows = fs::read(&data)?;
    let modified =
        String::from_utf8(rows.clone())
            .unwrap()
            .replacen("\"count\":4", "\"count\":3", 1);
    assert_ne!(modified.as_bytes(), rows);
    let corrupt = String::from_utf8(pristine.clone()).unwrap().replacen(
        page["blob"]["sha256"].as_str().unwrap(),
        &hex(&Sha256::digest(modified.as_bytes()).into()),
        1,
    );
    fs::write(&data, modified)?;
    fs::write(&path, &corrupt)?;
    let changed = watch(
        dir,
        &hex(&Sha256::digest(corrupt.as_bytes()).into()),
        1,
        8,
        0,
    )?;
    assert_eq!(changed["residents"][0]["bundle"]["count"], 3);
    assert!(split(&trial, Operation::Resume(dir)).is_err());
    assert!(watch(dir, pin, 1, 8, 0).is_err());
    fs::write(&path, pristine)?;
    fs::write(&data, rows)?;
    assert_eq!(
        split(&trial, Operation::Inspect(dir))?["state"],
        created["state"]
    );
    Ok(())
}

#[test]
fn process_loss_on_either_side_of_an_index_swap_never_splits_the_loads() -> io::Result<()> {
    let trial = Trial::read(CEDAR.as_bytes(), PLACEMENT)?;
    let tmp = Scratch::new()?;
    let dir = &tmp.0.join("complete");
    let old = split(&trial, Operation::Create { dir, stop: 57 })?;
    let tip = old["state"]["tip"].as_str().unwrap();
    let before = read_index(dir)?;
    let new = split(&trial, Operation::Advance { dir, tip, stop: 58 })?;
    let after = read_index(dir)?;
    let changed = after["pages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| !before["pages"].as_array().unwrap().iter().any(|p| p == *r))
        .collect::<Vec<_>>();
    assert!(changed.len() >= 2);
    let targets = [
        (chunk(dir, &after["simulation"]), "replaced"),
        (chunk(dir, &changed[0]["blob"]), "partial"),
        (chunk(dir, &changed.last().unwrap()["blob"]), "replaced"),
        (dir.join(INDEX), "partial"),
        (dir.join(INDEX), "verified"),
        (dir.join(INDEX), "replaced"),
    ];
    for (file, phase) in targets {
        let tmp = Scratch::new()?;
        let dir = &tmp.0.join("crash");
        let filename = file.file_name().unwrap().to_str().unwrap();
        let committed = filename == INDEX && phase == "replaced";
        let expected = if committed { &new } else { &old };
        split(&trial, Operation::Create { dir, stop: 57 })?;
        stop_writer(&trial, dir, &format!("{filename}:{phase}"))?;
        let check = split(&trial, Operation::Inspect(dir))?;
        assert_eq!(check["state"], expected["state"]);
        assert_eq!(token(&check), token(expected));
        let nearby = watch(dir, token(expected), 3, 64, 1)?;
        assert_eq!(
            nearby["residents"],
            expected["state"]["owners"]["residents"]
        );
        let result = split(&trial, Operation::Advance { dir, tip, stop: 58 })?;
        assert_eq!(result["state"], new["state"]);
        assert_eq!(token(&result), token(&new));
        assert_eq!(result["replayed_commit"], committed);
        assert!(split(&trial, Operation::Advance { dir, tip, stop: 59 }).is_err());
        assert!(
            split(&trial, Operation::Advance { dir, tip, stop: 58 })?["replayed_commit"] == true
        );
    }
    Ok(())
}

#[test]
fn repeated_commits_bound_file_count_and_reuse_stationary_pages() -> io::Result<()> {
    let trial = Trial::read(CEDAR.as_bytes(), PLACEMENT)?;
    let tmp = Scratch::new()?;
    let dir = &tmp.0.join("repeated");
    let mut receipt = split(&trial, Operation::Create { dir, stop: 0 })?;
    let mut reused = 0;
    for stop in [
        1, 14, 25, 26, 49, 57, 58, 67, 83, 85, 86, 87, 92, 110, 190, 191, 240, 248,
    ] {
        let tip = receipt["state"]["tip"].as_str().unwrap();
        receipt = split(&trial, Operation::Advance { dir, tip, stop })?;
        let data = &receipt["storage"];
        let old = data["reused_pages"].as_u64().unwrap();
        reused += old;
        assert_eq!(
            data["resident_pages"],
            old + data["written_pages"].as_u64().unwrap()
        );
        assert!(fs::read_dir(dir)?.count() <= 14);
        assert_eq!(
            receipt["state"],
            split(&trial, Operation::Inspect(dir))?["state"]
        );
    }
    assert!(reused > 0);
    assert_eq!(
        trial.run(Operation::Run, Schedule::default())?["state"],
        receipt["state"]
    );
    Ok(())
}

#[test]
fn observers_share_the_pin_and_prevent_slot_replacement_until_release() -> io::Result<()> {
    let trial = Trial::read(CEDAR.as_bytes(), PLACEMENT)?;
    let tmp = Scratch::new()?;
    let dir = &tmp.0.join("watch");
    let initial = split(&trial, Operation::Create { dir, stop: 57 })?;
    let pin = token(&initial);
    let tip = initial["state"]["tip"].as_str().unwrap();
    let advance = || split(&trial, Operation::Advance { dir, tip, stop: 58 });
    let active = crate::publication::Reader::shared(dir)?;
    assert_eq!(watch(dir, pin, 1, 4, 0)?["boundary"], 57);
    assert!(advance().is_err());
    assert_eq!(watch(dir, pin, 4, 2, 2)?["boundary"], 57);
    drop(active);
    let writer = crate::publication::Files::acquire(dir, false)?;
    assert!(watch(dir, pin, 1, 4, 1).is_err());
    drop(writer);
    let next = advance()?;
    assert_eq!(watch(dir, token(&next), 1, 4, 1)?["boundary"], 58);
    assert!(watch(dir, pin, 1, 4, 1).is_err());
    Ok(())
}
