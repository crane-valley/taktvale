use super::*;
use crate::gpu::{H, W};
use serde_json::{Value, json};
use std::time::Instant;

fn distribution(mut times: Vec<u64>) -> Value {
    times.sort_unstable();
    let q = |p: usize| times[(times.len() * p).div_ceil(100) - 1];
    json!({"p50":q(50),"p95":q(95),"p99":q(99),"max":q(100),
        "over_60hz":times.iter().filter(|&&t|t>1_000_000_000/60).count()})
}

pub fn run(count: usize) -> Result<()> {
    ensure!(
        (12..=1800).contains(&count),
        "Measure 12 through 1800 frames"
    );
    let start = Instant::now();
    let mut game = Battle::new(setup(None)?)?;
    game.demo = true;
    let prepared = start.elapsed();
    let gpu = pollster::block_on(Gpu::new(None, &game.scenery))?;
    let target = gpu.benchmark_target();
    let ready = start.elapsed();
    let mut total = Vec::new();
    let mut draw = Vec::new();
    let mut moving = 0;
    const WARMUP: usize = 12;
    for i in 0..WARMUP + count {
        game.step()?;
        let t = Instant::now();
        let dt = game.render(Mode::Colour, W as f32 / H as f32, |frame| {
            moving = moving.max(gpu.studio.count(frame.moving) / 3);
            let submit = Instant::now();
            gpu.render_and_wait(&frame, &target)?;
            Ok(submit.elapsed())
        })?;
        if i >= WARMUP {
            total.push(t.elapsed().as_nanos() as u64);
            draw.push(dt.as_nanos() as u64);
        }
    }
    println!(
        "{}",
        json!({"version":1,"presentation":crate::lighting::get().record(),"field_bytes":if crate::lighting::get().bounce()==crate::lighting::Bounce::Off{0}else{crate::field::RESIDENT},"post_bytes":gpu.post_bytes(),"size":[W,H],"adapter":gpu.info.name,"driver":gpu.info.driver_info,
        "warmup":WARMUP,"count":count,"trace":game.timeline.digest(),"stream":gpu.stream_stats(),"static_triangles":game.scenery.count()/3,
        "peak_moving_triangles":moving,"character_buffers":gpu.studio.memory(),"geometry_us":prepared.as_micros() as u64,
        "setup_us":ready.as_micros() as u64,"frame_ns":distribution(total),"submit_and_wait_ns":distribution(draw)})
    );
    Ok(())
}
