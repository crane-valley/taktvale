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
        if key == "shared" {
            let stats = &upload.inner.resources.staging.stats;
            assert_eq!(
                (stats.copies, stats.reused, stats.peak_retained_bytes),
                (6, 0, 0)
            );
            upload.flush()?;
            upload.inner.queue.start()?;
        }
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
    // Five full-size single-layer planes were retired by the first
    // flush. The constant and array footprints must not alias them.
    let stats = &upload.inner.resources.staging.stats;
    assert_eq!((stats.copies, stats.reused), (14, 5));
    assert_eq!(stats.peak_retained_bytes, 6 * 65536);
    Ok(upload)
}

#[test]
#[ignore = "run with Windows Graphics Tools on the software adapter"]
fn shared_flat_normals_preserve_layers_distinct_mips_and_source_bytes() -> Result<()> {
    let mut upload = upload_surfaces()?;
    upload.flush()?;
    assert_eq!(upload.inner.platform.check_messages()?, 0);
    let assets = &upload.inner.resources.assets;
    assert_eq!(assets.bytes, 8 * 3 * 80);
    assert_eq!(assets.flat_maps, 2);
    assert_eq!((assets.placement.heaps, assets.placement.textures), (5, 14));
    assert!(assets.placement.bytes >= 14 * 65536);
    assert!(assets.placement.bytes.is_multiple_of(65536));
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

#[test]
#[ignore = "run with Windows Graphics Tools on the software adapter"]
fn failed_material_cannot_submit_a_partially_reused_batch() -> Result<()> {
    let mut upload = upload_surfaces()?;
    upload.flush()?;
    upload.inner.queue.start()?;
    let before = upload.inner.resources.staging.stats.reused;
    let bytes = rgb565(0xf800);
    upload.material(Material {
        key: "earlier",
        side: 8,
        mips: 2,
        layers: 1,
        maps: [&bytes; 3],
        flags: [0; 16],
    })?;
    assert_eq!(upload.inner.resources.staging.stats.reused, before + 3);
    let copies = upload.inner.resources.staging.stats.copies;
    let error = upload
        .material(Material {
            key: "short",
            side: 8,
            mips: 2,
            layers: 1,
            maps: [&bytes, &bytes, &bytes[..79]],
            flags: [0; 16],
        })
        .unwrap_err();
    assert!(error.to_string().contains("80 packed bytes"));
    assert_eq!(upload.inner.resources.staging.stats.copies, copies);
    assert_eq!(upload.inner.resources.staging.stats.reused, before + 3);
    let error = tests::offscreen(upload)
        .err()
        .context("Submitted a failed upload")?;
    assert_eq!(error.to_string(), "Discard the failed forest upload");
    Ok(())
}

#[test]
#[ignore = "run with Windows Graphics Tools on the software adapter"]
fn recording_and_unretired_uploads_cannot_hand_off_the_queue() -> Result<()> {
    for submit in [false, true] {
        let mut upload = upload_surfaces()?;
        if submit {
            upload.inner.queue.submit()?;
        }
        let error = upload
            .inner
            .into_render_queue()
            .err()
            .context("Accepted active upload queue")?;
        assert!(error.to_string().contains("Retire all D3D12 upload slots"));
    }
    Ok(())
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
    let mut upload = upload_surfaces()?;
    upload.order_materials_by_key();
    let assets = &upload.inner.resources.assets;
    assert_eq!(assets.by_name["control"], 0);
    assert_eq!(assets.by_name["owner"], 2);
    assert_eq!(assets.by_name["shared"], 3);
    assert_eq!(assets.sets[3].normal_source, 2);
    let raw = upload.inner.queue.raw.clone();
    let mut creek = tests::offscreen(upload)?;
    assert_eq!(raw, creek.0.queue.raw);
    assert_eq!(creek.0.queue.index(), 0);
    assert_eq!(creek.0.queue.completed(&creek.0.platform)?, 0);
    let info = creek.info()?;
    assert_eq!(info["material_placement"]["textures"], 14);
    assert_eq!(info["material_placement"]["committed"], 0);
    let page = triangle();
    let instances: Vec<u8> = [
        1., 0., 0., 0., 0., 1., 0., 3., 0., 0., 1., 0., 1., 1., 1., 2.,
    ]
    .into_iter()
    .flat_map(f32::to_le_bytes)
    .collect();
    let cameras = vec![tests::scene_camera(); CAMERAS];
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
