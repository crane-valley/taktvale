use anyhow::{Result, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs::File, io::BufReader, path::Path};

pub(crate) fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub fn png_at(path: &Path, data: &[u8], [width, height]: [u32; 2]) -> Result<()> {
    let mut encoder = png::Encoder::new(File::create_new(path)?, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(data)?;
    writer.finish()?;
    Ok(())
}

pub(crate) fn read_pixels(path: &Path, hash: &Value, [width, height]: [u32; 2]) -> Result<Vec<u8>> {
    let file = File::open(path)?;
    ensure!(
        file.metadata()?.len() <= u64::from(width * height * 4) + 4_313_600,
        "Oversized capture"
    );
    let mut reader = png::Decoder::new(BufReader::new(file)).read_info()?;
    let header = reader.info();
    ensure!(
        (header.width, header.height) == (width, height)
            && header.color_type == png::ColorType::Rgba
            && header.bit_depth == png::BitDepth::Eight
            && header.animation_control.is_none(),
        "Expected a single {width} x {height} RGBA frame"
    );
    let mut data = vec![0; (width * height * 4) as usize];
    let info = reader.next_frame(&mut data)?;
    ensure!(
        info.buffer_size() == data.len() && data.as_chunks::<4>().0.iter().all(|p| p[3] == 255),
        "Incomplete or translucent capture"
    );
    ensure!(
        hash.as_str() == Some(&digest(&data)),
        "Mismatched pixel digest for {}",
        path.display()
    );
    Ok(data)
}

pub fn close(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|other| close(v, other)))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(v, w)| close(v, w))
        }
        (Value::Number(x), Value::Number(y)) => x
            .as_f64()
            .zip(y.as_f64())
            .is_some_and(|(s, t)| (s - t).abs() <= 1e-5),
        _ => false,
    }
}

pub(crate) fn errors(a: &[u8], b: &[u8], portable: bool) -> (bool, f64, f64) {
    let mut total = 0u64;
    let mut outliers = 0u64;
    for (left, right) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
        let mut worst = 0u8;
        for i in 0..3 {
            let error = left[i].abs_diff(right[i]);
            total += u64::from(error);
            worst = worst.max(error);
        }
        outliers += u64::from(worst > 24);
    }
    let count = (a.len() / 4) as f64;
    let mean = total as f64 / (3. * count);
    let fraction = outliers as f64 / count;
    let ok = if portable {
        mean <= 2. && fraction <= 0.02
    } else {
        total == 0
    };
    (ok, mean, fraction)
}
