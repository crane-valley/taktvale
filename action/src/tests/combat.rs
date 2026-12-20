//! Common trace for the native tests and the checked Linux executable.
use super::*;
use sha2::{Digest, Sha256};
use std::{env, fs::File, io::Write, path::Path};

fn snapshot(row: &mut [u8; 20], arena: &Arena) {
    for (i, slot) in arena.slots[..3].iter().enumerate() {
        let Some(f) = slot.fighter else {
            assert_eq!(slot.generation, 2);
            continue;
        };
        assert_eq!(slot.generation, 1);
        assert_ne!(f.hp, 0);
        row[i * 3] = f.hp;
        if let Some(attack) = f.attack {
            let age = u8::try_from(arena.tick - attack.start).unwrap();
            assert!(age > 0);
            row[i * 3 + 1] = age;
            if i == 2 {
                for (dst, seen) in row[8..10].iter_mut().zip(attack.hit) {
                    *dst = u8::from(seen == Some(1));
                }
            }
        }
        if i < 2 {
            row[i * 3 + 2] = u8::from(arena.tick < f.dodge_until);
        }
    }
}

fn encode(frame: Frame) -> [u8; 20] {
    let mut row = [0; 20];
    snapshot(&mut row, &frame.after);
    let mut last = None;
    for command in frame.commands {
        let Id(slot, 1) = command.actor else {
            panic!("wrong generation")
        };
        assert!(slot < 3 && last < Some(slot));
        last = Some(slot);
        row[10 + usize::from(slot)] = match command.action {
            Attack => 1,
            Dodge => 2,
            _ => panic!("movement outside the stationary subset"),
        };
    }
    // Check order and multiplicity before projecting events onto fixed lanes.
    let mut last = None;
    for event in frame.events {
        let (lane, value) = match event {
            Event::Hit(hit) => {
                let lane = match (hit.target, hit.attacker) {
                    (Id(0, 1), Id(2, 1)) => 13,
                    (Id(1, 1), Id(2, 1)) => 14,
                    (Id(2, 1), Id(0, 1)) => 15,
                    (Id(2, 1), Id(1, 1)) => 16,
                    _ => panic!("unexpected contact {hit:?}"),
                };
                let attack = frame.before.get(hit.attacker).unwrap().attack.unwrap();
                assert_eq!(hit.start, attack.start);
                assert!(hit.window <= 1);
                (lane, hit.window + 1)
            }
            Event::Death(Id(slot @ 0..=2, 1)) => (17 + usize::from(slot), 1),
            _ => panic!("unexpected death"),
        };
        assert!(last < Some(lane), "duplicate or reordered event");
        row[lane] = value;
        last = Some(lane);
    }
    row
}

#[derive(Default)]
struct Corpus {
    input: Vec<u8>,
    output: Vec<u8>,
}

impl Corpus {
    fn replay(&mut self, windup: u8, hp: [u8; 3], requests: &[[u8; 2]]) {
        self.input.extend([requests.len() as u8, windup]);
        self.input.extend(hp);
        let mut arena = Arena::default();
        arena.spawn(0, Side::Player, 3, 3, hp[0]).unwrap();
        arena.spawn(1, Side::Player, 5, 3, hp[1]).unwrap();
        arena
            .spawn_with_windup(2, Side::Enemy, 4, 3, hp[2], windup)
            .unwrap();
        for (t, pair) in requests.iter().enumerate() {
            self.input.extend(pair);
            let mut inputs: Vec<_> = arena
                .ready_players()
                .filter_map(|id| {
                    let action = match pair[usize::from(id.0)] {
                        0 => return None,
                        1 => Attack,
                        2 => Dodge,
                        _ => unreachable!(),
                    };
                    Some(cmd(id, action))
                })
                .collect();
            if t % 2 == 0 {
                inputs.reverse();
            }
            let restored = Arena::load(&arena.save()).unwrap();
            assert_eq!(restored, arena);
            arena = restored;
            let frame = arena.step(&inputs).unwrap();
            assert_eq!(frame.after.tick, t as u32 + 1);
            self.output.extend(encode(frame));
        }
    }
}

fn save(root: &Path, file: &str, bytes: &[u8]) {
    File::create_new(root.join(file))
        .unwrap()
        .write_all(bytes)
        .unwrap();
}

#[test]
fn reference() {
    let mut corpus = Corpus::default();
    for w in 1..=8 {
        corpus.replay(
            w,
            [12, 6, 12],
            &[[2, 1], [0, 0], [1, 0], [0, 0], [0, 0], [0, 0]],
        );
        // Every pair of requests for three ticks, aligned to the first enemy contact.
        for mut code in 0..729 {
            let mut requests = [[1, 1]; 12];
            requests[..usize::from(w - 1)].fill([0, 0]);
            for pair in &mut requests[usize::from(w - 1)..][..3] {
                *pair = [(code % 3) as u8, ((code / 3) % 3) as u8];
                code /= 9;
            }
            corpus.replay(w, [30, 30, 60], &requests);
        }
        let values = [1, 3, 4, 6, 7];
        for a in values {
            for b in values {
                for e in values {
                    corpus.replay(w, [a, b, e], &[[1, 1]; 16]);
                    let mut delayed = [[1, 0]; 16];
                    delayed[usize::from(w - 1)][1] = 2;
                    corpus.replay(w, [a, b, e], &delayed);
                }
            }
        }
        corpus.replay(w, [255; 3], &[[1, 1]; 64]);
    }
    corpus.input.push(0);
    if let Some(root) = env::var_os("TAKTVALE_COMBAT_EVIDENCE") {
        save(Path::new(&root), "combat.in", &corpus.input);
        save(Path::new(&root), "rust.out", &corpus.output);
    }
    for (bytes, expected) in [
        (
            &corpus.input,
            "a5822ff852f3182dc8521e4644821938d9db26a7333699709808cbd5182b2805",
        ),
        (
            &corpus.output,
            "44fc3821cfe71247fcaee97a04fe095d7780171583e511cf1957a8f982e4444e",
        ),
    ] {
        assert_eq!(format!("{:x}", Sha256::digest(bytes)), expected);
    }
}
