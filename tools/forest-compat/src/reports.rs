//! Strict, same-device shadow regression check for three local captures.
use crate::{DEPTH_BYTES, depth::Depth, hash};
use crate::{
    archive::{Pack, STRIDE},
    shadow::Control,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs::File, io::Read, path::Path};

const CASES: [&str; 4] = ["full-calm", "full-gust", "lean-calm", "lean-gust"];

fn load(dir: &Path) -> Result<Value> {
    let path = dir.join("report.json");
    let mut bytes = Vec::new();
    let file = File::open(path)?;
    ensure!(file.metadata()?.is_file(), "Expected a report file");
    file.take(1_048_577).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 1_048_576, "Oversized shadow report");
    let r: Value = serde_json::from_slice(&bytes)?;
    ensure!(
        r["version"] == 1
            && r["raster"]["size"] == json!([1024, 1024])
            && r["raster"]["format"] == "Depth32Float"
            && r["raster"]["alpha_cutoff"] == 0.48
            && r["raster"]["tile_anisotropy"] == json!({"full":8,"lean":2}),
        "Expected the 1024-square Fir Creek D32 workload"
    );
    Ok(r)
}

fn digest(value: &Value) -> Result<&str> {
    value
        .as_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .context("Missing or invalid digest")
}

fn same(base: &Value, r: &Value, paths: &[&str]) -> Result<()> {
    for path in paths {
        let field = base
            .pointer(path)
            .filter(|x| !x.is_null())
            .with_context(|| format!("Missing {path}"))?;
        ensure!(r.pointer(path) == Some(field), "Different {path}");
    }
    Ok(())
}

fn inputs(pack: &Pack, reports: &[Value; 3]) -> Result<()> {
    let page = pack
        .index
        .models
        .get("fir-0")
        .and_then(|m| m.levels.get(1))
        .context("Missing medium fir")?;
    let g = page.groups.get(3).context("Missing sprays group")?;
    ensure!(g.material == "sprays", "Expected the sprays group");
    let data = pack.geometry(page)?;
    let start = page.groups[..3].iter().map(|g| g.bytes()).sum::<usize>();
    let (vertices, indices) = data[start..start + g.bytes()].split_at(g.vertices as usize * STRIDE);
    let root = &reports[0]["workload"];
    let mesh = &root["mesh"];
    ensure!(
        root["directory_sha256"] == pack.digest
            && mesh["model"] == "fir-0"
            && mesh["level"] == 1
            && mesh["group"] == 3
            && mesh["material"] == "sprays"
            && mesh["vertex_stride"] == STRIDE
            && mesh["vertex_count"] == g.vertices
            && mesh["index_count"] == g.indices
            && mesh["page_sha256"] == page.decoded_digest()
            && mesh["vertices_sha256"] == hash(vertices)
            && mesh["indices_sha256"] == hash(indices),
        "Wrong original pack or mesh"
    );
    let sprays = &pack.index.materials["sprays"];
    ensure!(
        sprays.cutout && sprays.size == 2048,
        "Expected a 2048 cutout"
    );
    let mut raw = pack.read(&sprays.region)?;
    let size = sprays.plane_bytes();
    for (i, r) in reports.iter().enumerate() {
        if i > 0 {
            [Control::Opaque, Control::MipBands][i - 1].apply(&mut raw[..size], sprays.size);
        }
        let colour = &r["workload"]["colour"];
        ensure!(
            colour["format"] == "Bc3RgbaUnormSrgb"
                && colour["full"]["side"] == 2048
                && colour["lean"]["side"] == 1024
                && colour["full"]["mips"] == 10
                && colour["lean"]["mips"] == 9
                && colour["source_material_sha256"] == hash(&raw)
                && colour["full"]["sha256"] == hash(&raw[..size])
                && colour["lean"]["sha256"] == hash(&raw[2048 * 2048..size]),
            "Unexpected BC3 inputs in shadow report {i}"
        );
    }
    Ok(())
}

