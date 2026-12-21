#[cfg(feature = "studio-ui")]
mod app;
mod diff;
#[cfg(feature = "studio-ui")]
mod editor;
#[cfg(feature = "studio-ui")]
mod icons;
#[cfg(feature = "studio-ui")]
mod ink;
#[cfg(feature = "studio-ui")]
mod input;
#[cfg(feature = "studio-ui")]
mod preview;
mod project;
mod proof;
mod shots;
mod sight;
#[cfg(all(test, feature = "studio-ui"))]
mod tests;
#[cfg(feature = "studio-ui")]
mod ui;
pub(crate) use project::Prop;
#[cfg(feature = "studio-ui")]
pub(crate) use proof::SCREEN;

use crate::{Game, math::*, mesh::*, play::Play, shell};
use anyhow::{Result, bail};
use project::{Garden, Project, Session, put, take};
use serde_json::{Value, json};
use std::path::Path;

pub(crate) fn decorate(props: &[Prop], m: &mut Mesh) {
    for &prop in props {
        let p = metres(prop.at, [0; 3]);
        if let Some(solid) = prop.solid() {
            let min = metres(solid.min, [0; 3]);
            let max = metres(solid.max, [0; 3]);
            m.block((min + max) * 0.5, max - min, 0x73695f, STONE);
            m.block(p - Y * 0.075, V(2.014, 0.151, 2.014), 0xd0bc92, STONE);
            m.halo(p + Y * 0.007, X, Z, 0.65, 0xf5be66, GOLD);
        } else {
            let tint = prop.kind.colour();
            for (y, h, r, b, c, k) in [
                (0., 0.09, 0.32, 0.31, 0x30505b, 19.),
                (0.09, 0.14, 0.29, 0.21, 0xf9bf6d, GOLD),
                (0.14, 0.26, 0.205, 0.173, 0x172e42, 19.),
                (0.26, 0.78, 0.21, 0.21, tint, GLOW),
                (0.78, 0.83, 0.27, 0.30, 0xf7b656, GOLD),
                (0.83, 1., 0.37, 0.07, 0x32495b, 19.),
                (1., 1.153, 0.068, 0.001, 0xfbb950, GOLD),
            ] {
                m.taper(p + Y * y, p + Y * h, [r, b], 8, c, k);
            }
            for i in 0..8 {
                let q = p + Z.offset(std::f32::consts::TAU * i as f32 / 8.) * 0.21;
                m.rod(q + Y * 0.251, q + Y * 0.79, 0.015, 0x441c15, WOOD);
            }
            m.light(p + Y * 0.541, 4.12, tint, 4.34);
        }
    }
}

fn example(name: &str) -> Result<Session> {
    Session::new(Project::example(match name {
        "lotus" => Garden::Lotus,
        "tor" => Garden::Tor,
        _ => bail!("Choose lotus or tor"),
    })?)
}

