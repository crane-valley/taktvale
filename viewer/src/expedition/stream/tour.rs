use super::*;
use crate::gpu::{Frame, Gpu, H, Mode, W};
use serde_json::{Value, json};
use std::time::Instant;

fn timing(mut v: Vec<u64>) -> Value {
    v.sort_unstable();
    let q = |p: usize| v[(v.len() * p).div_ceil(100) - 1];
    json!({"frames":v.len(),"p50":q(50),"p95":q(95),"p99":q(99),"max":q(100)})
}
pub fn run(path: &Path, options: Options) -> Result<()> {
    let start = Instant::now();
    let (mut mesh, archive) = Archive::open(path, options)?;
    let info = archive.info();
    mesh.archive = Some(Box::new(archive));
    let root = start.elapsed();
    let gpu = pollster::block_on(Gpu::new(None, &mesh))?;
    let target = gpu.benchmark_target();
    let mut moving = Mesh::default();
    moving.stone(
        V(0., 0.29, 0.),
        V(0.33, 0.29, 0.33),
        7,
        0x1d746c,
        crate::mesh::STONE,
    );
    let mut frames = Vec::new();
    let mut stops = Vec::new();
    let mut readings = Vec::new();
    let mut first = None;
    for (step, (eye, azimuth, pitch)) in [
        (V(0., 2.6, 4.), 0.22, 0.12),
        (V(0., 2.6, 4.), -2.94, 0.14),
        (V(-14., 1.6, -10.), 0.41, -0.25),
        (V(5., 6., -17.), -2.84, 0.17),
        (V(16., 13., 7.), 1.01, 0.49),
        (V(0., 64., 24.), 0., 1.22),
        (V(-14., 1.6, -10.), 0.41, -0.25),
        (V(0., 2.6, 4.), 0.22, 0.12),
    ]
    .into_iter()
    .enumerate()
    {
        let mut camera = Camera::new(View::Free);
        camera.eye = eye;
        camera.azimuth = azimuth;
        camera.pitch = pitch;
        let lens = camera.lens(V::default(), V::default(), W as f32 / H as f32);
        camera.azimuth += std::f32::consts::PI;
        let reverse = camera.lens(V::default(), V::default(), W as f32 / H as f32);
        let mut frame = Frame {
            lens,
            focus: V::default(),
            seconds: 1.,
            mode: Mode::Colour,
            moving: &moving,
            overlay: &[],
        };
        let mut initial = Value::Null;
        for k in 0..8 {
            frame.lens = if step == 0 && k == 1 { reverse } else { lens };
            let t = Instant::now();
            gpu.profile(&frame, &target, false)?;
            frames.push(t.elapsed().as_nanos() as u64);
            if k == 0 {
                initial = gpu.stream_stats();
            }
        }
        let t = Instant::now();
        gpu.profile(&frame, &target, true)?;
        stops.push(t.elapsed().as_nanos() as u64);
        let final_view = gpu.stream_stats();
        ensure!(
            final_view["peak_resident"].as_u64().unwrap() <= options.budget as u64
                && final_view["max_pending"].as_u64().unwrap() <= worker::CAPACITY as u64
                && final_view["pending"] == 0
                && final_view["reader_stopped"] == false,
            "Mesh budget or reader failure"
        );
        if step == 0 {
            first = Some(final_view["view"].clone());
        }
        if step == 7 && final_view["errors"] == 0 {
            ensure!(
                first.as_ref() == Some(&final_view["view"]),
                "Revisit changed the settled view"
            );
        }
        readings.push(json!({"stop":step,"cold":initial,"settled":final_view}));
    }
    println!(
        "{}",
        json!({"version":1,"archive":info,"open_us":root.as_micros()as u64,
        "gpu":gpu.info.name,"presentation":crate::lighting::get().record(),
        "async_frame_ns":timing(frames),"settle_frame_ns":timing(stops),"stops":readings,"total":gpu.stream_stats()})
    );
    Ok(())
}
