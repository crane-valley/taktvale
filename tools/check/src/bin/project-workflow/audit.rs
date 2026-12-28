//! Compare a participant's files with a separate, trusted Windows workflow run.
//! Do not execute submitted tools or trust a submitted directory name.
mod repeat;
use super::*;

#[derive(Clone, Copy)]
enum Route {
    Common,
    Native,
}

// The operator supplies a closed copy with no concurrent writers. Scan it
// before opening an individual reply or following a nested kit directory.
fn submitted(root: &Path) -> Result<Files> {
    let metadata = fs::symlink_metadata(root)?;
    ensure!(metadata.is_dir(), "Expected a submission directory");
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(metadata.file_attributes() & 0x400 == 0, "Linked submission");
    }
    inventory(root)
}

fn subtree(files: &Files, directory: &str) -> Files {
    let prefix = format!("{directory}/");
    files
        .iter()
        .filter_map(|(path, digest)| Some((path.strip_prefix(&prefix)?.to_owned(), digest.clone())))
        .collect()
}

fn replay(route: Route, game: Game, expected: &Value, output: &Value) -> Result<()> {
    ensure!(
        output["api"] == 1 && output["status"] == "ok",
        "Replay failed"
    );
    digest(&expected["state"])?;
    digest(&expected["trace"])?;
    let (state, trace) = match (route, game) {
        (Route::Common, _) => {
            let obs = &output["observed"];
            ensure!(
                output["game"] == game.name()
                    && output["version"] == 1
                    && output["operation"] == "check"
                    && output.get("expected") == Some(&Value::Null)
                    && output.get("comparison") == Some(&Value::Null)
                    && obs["position"]["at_end"] == true
                    && obs["position"]["boundary"] == expected["boundary"]
                    && obs["work"]["inputs"] == expected["boundary"]
                    && obs["outcome"] == expected["outcome"]
                    && obs["revision"] == expected["source_revision"]
                    && obs["content"] == expected["content"],
                "Expected a complete single-source project check"
            );
            (&obs["state"], &obs["trace"])
        }
        (Route::Native, Emberford) => {
            ensure!(
                output["stage"] == "won"
                    && output["tick"] == expected["boundary"]
                    && output["mission"] == expected["content"],
                "Wrong expedition"
            );
            (&output["state"], &output["trace"])
        }
        (Route::Native, Alder) => {
            ensure!(
                output["final"]["map"] == expected["content"]
                    && output["summary"]["refused"] == 0
                    && output["summary"]["statuses"]
                        .as_object()
                        .and_then(|statuses| {
                            statuses
                                .values()
                                .try_fold(0_u64, |n, value| n.checked_add(value.as_u64()?))
                        })
                        == expected["boundary"].as_u64(),
                "Wrong settlement"
            );
            (&output["final"]["state"], &output["trace"])
        }
    };
    ensure!(
        *state == expected["state"] && *trace == expected["trace"],
        "Replay diverged"
    );
    Ok(())
}

fn selection(
    game: Game,
    revision: &str,
    reply: &Value,
    outcome: &str,
    selected: &Value,
) -> Result<()> {
    let write = outcome == "applied";
    ensure!(
        reply["api"] == 1
            && reply["version"] == 1
            && reply["game"] == game.name()
            && reply["revision"] == revision
            && reply["through"].is_u64()
            && reply["from"].is_u64()
            && reply["from"].as_u64() <= reply["through"].as_u64()
            && (outcome != "selected" || reply["through"] == selected["boundary"])
            && reply["operation"] == if write { "write" } else { "recover" }
            && reply["status"] == "ok"
            && reply["outcome"] == outcome
            && reply["requester"] == "unknown"
            && reply["pending_repairs"] == json!([])
            && reply["selected"] == *selected
            && selected["boundary"].is_u64()
            && reply.get("approval").is_some() == (outcome == "ready"),
        "Expected {outcome} at the selected position"
    );
    if outcome == "ready" {
        digest(&reply["approval"])?;
    }
    Ok(())
}

