mod bellback;
mod emberford;
mod form;
#[path = "../parts.rs"]
mod parts;
mod timber;
#[path = "../vector.rs"]
mod vector;
mod warden;

use anyhow::{Context, Result, bail, ensure};
use parts::{LIMIT, MAX_TRIANGLES, NAME, Reader, VERSION, unpack};
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Write},
    path::Path,
};

fn save(path: &Path, data: &[u8]) -> Result<()> {
    let mut f = File::create_new(path).context("Choose a new output path")?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(())
}

fn input(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let f = File::open(path)?;
    ensure!(f.metadata()?.is_file(), "Use a regular file");
    let mut bytes = Vec::new();
    f.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "Character input too large");
    Ok(bytes)
}

fn vertex(r: &mut Reader<'_>) -> Result<[u8; 16]> {
    let mut v = [0; 16];
    for axis in 0..3 {
        let p = f32::from_bits(r.word()?) * 8192.;
        ensure!(
            (-32768.0..=32767.0).contains(&p),
            "Local position out of range"
        );
        v[2 * axis..2 * axis + 2].copy_from_slice(&(p.round() as i16).to_le_bytes());
    }
    let normal = [r.word()?, r.word()?, r.word()?].map(f32::from_bits);
    let length = normal.iter().map(|x| x * x).sum::<f32>().sqrt();
    ensure!((0.98..=1.02).contains(&length), "Invalid corner normal");
    for (i, x) in normal.iter().enumerate() {
        v[8 + i] = (x / length * 127.).round() as i8 as u8;
    }
    let bend = f32::from_bits(r.word()?);
    ensure!((0.0..=1.0).contains(&bend), "Weight outside unit interval");
    v[11] = (255. * bend).round() as u8;
    v[6..8].copy_from_slice(r.take(2)?);
    v[12..15].copy_from_slice(r.take(3)?);
    Ok(v)
}

fn compile(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut r = Reader(bytes);
    ensure!(r.take(8)? == b"TVPART01", "Unknown DCC export");
    let count = r.word()?;
    ensure!((1..=LIMIT).contains(&count), "Part limit");
    let mut out = VERSION.to_vec();
    out.extend(count.to_le_bytes());
    let mut left = MAX_TRIANGLES;
    for _ in 0..count {
        let name = r.name()?;
        let faces = r.word()?;
        ensure!((1..=left).contains(&faces), "Triangle limit");
        left -= faces;
        let mut points = BTreeMap::new();
        let mut records = Vec::new();
        let mut indices = Vec::new();
        for _ in 0..faces {
            let mut corners = [[0; 16]; 3];
            for v in &mut corners {
                *v = vertex(&mut r).with_context(|| format!("Read corner of {name}"))?;
            }
            if (0..3).any(|i| corners[i][..6] == corners[(i + 1) % 3][..6]) {
                continue;
            }
            for v in corners {
                let index = if let Some(&index) = points.get(&v) {
                    index
                } else {
                    let index =
                        u16::try_from(points.len()).context("Split this part before packing")?;
                    points.insert(v, index);
                    records.extend(v);
                    index
                };
                indices.extend(index.to_le_bytes());
            }
        }
        let mut label = [0; NAME];
        label[..name.len()].copy_from_slice(name.as_bytes());
        out.extend(label);
        out.extend((points.len() as u32).to_le_bytes());
        out.extend((indices.len() as u32 / 6).to_le_bytes());
        out.extend(records);
        out.extend(indices);
    }
    ensure!(r.0.is_empty(), "Extra DCC data");
    unpack(&out)?;
    Ok(out)
}

fn report(data: &[u8]) -> Result<()> {
    use sha2::{Digest, Sha256};
    let parts = unpack(data)?;
    let counts = parts
        .iter()
        .map(|p| (p.name, json!([p.points.len(), p.indices.len() / 3])))
        .collect::<BTreeMap<_, _>>();
    println!(
        "{}",
        json!({"version":1,"sha256":format!("{:x}",Sha256::digest(data)),"file_bytes":data.len(),
        "parts":counts,"vertices":parts.iter().map(|p|p.points.len()).sum::<usize>(),
        "triangles":parts.iter().map(|p|p.indices.len()/3).sum::<usize>()})
    );
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [op, model, path] if op == "draft" => {
            let mut draft = form::Draft::default();
            match model.as_str() {
                "warden" => warden::design(&mut draft),
                "crossing" => timber::design(&mut draft),
                "emberford" => emberford::design(&mut draft),
                "bellback" => bellback::design(&mut draft),
                _ => bail!("Unknown model"),
            }
            save(Path::new(path), &draft.json()?)
        }
        [op, source, dest] if op == "pack" => {
            let data = compile(&input(Path::new(source), 32 << 20)?)?;
            save(Path::new(dest), &data)?;
            report(&data)
        }
        [op, source] if op == "inspect" => report(&input(Path::new(source), 16 << 20)?),
        _ => bail!(
            "Expected draft warden|bellback|crossing|emberford NEW_JSON, pack EXPORT NEW_ASSET, or inspect ASSET"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dcc_round_trip_and_invalid_corners() -> Result<()> {
        let mut raw = b"TVPART01".to_vec();
        raw.extend(1u32.to_le_bytes());
        raw.extend(b"hat");
        raw.resize(12 + NAME, 0);
        raw.extend(2u32.to_le_bytes());
        for _ in 0..2 {
            for (x, y) in [(0., 0.), (0.52, 0.), (0., 1.)] {
                for f in [x, y, 0., 0., 0., 1., 0.5f32] {
                    raw.extend(f.to_le_bytes());
                }
                raw.extend([6, 2, 200, 140, 40]);
            }
        }
        let packed = compile(&raw)?;
        let part = unpack(&packed)?.pop().unwrap();
        assert_eq!((part.points.len(), part.indices.len()), (3, 6));
        assert_eq!(part.points[0][11], 128);
        assert!(compile(&raw[..raw.len() - 1]).is_err());
        for (index, x) in [(0, 4.), (4, f32::NAN), (20, 0.01), (24, 1.1f32)] {
            let mut bad = raw.clone();
            bad[40 + index..44 + index].copy_from_slice(&x.to_le_bytes());
            assert!(compile(&bad).is_err());
        }
        Ok(())
    }
}
