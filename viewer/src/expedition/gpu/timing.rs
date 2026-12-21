//! Bounded timing runs share the forest draw commands with normal presentation.
mod stamps;
use super::{Frame, Gpu, distribution};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::{Value, json};
pub(crate) use stamps::{Clocks, stamp, supported};
use std::{
    collections::VecDeque,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use wgpu::{PollType, SubmissionIndex, TextureView};

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Path {
    Serial,
    Queued,
    Window,
}

#[derive(Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Omit {
    NearCasters,
    FarCasters,
    SurfaceShadows,
    Shafts,
}

impl Omit {
    pub fn parse(label: &str) -> Result<Self> {
        Ok(match label {
            "near-casters" => Self::NearCasters,
            "far-casters" => Self::FarCasters,
            "surface-shadows" => Self::SurfaceShadows,
            "shafts" => Self::Shafts,
            _ => bail!("Choose near-casters, far-casters, surface-shadows or shafts"),
        })
    }
}

#[derive(Default)]
pub(crate) struct Probe<'a> {
    pub clocks: Option<&'a Clocks>,
    pub omit: Option<Omit>,
}

#[derive(Clone, Copy)]
pub struct Request {
    pub frames: u32,
    pub timestamps: bool,
    omit: Option<Omit>,
}
impl Request {
    pub fn new(frames: u32, timestamps: bool) -> Result<Self> {
        ensure!((16..=3600).contains(&frames), "Choose 16 to 3600 frames");
        Ok(Self {
            frames,
            timestamps,
            omit: None,
        })
    }
    pub fn omitting(mut self, omit: Option<Omit>) -> Self {
        self.omit = omit;
        self
    }
}

#[derive(Serialize)]
struct Cpu {
    start: u64,
    interval: Option<u64>,
    prepare: u64,
    slot_wait: u64,
    acquire: u64,
    encode: u64,
    submit: u64,
    present: u64,
    completion_wait: u64,
    frame: u64,
}

#[derive(Serialize)]
struct Sample {
    tick: u32,
    triangles: [u64; 4],
    size: [u32; 2],
    eye: [f32; 3],
    forward: [f32; 3],
    focal: f32,
    fps_limit: Option<u16>,
    paused: bool,
    light: u8,
    gi: u8,
    bounces: u8,
    levels: u8,
    reflections: &'static str,
    post: &'static str,
    cpu_ns: Cpu,
    gpu_ns: Option<[u64; stamps::COUNT]>,
}

pub struct Recorder {
    clocks: Option<Clocks>,
    request: Request,
    path: Path,
    pending: VecDeque<SubmissionIndex>,
    origin: Option<Instant>,
    first_unix_ms: Option<u128>,
    missed: u32,
    samples: Vec<Sample>,
    examples: Vec<Value>,
}

fn ns(a: Instant, b: Instant) -> u64 {
    b.duration_since(a).as_nanos() as u64
}

impl Recorder {
    pub fn new(gpu: &Gpu, request: Request, path: Path) -> Self {
        Self {
            clocks: Clocks::new(&gpu.device, &gpu.queue, request.frames + 1),
            request,
            path,
            pending: VecDeque::new(),
            origin: None,
            first_unix_ms: None,
            missed: 0,
            samples: Vec::with_capacity(request.frames as usize + 1),
            examples: Vec::new(),
        }
    }
    pub fn done(&self) -> bool {
        self.samples.len() > self.request.frames as usize
    }

