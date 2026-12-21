//! Backend-neutral CPU timeline and retirement-ordered GPU samples.
use super::{COUNT, Frame, PASSES, Path, Request, distribution};
use crate::{lighting, shell::Playback};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy)]
pub(crate) struct Settings {
    pub light: u8,
    pub bounce: lighting::Bounce,
    pub passes: u8,
    pub levels: u8,
    pub reflections: lighting::Reflections,
    pub post: lighting::Post,
}

pub(crate) struct FrameSample<'a, 'frame> {
    pub frame: &'a Frame<'frame>,
    pub tick: u32,
    pub playback: Option<Playback>,
    pub size: [u32; 2],
    pub triangles: [u64; 4],
    pub settings: Settings,
}

pub(crate) struct Instants {
    pub start: Instant,
    pub prepared: Instant,
    pub ready: Instant,
    pub acquired: Instant,
    pub encoded: Instant,
    pub submitted: Instant,
    pub presented: Instant,
    pub end: Instant,
    pub wait: bool,
    pub needs_slot: bool,
}

pub(crate) enum TimestampStatus {
    Available {
        period_ns: f64,
    },
    #[cfg_attr(
        fir_creek_standalone,
        allow(
            dead_code,
            reason = "This status belongs to optional timestamp queries in the comparison viewer"
        )
    )]
    Unsupported,
    Disabled,
}

pub(crate) struct Report {
    pub drain_start: Instant,
    pub end: Instant,
    pub adapter: Value,
    pub renderer: Value,
    pub present_mode: Option<String>,
    pub timestamps: TimestampStatus,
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
    gpu_ns: Option<[u64; COUNT]>,
}

pub(crate) struct Trace {
    pub(super) request: Request,
    pub(super) path: Path,
    origin: Option<Instant>,
    first_unix_ms: Option<u128>,
    missed: u32,
    samples: Vec<Sample>,
    examples: Vec<Value>,
}

fn ns(a: Instant, b: Instant) -> u64 {
    b.duration_since(a).as_nanos() as u64
}

