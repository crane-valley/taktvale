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

fn scripts(meta: &Value) -> Result<BTreeMap<String, String>> {
    let mut scripts = BTreeMap::new();
    let id = identity(meta)?;
    let game = format!(r#"Port\game.tvg {id} Port\village.tvc"#);
    let pier = atom(
        meta["storehouse_name"]
            .as_str()
            .context("Missing storehouse name")?,
    )?;
    scripts.insert("Start.cmd".into(), cmd(&play(&game, "Voyage", None, false)));
    scripts.insert("Host.cmd".into(), cmd(&play(&game, "Voyage", None, true)));
    for slot in 2..=4 {
        scripts.insert(format!("Builder {slot}.cmd"),cmd(&format!(r#".\taktvale-alder.exe --fps 30 --light dusk join 127.0.0.1:42730 {slot} || goto fail"#)));
    }
    for (n, path) in meta["routes"]
        .as_array()
        .context("Missing guided routes")?
        .iter()
        .enumerate()
    {
        let name = format!("Guide {}", n + 1);
        scripts.insert(
            format!("{name}.cmd"),
            cmd(&play(&game, &name, Some(&guide(path)?), false)),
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
        "tools":[PLAYER,TOOL,CAMP,ALDER]});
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
