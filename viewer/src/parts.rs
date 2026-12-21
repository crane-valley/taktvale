use anyhow::{Context, Result, ensure};
use std::collections::BTreeSet;

pub const NAME: usize = 24;
pub const LIMIT: u32 = 128;
pub const MAX_TRIANGLES: u32 = 250_000;
pub const VERSION: &[u8; 8] = b"TVRIG001";

pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (slice, rest) = self.0.split_at_checked(n).context("Short character data")?;
        self.0 = rest;
        Ok(slice)
    }
    pub fn word(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    pub fn name(&mut self) -> Result<&'a str> {
        let raw = self.take(NAME)?;
        let n = raw.iter().position(|&c| c == 0).unwrap_or(NAME);
        ensure!(
            n > 0
                && raw[n..].iter().all(|&x| x == 0)
                && raw[..n]
                    .iter()
                    .all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || *x == b'_'),
            "Invalid part name"
        );
        Ok(std::str::from_utf8(&raw[..n])?)
    }
}

pub struct Part<'a> {
    pub name: &'a str,
    pub points: &'a [[u8; 16]],
    pub indices: &'a [[u8; 2]],
}

pub fn unpack(bytes: &[u8]) -> Result<Vec<Part<'_>>> {
    let mut r = Reader(bytes);
    ensure!(r.take(8)? == VERSION, "Unknown character format");
    let count = r.word()?;
    ensure!((1..=LIMIT).contains(&count), "Part limit");
    let mut names = BTreeSet::new();
    let mut out = Vec::new();
    let mut left = MAX_TRIANGLES;
    for _ in 0..count {
        let name = r.name()?;
        ensure!(names.insert(name), "Repeated part {name}");
        let n = r.word()?;
        let t = r.word()?;
        ensure!(
            (3..=65536).contains(&n) && (1..=left).contains(&t),
            "Bad counts for {name}"
        );
        left -= t;
        let points = r.take(n as usize * 16)?.as_chunks::<16>().0;
        for v in points {
            let length: i32 = v[8..11].iter().map(|&x| i32::from(x as i8).pow(2)).sum();
            ensure!(
                matches!(v[6], 3 | 6 | 8 | 19 | 21..=24)
                    && v[7] < 4
                    && v[15] == 0
                    && (15880..=16390).contains(&length),
                "Invalid vertex in {name}"
            );
        }
        let indices = r.take(t as usize * 6)?.as_chunks::<2>().0;
        for tri in indices.as_chunks::<3>().0 {
            ensure!(
                tri.iter().all(|i| u32::from(u16::from_le_bytes(*i)) < n)
                    && tri[0] != tri[1]
                    && tri[1] != tri[2]
                    && tri[0] != tri[2],
                "Invalid face in {name}"
            );
        }
        out.push(Part {
            name,
            points,
            indices,
        });
    }
    ensure!(r.0.is_empty(), "Trailing character data");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut b = VERSION.to_vec();
        b.extend(1u32.to_le_bytes());
        b.push(b'a');
        b.resize(12 + NAME, 0);
        b.extend(3u32.to_le_bytes());
        b.extend(1u32.to_le_bytes());
        for (x, y) in [(0, 0), (16, 0), (0, 16)] {
            b.extend([x, 0, y, 0, 0, 0, 8, 1, 0, 0, 127, 0, 255, 255, 255, 0]);
        }
        b.extend([0, 0, 1, 0, 2, 0]);
        b
    }

    #[test]
    fn validate_before_upload() {
        let b = sample();
        let part = unpack(&b).unwrap().pop().unwrap();
        assert_eq!(
            (part.name, part.points.len(), part.indices.len()),
            ("a", 3, 3)
        );
        for i in 0..b.len() {
            assert!(unpack(&b[..i]).is_err());
        }
        for (i, val) in [
            (0, 0),
            (8, 255),
            (12, b'/'),
            (14, b'z'),
            (36, 1),
            (40, 0),
            (50, 20),
            (51, 4),
            (54, 10),
            (59, 1),
            (96, 3),
            (96, 0),
        ] {
            let mut copy = b.clone();
            copy[i] = val;
            assert!(unpack(&copy).is_err(), "offset {i}");
        }
        let mut extra = b;
        extra.push(0);
        assert!(unpack(&extra).is_err());
    }
}
