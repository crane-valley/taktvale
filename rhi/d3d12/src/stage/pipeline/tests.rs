use super::*;
use crate::{Options, platform::Platform, surface::OUTPUT};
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
        let program = Program::new(settings, lamp, Materials::All);
        let variant = program.recipe(format);
        assert_eq!(variant.slot, bits);
        let file = variant.entry(dir, [1; 4], 2);
        assert!(paths.insert(file.path));
        assert!(keys.insert(file.key));
        let mut changed = variant;
        changed.shaders[1] ^= 1;
        assert_ne!(changed.entry(dir, [1; 4], 2).key, file.key);
        assert_ne!(variant.entry(dir, [0; 4], 2).key, file.key);
        assert_ne!(variant.entry(dir, [1; 4], 3).key, file.key);
        for materials in [Materials::NoSky, Materials::NoTrail] {
            let selected = Program::new(settings, lamp, materials);
            let alt = selected.recipe(format);
            let entry = alt.entry(dir, [1; 4], 2);
            if selected.scene == program.scene {
                assert_eq!(alt.slot, bits);
                assert_eq!(entry.key, file.key);
            } else {
                assert_eq!(alt.slot, bits | 32);
                assert!(paths.insert(entry.path));
                assert!(keys.insert(entry.key));
            }
        }
        if bits & 3 == 3 {
            let other = Settings {
                shading: Shading::Valley {
                    origin_m: [4096, -1],
                },
                ..settings
            };
            assert_eq!(
                Program::new(other, lamp, Materials::All)
                    .recipe(format)
                    .entry(dir, [1; 4], 2)
                    .key,
                file.key
            );
        }
    }
    assert_eq!(paths.len(), 52);
}

#[test]
fn reduced_material_sets_keep_the_matching_vertex_shader_and_light_mode() {
    let valley = Shading::Valley { origin_m: [1, 2] };
    let select = |shading, lamp, materials| {
        Program::new(
            Settings {
                shading,
                sampling: Sampling::Four,
            },
            lamp,
            materials,
        )
        .scene
    };
    use Materials::{All, NoSky, NoTrail};
    for (shading, lamp, materials, expected) in [
        (Shading::Linear, true, All, Pass::Scene),
        (Shading::Linear, true, NoSky, Pass::LinearGround),
        (Shading::Linear, false, NoSky, Pass::LinearPlain),
        (Shading::Painted, true, NoTrail, Pass::Painted),
        (Shading::Painted, false, All, Pass::PaintedTrail),
        (Shading::Painted, false, NoTrail, Pass::PaintedCourt),
        (Shading::Settlement, true, All, Pass::Settlement),
        (Shading::Settlement, true, NoTrail, Pass::SettlementLocal),
        (Shading::Settlement, false, NoTrail, Pass::SettlementLocal),
        (valley, true, All, Pass::Valley),
        (valley, false, All, Pass::ValleyTrail),
    ] {
        let pass = select(shading, lamp, materials);
        assert_eq!(pass, expected);
        let vs = if shading == Shading::Settlement {
            SETTLEMENT_VS
        } else {
            SCENE_VS
        };
        assert_eq!(pass.shaders().0, vs);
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
    let root = root(device, Layout::Scene)?;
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
    let program = Program::new(settings, true, Materials::All);
    let variant = program.recipe(PHOTO);
    let file = variant.entry(&temp.0, [0; 4], 0).path;
    let open = || Cache::at(&platform, variant, &temp.0);
    let build = |cache, worker| {
        let (pipeline, (), timing) =
            Pipeline::with_resources(&platform.device, PHOTO, program, worker, cache, || Ok(()))?;
        assert_eq!(timing.threads, if worker { 2 } else { 1 });
        Ok::<_, anyhow::Error>(pipeline)
    };
    // A failed resource setup must not publish a speculative library.
    let failure =
        Pipeline::with_resources::<()>(&platform.device, PHOTO, program, true, open()?, || {
            anyhow::bail!("setup failed")
        });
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

#[test]
#[ignore = "requires a hardware adapter with D3D12 pipeline libraries"]
fn court_and_trail_coexist_in_the_same_cache_directory() -> Result<()> {
    let dir = env::temp_dir().join(format!("stage-materials-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let temp = Scratch(dir);
    let platform = Platform::open(Options::default())?;
    let settings = Settings {
        shading: Shading::Painted,
        sampling: Sampling::Four,
    };
    for warm in [false, true] {
        for materials in [Materials::All, Materials::NoTrail] {
            let program = Program::new(settings, false, materials);
            let cache = Cache::at(&platform, program.recipe(PHOTO), &temp.0)?;
            let (pipeline, (), _) =
                Pipeline::with_resources(&platform.device, PHOTO, program, warm, cache, || Ok(()))?;
            let report = pipeline.report.info();
            if warm {
                assert_eq!(report["source"], "hit");
                assert_eq!(report["hits"], 5);
            } else {
                assert_eq!(report["source"], "miss");
                assert_eq!(report["save"], "stored");
            }
        }
    }
    platform.healthy()
}
