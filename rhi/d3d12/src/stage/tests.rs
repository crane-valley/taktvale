use super::*;

#[test]
fn cache_preference_is_local_to_the_request() {
    let request = DeviceRequest::from(Options::default()).without_pipeline_cache();
    assert!(!request.pipeline_cache);
    assert!(DeviceRequest::from(Options::default()).pipeline_cache);
}

#[test]
#[ignore = "requires a D3D12 hardware adapter"]
fn hardware_stage_can_decline_the_pipeline_library() -> Result<()> {
    let world = World {
        vertices: &[],
        shadow: 512,
        lamp_shadow: 0,
        background: [0.; 3],
    };
    let request = DeviceRequest::from(Options::default()).without_pipeline_cache();
    let mut stage = request.offscreen([32, 32], world, Settings::default())?;
    assert_eq!(stage.info()?["software"], false);
    let info = stage.pipeline_cache();
    assert_eq!(info["source"], "disabled");
    assert_eq!(info["save"], "none");
    assert_eq!(info["read_bytes"], 0);
    assert_eq!(info["written_bytes"], 0);
    stage.finish()?;
    Ok(())
}

#[test]
#[ignore = "requires a Windows desktop and D3D12 WARP"]
fn present_inside_native_window_lifetime() -> Result<()> {
    use crate::Adapter;
    use taktvale_shell::{Event, Shell};
    use taktvale_windows::window;

    let config = window::Config {
        title: "Taktvale stage test".into(),
        size: [320, 240],
        full: false,
        activate: false,
        assets: std::env::temp_dir(),
        folder: std::env::temp_dir(),
    };
    window::run(&config, |shell| -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let window = loop {
            let wait = deadline.saturating_duration_since(Instant::now());
            ensure!(!wait.is_zero(), "Timed out waiting for the window");
            match shell.next(Some(wait)) {
                Some(Event::Shown(window)) => break window,
                Some(Event::Stop | Event::Gone) | None => anyhow::bail!("Missing window"),
                _ => {}
            }
        };
        let scene = || World {
            vertices: &[],
            shadow: 512,
            lamp_shadow: 0,
            background: [0.03, 0.08, 0.12],
        };
        let frame = Frame {
            light: light(),
            actors: &[],
            overlay: &[],
        };
        let options = Options {
            adapter: Adapter::Warp,
            ..Options::default()
        };
        let mut stage = Stage::window(window, config.size, scene(), options)?;
        assert_eq!(stage.present(&frame)?, Presentation::Submitted);
        let _ = shell.next(Some(Duration::ZERO));
        stage.resize([0, 0])?;
        assert_eq!(stage.present(&frame)?, Presentation::Suspended);
        stage.resize(config.size)?;
        assert_eq!(stage.present(&frame)?, Presentation::Submitted);
        drop(stage);
        let (mut reopened, _) = ScopedStage::prepare_with_device(
            Some(Box::new(window)),
            config.size,
            scene(),
            DeviceRequest::from(options).without_pipeline_cache(),
            Settings::default(),
            false,
        )?;
        assert_eq!(reopened.present(&frame)?, Presentation::Submitted);
        reopened.finish()?;
        Ok(())
    })?
}

