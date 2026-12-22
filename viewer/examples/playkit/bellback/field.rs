//! Rebuild the extracted four-seat project with the installed player.
use super::*;

const FOLDER: &str = "Cinder Bend";
const TASKS: [(&str, &str); 4] = [
    ("Play", "--project Source play Run-%RANDOM%-%RANDOM%.json"),
    ("Watch", "--project Source watch"),
    ("Album", "--project Source album Album-%RANDOM%-%RANDOM%"),
    ("Build", "project build Source %out%"),
];

fn launcher(name: &str, command: &str) -> String {
    let mut cmd = String::from(
        "@echo off\r\nsetlocal DisableDelayedExpansion\r\ncd /d \"%~dp0\" || exit /b 1\r\nset \"RANDOM=\"\r\n",
    );
    if name == "Build" {
        cmd.push_str("set \"out=Build-%RANDOM%-%RANDOM%\"\r\n");
    }
    cmd.push_str(&format!("..\\{EXE}.exe {command} >nul\r\n"));
    if name == "Build" {
        cmd.push_str(
            "if errorlevel 3 (echo Check the goals in %out%\\index.html & pause & exit /b 3)\r\n",
        );
    }
    cmd.push_str("if errorlevel 1 (pause & exit /b 1)\r\n");
    if name == "Build" {
        cmd.push_str("echo Open %out%\\index.html for the route and goals.\r\npause\r\n");
    }
    cmd
}

fn request(root: &Path, args: &[&str]) -> Result<Value> {
    let data = run(payload::client(root, EXE)
        .current_dir(root.join(FOLDER))
        .args(args)
        .env_remove("TAKTVALE_DXC"))?;
    Ok(serde_json::from_slice(&data)?)
}

pub(super) fn install(root: &Path, stage: &Path) -> Result<Value> {
    let dir = stage.join(FOLDER);
    fs::create_dir(&dir)?;
    fs::copy(
        root.join("viewer/examples/playkit/CINDER.md"),
        dir.join("README.md"),
    )?;
    for (name, command) in TASKS {
        fs::write(dir.join(format!("{name}.cmd")), launcher(name, command))?;
    }
    let new = request(stage, &["project", "new", "Source"])?;
    let check = request(stage, &["project", "build", "Source", "Reference"])?;
    ensure!(
        new["inputs"] == check["inputs"] && check["ok"] == true,
        "Project template failed"
    );
    Ok(
        json!({"source":"Cinder Bend/Source","report":"Cinder Bend/Reference/report.json",
        "trace":check["take"]["trace"]}),
    )
}

pub(super) fn exercise(dir: &Path, out: &Path) -> Result<()> {
    let proof = request(dir, &["project", "verify", "Reference"])?;
    let test = out.join("rebuilt trail");
    let built = request(
        dir,
        &[
            "project",
            "build",
            "Source",
            test.to_str().context("UTF-8 output")?,
        ],
    )?;
    ensure!(
        built == proof && proof["take"]["expedition_end"] == 1663 && proof["ok"] == true,
        "Rebuilt field guide differs from the shipped reference"
    );
    let inspect = request(dir, &["--project", "Source", "inspect", "first-hit"])?;
    ensure!(
        inspect["take"] == proof["take"]
            && inspect["boundary"] == 917
            && inspect["world_tick"] == "9007199254741907",
        "Source and exported project differ"
    );
    for (name, command) in TASKS {
        ensure!(
            fs::read_to_string(dir.join(FOLDER).join(format!("{name}.cmd")))?
                == launcher(name, command),
            "Changed field launcher"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launchers_follow_the_editable_source_and_leave_the_reference_alone() {
        for (name, command) in TASKS {
            let cmd = launcher(name, command);
            assert!(cmd.contains("..\\taktvale-bellback.exe "));
            assert!(cmd.contains("Source") && !cmd.contains("Reference"));
            assert_eq!(cmd.contains("%RANDOM%"), name != "Watch");
            assert!(cmd.contains("if errorlevel 1"));
            assert_eq!(cmd.contains("if errorlevel 3"), name == "Build");
        }
    }
}
