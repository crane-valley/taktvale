//! Direct3D 12 capture. The ordinary path never downloads posed vertices.
use super::{Image, Playback, Scene, Session, arena, digest};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};
use taktvale_bellback::{
    math::{Lens, V, Y, Z},
    mesh::Mesh,
};
use taktvale_d3d12::{
    Options, Validation,
    stage::{
        Frame, Layers, Lighting, Pose, SHADER_MANIFEST, Sampling, Settings, Shading, Stage, World,
    },
};

pub(crate) mod clip;
pub(crate) mod compare;
mod keys;
mod link;
mod reference;
mod story;
pub(crate) mod window;

fn publish(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = File::create_new(path)?;
    file.write_all(data)?;
    file.flush()?;
    Ok(())
}

fn save(path: &Path, size: [u32; 2], pixels: &[u8]) -> Result<String> {
    save_png(path, size, pixels, None)
}

fn save_png(
    path: &Path,
    size: [u32; 2],
    pixels: &[u8],
    compression: Option<png::Compression>,
) -> Result<String> {
    let mut data = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut data, size[0], size[1]);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        if let Some(level) = compression {
            encoder.set_compression(level);
        }
        let mut writer = encoder.write_header()?;
        writer.write_image_data(pixels)?;
        writer.finish()?;
    }
    publish(path, &data)?;
    Ok(digest(&data))
}

fn sample(scene: &Scene) -> Settings {
    Settings {
        sampling: if scene.samples == 4 {
            Sampling::Four
        } else {
            Sampling::Single
        },
        shading: Shading::Painted,
    }
}

fn world<'a>(ground: &'a Mesh, scene: &Scene) -> World<'a> {
    World {
        vertices: &ground.data,
        shadow: scene.shadow_size,
        lamp_shadow: 0,
        background: scene.lighting.mist,
    }
}

fn attach(game: &Session, stage: Stage) -> Result<Stage> {
    stage.with_rig(&game.book.bytes, &game.book.spans().collect::<Vec<_>>())
}

fn ground(game: &Session) -> Result<Mesh> {
    let mut mesh = if game.scene.expedition {
        arena::expedition(&game.take.local().mission, &game.scene.landmarks, |_, _| {})?
    } else {
        arena::court()
    };
    mesh.sky();
    Ok(mesh)
}

fn open(game: &Session, validation: Validation) -> Result<Stage> {
    let scene = &game.scene;
    let environment = ground(game)?;
    let stage = Stage::offscreen_sampled(
        scene.size,
        world(&environment, scene),
        Options {
            validation,
            ..Options::default()
        },
        sample(scene),
    )?;
    attach(game, stage)
}

fn triple([x, y, z]: [f32; 3]) -> V {
    V(x, y, z)
}

fn light(scene: &Scene, t: u32, image: &Image) -> Lighting {
    let l = image.lens;
    let row = |v: V, b: f32| [v.0, v.1, v.2, b - v.dot(l.eye)];
    let z = Lens::FAR / (Lens::FAR - Lens::NEAR);
    let clip = [
        row(l.right * (l.focal / l.aspect), 0.),
        row(l.up * l.focal, 0.),
        row(l.forward * z, -Lens::NEAR * z),
        row(l.forward, 0.),
    ];
    let sun = triple(scene.lighting.toward_sun).unit();
    let side = (-sun).cross(if sun.1 > 0.985 { Z } else { Y }).unit();
    let vertical = side.cross(-sun);
    // Move the field projection by whole shadow texels. Keep the court fixed.
    let span = if image.focus.is_some() { 60. } else { 46. };
    let center = image.focus.unwrap_or_default();
    let res = scene.shadow_size as f32;
    let base = |axis: V| {
        let [x, y, z] = (axis * (2. / span)).array();
        let shift = (center.dot(axis) * res / span).round();
        [x, y, z, -2. * shift / res]
    };
    let depth = -sun * (1. / 256.);
    let shadow = [
        base(side),
        base(vertical),
        [depth.0, depth.1, depth.2, 0.5 - depth.dot(center)],
    ];
    let mut light = scene.lighting;
    if image.batch.vertices == 0 {
        for row in [&mut light.sunlight, &mut light.sky, &mut light.ground] {
            *row = row.map(|v| v * 0.18);
        }
    }
    let (lamp, radius, emission) = image
        .models
        .lights
        .first()
        .map_or(([0.; 3], 1., [0.; 3]), |f| {
            (f.at.array(), f.radius, (f.tint * f.intensity).array())
        });
    Lighting {
        clip,
        shadow,
        eye: l.eye.array(),
        seconds: t as f32 / 60.,
        toward_sun: sun.array(),
        normal_bias: span / scene.shadow_size as f32 * 0.76,
        sunlight: light.sunlight,
        depth_bias: 0.000024,
        sky: light.sky,
        ground: light.ground,
        mist: light.mist,
        fog_density: light.density,
        lamp,
        lamp_radius: radius,
        emission,
    }
}

fn frame<'a>(scene: &Scene, t: u32, image: &'a Image) -> Frame<'a> {
    Frame {
        light: light(scene, t, image),
        actors: &image.models.data,
        overlay: &[],
    }
}

fn layers(image: &Image) -> Layers<'_> {
    Layers {
        pose: Pose {
            joints: &image.batch.poses,
            tiles: &image.batch.tiles,
        },
        particles: &image.particles,
    }
}

fn timing(stage: &Stage) -> Value {
    let t = stage.timings().expect("Synchronous capture");
    json!({"submission":t.submission,"pose_ns":t.pose_ns,"sun_ns":t.shadow_ns,"lamp_ns":t.lamp_ns,
        "scene_ns":t.scene_ns,"overlay_ns":t.overlay_ns,"resolve_ns":t.resolve_ns})
}

