//! Bounded timing runs share the forest draw commands with normal presentation.
#[cfg(not(fir_creek_standalone))]
mod stamps;
mod trace;
pub(super) const PASSES: [&str; 10] = [
    "particle_simulation",
    "near_shadow",
    "far_shadow",
    "local_shadows",
    "ground_bounce",
    "reflection",
    "main",
    "particle_draw",
    "scattering",
    "post",
];
pub(super) const COUNT: usize = PASSES.len() + 1;

#[cfg(not(fir_creek_standalone))]
use super::Gpu;
use super::{Frame, distribution};
#[cfg(not(fir_creek_standalone))]
use anyhow::Context;
use anyhow::{Result, bail, ensure};
use serde::Serialize;
#[cfg(not(fir_creek_standalone))]
use serde_json::{Value, json};
#[cfg(not(fir_creek_standalone))]
pub(crate) use stamps::{Clocks, stamp, supported};
#[cfg(not(fir_creek_standalone))]
use std::{collections::VecDeque, time::Instant};
pub(crate) use trace::{FrameSample, Instants, Report, Settings, TimestampStatus, Trace};
#[cfg(not(fir_creek_standalone))]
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

#[cfg(not(fir_creek_standalone))]
#[derive(Default)]
pub(crate) struct Probe<'a> {
    pub clocks: Option<&'a Clocks>,
    pub omit: Option<Omit>,
}

#[derive(Clone, Copy)]
pub struct Request {
    pub frames: u32,
    pub timestamps: bool,
    pub(crate) omit: Option<Omit>,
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

#[cfg(not(fir_creek_standalone))]
pub struct Recorder {
    clocks: Option<Clocks>,
    trace: Trace,
    pending: VecDeque<SubmissionIndex>,
}

#[cfg(not(fir_creek_standalone))]
impl From<&Gpu> for Settings {
    fn from(gpu: &Gpu) -> Self {
        Self {
            light: gpu.look.light,
            bounce: gpu.bounce,
            passes: gpu.passes,
            levels: gpu.levels,
            reflections: gpu.reflections,
            post: gpu.post,
        }
    }
}

#[cfg(not(fir_creek_standalone))]
impl Recorder {
    pub fn new(gpu: &Gpu, request: Request, path: Path) -> Self {
        Self {
            clocks: Clocks::new(&gpu.device, &gpu.queue, request.frames + 1),
            trace: Trace::new(request, path),
            pending: VecDeque::new(),
        }
    }

    pub fn done(&self) -> bool {
        self.trace.done()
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
        let path = self.trace.path;
        ensure!(
            !self.done() && (path == Path::Window) == target.is_none(),
            "Unexpected timing frame"
        );
        let needs_slot = path == Path::Queued && self.pending.len() == 3;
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
            self.trace.miss();
            return Ok(false);
        };
        let acquired = Instant::now();
        let view = image
            .as_ref()
            .map(|i| i.texture.create_view(&Default::default()));
        let output = target.or(view.as_ref()).context("Missing frame target")?;
        let row = self.trace.len();
        let renderer = gpu.woodland.as_ref().context("Missing forest renderer")?;
        let mut cmd = renderer.borrow_mut().draw(
            gpu,
            frame,
            output,
            playback.is_some_and(|p| p.paused),
            Probe {
                clocks: self.clocks.as_ref(),
                omit: self.trace.request.omit,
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
        let wait = row == 0 || path == Path::Serial;
        if wait {
            gpu.device.poll(PollType::wait_for(id))?;
        } else {
            if path == Path::Window {
                self.pending.clear();
            }
            self.pending.push_back(id);
        }
        let end = Instant::now();
        let size = gpu.targets.size;
        self.trace.push(
            FrameSample {
                frame,
                tick,
                playback,
                size: [size.width, size.height],
                triangles: renderer.borrow().triangles(),
                settings: gpu.into(),
            },
            Instants {
                start,
                prepared,
                ready,
                acquired,
                encoded,
                submitted,
                presented,
                end,
                wait,
                needs_slot,
            },
            || gpu.page_stats()["stream"].clone(),
        )?;
        Ok(true)
    }

    pub fn finish(mut self, gpu: &Gpu) -> Result<Value> {
        ensure!(self.trace.len() > 1, "No measured frames");
        let drain_start = Instant::now();
        if let Some(last) = self.pending.pop_back() {
            gpu.device.poll(PollType::wait_for(last))?;
        }
        let end = Instant::now();
        let timestamps = if let Some(clocks) = &self.clocks {
            let rows = clocks.read(&gpu.device, &gpu.queue, self.trace.len())?;
            ensure!(
                rows.len() == self.trace.len(),
                "Incomplete timestamp readback"
            );
            for (index, times) in rows.into_iter().enumerate() {
                if let Some(times) = times {
                    self.trace.set_gpu(index, times)?;
                }
            }
            TimestampStatus::Available {
                period_ns: f64::from(clocks.period()),
            }
        } else if self.trace.request.timestamps {
            TimestampStatus::Unsupported
        } else {
            TimestampStatus::Disabled
        };
        let info = &gpu.info;
        self.trace.finish(Report {
            drain_start, end,
            adapter: json!({"name":info.name,"backend":format!("{:?}",info.backend),"device":info.device,
                "vendor":info.vendor,"driver":info.driver,"driver_info":info.driver_info}),
            renderer: gpu.comparison(),
            present_mode: gpu.surface.as_ref().map(|(_, c)| format!("{:?}", c.present_mode)),
            timestamps,
        })
    }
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
