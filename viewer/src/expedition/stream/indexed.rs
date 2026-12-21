use super::*;
use codec::Reader;
use std::collections::HashMap;

pub const STRIDE: usize = 24;
pub const SLOT: usize = 128 * STRIDE;

#[derive(Debug, Clone, Copy)]
pub struct Layout {
    pub vertices: u32,
    pub bytes: u32,
}

fn width(count: usize) -> usize {
    if count <= 1 {
        0
    } else if count <= 256 {
        1
    } else {
        2
    }
}

impl Layout {
    pub fn read(r: &mut Reader<'_>, triangles: u32) -> Result<Self> {
        let vertices = r.word()?;
        let bytes = r.word()?;
        let corners = triangles as usize * 3;
        let n = vertices as usize;
        ensure!((1..=corners).contains(&n), "Invalid indexed vertex count");
        let fixed = 6 + corners.div_ceil(8) + (corners - n) * width(n);
        ensure!(
            (fixed + PACKED..=fixed + PACKED * n).contains(&(bytes as usize)),
            "Invalid indexed page length"
        );
        Ok(Self { vertices, bytes })
    }
    pub fn slots(self, triangles: u32) -> usize {
        (self.vertices as usize * STRIDE).div_ceil(SLOT) + (triangles as usize * 12).div_ceil(SLOT)
    }
}

pub struct Data {
    pub vertices: Vec<[u8; STRIDE]>,
    pub order: Vec<u16>,
}

impl Data {
    pub fn ordered(&self) -> Vec<u8> {
        let mut raw = Vec::with_capacity(self.order.len() * PACKED);
        for &index in &self.order {
            raw.extend(&self.vertices[index as usize][..PACKED]);
        }
        raw
    }

    // Upload to disjoint slots of one vertex/index arena. Indices always
    // address whole vertices, even across holes left by evictions.
    pub fn remap(&self, vertex_slots: &[usize]) -> Vec<u8> {
        const PER_SLOT: usize = SLOT / STRIDE;
        let mut indices = Vec::with_capacity(self.order.len() * 4);
        for &local in &self.order {
            let i = local as usize;
            let absolute = vertex_slots[i / PER_SLOT] * PER_SLOT + i % PER_SLOT;
            indices.extend((absolute as u32).to_le_bytes());
        }
        indices
    }
}

// Emit in first-use order. Never use the hash table iteration order.
fn intern<const N: usize>(items: impl Iterator<Item = [u8; N]>) -> (Vec<[u8; N]>, Vec<u16>) {
    let mut unique = Vec::new();
    let mut ids = HashMap::new();
    let refs = items
        .map(|v| {
            *ids.entry(v).or_insert_with(|| {
                let index = u16::try_from(unique.len()).expect("bounded geometry page");
                unique.push(v);
                index
            })
        })
        .collect();
    (unique, refs)
}

fn column<const N: usize>(out: &mut Vec<u8>, row: &[[u8; PACKED]], offset: usize) {
    let extract = |v: &[u8; PACKED]| -> [u8; N] { v[offset..offset + N].try_into().unwrap() };
    let (dict, refs) = intern(row.iter().map(extract));
    let count = dict.len();
    let bytes = width(count);
    if count * N + bytes * row.len() >= row.len() * N {
        out.extend(0u16.to_le_bytes());
        for v in row {
            out.extend(extract(v));
        }
    } else {
        out.extend((count as u16).to_le_bytes());
        out.extend(dict.as_flattened());
        for id in refs {
            out.extend(&id.to_le_bytes()[..bytes]);
        }
    }
}

pub fn encode(raw: &[u8]) -> (Vec<u8>, Layout) {
    let (unique, order) = intern(raw.as_chunks::<PACKED>().0.iter().copied());
    let mut out = Vec::new();
    column::<12>(&mut out, &unique, 0);
    column::<4>(&mut out, &unique, 12);
    column::<6>(&mut out, &unique, 16);
    let size = width(unique.len());
    let mut seen = 0;
    for group in order.chunks(8) {
        let header = out.len();
        out.push(0);
        for (bit, &index) in group.iter().enumerate() {
            if index == seen {
                seen += 1;
            } else {
                out[header] |= 1 << bit;
                out.extend(&index.to_le_bytes()[..size]);
            }
        }
    }
    let layout = Layout {
        vertices: unique.len() as u32,
        bytes: out.len() as u32,
    };
    (out, layout)
}

fn reference(r: &mut Reader<'_>, size: usize) -> Result<u16> {
    Ok(match size {
        0 => 0,
        1 => u16::from(r.bytes::<1>()?[0]),
        _ => u16::from_le_bytes(r.bytes()?),
    })
}

fn expand<const N: usize>(
    r: &mut Reader<'_>,
    row: &mut [[u8; STRIDE]],
    offset: usize,
) -> Result<()> {
    let count = usize::from(u16::from_le_bytes(r.bytes()?));
    if count == 0 {
        for v in row {
            v[offset..offset + N].copy_from_slice(&r.bytes::<N>()?);
        }
        return Ok(());
    }
    let size = width(count);
    ensure!(
        count <= row.len() && count * N + size * row.len() < row.len() * N,
        "Invalid mesh dictionary size"
    );
    let (dict, remaining) =
        r.0.split_at_checked(count * N)
            .context("Truncated mesh dictionary")?;
    r.0 = remaining;
    let values = dict.as_chunks::<N>().0;
    for v in row {
        let id = reference(r, size)?;
        v[offset..offset + N].copy_from_slice(
            values
                .get(usize::from(id))
                .context("Invalid mesh dictionary index")?,
        );
    }
    Ok(())
}