fn finish(stage: &mut Stage) -> Result<Value> {
    let warnings = stage.finish()?;
    ensure!(
        warnings == 0,
        "D3D12 validation reported {warnings} messages"
    );
    let manifest: Value = serde_json::from_str(SHADER_MANIFEST)?;
    Ok(json!({"device":stage.info()?,"warnings":warnings,"shader":manifest["artifact_identity"]}))
}

pub(super) fn shot(
    game: &Session,
    t: u32,
    image: &Image,
    overlay: &[u8],
    path: &Path,
) -> Result<Value> {
    let mut stage = open(game, Validation::Off)?;
    let mut view = frame(&game.scene, t, image);
    view.overlay = overlay;
    let pixels = stage.capture_posed(&view, layers(image))?;
    let driver = finish(&mut stage)?;
    let png = save(path, game.scene.size, &pixels)?;
    Ok(json!({"renderer":driver,"gpu":timing(&stage),"png_sha256":png}))
}

pub(super) fn verify(game: &Session, t: u32, image: &Image) -> Result<Value> {
    let mut stage = open(game, Validation::Debug)?;
    let vertices = stage.read_pose(layers(image).pose)?;
    let compared = reference::compare(&game.book, &image.batch, &vertices)?;
    let mut view = frame(&game.scene, t, image);
    let direct = stage.capture_posed(&view, layers(image))?;
    let gpu = timing(&stage);
    let mut triangles = image.models.data.clone();
    triangles.extend_from_slice(&vertices);
    view.actors = &triangles;
    let replay = stage.capture_posed(
        &view,
        Layers {
            pose: Pose::default(),
            ..layers(image)
        },
    )?;
    let driver = finish(&mut stage)?;
    let changed = direct
        .as_chunks::<4>()
        .0
        .iter()
        .zip(replay.as_chunks::<4>().0)
        .filter(|(a, b)| a != b)
        .count();
    ensure!(
        changed == 0,
        "Rebinding posed triangles changed {changed} pixels"
    );
    Ok(json!({"renderer":driver,"vertex_check":compared,"gpu":gpu,
        "rgba_sha256":digest(&direct),"pixels":direct.len()/4,"changed_pixels":changed}))
}

pub(crate) fn render_album(game: &Session, playback: &mut Playback, dir: &Path) -> Result<Value> {
    let mut report = game.plan();
    let mut list = game
        .scene
        .shots
        .iter()
        .enumerate()
        .filter_map(|(i, shot)| shot.resolve(&game.take.marks).map(|t| (t, i, shot)))
        .collect::<Vec<_>>();
    ensure!(!list.is_empty(), "No recorded events match this album");
    list.sort_by_key(|&(t, i, _)| (t, i));
    let mut stage = open(game, Validation::Off)?;
    fs::create_dir(dir)?;
    let mut album = story::Album::new(game.scene.expedition);
    for shot in &game.scene.shots {
        if shot.resolve(&game.take.marks).is_none() {
            album.skip(
                &shot.id,
                game.take.marks.at(shot.event).is_none(),
                !shot.on_map(&game.take.marks),
            );
        }
    }
    let mut gallery = String::from(if game.scene.expedition {
        "# Emberford · The trail\n\n"
    } else {
        "# Bellback · Lake court\n\n"
    });
    for (t, i, shot) in list {
        playback.seek(&game.take, t)?;
        let camera = shot.view(&game.take.marks);
        let image = game.prepare(playback, camera, game.scene.size)?;
        let pixels = stage.capture_posed(&frame(&game.scene, t, &image), layers(&image))?;
        let name = format!("shot-{}.png", shot.id);
        let png = save(&dir.join(&name), game.scene.size, &pixels)?;
        let s = &mut report["shots"][i];
        s["frame"] = game.describe(playback, &image);
        s["gpu"] = timing(&stage);
        s["file"] = json!(name);
        s["png_sha256"] = json!(png);
        if !playback.checks.is_empty() {
            let zones = game.build(
                playback,
                camera,
                game.scene.size,
                crate::Mode::Contact,
                true,
            )?;
            let diagnostic = stage.capture(&frame(&game.scene, t, &zones))?;
            let filename = format!("zones-{}.png", shot.id);
            let digest = save(&dir.join(&filename), game.scene.size, &diagnostic)?;
            s["zones"] = json!({"file":filename,"png_sha256":digest,"gpu":timing(&stage)});
        }
        let subject = game
            .take
            .marks
            .route
            .as_ref()
            .and_then(|r| r.subject(shot.event));
        album.push(shot, playback, subject);
        let status = story::summary(playback);
        gallery.push_str(&format!(
            "## {}\n\nBoundary {t} · {status}\n\n![{}]({name})\n\n",
            shot.id, shot.id
        ));
    }
    report["renderer"] = finish(&mut stage)?;
    report["tape_sha256"] = json!(digest(&serde_json::to_vec(&game.take.recording)?));
    publish(
        &dir.join("save.json"),
        &serde_json::to_vec(&game.take.recording)?,
    )?;
    publish(
        &dir.join("scene.json"),
        &serde_json::to_vec_pretty(&game.scene)?,
    )?;
    publish(
        &dir.join("wind.json"),
        &serde_json::to_vec_pretty(&game.weather)?,
    )?;
    publish(&dir.join("STORY.md"), gallery.as_bytes())?;
    let html = album.html();
    publish(&dir.join("index.html"), html.as_bytes())?;
    publish(
        &dir.join("report.json"),
        &serde_json::to_vec_pretty(&report)?,
    )?;
    Ok(report)
}
