use super::*;

fn combat(data: &[u8]) -> Result<(usize, usize)> {
    let mut rest = data;
    let mut cases = 0;
    let mut ticks = 0;
    while let Some((&count, tail)) = rest.split_first() {
        if count == 0 {
            ensure!(tail.is_empty() && cases > 0, "Unexpected combat terminator");
            return Ok((cases, ticks));
        }
        ensure!(count <= 64, "Invalid combat request length");
        rest = tail
            .get(4 + 2 * usize::from(count)..)
            .context("Truncated request")?;
        cases += 1;
        ticks += usize::from(count);
    }
    bail!("Missing combat terminator")
}

fn controls(dir: &Path, record: &Value) -> Result<Files> {
    let mut logs = Files::new();
    ensure!(
        record == &json!(["repeat-hit", "short-dodge"]),
        "Missing or unexpected proof control"
    );
    for (name, function, clause) in [
        ("repeat-hit", "contact", "unique"),
        ("short-dodge", "incoming", "immune"),
    ] {
        let path = format!("{name}.log");
        let log = read(&file(dir, &path)?)?;
        let msg = std::str::from_utf8(&log)?;
        ensure!(
            taktvale_check::diagnostics::failed_goals(
                msg,
                "rules/combat/src/lib.rt",
                function,
                &[clause]
            ),
            "Wrong diagnostic for {name}"
        );
        logs.insert(path, digest(&log));
    }
    Ok(logs)
}

fn dependencies(mut rules: Value, recorded: &Value) -> Result<()> {
    let duel = "//tests/combat:duel";
    let model = "//rules/combat:combat";
    let all = rules
        .as_object_mut()
        .context("Missing proof dependencies")?;
    all.retain(|name, _| !name.ends_with(".tests"));
    ensure!(
        rules == *recorded
            && rules[duel]["kind"] == "_binary"
            && rules[duel]["deps"]
                .as_array()
                .is_some_and(|d| d.iter().any(|x| x == model))
            && rules[model]["kind"] == "_library",
        "Missing checked combat dependency"
    );
    for key in [duel, model] {
        let rule = &rules[key];
        ensure!(
            rule["proved"] == true
                && rule["proves_on_build"] == true
                && rule["shims"].is_null()
                && rule["axioms"] == json!([])
                && rule["unproved"] == json!([]),
            "Unexpected proof status for {key}"
        );
    }
    Ok(())
}

