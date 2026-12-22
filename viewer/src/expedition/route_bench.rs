use super::*;
use crate::gpu::{H, W, distribution};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::time::Instant;

// Match the headless room3 trajectory so a measured run can be checked
// against the same inputs without rendering or keeping a log in memory.
pub(crate) fn initial(play: &Play) -> Result<Sha256> {
    let mut trace = Sha256::new();
    serde_json::to_writer(&mut trace, &play.state())?;
    Ok(trace)
}
pub(crate) fn append(trace: &mut Sha256, play: &Play) -> Result<()> {
    let events = play.events().context("Expected a completed tick")?;
    serde_json::to_writer(trace, &(play.tick_input, play.state(), events))?;
    Ok(())
}

pub fn run(room: Room) -> Result<()> {
    let count = room.inputs().len();
    ensure!(count > 0, "A route needs at least one input");
    let start = Instant::now();
    let mut game = Game::new(room)?;
    game.reset(true);
    let prepared = start.elapsed();
    let gpu = pollster::block_on(Gpu::new(None, &game.stage.geometry))?;
    let target = gpu.benchmark_target();
    let ready = start.elapsed();
    let mut total = Vec::with_capacity(count);
    let mut draw = Vec::with_capacity(count);
    let mut moving = 0;
    let mut trace = initial(&game.play)?;
    const WARMUP: usize = 12;
    // Keep the warmup at spawn so every input gets a measured frame.
    for i in 0..WARMUP + count {
        if i >= WARMUP {
            game.step()?;
            append(&mut trace, &game.play)?;
        }
        let t = Instant::now();
        let dt = game.render(W as f32 / H as f32, |frame| {
            moving = moving.max(gpu.studio.count(frame.moving) / 3);
            let submit = Instant::now();
            gpu.render_and_wait(frame, &target)?;
            Ok(submit.elapsed())
        })?;
        if i >= WARMUP {
            total.push(t.elapsed().as_nanos() as u64);
            draw.push(dt.as_nanos() as u64);
        }
    }
    ensure!(
        game.paused && game.play.state().tick as usize == count,
        "Route stopped early"
    );
    println!(
        "{}",
        json!({
            "version":1,"presentation":lighting::get().record(),"water":gpu.water_view(),
            "field_bytes":gpu.field_bytes(),"post_bytes":gpu.post_bytes(),"size":[W,H],
            "adapter":gpu.info.name,"driver":gpu.info.driver_info,"warmup":WARMUP,"count":count,
            "layout":game.room.layout_id(),"trajectory":format!("{:x}",trace.finalize()),
            "complete":game.room.complete(game.play.state()),"stream":gpu.stream_stats(),
            "static_triangles":game.stage.geometry.count()/3,"peak_moving_triangles":moving,
            "character_buffers":gpu.studio.memory(),"geometry_us":prepared.as_micros()as u64,
            "setup_us":ready.as_micros()as u64,"frame_ns":distribution(total),
            "submit_and_wait_ns":distribution(draw)
        })
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traversal_history_matches_room3_with_and_without_the_first_jump() -> Result<()> {
        let room = Room::read(include_bytes!("../../scenes/lotus.json"))?;
        let mut scene = room.scene().clone();
        for (jump, digest) in [
            (
                true,
                "fada221aee06ef832f175e3d9bf87638c96bac844f691ba4c40887dbe823c02c",
            ),
            (
                false,
                "615bb886005a7e60c44f7eafd77ba24c90899b8ddc3bd6e80a3b798906eee527",
            ),
        ] {
            scene.route[2].jump = jump;
            let room = Room::new(scene.clone())?;
            assert_eq!(crate::lotus::origin(&room), Some([0; 3]));
            let mut play = Play::new(&room);
            let mut trace = initial(&play)?;
            let mut returns = 0;
            for &input in room.inputs() {
                play.step(&room, input)?;
                append(&mut trace, &play)?;
                returns += u32::from(play.events().unwrap().returned);
            }
            assert_eq!(play.state().tick, 397);
            assert_eq!(returns, u32::from(!jump));
            assert_eq!(room.complete(play.state()), jump);
            assert_eq!(format!("{:x}", trace.finalize()), digest);
        }
        scene.beacons[0].at[0] += 1;
        assert_eq!(crate::lotus::origin(&Room::new(scene)?), None);
        Ok(())
    }
}
