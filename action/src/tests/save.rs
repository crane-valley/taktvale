use super::*;
use crate::LoadError::*;
use sha2::{Digest, Sha256};

fn roundtrip(a: Arena) -> Arena {
    let bytes = a.save();
    let b = Arena::load(&bytes).unwrap();
    assert_eq!(a, b);
    assert_eq!(b.save(), bytes);
    b
}

#[test]
fn invalid_saves_are_rejected_even_with_repaired_checksums() {
    let (mut a, p, _) = pair(12, 12);
    a.step(&[cmd(p, Attack)]).unwrap();
    a.step(&[]).unwrap();
    let snapshot = a.save();
    for len in 0..SAVE_BYTES {
        assert_eq!(Arena::load(&snapshot[..len]), Err(Length));
    }
    assert_eq!(Arena::load(&[0; SAVE_BYTES + 1]), Err(Length));
    for i in 0..SAVE_BYTES {
        let mut damaged = snapshot;
        damaged[i] ^= 1;
        assert_eq!(
            Arena::load(&damaged),
            Err(if i < 8 { Incompatible } else { Checksum })
        );
    }
    for (index, value) in [
        (12, 0),
        (14, 3),
        (15, 16),
        (16, 16),
        (17, 0),
        (18, 2),
        (19, 2),
        (20, 3),
        (24, 3),
        (28, 1),
        (30, 2),
        (30, 7),
        (44, 1),
        (63, 1),
        (8, 1),
        (8, 3),
        (8, 4),
    ] {
        let mut damaged = snapshot;
        damaged[index] = value;
        let (body, checksum) = damaged.split_at_mut(SAVE_BYTES - 32);
        checksum.copy_from_slice(&Sha256::digest(body));
        assert_eq!(Arena::load(&damaged), Err(InvalidState), "offset {index}");
    }
}

#[test]
fn a_killing_hit_survives_reuse_and_retirement() {
    for generation in [1, u16::MAX] {
        let (mut a, _, _) = pair(3, 12);
        a.slots[0].generation = generation;
        a.step(&[]).unwrap();
        a.step(&[]).unwrap();
        let mut b = roundtrip(a);
        let spawn = b.spawn(0, Side::Player, 0, 0, 12);
        if generation == 1 {
            let id = spawn.unwrap();
            assert_eq!(id, Id(0, 2));
            b = roundtrip(b);
            assert_eq!(b.step(&[cmd(Id(0, 1), Dodge)]), Err(Error::StaleId));
            b.step(&[]).unwrap();
            assert_eq!(b.hp(id), Some(9));
        } else {
            assert_eq!(spawn, Err(Error::InvalidSpawn));
        }
    }
}

#[test]
fn recovery_at_tick_limit_preserves_atomic_failure() {
    let (mut a, p, _) = pair(12, 12);
    a.tick = u32::MAX - 2;
    a.step(&[cmd(p, Dodge)]).unwrap();
    let mut b = roundtrip(a);
    b.step(&[]).unwrap();
    let mut final_state = roundtrip(b);
    assert_eq!(final_state.step(&[]), Err(Error::TickLimit));
    assert_eq!(final_state, b);
}
