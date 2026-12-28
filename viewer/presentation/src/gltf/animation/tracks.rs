use super::{Data, Skeleton, Transform, Value, fields, id, list};
use crate::gltf::transform::{dot, unit};
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Target {
    Translation,
    Rotation,
    Scale,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Curve {
    Step,
    Linear,
    Cubic,
}

struct Channel {
    node: usize,
    target: Target,
    curve: Curve,
    times: Vec<f32>,
    values: Vec<[f32; 4]>,
}

pub(in crate::gltf) struct Clip {
    pub name: String,
    pub end: f32,
    channels: Vec<Channel>,
}

impl Clip {
    pub(super) fn read(
        data: &Data<'_>,
        clip: &Value,
        skeleton: &Skeleton,
        budget: &mut usize,
    ) -> Result<Self> {
        fields(clip, &["samplers", "channels"])?;
        let samplers = list(clip, "samplers", 1536)?;
        let mut used = vec![false; samplers.len()];
        let mut seen = BTreeSet::new();
        let mut channels = Vec::new();
        let mut end = 0f32;
        for entry in list(clip, "channels", 1536)? {
            fields(entry, &["sampler", "target"])?;
            let t = &entry["target"];
            fields(t, &["node", "path"])?;
            let node = id(&t["node"], skeleton.locals.len())?;
            ensure!(
                skeleton.matrices[node].is_none(),
                "Cannot animate a matrix node"
            );
            let target = match t["path"].as_str() {
                Some("translation") => Target::Translation,
                Some("rotation") => Target::Rotation,
                Some("scale") => Target::Scale,
                _ => bail!("Unsupported animation property"),
            };
            ensure!(seen.insert((node, target)), "Duplicate animation channel");
            let s = id(&entry["sampler"], samplers.len())?;
            used[s] = true;
            let channel = Channel::read(data, &samplers[s], node, target, budget)?;
            end = end.max(*channel.times.last().context("Empty animation")?);
            channels.push(channel);
        }
        ensure!(
            !channels.is_empty() && used.iter().all(|v| *v),
            "Missing channel or unused animation sampler"
        );
        Ok(Self {
            name: clip["name"].as_str().unwrap_or_default().to_owned(),
            end,
            channels,
        })
    }

    pub(super) fn apply(&self, seconds: f32, local: &mut [Transform]) -> Result<()> {
        for channel in &self.channels {
            let [x, y, z, w] = channel.sample(seconds)?;
            let node = &mut local[channel.node];
            match channel.target {
                Target::Translation => node.translation = [x, y, z],
                Target::Rotation => node.rotation = [x, y, z, w],
                Target::Scale => node.scale = [x, y, z],
            }
        }
        Ok(())
    }
}

impl Channel {
    fn read(
        data: &Data<'_>,
        sampler: &Value,
        node: usize,
        target: Target,
        budget: &mut usize,
    ) -> Result<Self> {
        fields(sampler, &["input", "output", "interpolation"])?;
        let curve = match sampler.get("interpolation") {
            None => Curve::Linear,
            Some(v) if v == "LINEAR" => Curve::Linear,
            Some(v) if v == "STEP" => Curve::Step,
            Some(v) if v == "CUBICSPLINE" => Curve::Cubic,
            _ => bail!("Unsupported interpolation"),
        };
        let input = data.accessor(&sampler["input"])?;
        let output = data.accessor(&sampler["output"])?;
        input.packed()?;
        output.packed()?;
        *budget = budget
            .checked_sub(input.count)
            .context("Animation key budget exceeded")?;
        let cubic = curve == Curve::Cubic;
        ensure!(
            !cubic || input.count >= 2,
            "A cubic spline needs at least two keys"
        );
        ensure!(
            output.count == input.count * if cubic { 3 } else { 1 },
            "Wrong animation output count"
        );
        let mut times = Vec::with_capacity(input.count);
        for i in 0..input.count {
            let [t] = input.values(i)?;
            ensure!(
                t >= 0. && times.last().is_none_or(|&prev| prev < t),
                "Expected strictly increasing nonnegative times"
            );
            times.push(t);
        }
        let ([min], [max]) = data.bounds(&sampler["input"])?;
        ensure!(
            times[0] == min && times[input.count - 1] == max,
            "Wrong key time bounds"
        );
        let mut values = Vec::with_capacity(output.count);
        for i in 0..output.count {
            let key = !cubic || i % 3 == 1;
            let value = if target == Target::Rotation {
                let q = output.values(i)?;
                if key { unit(q)? } else { q }
            } else {
                let [x, y, z] = output.values(i)?;
                ensure!(
                    !key || target != Target::Scale || ![x, y, z].contains(&0.),
                    "Singular scale key"
                );
                [x, y, z, 0.]
            };
            values.push(value);
        }
        Ok(Self {
            node,
            target,
            curve,
            times,
            values,
        })
    }

    fn sample(&self, seconds: f32) -> Result<[f32; 4]> {
        let upper = self.times.partition_point(|&t| t <= seconds);
        let i = upper.saturating_sub(1);
        let at = |i: usize| {
            if self.curve == Curve::Cubic {
                3 * i + 1
            } else {
                i
            }
        };
        let a = self.values[at(i)];
        if upper == 0
            || upper == self.times.len()
            || self.curve == Curve::Step
            || self.times[i] == seconds
        {
            return Ok(a);
        }
        let b = self.values[at(upper)];
        let dt = self.times[upper] - self.times[i];
        let t = (seconds - self.times[i]) / dt;
        let rotation = self.target == Target::Rotation;
        let value = if self.curve == Curve::Cubic {
            let outgoing = self.values[at(i) + 1];
            let incoming = self.values[at(upper) - 1];
            let u = 1. - t;
            std::array::from_fn(|k| {
                (1. + 2. * t) * u * u * a[k]
                    + t * u * u * dt * outgoing[k]
                    + t * t * (3. - 2. * t) * b[k]
                    - t * t * u * dt * incoming[k]
            })
        } else if rotation {
            slerp(a, b, t)
        } else {
            std::array::from_fn(|k| a[k] * (1. - t) + b[k] * t)
        };
        if rotation {
            let len = dot(value, value).sqrt();
            ensure!(len.is_normal(), "Degenerate animation rotation");
            Ok(value.map(|v| v / len))
        } else {
            Ok(value)
        }
    }
}

fn slerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let d = dot(a, b);
    let b = if d < 0. { b.map(|v| -v) } else { b };
    let (u, v) = if d.abs() > 0.9995 {
        (1. - t, t)
    } else {
        let angle = d.abs().acos();
        (
            ((1. - t) * angle).sin() / angle.sin(),
            (t * angle).sin() / angle.sin(),
        )
    };
    std::array::from_fn(|i| a[i] * u + b[i] * v)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quaternions_take_the_short_arc_but_splines_keep_their_tangents() -> Result<()> {
        let mut track = Channel {
            times: vec![0., 2.],
            node: 0,
            target: Target::Rotation,
            curve: Curve::Linear,
            values: vec![[0., 0., 0., 1.], [0., 0., -(3f32.sqrt() / 2.), -0.5]],
        };
        let [_, _, z, w] = track.sample(0.5)?;
        let angle = 15f32.to_radians();
        assert!((z - angle.sin()).abs() < 1e-6 && (w - angle.cos()).abs() < 1e-6);
        track.curve = Curve::Cubic;
        track.values = vec![
            [0.; 4],
            [0., 0., 0., 1.],
            [0., 0., 2., 0.],
            [0.; 4],
            [0., 0., 0., 1.],
            [0.; 4],
        ];
        let q = track.sample(1.)?;
        assert!((q[2] * 2. - q[3]).abs() < 1e-6 && (dot(q, q) - 1.).abs() < 1e-6);
        track.values[2] = [0.; 4];
        track.values[4][3] = -1.;
        assert!(track.sample(1.).is_err());
        Ok(())
    }
}
