use crate::{
    Launch, Mode, actors, hud, mesh::Mesh, publish, report, scene::Scene, session::Session,
    vector::V,
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use taktvale_d3d12::{
    Adapter, Options, Validation,
    stage::{Frame, Lighting, SHADER_MANIFEST, Stage, World},
};

mod window;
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

fn world<'a>(mesh: &'a Mesh, scene: &Scene) -> World<'a> {
    World {
        vertices: &mesh.data,
        shadow: scene.shadow_size,
        background: scene.lighting.mist,
    }
}

fn lighting(game: &Session<'_>, scene: &Scene) -> Lighting {
    let lens = scene.lens(game, scene.size);
    let l = scene.lighting;
    let (p, s) = actors::place(game, game.world.shelter);
    let lamp = p + V(s.0 * 0.303, s.1 * 0.345, s.2 * 0.478 + 0.07);
    let lit = game.world.state.supplies.built_by.is_some();
    let (lamp, radius, emission) = match (game.world.survival, game.world.state.fire) {
        (Some(rule), Some(fire)) if fire.lit(game.tick()) => {
            let pos = crate::session::metres(rule.hearth, crate::scene::origin(game));
            let glow = 1. + 0.064 * (game.tick() as f32 * 0.34).sin();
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
        seconds: game.tick() as f32 / 60.,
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

fn finish(stage: &mut Stage, config: &Launch) -> Result<Value> {
    let warnings = stage.finish()?;
    ensure!(
        warnings == 0,
        "D3D12 reported {warnings} validation warnings"
    );
    let gpu = stage.timings().map(|t| {
        json!({"submission":t.submission,
        "shadow_ns":t.shadow_ns,"scene_ns":t.scene_ns,"overlay_ns":t.overlay_ns})
    });
    let shaders: Value = serde_json::from_str(SHADER_MANIFEST)?;
    Ok(
        json!({"device":stage.info()?,"debug":config.debug,"warnings":warnings,
        "shaders":shaders["artifact_identity"],"last_gpu":gpu}),
    )
}

pub fn run<'a>(config: &'a Launch, game: Session<'a>, land: Mesh) -> Result<Value> {
    if let Mode::Shot(_, path) = &config.mode {
        let scene = &config.scene;
        let actors = actors::draw(&game, None, scene.path);
        let overlay = hud::draw(&game, scene, None, true);
        let mut stage = Stage::offscreen(scene.size, world(&land, scene), options(config))?;
        let pixels = stage.capture(&Frame {
            light: lighting(&game, scene),
            actors: &actors.data,
            overlay: &overlay.data,
        })?;
        let mut result = report(&game, scene, &land, &actors)?;
        result["graphics"] = finish(&mut stage, config)?;
        result["overlay_triangles"] = json!(overlay.data.len() / 120);
        result["rgba_sha256"] = json!(format!("{:x}", Sha256::digest(&pixels)));
        result["image"] = json!(path);
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, scene.size[0], scene.size[1]);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
            let mut out = encoder.write_header()?;
            out.write_image_data(&pixels)?;
            out.finish()?;
        }
        publish(path, &png)?;
        Ok(result)
    } else {
        window::play(config, game, land)
    }
}
