use super::super::replay::request;
use super::*;

fn program(bin: &Path, name: &str) -> Command {
    Command::new(bin.join(format!("{name}{}", env::consts::EXE_SUFFIX)))
}

pub(super) fn export(bin: &Path, world: &Path) -> Result<String> {
    let copy = tempfile::tempdir()?;
    for name in inventory(world)?.keys() {
        ensure!(!name.contains('/'), "Unexpected nested world file");
        fs::copy(world.join(name), copy.path().join(name))?;
    }
    recovery::export(program(bin, "taktvale-camp"), copy.path())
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
    let reply = match route {
        Route::Common => call(
            cli.args(["project", "check"]),
            Some(&request(game, &source)),
            0,
        )?,
        Route::Native => {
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
    let stored = &recovery["interrupted"];
    let end = &recovery["end"];
    let first = read(&recovery["before"]["boundary"], &stored["boundary"])?;
    ensure!(
        first["outcome"] == "selected" && first["selected"] == *stored,
        "Different interruption"
    );
    let advance = |to: &Value| -> Result<()> {
        let stop = to["boundary"]
            .as_u64()
            .context("Expected an absolute stop")?
            .to_string();
        call(
            program(bin, "taktvale-camp").arg("run").arg(path).arg(stop),
            Some(&load(&reference.join("common.json"))?),
            0,
        )?;
        Ok(())
    };
    let suffix = read(&stored["boundary"], &end["boundary"])?;
    ensure!(
        suffix["selected"] == *stored && suffix["target"] == *end && suffix["outcome"] == "ready",
        "Wrong remaining work"
    );
    advance(end)?;
    let last = read(&end["boundary"], &end["boundary"])?;
    ensure!(
        last["outcome"] == "selected"
            && last["selected"] == *end
            && export(bin, path)? == recovery["export_sha256"],
        "Independent recovery differs"
    );
    Ok(suffix["effects"].clone())
}
