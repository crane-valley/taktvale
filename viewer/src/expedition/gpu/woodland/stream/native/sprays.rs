//! Additional near-shadow indices for pinned cards. The source ranges stay unchanged.
use super::super::Piece;
use crate::forest_pack::STRIDE;

const CARD: usize = 6 * size_of::<u32>();
const VERTICES: usize = 4 * STRIDE;

fn index(bytes: &[u8]) -> usize {
    u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize
}

pub(super) fn append(page: &mut Vec<u8>, pieces: &mut [Piece], mut spare: u64) {
    for piece in pieces
        .iter_mut()
        .filter(|piece| piece.name == "sprays" && piece.near.is_none())
    {
        let size = piece.indices.end - piece.indices.start;
        let start = page.len() as u64;
        if size > spare || start + size > 128 << 20 {
            continue;
        }
        let source = piece.indices.start as usize..piece.indices.end as usize;
        page.reserve_exact(size as usize);
        page.extend_from_within(source);
        let (original, new) = page.split_at_mut(start as usize);
        let v = piece.vertices.start as usize..piece.vertices.end as usize;
        if order(&original[v], new) {
            piece.near = Some(start..start + size);
            spare -= size;
        } else {
            page.truncate(start as usize);
        }
    }
}

fn order(vertices: &[u8], indices: &mut [u8]) -> bool {
    let (quads, tail) = indices.as_chunks_mut::<CARD>();
    if !tail.is_empty() || vertices.len() != quads.len() * VERTICES || quads.len() < 2 {
        return false;
    }
    // Only reorder independent cards with the cooker's exact diagonal and winding.
    let canonical = quads.iter().enumerate().all(|(i, card)| {
        card.as_chunks::<4>()
            .0
            .iter()
            .zip([0, 1, 2, 2, 1, 3])
            .all(|(raw, corner)| index(raw) == i * 4 + corner)
    });
    if !canonical {
        return false;
    }
    // Use the first corner's local Y as a cheap ordering hint for sunlight.
    // The actual depth, texture coordinates and per-vertex wind stay intact.
    let height = |card: &[u8; CARD]| {
        let at = index(card) * STRIDE + 4;
        f32::from_le_bytes(vertices[at..at + 4].try_into().unwrap())
    };
    quads.sort_unstable_by(|a, b| {
        height(b)
            .total_cmp(&height(a))
            .then_with(|| index(a).cmp(&index(b)))
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        forest_pack::{Group, Pack},
        gpu::woodland::stream::{Model, Storage, native::Cpu},
    };
    use anyhow::{Context, Result};
    use std::path::PathBuf;

    fn input(heights: &[f32]) -> (Vec<u8>, Vec<u8>) {
        let mut vertices = vec![0; heights.len() * VERTICES];
        let mut indices = Vec::new();
        for (i, h) in heights.iter().enumerate() {
            vertices[i * VERTICES + 4..][..4].copy_from_slice(&h.to_le_bytes());
            for corner in [0, 1, 2, 2, 1, 3] {
                indices.extend_from_slice(&(4 * i as u32 + corner).to_le_bytes());
            }
        }
        (vertices, indices)
    }

    #[test]
    fn high_first_with_exact_winding_and_stable_ties() {
        let (vertices, mut indices) = input(&[-1., 5., 2., 5.]);
        let original = indices.clone();
        assert!(order(&vertices, &mut indices));
        let cards = original.as_chunks::<CARD>().0;
        assert_eq!(indices, [cards[1], cards[3], cards[2], cards[0]].concat());
    }

    #[test]
    fn leave_other_layouts_intact() {
        let (vertices, indices) = input(&[0., 1., 2.]);
        let mut shared = indices.clone();
        shared[2 * CARD..2 * CARD + 4].copy_from_slice(&0u32.to_le_bytes());
        for (v, original) in [
            (&vertices[..], shared),
            (&vertices[..STRIDE], indices.clone()),
            (&vertices[..], indices[..2 * CARD + 12].to_vec()),
        ] {
            let mut actual = original.clone();
            assert!(!order(v, &mut actual));
            assert_eq!(actual, original);
        }
    }

    #[test]
    fn the_budget_includes_the_entire_alternate_view_or_none_of_it() {
        let (mut source, indices) = input(&[1., 2.]);
        source.extend_from_slice(&indices);
        let tail = source.len();
        let groups = [Group {
            material: "sprays".into(),
            vertices: 8,
            indices: 12,
        }];
        for slack in [0, indices.len() - 1, indices.len(), indices.len() + 1] {
            let mut mesh = Model::create(&Cpu, source.clone(), &groups);
            Cpu::extend_pinned(&mut mesh, slack as u64);
            assert_eq!(mesh.buffer[..tail], source);
            if slack >= indices.len() {
                assert_eq!(mesh.size(), (tail + indices.len()) as u64);
                assert_eq!(mesh.pieces[0].near, Some(tail as u64..mesh.size()));
                assert_eq!(
                    mesh.buffer[tail..],
                    [&indices[CARD..], &indices[..CARD]].concat()
                );
            } else {
                assert_eq!(mesh.size(), tail as u64);
                assert_eq!(mesh.pieces[0].near, None);
            }
        }
    }

    #[test]
    #[ignore = "requires TAKTVALE_TEST_FIR_CREEK_PACK, CPU only"]
    fn verify_complete_card_permutations_on_the_reference_pack() -> Result<()> {
        let path = std::env::var_os("TAKTVALE_TEST_FIR_CREEK_PACK")
            .map(PathBuf::from)
            .context("Missing TAKTVALE_TEST_FIR_CREEK_PACK")?;
        let pack = Pack::open(&path)?;
        let mut mature_mid = 0;
        for (name, model) in &pack.index.models {
            for (level, page) in model.levels.iter().enumerate() {
                if level == 0 || !page.groups.iter().any(|g| g.material == "sprays") {
                    continue;
                }
                let source = pack.geometry(page)?;
                let mut resident = Model::create(&Cpu, source.clone(), &page.groups);
                Cpu::extend_pinned(&mut resident, 256 << 10);
                assert_eq!(resident.buffer[..source.len()], source);
                let mut tail = source.len();
                for part in resident.pieces {
                    if part.name != "sprays" {
                        assert!(part.near.is_none());
                        continue;
                    }
                    let v = part.vertices.start as usize..part.vertices.end as usize;
                    let i = part.indices.start as usize..part.indices.end as usize;
                    let alt = part.near.context("Expected complete cards")?;
                    let range = alt.start as usize..alt.end as usize;
                    assert_eq!(range.start, tail);
                    tail = range.end;
                    assert_eq!(range.len(), i.len());
                    let mut expected = source[i.clone()].as_chunks::<CARD>().0.to_vec();
                    let mut actual = resident.buffer[range].as_chunks::<CARD>().0.to_vec();
                    assert_eq!(actual.len() * CARD, i.len());
                    let height = |card: &[u8; CARD]| {
                        let offset = v.start + index(card) * STRIDE + 4;
                        f32::from_le_bytes(source[offset..offset + 4].try_into().unwrap())
                    };
                    assert!(actual.windows(2).all(|p| height(&p[0]) >= height(&p[1])));
                    if name.starts_with("fir-") && level == 1 {
                        mature_mid += actual.len();
                    }
                    actual.sort_unstable();
                    expected.sort_unstable();
                    assert_eq!(actual, expected);
                }
                assert_eq!(tail, resident.buffer.len());
            }
        }
        assert_eq!(mature_mid, 6316);
        Ok(())
    }
}
