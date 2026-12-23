//! Measure warm in-memory loads and pose publication separately. No GPU or window.
use serde_json::json;
use std::{env, fs::File, hint::black_box, io::Read, path::Path, time::Instant};
use taktvale_compound::{Bone, MAX_BYTES, Pose, Rig, Rotation, World};

const SAMPLES: usize = 17;
const BATCH: usize = 128;

struct Case {
    bytes: Vec<u8>,
    rig: Rig,
    load: Vec<u128>,
    place: Vec<u128>,
}

fn read(path: &Path) -> Case {
    let mut bytes = Vec::new();
    File::open(path)
        .unwrap()
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .unwrap();
    Case {
        rig: Rig::read(&bytes).expect("read rig"),
        bytes,
        load: Vec::with_capacity(SAMPLES),
        place: Vec::with_capacity(SAMPLES),
    }
}

fn pose(rig: &Rig, turn: i32) -> Pose {
    let asset = rig.asset();
    Pose {
        version: 1,
        model: asset.model.clone(),
        bones: asset
            .bodies
            .iter()
            .map(|b| Bone {
                id: b.bone.clone(),
                position: [i64::from(turn) * 17, 4096, -8192],
                rotation: Rotation([0, turn, 0, 100]),
            })
            .collect(),
        disabled_shapes: vec![],
        broken_parts: vec![],
    }
}

fn sample(case: &mut Case, poses: &[Pose; 2], warmup: bool) {
    let start = Instant::now();
    for _ in 0..BATCH {
        black_box(Rig::read(black_box(&case.bytes)).unwrap());
    }
    let load = start.elapsed().as_nanos();
    let start = Instant::now();
    for i in 0..BATCH {
        let mut world = World::default();
        world
            .place("guardian", black_box(&case.rig), black_box(&poses[i % 2]))
            .unwrap();
        black_box(world);
    }
    let place = start.elapsed().as_nanos();
    if !warmup {
        case.load.push(load);
        case.place.push(place);
    }
}

fn main() {
    let paths: Vec<_> = env::args_os().skip(1).collect();
    assert!(
        (1..=2).contains(&paths.len()),
        "measure_physics ASSET [EQUIVALENT_ASSET]"
    );
    let mut cases: Vec<_> = paths.iter().map(|p| read(Path::new(p))).collect();
    let poses = [pose(&cases[0].rig, -7), pose(&cases[0].rig, 7)];
    if cases.len() == 2 {
        assert_eq!(
            serde_json::to_vec(cases[0].rig.asset()).unwrap(),
            serde_json::to_vec(cases[1].rig.asset()).unwrap(),
            "different authored data"
        );
    }
    for i in 0..(SAMPLES + 2) {
        let n = cases.len();
        for j in 0..n {
            sample(&mut cases[(i + j) % n], &poses, i < 2);
        }
    }
    let timings: Vec<_> = cases
        .iter()
        .map(|case| {
            json!({
                "bytes":case.bytes.len(),
                "load_batch_ns":case.load,
                "place_batch_ns":case.place,
            })
        })
        .collect();
    println!(
        "{}",
        json!({
            "version":1, "model":poses[0].model, "batch":BATCH,
            "samples":SAMPLES, "warmup":2, "cases":timings
        })
    );
}
