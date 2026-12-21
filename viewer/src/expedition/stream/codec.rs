use super::*;
use sha2::{Digest, Sha256};

pub fn hash(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}
pub fn digest_hex(value: &[u8; 32]) -> String {
    let mut id = String::with_capacity(64);
    for byte in value {
        use std::fmt::Write;
        write!(id, "{byte:02x}").unwrap();
    }
    id
}
pub fn vector(data: &[u8]) -> V {
    let f = |i: usize| f32::from_ne_bytes(data[i..i + 4].try_into().unwrap());
    V(f(0), f(4), f(8))
}

pub fn pack(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() / VERTEX * PACKED);
    for vertex in bytes.as_chunks::<VERTEX>().0 {
        for v in vector(vertex).array() {
            out.extend(v.to_le_bytes());
        }
        for n in vector(&vertex[12..]).array() {
            out.push((n.clamp(-1., 1.) * 127.).round() as i8 as u8);
        }
        out.push(f32::from_ne_bytes(vertex[36..].try_into().unwrap()) as u8);
        for c in vector(&vertex[24..]).array() {
            out.extend(((c * 4096.).round() as i16).to_le_bytes());
        }
    }
    out
}

pub fn validated(vertex: &[u8; PACKED], bounds: Option<(V, f32)>, sky: bool) -> Result<V> {
    let f = |start: usize| f32::from_le_bytes(vertex[start..start + 4].try_into().unwrap());
    let p = V(f(0), f(4), f(8));
    ensure!(
        p.array().iter().all(|x| x.abs() <= 512.),
        "Non-finite or unbounded mesh vertex"
    );
    if let Some((centre, radius)) = bounds {
        let d = p - centre;
        ensure!(d.dot(d) <= radius * radius, "Vertex outside its patch");
    }
    ensure!(
        if sky {
            vertex[15] == 20
        } else {
            vertex[15] < 20
        },
        "Invalid surface category"
    );
    Ok(p)
}
pub fn decode(bytes: &[u8], bounds: Option<(V, f32)>) -> Result<Vec<u8>> {
    ensure!(
        bytes.len().is_multiple_of(3 * PACKED),
        "Incomplete mesh triangle"
    );
    let mut out = Vec::with_capacity(bytes.len() / PACKED * VERTEX);
    for (i, vertex) in bytes.as_chunks::<PACKED>().0.iter().enumerate() {
        let p = validated(vertex, bounds, bounds.is_none() && i < 3)?;
        let kind = vertex[15];
        for v in p.array() {
            out.extend(v.to_ne_bytes());
        }
        for &n in &vertex[12..15] {
            out.extend((f32::from(n as i8) / 127.).to_ne_bytes());
        }
        for k in [16, 18, 20] {
            let c = i16::from_le_bytes([vertex[k], vertex[k + 1]]);
            out.extend((f32::from(c) / 4096.).to_ne_bytes());
        }
        out.extend(f32::from(kind).to_ne_bytes());
    }
    if bounds.is_none() {
        let mut sky = Mesh::default();
        sky.sky();
        ensure!(out.starts_with(&sky.data), "Missing sky");
    }
    Ok(out)
}

pub struct Reader<'a>(pub &'a [u8]);
impl Reader<'_> {
    pub fn bytes<const N: usize>(&mut self) -> Result<[u8; N]> {
        let (a, tail) = self
            .0
            .split_at_checked(N)
            .context("Truncated mesh directory")?;
        self.0 = tail;
        Ok(a.try_into().unwrap())
    }
    pub fn word(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.bytes()?))
    }
    pub fn float(&mut self) -> Result<f32> {
        let v = f32::from_le_bytes(self.bytes()?);
        ensure!(v.abs() <= 1024., "Invalid directory number");
        Ok(v)
    }
    pub fn position(&mut self) -> Result<V> {
        Ok(V(self.float()?, self.float()?, self.float()?))
    }
}