fn depths(r: &Value) -> Result<Value> {
    let runs = r["runs"].as_array().context("Missing runs")?;
    ensure!(runs.len() == 3, "Expected all three backends");
    let endpoints = [
        ("vulkan", "Vulkan", "wgpu"),
        ("dx12", "Dx12", "wgpu"),
        ("native", "D3D12", "taktvale"),
    ];
    for (run, (id, api, implementation)) in runs.iter().zip(endpoints) {
        let meta = &run["metadata"];
        ensure!(
            run["backend"] == id
                && meta["adapter"]["backend"] == api
                && meta["implementation"] == implementation,
            "Expected {id} capture"
        );
        same(
            &runs[0],
            run,
            &[
                "/metadata/adapter/vendor",
                "/metadata/adapter/device",
                "/metadata/adapter/name",
            ],
        )?;
        let samples = run["samples"].as_array().context("Missing samples")?;
        ensure!(samples.len() == 4, "Missing {id} case");
        for (sample, case) in samples.iter().zip(CASES) {
            ensure!(
                sample["case"] == case
                    && sample["depth"]["hit_pixels"]
                        .as_u64()
                        .is_some_and(|v| (1..=1024 * 1024).contains(&v))
                    && sample["gpu_ns"].as_u64().is_some_and(|n| n > 0)
                    && (id != "native" || sample["warnings"] == 0),
                "Invalid {id} {case} capture"
            );
            digest(&sample["depth"]["sha256"])?;
        }
        for i in [0, 2] {
            ensure!(
                samples[i]["depth"]["sha256"] != samples[i + 1]["depth"]["sha256"],
                "No {id} wind response"
            );
        }
    }
    let mut out = json!({});
    for (i, case) in CASES.into_iter().enumerate() {
        let dx = &runs[1]["samples"][i]["depth"];
        let native = &runs[2]["samples"][i]["depth"];
        ensure!(dx == native, "Native D32 mismatch at {case}");
        out[case] = native["sha256"].clone();
    }
    Ok(out)
}

fn image(dir: &Path, backend: &str, case: &str, expected: &Value) -> Result<Depth> {
    let path = dir.join(format!("{backend}-{case}.d32"));
    let size = DEPTH_BYTES as u64;
    let file = File::open(&path).with_context(|| format!("Open {backend} {case} depth"))?;
    let info = file.metadata()?;
    ensure!(
        info.is_file() && info.len() == size,
        "Expected a D32 capture for {backend} {case}"
    );
    let mut bytes = Vec::with_capacity(DEPTH_BYTES);
    file.take(size + 1).read_to_end(&mut bytes)?;
    let actual = Depth::read(&bytes)?;
    for field in ["sha256", "hit_pixels", "hit_bounds_inclusive"] {
        ensure!(
            actual.summary[field] == expected[field],
            "Wrong {backend} {case} {field}"
        );
    }
    Ok(actual)
}

fn compare_images(dir: &Path, report: &Value) -> Result<Value> {
    let mut out = json!({});
    for (i, case) in CASES.into_iter().enumerate() {
        let read = |index: usize, name: &str| {
            image(
                dir,
                name,
                case,
                &report["runs"][index]["samples"][i]["depth"],
            )
        };
        let vk = read(0, "vulkan")?;
        let dx = read(1, "dx12")?;
        let native = read(2, "native")?;
        ensure!(
            !dx.delta(&native).changed(),
            "Native D32 readback mismatch at {case}"
        );
        out[case] = serde_json::to_value(vk.delta(&native))?;
    }
    Ok(out)
}

