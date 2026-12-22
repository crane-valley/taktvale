//! Sparse region membership is per shape, never per actor origin.
mod motion;
pub use motion::*;
mod ray;
use crate::geometry::{Core, SIZE, add, bounded};
use crate::{
    Bounds, Cell, Channel, Channels, Point, Pose, REGION, Response, Result, Rig, coords, name,
};
pub use ray::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Probe {
    pub channel: Channel,
    pub a: Point,
    pub b: Point,
    pub radius: i64,
    #[serde(default)]
    pub delta: Point,
}

impl Probe {
    pub fn ball(channel: Channel, center: Point, radius: i64) -> Self {
        Self {
            channel,
            a: center,
            b: center,
            radius,
            delta: [0; 3],
        }
    }
    fn prepare(self) -> Result<(Core, Bounds, Vec<Cell>)> {
        if !coords::valid(self.a)
            || !coords::valid(self.b)
            || !bounded(self.delta, REGION)
            || !(0..=SIZE).contains(&self.radius)
        {
            return Err("invalid probe or sweep".into());
        }
        let core = Core::sweep(self.a, self.b, self.delta);
        let bounds = core.bounds(self.radius);
        let cells = bounds.cells()?;
        Ok((core, bounds, cells))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
pub struct Key {
    pub instance: String,
    pub shape: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Contact {
    pub key: Key,
    pub body: String,
    pub bone: String,
    pub part: String,
    pub material: String,
    pub response: Response,
    pub distance_floor: i64,
    pub radius_sum: i64,
    pub tangent: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Query {
    pub cells: usize,
    pub candidates: usize,
    pub exact_tests: usize,
    pub contacts: Vec<Contact>,
}

#[derive(Debug)]
struct Bound {
    body: String,
    bone: String,
    part: String,
    material: String,
    channels: Channels,
    core: Core,
    radius: i64,
    bounds: Bounds,
    cells: Vec<Cell>,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize)]
pub struct JointSample {
    pub parent: String,
    pub child: String,
    pub parent_anchor: Point,
    pub child_anchor: Point,
    pub collide: bool,
}

#[derive(Debug, Serialize)]
pub struct PlacedShape<'a> {
    pub key: &'a Key,
    pub body: &'a str,
    pub bone: &'a str,
    pub part: &'a str,
    pub material: &'a str,
    pub channels: Channels,
    pub radius: i64,
    pub hull: &'a [Point],
    pub bounds: Bounds,
    pub cells: &'a [Cell],
}

#[derive(Debug, Default)]
pub struct World {
    members: BTreeMap<String, Vec<Key>>,
    shapes: BTreeMap<Key, Bound>,
    grid: BTreeMap<Cell, BTreeSet<Key>>,
    joints: BTreeMap<String, Vec<JointSample>>,
}

impl World {
    /// Publish all changed cells at once. Any validation error retains the prior pose.
    pub fn place(&mut self, id: &str, rig: &Rig, pose: &Pose) -> Result<()> {
        name(id)?;
        if pose.version != 1
            || pose.model != rig.data.model
            || pose.bones.len() != rig.bones.len()
            || pose.disabled_shapes.len() > rig.shapes.len()
            || pose.broken_parts.len() > rig.data.parts.len()
        {
            return Err("pose version, model or table size mismatch".into());
        }
        let mut bones = BTreeMap::new();
        for bone in &pose.bones {
            bone.check()?;
            if !rig.bones.contains(&bone.id) || bones.insert(&bone.id, bone).is_some() {
                return Err(format!("unknown or duplicate bone {}", bone.id));
            }
        }
        let mut absent = BTreeSet::new();
        for part in &pose.broken_parts {
            if rig.part(part).and_then(|p| p.break_hp).is_none() || !absent.insert(part) {
                return Err(format!("unknown, repeated or unbreakable part {part}"));
            }
        }
        let mut disabled = BTreeSet::new();
        for shape in &pose.disabled_shapes {
            if !rig.shapes.contains(shape) || !disabled.insert(shape) {
                return Err(format!("unknown or repeated shape {shape}"));
            }
        }
        let mut frames = BTreeMap::new();
        let mut updated = Vec::new();
        for b in &rig.data.bodies {
            let bone = bones[&b.bone];
            frames.insert(&b.id, bone);
            for s in &b.shapes {
                if disabled.contains(&s.id) || absent.contains(&s.part) {
                    continue;
                }
                let (core, radius) = s.core(bone).map_err(|e| format!("{}: {e}", s.id))?;
                let bounds = core.bounds(radius);
                let cells = bounds.cells()?;
                updated.push((
                    Key {
                        instance: id.into(),
                        shape: s.id.clone(),
                    },
                    Bound {
                        body: b.id.clone(),
                        bone: b.bone.clone(),
                        part: s.part.clone(),
                        material: s.material.clone(),
                        channels: s.channels,
                        core,
                        radius,
                        bounds,
                        cells,
                    },
                ));
            }
        }
        let mut joints = Vec::new();
        for j in &rig.data.joints {
            let a = frames[&j.parent].point(j.parent_anchor);
            let b = frames[&j.child].point(j.child_anchor);
            if !coords::valid(a) || !coords::valid(b) {
                return Err("joint outside world".into());
            }
            joints.push(JointSample {
                parent: j.parent.clone(),
                child: j.child.clone(),
                parent_anchor: a,
                child_anchor: b,
                collide: j.collide,
            });
        }
        self.remove(id);
        let mut members = Vec::with_capacity(updated.len());
        for (key, shape) in updated {
            for &cell in &shape.cells {
                self.grid.entry(cell).or_default().insert(key.clone());
            }
            members.push(key.clone());
            self.shapes.insert(key, shape);
        }
        self.joints.insert(id.into(), joints);
        self.members.insert(id.into(), members);
        Ok(())
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let Some(keys) = self.members.remove(id) else {
            return false;
        };
        self.joints.remove(id);
        for key in keys {
            let shape = self.shapes.remove(&key).expect("registered shape");
            for cell in shape.cells {
                let bucket = self.grid.get_mut(&cell).expect("registered cell");
                bucket.remove(&key);
                if bucket.is_empty() {
                    self.grid.remove(&cell);
                }
            }
        }
        true
    }

    pub fn joint_pairs(&self, id: &str) -> Option<&[JointSample]> {
        self.joints.get(id).map(Vec::as_slice)
    }
    pub fn occupied_cells(&self) -> usize {
        self.grid.len()
    }

    pub fn shapes(&self) -> impl Iterator<Item = PlacedShape<'_>> {
        self.shapes.iter().map(|(key, s)| PlacedShape {
            key,
            body: &s.body,
            bone: &s.bone,
            part: &s.part,
            material: &s.material,
            channels: s.channels,
            radius: s.radius,
            hull: &s.core.points,
            bounds: s.bounds,
            cells: &s.cells,
        })
    }

    /// All intersections of a straight sweep in stable key order, including tangency.
    /// Responses describe each shape independently. They do not sort by time.
    pub fn probe(&self, probe: Probe) -> Result<Query> {
        let (core, bounds, cells) = probe.prepare()?;
        let candidates: BTreeSet<_> = cells
            .iter()
            .filter_map(|c| self.grid.get(c))
            .flatten()
            .collect();
        let mut out = Query {
            cells: cells.len(),
            candidates: candidates.len(),
            exact_tests: 0,
            contacts: vec![],
        };
        for key in candidates {
            let s = &self.shapes[key];
            let response = s.channels.get(probe.channel);
            if response == Response::Ignore || !bounds.touches(s.bounds) {
                continue;
            }
            out.exact_tests += 1;
            let d = s.core.distance(&core);
            let radius_sum = probe.radius + s.radius;
            if d.intersects(radius_sum, true) {
                out.contacts.push(Contact {
                    key: key.clone(),
                    body: s.body.clone(),
                    bone: s.bone.clone(),
                    part: s.part.clone(),
                    material: s.material.clone(),
                    response,
                    distance_floor: d.floor(),
                    radius_sum,
                    tangent: d.tangent(radius_sum),
                });
            }
        }
        Ok(out)
    }

    pub(crate) fn blocked(&self, key: &Key, probe: Probe) -> Result<bool> {
        let (core, bounds, _) = probe.prepare()?;
        let s = &self.shapes[key];
        Ok(s.bounds.touches(bounds)
            && s.core
                .distance(&core)
                .intersects(s.radius + probe.radius, false))
    }

    pub(crate) fn blockers(&self, probe: Probe) -> Result<Vec<Key>> {
        let (core, bounds, cells) = probe.prepare()?;
        let mut hits = Vec::new();
        let mut test = |key: &Key, s: &Bound| {
            if s.channels.get(probe.channel) == Response::Block
                && bounds.touches(s.bounds)
                && s.core
                    .distance(&core)
                    .intersects(s.radius + probe.radius, false)
            {
                hits.push(key.clone());
            }
        };
        // Small single-creature worlds already have keys in stable order.
        // A direct scan avoids rebuilding a cell union for each sweep prefix.
        if self.shapes.len() <= 8 {
            for (key, s) in &self.shapes {
                test(key, s);
            }
        } else {
            let candidates: BTreeSet<_> = cells
                .iter()
                .filter_map(|c| self.grid.get(c))
                .flatten()
                .collect();
            for key in candidates {
                test(key, &self.shapes[key]);
            }
        }
        Ok(hits)
    }
}

pub(crate) fn displaced(p: Probe, d: Point) -> Probe {
    Probe {
        a: add(p.a, d),
        b: add(p.b, d),
        ..p
    }
}
