use super::{
    Recipe, Source,
    recipe::{Emitter, Shape},
};
use crate::math::{Lens, V};
use serde_json::{Value, json};

pub const SLOTS: u32 = 4096;
pub const JOBS: usize = 256;
pub const STRIDE: usize = 144;
pub const SPRITE: usize = 64;
pub fn limits() -> Value {
    json!({"emitters":16,"jobs":JOBS,"slots":SLOTS,"bytes":STRIDE*JOBS+SLOTS as usize*SPRITE})
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Span {
    pub first: u32,
    pub flow: u32,
    pub burst: u32,
}
impl Span {
    pub fn count(self) -> u32 {
        self.flow + self.burst
    }
    pub fn new(e: &Emitter, t: u32) -> Self {
        let max = e.lifetime_ticks[1];
        let until = |tick: u64| (tick * u64::from(e.rate_hz)).div_ceil(60);
        let end = u64::from(t) + 1;
        let first = until(end.saturating_sub(u64::from(max)));
        Self {
            first: first as u32,
            flow: (until(end) - first) as u32,
            burst: if t < max { e.burst } else { 0 },
        }
    }
}
struct Task<'a> {
    source: Source,
    e: &'a Emitter,
    seed: u32,
    span: Span,
    depth: f32,
}
impl Task<'_> {
    fn pack(&self, data: &mut Vec<u8>, start: u32) {
        let p = self.source;
        let e = self.e;
        let mut vector = |x: V, w: f32| {
            for a in [x.0, x.1, x.2, w] {
                data.extend(a.to_le_bytes());
            }
        };
        let [a, b] = e.colours();
        vector(p.at, p.scale);
        vector(p.axis, e.cone_deg.to_radians().cos());
        vector(a, e.gain);
        vector(b, e.opacity);
        vector(V(e.radius_m, e.lift_mps2, e.drag_per_s), e.wind);
        vector(V(e.speed_mps[0], e.speed_mps[1], e.swirl_m), e.stretch_s);
        let leading_age = if self.span.flow > 0 {
            let rate = u64::from(e.rate_hz);
            (((u64::from(p.elapsed) + 1) * rate - u64::from(self.span.first) * 60) as f32)
                / rate as f32
        } else {
            0.
        };
        vector(
            V(e.size_m[0], e.size_m[1], e.shape as u8 as f32),
            leading_age,
        );
        let [min, max] = e.lifetime_ticks;
        let span = self.span;
        for n in [
            p.elapsed,
            e.rate_hz,
            self.seed,
            (max << 16) | min,
            span.first,
            span.flow,
            span.burst,
            start,
        ] {
            data.extend(n.to_le_bytes());
        }
    }
}
#[derive(Default)]
pub struct Batch {
    pub bytes: Vec<u8>,
    pub slots: u32,
    dropped: u32,
    sources: usize,
    peak: u32,
    omitted: u64,
    uploaded: u64,
}
impl Batch {
    pub fn jobs(&self) -> u32 {
        (self.bytes.len() / STRIDE) as u32
    }
    pub fn stats(&self) -> Value {
        json!({"sources":self.sources,"jobs":self.jobs(),"slots":self.slots,"omitted":self.dropped,"upload_bytes":self.bytes.len(),"peak_slots":self.peak,"omitted_total":self.omitted,"scheduled_bytes_total":self.uploaded})
    }
    pub fn prepare(&mut self, recipe: &Recipe, sources: &[Source], lens: Option<Lens>) {
        self.bytes.clear();
        self.sources = sources.len();
        self.dropped = 0;
        self.slots = 0;
        let mut work = Vec::new();
        for &p in sources {
            for (name, e) in &recipe.emitters {
                if !e.event.accepts(p.kind) {
                    continue;
                }
                let mut span = Span::new(e, p.elapsed);
                if span.count() == 0 {
                    continue;
                }
                let room = if work.len() >= JOBS {
                    0
                } else {
                    SLOTS - self.slots
                };
                self.dropped += span.count().saturating_sub(room);
                if room == 0 {
                    continue;
                }
                span.burst = span.burst.min(room);
                span.flow = span.flow.min(room - span.burst);
                self.slots += span.count();
                let seed = name.bytes().fold(recipe.seed ^ p.key, |h, x| {
                    (h ^ u32::from(x)).wrapping_mul(16777619)
                });
                let depth = lens.map_or(0., |l| (p.at - l.eye).dot(l.forward));
                work.push(Task {
                    source: p,
                    e,
                    seed,
                    span,
                    depth,
                });
            }
        }
        // Admission is independent of the camera. Draw distant smoke first and hot sparks last.
        work.sort_by(|a, b| {
            let layer = |t: &Task| match t.e.shape {
                Shape::Smoke => 0,
                Shape::Flame => 1,
                _ => 2,
            };
            layer(a)
                .cmp(&layer(b))
                .then_with(|| b.depth.total_cmp(&a.depth))
        });
        let mut start = 0;
        for t in work {
            t.pack(&mut self.bytes, start);
            start += t.span.count();
        }
        self.peak = self.peak.max(self.slots);
        self.omitted += u64::from(self.dropped);
        self.uploaded += self.bytes.len() as u64;
        debug_assert_eq!(start, self.slots);
        debug_assert_eq!(self.bytes.len() % STRIDE, 0);
    }
}
