use super::{Budget, District, TRAIL_GROUND, TRAIL_WATER, WATER_LEVEL};
use anyhow::Result;
use taktvale_action::frontier::{Cell, Land, Surface};
use taktvale_bellback::{
    math::{V, Y},
    mesh::Mesh,
};

const HORIZON: [i32; 7] = [0, 5, 12, 22, 38, 66, 111];

#[derive(Clone, Copy)]
struct Point {
    height: f32,
    colour: V,
}

pub(super) struct Ground<'a> {
    pub land: &'a Land,
    pub district: &'a District,
    grid: Vec<Point>,
    width: usize,
}

impl<'a> Ground<'a> {
    pub fn new(land: &'a Land, district: &'a District) -> Self {
        let [x, z] = district.lo;
        let [east, south] = district.hi;
        let width = (east - x + 1) as usize;
        let mut result = Self {
            land,
            district,
            grid: Vec::with_capacity(width * (south - z + 1) as usize),
            width,
        };
        for j in z..=south {
            for i in x..=east {
                let point = result.sample([i, j]);
                result.grid.push(point);
            }
        }
        result
    }

    fn sample(&self, at: Cell) -> Point {
        let s = self.land.surface(at);
        let p = self.district.local(at);
        let r = p.0.abs().max(p.2.abs());
        let depression = 0.015 * (16. - r).clamp(0., 1.);
        let height = s.height_cm as f32 * 0.01 + WATER_LEVEL - depression;
        let grain = lattice(at, self.land.seed);
        let curl = terrain_noise(at, 7, self.land.seed ^ 0xa248);
        let folds = terrain_noise(at, 17, self.land.seed ^ 0xfb51);
        let bank = s.shore_cm as f32;
        let damp = smooth(-44., 137., bank);
        let slick = V::rgb(0x2a423b).blend(V::rgb(0x515342), curl);
        let shingle = V::rgb(0x564c38).blend(V::rgb(0x77745b), 0.54 * grain + 0.30 * curl);
        let wet_edge = slick.blend(shingle, smooth(-70., 62., bank));
        let greens = V::rgb(0x384c2d).blend(V::rgb(0x697742), 0.28 * grain + 0.54 * curl);
        let warm = V::rgb(0x654a2b).blend(V::rgb(0x8a7649), folds);
        let meadow = greens.blend(warm, smooth(0.47, 0.90, folds) * 0.55);
        let stone = s.height_cm > 1050 && curl > 0.65;
        let rock = V::rgb(0x424946).blend(V::rgb(0x6b6654), 0.45 * grain + 0.55 * folds);
        let trail = 1. - smooth(46., 148. + 48. * curl, s.trail_cm as f32);
        let earth = V::rgb(0x68533e).blend(V::rgb(0x8a7554), 0.66 * grain + 0.34 * folds);
        let inland = meadow.blend(rock, if stone { 0.72 } else { 0.09 });
        let path = trail * smooth(50., 138., bank) * (0.73 + 0.22 * curl);
        let colour = wet_edge.blend(inland, damp).blend(earth, path);
        Point { height, colour }
    }

    fn point(&self, at: Cell) -> Point {
        if self.district.contains(at) {
            let row = (at[1] - self.district.lo[1]) as usize;
            self.grid[row * self.width + (at[0] - self.district.lo[0]) as usize]
        } else {
            self.sample(at)
        }
    }

    fn vertex(&self, at: Cell, point: Point) -> V {
        self.district.local(at) + Y * point.height
    }

    fn normal(&self, at: Cell) -> V {
        let [x, z] = at;
        let dx = self.point([x - 1, z]).height - self.point([x + 1, z]).height;
        let dz = self.point([x, z - 1]).height - self.point([x, z + 1]).height;
        V(dx, 2., dz).unit()
    }

    pub fn height(&self, x: f32, z: f32) -> f32 {
        let u = x.floor();
        let v = z.floor();
        let i = u as i32 + self.district.den[0];
        let j = v as i32 + self.district.den[1];
        let a = x - u;
        let b = z - v;
        let h = |x, z| self.point([i + x, j + z]).height;
        if a + b <= 1. {
            h(0, 0) * (1. - a - b) + h(1, 0) * a + h(0, 1) * b
        } else {
            h(1, 1) * (a + b - 1.) + h(0, 1) * (1. - a) + h(1, 0) * (1. - b)
        }
    }

    pub fn surface(&self, p: V) -> Surface {
        self.land.surface([
            self.district.den[0] + p.0.round() as i32,
            self.district.den[1] + p.2.round() as i32,
        ])
    }

    pub fn slope(&self, p: V, scale: f32) -> f32 {
        let dx = self.height(p.0 + scale, p.2) - self.height(p.0 - scale, p.2);
        let dz = self.height(p.0, p.2 + scale) - self.height(p.0, p.2 - scale);
        dx.hypot(dz) / (2. * scale)
    }

