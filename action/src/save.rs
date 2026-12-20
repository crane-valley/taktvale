//! Portable rules-1 arena snapshots. Trace JSON omits per-fighter wind-up.
use super::{Arena, Attack, SLOTS, Side};
use sha2::{Digest, Sha256};

const HEADER: &[u8; 8] = b"TVAS\x01\x00\x01\x01";
const SLOT_BYTES: usize = 24;
const BODY: usize = 12 + SLOTS * SLOT_BYTES;
pub const SAVE_BYTES: usize = BODY + 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LoadError {
    Length,
    Incompatible,
    Checksum,
    InvalidState,
}

use LoadError::*;

impl Arena {
    /// Encode a committed tick boundary. The checksum detects accidental damage.
    pub fn save(&self) -> [u8; SAVE_BYTES] {
        let mut bytes = [0; SAVE_BYTES];
        bytes[..8].copy_from_slice(HEADER);
        bytes[8..12].copy_from_slice(&self.tick.to_le_bytes());
        for (row, slot) in bytes[12..BODY]
            .as_chunks_mut::<SLOT_BYTES>()
            .0
            .iter_mut()
            .zip(self.slots)
        {
            row[..2].copy_from_slice(&slot.generation.to_le_bytes());
            let Some(f) = slot.fighter else { continue };
            let side = match f.side {
                Side::Player => 1,
                Side::Enemy => 2,
            };
            row[2..7].copy_from_slice(&[side, f.x, f.y, f.hp, f.windup]);
            row[8..12].copy_from_slice(&f.dodge_until.to_le_bytes());
            if let Some(a) = f.attack {
                row[7] = 1;
                row[12..16].copy_from_slice(&a.start.to_le_bytes());
                for (pair, hit) in row[16..].as_chunks_mut::<2>().0.iter_mut().zip(a.hit) {
                    pair.copy_from_slice(&hit.unwrap_or(0).to_le_bytes());
                }
            }
        }
        let (body, checksum) = bytes.split_at_mut(BODY);
        checksum.copy_from_slice(&Sha256::digest(body));
        bytes
    }

    /// Validate a snapshot without changing the running arena. This does not
    /// establish reachability from a particular scenario or authenticate a sender.
    pub fn load(bytes: &[u8]) -> Result<Self, LoadError> {
        if bytes.len() != SAVE_BYTES {
            return Err(Length);
        }
        if &bytes[..8] != HEADER {
            return Err(Incompatible);
        }
        if bytes[BODY..] != Sha256::digest(&bytes[..BODY])[..] {
            return Err(Checksum);
        }
        let tick = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        let mut arena = Self {
            tick,
            ..Self::default()
        };
        for (i, row) in bytes[12..BODY]
            .as_chunks::<SLOT_BYTES>()
            .0
            .iter()
            .enumerate()
        {
            let generation = u16::from_le_bytes([row[0], row[1]]);
            arena.slots[i].generation = generation;
            let side = match row[2] {
                0 if row[3..].iter().all(|&v| v == 0) => continue,
                1 => Side::Player,
                2 => Side::Enemy,
                _ => return Err(InvalidState),
            };
            arena
                .spawn_with_windup(i as u8, side, row[3], row[4], row[5], row[6])
                .map_err(|_| InvalidState)?;
            let f = arena.slots[i].fighter.as_mut().unwrap();
            f.dodge_until = u32::from_le_bytes(row[8..12].try_into().unwrap());
            if f.dodge_until != 0
                && (side != Side::Player
                    || f.dodge_until < 2
                    || f.dodge_until > tick.saturating_add(1))
            {
                return Err(InvalidState);
            }
            match row[7] {
                0 if row[12..].iter().all(|&v| v == 0) => continue,
                1 => (),
                _ => return Err(InvalidState),
            }
            let start = u32::from_le_bytes(row[12..16].try_into().unwrap());
            let age = tick.checked_sub(start).ok_or(InvalidState)?;
            if !(1..=u32::from(f.windup) + 2).contains(&age) || f.dodge_until > start {
                return Err(InvalidState);
            }
            let mut hit = [None; SLOTS];
            for (target, pair) in row[16..].as_chunks::<2>().0.iter().enumerate() {
                let g = u16::from_le_bytes([pair[0], pair[1]]);
                if g != 0 {
                    if target == i || age != u32::from(f.windup) + 1 {
                        return Err(InvalidState);
                    }
                    hit[target] = Some(g);
                }
            }
            f.attack = Some(Attack { start, hit });
        }
        // A hit can outlive its victim for one boundary, even if the slot
        // has already been reused or retired.
        for (_, f) in arena.living() {
            let Some(a) = f.attack else { continue };
            for (seen, slot) in a.hit.into_iter().zip(arena.slots) {
                let Some(g) = seen else { continue };
                let same_target =
                    slot.generation == g && slot.fighter.is_some_and(|other| other.side != f.side);
                if !same_target && slot.generation != g.checked_add(1).unwrap_or(0) {
                    return Err(InvalidState);
                }
            }
        }
        Ok(arena)
    }
}
