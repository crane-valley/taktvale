use super::*;

fn light() -> Lighting {
    Lighting {
        clip: [
            [1., 0., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
        shadow: [[0.8, 0., 0.6, 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
        eye: [0., 0., -3.],
        seconds: 0.,
        toward_sun: [0.6, 0., -0.8],
        normal_bias: 0.002,
        sunlight: [1.; 3],
        depth_bias: 0.0001,
        sky: [0.1; 3],
        ground: [0.1; 3],
        mist: [0.; 3],
        fog_density: 0.,
        lamp: [0.; 3],
        lamp_radius: 1.,
        emission: [0.; 3],
    }
}

#[test]
fn hlsl_uniform_layout_and_cooked_entry_points() {
    let data = light().pack([1024, 512], 2048).unwrap();
    let read =
        |index: usize| f32::from_le_bytes(data[4 * index..4 * index + 4].try_into().unwrap());
    assert_eq!(
        [read(16), read(18), read(30), read(35)],
        [0.8, 0.6, -3., 0.002]
    );
    assert_eq!([read(60), read(61), read(62)], [1024., 512., 2048.]);
    let mut invalid = light();
    invalid.lamp_radius = 0.;
    assert!(invalid.pack([1, 1], 512).is_ok());
    invalid.emission = [1.; 3];
    assert!(invalid.pack([1, 1], 512).is_err());
    invalid = light();
    invalid.seconds = f32::NAN;
    assert!(invalid.pack([1, 1], 512).is_err());
    let info: Value = serde_json::from_str(SHADER_MANIFEST).unwrap();
    assert_eq!(info["artifact_identity"]["algorithm"], "BLAKE3-256");
    let entries = info["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 7);
    for (entry, code) in entries.iter().zip([
        SUN_VS, SCENE_VS, SCENE_PS, HUD_VS, HUD_PS, RESOLVE_VS, RESOLVE_PS,
    ]) {
        assert!(code.starts_with(b"DXBC"));
        assert_eq!(entry["dxil"]["bytes"], code.len());
    }
}

fn quad([x, y, z]: [f32; 3], r: f32, rgb: [f32; 3], material: f32) -> Vec<u8> {
    let mut bytes = Vec::new();
    for (i, j) in [
        (-1., -1.),
        (-1., 1.),
        (1., -1.),
        (1., -1.),
        (-1., 1.),
        (1., 1.),
    ] {
        for value in [
            x + r * i,
            y + r * j,
            z,
            0.,
            0.,
            -1.,
            rgb[0],
            rgb[1],
            rgb[2],
            material,
        ] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    bytes
}

#[test]
#[ignore = "Requires Windows Graphics Tools and WARP"]
fn warp_draws_depth_shadow_and_overlay_through_slot_reuse() -> Result<()> {
    let options = Options {
        adapter: crate::Adapter::Warp,
        validation: crate::Validation::Debug,
    };
    let base = quad([0., 0., 0.75], 0.9, [0.5; 3], 0.);
    let actor = quad([0.375, 0., 0.25], 0.14, [0., 1., 0.], 3.);
    let hud = quad([32., 32., 0.], 4., [1., 0., 0.], 0.5);
    let mut stage = Stage::offscreen(
        [65, 65],
        World {
            vertices: &base,
            shadow: 512,
            background: [0., 0., 0.5],
        },
        options,
    )?;
    let mut frame = Frame {
        light: light(),
        actors: &[],
        overlay: &[],
    };
    assert!(stage.present(&frame).is_err());
    assert!(stage.resize([17, 17]).is_err());
    frame.actors = &actor[..119];
    assert!(stage.capture(&frame).is_err());
    frame.actors = &[];
    let lit = stage.capture(&frame)?;
    assert_eq!(lit.len(), 65 * 65 * 4);
    let pixel = |bytes: &[u8], x: usize, y: usize| -> [u8; 4] {
        let i = (y * 65 + x) * 4;
        bytes[i..i + 4].try_into().unwrap()
    };
    assert_eq!(pixel(&lit, 0, 0)[3], 255);
    assert!(pixel(&lit, 0, 0)[2] > 180);
    assert!(pixel(&lit, 32, 32)[0] > 150);
    frame.actors = &actor;
    let dim = stage.capture(&frame)?;
    assert!(pixel(&dim, 32, 32)[0] < 90);
    assert_eq!(pixel(&dim, 44, 32), [0, 255, 0, 255]);
    frame.overlay = &hud;
    let composed = stage.capture(&frame)?;
    let [red, green, blue, alpha] = pixel(&composed, 32, 32);
    assert!(red > 180 && green < 55 && green == blue && alpha == 255);
    for _ in 0..IN_FLIGHT {
        assert_eq!(stage.capture(&frame)?, composed);
    }
    frame.actors = &[];
    frame.overlay = &[];
    assert_eq!(stage.capture(&frame)?, lit);
    assert_eq!(stage.timings().unwrap().submission, (5 + IN_FLIGHT) as u64);
    assert_eq!(stage.finish()?, 0);
    Ok(())
}

#[test]
#[ignore = "Requires Windows Graphics Tools and WARP"]
fn warp_lights_both_sides_of_a_leaf_but_respects_a_caster() -> Result<()> {
    let mut leaf = quad([0., 0., 0.75], 0.9, [0.5; 3], 4.);
    for vertex in leaf.as_chunks_mut::<40>().0 {
        vertex[20..24].copy_from_slice(&1f32.to_le_bytes());
    }
    let actor = quad([0.375, 0., 0.25], 0.14, [0., 1., 0.], 3.);
    let mut stage = Stage::offscreen(
        [65, 65],
        World {
            vertices: &leaf,
            shadow: 512,
            background: [0.; 3],
        },
        Options {
            adapter: crate::Adapter::Warp,
            validation: crate::Validation::Debug,
        },
    )?;
    let mut frame = Frame {
        light: light(),
        actors: &[],
        overlay: &[],
    };
    let mid = (32 * 65 + 32) * 4 + 1;
    let open = stage.capture(&frame)?[mid];
    frame.actors = &actor;
    let shaded = stage.capture(&frame)?[mid];
    assert_eq!(stage.finish()?, 0);
    println!("Backlit leaf green codes: open {open}, behind caster {shaded}");
    // Both expected values lie on the power-law branch of the sRGB curve.
    let encode = |linear: f32| ((1.055 * linear.powf(1. / 2.4) - 0.055) * 255.).round() as u8;
    assert!(open.abs_diff(encode(0.5 * (0.1 + 0.8 * 0.63))) <= 1);
    assert!(shaded.abs_diff(encode(0.5 * 0.1)) <= 1);
    Ok(())
}

#[test]
#[ignore = "Requires Windows Graphics Tools and WARP"]
fn warp_averages_scene_and_overlay_coverage_in_linear_light() -> Result<()> {
    let mut stage = Stage::offscreen_sampled(
        [65, 65],
        World {
            vertices: &[],
            shadow: 512,
            background: [0.; 3],
        },
        Options {
            adapter: crate::Adapter::Warp,
            validation: crate::Validation::Debug,
        },
        Sampling::Four,
    )?;
    assert_eq!(stage.info()?["stage_samples"], 4);
    let actor = quad([-0.5, 0., 0.5], 0.5, [1., 0., 0.], 3.);
    let hud = quad([30.5, 32.5, 0.], 2., [0., 1., 0.], 1.);
    let mut frame = Frame {
        light: light(),
        actors: &actor,
        overlay: &[],
    };
    let pixel = |b: &[u8], x: usize| -> [u8; 4] {
        let i = (32 * 65 + x) * 4;
        b[i..i + 4].try_into().unwrap()
    };
    let sample = stage.measure(&frame)?;
    let scene = stage.capture(&frame)?;
    assert!(stage.timings().unwrap().submission > sample.submission);
    assert_eq!(pixel(&scene, 31), [255, 0, 0, 255]);
    assert_eq!(pixel(&scene, 33), [0, 0, 0, 255]);
    // Two of four samples have linear red = 1 on this edge.
    let [red, g, b, a] = pixel(&scene, 32);
    assert!((187..=189).contains(&red), "sRGB half red {red}");
    assert_eq!([g, b, a], [0, 0, 255]);
    frame.actors = &[];
    frame.overlay = &hud;
    let overlay = stage.capture(&frame)?;
    let [r, green, b, a] = pixel(&overlay, 32);
    assert!((187..=189).contains(&green), "sRGB half green {green}");
    assert_eq!([r, b, a], [0, 0, 255]);
    assert_eq!(pixel(&overlay, 31), [0, 255, 0, 255]);
    frame.actors = &actor;
    frame.overlay = &[];
    for _ in 0..=IN_FLIGHT {
        let previous = stage.timings().unwrap();
        assert!(stage.measure(&frame)?.submission > previous.submission);
        assert_eq!(stage.capture(&frame)?, scene);
    }
    assert!(stage.timings().is_some());
    // A strip from x=32 to 32.25 covers only the sample at x=32.125 on WARP.
    // In either gradient direction it shades at 0.5, then resolves at 0.125.
    for flip in [false, true] {
        let strip = |overlay: bool| {
            let mut data = if overlay {
                quad([32., 32.5, 0.], 10., [0.; 3], 1.)
            } else {
                quad([0., 0., 0.5], 0.5, [0.; 3], 3.)
            };
            for vertex in data.as_chunks_mut::<40>().0 {
                let right = f32::from_le_bytes(vertex[..4].try_into().unwrap())
                    > if overlay { 32. } else { 0. };
                let pos: f32 = if overlay {
                    if right { 32.25 } else { 32. }
                } else if right {
                    -0.5 / 65.
                } else {
                    -1. / 65.
                };
                vertex[..4].copy_from_slice(&pos.to_le_bytes());
                vertex[24..28]
                    .copy_from_slice(&(if right ^ flip { 1_f32 } else { 0. }).to_le_bytes());
            }
            data
        };
        let actor = strip(false);
        let hud = strip(true);
        for (actors, overlay) in [(actor.as_slice(), &[][..]), (&[][..], hud.as_slice())] {
            let image = stage.capture(&Frame {
                light: light(),
                actors,
                overlay,
            })?;
            let [red, g, b, alpha] = pixel(&image, 32);
            assert!(
                red.abs_diff(99) <= 2,
                "Partial coverage gradient {red}, HUD {}, flip {flip}",
                !overlay.is_empty()
            );
            assert_eq!([g, b, alpha], [0, 0, 255]);
        }
    }
    assert_eq!(stage.finish()?, 0);
    Ok(())
}
