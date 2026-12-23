//! The same fresh campaign, session markers and verified expedition records
//! are readable by the stand-alone party host and the windowed player.
use super::*;

mod authored;
pub(super) mod binary;
pub(super) use authored::Source;

const BOOK: &str = "The Beacon Road";
const PLAYER: &str = "taktvale-bellback";
const PARTY: &str = "taktvale-party";

fn launcher(resume: bool, authored: bool) -> String {
    script(
        resume,
        authored.then_some(r#""Campaign""#),
        "--scene trail.json",
    )
}

fn script(resume: bool, source_args: Option<&str>, view: &str) -> String {
    let prefix = if resume { ".." } else { "." };
    let source = if resume { r#" --resume "%~dp0.""# } else { "" };
    let play = if let Some(book) = source_args {
        format!("  .\\taktvale-bellback.exe road play {book} \"%out%\" {view}{source} >nul\r\n")
    } else {
        let route = if resume { "ford,crown" } else { "spark" };
        format!(
            concat!(
                "if defined TAKTVALE_ROAD_REHEARSAL (\r\n",
                "  .\\taktvale-bellback.exe road practice \"The Beacon Road\" {} \"%out%\" --scene trail.json{} >nul\r\n",
                ") else (\r\n",
                "  .\\taktvale-bellback.exe road play \"The Beacon Road\" \"%out%\" --scene trail.json{} >nul\r\n",
                ")\r\n",
            ),
            route, source, source
        )
    };
    format!(
        concat!(
            "@echo off\r\nsetlocal DisableDelayedExpansion\r\ncd /d \"%~dp0{}\" || exit /b 1\r\n",
            "set \"RANDOM=\"\r\nset \"tries=0\"\r\n",
            ":choose_journey\r\nset /a \"tries+=1\" >nul\r\nif %tries% GTR 64 exit /b 1\r\n",
            "set \"out=Journey-%RANDOM%-%RANDOM%\"\r\n",
            "if exist \"%out%\" goto choose_journey\r\n",
            "echo Saving to %out%\r\n",
            "{}",
            "if errorlevel 1 (pause & exit /b 1)\r\n",
            "copy /b /-y \"Next journey.txt\" \"%out%\\Resume.cmd\" >nul || exit /b 1\r\n"
        ),
        prefix, play
    )
}

fn invoke(root: &Path, exe: &str, args: &[&str]) -> Result<Value> {
    let json = run(payload::client(root, exe)
        .current_dir(root)
        .env_remove("TAKTVALE_DXC")
        .args(args))?;
    Ok(serde_json::from_slice(&json)?)
}

pub(super) fn install(root: &Path, stage: &Path) -> Result<Value> {
    let sample = invoke(stage, PARTY, &["campaign", "new", BOOK])?;
    fs::copy(
        root.join("viewer/bellback/examples/trail.json"),
        stage.join("trail.json"),
    )?;
    fs::copy(
        root.join("viewer/bellback/examples/scout.json"),
        stage.join("scout.json"),
    )?;
    fs::copy(
        root.join("viewer/examples/playkit/BEACON-ROAD.md"),
        stage.join("README.md"),
    )?;
    fs::write(stage.join("Start.cmd"), launcher(false, false))?;
    fs::write(stage.join("Next journey.txt"), launcher(true, false))?;
    let start = invoke(
        stage,
        PLAYER,
        &["road", "inspect", BOOK, "--scene", "trail.json"],
    )?;
    ensure!(
        sample["head"] == start["head"] && start["board"]["selected"] == "spark",
        "Starting camp differs"
    );
    Ok(
        json!({"campaign":start["campaign"],"source":"The Beacon Road/campaign.json",
        "scene":"trail.json","launch":"Start.cmd","orders":"scout.json","tools":[PLAYER,PARTY]}),
    )
}

pub(super) fn exercise(dir: &Path, out: &Path, authored: bool) -> Result<()> {
    let book = if authored { authored::BOOK } else { BOOK };
    let check = authored::survey(dir, book)?;
    let route = if authored {
        let path = authored::route(&check)?;
        let kit: Value = serde_json::from_slice(&fs::read(dir.join("kit.json"))?)?;
        ensure!(
            kit["campaign"]["id"] == check["campaign"]
                && kit["campaign"]["rehearsal_route"] == path.join(","),
            "The installed campaign changed"
        );
        path
    } else {
        ensure!(
            check["ok"] == true && check["completed_paths"] == 2,
            "Sample route unavailable"
        );
        vec!["spark", "quarry", "crown"]
    };
    exercise_route(dir, out, Reference::Directory(book), &route)
}

enum Reference<'a> {
    Directory(&'a str),
    Book(&'a str, &'a str),
}

fn exercise_route(dir: &Path, out: &Path, source: Reference<'_>, route: &[&str]) -> Result<()> {
    let authored = !matches!(source, Reference::Directory(BOOK));
    let player = |op: &str, options: &[&str]| {
        let mut args = vec!["road", op];
        match source {
            Reference::Directory(book) => args.push(book),
            Reference::Book(id, _) => args.extend(["--book", binary::GAME, id]),
        }
        args.extend(options);
        match source {
            Reference::Directory(_) => args.extend(["--scene", "trail.json"]),
            Reference::Book(_, id) => args.extend(["--view", expedition::VIEW, id]),
        }
        if op == "drill" && !authored {
            args.extend(["--orders", "scout.json"]);
        }
        invoke(dir, PLAYER, &args)
    };
    let first = route[0];
    let all = route.join(",");
    let (before, after, turn) = if authored {
        (first, all.as_str(), 1)
    } else {
        ("spark,quarry", "quarry,crown", 1000)
    };
    let path = |name: &str| -> Result<String> {
        Ok(out
            .join(name)
            .to_str()
            .context("Expected UTF-8 path")?
            .to_owned())
    };
    let drill = path("connected seats")?;
    let crew = player("drill", &[first, &drill])?;
    let party = &crew["party"];
    ensure!(
        crew["deliveries"].as_array().is_some_and(|v| v.len() == 1)
            && party["traffic"]["receipts"] == 3
            && (authored || party["guests"][1]["submitted"] == 15),
        "The installed party could not complete the first delivery"
    );
    let start = Path::new(&drill);
    let save = fs::read(start.join("party.json"))?;
    for slot in 1..=3 {
        ensure!(
            save == fs::read(start.join(format!("seat-{slot}.json")))?,
            "The installed guest differs from the host"
        );
    }
    let leg = path(if authored {
        "first checkpoint"
    } else {
        "quarry checkpoint"
    })?;
    let result = path("resumed delivery")?;
    let control = path("direct rehearsal")?;
    let cut = player("practice", &[before, &leg, "--stop", &turn.to_string()])?;
    ensure!(cut["board"]["held_at"] == turn, "Missing checkpoint");
    let saved = player("practice", &[after, &result, "--resume", &leg])?;
    let complete = player("inspect", &["--resume", &result])?;
    let ledger = Path::new(&control).join("progress.json");
    let host = match source {
        Reference::Directory(book) => {
            invoke(dir, PARTY, &["campaign", "run", book, &all, &control])?
        }
        Reference::Book(id, _) => {
            fs::create_dir(&control)?;
            expedition::invoke(
                dir,
                expedition::TOOL,
                &[
                    "book",
                    "run",
                    binary::GAME,
                    id,
                    &all,
                    ledger.to_str().context("Expected a UTF-8 progress path")?,
                ],
            )?
        }
    };
    ensure!(
        host["complete"] == true
            && complete["head"] == host["head"]
            && saved["head"] == host["head"]
            && fs::read(Path::new(&result).join("progress.json"))? == fs::read(ledger)?,
        "Installed player and host disagree"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn journey_launchers_always_leave_the_source_intact() {
        for resume in [false, true] {
            let text = launcher(resume, false);
            let pick = text.find("Journey-%RANDOM%-%RANDOM%").unwrap();
            let retry = text
                .find(r#"if exist "%out%" goto choose_journey"#)
                .unwrap();
            assert!(text.find(":choose_journey").unwrap() < pick && pick < retry);
            assert!(text.contains("if %tries% GTR 64 exit /b 1"));
            assert!(retry < text.find("echo Saving to").unwrap());
            assert!(text.contains(r#"road play "The Beacon Road" "%out%" --scene trail.json"#));
            assert_eq!(text.contains(r#"--resume "%~dp0.""#), resume);
            assert!(text.contains("DisableDelayedExpansion"));
            assert!(text.contains("if errorlevel 1"));
        }
        assert!(matches!(
            request(&["--beacon-road".into(), "new-kit".into()]),
            Ok((_, Product::Road(None)))
        ));
    }
}
