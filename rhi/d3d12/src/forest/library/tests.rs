use super::*;
use crate::{
    Options,
    forest::{Pass, TileFilter, pipeline::Prepared, pipelines, preparation::Preparation},
    library::disk::{self, Entry},
    platform::Platform,
    surface::OUTPUT,
};
use anyhow::Result;
use std::{
    collections::HashSet,
    env, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::Instant,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM_SRGB;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = env::temp_dir().join(format!(
            "fir-library-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn variant() -> Variant {
    Variant {
        full: true,
        temporal: true,
        split_particles: true,
        format: OUTPUT,
    }
}

#[test]
fn every_variant_has_a_bounded_slot_and_rejects_an_adapter_or_driver_change() {
    let root = Path::new(r"C:\local");
    let mut paths = HashSet::new();
    let mut keys = HashSet::new();
    for bits in 0..16 {
        let setup = Variant {
            full: bits & 1 != 0,
            temporal: bits & 2 != 0,
            split_particles: bits & 4 != 0,
            format: if bits & 8 != 0 {
                OUTPUT
            } else {
                DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
            },
        };
        let file = Recipe::from(setup).entry(root, [1, 2, 3, 4], 5);
        assert!(paths.insert(file.path));
        assert!(keys.insert(file.key));
        assert_ne!(
            file.key,
            Recipe::from(setup).entry(root, [1, 9, 3, 4], 5).key
        );
        assert_ne!(
            file.key,
            Recipe::from(setup).entry(root, [1, 2, 3, 4], 6).key
        );
    }
    assert!(disk::local_dir(root).unwrap().starts_with(root));
    for path in [
        "",
        r"cache",
        r"C:relative",
        r"\\server\folder",
        r"\\.\pipe\cache",
    ] {
        assert_eq!(disk::local_dir(Path::new(path)), None);
    }
}

#[test]
fn a_valid_library_from_before_ordered_roots_is_invalidated() -> Result<()> {
    let temp = Scratch::new();
    let current = Recipe::from(variant()).entry(&temp.0, [0; 4], 1);
    let mut old = blake3::Hasher::new();
    old.update(b"Fir Creek PSO recipe 1");
    old.update(&FOREST_DXIL_KEY);
    old.update(&[15]);
    old.update(&OUTPUT.0.to_le_bytes());
    old.update(&[0; 16]);
    old.update(&1i64.to_le_bytes());
    let previous = Entry {
        path: current.path.clone(),
        key: old.finalize(),
    };
    previous.publish(b"valid old slot")?;
    assert_eq!(previous.read()?, b"valid old slot");
    assert_eq!(current.read().unwrap_err().kind(), ErrorKind::InvalidData);
    current.publish(b"current slot")?;
    assert_eq!(current.read()?, b"current slot");
    assert_eq!(previous.read().unwrap_err().kind(), ErrorKind::InvalidData);
    Ok(())
}

#[test]
fn stale_truncated_modified_and_oversized_files_never_reach_the_driver() -> Result<()> {
    let temp = Scratch::new();
    let entry = Recipe::from(variant()).entry(&temp.0, [0; 4], 1);
    assert_eq!(entry.read().unwrap_err().kind(), ErrorKind::NotFound);
    entry.publish(b"verified")?;
    assert_eq!(entry.read()?, b"verified");
    assert!(
        Recipe::from(variant())
            .entry(&temp.0, [0; 4], 2)
            .read()
            .is_err()
    );
    let mut bytes = fs::read(&entry.path)?;
    fs::write(&entry.path, &bytes[..bytes.len() - 1])?;
    assert!(entry.read().is_err());
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&entry.path, &bytes)?;
    assert!(entry.read().is_err());
    fs::File::create(&entry.path)?.set_len(disk::LIMIT as u64 + 1024)?;
    assert!(entry.read().is_err());
    entry.publish(b"repaired")?;
    assert!(entry.publish(&[]).is_err());
    assert_eq!(entry.read()?, b"repaired");
    Ok(())
}

#[test]
fn replacement_failure_preserves_the_previous_file_and_removes_the_temporary() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let temp = Scratch::new();
    let entry = Recipe::from(variant()).entry(&temp.0, [0; 4], 1);
    entry.publish(b"previous")?;
    let lock = fs::File::options()
        .read(true)
        .share_mode(0)
        .open(&entry.path)?;
    assert!(entry.publish(b"next").is_err());
    drop(lock);
    assert_eq!(entry.read()?, b"previous");
    assert_eq!(fs::read_dir(&temp.0)?.count(), 1);
    Ok(())
}

#[test]
fn compiled_key_matches_the_embedded_entry_points() -> Result<()> {
    let manifest = crate::forest::shader_identity()?;
    let mut hash = blake3::Hasher::new();
    let entries = manifest["entries"].as_array().unwrap();
    assert!(!entries.is_empty());
    for entry in entries {
        let name = entry["name"].as_str().unwrap();
        hash.update(blake3::hash(name.as_bytes()).as_bytes());
        hash.update(blake3::hash(crate::forest::shader(name)).as_bytes());
    }
    assert_eq!(*hash.finalize().as_bytes(), FOREST_DXIL_KEY);
    Ok(())
}

