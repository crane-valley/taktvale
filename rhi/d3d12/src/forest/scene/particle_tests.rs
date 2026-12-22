use super::*;

// Two overlapping particles. The first eight words place them in front of
// the test camera, with a vertical axis and no velocity spread.
fn burst() -> Vec<u8> {
    let mut data = vec![];
    for v in [
        [0., 3., 2., 1.],
        [0., 1., 0., 1.],
        [0.9, 0.5, 0.1, 1.],
        [1., 0.2, 0.1, 0.6],
        [0.; 4],
        [0.; 4],
        [0.8, 0.8, 0., 0.],
    ] {
        data.extend(v.into_iter().flat_map(f32::to_le_bytes));
    }
    data.extend(
        [0u32, 0, 123, 60 << 16 | 60, 0, 0, 2, 0]
            .into_iter()
            .flat_map(u32::to_le_bytes),
    );
    data
}

fn capture(split: bool) -> Result<(u64, u64, Vec<u8>)> {
    let mut upload = Upload::new(Options {
        adapter: crate::Adapter::Warp,
        validation: crate::Validation::Debug,
    })?;
    upload.split_particle_samples(split);
    upload.material(Material {
        key: "trail",
        side: 4,
        mips: 1,
        layers: 4,
        maps: [&[0; 64]; 3],
        flags: [0; 16],
    })?;
    let mut creek = tests::offscreen(upload)?;
    let pso = creek.info()?["pipelines"].as_u64().unwrap();
    let cameras = vec![tests::scene_camera(); CAMERAS];
    let job = burst();
    let mut capture = |on, first| {
        creek.trace_next_frame();
        let frame = Frame {
            instances: &[0; 64],
            draws: [&[]; 5],
            resident: &[],
            cameras: if first { &cameras } else { &cameras[..4] },
            wind: Some(&[0; 32 * 8 * 32 * 4]),
            jobs: &job,
            sprites: 2,
            draw_particles: on,
            reflect: false,
            bounce_passes: None,
            scatter: false,
            optical: false,
        };
        let result = creek.render(
            &frame,
            RenderOptions {
                capture: true,
                ..Default::default()
            },
        )?;
        let graph = result.graph.unwrap();
        assert_eq!(graph["valid"], true);
        Ok::<_, anyhow::Error>((
            graph["barriers"]["draws"].as_u64().unwrap(),
            result.pixels.unwrap(),
        ))
    };
    let (base, empty) = capture(false, true)?;
    let (draws, pixels) = capture(true, false)?;
    assert!(empty != pixels, "No particles reached the test image");
    assert!(pixels == capture(true, false)?.1);
    Ok((pso, draws - base, pixels))
}

#[test]
#[ignore = "run with Windows Graphics Tools on the software adapter"]
fn split_particle_draws_use_all_four_samples_exactly_once() -> Result<()> {
    let (psos, draws, reference) = capture(false)?;
    let (paired, split, candidate) = capture(true)?;
    assert_eq!(paired, psos + 1);
    assert_eq!((draws, split), (1, 2));
    assert!(candidate == reference, "Sample coverage changed");
    Ok(())
}
