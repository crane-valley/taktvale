use std::{fs, process::Command};
use taktvale_compound::{Asset, MAX_BYTES, Rig, decode};

const MODEL: &[u8] = include_bytes!("../examples/ashwing.physics.json");
const SOURCE: &[u8] = br#"{
    "version":1,"model":"m",
    "materials":[{"id":"r","friction_permille":1000,"restitution_permille":40}],
    "parts":[{"id":"p","damage_permille":2000,"break_hp":16909060}],
    "bodies":[{"id":"b","bone":"k",
        "mass":{"grams":65538,"center":[-1,0,1],"inertia_g_cm2":[4294967300,4294967300,4294967300]},
        "shapes":[{"id":"s","material":"r","part":"p",
            "channels":{"movement":"block","damage":"overlap","cloth":"block","ragdoll":"overlap"},
            "center":[1000,-1000,0],"rotation":[-300,10,0,32767],
            "geometry":{"kind":"sphere","radius":65536}}]}]
}"#;

// Written against the v1 wire layout, including signed coordinates and 64-bit inertia.
const GOLDEN: &[u8] = &[
    84, 86, 67, 80, 1, 0, 1, 1, 1, 1, 0, 1, 109, 1, 114, 232, 3, 40, 0, 1, 112, 208, 7, 4, 3, 2, 1,
    1, 98, 1, 107, 2, 0, 1, 0, 255, 255, 255, 255, 0, 0, 0, 0, 1, 0, 0, 0, 4, 0, 0, 0, 1, 0, 0, 0,
    4, 0, 0, 0, 1, 0, 0, 0, 4, 0, 0, 0, 1, 0, 0, 0, 1, 1, 115, 0, 0, 134, 1, 232, 3, 0, 0, 24, 252,
    255, 255, 0, 0, 0, 0, 212, 254, 10, 0, 0, 0, 255, 127, 0, 0, 0, 1, 0,
];

#[test]
fn version_one_has_a_fixed_wire_encoding_and_strict_entry_points() {
    let rig = Rig::read_json(SOURCE).unwrap();
    assert_eq!(rig.cook(), GOLDEN);
    let loaded = Rig::from_cooked(GOLDEN).unwrap();
    assert_eq!(
        serde_json::to_vec(loaded.asset()).unwrap(),
        serde_json::to_vec(rig.asset()).unwrap()
    );
    assert_eq!(loaded.cook(), GOLDEN);
    assert!(Rig::read_json(GOLDEN).is_err());
    assert!(Rig::from_cooked(SOURCE).is_err());
    assert!(Rig::from_cooked(&vec![0; MAX_BYTES + 1]).is_err());
}

#[test]
fn cooking_resolves_references_and_ignores_author_order() {
    let original = Rig::read_json(MODEL).unwrap();
    let payload = original.cook();
    assert!(payload.len() < MODEL.len());
    let mut edited: Asset = decode(MODEL).unwrap();
    edited.parts.reverse();
    edited.materials.reverse();
    edited.bodies.reverse();
    edited.joints.reverse();
    for b in &mut edited.bodies {
        b.shapes.reverse();
    }
    assert_eq!(Rig::compile(edited).unwrap().cook(), payload);
    let loaded = Rig::read(&payload).unwrap();
    assert_eq!(loaded.cook(), payload);
    assert_eq!(
        serde_json::to_vec(loaded.asset()).unwrap(),
        serde_json::to_vec(original.asset()).unwrap()
    );
    let slots = loaded.indexed();
    for (b, authored) in slots.bodies.iter().zip(&original.asset().bodies) {
        for (s, link) in b.shapes.iter().zip(&authored.shapes) {
            assert_eq!(slots.materials[usize::from(s.material)].id, link.material);
            assert_eq!(slots.parts[usize::from(s.part)].id, link.part);
        }
    }
    for (j, link) in slots.joints.iter().zip(&original.asset().joints) {
        assert_eq!(slots.bodies[usize::from(j.parent)].id, link.parent);
        assert_eq!(slots.bodies[usize::from(j.child)].id, link.child);
    }
}