fn player(s: Session, smoke: bool) -> Result<()> {
    let mut game = Game::new(s.project.garden.base())?;
    game.room = s.track.room;
    game.play = Play::new(&game.room);
    game.props = s.project.props;
    game.start_light = Some(s.project.light as u8);
    shell::run(game, smoke)?;
    Ok(())
}
#[cfg(feature = "studio-ui")]
fn launch(s: Session) -> Result<Value> {
    use anyhow::Context;
    use std::{
        env, fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };
    let local = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    #[cfg(windows)]
    let root = local("LOCALAPPDATA");
    #[cfg(not(windows))]
    let root = local("XDG_STATE_HOME").or_else(|| local("HOME").map(|p| p.join(".local/state")));
    let parent = root
        .context("No local data folder. Use studio open PROJECT NEW_WORKSPACE")?
        .join("Taktvale")
        .join("Studio");
    fs::create_dir_all(&parent)?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    app::open(
        s,
        &parent.join(format!("session-{stamp}-{}", std::process::id())),
        false,
    )
}
fn schema() -> Value {
    let mut commands = vec![
        "new GARDEN NEW_FILE",
        "inspect PROJECT",
        "preview PROJECT PATCH",
        "apply PROJECT PATCH NEW_FILE",
        "export PROJECT NEW_DIR",
        "shot PROJECT NEW_DIR",
        "report PROJECT PATCH NEW_DIR",
        "frames PROJECT PLAN NEW_DIR",
        "sight PROJECT",
        "suggest PROJECT NEW_PATCH",
        "compare [--portable] DIR DIR",
        "play PROJECT",
        "smoke PROJECT",
    ];
    if cfg!(feature = "studio-ui") {
        commands.extend([
            "launch GARDEN",
            "render PROJECT NEW_DIR",
            "open PROJECT NEW_WORKSPACE",
            "exercise lotus NEW_WORKSPACE",
        ]);
    }
    json!({
        "version":1,"command":"taktvale-3d studio",
        "examples":["lotus","tor"],
        "limits":{"bytes":project::MAX_FILE,"props":project::MAX_PROPS,
            "beacons_plus_lamps":16,"absolute_metres":96,"patch_edits":64,
            "shots":8,"ticks":3600,"legs":128},
        "units_per_metre":4096,"camera_units":"metres","y":"up","tick":"zero-based input",
        "light":["day","dusk","night"],"kinds":["amber","jade","rose","stone"],
        "patch":{"version":1,"base":"revision from inspect","edits":[
            {"op":"light","light":"night"},
            {"op":"prop","prop":{"id":1,"kind":"jade","at":[5376,2048,28672]}},
            {"op":"seek","tick":112}
        ]},
        "operations":["seek","light","activate","camera","remove_camera","beacon","remove_beacon",
            "prop","remove_prop","leg","route"],
        "commands":commands,"studio_ui":cfg!(feature="studio-ui"),
        "frames":{"version":1,"frames":[{"tick":112},{"tick":250,"mode":"contact"},{"tick":278,"camera":"wind","mode":"depth"}]}
    })
}
fn execute(args: &[String]) -> Result<Value> {
    match args {
        [op] if op == "schema" => Ok(schema()),
        [op, a, b] if op == "compare" => proof::compare(Path::new(a), Path::new(b), false),
        [op, flag, a, b] if op == "compare" && flag == "--portable" => {
            proof::compare(Path::new(a), Path::new(b), true)
        }
        #[cfg(not(feature = "studio-ui"))]
        [op, ..] if matches!(op.as_str(), "launch" | "exercise" | "open" | "render") => {
            bail!("Build with --features studio-ui or use studio shot for a clean image")
        }
        #[cfg(feature = "studio-ui")]
        [op, name] if op == "launch" => launch(example(name)?),
        #[cfg(feature = "studio-ui")]
        [op, scene, out] if op == "exercise" && scene == "lotus" => {
            app::open(example(scene)?, Path::new(out), true)
        }
        [op, name, file] if op == "new" => {
            let s = example(name)?;
            put(Path::new(file), &s.project)?;
            Ok(s.report())
        }
        [op, path, rest @ ..] => {
            let mut s = Session::new(take(Path::new(path))?)?;
            match (op.as_str(), rest) {
                ("inspect", []) => {}
                #[cfg(feature = "studio-ui")]
                ("open", [dir]) => return app::open(s, Path::new(dir), false),
                ("preview", [patch]) => {
                    let before = s.project.clone();
                    s.patch(take(Path::new(patch))?)?;
                    return Ok(
                        json!({"version":1,"base":before.id(),"changes":diff::diff(&before,&s.project),
                        "result":s.report()}),
                    );
                }
                ("apply", [patch, file]) => {
                    s.patch(take(Path::new(patch))?)?;
                    put(Path::new(file), &s.project)?;
                }
                ("export", [dir]) => s.export(Path::new(dir))?,
                ("sight", []) => return sight::inspect(&s),
                ("suggest", [file]) => return sight::suggest(&s, Path::new(file)),
                ("shot", [dir]) => return shots::one(&s, Path::new(dir)),
                ("frames", [plan, dir]) => {
                    return shots::series(s, take(Path::new(plan))?, Path::new(dir));
                }
                ("report", [patch, dir]) => {
                    return shots::report(s, take(Path::new(patch))?, Path::new(dir));
                }
                #[cfg(feature = "studio-ui")]
                ("render", [dir]) => {
                    let ed = editor::Editor::new(s);
                    preview::Preview::new(&ed, None)?.save(&ed, Path::new(dir))?;
                    return Ok(ed.s.report());
                }
                ("play" | "smoke", []) => {
                    let report = s.report();
                    player(s, op == "smoke")?;
                    return Ok(report);
                }
                _ => bail!("Unknown command or arguments. See studio schema"),
            }
            Ok(s.report())
        }
        _ => bail!("See studio schema"),
    }
}
pub(crate) fn run(args: &[String]) -> Result<()> {
    match execute(args) {
        Ok(_) if args.first().is_some_and(|s| s == "smoke") => {}
        Ok(v) => println!("{v}"),
        Err(e) => {
            println!("{}", json!({"version":1,"error":e.to_string()}));
            return Err(e);
        }
    }
    Ok(())
}
