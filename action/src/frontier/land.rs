//! The collision map and renderer both sample these integer lattice points.
use super::{Coord, M, Result, dist2};
use crate::wilds::{RADIUS, SIDE};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const MAX_SITES: usize = 48;
pub const MAX_PROPS: usize = 96;
pub const MAX_HILLS: usize = 16;
pub const BODY_CM: i32 = 38;
pub(super) const MIN_HEIGHT_CM: i32 = -55;
pub(super) const MAX_HEIGHT_CM: i32 = 3850;
pub const ARENA: i32 = 16;
pub type Cell = [i32; 2];

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Land {
    pub seed: u32,
    pub radius: i32,
    pub herd: u8,
    pub river_z: i32,
    pub half_width: u8,
    pub hills: Vec<Hill>,
    pub props: Vec<Prop>,
    pub sites: Vec<Site>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Hill {
    pub at: Cell,
    pub radius: u8,
    pub rise_cm: i32,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PropKind {
    Pine,
    Maple,
    Boulder,
    Lantern,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Prop {
    pub kind: PropKind,
    pub at: Cell,
}
impl Prop {
    pub fn radius_cm(self) -> i32 {
        match self.kind {
            PropKind::Pine => 37,
            PropKind::Maple => 49,
            PropKind::Boulder => 134,
            PropKind::Lantern => 24,
        }
    }
    pub fn clearance(self) -> i32 {
        ((self.radius_cm() + BODY_CM) * M + 99) / 100
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Timber,
    Stone,
    Berries,
    Forge,
    Hearth,
    Den,
    Beacon,
    Post,
}
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Site {
    pub id: String,
    pub kind: Kind,
    pub at: Cell,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Surface {
    pub height_cm: i32,
    pub shore_cm: i32,
    pub trail_cm: i32,
}
pub fn units(cell: Cell) -> Coord {
    cell.map(|n| n * M)
}
pub fn centre(at: Coord) -> Cell {
    at.map(|a| (a + M / 2).div_euclid(M))
}
pub fn named(s: &str) -> bool {
    (1..=24).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}
fn ease(a: i32, n: i32) -> i32 {
    let t = a.clamp(0, n) * 1024 / n;
    ((i64::from(t) * i64::from(t) * i64::from(3072 - 2 * t)) >> 20) as i32
}
fn wave(x: i32, half: i32) -> i32 {
    ease(half - (x.rem_euclid(2 * half) - half).abs(), half) * 2 - 1024
}
fn mix(a: i32, b: i32, t: i32) -> i32 {
    a + (b - a) * t / 1024
}

impl Land {
    pub fn check(&self) -> Result<()> {
        self.check_fields().map_err(|(code, _)| code)
    }

    pub(super) fn check_fields(&self) -> std::result::Result<(), (&'static str, String)> {
        for (valid, field) in [
            ((1..=RADIUS).contains(&self.radius), "radius"),
            ((1..=16).contains(&self.herd), "herd"),
            ((-262144..=262144).contains(&self.river_z), "river_z"),
            ((1..=18).contains(&self.half_width), "half_width"),
            (self.hills.len() <= MAX_HILLS, "hills"),
            (self.props.len() <= MAX_PROPS, "props"),
            (self.sites.len() <= MAX_SITES, "sites"),
        ] {
            if !valid {
                return Err(("land_limit", field.into()));
            }
        }
        for (i, h) in self.hills.iter().enumerate() {
            if !self.contains(h.at) {
                return Err(("invalid_hill", format!("hills/{i}/at")));
            }
            if !(2..=96).contains(&h.radius) {
                return Err(("invalid_hill", format!("hills/{i}/radius")));
            }
            if !(-1500..=2500).contains(&h.rise_cm) {
                return Err(("invalid_hill", format!("hills/{i}/rise_cm")));
            }
        }
        let mut ids = BTreeSet::new();
        for (i, s) in self.sites.iter().enumerate() {
            if !named(&s.id) || !ids.insert(&s.id) {
                return Err(("invalid_site", format!("sites/{i}/id")));
            }
            if !self.contains(s.at) {
                return Err(("invalid_site", format!("sites/{i}/at")));
            }
        }
        for k in [Kind::Forge, Kind::Hearth, Kind::Den, Kind::Beacon] {
            if self.sites.iter().filter(|s| s.kind == k).count() != 1 {
                return Err(("required_site", "sites".into()));
            }
        }
        let den = self.landmark(Kind::Den);
        if !den
            .into_iter()
            .all(|d| self.axis().contains(&(d - ARENA)) && self.axis().contains(&(d + ARENA)))
        {
            let i = self.sites.iter().position(|s| s.kind == Kind::Den).unwrap();
            return Err(("den_outside", format!("sites/{i}/at")));
        }
        for (i, p) in self.props.iter().enumerate() {
            if !self.contains(p.at) || span(p.at, den) < ARENA + 3 {
                return Err(("invalid_prop", format!("props/{i}/at")));
            }
        }
        for (i, s) in self.sites.iter().enumerate() {
            if (s.at != den && span(s.at, den) < ARENA + 3)
                || self.sites[..i].iter().any(|a| dist2(a.at, s.at) < 16)
            {
                return Err(("site_overlap", format!("sites/{i}/at")));
            }
            if let Some(j) = self.props.iter().position(|p| dist2(p.at, s.at) < 9) {
                return Err(("site_overlap", format!("props/{j}/at")));
            }
        }
        Ok(())
    }
    fn axis(&self) -> std::ops::RangeInclusive<i32> {
        (-self.radius * 64)..=((self.radius + 1) * 64 - 1)
    }
    pub fn contains(&self, at: Cell) -> bool {
        at.into_iter().all(|v| self.axis().contains(&v))
    }
    pub fn landmark(&self, kind: Kind) -> Cell {
        self.sites
            .iter()
            .find(|s| s.kind == kind)
            .expect("required landmark")
            .at
    }
    pub fn index(&self, id: &str) -> Option<usize> {
        self.sites.iter().position(|s| s.id == id)
    }
    pub fn surface(&self, at: Cell) -> Surface {
        let [x, z] = at;
        let w = self.seed as i32 & 255;
        let bend = (wave(x + 39, 69) * 320 + wave(x + 82, 31) * 141) / 1024;
        let channel = ((z - self.river_z) * 100 - bend + 9600).rem_euclid(19200) - 9600;
        let bank = channel.abs() - i32::from(self.half_width) * 100 - wave(x + w, 57) * 103 / 1024;
        let path = (channel - 1260 - wave(x - 3, 25) / 12).abs();
        let roll = wave(x + z + w, 35) * 42 + wave(z - x, 21) * 19 + wave(x + 2 * z, 9) * 7;
        let ridge = 1250
            + wave(x + w, 72) * 620 / 1024
            + wave(z + 2 * w, 38) * 423 / 1024
            + wave(z - x, 24) * 263 / 1024;
        let mut y = mix(-39, 108 + roll / 1024, ease(bank + 165, 360))
            + ridge * ease(channel.abs() - 1340, 5100) / 1024;
        for h in &self.hills {
            let r = i32::from(h.radius);
            if span(at, h.at) < r {
                let d = dist2(at, h.at) as i32;
                y += h.rise_cm * ease(r * r - d, r * r) / 1024;
            }
        }
        let d = span(at, self.landmark(Kind::Den));
        Surface {
            height_cm: mix(
                105,
                y.clamp(MIN_HEIGHT_CM, MAX_HEIGHT_CM),
                ease(d - ARENA, 9),
            ),
            shore_cm: mix(3000, bank, ease(d - ARENA, 7)),
            trail_cm: path,
        }
    }
    pub fn elevation(&self, [x, z]: Coord) -> i32 {
        let (i, j) = (x.div_euclid(M), z.div_euclid(M));
        let (u, v) = (x.rem_euclid(M), z.rem_euclid(M));
        let h = |a, b| self.surface([i + a, j + b]).height_cm;
        if u + v <= M {
            (h(0, 0) * (M - u - v) + h(1, 0) * u + h(0, 1) * v) / M
        } else {
            (h(1, 1) * (u + v - M) + h(0, 1) * (M - u) + h(1, 0) * (M - v)) / M
        }
    }
    pub fn obstacle(&self, at: Coord) -> Option<usize> {
        self.props.iter().position(|p| {
            let d = p.clearance();
            let q = units(p.at);
            span(at, q) < d && dist2(q, at) < i64::from(d) * i64::from(d)
        })
    }
    pub fn clamp(&self, at: Coord) -> Coord {
        at.map(|x| x.clamp(-self.radius * SIDE, (self.radius + 1) * SIDE - 1))
    }
}
fn span(a: Coord, b: Coord) -> i32 {
    a[0].abs_diff(b[0])
        .max(a[1].abs_diff(b[1]))
        .min(i32::MAX as u32) as i32
}
