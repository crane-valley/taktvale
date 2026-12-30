//! A consumer owns the image table, camera, placement and sampling clock.
use crate::{figures::Figure, glb, models, reference};
use anyhow::{Result, ensure};
use std::{fs, io::Write, path::Path};
use taktvale_d3d12::{
    Adapter, Options, Presentation,
    stage::{BaseColor, Frame, Lighting, ScopedStage, Stage, Textured, World},
};
use taktvale_view::gltf::{Model, Pose};

type Models = [(Figure, Model); 2];

fn upload<'w>(stage: ScopedStage<'w>, pair: &Models) -> Result<ScopedStage<'w>> {
    let colours: Vec<_> = pair
        .iter()
        .map(|(_, model)| {
            let [image] = model.images() else {
                anyhow::bail!("expected one atlas per fixture")
            };
            Ok(BaseColor {
                size: image.size,
                rgba: &image.rgba,
            })
        })
        .collect::<Result<_>>()?;
    stage.with_base_colors(&colours)
}

fn prepare<'a>(pair: &Models, poses: &'a mut [Pose; 2], seconds: f32) -> Result<Vec<Textured<'a>>> {
    let mut draws = Vec::new();
    for (index, ((figure, model), pose)) in pair.iter().zip(poses).enumerate() {
        models::sample(figure, model, seconds, pose)?;
        for part in pose.parts() {
            ensure!(part.image == 0, "unexpected atlas index");
            draws.push(Textured {
                vertices: part.vertices,
                image: index,
                factor: part.factor,
                double_sided: part.double_sided,
            });
        }
    }
    Ok(draws)
}

fn frame() -> Frame<'static> {
    Frame {
        actors: &[],
        overlay: &[],
        light: Lighting {
            clip: [
                [166. / 320., 0., 0., 0.],
                [0., 166. / 180., 0., 0.],
                [0., 0., -0.25, 0.5],
                [0., 0., 0., 1.],
            ],
            shadow: [[0.5, 0., 0., 0.], [0., 1., 0., 0.], [0., 0., -0.25, 0.5]],
            eye: [0., 0., 5.],
            seconds: 0.,
            toward_sun: [0., 0., 1.],
            normal_bias: 0.002,
            depth_bias: 0.0001,
            sky: [1.; 3],
            ground: [0.3; 3],
            sunlight: [0.; 3],
            mist: [0.; 3],
            fog_density: 0.,
            lamp: [0.; 3],
            lamp_radius: 0.,
            emission: [0.; 3],
        },
    }
}

pub fn present(stage: ScopedStage<'_>) -> Result<()> {
    let pair = models::pair()?;
    let mut stage = upload(stage, &pair)?;
    let mut poses = Default::default();
    let draws = prepare(&pair, &mut poses, 0.5)?;
    ensure!(
        stage.present_textured(&frame(), &draws)? == Presentation::Submitted,
        "model frame not submitted"
    );
    stage.finish()?;
    Ok(())
}

fn save(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    fs::File::create_new(dir.join(name))?.write_all(bytes)?;
    Ok(())
}

pub fn preview(
    model: &Model,
    pose: &Pose,
    min: [f32; 3],
    max: [f32; 3],
    output: &Path,
) -> Result<()> {
    let size = [960, 540];
    let center = std::array::from_fn::<_, 3, _>(|i| (max[i] + min[i]) * 0.5);
    let span = std::array::from_fn::<_, 3, _>(|i| max[i] - min[i]);
    let scale = 1.8 / span[1].max(span[0] * 9. / 16.).max(span[2] * 0.1);
    ensure!(scale.is_normal(), "cannot frame a degenerate mesh");
    let mut view = frame();
    let sx = scale * 9. / 16.;
    let sz = 0.95 / span[2].max(1. / scale);
    let [x, y, z] = center;
    view.light.clip = [
        [sx, 0., 0., -x * sx],
        [0., scale, 0., -y * scale],
        [0., 0., -sz, 0.5 + z * sz],
        [0., 0., 0., 1.],
    ];
    view.light.eye = [x, y, z + span[2] + 3. / scale];
    let images: Vec<_> = model
        .images()
        .iter()
        .map(|image| BaseColor {
            size: image.size,
            rgba: &image.rgba,
        })
        .collect();
    let draws: Vec<_> = pose
        .parts()
        .map(|part| Textured {
            image: part.image,
            vertices: part.vertices,
            factor: part.factor,
            double_sided: part.double_sided,
        })
        .collect();
    let world = World {
        vertices: &[],
        shadow: 512,
        lamp_shadow: 0,
        background: [0.012, 0.023, 0.046],
    };
    let mut stage = Stage::offscreen_sampled(
        size,
        world,
        Options::default(),
        taktvale_d3d12::stage::Sampling::Four,
    )?
    .with_base_colors(&images)?;
    let rgba = stage.capture_textured(&view, &draws)?;
    stage.finish()?;
    fs::File::create_new(output)?.write_all(&glb::image(size, &rgba)?)?;
    Ok(())
}

pub fn check(gallery: Option<&Path>, roundtrip: Option<&Path>) -> Result<()> {
    let pair = match roundtrip {
        None => models::pair()?,
        Some(dir) => [
            (crate::figures::fish(), models::load(&dir.join("fish.glb"))?),
            (crate::figures::lamp(), models::load(&dir.join("lamp.glb"))?),
        ],
    };
    let mut poses = Default::default();
    let adapter = if gallery.is_some() {
        Adapter::Hardware
    } else {
        Adapter::Warp
    };
    let scene = World {
        vertices: &[],
        shadow: 512,
        lamp_shadow: 0,
        background: [0.012, 0.023, 0.046],
    };
    let size = [640, 360];
    let mut stage = upload(
        Stage::offscreen(
            size,
            scene,
            Options {
                adapter,
                ..Options::default()
            },
        )?,
        &pair,
    )?;
    let mut view = |t| stage.capture_textured(&frame(), &prepare(&pair, &mut poses, t)?);
    let first = view(0.5)?;
    let second = view(1.5)?;
    ensure!(view(0.5)? == first, "frame changed after seeking back");
    stage.finish()?;
    let figures = pair.each_ref().map(|(f, _)| f);
    let errors = [
        reference::check(figures, 0.5, &first)?,
        reference::check(figures, 1.5, &second)?,
    ];
    let mut changed = [0usize; 2];
    for (i, (a, b)) in first
        .as_chunks::<4>()
        .0
        .iter()
        .zip(second.as_chunks::<4>().0)
        .enumerate()
    {
        changed[(i % 640) / 320] += usize::from(a != b);
    }
    ensure!(
        changed.iter().all(|n| *n > 1000),
        "expected motion in each half"
    );
    if let Some(dir) = gallery {
        fs::create_dir(dir)?;
        save(dir, "fish.glb", &glb::build(figures[0])?.pack())?;
        save(dir, "lamp.glb", &glb::build(figures[1])?.pack())?;
        save(dir, "start.png", &glb::image(size, &first)?)?;
        save(dir, "end.png", &glb::image(size, &second)?)?;
    }
    println!(
        "{}",
        serde_json::json!({"changed":changed,"outside_tolerance":errors})
    );
    Ok(())
}
