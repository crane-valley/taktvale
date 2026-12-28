//! Exercise the same writer and reader as the player on a small offline library.
use super::{
    archive::{Group, Pack},
    write,
};
use anyhow::Result;
use std::{fs, path::Path, thread};

fn recook_surface(root: &Path, input: &Path) -> Result<()> {
    let target = root.join("replacement.tvf");
    let data = vec![127; 4 * 512 * 512 - 16];
    let open = || Pack::open(input);
    assert!(open()?.replace_surface("absent", &data, &target).is_err());
    assert!(open()?.replace_surface("a", &[], &target).is_err());
    assert!(open()?.replace_surface("a", &data[1..], &target).is_err());
    let mut cutout = open()?;
    cutout.index.materials.get_mut("a").unwrap().cutout = true;
    assert!(cutout.replace_surface("a", &data, &target).is_err());
    let mut damaged = open()?;
    damaged.index.materials.get_mut("a").unwrap().region.digest = "f".repeat(64);
    assert!(damaged.replace_surface("a", &data, &target).is_err());
    let mut damaged = open()?;
    damaged.index.skies.get_mut("s").unwrap().region.digest = "f".repeat(64);
    assert!(damaged.replace_surface("a", &data, &target).is_err());
    assert!(!target.try_exists()?);
    open()?.replace_surface("a", &data, &target)?;
    assert!(open()?.replace_surface("a", &data, &target).is_err());
    let mut before = open()?;
    let after = Pack::open(&target)?;
    assert_eq!(after.read(&after.index.materials["a"].region)?, data);
    assert_ne!(before.digest, after.digest);
    before
        .index
        .materials
        .get_mut("a")
        .unwrap()
        .region
        .digest
        .clone_from(&after.index.materials["a"].region.digest);
    assert_eq!(
        serde_json::to_vec(&before.index)?,
        serde_json::to_vec(&after.index)?
    );
    fs::remove_file(target)?;
    Ok(())
}

fn round_trip(root: &Path) -> Result<()> {
    let raw = root.join("original.tvf");
    let packed = root.join("compressed.tvf");
    let other = root.join("repacked.tvf");
    let cooked = root.join("direct.tvf");
    let zero = [0; 120];
    let mut busy = [0; 120];
    for (i, byte) in busy[..108].iter_mut().enumerate() {
        *byte = (i as u8).wrapping_mul(151) ^ (i as u8).wrapping_mul(41).rotate_left(3);
    }
    for vertex in busy[..108].as_chunks_mut::<36>().0 {
        for offset in [3, 7, 11, 23, 27] {
            vertex[offset] = 0x3f;
        }
    }
    let cook = |mut writer: write::Writer, path: &Path| -> Result<Pack> {
        writer.texture("a", 512, false, &vec![0; 4 * 512 * 512 - 16])?;
        let sky = (0..12).map(|i| 4 * (2048 >> i) * (1024 >> i).max(1)).sum();
        let group = || {
            vec![Group {
                material: "a".into(),
                vertices: 3,
                indices: 3,
            }]
        };
        let bounds = [[0.; 3], [1.; 3]];
        // Interleave a sky between levels and put a raw fallback last.
        writer.mesh("m", bounds, group(), &zero)?;
        writer.sky("s", [[0.; 3]; 9], [0., 1., 0.], &vec![0; sky])?;
        writer.mesh("m", bounds, group(), &busy)?;
        writer.finish(path)
    };
    let source = cook(write::Writer::start(&raw)?, &raw)?;
    let direct = cook(write::Writer::compressed(&cooked)?, &cooked)?;
    assert!(write::compress(&raw, &raw).is_err());
    let report = write::compress(&raw, &packed)?;
    assert_eq!(report["pages"], 2);
    assert_eq!(report["compressed_pages"], 1);
    assert!(write::compress(&raw, &packed).is_err());
    let mut pack = Pack::open(&packed)?;
    let binary = root.join("binary.tvf");
    for library in [&source, &pack] {
        let report = library.reindex(&binary)?;
        assert_eq!(report["format"], "TVFIR003");
        assert!(library.reindex(&binary).is_err());
        let parsed = Pack::open(&binary)?;
        assert_eq!(parsed.digest, report["pack"]);
        assert_eq!(
            serde_json::to_vec(&parsed.index)?,
            serde_json::to_vec(&library.index)?
        );
        for (page, expected) in parsed.index.models["m"].levels.iter().zip([zero, busy]) {
            assert_eq!(parsed.geometry(page)?, expected);
        }
        let copy = root.join("repeated.tvf");
        assert_eq!(parsed.reindex(&copy)?["pack"], parsed.digest);
        assert!(fs::read(&binary)? == fs::read(&copy)?);
        recook_surface(root, &binary)?;
        drop(parsed);
        fs::remove_file(copy)?;
        fs::remove_file(&binary)?;
    }
    assert_eq!(pack.digest, direct.digest);
    let pages = &pack.index.models["m"].levels;
    assert_eq!(
        pages[0].decoded_digest(),
        source.index.models["m"].levels[0].region.digest
    );
    assert!(pages[0].decoded_digest.is_some() && pages[1].decoded_digest.is_none());
    let sky = &pack.index.skies["s"].region;
    assert!(pages[0].region.start < sky.start && sky.start < pages[1].region.start);
    let first = pack.geometry(&pages[1])?;
    assert_eq!(first, busy);
    let ptr = first.as_ptr();
    let recycled = pack.geometry_into(&pages[0], first)?;
    assert_eq!(recycled.as_ptr(), ptr);
    assert_eq!(recycled, zero);
    thread::scope(|s| {
        let read = || assert_eq!(pack.geometry(&pages[0]).unwrap(), zero);
        s.spawn(read);
        read();
    });
    assert_eq!(write::compress(&packed, &other)?["pack"], pack.digest);

    let page = &mut pack.index.models.get_mut("m").unwrap().levels[0];
    let stored = std::mem::replace(&mut page.region.digest, "f".repeat(64));
    let mesh = |pack: &Pack| pack.geometry(&pack.index.models["m"].levels[0]);
    assert!(
        mesh(&pack)
            .unwrap_err()
            .to_string()
            .contains("Pack data checksum")
    );
    let page = &mut pack.index.models.get_mut("m").unwrap().levels[0];
    page.region.digest = stored;
    page.decoded_digest = Some("0".repeat(64));
    assert!(pack.reindex(&binary).is_err());
    assert!(!binary.try_exists()?);
    assert!(
        mesh(&pack)
            .unwrap_err()
            .to_string()
            .contains("Decoded mesh checksum")
    );
    Ok(())
}

#[test]
fn both_formats_round_trip_with_independent_integrity_checks() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("taktvale-mesh-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let result = round_trip(&dir);
    for file in [
        "original.tvf",
        "compressed.tvf",
        "repacked.tvf",
        "direct.tvf",
        "binary.tvf",
        "repeated.tvf",
        "replacement.tvf",
    ] {
        let path = dir.join(file);
        if path.try_exists()? {
            fs::remove_file(path)?;
        }
    }
    fs::remove_dir(dir)?;
    result
}