#[test]
fn recooked_materials_only_update_replaced_instances() {
    use taktvale_compound::{Pose, World};
    let pose: Pose =
        decode(br#"{"version":1,"model":"m","bones":[{"id":"k","position":[0,0,0]}]}"#).unwrap();
    let mut world = World::default();
    {
        let rig = Rig::from_cooked(GOLDEN).unwrap();
        world.place("first", &rig, &pose).unwrap();
        world.place("second", &rig, &pose).unwrap();
    }
    let mut edit: Asset = decode(SOURCE).unwrap();
    edit.materials[0].friction_permille = 721;
    let mut expected = GOLDEN.to_vec();
    expected[15..17].copy_from_slice(&721u16.to_le_bytes());
    let bytes = Rig::compile(edit).unwrap().cook();
    assert_eq!(bytes, expected);
    let updated = Rig::from_cooked(&bytes).unwrap();
    world.place("second", &updated, &pose).unwrap();
    let surfaces = |world: &World| {
        world
            .shapes()
            .map(|s| (s.surface.friction_permille, s.surface.restitution_permille))
            .collect::<Vec<_>>()
    };
    assert_eq!(surfaces(&world), [(1000, 40), (721, 40)]);
    let mut invalid = pose;
    invalid.bones.clear();
    assert!(world.place("first", &updated, &invalid).is_err());
    assert_eq!(surfaces(&world), [(1000, 40), (721, 40)]);
}

#[test]
fn reject_truncation_trailing_data_and_malformed_fields() {
    for end in 0..GOLDEN.len() {
        assert!(Rig::from_cooked(&GOLDEN[..end]).is_err(), "cut {end}");
    }
    let mut bytes = GOLDEN.to_vec();
    bytes.push(0);
    assert!(Rig::read(&bytes).is_err());
    for (field, value) in [
        (0, 0),
        (4, 2),
        (6, 2),
        (7, 0),
        (8, 65),
        (9, 65),
        (10, 1),
        (11, 49),
        (12, 255),
        (12, b'A'),
        (16, 255),
        (18, 255),
        (22, 255),
        (38, 0),
        (54, 255),
        (71, 0),
        (71, 129),
        (74, 1),
        (75, 1),
        (76, 3),
        (77, 4),
        (81, 1),
        (98, 4),
        (101, 2),
    ] {
        let mut broken = GOLDEN.to_vec();
        broken[field] = value;
        assert!(Rig::from_cooked(&broken).is_err(), "field {field}");
    }
    let mut broken = GOLDEN.to_vec();
    broken[90..98].fill(0);
    assert!(Rig::from_cooked(&broken).is_err());
    broken[91] = 128;
    assert!(Rig::from_cooked(&broken).is_err());
}

#[test]
fn reject_invalid_joint_graph_order_and_noncanonical_bytes() {
    let rig = Rig::read(MODEL).unwrap();
    let data = rig.cook();
    let base = data.len() - 39 * rig.indexed().joints.len();
    for (field, value) in [(0, 255), (1, 255), (2, 2), (0, data[base + 1]), (28, 127)] {
        let mut bytes = data.clone();
        bytes[base + field] = value;
        assert!(Rig::from_cooked(&bytes).is_err(), "joint field {field}");
    }
    let mut duplicate = data.clone();
    duplicate[base + 40] = data[base + 1];
    assert!(Rig::from_cooked(&duplicate).is_err());
    let mut unsorted = data.clone();
    unsorted[base..base + 78].rotate_left(39);
    assert!(Rig::from_cooked(&unsorted).is_err());
    for i in (0..data.len()).step_by(7) {
        let mut mutated = data.clone();
        mutated[i] ^= 0x80;
        if let Ok(parsed) = Rig::from_cooked(&mutated) {
            assert_eq!(parsed.cook(), mutated, "byte {i}");
        }
    }
}

#[test]
fn cli_keeps_existing_files_and_matches_queries_and_motion_byte_for_byte() {
    let temp = std::env::temp_dir().join(format!(
        "taktvale-physics-{}-{}.tvcp",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let bin = env!("CARGO_BIN_EXE_taktvale-compound");
    let source = "examples/ashwing.physics.json";
    let cook = || {
        Command::new(bin)
            .args(["cook", source])
            .arg(&temp)
            .output()
            .unwrap()
    };
    let result = cook();
    assert!(result.status.success(), "{:?}", result.stderr);
    let payload = fs::read(&temp).unwrap();
    assert_eq!(payload, Rig::read(MODEL).unwrap().cook());
    let failed = Command::new(bin)
        .args(["cook", "examples/standing.json"])
        .arg(&temp)
        .output()
        .unwrap();
    assert!(!failed.status.success());
    assert!(!cook().status.success());
    assert_eq!(fs::read(&temp).unwrap(), payload);
    for request in ["standing", "lowered", "whip"] {
        let inspect = |file: &std::path::Path| {
            Command::new(bin)
                .arg("inspect")
                .arg(file)
                .arg(format!("examples/{request}.json"))
                .output()
                .unwrap()
        };
        let json = inspect(source.as_ref());
        let cooked = inspect(&temp);
        assert!(json.status.success() && cooked.status.success());
        assert_eq!(cooked.stdout, json.stdout);
    }
    fs::remove_file(temp).unwrap();
}

#[test]
fn largest_tables_keep_the_highest_slots_live_and_independent() {
    use taktvale_compound::{
        Bone, Joint, MAX_BODIES, MAX_PARTS, MAX_SHAPES, Pose, Rotation, World,
    };
    let mut data: Asset = decode(SOURCE).unwrap();
    let material = data.materials.pop().unwrap();
    let part = data.parts.pop().unwrap();
    let body = data.bodies.pop().unwrap();
    for i in 0..MAX_PARTS {
        let mut m = material.clone();
        m.id = format!("m{i:02}");
        data.materials.push(m);
        let mut p = part.clone();
        p.id = format!("p{i:02}");
        data.parts.push(p);
    }
    let mut pose = Pose {
        version: 1,
        model: data.model.clone(),
        bones: vec![],
        broken_parts: vec![],
        disabled_shapes: vec![],
    };
    for i in 0..MAX_BODIES {
        let mut b = body.clone();
        b.id = format!("b{i:02}");
        b.bone = format!("k{i:02}");
        b.shapes = (0..2)
            .map(|j| {
                let mut s = body.shapes[0].clone();
                s.id = format!("s{:03}", i * 2 + j);
                s.part = data.parts[i].id.clone();
                s.material = data.materials[i].id.clone();
                s
            })
            .collect();
        pose.bones.push(Bone {
            id: b.bone.clone(),
            position: [0; 3],
            rotation: Rotation::default(),
        });
        if i > 0 {
            data.joints.push(Joint {
                parent: data.bodies[i - 1].id.clone(),
                child: b.id.clone(),
                parent_anchor: [0; 3],
                child_anchor: [0; 3],
                lower_deg: [-180; 3],
                upper_deg: [180; 3],
                collide: true,
            });
        }
        data.bodies.push(b);
    }
    let payload = Rig::compile(data).unwrap().cook();
    let rig = Rig::from_cooked(&payload).unwrap();
    assert_eq!(rig.cook(), payload);
    pose.bones.reverse();
    let mut world = World::default();
    world.place("max", &rig, &pose).unwrap();
    assert_eq!(world.shapes().count(), MAX_SHAPES);
    assert_eq!(world.shapes().last().unwrap().surface.id, "m63");
    pose.disabled_shapes.push("s127".into());
    world.place("max", &rig, &pose).unwrap();
    assert_eq!(world.shapes().count(), MAX_SHAPES - 1);
    pose.broken_parts.push("p63".into());
    world.place("max", &rig, &pose).unwrap();
    assert_eq!(world.shapes().count(), MAX_SHAPES - 2);
    assert_eq!(world.shapes().last().unwrap().material, "m62");
    assert_eq!(world.joint_pairs("max").unwrap().len(), MAX_BODIES - 1);
}

#[test]
fn built_in_rigs_are_shared_across_threads_and_never_fall_back_to_json() {
    use taktvale_compound::EmbeddedRig;
    static RIG: EmbeddedRig = EmbeddedRig::new(GOLDEN);
    static WRONG: EmbeddedRig = EmbeddedRig::new(SOURCE);
    let worker = std::thread::spawn(|| RIG.get().unwrap());
    assert!(std::ptr::eq(RIG.get().unwrap(), worker.join().unwrap()));
    assert!(WRONG.get().is_err());
    assert!(WRONG.get().is_err());
}
