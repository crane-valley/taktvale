use super::Trip;
use crate::client::{
    gpu::{Easel, Mode, shaders},
    math::View,
    play::Game,
};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};

const SIZE: [u32; 2] = [1280, 720];
const SHOTS: [(&str, View, Mode); 4] = [
    ("orbit", View::Orbit, Mode::Colour),
    ("orbit-contact", View::Orbit, Mode::Contact),
    ("orbit-depth", View::Orbit, Mode::Depth),
    ("map", View::Fixed, Mode::Colour),
];

fn png(path: &Path, pixels: &[u8]) -> Result<()> {
    let mut encoder = png::Encoder::new(File::create_new(path)?, SIZE[0], SIZE[1]);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels)?;
    writer.finish()?;
    Ok(())
}

pub fn save(mut trip: Trip, dir: &Path) -> Result<()> {
    let look = trip.desk.look;
    let mut easel = Easel::new(&Trip::land(look.lean), SIZE, look)?;
    fs::create_dir(dir).context("Choose a new capture directory")?;
    let report = trip.game().report();
    let mut record = json!({"version":1,"size":SIZE,"slot":trip.slot,"run":report,
        "presentation":look.record(),"adapter":easel.adapter()?,"shader":shaders()});
    for (name, view, mode) in SHOTS {
        trip.desk.camera.view = view;
        let lens = trip.lens(SIZE[0] as f32 / SIZE[1] as f32);
        let pixels = trip.frame(lens, mode, SIZE, |f| easel.pixels(f))??;
        png(&dir.join(format!("{name}.png")), &pixels)?;
        record["views"][name] = json!({"camera":lens.record(),"geometry":easel.geometry()});
    }
    easel.finish()?;
    ensure!(
        trip.game().report() == report,
        "Drawing changed the expedition"
    );
    writeln!(File::create_new(dir.join("capture.json"))?, "{record}")?;
    println!("{report}");
    Ok(())
}
