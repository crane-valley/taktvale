mod flora;
mod stream;

use crate::client::{
    gpu::{Land, Page, Plant},
    math::*,
    mesh::*,
};
use std::f32::consts::PI;
pub use stream::Trail;
use taktvale_expedition::frontier::{Kind, Land as Map, PropKind, units};
use taktvale_expedition::wilds::{Coord, region};
use taktvale_player::horizon;
use taktvale_view::basin::{fade, hash, interpolate};

const UNIT: f32 = 4096.;
const STEP: i32 = 32;
const PATCH: i32 = 16;
const SIDE: i32 = 64;
const WATER_LEVEL: f32 = 0.;

pub struct Chart {
    land: Map,
    origin: Coord,
}

struct Site {
    y: f32,
    trail: f32,
    bank: f32,
}

fn dye(a: u32, b: u32, t: f32) -> V {
    V::rgb(a).blend(V::rgb(b), t.clamp(0., 1.))
}

fn page(m: Mesh, plants: Vec<Vec<Plant>>, [left, top]: Coord, side: i32, tall: f32) -> Page {
    let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
    let data = m.data.as_chunks::<40>().0;
    let heights = data
        .iter()
        .map(|v| f32::from_ne_bytes([v[4], v[5], v[6], v[7]]));
    let rooted = plants.iter().flatten().map(|p| p.at.1);
    for y in heights.chain(rooted) {
        (low, high) = (low.min(y), high.max(y))
    }
    if low > high {
        (low, high) = (0., 0.)
    }
    let half = side as f32 * 0.5;
    let up = (high + tall - low) * 0.5;
    let wide = half + tall * 0.3 + 0.5;
    Page {
        centre: V(left as f32 + half, low + up, top as f32 + half),
        radius: V(wide, up, wide).length(),
        data: m.data,
        plants,
        lamps: m.lights,
    }
}

impl Chart {
    pub fn new(start: Coord, land: Map) -> Self {
        Self {
            land,
            origin: region(start).map(|v| v * SIDE),
        }
    }

    pub fn land(lean: bool) -> Land {
        let mut mesh = Mesh::default();
        mesh.sky();
        horizon(&mut mesh, lean);
        Land {
            mesh,
            models: flora::models(lean),
            rigs: vec![include_bytes!("../../art/bellback.tvr")],
            ..Land::default()
        }
    }

    pub fn cell(&self, at: Coord) -> V {
        self.feet(units(at))
    }

    pub fn feet(&self, at: Coord) -> V {
        let [x, z] = std::array::from_fn(|i| {
            (i64::from(at[i]) - i64::from(self.origin[i]) * UNIT as i64) as f32 / UNIT
        });
        self.on(V(x, 0., z))
    }

    pub fn on(&self, p: V) -> V {
        V(p.0, self.ground(p.0, p.2), p.2)
    }

    pub fn ground(&self, x: f32, z: f32) -> f32 {
        interpolate(x, z, |i, j| self.site(i, j).y)
    }

    fn site(&self, x: i32, z: i32) -> Site {
        let s = self.land.surface([x + self.origin[0], z + self.origin[1]]);
        Site {
            y: s.height_cm as f32 / 100.,
            trail: s.trail_cm as f32 / 100.,
            bank: s.shore_cm as f32 / 100.,
        }
    }

    fn hash(&self, x: i32, z: i32) -> u32 {
        hash(x + self.origin[0], z + self.origin[1], self.land.seed)
    }

    fn reserved(&self, x: f32, z: f32, margin: f32) -> bool {
        let away = |at: Coord| [0, 1].map(|i| (at[i] - self.origin[i]) as f32 - [x, z][i]);
        let close = |at| {
            let [dx, dz] = away(at);
            dx.abs().max(dz.abs())
        };
        let taken = |kind, at: Coord| {
            if close(at) < 1.2 + margin {
                return true;
            }
            let (wide, back) = match kind {
                Kind::Forge => (2.3, 2.15),
                Kind::Hearth => (2.9, 3.27),
                _ => return false,
            };
            let [dx, dz] = away(at);
            dx.abs() < wide + margin && (dz - back).abs() < 1.83 + margin
        };
        close(self.land.landmark(Kind::Den)) <= 17.5 + margin
            || self.land.sites.iter().any(|s| taken(s.kind, s.at))
            || self.land.props.iter().any(|p| close(p.at) < 0.86 + margin)
    }

    fn surface(&self, m: &mut Mesh, [left, top]: Coord) {
        const ROW: usize = STEP as usize + 3;
        let mut grid = Vec::with_capacity(ROW * ROW);
        for z in top - 1..=top + STEP + 1 {
            for x in left - 1..=left + STEP + 1 {
                grid.push(self.site(x, z));
            }
        }
        let corner = |x: i32, z: i32| {
            let i = (z + 1) as usize * ROW + (x + 1) as usize;
            let s = &grid[i];
            let slope = V(
                grid[i - 1].y - grid[i + 1].y,
                2.,
                grid[i - ROW].y - grid[i + ROW].y,
            );
            let n = slope.unit();
            let moss = dye(0x54703a, 0x98ab4d, s.y * 0.28 + 0.36)
                .blend(V::rgb(0x3b7353), fade((s.y - 2.) / 8.));
            let gravel = dye(0x9c7149, 0xd6b077, (s.bank + 0.5) * 0.66);
            let sand = dye(0x5a7f69, 0xc9ae7c, (s.bank + 0.76) * 0.72);
            let colour = moss
                .blend(gravel, 1. - fade((s.trail - 0.5) / 1.12))
                .blend(sand, 1. - fade((s.bank - 0.35) / 2.2))
                .blend(V::rgb(0x516365), fade((0.92 - n.1) * 4.4));
            (V((left + x) as f32, s.y, (top + z) as f32), n, colour)
        };
        let mut wet = false;
        for z in 0..STEP {
            for x in 0..STEP {
                let [a, b, c, d] =
                    [[0, 0], [0, 1], [1, 0], [1, 1]].map(|[i, j]| corner(x + i, z + j));
                for (p, n, colour) in [a, b, c, c, b, d] {
                    wet |= p.1 < WATER_LEVEL;
                    m.vertex(p, n, colour, TURF);
                }
            }
        }
        if wet {
            let a = V(left as f32, WATER_LEVEL, top as f32);
            let side = STEP as f32;
            let corners = [a, a + Z * side, a + (Z + X) * side, a + X * side];
            m.quad(corners, Y, 0x308987, WATER);
        }
    }