pub(super) fn check(pack: &Pack, paths: [&Path; 3]) -> Result<Value> {
    let reports = [load(paths[0])?, load(paths[1])?, load(paths[2])?];
    inputs(pack, &reports)?;
    let base = &reports[0];
    let native = &base["runs"][2]["metadata"];
    let dx = &base["runs"][1]["metadata"];
    let shader = &native["shader"];
    let sdk = &shader["toolchain"];
    let artifact = &shader["artifact_identity"];
    ensure!(
        artifact["algorithm"] == "BLAKE3-256",
        "Unexpected artifact identity"
    );
    digest(&artifact["digest"])?;
    ensure!(
        digest(&base["wgsl_sha256"])? == digest(&shader["combined_source"]["sha256"])?
            && sdk["sdk_version"].is_string()
            && sdk["sdk_version"] == dx["compiler"]["sdk_version"]
            && sdk["libraries"][0]["name"] == "dxcompiler.dll"
            && sdk["libraries"][1]["name"] == "dxil.dll"
            && digest(&sdk["libraries"][0]["sha256"])?
                == digest(&dx["compiler"]["dxcompiler_sha256"])?
            && digest(&sdk["libraries"][1]["sha256"])?
                == digest(&dx["compiler"]["sdk_dxil_sha256"])?,
        "Shader or SDK mismatch"
    );
    let mut result = json!({});
    let mut deltas = json!({});
    for ((kind, r), dir) in ["original", "opaque", "mip-bands"]
        .into_iter()
        .zip(&reports)
        .zip(paths)
    {
        same(
            base,
            r,
            &[
                "/raster",
                "/wgsl_sha256",
                "/workload/mesh",
                "/workload/camera/sha256",
                "/workload/instances/sha256",
                "/workload/wind/calm_sha256",
                "/workload/wind/gust_sha256",
                "/runs/0/metadata/adapter",
                "/runs/1/metadata/adapter",
                "/runs/1/metadata/compiler",
                "/runs/2/metadata/adapter/driver_version",
                "/runs/2/metadata/shader",
            ],
        )?;
        result[kind] = depths(r).with_context(|| format!("Checking {kind}"))?;
        deltas[kind] = compare_images(dir, r).with_context(|| format!("Reading {kind} D32"))?;
    }
    for (i, case) in CASES.iter().enumerate() {
        let hits = |report: usize| {
            reports[report]["runs"][2]["samples"][i]["depth"]["hit_pixels"]
                .as_u64()
                .context("Missing hit count")
        };
        let opaque = hits(1)?;
        ensure!(
            opaque > hits(0)? && opaque >= hits(2)?,
            "Opaque control failed at {case}"
        );
    }
    ensure!(
        result["opaque"]["full-calm"] == result["opaque"]["lean-calm"]
            && result["opaque"]["full-gust"] == result["opaque"]["lean-gust"],
        "Unexpected quality-dependent opaque shadow"
    );
    Ok(json!({
        "version":1,
        "directory_sha256":pack.digest,
        "adapter":native["adapter"]["name"],
        "wgsl_sha256":base["wgsl_sha256"],
        "artifact":artifact,
        "matched_dx12_native":reports.len()*CASES.len(),
        "d32_sha256":result,
        "buffers_checked":reports.len()*CASES.len()*3,
        "vulkan_to_native":deltas,
    }))
}

#[test]
fn reject_unpaired_or_mislabeled_shadow_captures() {
    let mut runs = vec![];
    for (name, backend, implementation) in [
        ("vulkan", "Vulkan", "wgpu"),
        ("dx12", "Dx12", "wgpu"),
        ("native", "D3D12", "taktvale"),
    ] {
        let samples: Vec<_> = CASES
            .iter()
            .enumerate()
            .map(|(i, case)| {
                json!({
                    "case":case,"warnings":0,"gpu_ns":1000,
                    "depth":{"hit_pixels":i+10,"sha256":hash(&[i as u8])}
                })
            })
            .collect();
        runs.push(
            json!({"backend":name,"metadata":{"implementation":implementation,
            "adapter":{"vendor":1,"device":2,"name":"adapter","backend":backend}},
            "samples":samples}),
        );
    }
    let base = json!({"runs":runs});
    depths(&base).unwrap();
    for (path, wrong) in [
        ("/runs/2/samples/0/depth/sha256", json!(hash(&[99]))),
        ("/runs/0/samples/2/depth/sha256", Value::Null),
        ("/runs/2/samples/3/warnings", json!(1)),
        ("/runs/1/samples/1/gpu_ns", json!(0)),
        ("/runs/1/samples/1/case", json!("full-calm")),
        ("/runs/1/metadata/adapter/device", json!(3)),
        ("/runs/2/metadata/implementation", json!("wgpu")),
    ] {
        let mut r = base.clone();
        *r.pointer_mut(path).unwrap() = wrong;
        assert!(depths(&r).is_err(), "{path}");
    }
    assert!(same(&base, &base, &["/missing"]).is_err());
}
