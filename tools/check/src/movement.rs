use crate::{digest, io};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path, time::Instant};

pub type Board = [u8; 192];
pub type Point = (i32, i32);
const TILE: i32 = 4096;
const BODY: i32 = 2048;
const XMAX: i32 = 16 * TILE - BODY;
const YMAX: i32 = 12 * TILE - BODY;

// The oracle visits every unit and inspects every cell of the box.
pub fn legal(m: &Board, (x, y): Point) -> bool {
    (0..=XMAX).contains(&x)
        && (0..=YMAX).contains(&y)
        && (y / TILE..=(y + BODY - 1) / TILE).all(|row| {
            (x / TILE..=(x + BODY - 1) / TILE).all(|col| m[(row * 16 + col) as usize] != 1)
        })
}

pub fn walk(m: &Board, mut p: Point, bits: u8) -> Point {
    let bit = |mask: u8| i32::from(bits & mask != 0);
    for (dx, dy) in [(bit(2) - bit(1), 0), (0, bit(8) - bit(4))] {
        if (dx, dy) == (0, 0) {
            continue;
        }
        for _ in 0..512 {
            let next = (p.0 + dx, p.1 + dy);
            if !legal(m, next) {
                break;
            }
            p = next;
        }
    }
    p
}

pub struct Cases(pub u64);
impl Cases {
    pub fn below(&mut self, limit: u32) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (((self.0 >> 32) * u64::from(limit)) >> 32) as u32
    }
    pub fn point(&mut self, m: &Board) -> Point {
        loop {
            let p = (
                self.below(XMAX as u32 + 1) as i32,
                self.below(YMAX as u32 + 1) as i32,
            );
            if legal(m, p) {
                return p;
            }
        }
    }
}

pub fn fixture() -> Board {
    let mut m = [0; 192];
    m[68] = 1;
    m[85] = 1;
    m[35] = 2;
    m[38] = 3;
    m
}

pub fn check(binary: &Path) -> Result<Value> {
    let started = Instant::now();
    let mut counts = BTreeMap::new();
    let mut input = Vec::new();
    let mut expected = Vec::new();
    let mut case = |group: &'static str, m: &Board, a: Point, b: Point, key: u8| {
        assert!(legal(m, a) && legal(m, b), "Invalid fixture {group}");
        input.push(1);
        input.extend(m);
        for n in [a.0, a.1, b.0, b.1] {
            input.extend((n as u16).to_le_bytes());
        }
        input.push(key);
        let (x, y) = walk(m, a, key & 15);
        let (u, v) = walk(m, b, key >> 4);
        for n in [x, y, u, v] {
            expected.extend(n.to_le_bytes());
        }
        *counts.entry(group).or_insert(0usize) += 1;
    };
    let m = fixture();
    let empty = [0; 192];
    for k in 0..=255 {
        case("spawns", &m, (9216, 9216), (29696, 9216), k);
        case("edge", &empty, (0, 0), (XMAX, YMAX), k);
        case("overlap", &empty, (9216, 9216), (9216, 9216), k);
        case("corner", &m, (14080, 14080), (22528, 14080), k);
    }
    for i in 0..192 {
        let mut board = empty;
        board[i] = 1;
        let (x, y) = ((i % 16) as i32 * TILE, (i / 16) as i32 * TILE);
        for gap in [0, 1, 511, 512, 513] {
            for (p, bits) in [
                ((x - BODY - gap, y), 2),
                ((x + TILE + gap, y), 1),
                ((x, y - BODY - gap), 8),
                ((x, y + TILE + gap), 4),
            ] {
                if legal(&board, p) {
                    case("wall-face", &board, p, p, bits * 17);
                }
            }
        }
    }
    for offset in -BODY - 1..=1 {
        case(
            "orthogonal",
            &m,
            (4 * TILE - BODY - 128, 4 * TILE + offset),
            (4 * TILE + offset, 4 * TILE - BODY - 128),
            0x82,
        );
    }
    let mut rng = Cases(305);
    for _ in 0..2048 {
        let mut board = std::array::from_fn(|_| u8::from(rng.below(4) == 0));
        board[35] = 2;
        board[38] = 3;
        case(
            "multi-wall",
            &board,
            rng.point(&board),
            rng.point(&board),
            rng.below(256) as u8,
        );
    }
    input.push(0);
    let setup = started.elapsed().as_secs_f64();
    let started = Instant::now();
    let got = io::exchange(binary, &input, 0, expected.len())?;
    let elapsed = started.elapsed().as_secs_f64();
    ensure!(
        expected.len() == 8683 * 16 && got.len() == expected.len(),
        "Unexpected movement length"
    );
    for (i, (want, real)) in expected
        .as_chunks::<16>()
        .0
        .iter()
        .zip(got.as_chunks::<16>().0.iter())
        .enumerate()
    {
        ensure!(
            want == real,
            "Movement case {i}: expected {want:?}, got {real:?}"
        );
    }
    Ok(
        json!({"cases":counts,"total":expected.len()/16,"input_sha256":digest(&input),
        "output_sha256":digest(&got),"reference_and_setup_s":setup,"adapter_wall_s":elapsed}),
    )
}

#[test]
fn contact_and_slide() {
    assert_eq!(walk(&fixture(), (14080, 14080), 10), (14592, 14336));
    assert_eq!(walk(&fixture(), (0, 0), 5), (0, 0));
}
