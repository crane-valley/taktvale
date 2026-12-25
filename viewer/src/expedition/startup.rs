use super::{Game, Gpu, Room, gpu, lighting, room, route_bench};
use anyhow::{Result, ensure};
use gpu::{H, W};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use winit::window::Window;

pub(super) struct Preparation {
    geometry: Duration,
    instance: Duration,
    wait: Duration,
}

fn create_instance() -> (wgpu::Instance, Duration) {
    let start = Instant::now();
    let instance = wgpu::Instance::new(&gpu::backend::vulkan());
    (instance, start.elapsed())
}

fn use_worker(late: bool, cpus: usize) -> bool {
    cfg!(all(windows, target_arch = "x86_64")) && !late && cpus >= 2
}

// The instance has no surface. Adapter selection stays with the window so the
// presentation device must still support that particular surface.
pub(super) fn prepare(room: Room, late: bool) -> Result<(Game, Preparation)> {
    let early = use_worker(late, thread::available_parallelism().map_or(1, usize::from));
    thread::scope(|scope| {
        let worker = if early {
            thread::Builder::new()
                .spawn_scoped(scope, create_instance)
                .ok()
        } else {
            None
        };
        let start = Instant::now();
        let game = Game::new(room);
        let geometry = start.elapsed();
        let join = Instant::now();
        let ready = worker.map(|worker| worker.join());
        let mut times = Preparation {
            geometry,
            instance: Duration::ZERO,
            wait: Duration::ZERO,
        };
        let mut game = game?;
        if let Some(result) = ready {
            times.wait = join.elapsed();
            let (instance, elapsed) =
                result.map_err(|_| anyhow::anyhow!("Vulkan instance worker panicked"))?;
            game.instance = Some(instance);
            times.instance = elapsed;
        }
        Ok((game, times))
    })
}

impl Game {
    pub(super) fn open_renderer(&mut self, window: Option<Arc<Window>>) -> Result<Gpu> {
        pollster::block_on(Gpu::open_prepared(
            window,
            &self.stage.geometry,
            [W, H],
            false,
            self.instance.take(),
        ))
    }
}

pub(super) fn run(args: &[String]) -> Result<()> {
    println!("{}", probe(args)?);
    Ok(())
}

fn probe(args: &[String]) -> Result<serde_json::Value> {
    let start = Instant::now();
    let late = args.first().is_some_and(|arg| arg == "--late-instance");
    let room = room(&args[usize::from(late)..])?;
    let parsed = start.elapsed();
    let (mut game, mut times) = prepare(room, late)?;
    let early = game.instance.is_some();
    if !early {
        let (instance, elapsed) = create_instance();
        game.instance = Some(instance);
        times.instance = elapsed;
        times.wait = elapsed;
    }
    let renderer = start.elapsed();
    let gpu = game.open_renderer(None)?;
    let ready = start.elapsed();
    let pixels = game.render(gpu.aspect(), |frame| gpu.pixels(frame))?;
    let done = start.elapsed();
    ensure!(
        pixels.len() == (W * H * 4) as usize,
        "Invalid first readback"
    );
    Ok(json!({
        "version":1,"command":"startup","presentation":lighting::get().record(),
        "size":[W,H],"adapter":gpu.info.name,"driver":gpu.info.driver_info,
        "backend":format!("{:?}",gpu.info.backend),"layout":game.room.layout_id(),
        "state":format!("{:x}",route_bench::initial(&game.play)?.finalize()),
        "tick":game.play.state().tick,"rgba_sha256":format!("{:x}",Sha256::digest(pixels)),
        "early_instance":early,"room_us":parsed.as_micros(),
        "geometry_us":times.geometry.as_micros(),"instance_us":times.instance.as_micros(),
        "instance_wait_us":times.wait.as_micros(),"renderer_us":(ready-renderer).as_micros(),
        "readback_us":(done-ready).as_micros(),"through_first_frame_us":done.as_micros()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_worker_respects_the_platform_and_control() {
        assert!(!use_worker(false, 1));
        assert!(!use_worker(true, 20));
        assert_eq!(
            use_worker(false, 2),
            cfg!(all(windows, target_arch = "x86_64"))
        );
    }

    #[test]
    #[ignore = "Requires a Vulkan adapter"]
    fn both_schedules_render_the_same_opening_image() -> Result<()> {
        for scene in [
            vec![],
            vec![concat!(env!("CARGO_MANIFEST_DIR"), "/scenes/lotus.json").to_owned()],
        ] {
            let standard = probe(&scene)?;
            let mut args = vec!["--late-instance".to_owned()];
            args.extend(scene);
            let serial = probe(&args)?;
            assert_eq!(serial["early_instance"], false);
            assert_eq!(serial["instance_wait_us"], serial["instance_us"]);
            assert_eq!(serial["tick"], 0);
            assert_eq!(serial["backend"], "Vulkan");
            for key in [
                "state",
                "layout",
                "adapter",
                "driver",
                "presentation",
                "tick",
                "size",
                "rgba_sha256",
            ] {
                assert!(!serial[key].is_null(), "{key}");
                assert_eq!(standard[key], serial[key], "{key}");
            }
        }
        Ok(())
    }

    #[test]
    fn serial_preparation_leaves_the_gpu_closed() {
        let (game, times) = prepare(room(&[]).unwrap(), true).unwrap();
        assert!(game.instance.is_none());
        assert!(times.instance.is_zero() && times.wait.is_zero());
        assert_eq!(game.play.state().tick, 0);
    }
}
