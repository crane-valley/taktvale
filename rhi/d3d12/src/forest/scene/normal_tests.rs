use super::*;

fn rgb565(value: u16) -> [u8; 80] {
    let mut plane = [0; 80];
    for block in plane.as_chunks_mut::<16>().0 {
        block[0] = 255;
        block[8..10].copy_from_slice(&value.to_le_bytes());
    }
    plane
}

fn upload_surfaces() -> Result<Upload> {
    let mut upload = Upload::new(Options {
        adapter: crate::Adapter::Warp,
        validation: crate::Validation::Debug,
    })?;
    let neutral = [128, 128, 0, 0, 0, 0, 0, 0].repeat(40);
    // Selector one in both BC4 channels. Same decoded value, full-size upload.
    let control = [128, 128, 0x49, 0x92, 0x24, 0x49, 0x92, 0x24].repeat(10);
    let mut detail = neutral[..80].to_vec();
    detail[64] = 230;
    let white = rgb565(0xffff);
    let red = rgb565(0xf800);
    let arm = rgb565(0xffe0);
    for (key, colour, normal) in [
        ("detail", &white, &detail[..]),
        ("owner", &red, &neutral[..80]),
        ("shared", &white, &neutral[..80]),
        ("control", &white, &control[..]),
    ] {
        upload.material(Material {
            key,
            side: 8,
            mips: 2,
            layers: 1,
            maps: [colour, normal, &arm],
            flags: [0; 16],
        })?;
    }
    upload.material(Material {
        key: "trail",
        side: 8,
        mips: 2,
        layers: 4,
        maps: [&neutral; 3],
        flags: [0; 16],
    })?;
    Ok(upload)
}

#[test]
#[ignore = "run with Windows Graphics Tools on the software adapter"]
fn shared_flat_normals_preserve_layers_distinct_mips_and_source_bytes() -> Result<()> {
    let mut upload = upload_surfaces()?;
    upload.flush()?;
    assert_eq!(upload.inner.platform.check_messages()?, 0);
    let assets = &upload.inner.resources;
    assert_eq!(assets.bytes, 8 * 3 * 80);
    assert_eq!(assets.flat_maps, 2);
    assert_eq!(assets.normal_bytes_saved, 2 * 80 - 16);
    assert_eq!(
        assets
            .sets
            .iter()
            .map(|s| s.normal_source)
            .collect::<Vec<_>>(),
        [0, 1, 1, 3, 4]
    );
    let [detail, owner, shared, control, trail] = &assets.sets[..] else {
        panic!("missing surfaces")
    };
    assert_eq!(detail.maps[1].desc.MipLevels, 2);
    assert_eq!(owner.maps[1].desc.Width, 4);
    assert_eq!(owner.maps[1].desc.MipLevels, 1);
    assert_eq!(owner.maps[1].raw, shared.maps[1].raw);
    assert_ne!(owner.maps[0].raw, shared.maps[0].raw);
    assert_eq!(control.maps[1].desc.Width, 8);
    assert_eq!(trail.maps[1].desc.DepthOrArraySize, 4);
    Ok(())
}

fn scene_camera() -> Vec<u8> {
    let mut camera = [[0f32; 4]; 27];
    camera[0] = [0., 3., 0., 1.];
    camera[1][0] = 1.;
    camera[2][1] = 1.;
    camera[3][2] = 1.;
    camera[5] = [0.8, 0., -0.6, 2.];
    camera[6] = [1., 1., 0.1, 100.];
    camera[8] = [1., 0., 1., 0.];
    camera[12][1] = 1.;
    camera[26][2] = 1.;
    camera
        .into_iter()
        .flatten()
        .flat_map(f32::to_le_bytes)
        .collect()
}

fn triangle() -> Arc<Vec<u8>> {
    let mut page = vec![];
    // The UV scale forces minification to the final mip in the centre.
    for [x, y] in [[-2f32, -2.], [2., -2.], [0., 2.]] {
        page.extend([x, y, 2.].into_iter().flat_map(f32::to_le_bytes));
        page.extend([0, 0, 129, 0, 127, 0, 0, 127]);
        page.extend([x * 4., y * 4.].into_iter().flat_map(f32::to_le_bytes));
        page.extend([0; 8]);
    }
    page.extend([0u32, 1, 2].into_iter().flat_map(u32::to_le_bytes));
    Arc::new(page)
}

#[test]
#[ignore = "run with Windows Graphics Tools on the software adapter"]
fn bound_shared_normal_matches_an_equivalent_full_mip_chain() -> Result<()> {
    let image = || Image {
        size: [1, 1],
        mips: 1,
        data: &[255; 4],
    };
    let mut creek = upload_surfaces()?.offscreen(
        [32, 32],
        true,
        Image {
            data: &[0; 4],
            ..image()
        },
        image(),
    )?;
    let page = triangle();
    let instances: Vec<u8> = [
        1., 0., 0., 0., 0., 1., 0., 3., 0., 0., 1., 0., 1., 1., 1., 2.,
    ]
    .into_iter()
    .flat_map(f32::to_le_bytes)
    .collect();
    let cameras = vec![scene_camera(); CAMERAS];
    let mut capture = |material: &str, first: bool| -> Result<Vec<u8>> {
        let draw = MeshDraw {
            key: 8,
            page: &page,
            material,
            vertices: 0..108,
            indices: 108..120,
            instances: 0..1,
        };
        let frame = Frame {
            instances: &instances,
            draws: [&[draw], &[], &[], &[], &[]],
            resident: &[8],
            cameras: if first { &cameras } else { &cameras[..4] },
            wind: Some(&[0; 32 * 8 * 32 * 4]),
            jobs: &[],
            sprites: 0,
            draw_particles: false,
            reflect: false,
            bounce_passes: None,
            scatter: false,
            optical: false,
        };
        creek.trace_next_frame();
        let result = creek.render(
            &frame,
            RenderOptions {
                capture: true,
                ..Default::default()
            },
        )?;
        assert_eq!(result.graph.unwrap()["valid"], true);
        Ok(result.pixels.unwrap())
    };
    let control = capture("control", true)?;
    assert!(
        capture("shared", false)? == control,
        "Shared normal changed the rendered colour"
    );
    assert!(
        capture("detail", false)? != control,
        "Detailed last mip had no effect"
    );
    assert!(
        capture("owner", false)? != control,
        "Distinct colour had no effect"
    );
    Ok(())
}
