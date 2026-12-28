use super::*;
use crate::forest_pack::{Index, Model};
use std::fs;

fn settings() -> Result<(Vec<u8>, usize)> {
    let mut w = Writer::default();
    scene::write(&mut w, &Scene::read(None)?)?;
    let recipe = w.0.len();
    Recipe::read(include_bytes!("../../../../effects/fir-creek.json"))?.write_cooked(&mut w)?;
    Ok((w.0, recipe))
}

#[test]
fn settings_round_trip_without_the_authoring_parser() -> Result<()> {
    let (bytes, fx) = settings()?;
    let mut r = Reader(&bytes);
    assert_eq!(scene::read(&mut r)?.text()?, Scene::read(None)?.text()?);
    assert_eq!(
        Recipe::read_cooked(&mut r)?.text(),
        include_str!("../../../../effects/fir-creek.json").replace("\r\n", "\n")
    );
    r.end()?;
    for i in 0..fx {
        assert!(scene::read(&mut Reader(&bytes[..i])).is_err());
    }
    for i in fx..bytes.len() {
        assert!(Recipe::read_cooked(&mut Reader(&bytes[fx..i])).is_err());
    }
    let mut w = Writer::default();
    Recipe::load("off")?.write_cooked(&mut w)?;
    assert_eq!(
        Recipe::read_cooked(&mut Reader(&w.0))?,
        Recipe::load("off")?
    );
    let event = fx + 7 + usize::from(bytes[fx + 6]);
    for i in [fx, fx + 5, fx + 7, event, event + 1, event + 2] {
        let mut bad = bytes.clone();
        bad[i] = u8::MAX;
        if i == event + 2 {
            bad[i..i + 4].fill(255);
        }
        assert!(Recipe::read_cooked(&mut Reader(&bad[fx..])).is_err());
    }
    Ok(())
}

#[test]
fn model_slots_and_instance_bounds_precede_use() -> Result<()> {
    let mut index = Index::default();
    for name in ["blade", "rock"] {
        index.models.insert(
            name.into(),
            Model {
                min: [0.; 3],
                max: [1.; 3],
                levels: vec![],
            },
        );
    }
    let mut w = Writer::default();
    w.floats([0.; 6]);
    w.word(1);
    w.floats([1., 0., 2., 0.5]);
    w.byte(2);
    let first = w.0.len();
    for slot in [0, 1] {
        w.byte(slot);
        w.word(1);
        w.floats([4., 2., 1.]);
        w.floats([1., 0., 0., 0., 1., 0., 0., 0., 1.]);
        w.floats([1.; 3]);
        w.word(12);
    }
    let bytes = w.0;
    let decode = |v: &[u8]| placements::read(Reader(v), &index);
    let layout = decode(&bytes)?;
    assert_eq!(layout.props["rock"][0].pos.array(), [4., 2., 1.]);
    assert_eq!(layout.obstacles[0].1, 0.5);
    for i in 0..bytes.len() {
        assert!(decode(&bytes[..i]).is_err());
    }
    let mut bad = bytes.clone();
    bad.push(0);
    assert!(decode(&bad).is_err());
    for (at, word) in [
        (0, f32::NAN.to_bits()),
        (24, u32::MAX),
        (40, 0),
        (first + 1, 90001),
        (first + 5, 300f32.to_bits()),
        (first + 17, 0),
        (first + 53, (-1f32).to_bits()),
        (first + 65, 11),
    ] {
        let mut bad = bytes.clone();
        bad[at..at + 4].copy_from_slice(&word.to_le_bytes());
        assert!(decode(&bad).is_err(), "byte {at}");
    }
    for (at, v) in [(first, 2), (first + 69, 0)] {
        let mut bad = bytes.clone();
        bad[at] = v;
        assert!(decode(&bad).is_err());
    }
    Ok(())
}

fn flat(lean: bool) -> Vec<u8> {
    let n = super::super::ground::span(lean);
    let mut bytes = Vec::with_capacity(terrain::size(lean));
    for i in 0..=n {
        bytes.extend(super::super::ground::axis(i as f32 / n as f32).to_le_bytes());
    }
    for _ in 0..(n + 1).pow(2) {
        bytes.extend([0, 0, 0, 0, 0, 127, 0, 127, 0, 0, 0, 0, 0, 0, 0, 0]);
    }
    bytes
}

#[test]
fn validate_ranges_on_demand_and_refuse_partial_publication() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("fir-site-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let file = dir.join("site.tvfc");
    let fail: Result<()> = publish(
        &file,
        |f| Ok(f.write_all(b"partial")?),
        |_| anyhow::bail!("Verification failed"),
    );
    assert!(fail.is_err() && dir.read_dir()?.next().is_none());
    let (settings, _) = settings()?;
    let full = flat(false);
    let lean = flat(true);
    let header = manifest(&"01".repeat(32), [&settings, &full, &lean])?;
    let hash = blake3::hash(&header).to_hex().to_string();
    let mut bytes = [&header[..], &settings, &full, &lean].concat();
    let read = |data: &[u8], expected: &str| -> Result<Input> {
        fs::write(&file, data)?;
        Input::open(&file, expected)
    };
    for n in [
        0,
        HEADER - 1,
        HEADER,
        HEADER + settings.len(),
        bytes.len() - 1,
    ] {
        assert!(read(&bytes[..n], &hash).is_err());
    }
    bytes.push(0);
    assert!(read(&bytes, &hash).is_err());
    bytes.pop();
    assert!(read(&bytes, &"11".repeat(32)).is_err());
    bytes[HEADER] ^= 1;
    assert!(read(&bytes, &hash).is_err());
    // The digest is valid again, but the new scene version is unsupported.
    let bad_header = manifest(
        &"01".repeat(32),
        [&bytes[HEADER..HEADER + settings.len()], &full, &lean],
    )?;
    bytes[..HEADER].copy_from_slice(&bad_header);
    assert!(read(&bytes, &blake3::hash(&bad_header).to_hex()).is_err());
    bytes[HEADER] ^= 1;
    bytes[..HEADER].copy_from_slice(&header);
    for i in [0, 43, 79, 115] {
        bytes[i] ^= 255;
        let digest = blake3::hash(&bytes[..HEADER]).to_hex();
        assert!(read(&bytes, &digest).is_err());
        bytes[i] ^= 255;
    }
    assert!(Input::from(Scene::read(None)?).generates_layout());
    let terrain = |b: &[u8]| -> Result<Terrain> {
        let input = read(b, &hash)?;
        assert!(!input.generates_layout());
        Ok(input.ready.unwrap().terrain)
    };
    terrain(&bytes)?.verify()?;
    for lean in [false, true] {
        let offset = HEADER + settings.len() + if lean { full.len() } else { 0 };
        bytes[offset] ^= 1;
        let data = terrain(&bytes)?;
        data.read(!lean)?;
        assert!(data.read(lean).is_err() && data.verify().is_err());
        bytes[offset] ^= 1;
    }
    assert!(publish(&file, |_| Ok(()), |_| Ok(())).is_err());
    assert_eq!(fs::metadata(&file)?.len(), bytes.len() as u64);
    fs::remove_file(file)?;
    fs::remove_dir(dir)?;
    Ok(())
}
