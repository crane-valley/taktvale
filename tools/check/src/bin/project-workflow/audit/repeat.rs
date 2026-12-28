//! Reproduce the result outside the submission using the operator's binaries.
use super::super::replay::request;
use super::*;

fn program(bin: &Path, name: &str) -> Command {
    Command::new(bin.join(format!("{name}{}", env::consts::EXE_SUFFIX)))
}

pub(super) fn play(
    bin: &Path,
    route: Route,
    game: Game,
    case: &Path,
    reference: &Path,
    reported: &Value,
) -> Result<()> {
    let source = load(&case.join("source.json"))?;
    let mut cli = program(bin, "taktvale");
    cli.arg("--read-only");
    let reply = match (route, game) {
        (Route::Common, _) => call(
            cli.args(["project", "check"]),
            Some(&request(game, &source)),
            0,
        )?,
        (Route::Native, Emberford) => call(cli.args(["frontier", "run"]), Some(&source), 0)?,
        (Route::Native, Alder) => {
            let composed = call(
                program(bin, "taktvale").args(["--read-only", "camp", "compose"]),
                Some(&source),
                0,
            )?;
            ensure!(
                composed["plan"] == load(&reference.join("common.json"))?,
                "Plan differs"
            );
            call(cli.args(["camp", "run"]), Some(&composed["plan"]), 0)?
        }
    };
    ensure!(reply == *reported, "Independent replay differs");
    Ok(())
}

pub(super) fn resume(
    bin: &Path,
    game: Game,
    reference: &Path,
    attempt: &Path,
    recovery: &Value,
    files: &Files,
) -> Result<Value> {
    let copy = tempfile::tempdir()?;
    let path = copy.path();
    for name in files.keys() {
        ensure!(!name.contains('/'), "Unexpected nested world file");
        fs::copy(attempt.join("interrupted").join(name), path.join(name))?;
    }
    ensure!(inventory(path)? == *files, "Incomplete recovery copy");
    let source = load(&attempt.join("rule/source.json"))?;
    let mut doc = request(game, &source);
    let mut read = |from: &Value, through: &Value| -> Result<Value> {
        doc["from"] = from.clone();
        doc["through"] = through.clone();
        call(
            program(bin, "taktvale")
                .args(["--read-only", "project", "recover"])
                .arg(path),
            Some(&doc),
            0,
        )
    };
    let after = &recovery["after"];
    let end = &recovery["end"];
    let first = read(&recovery["before"]["boundary"], &after["boundary"])?;
    ensure!(
        first["selected"] == recovery["interrupted"] && first["effects"] == recovery["remaining"],
        "Different interruption"
    );
    // Use absolute native stops to check the common handoff in the other direction.
    let advance = |to: &Value| -> Result<()> {
        let stop = to["boundary"]
            .as_u64()
            .context("Expected an absolute stop")?
            .to_string();
        match game {
            Emberford => call(
                program(bin, "taktvale-party")
                    .args(["frontier", "advance"])
                    .arg(path)
                    .arg(stop),
                None,
                0,
            )?,
            Alder => call(
                program(bin, "taktvale-camp").arg("run").arg(path).arg(stop),
                Some(&load(&reference.join("common.json"))?),
                0,
            )?,
        };
        Ok(())
    };
    if matches!(game, Alder) {
        recovery::check_ack(&first, false)?;
        advance(after)?;
    }
    let suffix = read(&after["boundary"], &end["boundary"])?;
    ensure!(
        suffix["selected"] == *after && suffix["target"] == *end && suffix["outcome"] == "ready",
        "Wrong remaining work"
    );
    advance(end)?;
    let last = read(&end["boundary"], &end["boundary"])?;
    ensure!(
        last["outcome"] == "selected"
            && last["selected"] == *end
            && inventory(path)? == inventory(&reference.join("control"))?,
        "Independent recovery differs"
    );
    Ok(suffix["effects"].clone())
}
