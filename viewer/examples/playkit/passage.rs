//! An editable route and a closed village. Only fixed filenames, checked
//! identifiers and generated folder names enter the command scripts.
use super::*;
use crate::expedition::{TOOL, identity, invoke};
use std::ffi::OsStr;

const PLAYER: &str = "taktvale-bellback";
const CAMP: &str = "taktvale-camp";
const ALDER: &str = "taktvale-alder";
const GAME: &str = "Port/game.tvg";

pub(super) struct Source {
    brief: PathBuf,
    pier: String,
    route: PathBuf,
    scene: PathBuf,
}

fn atom(s: &str) -> Result<&str> {
    ensure!(
        !s.is_empty()
            && s.len() <= 32
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')),
        "Expected a simple identifier"
    );
    Ok(s)
}

impl Source {
    pub(super) fn new(
        brief: PathBuf,
        pier: &OsStr,
        route: PathBuf,
        scene: PathBuf,
    ) -> Result<Self> {
        let pier = atom(pier.to_str().context("Expected a storehouse name")?)?.to_owned();
        Ok(Self {
            brief,
            pier,
            route,
            scene,
        })
    }
}

fn cmd(body: &str) -> String {
    format!(
        r#"@echo off
setlocal DisableDelayedExpansion
cd /d "%~dp0" || exit /b 1
{body}
exit /b 0
:fail
if not defined TAKTVALE_NO_OPEN pause
exit /b 1
"#
    )
    .replace('\n', "\r\n")
}

fn play(game: &str, save: &str, guide: Option<&str>, host: bool) -> String {
    let guided = guide.map(|g| format!(" --guide {g}")).unwrap_or_default();
    let enter = if host {
        "rehost 127.0.0.1:42730"
    } else {
        "resume"
    };
    format!(
        r#".\taktvale-bellback.exe road passage {game} "{save}"{guided} >nul || goto fail
if not exist "{save}\Home\cargo.json" exit /b 0
if defined TAKTVALE_NO_OPEN exit /b 0
.\taktvale-alder.exe --fps 30 --light dusk {enter} "{save}\Home\Village" || goto fail"#
    )
}

fn guide(path: &Value) -> Result<String> {
    let legs = path.as_array().context("Missing chapter list")?;
    ensure!(
        !legs.is_empty() && legs.len() <= 8,
        "Expected a playable route"
    );
    Ok(legs
        .iter()
        .map(|leg| atom(leg.as_str().context("Expected a chapter name")?))
        .collect::<Result<Vec<_>>>()?
        .join(","))
}

fn crew(game: &str, route: &str) -> String {
    cmd(&format!(
        r#"echo Crew route {route}
echo Start a Sailor for each other seat when the host is ready.
echo Reopen this launcher for the next chapter.
if defined TAKTVALE_NO_OPEN goto drill
set "seats=2"
if exist "Voyage\Home\cargo.json" goto sail
"%SystemRoot%\System32\choice.exe" /C 234 /N /M "Players including you [2, 3, 4]? "
if errorlevel 4 goto fail
if not errorlevel 1 exit /b 0
if errorlevel 3 (set "seats=4") else if errorlevel 2 set "seats=3"
:sail
.\taktvale-bellback.exe road passage {game} Voyage --host {route} %seats% >nul || goto fail
if not exist "Voyage\Home\cargo.json" exit /b 0
goto village
:drill
.\taktvale-bellback.exe road passage {game} Voyage --drill {route} >nul || goto fail
exit /b 0
:village
.\taktvale-alder.exe --fps 30 --light dusk rehost 127.0.0.1:42730 "Voyage\Home\Village" || goto fail"#
    ))
}

fn sailor(game: &str, builder: u8) -> String {
    let seat = builder - 1;
    cmd(&format!(
        r#"if exist "Voyage\Home\cargo.json" goto village
if defined TAKTVALE_NO_OPEN goto guide
.\taktvale-bellback.exe road passage {game} Voyage --join {seat} >nul || goto fail
exit /b 0
:guide
.\taktvale-bellback.exe road passage {game} Voyage --join {seat} --guide >nul || goto fail
exit /b 0
:village
if defined TAKTVALE_NO_OPEN exit /b 0
.\taktvale-alder.exe --fps 30 --light dusk join 127.0.0.1:42730 {builder} || goto fail"#
    ))
}

