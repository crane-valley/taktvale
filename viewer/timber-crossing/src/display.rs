use crate::{
    Launch, Mode, actors, hud, mesh::Mesh, performance::Picture, publish, report, scene::Scene,
    session::Session, vector::V,
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use taktvale_d3d12::{
    Adapter, Options, Validation,
    stage::{self, Frame, Lighting, SHADER_MANIFEST, Sampling, Stage, Timings, World},
};

mod album;
pub(super) use album::Album;
mod window;

fn write_png(path: &std::path::Path, size: [u32; 2], pixels: &[u8]) -> Result<()> {
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, size[0], size[1]);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let mut out = encoder.write_header()?;
        out.write_image_data(pixels)?;
        out.finish()?;
    }
    publish(path, &png)
}

fn options(config: &Launch) -> Options {
    Options {
        adapter: if config.warp {
            Adapter::Warp
        } else {
            Adapter::Hardware
        },
        validation: if config.debug {
            Validation::Debug
        } else {
            Validation::Off
        },
    }
}

pub(super) fn begin(config: &Launch, late: bool) -> Option<stage::DeviceStart> {
    if config.party.is_none()
        && matches!(
            config.mode,
            Mode::Play | Mode::Smoke | Mode::Shot(..) | Mode::Coverage(_)
        )
    {
        crate::startup::begin(options(config), late)
    } else {
        None
    }
}

fn open(
    config: &Launch,
    scene: &Scene,
    land: &Mesh,
    window: Option<std::sync::Arc<winit::window::Window>>,
    device: Option<stage::DeviceRequest>,
) -> Result<(Stage, stage::Preparation)> {
    let (stage, setup) = Stage::prepare_with_device(
        window.map(|w| Box::new(w) as _),
        scene.size,
        world(land, scene),
        device.unwrap_or_else(|| options(config).into()),
        sampling(scene).into(),
        true,
    )?;
    Ok((dress(stage)?, setup))
}

fn sampling(scene: &Scene) -> Sampling {
    match scene.samples {
        1 => Sampling::Single,
        4 => Sampling::Four,
        _ => unreachable!("validated scene sample count"),
    }
}

fn world<'a>(mesh: &'a Mesh, scene: &Scene) -> World<'a> {
    World {
        vertices: &mesh.data,
        shadow: scene.shadow_size,
        lamp_shadow: scene.lamp_shadow_size,
        background: scene.lighting.mist,
    }
}

fn lighting(game: &Session<'_>, scene: &Scene) -> Lighting {
    lighting_at(game, scene, &Picture::new(game))
}

fn lighting_at(game: &Session<'_>, scene: &Scene, picture: &Picture) -> Lighting {
    let lens = scene.lens_at(game, scene.size, picture);
    let l = scene.lighting;
    let (p, s) = actors::place(game, game.world.shelter);
    let lamp = p + V(s.0 * 0.303, s.1 * 0.345, s.2 * 0.478 + 0.07);
    let lit = picture.build.is_some();
    let (lamp, radius, emission) = match game.world.survival {
        Some(rule) if picture.lit => {
            let pos = crate::session::metres(rule.hearth, crate::scene::origin(game));
            let glow = 1. + 0.064 * (picture.time() * 0.34).sin() + 0.22 * picture.flare();
            (
                pos + V(0., 0.39, 0.),
                2.55,
                [4.2 * glow, 1.45 * glow, 0.34 * glow],
            )
        }
        _ => (lamp, 1.35, if lit { [2.3, 1.0, 0.25] } else { [0.; 3] }),
    };
    Lighting {
        clip: lens.clip,
        shadow: lens.shadow,
        eye: lens.eye.array(),
        seconds: picture.time() / 60.,
        toward_sun: lens.sun.array(),
        normal_bias: lens.step * 0.75,
        sunlight: l.sunlight,
        depth_bias: 0.000025,
        sky: l.sky,
        ground: l.ground,
        mist: l.mist,
        fog_density: l.density,
        lamp: lamp.array(),
        lamp_radius: radius,
        emission,
    }
}

