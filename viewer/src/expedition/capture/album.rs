//! Identical capture labels, metadata checks and pixel tolerances for all 3D players.
use super::{close, errors, read_pixels};
use crate::{
    director::Plan,
    gpu::{H, Mode, W},
    math::View,
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{fs::File, io::Read, path::Path};
const MODES: [(&str, Mode); 3] = [
    ("colour", Mode::Colour),
    ("depth", Mode::Depth),
    ("contact", Mode::Contact),
];

pub fn modes(plan: Option<&Plan>) -> &'static [(&'static str, Mode)] {
    if plan.is_some_and(|p| !p.diagnostics) {
        &MODES[..1]
    } else {
        &MODES
    }
}

pub fn manifest(path: &Path) -> Result<Value> {
    let mut bytes = vec![];
    File::open(path.join("capture.json"))?
        .take(262145)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 262144, "Manifest too large");
    let v: Value = serde_json::from_slice(&bytes)?;
    Plan::load(&v)?;
    ensure!(
        ["binary", "shader"].iter().all(|k| v[*k]
            .as_str()
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())))
            && ["name", "driver", "version", "backend"]
                .iter()
                .all(|k| v["adapter"][k].is_string()),
        "Missing capture provenance"
    );
    Ok(v)
}

pub fn compare_frames(
    a: &Path,
    b: &Path,
    left: &Value,
    right: &Value,
    portable: bool,
    cameras: &[(&str, View)],
) -> Result<()> {
    ensure!(
        left["translated_art"] == right["translated_art"],
        "Incompatible traversal artwork"
    );
    finish(measure(a, b, left, right, portable, cameras)?)
}

pub(super) fn finish(report: Value) -> Result<()> {
    println!("{report}");
    ensure!(report["pass"] == true, "Capture error exceeded tolerance");
    Ok(())
}

pub(super) fn measure(
    a: &Path,
    b: &Path,
    left: &Value,
    right: &Value,
    portable: bool,
    cameras: &[(&str, View)],
) -> Result<Value> {
    ensure!(
        close(&left["cameras"], &right["cameras"]),
        "Different cameras"
    );
    ensure!(
        left["version"] == right["version"]
            && left["director"] == right["director"]
            && left["size"] == right["size"]
            && left["shader"] == right["shader"]
            && left["presentation"] == right["presentation"]
            && left["water"] == right["water"]
            && left["geometry"] == right["geometry"]
            && left["characters"] == right["characters"],
        "Incompatible presentation options"
    );
    if !portable {
        ensure!(
            left["binary"] == right["binary"] && left["adapter"] == right["adapter"],
            "Strict repeat requires the same binary and adapter"
        );
    }
    let mut ok = true;
    let mut results = json!({});
    let plan = Plan::load(left)?;
    let size = plan.as_ref().map_or([W, H], Plan::size);
    let labels = if let Some(p) = &plan {
        p.labels()
    } else {
        cameras.iter().map(|&(k, _)| k.to_owned()).collect()
    };
    let modes = modes(plan.as_ref());
    let count = labels.len() * modes.len();
    for report in [left, right] {
        ensure!(
            report["images"]
                .as_object()
                .is_some_and(|obj| obj.len() == count),
            "Unexpected image count"
        );
    }
    for label in labels {
        for &(mode, _) in modes {
            let name = format!("{label}-{mode}.png");
            let x = read_pixels(&a.join(&name), &left["images"][&name], size)?;
            let y = read_pixels(&b.join(&name), &right["images"][&name], size)?;
            let (pass, mean, fraction) = errors(&x, &y, portable);
            results[&name] = json!({"mean":mean,"fraction":fraction,"pass":pass});
            ok &= pass;
        }
    }
    Ok(json!({"version":1,"portable":portable,"pass":ok,"images":results}))
}
