use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use taktvale_action::{
    hunt::{MAX_PATH, Weapon, Weapons},
    space3::METRE,
};

type Point = [f64; 3];
pub type Row = [i64; 4];
const IDENTITY: [Point; 3] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];

#[derive(Copy, Clone, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Attack {
    Light,
    Heavy,
}

impl Attack {
    pub fn current(self, weapons: &Weapons) -> &Weapon {
        match self {
            Self::Light => &weapons.light,
            Self::Heavy => &weapons.heavy,
        }
    }

    pub fn weapon(self, weapons: &mut Weapons) -> &mut Weapon {
        match self {
            Self::Light => &mut weapons.light,
            Self::Heavy => &mut weapons.heavy,
        }
    }

    pub fn init(self, weapon: &Weapon) -> Track {
        let mut windows = Vec::new();
        for &[window, ..] in &weapon.path {
            if windows.len() < window as usize {
                windows.push(0);
            }
            *windows.last_mut().expect("validated window") += 1;
        }
        Track {
            version: 1,
            attack: self,
            asset: match self {
                Self::Light => "4e48480d-b6f8-4879-bc38-e0373aedd971",
                Self::Heavy => "8a790a74-8421-4204-98b9-5267a6aa22c8",
            }
            .into(),
            feet: "feet".into(),
            blade: "blade".into(),
            marker: 0,
            first_time: 1,
            windows,
            offsets: Vec::new(),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub version: u32,
    pub asset: String,
    pub attack: Attack,
    feet: String,
    blade: String,
    marker: usize,
    first_time: u32,
    windows: Vec<u8>,
    offsets: Vec<Edit>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    sample: usize,
    by: [i64; 3],
}

impl Track {
    pub fn shift_height(&mut self, sample: usize, by: i64) {
        if by != 0 {
            self.offsets.push(Edit {
                sample,
                by: [0, by, 0],
            });
        }
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "Expected strike version 1");
        taktvale_assets::canonical_uuid(&self.asset)?;
        ensure!(self.feet != self.blade, "Use distinct feet and blade nodes");
        ensure!(
            (1..=8).contains(&self.windows.len()) && !self.windows.contains(&0),
            "Use one to eight positive window lengths"
        );
        let count: usize = self.windows.iter().map(|&x| usize::from(x)).sum();
        ensure!(count <= MAX_PATH, "Path exceeds {MAX_PATH} samples");
        let mut seen = [false; MAX_PATH];
        for Edit { sample, .. } in &self.offsets {
            ensure!(
                *sample < count,
                "Edit outside the active path at sample {sample}"
            );
            ensure!(!seen[*sample], "Multiple edits to sample {sample}");
            seen[*sample] = true;
        }
        Ok(())
    }
}

// This adapter consumes only the verified report returned by the asset library.
#[derive(Deserialize)]
struct Probe {
    version: u32,
    asset: String,
    source_verified: bool,
    payload: Payload,
    sample: Clip,
}

#[derive(Deserialize)]
struct Payload {
    front_in_engine: Point,
    seconds_per_unit: [u32; 2],
}

#[derive(Deserialize)]
struct Clip {
    frames: Vec<Frame>,
}

#[derive(Deserialize)]
struct Frame {
    time: u32,
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
struct Node {
    id: String,
    matrix: [Point; 4],
    markers: Vec<Marker>,
}

#[derive(Deserialize)]
struct Marker {
    metres: Point,
}

impl Frame {
    fn node(&self, id: &str) -> Result<&Node> {
        self.nodes
            .iter()
            .find(|n| n.id == id)
            .with_context(|| format!("No node named {id}"))
    }