impl Trace {
    pub fn new(request: Request, path: Path) -> Self {
        Self {
            request,
            path,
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

    /// The next row number. Row zero belongs to warm-up.
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn miss(&mut self) {
        self.missed += 1;
    }

    /// Record one submitted frame and return its row number.
    pub fn push(
        &mut self,
        sample: FrameSample<'_, '_>,
        cpu: Instants,
        stream: impl FnOnce() -> Value,
    ) -> Result<usize> {
        ensure!(!self.done(), "Trace already has its requested frames");
        ensure!(
            [
                cpu.start,
                cpu.prepared,
                cpu.ready,
                cpu.acquired,
                cpu.encoded,
                cpu.submitted,
                cpu.presented,
                cpu.end,
            ]
            .is_sorted(),
            "Out-of-order CPU timing boundaries"
        );
        let row = self.len();
        if row == 1 {
            self.origin = Some(cpu.start);
            self.first_unix_ms = SystemTime::now()
                .checked_sub(cpu.end.duration_since(cpu.start))
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis());
        }
        let offset = cpu
            .start
            .checked_duration_since(self.origin.unwrap_or(cpu.start))
            .context("Frame starts before the trace origin")?
            .as_nanos() as u64;
        let interval = if row > 1 {
            Some(
                offset
                    .checked_sub(self.samples[row - 1].cpu_ns.start)
                    .context("Frame starts precede earlier measured samples")?,
            )
        } else {
            None
        };
        let FrameSample {
            frame,
            tick,
            playback,
            size,
            triangles,
            settings,
        } = sample;
        self.samples.push(Sample {
            tick,
            triangles,
            size,
            eye: frame.lens.eye.array(),
            forward: frame.lens.forward.array(),
            focal: frame.lens.focal,
            fps_limit: playback.and_then(|p| p.fps),
            paused: playback.is_some_and(|p| p.paused),
            light: settings.light,
            gi: settings.bounce as u8,
            bounces: settings.passes,
            levels: settings.levels,
            reflections: settings.reflections.name(),
            post: settings.post.name(),
            cpu_ns: Cpu {
                start: offset,
                interval,
                prepare: ns(cpu.start, cpu.prepared),
                slot_wait: if cpu.needs_slot {
                    ns(cpu.prepared, cpu.ready)
                } else {
                    0
                },
                acquire: if self.path == Path::Window {
                    ns(cpu.ready, cpu.acquired)
                } else {
                    0
                },
                encode: ns(cpu.acquired, cpu.encoded),
                submit: ns(cpu.encoded, cpu.submitted),
                present: if self.path == Path::Window {
                    ns(cpu.submitted, cpu.presented)
                } else {
                    0
                },
                completion_wait: if cpu.wait {
                    ns(cpu.presented, cpu.end)
                } else {
                    0
                },
                frame: ns(cpu.start, cpu.end),
            },
            gpu_ns: None,
        });
        if row == 1 || row == self.request.frames as usize / 2 + 1 || self.done() {
            self.examples
                .push(json!({"sample":row-1,"tick":tick,"stream":stream()}));
        }
        Ok(row)
    }

    /// Insert the ten pass times and total for a previously recorded row.
    pub fn set_gpu(&mut self, row: usize, times: [u64; COUNT]) -> Result<()> {
        let entry = self
            .samples
            .get_mut(row)
            .context("GPU timing row has not been recorded")?;
        ensure!(entry.gpu_ns.is_none(), "GPU timing row already recorded");
        ensure!(times[COUNT - 1] > 0, "Missing GPU total duration");
        entry.gpu_ns = Some(times);
        Ok(())
    }

    pub fn finish(mut self, report: Report) -> Result<Value> {
        let started = self.origin.context("No measured frames")?;
        ensure!(
            started <= report.drain_start && report.drain_start <= report.end,
            "Out-of-order trace drain timing"
        );
        let elapsed = ns(started, report.end);
        let (status, period_ns) = match report.timestamps {
            TimestampStatus::Available { period_ns } => {
                ensure!(
                    period_ns.is_finite() && period_ns > 0.,
                    "Invalid GPU timestamp period"
                );
                ("available", Some(period_ns))
            }
            TimestampStatus::Unsupported => ("unsupported", None),
            TimestampStatus::Disabled => ("disabled", None),
        };
        let warmup = self.samples.remove(0);
        let n = self.samples.len();
        let valid = self
            .samples
            .iter()
            .filter_map(|sample| sample.gpu_ns)
            .collect::<Vec<_>>();
        ensure!(
            period_ns.is_some() || (valid.is_empty() && warmup.gpu_ns.is_none()),
            "GPU rows exist without available timestamps"
        );
        let mut columns = PASSES.to_vec();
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
            .filter(|sample| sample.cpu_ns.start > 0)
            .map(|sample| (n - 1) as f64 * 1e9 / sample.cpu_ns.start as f64);
        let mut output = json!({
            "format":1,"path":self.path,"omitted":self.request.omit,"requested_frames":self.request.frames,"frames":n,
            "first_unix_ms":self.first_unix_ms,"elapsed_ns":elapsed,"drain_ns":ns(report.drain_start,report.end),
            "fps":n as f64*1e9/elapsed.max(1) as f64,"frame_start_fps":cadence,"acquire_skips":self.missed,
            "adapter":report.adapter, "renderer":report.renderer, "present_mode":report.present_mode,
            "timestamps":status,"period_ns":period_ns,
            "triangle_columns":["main","reflection","near_shadow","far_shadow"],
            "valid_gpu_frames":valid.len(),"gpu_columns":columns,"gpu_ns":gpu_ns,
            "cpu_ns":summary(&self.samples),"warmup":warmup,"examples":self.examples
        });
        output["samples"] = serde_json::to_value(self.samples)?;
        Ok(output)
    }
}

fn summary(rows: &[Sample]) -> Value {
    let q = |f: fn(&Cpu) -> u64| distribution(rows.iter().map(|row| f(&row.cpu_ns)).collect());
    let intervals = rows
        .iter()
        .filter_map(|row| row.cpu_ns.interval)
        .collect::<Vec<_>>();
    json!({"interval":(!intervals.is_empty()).then(||distribution(intervals)),
        "prepare":q(|c|c.prepare),"slot_wait":q(|c|c.slot_wait),"acquire":q(|c|c.acquire),
        "encode":q(|c|c.encode),"submit":q(|c|c.submit),"present":q(|c|c.present),
        "completion_wait":q(|c|c.completion_wait),"frame":q(|c|c.frame)})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        gpu::Mode,
        math::{Lens, V},
        mesh::Mesh,
    };
    use std::{cell::Cell, time::Duration};

