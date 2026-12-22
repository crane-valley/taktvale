//! Direct command recording for the Fir Creek workload.
use crate::objects;
pub use crate::queue::RetireCpu;
pub use objects::MeshUploadCpu;
mod pipeline;
mod scene;
mod shadow;
use crate::{platform::Platform, surface::OUTPUT};
use anyhow::{Context, Result};
use pipeline::{Pass, Pipeline};
pub use scene::{
    Creek, DrawStats, Frame, Image, Material, MeasuredFrame, MeshDraw, PageWork, RenderOptions,
    Submission, Upload,
};
use serde_json::{Value, json};
pub(crate) use shadow::draw_shadow;
pub use shadow::{ShadowInput, ShadowOutput};
use std::time::Instant;
use windows::Win32::Graphics::Direct3D12::*;

include!(concat!(env!("OUT_DIR"), "/forest_dxil.rs"));

pub fn shader_identity() -> Result<Value> {
    serde_json::from_str(SHADER_MANIFEST).context("Invalid embedded shader manifest")
}

const PROGRAMS: [Pass; 20] = {
    use Pass::*;
    [
        Shadow,
        BounceSource,
        Gather,
        ReturnLight,
        Reflection,
        ReflectionSky,
        Scene,
        Sky,
        SimulateEffects,
        Embers,
        SpriteColour,
        Scatter,
        Finish,
        Film,
        Focus,
        Terrain,
        TerrainMirror,
        Plants,
        PlantsMirror,
        SolidShadow,
    ]
};

fn pipelines(
    device: &ID3D12Device,
    full: bool,
    temporal: bool,
    split_particles: bool,
    format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT,
) -> Result<Vec<Pipeline>> {
    let mut programs = Vec::with_capacity(PROGRAMS.len() + 1);
    for pass in PROGRAMS {
        anyhow::ensure!(
            pass as usize == programs.len(),
            "Unexpected pipeline slot for {pass:?}"
        );
        let pass = match pass {
            Pass::Scene if temporal => Pass::TrackProps,
            Pass::Terrain if temporal => Pass::TrackTerrain,
            Pass::Plants if temporal => Pass::TrackPlants,
            _ => pass,
        };
        programs.push(Pipeline::for_scene(
            device,
            pass,
            format,
            if full { 8 } else { 2 },
            split_particles,
        )?);
    }
    if full {
        programs.push(Pipeline::new(device, Pass::Shadow, format, 2)?);
    }
    Ok(programs)
}

pub(crate) fn validate_pipelines(platform: &Platform) -> Result<Value> {
    let start = Instant::now();
    let programs = pipelines(&platform.device, true, false, false, OUTPUT).inspect_err(|_| {
        if let Err(e) = platform.check_messages() {
            eprintln!("{e:#}");
        }
    })?;
    let create_us = start.elapsed().as_micros() as u64;
    let mut entries = vec![];
    for (i, p) in programs.iter().enumerate() {
        let pass = PROGRAMS
            .get(i)
            .map(|k| format!("{k:?}"))
            .unwrap_or_else(|| "FarShadow".into());
        let b = &p.bindings;
        // SAFETY: GetCachedBlob returns a COM-owned opaque driver blob. Query
        // its length only. The driver may decline to return a cached blob.
        let bytes = unsafe {
            p.state
                .GetCachedBlob()
                .ok()
                .map(|blob| blob.GetBufferSize())
        };
        // Give each root a readable name for validation and frame capture.
        let name: Vec<u16> = format!("Fir Creek {pass} root\0").encode_utf16().collect();
        // SAFETY: The slice stays alive for the whole call and has a trailing NUL.
        unsafe {
            p.root.SetName(windows::core::PCWSTR(name.as_ptr()))?;
        }
        entries.push(json!({"pass":pass,"cached_bytes":bytes,
            "camera":b.camera,"material":b.material,"srv_table":b.srv_table,"uav_table":b.uav_table,
            "srvs":b.srvs.len(),"uavs":b.uavs.len()}));
    }
    let warnings = platform.check_messages()?;
    let manifest = shader_identity()?;
    Ok(
        json!({"pipelines":entries,"create_us":create_us,"warnings":warnings,
        "source_sha256":manifest["combined_source"]["sha256"],"artifact_identity":manifest["artifact_identity"]}),
    )
}