    pub fn draw(&self, m: &mut Mesh, budget: &Budget) -> Result<()> {
        let [x0, z0] = self.district.lo;
        let [x1, z1] = self.district.hi;
        let (nx, nz) = ((x1 - x0) as usize, (z1 - z0) as usize);
        budget.room(m, 6 * (nx * nz + 2 * (nx + nz) * (HORIZON.len() - 1)) + 6)?;
        for z in z0..z1 {
            for x in x0..x1 {
                let cells = [[x, z], [x, z + 1], [x + 1, z], [x + 1, z + 1]];
                let points = cells.map(|at| self.point(at));
                let normals = cells.map(|at| self.normal(at));
                // The 01–10 diagonal matches Land::elevation.
                for indices in [[0, 1, 2], [2, 1, 3]] {
                    for i in indices {
                        let p = self.vertex(cells[i], points[i]);
                        let slope = smooth(0.70, 0.27, normals[i].1);
                        let veins = 0.55 + 0.13 * (p.1 * 1.75 + p.0 * 0.32 + p.2 * 0.11).sin();
                        let grey = V::rgb(0x4a514a).blend(V::rgb(0x716a55), veins);
                        let moss =
                            0.30 * smooth(0.50, 0.83, terrain_noise(cells[i], 5, self.land.seed));
                        let tint = points[i].colour.blend(grey, slope * (0.88 - moss));
                        m.vertex(p, normals[i], tint, TRAIL_GROUND);
                    }
                }
            }
        }
        self.skirt(m);
        let distant = *HORIZON.last().expect("horizon rings") as f32;
        let lo = self.district.local(self.district.lo);
        let hi = self.district.local(self.district.hi);
        m.quad(
            [
                V(lo.0 - distant, WATER_LEVEL, lo.2 - distant),
                V(lo.0 - distant, WATER_LEVEL, hi.2 + distant),
                V(hi.0 + distant, WATER_LEVEL, hi.2 + distant),
                V(hi.0 + distant, WATER_LEVEL, lo.2 - distant),
            ],
            Y,
            0x224544,
            TRAIL_WATER,
        );
        Ok(())
    }

    fn skirt(&self, m: &mut Mesh) {
        let [x0, z0] = self.district.lo;
        let [x1, z1] = self.district.hi;
        let sizes = [x1 - x0, z1 - z0, x1 - x0, z1 - z0];
        let sample = |side: usize, i: i32, spread: i32| {
            let n = sizes[side];
            let shift = (n + 2 * spread) * i / n;
            let x = x0 - spread;
            let z = z0 - spread;
            let at = match side {
                0 => [x + shift, z],
                1 => [x1 + spread, z + shift],
                2 => [x1 + spread - shift, z1 + spread],
                _ => [x, z1 + spread - shift],
            };
            let mut point = self.point(at);
            let haze = smooth(18., 111., spread as f32);
            let edge = self.district.local(at);
            let roll = (0.58 * (edge.0 * 0.066 + edge.2 * 0.044).sin()
                + 0.42 * (edge.2 * 0.10 - edge.0 * 0.032).cos())
            .abs();
            point.height +=
                roll * smooth(28., 111., spread as f32) * 17. * smooth(-0.5, 9., point.height);
            let shade = terrain_noise(at, 11, self.land.seed ^ 0xd5c1);
            let distant = V::rgb(0x364d57).blend(V::rgb(0x596d7a), shade);
            point.colour = point.colour.blend(distant, haze * 0.68);
            (self.vertex(at, point), point.colour, self.normal(at))
        };
        for (side, &count) in sizes.iter().enumerate() {
            for pair in HORIZON.windows(2) {
                for i in 0..count {
                    let [a, b, c, d] = [
                        sample(side, i, pair[0]),
                        sample(side, i + 1, pair[0]),
                        sample(side, i + 1, pair[1]),
                        sample(side, i, pair[1]),
                    ];
                    for [a, b, c] in [[a, b, c], [a, c, d]] {
                        for (p, colour, normal) in [a, b, c] {
                            m.vertex(p, normal, colour, TRAIL_GROUND);
                        }
                    }
                }
            }
        }
    }
}

fn lattice([x, z]: Cell, seed: u32) -> f32 {
    let mut a = (x as u32).wrapping_mul(0x9e37_79b9) ^ (z as u32).wrapping_mul(0x85eb_ca77) ^ seed;
    a ^= a >> 15;
    a = a.wrapping_mul(0x7feb_352d);
    a ^= a >> 16;
    (a >> 8) as f32 / 16_777_216.
}

fn terrain_noise([x, z]: Cell, step: i32, seed: u32) -> f32 {
    let (i, j) = (x.div_euclid(step), z.div_euclid(step));
    let u = smooth(0., step as f32, x.rem_euclid(step) as f32);
    let v = smooth(0., step as f32, z.rem_euclid(step) as f32);
    let mix = |a, b, t| a * (1. - t) + b * t;
    mix(
        mix(lattice([i, j], seed), lattice([i + 1, j], seed), u),
        mix(lattice([i, j + 1], seed), lattice([i + 1, j + 1], seed), u),
        v,
    )
}

fn smooth(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