    fn offset(&self, track: &Track, front: Point) -> Result<[i64; 3]> {
        let feet = self.node(&track.feet)?;
        ensure!(
            feet.matrix[..3] == IDENTITY,
            "The feet node must only translate"
        );
        let marker = self
            .node(&track.blade)?
            .markers
            .get(track.marker)
            .context("Missing blade marker")?
            .metres;
        let base = feet.matrix[3];
        ensure!(
            base.iter().chain(&marker).all(|x| x.abs() <= 4096.0),
            "Use local coordinates within 4096 metres"
        );
        let [x, y, z]: Point = std::array::from_fn(|i| marker[i] - base[i]);
        let [fx, _, fz] = front;
        // At the default bearing (0, 0, -1), right is +X. Quantize once
        // after removing root translation, including sub-grid motion.
        Ok([fx * z - fz * x, y, fx * x + fz * z].map(|m| (m * METRE as f64).round() as i64))
    }
}

pub struct Bake {
    pub path: Vec<Row>,
    pub times: Vec<u32>,
    pub samples: Vec<[i64; 3]>,
}

impl Track {
    pub fn bake(&self, report: Value) -> Result<Bake> {
        self.validate()?;
        let probe: Probe = serde_json::from_value(report)?;
        ensure!(
            probe.version == 1 && probe.source_verified && probe.asset == self.asset,
            "Expected a verified asset report"
        );
        let [n, d] = probe.payload.seconds_per_unit.map(u64::from);
        let rate = n * 60;
        let mut bake = Bake {
            path: vec![],
            times: vec![],
            samples: vec![],
        };
        for (i, &length) in self.windows.iter().enumerate() {
            for _ in 0..length {
                let sample = bake.path.len();
                let elapsed = sample as u64 * d;
                ensure!(
                    elapsed.is_multiple_of(rate),
                    "No exact 60 Hz timestamp at sample {sample}"
                );
                let time = u32::try_from(u64::from(self.first_time) + elapsed / rate)
                    .context("Timestamp overflow")?;
                let frame = probe
                    .sample
                    .frames
                    .iter()
                    .find(|f| f.time == time)
                    .with_context(|| format!("Missing source time {time} for sample {sample}"))?;
                let mut offset = frame
                    .offset(self, probe.payload.front_in_engine)
                    .with_context(|| format!("Sample {sample}"))?;
                bake.times.push(time);
                bake.samples.push(offset);
                if let Some(edit) = self.offsets.iter().find(|e| e.sample == sample) {
                    for (v, change) in offset.iter_mut().zip(edit.by) {
                        *v = v
                            .checked_add(change)
                            .with_context(|| format!("Edit overflow at sample {sample}"))?;
                    }
                }
                let [side, height, forward] = offset;
                ensure!(
                    (-16384..=16384).contains(&side)
                        && (0..=24576).contains(&height)
                        && (0..=24576).contains(&forward),
                    "Sample {sample} at source time {time} is outside the weapon limits: {offset:?}"
                );
                bake.path.push([i as i64 + 1, side, height, forward]);
            }
        }
        Ok(bake)
    }
}

pub fn settings() -> Value {
    let space = json!({"axes":["+x","+y","+z"],"front":"-z","metres_per_unit":[1,1],"seconds_per_unit":[1,60]});
    json!({"space":{"producer":"taktvale-strike-1","exporter":"marker-1","authored":space,"payload":space}})
}

pub fn animation(weapon: &Weapon) -> Result<Vec<u8>> {
    let transform = |p: Point| [IDENTITY[0], IDENTITY[1], IDENTITY[2], p];
    let basis = transform([0.; 3]);
    let nodes = ["feet", "blade"]
        .into_iter()
        .enumerate()
        .map(|(i, id)| {
            json!({
                "id":id,"parent":if i==0 {None} else {Some(0)},"rotation_order":"matrix",
                "pivot":[0,0,0],"bind":basis,"markers":if i==0 {Vec::new()} else {vec![[0,0,0]]}
            })
        })
        .collect::<Vec<_>>();
    let mut out = format!(
        "{{\n  \"version\": 1,\n  \"nodes\": {},\n  \"poses\": [\n",
        serde_json::to_string(&nodes)?
    );
    for (i, &[_, x, y, z]) in weapon.path.iter().enumerate() {
        let point = [x, y, -z].map(|v| v as f64 / METRE as f64);
        let pose = json!({"time":i+1,"local":[basis,transform(point)]});
        if i > 0 {
            out.push_str(",\n");
        }
        out.push_str("    ");
        out.push_str(&serde_json::to_string(&pose)?);
    }
    out.push_str("\n  ],\n  \"triangles\": []\n}\n");
    Ok(out.into_bytes())
}
