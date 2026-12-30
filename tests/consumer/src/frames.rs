use crate::{
    figures::Figure,
    glb, models, reference,
    render::{Easel, Scene, all_images, draws},
};
use anyhow::{Result, ensure};
use std::{fs, io::Write, path::Path};
use taktvale_client::d3d12::Adapter;
use taktvale_view::gltf::{Model, Pose};

type Models = [(Figure, Model); 2];

pub fn scene<'a>(pair: &Models, poses: &'a mut [Pose; 2], seconds: f32) -> Result<Scene<'a>> {
    let mut parts = Vec::new();
    for (index, ((figure, model), pose)) in pair.iter().zip(poses).enumerate() {
        ensure!(model.images().len() == 1, "expected one atlas per fixture");
        models::sample(figure, model, seconds, pose)?;
        parts.extend(draws(pose, index));
    }
    Ok(Scene {
        clip: [
            [166. / 320., 0., 0., 0.],
            [0., 166. / 180., 0., 0.],
            [0., 0., 0.25, 0.5],
            [0., 0., 0., 1.],
        ],
        eye: [0., 0., 5.],
        models: parts,
        ..Scene::default()
    })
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
    let sx = scale * 9. / 16.;
    let sz = 0.95 / span[2].max(1. / scale);
    let [x, y, z] = center;
    let view = Scene {
        clip: [
            [sx, 0., 0., -x * sx],
            [0., scale, 0., -y * scale],
            [0., 0., sz, 0.5 - z * sz],
            [0., 0., 0., 1.],
        ],
        eye: [x, y, z + span[2] + 3. / scale],
        models: draws(pose, 0).collect(),
        ..Scene::default()
    };
    let mut easel = Easel::new(size, Adapter::Hardware, &all_images([model]))?;
    let rgba = easel.capture(&view)?;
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
    let size = [640, 360];
    let images = all_images(pair.iter().map(|(_, model)| model));
    let mut easel = Easel::new(size, adapter, &images)?;
    let mut view = |t| easel.capture(&scene(&pair, &mut poses, t)?);
    let first = view(0.5)?;
    let second = view(1.5)?;
    ensure!(view(0.5)? == first, "frame changed after seeking back");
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
