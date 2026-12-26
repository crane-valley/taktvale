use super::*;
use crate::{
    Options,
    platform::Platform,
    stage::{Settings, Shading},
    surface::OUTPUT,
};
use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
};

#[test]
fn every_stage_recipe_is_bounded_and_tracks_bytecode_but_not_world_position() {
    let dir = Path::new(r"D:\local");
    let mut paths = HashSet::new();
    let mut keys = HashSet::new();
    for bits in 0..32 {
        let settings = Settings {
            shading: match bits & 3 {
                0 => Shading::Linear,
                1 => Shading::Painted,
                2 => Shading::Settlement,
                _ => Shading::Valley { origin_m: [0; 2] },
            },
            sampling: if bits & 4 != 0 {
                Sampling::Four
            } else {
                Sampling::Single
            },
        };
        let format = if bits & 16 != 0 { OUTPUT } else { PHOTO };
        let lamp = bits & 8 != 0;
        let variant = recipe(settings, format, lamp);
        assert_eq!(variant.slot, bits);
        let file = variant.entry(dir, [1; 4], 2);
        assert!(paths.insert(file.path));
        assert!(keys.insert(file.key));
        let mut changed = variant;
        changed.shaders[1] ^= 1;
        assert_ne!(changed.entry(dir, [1; 4], 2).key, file.key);
        assert_ne!(variant.entry(dir, [0; 4], 2).key, file.key);
        assert_ne!(variant.entry(dir, [1; 4], 3).key, file.key);
        if bits & 3 == 3 {
            let other = Settings {
                shading: Shading::Valley {
                    origin_m: [4096, -1],
                },
                ..settings
            };
            assert_eq!(
                recipe(other, format, lamp).entry(dir, [1; 4], 2).key,
                file.key
            );
        }
    }
}

#[test]
#[ignore = "run alone from each executable path on D3D12 hardware"]
fn first_scene_pipeline() -> Result<()> {
    use crate::stage::lifetime::{counters, open};
    use serde_json::json;

    let (platform, opening) = open(crate::Adapter::Hardware)?;
    let device = &platform.device;
    Sampling::Four.check(device)?;
    let root = root(device, false)?;
    let cache = Cache::bypass("disabled");
    let create = || -> Result<_> {
        let (before, cpu) = counters()?;
        let start = Instant::now();
        let state = graphics(device, &root, Pass::Painted, PHOTO, 4, &cache)?;
        let elapsed = start.elapsed();
        let (after, used) = counters()?;
        Ok((
            state,
            json!({
                "wall_us":elapsed.as_micros(),
                "thread_cpu_us":(used - cpu) / 10,
                "process_reads":after.ReadOperationCount - before.ReadOperationCount
            }),
        ))
    };
    let (held, first) = create()?;
    let (_second, repeated) = create()?;
    drop(held);
    let mut cache = D3D12_FEATURE_DATA_SHADER_CACHE::default();
    // SAFETY: The query tag, writable structure and size match the shader cache feature.
    let support = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_SHADER_CACHE,
            std::ptr::from_mut(&mut cache).cast(),
            size_of::<D3D12_FEATURE_DATA_SHADER_CACHE>() as u32,
        )
    }
    .ok()
    .map(|()| {
        let flags = cache.SupportFlags;
        json!({
            "bits":flags.0,
            "library":flags.contains(D3D12_SHADER_CACHE_SUPPORT_LIBRARY),
            "in_process":flags.contains(D3D12_SHADER_CACHE_SUPPORT_AUTOMATIC_INPROC_CACHE),
            "disk":flags.contains(D3D12_SHADER_CACHE_SUPPORT_AUTOMATIC_DISK_CACHE),
            "driver_managed":flags.contains(D3D12_SHADER_CACHE_SUPPORT_DRIVER_MANAGED_CACHE)
        })
    });
    platform.healthy()?;
    println!(
        "{}",
        json!({
            "adapter":platform.describe()?, "opening":opening, "shader_cache_support":support,
            "painted_dxil_bytes":PAINTED_PS.len(), "first":first, "while_held":repeated
        })
    );
    Ok(())
}

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "requires a hardware adapter with D3D12 pipeline libraries"]
fn stage_recovers_missing_passes_and_corruption_across_serial_and_parallel_opens() -> Result<()> {
    let dir = env::temp_dir().join(format!("stage-library-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let temp = Scratch(dir);
    let platform = Platform::open(Options::default())?;
    let settings = Settings {
        shading: Shading::Painted,
        sampling: Sampling::Four,
    };
    let variant = recipe(settings, PHOTO, true);
    let file = variant.entry(&temp.0, [0; 4], 0).path;
    let open = || Cache::at(&platform, variant, &temp.0);
    let build = |cache, worker| {
        let (pipeline, (), timing) = Pipeline::with_resources(
            &platform.device,
            PHOTO,
            settings,
            true,
            worker,
            cache,
            || Ok(()),
        )?;
        assert_eq!(timing.threads, if worker { 2 } else { 1 });
        Ok::<_, anyhow::Error>(pipeline)
    };
    // A failed resource setup must not publish a speculative library.
    let failure = Pipeline::with_resources::<()>(
        &platform.device,
        PHOTO,
        settings,
        true,
        true,
        open()?,
        || anyhow::bail!("setup failed"),
    );
    assert!(matches!(failure, Err(ref e) if e.to_string() == "setup failed"));
    assert!(!file.exists());
    let plain = build(Cache::bypass("disabled"), false)?;
    assert_eq!(plain.report.info()["source"], "disabled");
    assert!(!file.exists());

    // Deliberately seed just the scene, which is requested by the worker.
    let partial = open()?.finish_indexed(1, [(Pass::Painted as usize, &plain.scene)]);
    assert_eq!(partial.info()["source"], "miss");
    assert_eq!(partial.info()["save"], "stored");
    drop(partial);
    let repaired = build(open()?, true)?;
    assert_eq!(repaired.report.info()["source"], "rejected");
    assert_eq!(repaired.report.info()["hits"], 1);
    drop(repaired);
    let verify = |parallel| -> Result<()> {
        let warm = build(open()?, parallel)?;
        let report = warm.report.info();
        assert_eq!(report["source"], "hit");
        assert_eq!(report["hits"], 6);
        assert_eq!(report["save"], "none");
        Ok(())
    };
    verify(false)?;
    let mut damaged = fs::read(&file)?;
    *damaged.last_mut().unwrap() ^= 1;
    fs::write(&file, damaged)?;
    let recovery = build(open()?, false)?;
    assert_eq!(recovery.report.info()["source"], "invalid");
    assert_eq!(recovery.report.info()["save"], "stored");
    drop(recovery);
    verify(true)?;
    platform.healthy()
}