fn dress(stage: Stage) -> Result<Stage> {
    let book = actors::book()?;
    let spans = book.ranges.values().copied().collect::<Vec<_>>();
    stage.with_rig(&book.bytes, &spans)
}

impl actors::Cast {
    fn skin(&self) -> taktvale_d3d12::stage::Pose<'_> {
        taktvale_d3d12::stage::Pose {
            joints: &self.batch.poses,
            tiles: &self.batch.tiles,
        }
    }
}

fn intervals(t: Timings) -> Value {
    let total = t.pose_ns + t.shadow_ns + t.lamp_ns + t.scene_ns + t.overlay_ns + t.resolve_ns;
    json!({"submission":t.submission,"total_ns":total,"pose_ns":t.pose_ns,
        "shadow_ns":t.shadow_ns,"lamp_ns":t.lamp_ns,"scene_ns":t.scene_ns,"overlay_ns":t.overlay_ns,"resolve_ns":t.resolve_ns})
}

fn finish(stage: &mut Stage, config: &Launch) -> Result<Value> {
    let warnings = stage.finish()?;
    ensure!(
        warnings == 0,
        "D3D12 reported {warnings} validation warnings"
    );
    let gpu = stage.timings().map(intervals);
    let shaders: Value = serde_json::from_str(SHADER_MANIFEST)?;
    Ok(
        json!({"device":stage.info()?,"debug":config.debug,"warnings":warnings,
        "shaders":shaders["artifact_identity"],"last_gpu":gpu}),
    )
}

fn profile(config: &Launch, mut game: Session<'_>, land: Mesh, count: u32) -> Result<Value> {
    const WARMUP: u32 = 4;
    let scene = &config.scene;
    let mut stage = dress(Stage::offscreen_sampled(
        scene.size,
        world(&land, scene),
        options(config),
        sampling(scene),
    )?)?;
    let first = game.tick();
    let mut frames = Vec::with_capacity(count as usize);
    for i in 0..count {
        if i > 0 {
            game.step(None)?;
        }
        let actors = config.cast(&game, scene, None)?;
        let overlay = hud::draw(&game, scene, None, true);
        let frame = Frame {
            light: lighting(&game, scene),
            actors: &actors.data,
            overlay: &overlay.data,
        };
        if i == 0 {
            for _ in 0..WARMUP {
                stage.measure_posed(&frame, actors.skin())?;
            }
        }
        let gpu = stage.measure_posed(&frame, actors.skin())?;
        frames.push(json!({"tick":game.tick(),"gpu":intervals(gpu),
            "actor_triangles":actors.triangles(),"overlay_triangles":overlay.data.len()/120}));
    }
    Ok(
        json!({"version":1,"mode":"synchronous_offscreen","warmup":WARMUP,
        "first_tick":first,"scene":scene,"world_triangles":land.data.len()/120,
        "frames":frames,"graphics":finish(&mut stage,config)?,"session":game.report()?}),
    )
}

fn capture(
    config: &Launch,
    game: &Session<'_>,
    scene: &Scene,
    land: &Mesh,
    actors: &actors::Cast,
    overlay: &Mesh,
    device: Option<stage::DeviceRequest>,
) -> Result<(Vec<u8>, Value)> {
    let (mut stage, _) = open(config, scene, land, None, device)?;
    let pixels = stage.capture_posed(
        &Frame {
            light: lighting(game, scene),
            actors: &actors.data,
            overlay: &overlay.data,
        },
        actors.skin(),
    )?;
    Ok((pixels, finish(&mut stage, config)?))
}