    pub fn draw(
        &mut self,
        gpu: &Gpu,
        frame: &Frame<'_>,
        tick: u32,
        start: Instant,
        target: Option<&TextureView>,
        playback: Option<crate::shell::Playback>,
    ) -> Result<bool> {
        let prepared = Instant::now();
        ensure!(
            !self.done() && (self.path == Path::Window) == target.is_none(),
            "Unexpected timing frame"
        );
        let needs_slot = self.path == Path::Queued && self.pending.len() == 3;
        if needs_slot {
            gpu.device
                .poll(PollType::wait_for(self.pending.pop_front().unwrap()))?;
        }
        let ready = Instant::now();
        let image = if target.is_some() {
            None
        } else if let Some(i) = gpu.acquire()? {
            Some(i)
        } else {
            self.missed += 1;
            return Ok(false);
        };
        let acquired = Instant::now();
        let view = image
            .as_ref()
            .map(|i| i.texture.create_view(&Default::default()));
        let output = target.or(view.as_ref()).context("Missing frame target")?;
        let row = self.samples.len();
        let renderer = gpu.woodland.as_ref().context("Missing forest renderer")?;
        let mut cmd = renderer.borrow_mut().draw(
            gpu,
            frame,
            output,
            playback.is_some_and(|p| p.paused),
            Probe {
                clocks: self.clocks.as_ref(),
                omit: self.request.omit,
            },
        )?;
        if let Some(clocks) = &self.clocks {
            clocks.resolve(&mut cmd, row);
        }
        let commands = cmd.finish();
        let encoded = Instant::now();
        let id = gpu.queue.submit([commands]);
        let submitted = Instant::now();
        if let Some(i) = image {
            i.present();
        }
        let presented = Instant::now();
        // Start steady-state measurement with no outstanding startup work.
        let wait = row == 0 || self.path == Path::Serial;
        if wait {
            gpu.device.poll(PollType::wait_for(id))?;
        } else {
            if self.path == Path::Window {
                self.pending.clear();
            }
            self.pending.push_back(id);
        }
        let end = Instant::now();
        if row == 1 {
            self.origin = Some(start);
            self.first_unix_ms = SystemTime::now()
                .checked_sub(end.duration_since(start))
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis());
        }
        let offset = ns(self.origin.unwrap_or(start), start);
        let interval = if row > 1 {
            Some(offset - self.samples[row - 1].cpu_ns.start)
        } else {
            None
        };
        let size = gpu.targets.size;
        self.samples.push(Sample {
            tick,
            triangles: renderer.borrow().triangles(),
            size: [size.width, size.height],
            eye: frame.lens.eye.array(),
            forward: frame.lens.forward.array(),
            focal: frame.lens.focal,
            fps_limit: playback.and_then(|p| p.fps),
            paused: playback.is_some_and(|p| p.paused),
            light: gpu.look.light,
            gi: gpu.bounce as u8,
            bounces: gpu.passes,
            levels: gpu.levels,
            reflections: gpu.reflections.name(),
            post: gpu.post.name(),
            cpu_ns: Cpu {
                start: offset,
                interval,
                prepare: ns(start, prepared),
                slot_wait: if needs_slot { ns(prepared, ready) } else { 0 },
                acquire: if self.path == Path::Window {
                    ns(ready, acquired)
                } else {
                    0
                },
                encode: ns(acquired, encoded),
                submit: ns(encoded, submitted),
                present: if self.path == Path::Window {
                    ns(submitted, presented)
                } else {
                    0
                },
                completion_wait: if wait { ns(presented, end) } else { 0 },
                frame: ns(start, end),
            },
            gpu_ns: None,
        });
        if row == 1 || row == self.request.frames as usize / 2 + 1 || self.done() {
            self.examples
                .push(json!({"sample":row-1,"tick":tick,"stream":gpu.page_stats()["stream"]}));
        }
        Ok(true)
    }

    pub fn finish(mut self, gpu: &Gpu) -> Result<Value> {
        let started = self.origin.context("No measured frames")?;
        let drain_start = Instant::now();
        if let Some(last) = self.pending.pop_back() {
            gpu.device.poll(PollType::wait_for(last))?;
        }
        let end = Instant::now();
        let elapsed = ns(started, end);
        let status = if let Some(clocks) = &self.clocks {
            let rows = clocks.read(&gpu.device, &gpu.queue, self.samples.len())?;
            ensure!(
                rows.len() == self.samples.len(),
                "Incomplete timestamp readback"
            );
            for (sample, row) in self.samples.iter_mut().zip(rows) {
                sample.gpu_ns = row;
            }
            "available"
        } else if self.request.timestamps {
            "unsupported"
        } else {
            "disabled"
        };
        let warmup = self.samples.remove(0);
        let n = self.samples.len();
        let valid = self
            .samples
            .iter()
            .filter_map(|s| s.gpu_ns)
            .collect::<Vec<_>>();
        let mut columns = stamps::PASSES.to_vec();
        columns.push("total");
        let gpu_ns = if valid.is_empty() {
            Value::Null
        } else {
            Value::Object(
                columns
                    .iter()
                    .enumerate()
                    .map(|(i, key)| {
                        (
                            (*key).to_string(),
                            distribution(valid.iter().map(|times| times[i]).collect()),
                        )
                    })
                    .collect(),
            )
        };
        let cadence = self
            .samples
            .last()
            .filter(|s| s.cpu_ns.start > 0)
            .map(|s| (n - 1) as f64 * 1e9 / s.cpu_ns.start as f64);
        let info = &gpu.info;
        let mut report = json!({
            "format":1,"path":self.path,"omitted":self.request.omit,"requested_frames":self.request.frames,"frames":n,
            "first_unix_ms":self.first_unix_ms,"elapsed_ns":elapsed,"drain_ns":ns(drain_start,end),
            "fps":n as f64*1e9/elapsed.max(1) as f64,"frame_start_fps":cadence,"acquire_skips":self.missed,
            "adapter":{"name":info.name,"backend":format!("{:?}",info.backend),"device":info.device,
                "vendor":info.vendor,"driver":info.driver,"driver_info":info.driver_info},
            "renderer":gpu.comparison(),
            "present_mode":gpu.surface.as_ref().map(|(_,c)|format!("{:?}",c.present_mode)),
            "timestamps":status,"period_ns":self.clocks.as_ref().map(Clocks::period),
            "triangle_columns":["main","reflection","near_shadow","far_shadow"],
            "valid_gpu_frames":valid.len(),"gpu_columns":columns,"gpu_ns":gpu_ns,
            "cpu_ns":summary(&self.samples),"warmup":warmup,"examples":self.examples
        });
        report["samples"] = serde_json::to_value(self.samples)?;
        Ok(report)
    }
}

fn summary(rows: &[Sample]) -> Value {
    let q = |f: fn(&Cpu) -> u64| distribution(rows.iter().map(|r| f(&r.cpu_ns)).collect());
    let intervals = rows
        .iter()
        .filter_map(|r| r.cpu_ns.interval)
        .collect::<Vec<_>>();
    json!({"interval":(!intervals.is_empty()).then(||distribution(intervals)),
        "prepare":q(|c|c.prepare),"slot_wait":q(|c|c.slot_wait),"acquire":q(|c|c.acquire),
        "encode":q(|c|c.encode),"submit":q(|c|c.submit),"present":q(|c|c.present),
        "completion_wait":q(|c|c.completion_wait),"frame":q(|c|c.frame)})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_traces() {
        for n in [0, 1, 15, 3601, u32::MAX] {
            assert!(Request::new(n, true).is_err());
        }
        assert!(Request::new(16, false).is_ok());
        assert!(Request::new(3600, true).is_ok());
    }
}