fn native(game: Game, reply: &Value, selected: &Value) -> Result<()> {
    match game {
        Emberford => {
            let run = &reply["run"];
            ensure!(
                reply["op"] == "inspect"
                    && reply["version"] == 1
                    && reply["before"] == selected["boundary"]
                    && reply["committed"] == 0
                    && run["tick"] == selected["boundary"]
                    && run["mission"] == selected["native"]["mission"]
                    && reply["tick"] == selected["boundary"]
                    && run["state"] == selected["state"]
                    && run["trace"] == selected["trace"]
                    && run["stage"] == selected["native"]["stage"]
                    && run["survey"]["field_tick"] == selected["native"]["wildlife_tick"],
                "Wrong expedition inspection"
            );
        }
        Alder => ensure!(
            reply["requires_reopen"] == false
                && reply["storage"] == 2
                && reply["world"]["map"] == selected["native"]["map"]
                && reply["world"]["tick"] == selected["native"]["tick"]
                && reply["cursor"] == selected["boundary"]
                && reply["ordinal"] == selected["ordinal"]
                && reply["tip"] == selected["tip"]
                && reply["world"]["state"] == selected["state"]
                && reply["receivers"] == selected["native"]["receivers"],
            "Wrong settlement inspection"
        ),
    }
    Ok(())
}

fn recovery(
    bin: &Path,
    route: Route,
    game: Game,
    reference: &Path,
    attempt: &Path,
    files: &Files,
    evidence: &Value,
) -> Result<()> {
    let expected = &evidence["recovery"];
    let interrupted = &expected["interrupted"];
    let after = &expected["after"];
    let end = &expected["end"];
    let reopened = load(&attempt.join("reopened.json"))?;
    let final_read = load(&attempt.join("final.json"))?;
    let preserved = inventory(&reference.join("preserved"))?;
    let control = inventory(&reference.join("control"))?;
    ensure!(
        !preserved.is_empty() && preserved == subtree(files, "interrupted"),
        "Interrupted original changed"
    );
    ensure!(
        !control.is_empty()
            && control == subtree(files, "world")
            && revision(&json!(control))? == expected["store"]["inventory_sha256"],
        "Recovered files differ from uninterrupted play"
    );
    let effects = repeat::resume(bin, game, reference, attempt, expected, &preserved)?;
    let settlement = matches!(game, Alder);
    match route {
        Route::Common => {
            let source = digest(&evidence["replay"]["source_revision"])?;
            let read = |reply: &Value, outcome: &str, position: &Value| {
                selection(game, source, reply, outcome, position)
            };
            read(
                &reopened,
                if settlement { "ready" } else { "selected" },
                interrupted,
            )?;
            ensure!(
                reopened["from"] == expected["before"]["boundary"]
                    && reopened["through"] == after["boundary"]
                    && reopened["effects"] == expected["remaining"],
                "Wrong lost interval"
            );
            if settlement {
                recovery::check_ack(&reopened, false)?;
                ensure!(reopened["target"] == *after, "Wrong acknowledgement target");
                let ack = load(&attempt.join("ack.json"))?;
                read(&ack, "applied", after)?;
                ensure!(
                    ack["effects"] == reopened["effects"]
                        && ack["from"] == reopened["from"]
                        && ack["through"] == reopened["through"],
                    "Changed delivery on acknowledgement"
                );
                read(&load(&attempt.join("settled.json"))?, "selected", after)?;
            }
            let preview = load(&attempt.join("preview.json"))?;
            let commit = load(&attempt.join("commit.json"))?;
            read(&preview, "ready", after)?;
            read(&commit, "applied", end)?;
            read(&final_read, "selected", end)?;
            ensure!(
                preview["target"] == *end
                    && preview["from"] == after["boundary"]
                    && preview["through"] == end["boundary"]
                    && preview["effects"] == effects
                    && preview["effects"]
                        .as_object()
                        .is_some_and(|v| !v.is_empty())
                    && ["revision", "from", "through", "effects"]
                        .iter()
                        .all(|key| preview[*key] == commit[*key]),
                "Approved suffix changed"
            );
        }
        Route::Native => {
            native(game, &reopened, interrupted)?;
            if settlement {
                native(game, &load(&attempt.join("settled.json"))?, after)?;
            }
            native(game, &final_read, end)?;
        }
    }
    Ok(())
}