pub fn decode(blob: &[u8], layout: Layout, triangles: u32, bounds: (V, f32)) -> Result<Data> {
    let mut r = Reader(blob);
    let mut vertices = vec![[0; STRIDE]; layout.vertices as usize];
    expand::<12>(&mut r, &mut vertices, 0)?;
    expand::<4>(&mut r, &mut vertices, 12)?;
    expand::<6>(&mut r, &mut vertices, 16)?;
    for v in &vertices {
        codec::validated(v[..PACKED].try_into().unwrap(), Some(bounds), false)?;
    }
    let size = width(vertices.len());
    let count = triangles as usize * 3;
    let mut order = Vec::with_capacity(count);
    let mut seen = 0usize;
    while order.len() < count {
        let mask = r.bytes::<1>()?[0];
        let used = (count - order.len()).min(8);
        ensure!(u16::from(mask) >> used == 0, "Nonzero mesh padding");
        for bit in 0..used {
            if mask & (1 << bit) == 0 {
                ensure!(seen < vertices.len(), "Unexpected new mesh vertex");
                order.push(seen as u16);
                seen += 1;
            } else {
                let id = reference(&mut r, size)?;
                ensure!(usize::from(id) < seen, "Invalid mesh corner reference");
                order.push(id);
            }
        }
    }
    ensure!(
        seen == vertices.len() && r.0.is_empty(),
        "Unused indexed mesh data"
    );
    Ok(Data { vertices, order })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn source(n: usize) -> Vec<u8> {
        let mut m = Mesh::default();
        for i in 0..n.div_ceil(3) * 3 {
            let j = i % n;
            let p = V((j % 384) as f32, (j / 384) as f32, 0.);
            m.vertex(
                p,
                if j.is_multiple_of(2) { Y } else { -X },
                V::rgb(0x893621 + (j % 180) as u32),
                1.,
            );
        }
        codec::pack(&m.data)
    }

    fn validated(input: &[u8], n: usize, triangles: u32) -> Result<Data> {
        let meta = [(n as u32).to_le_bytes(), (input.len() as u32).to_le_bytes()].concat();
        let layout = Layout::read(&mut Reader(&meta), triangles)?;
        decode(input, layout, triangles, (V::default(), 512.))
    }

    #[test]
    fn exact_order_across_code_widths_seams_and_limit() -> Result<()> {
        for n in [1, 2, 3, 255, 256, 257, 830, MAX_LEAF as usize * 3] {
            let raw = source(n);
            let (wire, layout) = encode(&raw);
            assert_eq!(layout.vertices, n as u32);
            assert_eq!(encode(&raw).0, wire);
            let tris = (raw.len() / (PACKED * 3)) as u32;
            let data = validated(&wire, n, tris)?;
            assert_eq!(data.ordered(), raw);
        }
        let mut m = Mesh::default();
        for i in 0..120 {
            let n = if i % 3 == 0 { Y } else { -Z };
            m.vertex(
                X,
                n,
                V::rgb(if i % 2 == 0 { 0xeeffbb } else { 0xb75140 }),
                1.,
            );
        }
        let raw = codec::pack(&m.data);
        let (wire, layout) = encode(&raw);
        assert_eq!(layout.vertices, 4);
        assert!(wire.len() < raw.len() / 4);
        assert_eq!(validated(&wire, 4, 40)?.ordered(), raw);
        Ok(())
    }

    #[test]
    fn validate_before_publication() -> Result<()> {
        let (wire, _) = encode(&source(3));
        for end in 0..wire.len() {
            assert!(validated(&wire[..end], 3, 1).is_err());
        }
        for n in [0, 2, 4, usize::MAX] {
            assert!(validated(&wire, n, 1).is_err());
        }
        let mut bad = wire.clone();
        bad[0..2].copy_from_slice(&0xffffu16.to_le_bytes());
        assert!(validated(&bad, 3, 1).is_err());
        let mut bad = wire.clone();
        *bad.last_mut().unwrap() = 1;
        assert!(validated(&bad, 3, 1).is_err());
        *bad.last_mut().unwrap() = 0x80;
        assert!(validated(&bad, 3, 1).is_err());
        for (start, code) in [
            (0, f32::INFINITY.to_le_bytes()),
            (4, 521f32.to_le_bytes()),
            (12, [0, 1, 0, 20]),
        ] {
            let mut src = source(3);
            src[start..start + 4].copy_from_slice(&code);
            assert!(validated(&encode(&src).0, 3, 1).is_err());
        }
        let (mut repeated, _) = encode(&source(1));
        assert_eq!(repeated.pop(), Some(6));
        for m in [0, 1, 3, 14, 254] {
            repeated.push(m);
            assert!(validated(&repeated, 1, 1).is_err());
            repeated.pop();
        }
        let (mut dictionary, _) = encode(&source(100));
        // Positions are raw. The next column has two normal/material entries.
        dictionary[2 + 1200 + 2 + 8] = 2;
        assert!(validated(&dictionary, 100, 34).is_err());
        Ok(())
    }

    #[test]
    fn global_indices_follow_fragmented_residency() -> Result<()> {
        let raw = source(384);
        let (wire, layout) = encode(&raw);
        let data = validated(&wire, 384, 128)?;
        assert_eq!(layout.slots(128), 4);
        let order = data.remap(&[24, 1, 8]);
        let indices = order
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_le_bytes(*b))
            .collect::<Vec<_>>();
        assert_eq!(indices[0], 24 * 128);
        assert_eq!(indices[127], 25 * 128 - 1);
        assert_eq!(indices[128], 128);
        assert_eq!(indices[383], 9 * 128 - 1);
        Ok(())
    }
}
