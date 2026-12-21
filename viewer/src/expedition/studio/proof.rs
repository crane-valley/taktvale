use super::project::{Session, put, take};
use crate::{
    capture::{close, digest, errors, read_pixels},
    gpu::{Gpu, H, Mode, W},
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path};

pub const SCREEN: [u32; 2] = [1600, 960];
pub fn record(
    s: &Session,
    mode: Mode,
    gpu: &Gpu,
    out: &Path,
    scene: &[u8],
    panel: Option<&[u8]>,
) -> Result<()> {
    let info = &gpu.info;
    let mut look = crate::lighting::get();
    look.light = s.project.light as u8;
    look.clean = true;
    let mut record = json!({
        "version":if panel.is_some(){1}else{2},"project":s.project.id(),"mode":format!("{mode:?}"),"size":[W,H],
        "lens":s.view()?.record(),"presentation":look.record(),"water":gpu.water_view(),
        "geometry":gpu.stream_view(),"characters":crate::rig::identity(),
        "binary":digest(&fs::read(std::env::current_exe()?)?),
        "shader":digest(crate::gpu::SOURCE.as_bytes()),
        "adapter":{"name":info.name,"driver":info.driver,"version":info.driver_info,"backend":format!("{:?}",info.backend)},
        "view":digest(scene)
    });
    if let Some(data) = panel {
        record["studio"] = json!(digest(data));
        record["panel_shader"] = json!(digest(include_bytes!("../gpu/panel.wgsl")));
    }
    put(&out.join("render.json"), &record)
}
struct Checked {
    meta: Value,
    pixels: Vec<u8>,
}
fn checked(path: &Path) -> Result<Checked> {
    let meta: Value = take(&path.join("render.json"))?;
    let s = Session::new(take(&path.join("project.json"))?)?;
    let has_panel = meta["version"] == 1;
    let hash = |k: &str| {
        meta[k]
            .as_str()
            .is_some_and(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    ensure!(
        (has_panel || meta["version"] == 2)
            && meta["project"] == s.project.id()
            && meta["size"] == json!([W, H])
            && matches!(meta["mode"].as_str(), Some("Colour" | "Depth" | "Contact"))
            && meta["presentation"]["light"] == json!(s.project.light)
            && meta["presentation"]["hud"] == false
            && hash("binary")
            && hash("shader")
            && if has_panel {
                hash("panel_shader") && hash("studio")
            } else {
                meta.get("panel_shader").is_none() && meta.get("studio").is_none()
            }
            && ["name", "driver", "version", "backend"]
                .iter()
                .all(|k| meta["adapter"][k].is_string())
            && close(&meta["lens"], &s.view()?.record()),
        "Invalid studio render metadata"
    );
    ensure!(
        s.report() == take::<Value>(&path.join("report.json"))?
            && s.project.cameras == take(&path.join("cameras.json"))?
            && *s.track.room.scene() == take(&path.join("room.json"))?,
        "Studio export differs from replay"
    );
    if has_panel {
        read_pixels(&path.join("studio.png"), &meta["studio"], SCREEN)?;
    }
    let pixels = read_pixels(&path.join("view.png"), &meta["view"], [W, H])?;
    Ok(Checked { meta, pixels })
}
pub fn compare(a: &Path, b: &Path, portable: bool) -> Result<Value> {
    let (a, b) = (checked(a)?, checked(b)?);
    let (left, right) = (&a.meta, &b.meta);
    ensure!(
        [
            "project",
            "mode",
            "presentation",
            "shader",
            "water",
            "characters",
            "geometry"
        ]
        .iter()
        .all(|k| left[*k] == right[*k])
            && close(&left["lens"], &right["lens"]),
        "Different project, view or presentation"
    );
    if !portable {
        ensure!(
            ["version", "adapter", "binary", "panel_shader", "studio"]
                .iter()
                .all(|k| left[*k] == right[*k]),
            "Strict repeat requires the same binary, adapter and editor pixels"
        );
    }
    let (ok, mean, outliers) = errors(&a.pixels, &b.pixels, portable);
    ensure!(
        ok,
        "Different view pixels, mean {mean}, outliers {outliers}"
    );
    Ok(
        json!({"version":1,"revision":left["project"],"portable":portable,
        "editor_pixels_compared":!portable&&left["version"]==1,"view_mean":mean,"view_outliers":outliers}),
    )
}
