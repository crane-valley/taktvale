//! Bounded authoring checks and binary cooking. The CLI never writes the source or opens a window.
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeSet;
use std::{
    env,
    fs::File,
    io::{self, Read, Write},
    path::Path,
    process::ExitCode,
};
use taktvale_compound::{MAX_BYTES, Pose, Probe, Ray, Result, Rig, Walk, World, decode};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    version: u8,
    pose: Pose,
    end_pose: Option<Pose>,
    #[serde(default)]
    probes: Vec<NamedProbe>,
    #[serde(default)]
    walks: Vec<NamedWalk>,
    #[serde(default)]
    rays: Vec<NamedRay>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedProbe {
    id: String,
    probe: Probe,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedWalk {
    id: String,
    walk: Walk,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedRay {
    id: String,
    ray: Ray,
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("expected a regular file".into());
    }
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn report(data: &impl Serialize) -> Result<()> {
    let mut out = io::stdout().lock();
    serde_json::to_writer(&mut out, data).map_err(|e| e.to_string())?;
    out.write_all(b"\n").map_err(|e| e.to_string())
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    const HELP: &str = "taktvale-compound cook SOURCE_JSON NEW_TVCP | validate ASSET | (inspect|preview) ASSET REQUEST";
    match args.as_slice() {
        [op, source, target] if op == "cook" => {
            let bytes = read(Path::new(source))?;
            let rig = Rig::read_json(&bytes)?;
            let payload = rig.cook();
            let mut output = File::create_new(target).map_err(|e| e.to_string())?;
            output
                .write_all(&payload)
                .and_then(|()| output.sync_all())
                .map_err(|e| e.to_string())?;
            report(
                &json!({"format":"TVCP","version":1,"model":rig.indexed().model,
                "source_bytes":bytes.len(),"cooked_bytes":payload.len()}),
            )
        }
        [op, asset] if op == "validate" => {
            let rig = Rig::read(&read(Path::new(asset))?)?;
            let a = rig.indexed();
            report(
                &json!({"version":1,"model":a.model,"bodies":a.bodies.len(),"parts":a.parts.len(),
                "shapes":a.bodies.iter().map(|b|b.shapes.len()).sum::<usize>(),"joints":a.joints.len(),
                "bones":a.bodies.iter().map(|b|&b.bone).collect::<Vec<_>>() }),
            )
        }
        [op, asset, request] if op == "inspect" || op == "preview" => {
            let rig = Rig::read(&read(Path::new(asset))?)?;
            let req: Request = decode(&read(Path::new(request))?)?;
            if req.version != 1
                || req.probes.len() > 64
                || req.walks.len() > 16
                || req.rays.len() > 64
            {
                return Err("request version or count exceeds limits".into());
            }
            let mut ids = BTreeSet::new();
            for id in req
                .probes
                .iter()
                .map(|p| &p.id)
                .chain(req.walks.iter().map(|w| &w.id))
                .chain(req.rays.iter().map(|r| &r.id))
            {
                if !ids.insert(id)
                    || id.is_empty()
                    || id.len() > 48
                    || !id.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'
                    })
                {
                    return Err("invalid or repeated query identifier".into());
                }
            }
            let mut world = World::default();
            let id = &rig.indexed().model;
            world.place(id, &rig, &req.pose)?;
            let track = req
                .end_pose
                .as_ref()
                .map(|end| rig.transition(&req.pose, end))
                .transpose()?;
            let mut probes = Vec::new();
            for p in &req.probes {
                let q = world.probe(p.probe).map_err(|e| format!("{}: {e}", p.id))?;
                let mut row = json!({"id":p.id,"query":q});
                if let Some(t) = &track {
                    row["crossings"] =
                        json!(t.probe(p.probe).map_err(|e| format!("{}: {e}", p.id))?);
                }
                probes.push(row);
            }
            let mut rays = Vec::new();
            for r in &req.rays {
                let t = world.trace(r.ray).map_err(|e| format!("{}: {e}", r.id))?;
                rays.push(json!({"id":r.id,"trace":t}));
            }
            let mut walks = Vec::new();
            for w in &req.walks {
                let t = world.walk(w.walk).map_err(|e| format!("{}: {e}", w.id))?;
                walks.push(json!({"id":w.id,"walk":w.walk,"travel":t}));
            }
            let data = json!({"version":1,"model":id,"regions":world.occupied_cells(),
                "shapes":world.shapes().collect::<Vec<_>>(),"joints":world.joint_pairs(id),
                "probes":probes,"walks":walks,"rays":rays});
            if op == "inspect" {
                return report(&data);
            }
            if req.walks.is_empty() {
                return Err("preview needs at least one traveler path".into());
            }
            let content = data.to_string().replace('<', "\\u003c");
            let html = include_str!("preview.html").replace("@DATA@", &content);
            io::stdout()
                .lock()
                .write_all(html.as_bytes())
                .map_err(|e| e.to_string())
        }
        _ => Err(HELP.into()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", json!({"error":e}));
            ExitCode::FAILURE
        }
    }
}