pub(super) fn light() -> Lighting {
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
fn a_failed_device_open_reaches_the_owner_without_retrying() {
    let job = crate::startup::Worker::start("failed-device", |_| anyhow::bail!("driver failed"))
        .expect("start worker");
    assert_eq!(
        DeviceStart(job).finish().err().unwrap().to_string(),
        "driver failed"
    );
}

#[test]
fn the_queue_reserves_space_for_both_existing_workers() {
    assert!(!queue_worker(1));
    assert!(!queue_worker(3));
    assert!(queue_worker(4));
    assert!(queue_worker(6));
}

#[test]
fn landscape_worker_respects_the_upload_size_and_pipeline_budget() {
    assert!(!upload::use_worker((64 << 20) - 1, 6));
    assert!(!upload::use_worker(2 * PAGE, 2));
    assert!(upload::use_worker(64 << 20, 3));
    assert!(upload::use_worker(2 * PAGE, 6));
}

#[test]
#[ignore = "run with Windows Graphics Tools on the software adapter"]
fn prepared_landscape_joins_before_returning_an_output_error() -> Result<()> {
    let platform = Platform::open(Options {
        adapter: crate::Adapter::Warp,
        validation: crate::Validation::Debug,
    })?;
    let world = quad([0., 0., 0.5], 0.8, [0.5; 3], 0.);
    let result = upload::with_landscape(&platform.device, &world, true, || -> Result<()> {
        anyhow::bail!("output failed")
    });
    assert_eq!(
        result.err().context("Missing output error")?.to_string(),
        "output failed"
    );
    let (_, ready) = upload::with_landscape(&platform.device, &world, true, || Ok(()))?;
    assert_eq!(ready.context("Expected upload worker")?.len(), 1);
    assert_eq!(platform.check_messages()?, 0);
    Ok(())
}

#[test]
#[ignore = "run with Windows Graphics Tools on the software adapter"]
fn a_failed_queue_is_not_replaced_by_an_on_demand_queue() -> Result<()> {
    let platform = Platform::open(Options {
        adapter: crate::Adapter::Warp,
        validation: crate::Validation::Debug,
    })?;
    let worker = crate::startup::Worker::start("failed-queue", |_| anyhow::bail!("queue failed"))
        .context("Start test worker")?;
    let failure = prepare_direct(&platform.device, Some(worker))
        .err()
        .context("Expected the original queue error")?;
    assert_eq!(failure.to_string(), "queue failed");
    let device = platform.device.clone();
    let success = crate::startup::Worker::start("test-queue", move |_| create_direct(&device))
        .context("Start test worker")?;
    let (queue, timing) = prepare_direct(&platform.device, Some(success))?;
    assert!(timing.worker);
    assert!(queue.frequency > 0);
    drop(queue);
    assert_eq!(platform.check_messages()?, 0);
    Ok(())
}

#[test]
fn only_the_settlement_can_record_two_pages_of_whole_triangles() {
    assert_eq!(PAGE % TRIANGLE, 0);
    assert_eq!(landscape_limit(Shading::Settlement), PAGE * 2);
    for shading in [
        Shading::Painted,
        Shading::Linear,
        Shading::Valley { origin_m: [0; 2] },
    ] {
        assert_eq!(landscape_limit(shading), PAGE);
    }
}

#[test]
fn hlsl_uniform_layout_and_cooked_entry_points() {
    let data = light().pack([1024, 512], 2048, 0, Shading::Linear).unwrap();
    let read =
        |index: usize| f32::from_le_bytes(data[4 * index..4 * index + 4].try_into().unwrap());
    assert_eq!(
        [read(16), read(18), read(30), read(35)],
        [0.8, 0.6, -3., 0.002]
    );
    assert_eq!([read(60), read(61), read(62)], [1024., 512., 2048.]);
    let mut invalid = light();
    invalid.lamp_radius = 0.;
    assert!(invalid.pack([1, 1], 512, 0, Shading::Linear).is_ok());
    invalid.emission = [1.; 3];
    assert!(invalid.pack([1, 1], 512, 0, Shading::Linear).is_err());
    invalid.lamp_radius = f32::MAX;
    assert!(invalid.pack([1, 1], 512, 256, Shading::Linear).is_err());
    invalid = light();
    invalid.seconds = f32::NAN;
    assert!(invalid.pack([1, 1], 512, 0, Shading::Linear).is_err());
    let info: Value = serde_json::from_str(SHADER_MANIFEST).unwrap();
    assert_eq!(info["artifact_identity"]["algorithm"], "BLAKE3-256");
    let entries = info["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 22);
    let mut dxil = blake3::Hasher::new();
    for (entry, code) in entries.iter().zip([
        SUN_VS,
        LAMP_VS,
        SCENE_VS,
        SCENE_PS,
        HUD_VS,
        HUD_PS,
        RESOLVE_VS,
        RESOLVE_PS,
        ARTICULATE,
        PAINTED_PS,
        SETTLEMENT_PS,
        SETTLEMENT_VS,
        SETTLEMENT_SUN_VS,
        VALLEY_PS,
        PARTICLE_PS,
        LINEAR_GROUND_PS,
        PAINTED_TRAIL_PS,
        PAINTED_COURT_PS,
        SETTLEMENT_LOCAL_PS,
        VALLEY_TRAIL_PS,
        LINEAR_PLAIN_PS,
        TEXTURED_PS,
    ]) {
        assert!(code.starts_with(b"DXBC"));
        assert_eq!(entry["dxil"]["bytes"], code.len());
        assert_eq!(
            entry["dxil"]["content_identity"]["digest"],
            blake3::hash(code).to_hex().as_str()
        );
        if entry["name"] == "textured_ps" {
            assert_eq!(code, TEXTURED_PS);
            continue;
        }
        dxil.update(blake3::hash(entry["name"].as_str().unwrap().as_bytes()).as_bytes());
        dxil.update(blake3::hash(code).as_bytes());
    }
    assert_eq!(dxil.finalize().as_bytes(), &STAGE_DXIL_KEY);
}

#[test]
fn rejects_malformed_image_rows_before_creating_a_device() {
    assert!(textured::validate(&[]).is_err());
    for size in [[0, 1], [1, 2], [u32::MAX, 2], [1, 4097]] {
        assert!(
            textured::validate(&[BaseColor {
                size,
                rgba: &[0; 4]
            }])
            .is_err()
        );
    }
}

#[test]
#[ignore = "Requires Windows Graphics Tools and WARP"]
fn warp_filters_textured_actors_in_linear_light_and_restores_the_hud() -> Result<()> {
    // Exact UVs at the centres of four texels and a fifth sample between all four.
    let mut vertices = Vec::new();
    for (x, y) in [
        (-1., -1.),
        (1., -1.),
        (-1., 1.),
        (1., -1.),
        (1., 1.),
        (-1., 1.),
    ] {
        for v in [
            x,
            y,
            0.5,
            0.,
            0.,
            1.,
            (1. + x) * 0.5 + 1.,
            (1. - y) * 0.5,
            0.,
            0.0f32,
        ] {
            vertices.extend_from_slice(&v.to_le_bytes());
        }
    }
    let pixels: [u8; 16] = [
        255, 0, 0, 0, 0, 255, 0, 64, 0, 0, 255, 128, 255, 255, 255, 255,
    ];
    let mut frame = Frame {
        light: Lighting {
            sunlight: [0.; 3],
            // A Z normal and a black sky remove the stage's rim contribution.
            ground: [2.; 3],
            sky: [0.; 3],
            ..light()
        },
        actors: &[],
        overlay: &[],
    };
    let overlay = quad([8.5, 8.5, 0.], 3., [0., 0., 1.], 1.);
    let actor = quad([0.5, 0.5, 0.25], 0.12, [1., 1., 0.], 3.);
    let pixel = |b: &[u8], x: usize, y: usize| -> [u8; 4] { b.as_chunks::<4>().0[y * 65 + x] };
    for sampling in [Sampling::Single, Sampling::Four] {
        let mut stage = Stage::offscreen_sampled(
            [65, 65],
            World {
                vertices: &[],
                shadow: 512,
                lamp_shadow: 128,
                background: [0.; 3],
            },
            Options {
                adapter: crate::Adapter::Warp,
                validation: crate::Validation::Debug,
            },
            sampling,
        )?;
        let mut draw = Textured {
            vertices: &vertices,
            image: 0,
            factor: [1.; 3],
            double_sided: false,
        };
        frame.overlay = &[];
        frame.actors = &[];
        assert!(
            stage
                .capture_textured(&frame, std::slice::from_ref(&draw))
                .is_err()
        );
        stage = stage.with_base_colors(&[
            BaseColor {
                size: [2, 2],
                rgba: &pixels,
            },
            BaseColor {
                size: [1, 1],
                rgba: &[128, 255, 0, 255],
            },
        ])?;
        let mut bad = vertices.clone();
        bad[24..28].copy_from_slice(&f32::NAN.to_le_bytes());
        for invalid in [
            Textured {
                vertices: &vertices[..119],
                ..draw
            },
            Textured {
                vertices: &bad,
                ..draw
            },
            Textured { image: 2, ..draw },
            Textured {
                factor: [1., -1., 0.],
                ..draw
            },
        ] {
            assert!(stage.capture_textured(&frame, &[invalid]).is_err());
        }
        let first = stage.capture_textured(&frame, std::slice::from_ref(&draw))?;
        let [r, g, b, a] = pixel(&first, 32, 32);
        assert!(
            [r, g, b].iter().all(|v| v.abs_diff(188) <= 2),
            "{r} {g} {b}"
        );
        assert_eq!(a, 255);
        for ((x, y), channel) in [((16, 16), 0), ((48, 16), 1), ((16, 48), 2)] {
            let rgb = pixel(&first, x, y);
            assert!(
                rgb[channel] >= 250 && rgb[(channel + 1) % 3] < 30 && rgb[(channel + 2) % 3] < 30,
                "{rgb:?}"
            );
        }
        let mut reverse = vertices.clone();
        for triangle in reverse.as_chunks_mut::<120>().0 {
            triangle[..80].as_chunks_mut::<40>().0.swap(0, 1);
        }
        draw.vertices = &reverse;
        let back = stage.capture_textured(&frame, std::slice::from_ref(&draw))?;
        assert_eq!(pixel(&back, 32, 32), [0, 0, 0, 255]);
        draw.double_sided = true;
        draw.image = 1;
        draw.factor = [1., 0.25, 1.];
        frame.actors = &actor;
        frame.overlay = &overlay;
        let next = stage.capture_textured(&frame, &[draw])?;
        let [r, g, b, a] = pixel(&next, 32, 32);
        assert!(
            r.abs_diff(128) <= 2 && g.abs_diff(137) <= 2 && b == 0 && a == 255,
            "{r} {g} {b} {a}"
        );
        assert_eq!(pixel(&next, 8, 8), [0, 0, 255, 255]);
        assert_eq!(pixel(&next, 48, 16), [255, 255, 0, 255]);
        let ordinary = stage.capture(&frame)?;
        assert_eq!(pixel(&ordinary, 32, 32), [0, 0, 0, 255]);
        stage.finish()?;
    }
    Ok(())
}

#[test]
#[ignore = "Requires Windows Graphics Tools and WARP"]
fn warp_shares_sun_and_lamp_shadows_between_ordinary_and_textured_actors() -> Result<()> {
    let make_stage = |lamp_shadow| {
        Stage::offscreen(
            [65, 65],
            World {
                vertices: &[],
                shadow: 512,
                lamp_shadow,
                background: [0.; 3],
            },
            Options {
                adapter: crate::Adapter::Warp,
                validation: crate::Validation::Debug,
            },
        )?
        .with_base_colors(&[BaseColor {
            size: [1, 1],
            rgba: &[255; 4],
        }])
    };
    let mut stage = make_stage(128)?;
    let receiver = [0., 0., 0.75];
    // The two light rays pass through this blocker. The view ray misses it.
    let blocker = [0.375, 0., 0.25];
    let ordinary = quad(receiver, 0.8, [1.; 3], 0.);
    let caster = quad(blocker, 0.14, [1.; 3], 0.);
    let textured_quad = |position, radius| {
        let mut vertices = quad(position, radius, [0.5, 0.5, 0.], 0.);
        for triangle in vertices.as_chunks_mut::<120>().0 {
            triangle.as_chunks_mut::<40>().0.swap(0, 1);
        }
        vertices
    };
    let plane = textured_quad(receiver, 0.8);
    let obstacle = textured_quad(blocker, 0.14);
    let surface = Textured {
        vertices: &plane,
        image: 0,
        factor: [1.; 3],
        double_sided: true,
    };
    let center = |pixels: Vec<u8>| pixels[(32 * 65 + 32) * 4];
    let mut frame = Frame {
        light: light(),
        actors: &[],
        overlay: &[],
    };
    for local in [false, true] {
        if local {
            frame.light.sunlight = [0.; 3];
            frame.light.emission = [1.; 3];
            frame.light.lamp = [0.75, 0., -0.25];
            frame.light.lamp_radius = 3.;
        }
        frame.actors = &[];
        let unblocked = center(stage.capture_textured(&frame, std::slice::from_ref(&surface))?);
        frame.actors = &caster;
        let blocked = center(stage.capture_textured(&frame, std::slice::from_ref(&surface))?);
        assert!(
            unblocked > 160 && blocked < 105,
            "Textured receiver, lamp={local}, {unblocked} -> {blocked}"
        );
        frame.actors = &ordinary;
        let unblocked = center(stage.capture(&frame)?);
        let blocked = center(stage.capture_textured(
            &frame,
            &[Textured {
                vertices: &obstacle,
                ..surface
            }],
        )?);
        assert!(
            unblocked > 160 && blocked < 105,
            "Ordinary receiver, lamp={local}, {unblocked} -> {blocked}"
        );
    }

    // With no shadow cube, an active lamp still lights each type of receiver.
    let mut unshadowed = make_stage(0)?;
    let plain = center(unshadowed.capture(&frame)?);
    frame.actors = &caster;
    let bright = center(unshadowed.capture_textured(&frame, std::slice::from_ref(&surface))?);
    assert!(
        plain > 160 && plain.abs_diff(bright) <= 1,
        "Without shadows {plain}, {bright}"
    );
    assert_eq!(unshadowed.finish()?, 0);
    frame.actors = &[];
    frame.light.emission = [0.; 3];
    frame.light.sky = [1.; 3];
    frame.light.ground = [0.; 3];
    let mut tilted = plane;
    for v in tilted.as_chunks_mut::<40>().0 {
        v[16..20].copy_from_slice(&1f32.to_le_bytes());
        v[20..24].copy_from_slice(&0f32.to_le_bytes());
    }
    let mut sample = |vertices: &[u8]| -> Result<u8> {
        Ok(center(stage.capture_textured(
            &frame,
            &[Textured {
                vertices,
                image: 0,
                factor: [1.; 3],
                double_sided: true,
            }],
        )?))
    };
    let front = sample(&tilted)?;
    for triangle in tilted.as_chunks_mut::<120>().0 {
        triangle.as_chunks_mut::<40>().0.swap(0, 1);
    }
    let back = sample(&tilted)?;
    assert!(
        front > 240 && back < 105,
        "Hemispheric lighting {front} -> {back}"
    );
    assert_eq!(stage.finish()?, 0);
    Ok(())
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
fn warp_reduced_material_sets_match_the_complete_scene() -> Result<()> {
    let mut vertices = Vec::new();
    let tags = [
        0., 1., 2., 3., 4., 6., 7., 8., 9., 11., 12., 15., 19., 21., 23., 25.,
    ];
    for (i, material) in tags.into_iter().enumerate() {
        let x = (i % 4) as f32 * 0.5 - 0.75;
        let y = (i / 4) as f32 * 0.5 - 0.75;
        vertices.extend(quad([x, y, 0.55], 0.22, [0.57, 0.72, 0.63], material));
    }
    let actor = quad([-0.1, 0., 0.3], 0.16, [0.8, 0.4, 0.3], 7.);
    let mut lighting = light();
    lighting.emission = [0.75, 0.7, 0.5];
    lighting.lamp_radius = 2.0;
    let trail = [
        quad([-0.25, 0.25, 0.35], 0.22, [0.25, 0.82, 0.42], 40.),
        quad([-0.25, 0.75, 0.35], 0.22, [0.18, 0.6, 0.8], 41.),
        quad([0.25, -0.75, 0.35], 0.22, [0.6, 0.62, 0.8], 27.),
    ]
    .concat();
    let valley = Shading::Valley {
        origin_m: [1536, -1],
    };
    let lit = Frame {
        light: lighting,
        actors: &actor,
        overlay: &[],
    };
    let outside = Frame {
        light: light(),
        actors: &trail,
        overlay: &[],
    };
    // The last two pairs disable the lamp in both draws so the full
    // pipeline with a cube map should match the one without a cube.
    for (shading, reference_shadow, lamp_shadow, reduced, frame) in [
        (Shading::Linear, 128, 128, Materials::NoSky, &lit),
        (Shading::Linear, 0, 0, Materials::NoSky, &lit),
        (Shading::Painted, 0, 0, Materials::NoTrail, &lit),
        (Shading::Settlement, 128, 128, Materials::NoTrail, &lit),
        (Shading::Settlement, 0, 0, Materials::NoTrail, &lit),
        (Shading::Painted, 128, 0, Materials::All, &outside),
        (valley, 128, 0, Materials::All, &outside),
    ] {
        let draw = |materials, lamp_shadow| -> Result<_> {
            let (mut stage, _) = Stage::prepare_with_materials(
                None,
                [65, 65],
                World {
                    vertices: &vertices,
                    shadow: 512,
                    lamp_shadow,
                    background: [0.; 3],
                },
                Options {
                    adapter: crate::Adapter::Warp,
                    validation: crate::Validation::Debug,
                }
                .into(),
                Settings {
                    sampling: Sampling::Four,
                    shading,
                },
                materials,
                false,
            )?;
            let cache = stage.pipeline_cache();
            assert_eq!(cache["source"], "disabled");
            assert_eq!(
                cache["slot"].as_u64().unwrap() & 32 != 0,
                materials != Materials::All
            );
            assert!(cache["scene_dxil_bytes"].as_u64().unwrap() > 0);
            let image = stage.capture(frame)?;
            assert_eq!(stage.finish()?, 0);
            Ok(image)
        };
        let baseline = draw(Materials::All, reference_shadow)?;
        let selected = draw(reduced, lamp_shadow)?;
        assert!(baseline.as_chunks::<4>().0.iter().any(|p| p[1] > 20));
        assert_eq!(baseline.len(), selected.len());
        let peak = baseline
            .iter()
            .zip(selected)
            .map(|(a, b)| a.abs_diff(b))
            .max();
        assert_eq!(peak, Some(0), "{shading:?}");
    }
    Ok(())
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
    let (mut stage, report) = Stage::prepare(
        None,
        [65, 65],
        World {
            vertices: &base,
            shadow: 512,
            lamp_shadow: 0,
            background: [0., 0., 0.5],
        },
        options,
        Sampling::Single.into(),
        true,
    )?;
    assert!(!report.early_device);
    assert!(!report.direct_queue.worker);
    assert_eq!(report.direct_queue.wait, report.direct_queue.create);
    assert!(report.direct_queue.wait <= report.resources);
    assert!(!report.landscape_worker);
    assert_eq!(report.calls.attempts, 1);
    assert_eq!(report.platform_wait, report.platform);
    assert_eq!(report.pipeline_threads, 1);
    assert_eq!(report.pipeline_wait, report.pipelines);
    assert_eq!(report.pipeline_owner, report.pipelines);
    assert!(report.scene_pipeline <= report.pipelines);
    assert_eq!(stage.pipeline_cache()["source"], "disabled");
    assert!(report.resources > Duration::ZERO);
    assert_eq!(stage.info()?["software"], true);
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
            lamp_shadow: 0,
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
            lamp_shadow: 0,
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

#[test]
#[ignore = "Requires Windows Graphics Tools and WARP"]
fn warp_checks_each_lamp_face_against_an_off_axis_blocker() -> Result<()> {
    let mut stage = Stage::offscreen(
        [41, 41],
        World {
            vertices: &[],
            shadow: 512,
            lamp_shadow: 128,
            background: [0.; 3],
        },
        Options {
            adapter: crate::Adapter::Warp,
            validation: crate::Validation::Debug,
        },
    )?;
    let mut light = light();
    light.sunlight = [0.; 3];
    light.lamp_radius = 2.;
    let center = |bytes: Vec<u8>| bytes[(20 * 41 + 20) * 4];
    for ray in [
        [0.81, 0.14, 0.32],
        [-0.81, 0.14, 0.32],
        [0.21, 0.75, -0.42],
        [0.19, -0.73, -0.27],
        [-0.28, 0.14, 0.61],
        [0.31, 0.17, -0.69],
        [0.61, 0.61, -0.42],
        [-0.56, -0.56, 0.56],
    ] {
        // The lamp, occluder and receiver are collinear but the camera
        // looks along Z. The blocker never covers the centre pixel.
        light.lamp = [-ray[0], -ray[1], 0.5 - ray[2]];
        light.emission = [0.8; 3];
        let mut plane = quad([0., 0., 0.5], 0.38, [0.8; 3], 0.);
        for v in plane.as_chunks_mut::<40>().0 {
            for (a, dst) in ray.iter().copied().zip(v[12..24].as_chunks_mut::<4>().0) {
                dst.copy_from_slice(&(-a).to_le_bytes());
            }
        }
        let open = center(stage.capture(&Frame {
            light,
            actors: &plane,
            overlay: &[],
        })?);
        let mut blocked = plane.clone();
        let p = [-ray[0] * 0.5, -ray[1] * 0.5, 0.5 - ray[2] * 0.5];
        blocked.extend(quad(p, 0.105, [0.6; 3], 0.));
        let dim = center(stage.capture(&Frame {
            light,
            actors: &blocked,
            overlay: &[],
        })?);
        let timing = stage.timings().unwrap();
        assert_eq!(timing.resolve_ns, 0);
        assert!(open > 152 && dim < 105, "{ray:?}: {open} to {dim}");
        plane.extend(quad(p, 0.105, [0.6; 3], 3.));
        let glow = center(stage.capture(&Frame {
            light,
            actors: &plane,
            overlay: &[],
        })?);
        assert_eq!(glow, open);
        light.emission = [0.; 3];
        let off = center(stage.capture(&Frame {
            light,
            actors: &plane,
            overlay: &[],
        })?);
        assert!(off < 105);
        assert_eq!(stage.timings().unwrap().lamp_ns, 0);
    }
    assert_eq!(stage.finish()?, 0);
    Ok(())
}
#[test]
#[ignore = "Requires Windows Graphics Tools and WARP"]
fn warp_restores_only_the_immutable_lamp_casters() -> Result<()> {
    let land = quad([0.3, 0., 0.5], 0.11, [0.12; 3], 0.);
    let mut stage = Stage::offscreen_sampled(
        [41, 41],
        World {
            vertices: &land,
            shadow: 512,
            lamp_shadow: 128,
            background: [0.; 3],
        },
        Options {
            adapter: crate::Adapter::Warp,
            validation: crate::Validation::Debug,
        },
        Sampling::Four,
    )?;
    let receiver = quad([0., 0., 0.75], 0.87, [0.7; 3], 0.);
    let mut moving = receiver.clone();
    moving.extend(quad([-0.3, 0., 0.5], 0.11, [0.18; 3], 0.));
    let mut light = light();
    light.sunlight = [0.; 3];
    light.lamp_radius = 1.6;
    light.emission = [0.82; 3];
    light.lamp = [0.6, 0., 0.25];
    let mut capture = |l, actor: bool| {
        stage.capture(&Frame {
            light: l,
            actors: if actor { &moving } else { &receiver },
            overlay: &[],
        })
    };
    let center = |bytes: &[u8]| bytes[(20 * 41 + 20) * 4];
    let fixed = capture(light, false)?;
    assert!(center(&fixed) < 100);
    assert_eq!(capture(light, false)?, fixed);
    light.lamp[0] = -0.6;
    let clear = capture(light, false)?;
    assert!(center(&clear) > 146);
    assert!(center(&capture(light, true)?) < 100);
    assert_eq!(capture(light, false)?, clear);
    let mut dark = light;
    dark.emission = [0.; 3];
    assert!(center(&capture(dark, false)?) < 100);
    light.seconds = 5.;
    assert_eq!(capture(light, false)?, clear);
    light.lamp_radius = 1.3;
    let smaller = capture(light, false)?;
    assert!(center(&smaller) < center(&clear));
    let info = stage.info()?;
    assert_eq!(info["lamp_rebuilds"], 3);
    assert_eq!(info["lamp_reuses"], 4);
    assert_eq!(stage.finish()?, 0);
    Ok(())
}
#[test]
#[ignore = "Requires Windows Graphics Tools and WARP"]
fn warp_keeps_warm_light_on_a_backlit_blade() -> Result<()> {
    let mut stage = Stage::offscreen(
        [33, 33],
        World {
            vertices: &[],
            shadow: 512,
            lamp_shadow: 256,
            background: [0.; 3],
        },
        Options {
            adapter: crate::Adapter::Warp,
            validation: crate::Validation::Debug,
        },
    )?;
    let mut light = light();
    light.lamp = [0.8, 0., 0.58];
    light.lamp_radius = 2.;
    light.sunlight = [0.; 3];
    light.emission = [3., 1., 0.];
    let mut blade = quad([0., 0., 0.5], 0.3, [0.6; 3], 4.);
    let mid = (16 * 33 + 16) * 4;
    let open = stage.capture(&Frame {
        light,
        actors: &blade,
        overlay: &[],
    })?[mid];
    blade.extend(quad([0.40, 0., 0.54], 0.14, [0.; 3], 0.));
    let shaded = stage.capture(&Frame {
        light,
        actors: &blade,
        overlay: &[],
    })?[mid];
    assert_eq!(stage.finish()?, 0);
    println!("Grazing blade {open} and {shaded}");
    // The unoccluded wrapped term at dot = -0.08 / length(to_lamp).
    let r2 = 0.8f32.powi(2) + 0.08f32.powi(2);
    let lamp = 3. * (1. - r2 / 4.).powi(2) * (0.2 - 0.8 * 0.08 / r2.sqrt());
    let code = |linear: f32| ((1.055 * linear.powf(1. / 2.4) - 0.055) * 255.).round() as u8;
    assert!(open.abs_diff(code(0.6 * (0.1 + lamp))) <= 1);
    assert!(shaded.abs_diff(code(0.6 * 0.1)) <= 1);
    Ok(())
}

#[test]
#[ignore = "Requires Windows Graphics Tools and WARP"]
fn warp_filters_a_straight_edge_at_maximum_resolution() -> Result<()> {
    let mut stage = Stage::offscreen(
        [257, 9],
        World {
            vertices: &[],
            shadow: 512,
            lamp_shadow: 512,
            background: [0.; 3],
        },
        Options {
            adapter: crate::Adapter::Warp,
            validation: crate::Validation::Debug,
        },
    )?;
    let mut light = light();
    light.clip[0][0] = 16.;
    light.lamp = [0.24, 0., 0.06];
    light.lamp_radius = 2.;
    light.sunlight = [0.; 3];
    light.emission = [1.; 3];
    let mut wall = quad([0., 0., 0.86], 0.42, [0.7; 3], 0.);
    wall.extend(quad([0.24, 0., 0.46], 0.12, [0.; 3], 0.));
    let pixels = stage.capture(&Frame {
        light,
        actors: &wall,
        overlay: &[],
    })?;
    let line = (0..257)
        .map(|i| pixels[(4 * 257 + i) * 4])
        .collect::<Vec<_>>();
    let (a, b) = (line[0], line[256]);
    assert!(a > 160 && b < 80);
    let mut longest = 0;
    let mut run = 0;
    for pair in line.windows(2) {
        if pair[0] > b + 5 && pair[0] < a - 5 && pair[0] == pair[1] {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    assert_eq!(stage.finish()?, 0);
    println!("Filtered edge {a} to {b}, longest flat run {longest}");
    assert!(longest < 8);
    Ok(())
}

#[test]
fn valley_materials_use_integer_chart_phase_in_the_unused_lighting_lanes() {
    let pack = |origin_m| {
        let bytes = light()
            .pack([1024, 512], 2048, 0, Shading::Valley { origin_m })
            .unwrap();
        let lane = |i: usize| f32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        [lane(172), lane(188)]
    };
    assert_eq!(pack([-20, 4096]), [1004., 0.]);
    assert_eq!(pack([i32::MAX, i32::MIN]), [1023., 0.]);
    assert_eq!(pack([0, 20]), pack([1024, 1044]));
}

#[test]
#[ignore = "Requires Windows Graphics Tools and WARP"]
fn warp_replaces_a_valley_contact_after_actor_upload() -> Result<()> {
    let mut stage = Stage::offscreen_sampled(
        [65, 65],
        World {
            vertices: &[],
            shadow: 512,
            lamp_shadow: 0,
            background: [0.; 3],
        },
        Options {
            adapter: crate::Adapter::Warp,
            validation: crate::Validation::Debug,
        },
        Settings {
            sampling: Sampling::Four,
            shading: Shading::Valley { origin_m: [-20, 0] },
        },
    )?;
    let turf = quad([0., 0., 0.5], 0.95, [0.57, 0.67, 0.32], 40.);
    let frame = Frame {
        light: light(),
        actors: &turf,
        overlay: &[],
    };
    let bare = stage.capture(&frame)?;
    stage.set_ground_contacts(&[[0., 0., 0.5, 0.34]])?;
    let shaded = stage.capture(&frame)?;
    let green = |pixels: &[u8], x: usize| pixels[(32 * 65 + x) * 4 + 1];
    assert!(green(&bare, 32) > green(&shaded, 32) + 12);
    assert_eq!(green(&bare, 14), green(&shaded, 14));
    assert!(stage.set_ground_contacts(&[[0.; 4]; 17]).is_err());
    assert!(
        stage
            .set_ground_contacts(&[[0., 0., 0., f32::NAN]])
            .is_err()
    );
    assert_eq!(shaded, stage.capture(&frame)?);
    stage.set_ground_contacts(&[])?;
    assert_eq!(bare, stage.capture(&frame)?);
    assert_eq!(stage.finish()?, 0);
    Ok(())
}

#[test]
#[ignore = "Requires Windows Graphics Tools and WARP"]
fn warp_retires_valley_districts_and_preserves_the_previous_scene_on_bad_input() -> Result<()> {
    let a = quad([0., 0., 0.5], 0.95, [0.57, 0.67, 0.32], 40.);
    let b = quad([0.23, 0., 0.7], 0.69, [0.94, 0.35, 0.19], 40.);
    let options = || Options {
        adapter: crate::Adapter::Warp,
        validation: crate::Validation::Debug,
    };
    let open = |vertices: &[u8], shading, lamp_shadow| {
        Stage::offscreen_sampled(
            [65, 65],
            World {
                vertices,
                shadow: 512,
                lamp_shadow,
                background: [0.; 3],
            },
            options(),
            Settings {
                sampling: Sampling::Four,
                shading,
            },
        )
    };
    let view = Frame {
        light: light(),
        actors: &[],
        overlay: &[],
    };
    let start = Shading::Valley { origin_m: [-20, 0] };
    let mut stage = open(&a, start, 0)?;
    let before = stage.capture(&view)?;
    let mut other = open(
        &b,
        Shading::Valley {
            origin_m: [20, -40],
        },
        0,
    )?;
    let after = other.capture(&view)?;
    assert_ne!(before, after);
    assert_eq!(other.finish()?, 0);
    drop(other);
    stage.set_ground_contacts(&[[0., 0., 0.5, 0.34]])?;
    let contact = stage.capture(&view)?;
    assert_ne!(before, contact);
    for bad in [&[][..], &b[1..]] {
        assert!(stage.replace_valley(bad, [20, -40]).is_err());
        assert_eq!(stage.capture(&view)?, contact);
    }
    stage.replace_valley(&b, [20, -40])?;
    assert_eq!(stage.capture(&view)?, after);
    assert!(stage.replace_painted(&a).is_err());
    for _ in 0..=IN_FLIGHT {
        stage.replace_valley(&b, [20, -40])?;
        stage.replace_valley(&a, [-20, 0])?;
    }
    assert_eq!(stage.capture(&view)?, before);
    assert_eq!(stage.finish()?, 0);
    drop(stage);
    let mut trail = open(&a, Shading::Painted, 0)?;
    let camp = trail.capture(&view)?;
    assert!(trail.replace_valley(&b, [0, 0]).is_err());
    for bad in [&[][..], &b[1..]] {
        assert!(trail.replace_painted(bad).is_err());
        assert_eq!(trail.capture(&view)?, camp);
    }
    trail.replace_painted(&b)?;
    assert_ne!(trail.capture(&view)?, camp);
    trail.replace_painted(&a)?;
    assert_eq!(trail.capture(&view)?, camp);
    assert_eq!(trail.finish()?, 0);
    drop(trail);
    for (shading, side) in [(Shading::Linear, 0), (start, 128)] {
        let mut fixed = open(&a, shading, side)?;
        let original = fixed.capture(&view)?;
        assert!(fixed.replace_valley(&b, [20, -40]).is_err());
        assert!(fixed.replace_painted(&b).is_err());
        assert_eq!(fixed.capture(&view)?, original);
        assert_eq!(fixed.finish()?, 0);
    }
    Ok(())
}

#[test]
#[ignore = "Requires Windows Graphics Tools and WARP"]
fn painted_particles_use_scene_depth_preserve_alpha_and_leave_the_hud_in_front() -> Result<()> {
    let actor = quad([0.375, 0., 0.2], 0.14, [0., 1., 0.], 5.);
    let hud = quad([32., 32., 0.], 5., [0., 1., 0.], 1.);
    let red = quad([0., 0., 0.4], 0.8, [1., 0., 0.], 0.5);
    let blue = quad([0., 0., 0.6], 0.8, [0., 0., 1.], 0.5);
    fn layers(particles: &[u8]) -> Layers<'_> {
        Layers {
            pose: Pose::default(),
            particles,
        }
    }
    let pixel = |b: &[u8], x: usize| -> [u8; 4] {
        let i = (32 * 65 + x) * 4;
        b[i..i + 4].try_into().unwrap()
    };
    for sampling in [Sampling::Single, Sampling::Four] {
        let mut frame = Frame {
            light: light(),
            actors: &actor,
            overlay: &[],
        };
        let mut stage = Stage::offscreen_sampled(
            [65, 65],
            World {
                vertices: &[],
                shadow: 512,
                lamp_shadow: 0,
                background: [0.; 3],
            },
            Options {
                adapter: crate::Adapter::Warp,
                validation: crate::Validation::Debug,
            },
            Settings {
                sampling,
                shading: Shading::Painted,
            },
        )?;
        let empty = stage.capture(&frame)?;
        assert!(stage.capture_posed(&frame, layers(&red[..119])).is_err());
        let one = stage.capture_posed(&frame, layers(&red))?;
        assert_ne!(pixel(&one, 32), pixel(&empty, 32));
        assert_eq!(pixel(&one, 44), pixel(&empty, 44));
        // Submit the nearer quad first to expose an accidental depth write.
        let both = [red.as_slice(), blue.as_slice()].concat();
        let pair = stage.capture_posed(&frame, layers(&both))?;
        let [r, _, b, a] = pixel(&pair, 32);
        assert!(r > 0 && b > 0 && r < pixel(&one, 32)[0]);
        assert_eq!(a, 255);
        frame.overlay = &hud;
        let top = stage.capture_posed(&frame, layers(&red))?;
        assert_eq!(pixel(&top, 32), [0, 255, 0, 255]);
        frame.overlay = &[];
        assert_eq!(stage.capture(&frame)?, empty);
        assert_eq!(stage.finish()?, 0);
    }
    Ok(())
}

#[test]
#[ignore = "Requires Windows Graphics Tools and WARP"]
fn warp_settlement_cutaway_keeps_the_target_and_measures_forward_metres() -> Result<()> {
    let front = quad([0., 0., 3.], 2.4, [0.89, 0.21, 0.07], 7.);
    let village = quad([0., 0., 12.], 14., [0.1, 0.63, 0.37], 1.);
    let mut lighting = light();
    lighting.eye = [0.; 3];
    lighting.clip[2] = [0., 0., 1., -0.05];
    lighting.clip[3] = [0., 0., 1., 0.];
    let bare = Frame {
        light: lighting,
        actors: &[],
        overlay: &[],
    };
    let covered = Frame {
        actors: &front,
        ..bare
    };
    let focus = SettlementView {
        focus: Some([0., 0., 12.]),
        ..Default::default()
    };
    let depth = SettlementView {
        depth: true,
        ..Default::default()
    };
    let sample = |image: &[u8], x: usize| -> [u8; 4] {
        let start = 4 * (32 * 65 + x);
        image[start..start + 4].try_into().unwrap()
    };
    for sampling in [Sampling::Single, Sampling::Four] {
        let mut stage = Stage::offscreen_sampled(
            [65, 65],
            World {
                vertices: &village,
                shadow: 512,
                lamp_shadow: 0,
                background: [0.; 3],
            },
            Options {
                adapter: crate::Adapter::Warp,
                validation: crate::Validation::Debug,
            },
            Settings {
                sampling,
                shading: Shading::Settlement,
            },
        )?;
        let landscape = stage.capture(&bare)?;
        let visible = stage.capture_settlement(&bare, Pose::default(), &focus)?;
        assert_eq!(visible, landscape);
        let wall = stage.capture(&covered)?;
        let through = stage.capture_settlement(&covered, Pose::default(), &focus)?;
        assert_ne!(sample(&wall, 32), sample(&through, 32));
        assert!(sample(&through, 32)[1] > sample(&through, 32)[0]);
        assert_eq!(sample(&wall, 50), sample(&through, 50));
        let far = stage.capture_settlement(&bare, Pose::default(), &depth)?;
        let near = stage.capture_settlement(&covered, Pose::default(), &depth)?;
        assert!(sample(&far, 32)[1] > sample(&near, 32)[1] + 40);
        assert_eq!(stage.finish()?, 0);
    }
    Ok(())
}

#[test]
#[ignore = "Requires Windows Graphics Tools and WARP"]
fn warp_replaces_scenery_without_stale_shadows_or_early_release() -> Result<()> {
    let ground = quad([0., 0., 0.75], 0.95, [0.46, 0.61, 0.33], 1.);
    let building = quad([0., 0., 0.35], 0.26, [0.94, 0.23, 0.1], 7.);
    let mut stage = Stage::offscreen_sampled(
        [65, 65],
        World {
            vertices: &ground,
            shadow: 512,
            lamp_shadow: 128,
            background: [0.; 3],
        },
        Options {
            adapter: crate::Adapter::Warp,
            validation: crate::Validation::Debug,
        },
        Settings {
            sampling: Sampling::Single,
            shading: Shading::Settlement,
        },
    )?;
    let mut light = light();
    light.lamp = [0.1, 0.2, -1.];
    light.lamp_radius = 4.;
    light.emission = [1., 0.3, 0.05];
    let frame = Frame {
        light,
        actors: &[],
        overlay: &[],
    };
    let bare = stage.capture(&frame)?;
    assert_eq!(stage.capture(&frame)?, bare);
    assert_eq!(stage.info()?["lamp_reuses"], 1);
    assert!(stage.replace_scenery(&building[1..]).is_err());
    assert!(stage.set_ground_contacts(&[]).is_err());
    stage.replace_scenery(&building)?;
    let built = stage.capture(&frame)?;
    assert_ne!(built, bare);
    assert_eq!(stage.info()?["lamp_rebuilds"], 2);
    let view = SettlementView {
        depth: true,
        ..SettlementView::default()
    };
    assert_ne!(
        stage.capture_settlement(&frame, Pose::default(), &view)?,
        built
    );
    assert_eq!(stage.wind_uploads(), 1);
    for _ in 0..=IN_FLIGHT {
        stage.replace_scenery(&[])?;
        stage.replace_scenery(&building)?;
        stage.measure(&frame)?;
    }
    assert_eq!(stage.capture(&frame)?, built);
    stage.replace_scenery(&[])?;
    assert_eq!(stage.capture(&frame)?, bare);
    assert_eq!(stage.finish()?, 0);
    Ok(())
}

#[test]
fn settlement_pages_end_on_complete_triangles() {
    assert_eq!(PAGE % 120, 0);
    const { assert!(PAGE <= 128 << 20 && PAGE + 120 > 128 << 20) };
    assert_eq!(landscape_limit(Shading::Settlement), PAGE * 2);
    for shading in [
        Shading::Painted,
        Shading::Valley { origin_m: [0; 2] },
        Shading::Linear,
    ] {
        assert_eq!(landscape_limit(shading), PAGE);
    }
}

#[test]
#[ignore = "Requires Windows Graphics Tools and WARP"]
fn warp_settlement_shares_wind_with_the_sun_and_reuses_still_views() -> Result<()> {
    let mut land = quad([0., 0., 0.8], 0.97, [0.7; 3], 1.);
    land.extend(quad([0.25, 0.65, 0.30], 0.105, [1., 0.05, 0.05], 11.));
    let mut stage = Stage::offscreen_sampled(
        [129; 2],
        World {
            vertices: &land,
            shadow: 512,
            lamp_shadow: 0,
            background: [0.; 3],
        },
        Options {
            adapter: crate::Adapter::Warp,
            validation: crate::Validation::Debug,
        },
        Settings {
            sampling: Sampling::Single,
            shading: Shading::Settlement,
        },
    )?;
    let frame = Frame {
        light: light(),
        actors: &[],
        overlay: &[],
    };
    let still = stage.capture(&frame)?;
    let east = [[127, 0, 0, 0]; 32 * 8 * 32];
    let west = [[129, 0, 0, 0]; 32 * 8 * 32];
    let shot = |s: &mut Stage, revision, cells| {
        s.capture_settlement(
            &frame,
            Pose::default(),
            &SettlementView {
                wind: Some(WindField {
                    revision,
                    cells,
                    origin_cell: [-15., -1., -15.],
                }),
                ..SettlementView::default()
            },
        )
    };
    let moved = shot(&mut stage, 1, &east)?;
    assert_eq!(shot(&mut stage, 1, &east)?, moved);
    assert_eq!(stage.wind_uploads(), 2);
    // The light projects the leaf to the left of its on-screen silhouette.
    // The two disjoint windows would catch motion missing in either pass.
    for region in [39..69, 70..95] {
        assert!((10..34).any(|y| region.clone().any(|x| {
            let i = 4 * (y * 129 + x);
            still[i..i + 3] != moved[i..i + 3]
        })));
    }
    for n in 0..=IN_FLIGHT {
        let reversed = shot(&mut stage, 2 * n as u64 + 2, &west)?;
        assert_ne!(reversed, moved);
        assert_eq!(shot(&mut stage, 2 * n as u64 + 3, &east)?, moved);
    }
    assert_eq!(stage.capture(&frame)?, still);
    assert_eq!(stage.finish()?, 0);
    Ok(())
}