    fn frame(mesh: &Mesh) -> Frame<'_> {
        Frame {
            lens: Lens {
                eye: V(1., 2., 3.),
                right: V(1., 0., 0.),
                up: V(0., 1., 0.),
                forward: V(0., 0., -1.),
                aspect: 16. / 9.,
                focal: 1.25,
            },
            focus: V(0., 0., 0.),
            seconds: 0.,
            mode: Mode::Colour,
            moving: mesh,
            overlay: &[],
        }
    }

    fn sample<'a, 'frame>(frame: &'a Frame<'frame>, tick: u32) -> FrameSample<'a, 'frame> {
        FrameSample {
            frame,
            tick,
            playback: Some(Playback {
                fps: Some(60),
                paused: tick == 2,
            }),
            size: [1920, 1080],
            triangles: [4, 3, 2, 1],
            settings: Settings {
                light: 1,
                bounce: lighting::Bounce::On,
                passes: 2,
                levels: 3,
                reflections: lighting::Reflections::On,
                post: lighting::Post::Off,
            },
        }
    }

    fn instants(at: Instant, wait: bool, needs_slot: bool) -> Instants {
        let t = |ns| at + Duration::from_nanos(ns);
        Instants {
            start: at,
            prepared: t(10),
            ready: t(30),
            acquired: t(60),
            encoded: t(100),
            submitted: t(150),
            presented: t(210),
            end: t(280),
            wait,
            needs_slot,
        }
    }

    fn report(at: Instant, timestamps: TimestampStatus) -> Report {
        Report {
            drain_start: at + Duration::from_millis(20),
            end: at + Duration::from_millis(21),
            adapter: json!({"name":"test"}),
            renderer: json!({"implementation":"test"}),
            present_mode: Some("AutoVsync".into()),
            timestamps,
        }
    }

    #[test]
    fn window_keeps_warmup_separate_and_collects_examples_lazily() -> Result<()> {
        let mesh = Mesh::default();
        let frame = frame(&mesh);
        let now = Instant::now();
        let request = Request::new(16, false)?.omitting(Some(super::super::Omit::Shafts));
        let mut trace = Trace::new(request, Path::Window);
        let stats_calls = Cell::new(0);
        trace.miss();
        for row in 0..=16 {
            let time = now + Duration::from_millis(row);
            assert_eq!(
                trace.push(
                    sample(&frame, row as u32),
                    instants(time, row == 0, row > 2),
                    || {
                        stats_calls.set(stats_calls.get() + 1);
                        json!({"row":row})
                    }
                )?,
                row as usize
            );
        }
        assert!(trace.done());
        assert_eq!(trace.len(), 17);
        assert_eq!(stats_calls.get(), 3);
        let output = trace.finish(report(now, TimestampStatus::Disabled))?;
        assert_eq!(output["path"], "window");
        assert_eq!(output["omitted"], "shafts");
        assert_eq!(output["requested_frames"], 16);
        assert_eq!(output["frames"], 16);
        assert_eq!(output["acquire_skips"], 1);
        assert_eq!(output["warmup"]["tick"], 0);
        assert_eq!(output["warmup"]["cpu_ns"]["completion_wait"], 70);
        assert_eq!(output["warmup"]["cpu_ns"]["acquire"], 30);
        assert_eq!(output["samples"][0]["tick"], 1);
        assert_eq!(output["samples"][0]["fps_limit"], 60);
        assert_eq!(output["samples"][1]["paused"], true);
        assert_eq!(output["samples"][1]["cpu_ns"]["interval"], 1_000_000);
        assert_eq!(output["samples"][2]["cpu_ns"]["slot_wait"], 20);
        assert_eq!(output["samples"][2]["cpu_ns"]["present"], 60);
        assert_eq!(
            output["examples"],
            json!([
                {"sample":0,"tick":1,"stream":{"row":1}},
                {"sample":8,"tick":9,"stream":{"row":9}},
                {"sample":15,"tick":16,"stream":{"row":16}},
            ])
        );
        assert_eq!(output["elapsed_ns"], 20_000_000);
        assert_eq!(output["drain_ns"], 1_000_000);
        assert!(output["period_ns"].is_null());
        assert!(output["gpu_ns"].is_null());
        Ok(())
    }

    #[test]
    fn gpu_retirement_joins_by_row_and_quantiles_exclude_startup() -> Result<()> {
        let mesh = Mesh::default();
        let frame = frame(&mesh);
        let now = Instant::now();
        let mut trace = Trace::new(Request::new(16, true)?, Path::Queued);
        for row in 0..4 {
            trace.push(
                sample(&frame, row as u32),
                instants(now + Duration::from_millis(row), row == 0, false),
                || Value::Null,
            )?;
        }
        trace.set_gpu(3, [900; COUNT])?;
        trace.set_gpu(0, [99_000; COUNT])?;
        trace.set_gpu(1, [200; COUNT])?;
        assert!(trace.set_gpu(4, [100; COUNT]).is_err());
        assert!(trace.set_gpu(1, [100; COUNT]).is_err());
        let output = trace.finish(report(now, TimestampStatus::Available { period_ns: 0.5 }))?;
        assert_eq!(output["requested_frames"], 16);
        assert_eq!(output["frames"], 3);
        assert_eq!(output["valid_gpu_frames"], 2);
        assert_eq!(output["warmup"]["gpu_ns"][10], 99_000);
        assert_eq!(output["samples"][0]["gpu_ns"][10], 200);
        assert!(output["samples"][1]["gpu_ns"].is_null());
        assert_eq!(output["samples"][2]["gpu_ns"][10], 900);
        assert_eq!(output["gpu_ns"]["total"]["p50"], 200);
        assert_eq!(output["gpu_ns"]["total"]["p95"], 900);
        assert_eq!(output["gpu_ns"]["total"]["p99"], 900);
        assert_eq!(output["samples"][0]["cpu_ns"]["acquire"], 0);
        assert_eq!(output["samples"][0]["cpu_ns"]["present"], 0);
        assert_eq!(output["period_ns"], 0.5);
        Ok(())
    }

    #[test]
    fn rejects_unrecorded_measurements_and_inverted_boundaries() -> Result<()> {
        let mesh = Mesh::default();
        let frame = frame(&mesh);
        let now = Instant::now();
        let mut trace = Trace::new(Request::new(16, true)?, Path::Serial);
        let mut bad = instants(now, true, false);
        bad.ready = now;
        assert!(
            trace
                .push(sample(&frame, 0), bad, || unreachable!())
                .is_err()
        );
        assert_eq!(trace.len(), 0);
        trace.push(
            sample(&frame, 0),
            instants(now, true, false),
            || unreachable!(),
        )?;
        assert!(
            trace
                .finish(report(now, TimestampStatus::Unsupported))
                .is_err()
        );
        Ok(())
    }
}
