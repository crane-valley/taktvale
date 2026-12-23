//! Short, evenly sampled windows around verified recording boundaries.
use crate::{Camera, Playback, Scene, Take, Weather, digest};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod receipt;
pub(crate) use receipt::check;
#[cfg(test)]
mod tests;

pub const REQUEST_LIMIT: usize = 2048;
const MAX_PIXELS: u64 = 180 * 1280 * 720;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Anchor {
    Event,
    Shot,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Request {
    version: u8,
    shot: String,
    anchor: Anchor,
    fps: u32,
    frames_before: u32,
    frames_after: u32,
    arc_degrees: f32,
    distance_change_m: f32,
}

impl Request {
    fn span(&self, [w, h]: [u32; 2]) -> Result<(u32, u32)> {
        ensure!(self.version == 1, "Expected clip version 1");
        ensure!(
            (1..=60).contains(&self.fps) && 60u32.is_multiple_of(self.fps),
            "Clip fps must divide 60"
        );
        let step = 60 / self.fps;
        let span = self.frames_before.saturating_add(self.frames_after);
        ensure!(
            (1..240).contains(&span) && span * step <= 600,
            "Use 2 to 240 frames spanning at most 600 ticks, including the anchor"
        );
        ensure!(
            u64::from(w) * u64::from(h) * u64::from(span + 1) <= MAX_PIXELS,
            "Clip exceeds {MAX_PIXELS} pixels. Reduce scene size or frame count"
        );
        ensure!(
            self.arc_degrees.abs() <= 180. && self.distance_change_m.abs() <= 12.,
            "Use an arc up to 180 degrees and a distance change up to 12 m"
        );
        Ok((step, span))
    }

    fn view(&self, mut base: Camera, index: u32, span: u32) -> Result<Camera> {
        if index == self.frames_before {
            return Ok(base);
        }
        let smooth = |i: u32| {
            let p = i as f32 / span as f32;
            p * p * (3. - 2. * p)
        };
        // Keep the authored angle at the anchor even when the lead and tail differ in length.
        let offset = smooth(index) - smooth(self.frames_before);
        base.azimuth += offset * self.arc_degrees;
        if base.azimuth > 360. {
            base.azimuth -= 360.;
        }
        if base.azimuth < -360. {
            base.azimuth += 360.;
        }
        base.distance += offset * self.distance_change_m;
        base.check()
            .with_context(|| format!("Orbit outside limits at frame {index}"))?;
        Ok(base)
    }
}

pub struct Plan {
    pub inputs: [(&'static str, Vec<u8>); 4],
    pub views: Vec<(u32, Camera)>,
    pub report: Value,
}

pub fn filename(i: usize) -> String {
    format!("frame-{i:04}.png")
}

impl Plan {
    pub fn compile(take: &Take, scene: &Scene, weather: Weather, input: &[u8]) -> Result<Self> {
        ensure!(
            input.len() <= REQUEST_LIMIT,
            "Clip request exceeds {REQUEST_LIMIT} bytes"
        );
        ensure!(
            serde_json::from_slice::<Value>(input)?.is_object(),
            "Use a named clip request"
        );
        let request: Request = serde_json::from_slice(input)?;
        let (step, span) = request.span(scene.size)?;
        let shot = scene
            .shots
            .iter()
            .find(|s| s.id == request.shot)
            .context("Unknown clip shot. Run plan")?;
        let marks = &take.marks;
        ensure!(
            shot.on_map(marks),
            "Clip shot belongs to another map. Run plan"
        );
        let event = marks
            .at(shot.event)
            .context("Clip event was not recorded. Run plan")?;
        let still = shot.resolve(marks);
        let at = match request.anchor {
            Anchor::Event => event,
            Anchor::Shot => still.context("Clip shot is outside the recorded view")?,
        };
        let start = at
            .checked_sub(step * request.frames_before)
            .context("Clip starts before the recording")?;
        let end = start
            .checked_add(step * span)
            .context("Clip end overflow")?;
        ensure!(
            marks.visible(start) && marks.visible(end),
            "Clip {start}..{end} exceeds the recorded view. Shorten the handles"
        );
        ensure!(
            !marks.entry.is_some_and(|t| start < t && t <= end)
                && !marks.last.is_some_and(|t| start <= t && t < end),
            "Clip {start}..{end} crosses a court transition. Use separate shots"
        );
        let base = shot.view(marks);
        let mut views = Vec::with_capacity((span + 1) as usize);
        let mut frames = Vec::with_capacity(views.capacity());
        let mut playback = Playback::new(take)?;
        for i in 0..=span {
            let t = start + i * step;
            let camera = request.view(base, i, span)?;
            playback.seek(take, t)?;
            let trip = &playback.trip;
            views.push((t, camera));
            let mut frame = json!({"index":i,"file":filename(i as usize),"boundary":t,
                "offset_ticks":i64::from(t)-i64::from(at),"camera":camera,
                "stage":trip.game().state().stage,"state":trip.game().digest(),"trace":trip.game().trace()});
            let impact = scene.impact.filter(|_| {
                trip.game().state().stage == taktvale_action::frontier::Stage::Encounter
            });
            let guardian_lag = playback.impact.guardian_lag(impact.unwrap_or_default());
            if let Some(style) = impact {
                frame["guardian_lag_ticks"] = json!(guardian_lag);
                frame["swing_lag_ticks"] = json!(playback.impact.sample(style).map(|p| p.lag));
            }
            if let Some(score) = &scene.guardian_motion {
                frame["guardian_motion"] = json!(score.sample(trip.game(), guardian_lag));
            }
            take.describe_boundary(&mut frame, t);
            frames.push(frame);
        }
        let inputs = [
            ("save.json", serde_json::to_vec(&take.recording)?),
            ("scene.json", serde_json::to_vec_pretty(&scene)?),
            ("wind.json", serde_json::to_vec_pretty(&weather)?),
            ("clip.json", serde_json::to_vec_pretty(&request)?),
        ];
        let hashes = inputs
            .iter()
            .map(|(k, v)| (k.to_string(), json!(digest(v))))
            .collect::<serde_json::Map<_, _>>();
        let report = json!({"version":1,"take":take.identity(),"inputs_sha256":hashes,"clip":request,
            "event":shot.event,"event_boundary":event,"still_boundary":still,"subject":base.subject,
            "anchor_index":request.frames_before,"anchor_boundary":at,"size":scene.size,
            "step_ticks":step,"frame_count":span+1,"frames":frames});
        Ok(Self {
            inputs,
            views,
            report,
        })
    }
}
