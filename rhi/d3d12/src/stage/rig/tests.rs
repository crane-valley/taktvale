use super::*;
use crate::{
    Adapter, Options, Validation,
    stage::{Frame, Stage, World},
};

const TRI: [(i16, i16); 3] = [(-4096, -4096), (0, 4096), (4096, -4096)];

fn triangle() -> Vec<u8> {
    let mut data = Vec::new();
    for (x, y) in TRI {
        data.extend(x.to_le_bytes());
        data.extend(y.to_le_bytes());
        data.extend(2048i16.to_le_bytes());
        data.extend([3, 1, 0, 0, 129, 255, 255, 128, 48, 0]);
    }
    for i in [0u32, 4, 8] {
        data.extend(i.to_le_bytes());
    }
    data
}

fn joint() -> Vec<u8> {
    let mut result = Vec::new();
    for v in [12u32, 0, 3, 0] {
        result.extend(v.to_le_bytes());
    }
    for v in [
        0.0f32, 0., 0., 0., 1., 0., 0., 1., 0., 1., 0., 1., 0., 0., 1., 1., 0.125, 0., 0., 0.,
    ] {
        result.extend(v.to_le_bytes());
    }
    for v in [0u32, 0xedbff0, 0, 0] {
        result.extend(v.to_le_bytes());
    }
    assert_eq!(result.len(), JOINT);
    result
}

#[test]
fn reject_invalid_part_and_palette_references() {
    let mut book = triangle();
    for spans in [
        vec![],
        vec![(12, 0)],
        vec![(12, 2)],
        vec![(12, 3), (12, 3)],
        vec![(16, u32::MAX)],
    ] {
        assert!(Parts::new(&book, &spans).is_err());
    }
    let ranges = [(12, 3)];
    assert!(Parts::new(&book, &ranges).is_ok());
    for bad in [1u32, 12, u32::MAX] {
        book[48..52].copy_from_slice(&bad.to_le_bytes());
        assert!(Parts::new(&book, &ranges).is_err());
    }
    let mut book = triangle();
    book[7] = 4;
    assert!(Parts::new(&book, &ranges).is_err());
    let mut pair = triangle();
    pair.extend(triangle());
    assert!(Parts::new(&pair, &[(12, 3), (27, 3)]).is_err());
    for i in 0..3usize {
        pair[108 + i * 4..112 + i * 4].copy_from_slice(&(15 + 4 * i as u32).to_le_bytes());
    }
    assert!(Parts::new(&pair, &[(27, 3), (12, 3)]).is_ok());
}

#[test]
fn validate_whole_groups_and_disjoint_vertices_before_dispatch() {
    let parts = Parts::new(&triangle(), &[(12, 3)]).unwrap();
    let validate = |joints: &[u8], tiles: &[u8]| parts.validate(Pose { joints, tiles });
    let original = joint();
    let mut joints = original.clone();
    assert_eq!(validate(&joints, &[0; 4]).unwrap(), 120);
    for n in [0, 1, 3, 5, 8] {
        assert!(validate(&joints, &vec![0; n]).is_err());
    }
    assert!(validate(&joints, &[1, 0, 0, 0]).is_err());
    assert!(validate(&joints[1..], &[0; 4]).is_err());
    for i in [0, 4, 8, 12, 16, 92] {
        let mut bad = joint();
        bad[i..i + 4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(validate(&bad, &[0; 4]).is_err());
    }
    joints.extend_from_slice(&original);
    let tiles = [0, 0, 0, 0, 1, 0, 0, 0];
    assert!(validate(&joints, &tiles).is_err());
    joints[JOINT + 4] = 3;
    assert!(validate(&joints, &tiles).is_err());
    joints[JOINT + 12] = 1;
    assert_eq!(validate(&joints, &tiles).unwrap(), 240);
    let parts = Parts(vec![(12, 129)]);
    let mut joints = joint();
    joints[8] = 129;
    assert!(
        parts
            .validate(Pose {
                joints: &joints,
                tiles: &[0; 4]
            })
            .is_err()
    );
    assert_eq!(
        parts
            .validate(Pose {
                joints: &joints,
                tiles: &[0; 8]
            })
            .unwrap(),
        5160
    );
}

#[test]
#[ignore = "Requires Windows Graphics Tools and WARP"]
fn warp_checks_vertices_and_reuses_the_draw_slot_with_and_without_a_pose() -> Result<()> {
    let mut stage = Stage::offscreen(
        [65, 65],
        World {
            vertices: &[],
            shadow: 512,
            lamp_shadow: 128,
            background: [0., 0., 0.],
        },
        Options {
            adapter: Adapter::Warp,
            validation: Validation::Debug,
        },
    )?
    .with_rig(&triangle(), &[(12, 3)])?;
    let joints = joint();
    let pose = Pose {
        joints: &joints,
        tiles: &[0; 4],
    };
    let mut frame = Frame {
        light: super::super::tests::light(),
        actors: &[],
        overlay: &[],
    };
    frame.light.lamp = [0., 0., -1.];
    frame.light.lamp_radius = 4.;
    frame.light.emission = [1.; 3];
    assert!(stage.read_pose(Pose { tiles: &[], ..pose }).is_err());
    let bytes = stage.read_pose(pose)?;
    assert_eq!(bytes.len(), 120);
    for (vertex, (x, y)) in bytes.as_chunks::<40>().0.iter().zip(TRI) {
        let expected = [
            f32::from(x) / 8192. + 0.125,
            f32::from(y) / 8192.,
            0.25,
            0.,
            0.,
            -1.,
            237. / 255.,
            128. * 191. / (255. * 255.),
            48. * 240. / (255. * 255.),
            3.,
        ];
        for (field, v) in vertex.as_chunks::<4>().0.iter().zip(expected) {
            let got = f32::from_bits(word(field));
            assert!((got - v).abs() < 0.00001, "{got} != {v}");
        }
    }
    let pixel = (32 * 65 + 32) * 4;
    for _ in 0..3 {
        let lit = stage.capture_posed(&frame, pose)?;
        assert!(lit[pixel] > 120);
        let clear = stage.capture(&frame)?;
        assert_eq!(clear[pixel], 0);
        assert_eq!(stage.timings().unwrap().pose_ns, 0);
    }
    let mut plain = frame;
    plain.actors = &bytes;
    let from_cpu = stage.capture(&plain)?;
    plain.actors = &[];
    assert_eq!(from_cpu, stage.capture_posed(&plain, pose)?);
    assert_eq!(stage.finish()?, 0);
    Ok(())
}