pub fn proof(graph: Inventory, dir: &Path) -> Result<Value> {
    let passed = read(&file(dir, "passed.json")?)?;
    let record: Value = serde_json::from_slice(&passed)?;
    ensure!(
        record["suite"] == "combat" && record["runs"].as_array().is_some_and(|a| a.len() == 1),
        "Expected one combat witness"
    );
    let raw = read(&file(dir, "dependencies.json")?)?;
    dependencies(serde_json::from_slice(&raw)?, &record["rules"])?;
    let stage = dir.join("workspace");
    ensure!(regular(&stage)?.is_dir(), "Invalid staged workspace");
    let expected: Files = graph
        .owners()?
        .into_iter()
        .filter(|(_, names)| names.contains("proof:combat"))
        .map(|(path, _)| (path.clone(), graph.files[&path].clone()))
        .collect();
    ensure!(
        expected.contains_key("toolchain.lock") && record["input_sha256"] == json!(expected),
        "Combat staging disagrees with the inventory"
    );
    for (path, want) in &expected {
        ensure!(
            hash(&file(&stage, path)?)? == *want,
            "Changed staged input {path}"
        );
    }
    let lock = fs::read_to_string(stage.join("toolchain.lock"))?;
    let revision = lock
        .lines()
        .find_map(|line| line.strip_prefix("RATTLE_REV="))
        .context("Missing Rattle revision")?;
    ensure!(
        record["revision"] == revision
            && record["compiler_sha256"]
                == lock
                    .lines()
                    .find_map(|line| line.strip_prefix("RATTLE_COMPILER_SHA="))
                    .context("Missing pinned compiler digest")?
            && ["compiler_sha256", "runner_sha256"]
                .iter()
                .all(|&key| record[key].as_str().is_some_and(
                    |v| v.len() == 64 && v.bytes().all(|byte| byte.is_ascii_hexdigit())
                )),
        "Missing or inconsistent producer record"
    );
    let mut artifacts = Files::new();
    for name in ["duel", "duel.verdict", "duel.theorem"] {
        let path = file(dir, name)?;
        ensure!(fs::metadata(&path)?.len() > 0, "Empty {name}");
        artifacts.insert(name.into(), hash(&path)?);
    }
    ensure!(
        artifacts["duel"] == artifacts["duel.verdict"]
            && record["sha256"] == json!(artifacts)
            && !dir.join("duel.verdict.axioms").try_exists()?,
        "Incorrect proof products"
    );
    let batch = &record["runs"][0]["tests"]["combat"];
    let input = read(&file(dir, "combat.in")?)?;
    let rust = read(&file(dir, "rust.out")?)?;
    let checked = read(&file(dir, "rattle.out")?)?;
    let (cases, ticks) = combat(&input)?;
    ensure!(
        (cases, ticks) == (7848, 102544)
            && batch["cases"] == cases
            && batch["ticks"] == ticks
            && batch["bytes"] == ticks * 20
            && checked.len() == ticks * 20
            && checked == rust
            && batch["input_sha256"] == digest(&input)
            && batch["rust_sha256"] == digest(&rust)
            && batch["rattle_sha256"] == digest(&checked),
        "Incorrect combat evidence"
    );
    let logs = controls(dir, &record["negative_controls"])?;
    Ok(
        json!({"format":1,"ok":true,"advisory_only":true,"skip_checks":false,"can_authorize":false,
        "recipe":"proof:combat","inputs":expected.len(),"passed_sha256":digest(&passed),"dependencies_sha256":digest(&raw),
        "revision":revision,"compiler_sha256":record["compiler_sha256"],"runner_sha256":record["runner_sha256"],
        "artifacts":artifacts,"combat":batch,"controls":logs}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn witness_requires_the_model_even_if_the_reports_agree() -> Result<()> {
        let mut rules = json!({"//tests/combat:duel":{"kind":"_binary","proved":true,"proves_on_build":true,"unproved":[],"axioms":[],"deps":["//rules/combat:combat"]},
           "//rules/combat:combat":{"kind":"_library","proved":true,"proves_on_build":true,"axioms":[],"unproved":[]}});
        let mut raw = rules.clone();
        raw["//tests/combat:duel.tests"] = json!({});
        dependencies(raw, &rules)?;
        rules["//tests/combat:duel"]["deps"] = json!([]);
        assert!(dependencies(rules.clone(), &rules).is_err());
        Ok(())
    }

    #[test]
    fn the_witness_has_complete_inputs_and_failed_controls() -> Result<()> {
        let request = [1, 1, 3, 3, 3, 1, 1, 0];
        assert_eq!(combat(&request)?, (1, 1));
        for wrong in [&request[..7], &request[..5], &[0][..], &[65, 0], &[0, 0]] {
            assert!(combat(wrong).is_err());
        }
        let temp = tempfile::tempdir()?;
        let dir = temp.path().canonicalize()?;
        let names = json!(["repeat-hit", "short-dodge"]);
        let failure = |function, clause| {
            json!({
                "schema":"rattle.proof.v1", "total":1, "code":"tactic_failed", "function":function,
                "source":{"path":"rules/combat/src/lib.rt","line":44,"column":1,"byte_start":400,"byte_length":0},
                "goals":[{"name":format!("returns-clause-{clause}"),"clause":clause}]
            }).to_string()
        };
        fs::write(dir.join("repeat-hit.log"), failure("contact", "unique"))?;
        assert!(controls(&dir, &names).is_err());
        fs::write(dir.join("short-dodge.log"), "unrelated failure")?;
        assert!(controls(&dir, &names).is_err());
        fs::write(
            dir.join("short-dodge.log"),
            format!(
                "{}\n{}",
                failure("incoming", "unique"),
                failure("contact", "immune")
            ),
        )?;
        assert!(controls(&dir, &names).is_err());
        fs::write(dir.join("short-dodge.log"), failure("incoming", "immune"))?;
        assert_eq!(controls(&dir, &names)?.len(), 2);
        assert!(controls(&dir, &json!(["repeat-hit"])).is_err());
        Ok(())
    }
}
