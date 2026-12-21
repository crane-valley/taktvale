mod flora;
mod ruins;
mod survey;
use crate::{
    gpu::pages::{MAX_BYTES, Page},
    math::*,
    mesh::*,
};
use anyhow::{Result, ensure};
use std::{collections::BTreeMap, sync::Arc};
pub(super) use survey::Survey;
use taktvale_action::wilds::{Coord, region};

const STEP: i32 = 32;
const PATCH: i32 = 16;
const MEMORY: usize = 112 * 1024 * 1024;
const M: i32 = 4096;
const BANK: f32 = 0.;
#[derive(Clone, Copy)]
pub(crate) struct Chart<'a> {
    pub(crate) land: Option<&'a taktvale_action::frontier::Land>,
    origin: Coord,
    seed: u32,
}
#[derive(Clone, Copy)]
struct Site {
    y: f32,
    trail: f32,
    bank: f32,
}
fn fade(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn dye(a: u32, b: u32, u: f32) -> V {
    V::rgb(a).blend(V::rgb(b), u.clamp(0., 1.))
}

impl<'a> Chart<'a> {
    pub(crate) fn expedition(start: Coord, land: &'a taktvale_action::frontier::Land) -> Self {
        Self {
            land: Some(land),
            ..Self::new(start, land.seed)
        }
    }
    pub(crate) fn cell(self, at: Coord) -> V {
        self.feet(taktvale_action::frontier::units(at))
    }
    fn reserved(self, x: f32, z: f32, margin: f32) -> bool {
        let Some(land) = self.land else {
            return false;
        };
        let [i, j] = self.origin;
        let close = |q: Coord| {
            ((q[0] - i) as f32 - x)
                .abs()
                .max(((q[1] - j) as f32 - z).abs())
        };
        close(land.landmark(taktvale_action::frontier::Kind::Den)) <= 17.5 + margin
            || land.sites.iter().any(|s| {
                use taktvale_action::frontier::Kind;
                if close(s.at) < 1.2 + margin {
                    return true;
                }
                let (w, d) = match s.kind {
                    Kind::Forge => (2.3, 2.15),
                    Kind::Hearth => (2.9, 3.27),
                    _ => return false,
                };
                ((s.at[0] - i) as f32 - x).abs() < w + margin
                    && ((s.at[1] - j) as f32 - d - z).abs() < 1.83 + margin
            })
            || land.props.iter().any(|p| close(p.at) < 0.86 + margin)
    }
    pub(super) fn new(origin: Coord, seed: u32) -> Self {
        Self {
            land: None,
            origin: region(origin).map(|v| v * 64),
            seed,
        }
    }
    pub(crate) fn feet(self, at: Coord) -> V {
        let [x, z] = std::array::from_fn(|i| {
            (i64::from(at[i]) - i64::from(self.origin[i]) * i64::from(M)) as f32 / M as f32
        });
        V(x, self.ground(x, z), z)
    }
    fn site(self, x: i32, z: i32) -> Site {
        if let Some(land) = self.land {
            let s = land.surface([x + self.origin[0], z + self.origin[1]]);
            return Site {
                y: s.height_cm as f32 / 100.,
                trail: s.trail_cm as f32 / 100.,
                bank: s.shore_cm as f32 / 100.,
            };
        }
        let a = f64::from(x + self.origin[0]);
        let b = f64::from(z + self.origin[1]);
        let bend = 3.5 * (a * 0.043).sin() + 2.2 * (a * 0.097 + 0.8).sin();
        let channel = (b - 1.5 - bend + 96.).rem_euclid(192.) - 96.;
        let width = 5.8 + 1.3 * (a * 0.122).cos() + 1.5 * (a * 0.069 - 0.41).sin();
        let shore = (channel.abs() - width) as f32;
        let trail = (channel - 12. - (a * 0.158 - 0.4).sin()).abs() as f32;
        let across = (channel.abs() as f32 - 11.).max(0.);
        let wave = (0.45 * (a * 0.132 + b * 0.076).sin()
            + 0.37 * (b * 0.224 - a * 0.041).sin()
            + 0.083 * (b * 0.688 + a * 0.515).cos()
            + 0.043 * (a * 0.371 - b * 0.89).sin()) as f32;
        let ridges = (0.51
            + 0.28 * (a * 0.067 - b * 0.031).cos()
            + 0.26 * (b * 0.111 + a * 0.042).cos()
            + 0.075 * (b * 0.175 - a * 0.32).cos()) as f32;
        let edge = fade((shore + 1.8) / 4.);
        let path = 1. - fade((trail - 0.68) / 1.4);
        let rise = fade(across / 44.) * (4.8 + 16.8 * ridges);
        let y = -0.32 + edge * (0.98 + 0.53 * wave) + rise - 0.07 * path;
        Site {
            y,
            trail,
            bank: shore,
        }
    }
    pub(crate) fn ground(self, x: f32, z: f32) -> f32 {
        let (i, j) = (x.floor() as i32, z.floor() as i32);
        let (u, v) = (x - i as f32, z - j as f32);
        let h = |a, b| self.site(i + a, j + b).y;
        if u + v <= 1. {
            h(0, 0) * (1. - u - v) + h(1, 0) * u + h(0, 1) * v
        } else {
            h(1, 1) * (u + v - 1.) + h(0, 1) * (1. - u) + h(1, 0) * (1. - v)
        }
    }
    fn hash(self, x: i32, z: i32) -> u32 {
        let a = (x + self.origin[0]) as u32;
        let b = (z + self.origin[1]) as u32;
        let mut key = a.wrapping_mul(0xb5297a4d) ^ b.wrapping_mul(0x68e31da4) ^ self.seed;
        key = (key ^ (key >> 15)).wrapping_mul(0x1b56c4e9);
        key ^ (key >> 17)
    }
    fn ground_page(self, key: Coord) -> Mesh {
        let [left, top] = key.map(|v| v * STEP);
        let mut m = Mesh::default();
        let mut grid = Vec::with_capacity(35 * 35);
        for z in top - 1..=top + STEP + 1 {
            for x in left - 1..=left + STEP + 1 {
                grid.push(self.site(x, z));
            }
        }
        if crate::cover::get().enabled() {
            let mut bed = crate::cover::Bed::new(self.origin, [left, top]);
            for z in 0..STEP {
                for x in 0..STEP {
                    let i = ((z + 1) * 35 + x + 1) as usize;
                    let corners = [grid[i], grid[i + 1], grid[i + 35], grid[i + 36]];
                    let shore = corners.iter().map(|p| p.bank).sum::<f32>() * 0.25;
                    let path = corners
                        .iter()
                        .map(|p| p.trail)
                        .fold(f32::INFINITY, f32::min);
                    let blocked =
                        self.reserved((left + x) as f32 + 0.5, (top + z) as f32 + 0.5, 0.71);
                    let access = if blocked {
                        0.
                    } else {
                        fade((path - 0.56) / 1.16) * fade((shore + 0.24) / 0.84)
                    };
                    bed.soil[(z * STEP + x) as usize] = [
                        (access * 255.).round() as u8,
                        ((1. - fade(shore / 7.5)) * 255.).round() as u8,
                    ];
                }
            }
            m.bed = Some(bed);
        }
        let mut vertices = Vec::with_capacity(33 * 33);
        for z in 0..=STEP {
            for x in 0..=STEP {
                let i = ((z + 1) * 35 + x + 1) as usize;
                let s = grid[i];
                let p = V((x + left) as f32, s.y, (z + top) as f32);
                let n = V(
                    grid[i - 1].y - grid[i + 1].y,
                    2.,
                    grid[i - 35].y - grid[i + 35].y,
                )
                .unit();
                let mut moss = dye(0x65774b, 0xbfc86c, s.y * 0.28 + 0.36);
                moss = moss.blend(V::rgb(0x3b7353), fade((s.y - 2.) / 8.));
                let gravel = dye(0xb88b5e, 0xebce91, (s.bank + 0.5) * 0.66);
                let c = moss
                    .blend(gravel, 1. - fade((s.trail - 0.5) / 1.12))
                    .blend(
                        dye(0x648f78, 0xe1cc9d, (s.bank + 0.76) * 0.72),
                        1. - fade((s.bank - 0.35) / 2.2),
                    )
                    .blend(V::rgb(0x516365), fade((0.92 - n.1) * 4.4));
                vertices.push((p, n, c));
            }
        }
        for z in 0..STEP {
            for x in 0..STEP {
                let i = (z * 33 + x) as usize;
                for j in [i, i + 33, i + 1, i + 1, i + 33, i + 34] {
                    let (p, n, c) = vertices[j];
                    m.vertex(p, n, c, TURF);
                }
            }
        }
        if vertices.iter().any(|(v, _, _)| v.1 < BANK) {
            let a = V(left as f32, BANK, top as f32);
            m.quad(
                [a, a + Z * 32., a + (Z + X) * 32., a + X * 32.],
                Y,
                0x308987,
                WATER,
            );
        }
        flora::grove(&mut m, self, left, top);
        if let Some(land) = self.land {
            use taktvale_action::frontier::PropKind;
            for p in &land.props {
                let x = p.at[0] - self.origin[0];
                let z = p.at[1] - self.origin[1];
                if !(left..left + STEP).contains(&x) || !(top..top + STEP).contains(&z) {
                    continue;
                }
                let base = self.cell(p.at);
                let mut rng = Noise::seed(self.hash(x, z));
                match p.kind {
                    PropKind::Pine => flora::pine(&mut m, base, 10.6, &mut rng),
                    PropKind::Maple => flora::aspen(&mut m, base, 8.2, &mut rng),
                    PropKind::Lantern => ruins::marker(&mut m, base, 3.46),
                    PropKind::Boulder => {
                        if let Some(asset) = crate::cover::boulder::get() {
                            asset.place(&mut m, base);
                            continue;
                        }
                        m.stone(base, V(1.42, 1.8, 1.26), 8, 0x706362, 14.);
                        m.stone(base + Y * 0.97, V(1.16, 0.87, 1.16), 7, 0x849249, 14.);
                        m.stone(
                            base - X * 0.46 + Z * 0.77,
                            V(0.74, 0.88, 0.73),
                            6,
                            0x615752,
                            14.,
                        );
                    }
                }
            }
        } else {
            ruins::build(&mut m, self, left, top);
        }
        m
    }
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Key {
    flora: bool,
    at: Coord,
}
impl Key {
    fn page(self, chart: Chart, lean: bool) -> Result<Arc<Page>> {
        if self.flora {
            Page::new(flora::field(chart, self.at, lean))
        } else {
            Page::new(chart.ground_page(self.at))
        }
    }
}
fn ring(key: Coord, radius: i32, flora: bool) -> impl Iterator<Item = Key> {
    let [x, z] = key;
    (-radius..=radius).flat_map(move |a| {
        (-radius..=radius).map(move |b| Key {
            at: [x + a, z + b],
            flora,
        })
    })
}

pub(crate) struct Trail<'a> {
    chart: Chart<'a>,
    centre: Option<Coord>,
    lean: bool,
    pool: BTreeMap<Key, Arc<Page>>,
    shown: Vec<Arc<Page>>,
    next: Vec<Key>,
    bytes: usize,
    urgent: usize,
    ready: usize,
    trimmed: usize,
    peak: usize,
}
impl<'a> Trail<'a> {
    pub(crate) fn new(chart: Chart<'a>, lean: bool) -> Self {
        Self {
            chart,
            centre: None,
            lean,
            pool: BTreeMap::new(),
            shown: vec![],
            next: vec![],
            bytes: 0,
            urgent: 0,
            ready: 0,
            trimmed: 0,
            peak: 0,
        }
    }
    fn move_to(&mut self, key: Coord) -> Result<()> {
        self.centre = Some(key);
        let base = key.map(|n| n.div_euclid(2));
        let close = if self.lean { 1 } else { 2 };
        let distant = if self.lean { 2 } else { 3 };
        self.shown.clear();
        self.next.clear();
        let near = |k: &Key| {
            let (p, n) = if k.flora {
                (key, close + 1)
            } else {
                (base, distant + 1)
            };
            k.at[0].abs_diff(p[0]) <= n as u32 && k.at[1].abs_diff(p[1]) <= n as u32
        };
        self.pool.retain(|k, _| near(k));
        let mut detail = ring(key, close, true).collect::<Vec<_>>();
        detail.sort_by_key(|p| (p.at[0] - key[0]).pow(2) + (p.at[1] - key[1]).pow(2));
        let mut total = 0;
        for k in ring(base, distant, false).chain(detail) {
            let page = match self.pool.entry(k) {
                std::collections::btree_map::Entry::Occupied(v) => v.into_mut(),
                std::collections::btree_map::Entry::Vacant(v) => {
                    self.urgent += 1;
                    v.insert(k.page(self.chart, self.lean)?)
                }
            };
            if total + page.bytes() > MAX_BYTES - crate::forest::BUDGET - crate::cover::BUDGET {
                ensure!(k.flora, "Ground exceeds resident budget");
                self.trimmed += 1;
                continue;
            }
            total += page.bytes();
            self.shown.push(page.clone());
        }
        self.bytes = self.shown.iter().map(|p| p.cpu_bytes()).sum();
        ensure!(self.bytes <= MEMORY, "Terrain exceeds CPU budget");
        let active = self
            .shown
            .iter()
            .map(Arc::as_ptr)
            .collect::<std::collections::BTreeSet<_>>();
        self.pool.retain(|_, p| {
            if active.contains(&Arc::as_ptr(p)) {
                return true;
            }
            if self.bytes + p.cpu_bytes() > MEMORY {
                return false;
            }
            self.bytes += p.cpu_bytes();
            true
        });
        for k in ring(base, distant + 1, false).chain(ring(key, close + 1, true)) {
            if self
                .pool
                .get(&k)
                .is_none_or(|v| !active.contains(&Arc::as_ptr(v)))
            {
                self.next.push(k);
            }
        }
        self.peak = self.peak.max(self.bytes);
        Ok(())
    }
    pub(crate) fn place(&mut self, feet: V, mesh: &mut Mesh) -> Result<()> {
        let key = [feet.0, feet.2].map(|x| (x / PATCH as f32).floor() as i32);
        if self.centre != Some(key) {
            self.move_to(key)?;
        }
        let distance = |k: &Key| {
            let (w, r) = match (k.flora, self.lean) {
                (true, true) => (PATCH, 1),
                (true, false) => (PATCH, 2),
                (false, true) => (STEP, 2),
                _ => (STEP, 3),
            };
            let mut gap = 0f32;
            for (c, v) in k.at.into_iter().zip([feet.0, feet.2]) {
                let lo = ((c - r) * w) as f32;
                let hi = ((c + r + 1) * w) as f32;
                gap = gap.max((v - hi).max(lo - v));
            }
            gap
        };
        self.next
            .sort_unstable_by(|a, b| distance(a).total_cmp(&distance(b)).then(a.cmp(b)));
        if let Some(k) = self
            .next
            .iter()
            .copied()
            .find(|k| distance(k) <= 8. && !self.pool.contains_key(k))
        {
            let p = k.page(self.chart, self.lean)?;
            if self.bytes + p.cpu_bytes() <= MEMORY {
                self.bytes += p.cpu_bytes();
                self.peak = self.peak.max(self.bytes);
                self.pool.insert(k, p);
                self.ready += 1;
            }
        }
        for k in self.next.iter().take_while(|k| distance(k) <= 6.) {
            if let Some(p) = self.pool.get(k) {
                mesh.ahead.push(p.clone());
            }
        }
        for p in &self.shown {
            mesh.pages.push(p.clone());
            mesh.lights.extend_from_slice(&p.lamps);
        }
        mesh.lights
            .sort_by(|a, b| (a.at - feet).length().total_cmp(&(b.at - feet).length()));
        Ok(())
    }
    pub(crate) fn stats(&self) -> serde_json::Value {
        serde_json::json!({"cpu_bytes":self.bytes,"peak_cpu_bytes":self.peak,"urgent":self.urgent,
            "prefetched":self.ready,"trimmed":self.trimmed,"resident":self.pool.len()})
    }
}
pub(crate) fn horizon() -> Mesh {
    let mut m = Mesh {
        pond: Some(BANK),
        ..Mesh::default()
    };
    crate::landscape::mountains(&mut m, V::default());
    for v in m.data.as_chunks_mut::<40>().0 {
        for (offset, scale) in [(0, 1.38), (4, 1.28), (8, 1.38)] {
            let p = f32::from_ne_bytes(v[offset..offset + 4].try_into().unwrap());
            v[offset..offset + 4].copy_from_slice(&(p * scale).to_ne_bytes());
        }
        v[36..].copy_from_slice(&27.0f32.to_ne_bytes());
    }
    let mut backdrop = Mesh::default();
    backdrop.sky();
    backdrop.data.append(&mut m.data);
    backdrop.pond = m.pond;
    backdrop.forest = true;
    backdrop
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neighbouring_origins_share_the_surface_and_home_coordinate() {
        let a = Chart::new([-1, 0], 723);
        let b = Chart::new([0, -1], 723);
        for z in -18..18 {
            for x in -18..18 {
                let p = [x * M + 3072, z * M + 129];
                let l = a.feet(p);
                let r = b.feet(p);
                assert_eq!(l, r + X * 64. - Z * 64.);
                assert_eq!(a.hash(x + 64, z), b.hash(x, z + 64));
            }
        }
    }
    #[test]
    fn reserving_one_site_cannot_move_other_trees_or_the_flower_patch() {
        use taktvale_action::frontier::{Mission, Prop, PropKind};
        let mission = Mission::read(taktvale_action::frontier::SAMPLE.as_bytes()).unwrap();
        let mut other = mission.land.clone();
        other.props.push(Prop {
            at: [7, 27],
            kind: PropKind::Maple,
        });
        let a = Chart::expedition([0, 0], &mission.land);
        let b = Chart::expedition([0, 0], &other);
        let collect = |c: Chart| {
            let mut all = c.ground_page([0, 0]).plants;
            all.extend(flora::field(c, [0, 1], false).plants);
            all.retain(|p| (p.at.0 - 7.).abs().max((p.at.2 - 27.).abs()) > 4.3);
            all
        };
        let first = collect(a);
        assert!(first.len() > 150);
        assert_eq!(first, collect(b));
        assert!(a.reserved(44., 12., 0.));
        assert!(a.reserved(29., 10., 0.));
    }

    #[test]
    fn cached_tiles_match_cold_entries_and_only_edge_pages_change() -> Result<()> {
        let c = Chart::new([0; 2], 51276);
        let mut trail = Trail::new(c, false);
        let mut first = Mesh::default();
        let point = V(-0.125, 0.53, 15.);
        trail.place(point, &mut first)?;
        assert_eq!(first.pages.len(), 74);
        assert_eq!(trail.urgent, 74);
        for _ in 0..14 {
            trail.place(point, &mut Mesh::default())?;
        }
        let mut next = Mesh::default();
        trail.place(point + X * 0.25, &mut next)?;
        assert_eq!(trail.urgent, 74);
        assert_eq!(
            first
                .pages
                .iter()
                .filter(|p| next.pages.iter().any(|a| Arc::ptr_eq(a, p)))
                .count(),
            62
        );
        assert_eq!(trail.trimmed, 0);
        assert!(trail.bytes <= MEMORY);
        let mut cold = Mesh::default();
        Trail::new(c, false).place(point + X * 0.25, &mut cold)?;
        assert_eq!(cold.pages.len(), next.pages.len());
        for (l, r) in cold.pages.iter().zip(&next.pages) {
            assert_eq!(l.bytes(), r.bytes());
            assert_eq!(l.cpu_bytes(), r.cpu_bytes());
            assert_eq!(l.plants, r.plants);
            assert_eq!(l.lamps.len(), r.lamps.len());
        }
        Ok(())
    }
}