pub(super) fn check(
    route: &str,
    game: &str,
    reference: &Path,
    attempt: &Path,
    bin: &Path,
) -> Result<Value> {
    let interface = match route {
        "common" => Route::Common,
        "native" => Route::Native,
        _ => bail!("Expected common or native"),
    };
    let g = match game {
        "emberford" => Emberford,
        "alder-reach" => Alder,
        _ => bail!("Expected emberford or alder-reach"),
    };
    let trusted = bin.canonicalize()?;
    ensure!(
        !trusted.starts_with(attempt.canonicalize()?),
        "Use a separate trusted bin directory"
    );
    let submission = submitted(attempt)?;
    let report = load(&reference.join("report.json"))?;
    ensure!(
        report["version"] == 1
            && report["scope"] == "kits"
            && report["host"] == "windows"
            && report["kits_verified"] == 8
            && verified_kits(&report["measurements"], true, None)? == 8,
        "Expected a complete Windows kits reference"
    );
    let reference = reference.join(game);
    let original = reference.join("base");
    for file in ["source.json", "view.json"] {
        ensure!(
            hash(&original.join(file))? == hash(&attempt.join("original").join(file))?,
            "Original {file} changed"
        );
    }
    let mut cases = Vec::new();
    let mut baseline = Files::new();
    for (index, change) in [Change::Base, Change::Camera, Change::Rule, Change::Undo]
        .into_iter()
        .enumerate()
    {
        let name = format!("{change:?}").to_ascii_lowercase();
        let case = attempt.join(&name);
        let control = reference.join(&name);
        let row = &report["games"][game][index];
        let evidence = &row["evidence"];
        ensure!(
            row["case"] == name && load(&control.join("evidence.json"))? == *evidence,
            "Inconsistent control for {name}"
        );
        for file in ["source.json", "view.json"] {
            ensure!(
                hash(&control.join(file))? == hash(&case.join(file))?,
                "Wrong {file} for {name}"
            );
        }
        let play = load(&case.join("play.json"))?;
        replay(interface, g, &evidence["replay"], &play)
            .with_context(|| format!("Replay {name}"))?;
        repeat::play(&trusted, interface, g, &case, &control, &play)
            .with_context(|| format!("Reproduce {name}"))?;
        if change == Change::Base {
            ensure!(
                load(&attempt.join("control.json"))? == play,
                "First replay changed"
            );
        }
        if change == Change::Rule {
            recovery(
                &trusted,
                interface,
                g,
                &control,
                attempt,
                &submission,
                evidence,
            )?;
        }
        let kit = case.join("kit");
        let expected: Files = serde_json::from_value(load(&control.join("files.json"))?)?;
        ensure!(
            expected.contains_key("kit.json"),
            "Missing reference manifest"
        );
        let files = subtree(&submission, &format!("{name}/kit/Taktvale"));
        ensure!(
            files == expected
                && files == subtree(&submission, &format!("{name}/kit/install test/Taktvale")),
            "{name} staging or installation differs from the reference"
        );
        let receipt = load(&case.join("ship.json"))?;
        kits::verify_archive(&kit, &receipt, &files)?;
        if change == Change::Base {
            baseline = files.clone();
        }
        let changed = kits::compare(g, change, &baseline, &files)?;
        cases.push(json!({"case":name,"files":files.len(),"changed":changed,
            "archive_sha256":receipt["sha256"],"inventory_sha256":revision(&json!(files))?,
            "trace":evidence["replay"]["trace"]}));
    }
    Ok(
        json!({"scope":"files_replay_recovery","game":game,"route":route,"cases":cases,
        "review_required":["journal","diagnosis","commands","archive_members"]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_matching_state_cannot_hide_a_partial_check_or_changed_history() -> Result<()> {
        let expected = json!({"source_revision":"input","content":"rules","boundary":17,"outcome":"won",
            "state":"1".repeat(64),"trace":"2".repeat(64)});
        let mut run = json!({"api":1,"status":"ok","game":"emberford","version":1,"operation":"check",
            "expected":null,"comparison":null,"observed":{"revision":"input","content":"rules",
            "outcome":"won","state":expected["state"],"trace":expected["trace"],
            "position":{"at_end":true,"boundary":17},"work":{"inputs":17}}});
        replay(Route::Common, Emberford, &expected, &run)?;
        for (path, bad) in [
            ("/status", json!("incomplete")),
            ("/observed/position/at_end", json!(false)),
            ("/observed/work/inputs", json!(16)),
            ("/observed/trace", json!("3".repeat(64))),
            ("/expected", json!({})),
            ("/game", json!("alder-reach")),
        ] {
            let mut changed = run.clone();
            *changed.pointer_mut(path).unwrap() = bad;
            assert!(
                replay(Route::Common, Emberford, &expected, &changed).is_err(),
                "{path}"
            );
        }
        run = json!({"api":1,"status":"ok","stage":"won","mission":"rules","tick":17,
           "state":expected["state"],"trace":expected["trace"]});
        replay(Route::Native, Emberford, &expected, &run)?;
        run["trace"] = json!("f".repeat(64));
        assert!(replay(Route::Native, Emberford, &expected, &run).is_err());
        Ok(())
    }

    #[test]
    fn only_files_in_the_requested_installation_count() {
        let files = Files::from([
            ("kit/Taktvale/file".into(), "a".into()),
            ("kit/Taktvale-old/file".into(), "b".into()),
            ("kit/install test/Taktvale/file".into(), "c".into()),
        ]);
        assert_eq!(
            subtree(&files, "kit/Taktvale"),
            Files::from([("file".into(), "a".into())])
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_the_expected_directory_is_not_a_submission() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let child = temp.path().join("linked");
        std::os::unix::fs::symlink(temp.path(), &child)?;
        assert!(submitted(&child).is_err());
        assert!(submitted(temp.path()).is_err());
        Ok(())
    }

    #[test]
    fn a_cursor_does_not_prove_delivery() -> Result<()> {
        let position = json!({"boundary":37,"ordinal":56,"tip":"a","state":"b","native":{"receivers":[7,12],"map":"c","tick":0}});
        let mut reply = json!({"cursor":37,"ordinal":56,"tip":"a","storage":2,"requires_reopen":false,"world":{"state":"b","map":"c","tick":0},"receivers":[7,12]});
        native(Alder, &reply, &position)?;
        reply["receivers"] = json!([7, 13]);
        assert!(native(Alder, &reply, &position).is_err());
        let mut report = json!({"api":1,"version":1,"game":"alder-reach","operation":"recover",
            "status":"ok","outcome":"ready","from":37,"through":38,"requester":"unknown",
            "pending_repairs":[],"approval":"a".repeat(64),"revision":"rule","selected":position});
        selection(Alder, "rule", &report, "ready", &position)?;
        assert!(selection(Alder, "base", &report, "ready", &position).is_err());
        assert!(selection(Alder, "rule", &report, "applied", &position).is_err());
        report["selected"]["ordinal"] = json!(55);
        assert!(selection(Alder, "rule", &report, "ready", &position).is_err());
        Ok(())
    }
}