#[test]
fn overlapping_writers_only_publish_whole_files() -> Result<()> {
    let temp = Scratch::new();
    let entry = Recipe::from(variant()).entry(&temp.0, [0; 4], 1);
    entry.publish(b"previous")?;
    let mut opened = fs::File::open(&entry.path)?;
    thread::scope(|s| {
        for i in 1..=3 {
            let entry = &entry;
            s.spawn(move || entry.publish(&[i; 4096]).unwrap());
        }
    });
    let payload = entry.read()?;
    assert_eq!(payload.len(), 4096);
    assert!((1..=3).contains(&payload[0]));
    assert!(payload.iter().all(|&b| b == payload[0]));
    assert_eq!(fs::read_dir(&temp.0)?.count(), 1);
    let mut old = Vec::new();
    std::io::Read::read_to_end(&mut opened, &mut old)?;
    assert!(old.ends_with(b"previous"));
    Ok(())
}

#[test]
#[ignore = "requires a Windows hardware adapter with D3D12 pipeline libraries"]
fn partial_library_recovers_then_loads_graphics_compute_and_all_sample_masks() -> Result<()> {
    let temp = Scratch::new();
    let platform = Platform::open(Options::default())?;
    let setup = variant();
    let open = || Cache::at(&platform, setup, &temp.0);
    let mut first = open()?;
    assert_eq!(first.progress()["source"], "miss");
    // Publish only the first, matching descriptor. The second load must miss.
    let shadow = |cache: &mut Cache| -> Result<()> {
        Prepared::new(
            &platform.device,
            Pass::Shadow,
            setup.format,
            TileFilter::unbiased(8),
        )?
        .build(&platform.device, false, &mut States::Library(cache))?;
        Ok(())
    };
    shadow(&mut first)?;
    drop(first.finish());
    let launch = || -> Result<_> {
        let cache = open()?;
        assert_eq!(cache.progress()["loaded"], true);
        Ok(Preparation::launch(
            &platform,
            setup,
            3,
            cache,
            Instant::now(),
        ))
    };
    // Stop after exactly one hit, then discard a complete speculative repair.
    let mut partial = open()?;
    shadow(&mut partial)?;
    assert_eq!(partial.progress()["hits"], 1);
    assert_eq!(partial.progress()["loaded"], true);
    drop(partial);
    let repair = launch()?.join_unclaimed()?;
    assert_eq!(repair.progress()["hits"], 1);
    assert_eq!(repair.progress()["source"], "rejected");
    assert_eq!(repair.progress()["recorded"], 24);
    drop(repair);
    let ready = Preparation::finish(Some(launch()?), &platform, setup)?;
    assert!(ready.join_us.is_some());
    let recovery = ready.report;
    assert_eq!(recovery.info()["hits"], 1);
    assert_eq!(recovery.info()["threads"], 1);
    assert_eq!(recovery.info()["source"], "rejected");
    drop(recovery);
    let ready = Preparation::finish(Some(launch()?), &platform, setup)?;
    assert!(ready.join_us.is_some());
    assert_eq!(ready.programs.len(), 22);
    assert!(ready.accumulate.is_some());
    let report = ready.report;
    assert_eq!(report.info()["threads"], 1);
    assert_eq!(report.info()["source"], "hit");
    assert_eq!(report.info()["hits"], 24);
    assert_eq!(report.info()["save"], "none");
    platform.healthy()
}

#[test]
#[ignore = "requires a Windows hardware adapter with D3D12 pipeline libraries"]
fn cold_build_reloads_in_legacy_order_including_both_particle_masks() -> Result<()> {
    let temp = Scratch::new();
    let platform = Platform::open(Options::default())?;
    let setup = variant();
    let open = || Cache::at(&platform, setup, &temp.0);
    // Neither an abandoned miss nor a completed but unclaimed batch can publish.
    let launch = || -> Result<_> {
        let cache = open()?;
        assert!(cache.is_miss());
        Ok(Preparation::launch(
            &platform,
            setup,
            3,
            cache,
            Instant::now(),
        ))
    };
    drop(launch()?);
    let completed = launch()?.join_unclaimed()?;
    assert_eq!(completed.progress()["recorded"], 24);
    drop(completed);
    let mut cold = open()?;
    assert!(cold.is_miss());
    let (programs, history) = pipelines(&platform.device, setup, &mut cold)?;
    assert_eq!(programs.len(), 22);
    assert!(programs[Pass::Embers as usize].remaining_samples.is_some());
    assert!(history.is_some());
    let created = cold.finish();
    assert_eq!(created.info()["hits"], 0);
    assert!((1..=6).contains(&created.info()["threads"].as_u64().unwrap()));
    drop(created);

    let mut warm = open()?;
    assert!(!warm.is_miss());
    let _ = pipelines(&platform.device, setup, &mut warm)?;
    let loaded = warm.finish();
    assert_eq!(loaded.info()["source"], "hit");
    assert_eq!(loaded.info()["hits"], 24);
    assert_eq!(loaded.info()["threads"], 1);
    assert_eq!(loaded.info()["save"], "none");
    platform.healthy()
}
