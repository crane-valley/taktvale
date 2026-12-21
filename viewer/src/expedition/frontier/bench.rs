use super::*;
use crate::gpu;
use serde_json::Value;
use std::time::Instant;

#[derive(Default)]
struct Stats {
    total: Vec<u64>,
    steps: Vec<u64>,
    scene: Vec<u64>,
    gpu: Vec<u64>,
}
impl Stats {
    fn result(self) -> Value {
        if self.total.is_empty() {
            return Value::Null;
        }
        json!({"frames":self.total.len(),"frame_ns":gpu::distribution(self.total),
            "simulation_ns":gpu::distribution(self.steps),"scene_ns":gpu::distribution(self.scene),
            "submit_wait_ns":gpu::distribution(self.gpu)})
    }
    fn add(&mut self, frame: u64, steps: u64, submit: u64) {
        self.total.push(frame);
        self.steps.push(steps);
        self.scene.push(frame.saturating_sub(steps + submit));
        self.gpu.push(submit);
    }
}

pub(super) fn measure(m: &Mission, slot: usize, stride: u32) -> Result<()> {
    ensure!(
        (1..=120).contains(&stride),
        "Choose a stride of 1 to 120 ticks"
    );
    let start = Instant::now();
    let mut trip = Trip::new(m, slot)?;
    let gpu = pollster::block_on(Gpu::new(None, &trip.sky))?;
    let target = gpu.benchmark_target();
    let hud = !lighting::get().clean;
    let render = |trip: &Trip<'_>| {
        trip.frame(trip.camera_view(16. / 9.), hud, hud, |f| {
            let sent = Instant::now();
            gpu.render_and_wait(f, &target)?;
            Ok(sent.elapsed().as_nanos() as u64)
        })
    };
    render(&trip)?;
    let first = start.elapsed().as_nanos() as u64;
    for _ in 1..12 {
        render(&trip)?;
    }
    let mut all = Stats::default();
    let mut travel = Stats::default();
    let mut battle = Stats::default();
    let mut transitions = vec![];
    let mut stalls = vec![];
    let mut previous = gpu.page_stats();
    let mut stage = trip.game().state().stage;
    while !trip.done() {
        let begin = Instant::now();
        for _ in 0..stride {
            trip.advance(trip.game().scripted())?;
            if trip.done() || trip.game().state().stage != stage {
                break;
            }
        }
        let steps = begin.elapsed().as_nanos() as u64;
        let submit = render(&trip)?;
        let frame = begin.elapsed().as_nanos() as u64;
        let group = if trip.fighting() {
            &mut battle
        } else {
            &mut travel
        };
        group.add(frame, steps, submit);
        all.add(frame, steps, submit);
        let pages = gpu.page_stats();
        let changed = stage != trip.game().state().stage || pages["changes"] != previous["changes"];
        stage = trip.game().state().stage;
        if changed || frame > 1_000_000_000 / 60 {
            let sample = json!({"boundary":trip.at(),"stage":stage,"frame_ns":frame,
                "simulation_ns":steps,"submit_wait_ns":submit,"changed":changed,
                "uploads":pages["uploads"].as_u64().unwrap()-previous["uploads"].as_u64().unwrap()});
            if changed && transitions.len() < 128 {
                transitions.push(sample.clone());
            }
            if frame > 1_000_000_000 / 60 {
                stalls.push((frame, sample));
                stalls.sort_by_key(|s| std::cmp::Reverse(s.0));
                stalls.truncate(16);
            }
        }
        previous = pages;
    }
    let end = trip.journal.save().verify().map_err(|e| anyhow!(e))?;
    let report = end.game().report();
    ensure!(trip.game().report() == report, "Benchmark replay mismatch");
    println!(
        "{}",
        json!({"version":1,"adapter":gpu.info.name,"slot":slot,"hud":hud,"look":lighting::get().record(),
        "stride":stride,"first_ns":first,"warmup":12,"all":all.result(),"travel":travel.result(),"battle":battle.result(),
        "transitions":transitions,"worst":stalls.into_iter().map(|s|s.1).collect::<Vec<_>>(),
        "pages":previous,"terrain":trip.terrain.borrow().stats(),"run":report})
    );
    Ok(())
}
