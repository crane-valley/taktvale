use crate::vector::V;

const BARK: &[u8; 10 * 8 * 3] = include_bytes!(concat!(env!("OUT_DIR"), "/bark.rgb"));
const ROCK: &[u8; 16 * 16 * 3] = include_bytes!(concat!(env!("OUT_DIR"), "/rock.rgb"));

fn colour(table: &[u8], index: usize) -> u32 {
    let i = index * 3;
    u32::from_be_bytes([0, table[i], table[i + 1], table[i + 2]])
}

// Retain a quarter of the art direction in palette space, before Stage
// converts these swatches to linear vertex colours.
pub fn tint(original: u32, cooked: u32) -> u32 {
    let [a, b] = [original, cooked].map(u32::to_be_bytes);
    u32::from_be_bytes(std::array::from_fn(|i| {
        ((u16::from(a[i]) + 3 * u16::from(b[i]) + 2) / 4) as u8
    }))
}

pub fn bark(side: usize, ring: usize) -> u32 {
    colour(BARK, ring * 10 + side)
}

pub fn rock(p: V) -> u32 {
    // Keep one world-space projection across all four cliff faces.
    let cell = |v: f32| (v.floor() as i32).rem_euclid(16) as usize;
    colour(ROCK, cell(p.1 * 15. + p.2) * 16 + cell((p.0 + p.2) * 3.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cooked_palettes_cover_every_ring_and_wrap_in_world_space() {
        for row in 0..8 {
            assert!((1..10).any(|i| bark(i, row) != bark(0, row)));
        }
        for i in -16..16 {
            let p = V(i as f32, -0.25, 1.);
            assert_eq!(rock(p), rock(p + V(16., 0., 0.)));
        }
        assert!((1..16).any(|i| rock(V(i as f32, 0., 0.)) != rock(V::default())));
    }
}