fn second_voyage() -> String {
    cmd(&format!(
        r#"if exist "TidePort\game.id" goto sail
if not exist "Voyage\Home\cargo.json" (
  echo Return from Copper Wake using Start or Crew first.
  goto fail
)
echo Close the village. Leave three timber and two fruit at the pier.
.\taktvale-bellback.exe road refit "Voyage\Home\Village" 10000 Source\kiln-tide.json --scene Source\kiln-scene.json --depart TidePort >nul
if errorlevel 1 (
  echo Could not set sail. Check storage, close any host and use a fresh port.
  goto fail
)
:sail
if defined TAKTVALE_NO_OPEN exit /b 0
{}"#,
        play("--port TidePort", "Tide", None, false)
    ))
}

fn scripts(meta: &Value) -> Result<BTreeMap<String, String>> {
    let mut scripts = BTreeMap::new();
    let id = identity(meta)?;
    let game = format!(r#"Port\game.tvg {id} Port\village.tvc"#);
    let pier = atom(
        meta["storehouse_name"]
            .as_str()
            .context("Missing storehouse name")?,
    )?;
    if meta["quay_examples"] == true {
        scripts.insert("Second voyage.cmd".into(), second_voyage());
    }
    scripts.insert("Start.cmd".into(), cmd(&play(&game, "Voyage", None, false)));
    scripts.insert("Host.cmd".into(), cmd(&play(&game, "Voyage", None, true)));
    for slot in 2..=4 {
        scripts.insert(format!("Sailor {slot}.cmd"), sailor(&game, slot));
        scripts.insert(format!("Builder {slot}.cmd"),cmd(&format!(r#".\taktvale-alder.exe --fps 30 --light dusk join 127.0.0.1:42730 {slot} || goto fail"#)));
    }
    for (n, path) in meta["routes"]
        .as_array()
        .context("Missing guided routes")?
        .iter()
        .enumerate()
    {
        let legs = guide(path)?;
        scripts.insert(format!("Crew {}.cmd", n + 1), crew(&game, &legs));
        let name = format!("Guide {}", n + 1);
        scripts.insert(
            format!("{name}.cmd"),
            cmd(&play(&game, &name, Some(&legs), false)),
        );
    }
    scripts.insert("Try edits.cmd".into(),cmd(&format!(r#"set "RANDOM="
set "out=Edit-%RANDOM%-%RANDOM%"
mkdir "%out%" || goto fail
.\taktvale-bellback.exe road outfit Source\settlement.json {pier} Source\route.json "%out%\Port" --scene Source\scene.json || goto fail
copy /b /-y "Resume.txt" "%out%\Resume.cmd" >nul || goto fail
if defined TAKTVALE_NO_OPEN exit /b 0
call "%out%\Resume.cmd" || goto fail"#)));
    scripts.insert(
        "Resume.txt".into(),
        cmd(&format!(
            "cd .. || goto fail\n{}",
            play(r#"--port "%~dp0Port""#, r#"%~dp0Voyage"#, None, false)
        )),
    );
    Ok(scripts)
}

pub(super) fn install(
    root: &Path,
    dir: &Path,
    out: &Path,
    source: Option<Source>,
) -> Result<Value> {
    let sample = source.is_none();
    let source = source.unwrap_or_else(|| Source {
        brief: root.join("action/examples/copper-quay.json"),
        pier: "pier".into(),
        route: root.join("action/examples/copper-wake.json"),
        scene: root.join("viewer/bellback/examples/trail.json"),
    });
    let src = dir.join("Source");
    fs::create_dir(&src)?;
    fs::write(
        src.join("settlement.json"),
        payload::bounded(&source.brief, 131072)?,
    )?;
    fs::write(
        src.join("route.json"),
        payload::bounded(&source.route, 16384)?,
    )?;
    fs::write(src.join("scene.json"), payload::scene(&source.scene)?)?;
    if sample {
        for name in ["quay-lodge.json", "quay-fires.json", "kiln-tide.json"] {
            fs::copy(root.join("action/examples").join(name), src.join(name))?;
        }
        fs::write(
            src.join("kiln-scene.json"),
            payload::scene(&root.join("viewer/bellback/examples/kiln-tide.json"))?,
        )?;
        fs::copy(
            root.join("viewer/bellback/examples/kiln-sight.json"),
            src.join("kiln-sight.json"),
        )?;
        fs::copy(root.join("viewer/cameras/quay.json"), src.join("quay.json"))?;
    }
    let build = out.join("departure");
    let report = invoke(
        dir,
        PLAYER,
        &[
            "road",
            "outfit",
            "Source/settlement.json",
            &source.pier,
            "Source/route.json",
            build.to_str().context("Expected a UTF-8 build path")?,
            "--scene",
            "Source/scene.json",
        ],
    )?;
    let id = identity(&report["game"])?;
    let port = dir.join("Port");
    fs::create_dir(&port)?;
    for name in ["game.id", "game.tvg", "village.tvc"] {
        fs::copy(build.join(name), port.join(name))?;
    }
    let mut routes = vec![];
    for (index, route) in report["paths"]
        .as_array()
        .context("Missing guide")?
        .iter()
        .take(4)
        .enumerate()
    {
        ensure!(
            route["complete"] == true && route["issue"].is_null(),
            "The guide could not return"
        );
        let path = guide(&route["path"])?;
        invoke(
            dir,
            TOOL,
            &[
                "book",
                "atlas",
                GAME,
                id,
                &path,
                &format!("Guide {}.html", index + 1),
            ],
        )?;
        routes.push(&route["path"]);
    }
    ensure!(!routes.is_empty(), "Expected a winning route");
    let meta = json!({"title":report["title"],"campaign":report["campaign"],"file_blake3_256":id,
        "storehouse_name":source.pier,"settlement":report["settlement"],"routes":routes,"launch":"Start.cmd",
        "crew":{"first":"Crew 1.cmd","guests":["Sailor 2.cmd","Sailor 3.cmd","Sailor 4.cmd"]},
        "quay_examples":sample,"tools":[PLAYER,TOOL,CAMP,ALDER]});
    for (name, text) in scripts(&meta)? {
        fs::write(dir.join(name), text)?;
    }
    fs::copy(root.join("docs/passage-kit.md"), dir.join("README.md"))?;
    Ok(meta)
}

pub(super) fn exercise(dir: &Path, out: &Path) -> Result<()> {
    let kit: Value = serde_json::from_slice(&fs::read(dir.join("kit.json"))?)?;
    let meta = &kit["passage"];
    for (name, content) in scripts(meta)? {
        ensure!(
            fs::read_to_string(dir.join(name))? == content,
            "Changed launcher"
        );
    }
    let id = identity(meta)?;
    ensure!(
        fs::read(dir.join("Port/game.id"))? == id.as_bytes(),
        "Different game ID"
    );
    let plan = invoke(
        dir,
        ALDER,
        &["inspect", "end", "--brief", "Source/settlement.json"],
    )?;
    ensure!(
        plan["cursor"] == meta["settlement"]["inputs"],
        "Different starting village"
    );
    for (index, path) in meta["routes"]
        .as_array()
        .context("Missing guides")?
        .iter()
        .enumerate()
    {
        let save = out.join(format!("check route {}", index + 1));
        let name = save.to_str().context("Expected a UTF-8 path")?;
        let guide = guide(path)?;
        let status = invoke(
            dir,
            PLAYER,
            &["road", "passage", "--port", "Port", name, "--status"],
        )?;
        ensure!(
            status["board"]["selected"] == path[0]
                && status["lobby"].is_null()
                && !save.try_exists()?,
            "Unexpected initial chapter"
        );
        let play = invoke(
            dir,
            PLAYER,
            &[
                "road",
                "passage",
                GAME,
                id,
                "Port/village.tvc",
                name,
                "--guide",
                &guide,
            ],
        )?;
        let again = invoke(dir, PLAYER, &["road", "passage", "--port", "Port", name])?;
        let home = save.join("Home/Village");
        let view = invoke(dir, CAMP, &["inspect", home.to_str().unwrap()])?;
        ensure!(
            play["complete"] == true
                && play["campaign"] == meta["campaign"]
                && play["home"]["published"] == true
                && again["home"]["published"] == false
                && play["home"]["receipt"] == again["home"]["receipt"]
                && again["home"]["tip"] == view["tip"]
                && view["tip"] == play["home"]["receipt"]["next_tip"]
                && view["world"]["ledger"]["balanced"] == true,
            "Could not verify the return from {guide}"
        );
        if meta["quay_examples"] == true {
            let plan = invoke(
                dir,
                CAMP,
                &["extend", home.to_str().unwrap(), "Source/quay-lodge.json"],
            )?;
            ensure!(
                plan["after"]["ledger"]["balanced"] == true && plan["tip"] == view["tip"],
                "Cannot preview a lodge after {guide}"
            );
            let refit = [
                "road",
                "refit",
                home.to_str().unwrap(),
                "10000",
                "Source/kiln-tide.json",
                "--scene",
                "Source/kiln-scene.json",
            ];
            let next = invoke(dir, PLAYER, &refit)?;
            ensure!(
                next["ok"] == true
                    && next["published"] == false
                    && next["settlement"]["tip"] == view["tip"]
                    && next["completed_paths"] == 2,
                "Cannot sail from {guide}"
            );
            if index == 0 {
                let port = out.join("camera check");
                let issue = [
                    "--publish",
                    next["preview_id"].as_str().context("Missing refit ID")?,
                    port.to_str().context("Expected a UTF-8 path")?,
                ];
                let product = invoke(dir, PLAYER, &[&refit[..], &issue].concat())?;
                let proof = invoke(
                    dir,
                    PLAYER,
                    &[
                        "--game",
                        port.join("game.tvg").to_str().unwrap(),
                        identity(&product["game"])?,
                        "--route",
                        "kiln",
                        "sight-check",
                        "Source/kiln-sight.json",
                    ],
                )?;
                ensure!(
                    proof["before_ok"] == true && proof["written"] == false,
                    "Check the sample shots"
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn metadata() -> Value {
        json!({"storehouse_name":"pier","file_blake3_256":"a3".repeat(32),
           "routes":[["ferry","grove"],["ferry","cliff"]],"title":"& unsafe.cmd"})
    }

    #[test]
    fn scripts_exclude_free_form_text_and_validate_each_argument() -> Result<()> {
        let meta = metadata();
        let all = scripts(&meta)?;
        assert!(
            all.values()
                .all(|v| !v.contains("unsafe.cmd") && v.ends_with("\r\n"))
        );
        assert!(all["Guide 1.cmd"].contains(r#""Guide 1" --guide ferry,grove"#));
        assert!(all["Guide 2.cmd"].contains(r#""Guide 2" --guide ferry,cliff"#));
        assert!(all["Host.cmd"].contains(r#"rehost 127.0.0.1:42730 "Voyage\Home\Village""#));
        assert!(all["Crew 1.cmd"].contains("Voyage --host ferry,grove %seats%"));
        assert!(all["Crew 2.cmd"].contains("Voyage --drill ferry,cliff"));
        for n in 2..=4 {
            let join = &all[&format!("Sailor {n}.cmd")];
            assert!(join.contains(&format!(" --join {} ", n - 1)));
            assert!(join.contains(&format!("join 127.0.0.1:42730 {n} ")));
        }
        assert!(!all.contains_key("Second voyage.cmd"));
        let mut standard = metadata();
        standard["quay_examples"] = json!(true);
        let launchers = scripts(&standard)?;
        let tide = &launchers["Second voyage.cmd"];
        assert!(tide.contains(r#"road refit "Voyage\Home\Village" 10000 Source\kiln-tide.json --scene Source\kiln-scene.json"#));
        assert!(tide.contains(r#"--port TidePort "Tide""#));
        assert!(!tide.contains("unsafe.cmd"));
        for field in ["file_blake3_256", "storehouse_name", "routes"] {
            let mut broken = metadata();
            if field == "routes" {
                broken[field][0][0] = json!("ferry&cmd");
            } else {
                broken[field] = json!("name%VARIABLE%");
            }
            assert!(scripts(&broken).is_err());
        }
        Ok(())
    }

    #[test]
    fn a_packager_can_supply_a_brief_storehouse_outline_and_view() -> Result<()> {
        let args = |xs: &[&str]| xs.iter().map(std::ffi::OsString::from).collect::<Vec<_>>();
        assert!(matches!(
            request(&args(&["--copper-wake", "A Kit"]))?.1,
            Product::Passage(None)
        ));
        let custom = [
            "--passage",
            "Water mill/village.json",
            "wharf",
            "outbound.json",
            "--scene",
            "lights.json",
            "Delivery",
        ];
        assert!(matches!(
            request(&args(&custom))?.1,
            Product::Passage(Some(_))
        ));
        for bad in ["", "--scene", "a\r\nstart", "%1", "name & del"] {
            let mut altered = custom;
            altered[2] = bad;
            assert!(request(&args(&altered)).is_err());
        }
        assert!(request(&args(&custom[..6])).is_err());
        Ok(())
    }
}
