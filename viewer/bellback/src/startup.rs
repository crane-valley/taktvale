//! Time a verified opening without advancing a live clock or changing a save.
use super::{Scene, Session, Take, Weather};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::time::Instant;

pub(super) fn run(
    start: Instant,
    reading: Instant,
    take: Take,
    scene: Scene,
    weather: Weather,
    args: &[String],
    #[cfg(all(windows, target_arch = "x86_64"))] device: Option<taktvale_d3d12::stage::DeviceStart>,
) -> Result<Value> {
    let verified = Instant::now();
    taktvale_bellback::landmarks::Landmark::check_map(&scene.landmarks, &take.local().mission)?;
    let boundary = take
        .opening(false)
        .context("The expedition has no encounter")?;
    let session = Session::new(take, scene, weather)?;
    let ready = Instant::now();
    let mut playback = session.playback(&session.take)?;
    playback.seek(&session.take, boundary)?;
    let sought = Instant::now();
    let image = session.prepare(&playback, session.scene.camera, session.scene.size)?;
    let prepared = Instant::now();
    let mode = &args[0];
    let render = if mode == "cpu" {
        Value::Null
    } else {
        #[cfg(all(windows, target_arch = "x86_64"))]
        {
            super::display::startup::measure(
                &session,
                &playback,
                &image,
                start,
                mode == "present",
                args.get(1).is_some_and(|flag| flag == "--serial"),
                device,
            )?
        }
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        anyhow::bail!("First frame requires Windows x64 with D3D12")
    };
    let game = playback.trip.game();
    Ok(json!({
        "version":1, "mode":mode,
        "expedition":session.scene.expedition,"take":session.take.identity(),
        "size":session.scene.size, "samples":session.scene.samples,
        "boundary":boundary,"state":game.digest(), "trace":game.trace(),
        "cpu_us":{
            "view_and_wind":reading.duration_since(start).as_micros(),
            "source_and_replay":verified.duration_since(reading).as_micros(),
            "bindings_and_rig":ready.duration_since(verified).as_micros(),
            "seek":sought.duration_since(ready).as_micros(),
            "image":prepared.duration_since(sought).as_micros(),
            "through_image":prepared.duration_since(start).as_micros()
        },
        "rig_bytes":session.book.bytes.len(), "vertices":image.batch.vertices,
        "render":render
    }))
}