    fn ground_page(&self, key: Coord) -> Page {
        let at = key.map(|v| v * STEP);
        let mut m = Mesh::default();
        self.surface(&mut m, at);
        let mut plants = vec![vec![]; flora::KINDS];
        flora::grove(&mut m, &mut plants, self, at);
        for prop in &self.land.props {
            let cell = [0, 1].map(|i| prop.at[i] - self.origin[i]);
            if (0..2).any(|i| !(at[i]..at[i] + STEP).contains(&cell[i])) {
                continue;
            }
            let foot = self.cell(prop.at);
            let mut rng = Noise::seed(self.hash(cell[0], cell[1]));
            match prop.kind {
                PropKind::Pine => flora::pine(&mut plants, foot, 10.6, &mut rng),
                PropKind::Maple => flora::maple(&mut plants, foot, 8.2, &mut rng),
                PropKind::Lantern => signpost(&mut m, foot, 3.46),
                PropKind::Boulder => boulder(&mut m, foot),
            }
        }
        page(m, plants, at, STEP, 12.)
    }
}

fn boulder(m: &mut Mesh, p: V) {
    m.stone(p, V(1.42, 1.8, 1.26), 8, 0x706362, STONE);
    m.stone(p + Y * 0.97, V(1.16, 0.87, 1.16), 7, 0x849249, STONE);
    m.stone(
        p - X * 0.46 + Z * 0.77,
        V(0.74, 0.88, 0.73),
        6,
        0x615752,
        STONE,
    );
}

fn signpost(m: &mut Mesh, p: V, h: f32) {
    const WAX: u32 = 0xdd9f48;
    m.taper(p - Y * 0.26, p + Y * 0.59, [0.47, 0.29], 7, 0x9f8d76, STONE);
    m.taper(p + Y * 0.47, p + Y * h, [0.125, 0.077], 8, 0x6a4128, WOOD);
    let arm = p + Y * (h - 0.22);
    m.rod(arm - Z * 0.35, arm + Z * 0.68, 0.075, 0x5b3022, WOOD);
    for y in [0.48, 0.61, h - 0.51, h - 0.35, h - 0.11] {
        m.taper(p + Y * y, p + Y * (y + 0.064), [0.14; 2], 8, WAX, GOLD);
    }
    let hook = arm + Z * 0.53;
    m.rod(hook - Y * 0.02, hook - Y * 0.46, 0.017, 0xbb7c3c, GOLD);
    lantern(m, hook - Y * 0.56, 0.62);
    m.taper(p + Y * h, p + Y * (h + 0.45), [0.16, 0.], 7, 0xf8b447, GOLD);
    let top = p + Y * (h - 0.29) - Z * 0.25;
    for i in 0..8 {
        let edge = |n: i32, s: f32| {
            let t = n as f32 * 0.125;
            let hang = V(0., -1.43 * t - s * 0.21, s * 0.41);
            top + X * (t * 0.58 + (t * 6.8).sin() * 0.11) + hang
        };
        let tint = V::rgb(if i == 1 || i == 6 { 0xffd36e } else { 0xb73e31 });
        for (n, s) in [
            (i, -0.5),
            (i, 0.5),
            (i + 1, 0.5),
            (i, -0.5),
            (i + 1, 0.5),
            (i + 1, -0.5),
        ] {
            m.vertex(edge(n, s), X, tint, BANNER + n as f32 / 16.);
        }
    }
}

pub const BANNER: f32 = 32.;

pub fn lantern(m: &mut Mesh, at: V, size: f32) {
    const BRASS: u32 = 0xd58b3e;
    let up = Y * size;
    m.taper(
        at - up * 0.48,
        at + up * 0.33,
        [0.245 * size, 0.3 * size],
        8,
        0xffcb6c,
        GLOW,
    );
    for t in [-0.45, 0.32] {
        m.taper(
            at + up * t,
            at + up * (t + 0.09),
            [0.32 * size; 2],
            8,
            BRASS,
            GOLD,
        );
    }
    for i in 0..4 {
        let d = Z.offset(i as f32 * PI * 0.5) * size;
        let [top, foot] = [at + up * 0.35 + d * 0.299, at - up * 0.47 + d * 0.25];
        m.taper(top, foot, [0.028 * size; 2], 4, 0x4b3533, WOOD);
    }
    m.taper(
        at + up * 0.37,
        at + up * 0.79,
        [0.49 * size, 0.028],
        8,
        0x1d5a5c,
        GOLD,
    );
    m.firelight(at, 5.3 * size, 0xffac58, 1.92, 0.15);
}