fn coverage(
    config: &Launch,
    game: &Session<'_>,
    land: &Mesh,
    device: Option<stage::DeviceRequest>,
) -> Result<Value> {
    let scene = &config.scene;
    let actors = config.cast(game, scene, None)?;
    let overlay = hud::draw(game, scene, None, true);
    ensure!(overlay.data.is_empty(), "Coverage requires a clean capture");
    let mut result = report(game, scene, land, &actors)?;
    let mut views = Vec::new();
    let mut view = |size: [u32; 2], samples| -> Result<crate::coverage::Image> {
        let selected = Scene {
            size,
            samples,
            ..*scene
        };
        let (pixels, graphics) = capture(config, game, &selected, land, &actors, &overlay, None)?;
        views.push(json!({"size":size,"samples":samples,"graphics":graphics,
            "rgba_sha256":format!("{:x}", Sha256::digest(&pixels))}));
        Ok(crate::coverage::Image {
            size: size.map(|d| d as usize),
            rgba: pixels,
        })
    };
    let mut render = || -> Result<_> {
        Ok((
            view(scene.size, 1)?,
            view(scene.size, 4)?,
            view([3840, 2160], 1)?,
        ))
    };
    // Release the device before allocating the CPU comparison buffers.
    let (one, four, reference) = if config.debug || config.warp {
        render()?
    } else {
        device
            .unwrap_or_else(|| options(config).into())
            .with_captures(|_| render())?
    };
    let luid = &views[0]["graphics"]["device"]["luid"];
    ensure!(
        !luid.is_null()
            && views
                .iter()
                .all(|v| v["graphics"]["device"]["luid"] == *luid),
        "Coverage adapter changed"
    );
    result["coverage"] = crate::coverage::compare(one, four, reference)?;
    result["views"] = json!(views);
    Ok(result)
}

fn opening(
    config: &Launch,
    game: &Session<'_>,
    land: &Mesh,
    probe: crate::startup::Probe,
    device: Option<stage::DeviceRequest>,
) -> Result<Value> {
    use crate::startup::Output;
    let scene = &config.scene;
    probe.run(scene.size, |window, clock| {
        let present = window.is_some();
        let (mut stage, setup) = open(config, scene, land, window, device)?;
        let picture = game.picture(1.);
        let actors = config.cast_at(game, scene, config.seat, &picture)?;
        let overlay = hud::with_party(game, scene, config.seat, true, None);
        let frame = Frame {
            light: lighting_at(game, scene, &picture),
            actors: &actors.data,
            overlay: &overlay.data,
        };
        let output = if present {
            Output::Present(stage.present_posed(&frame, actors.skin())?)
        } else {
            Output::Pixels(stage.capture_posed(&frame, actors.skin())?)
        };
        let render = clock.report(&mut stage, setup, output)?;
        let mut state = report(game, scene, land, &actors)?;
        state["seat"] = json!(config.seat);
        Ok((state, render))
    })
}

pub fn run<'a>(
    config: &'a Launch,
    game: Session<'a>,
    land: Mesh,
    ticket: Option<stage::DeviceStart>,
    probe: Option<crate::startup::Probe>,
) -> Result<Value> {
    let device = ticket
        .map(|ticket| -> Result<_> {
            actors::book()?;
            let mut request = ticket.finish()?;
            if probe
                .as_ref()
                .map_or(matches!(config.mode, Mode::Play | Mode::Smoke), |p| {
                    p.present
                })
            {
                request.start_window_queue();
            }
            Ok(request)
        })
        .transpose()?;
    if let Some(probe) = probe {
        return opening(config, &game, &land, probe, device);
    }
    if let Mode::Coverage(_) = config.mode {
        return coverage(config, &game, &land, device);
    }
    if let Mode::Profile(_, count) = config.mode {
        return profile(config, game, land, count);
    }
    if let Mode::Shot(_, path) = &config.mode {
        let scene = &config.scene;
        let actors = config.cast(&game, scene, None)?;
        let overlay = hud::draw(&game, scene, None, true);
        let (pixels, graphics) = capture(config, &game, scene, &land, &actors, &overlay, device)?;
        let mut result = report(&game, scene, &land, &actors)?;
        result["graphics"] = graphics;
        result["overlay_triangles"] = json!(overlay.data.len() / 120);
        result["rgba_sha256"] = json!(format!("{:x}", Sha256::digest(&pixels)));
        result["image"] = json!(path);
        write_png(path, scene.size, &pixels)?;
        Ok(result)
    } else {
        window::play(config, game, land, device)
    }
}
