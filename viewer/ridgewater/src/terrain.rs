//! One camera-relative district. Sample the same integer metre grid and
//! diagonal as the trail. Seed each patch from its global coordinates.
use crate::{math::*, mesh::*};
use anyhow::{Result, ensure};
use taktvale_observer::wilds::Coord;
use taktvale_view::{
    basin::{self, Site, fade},
    meadow::{self, Terrain},
};

mod cover;
#[path = "../../src/expedition/landscape/highlands.rs"]
mod highlands;
#[path = "../../src/expedition/wilds/land/ruins.rs"]
mod ruins;
#[cfg(test)]
mod tests;

const M: i64 = 4096;
const GROUND: f32 = 40.;
const STREAM: f32 = 41.;
const RADIUS: i32 = 96;
const SIDE: i32 = RADIUS * 2 + 1;
const CELLS: usize = (SIDE as usize) * (SIDE as usize);
pub const VERTEX_LIMIT: u32 = 3_000_000;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Chart {
    pub origin: Coord,
    pub seed: u32,
}

pub struct Tree {
    pub at: V,
    pub height: f32,
    pub maple: bool,
    key: u32,
}

impl Terrain for Chart {
    fn height(&self, x: f32, z: f32) -> f32 {
        basin::interpolate(x, z, |i, j| self.site(i, j).y)
    }
}

impl Chart {
    pub fn ground(self, x: f32, z: f32) -> f32 {
        self.height(x, z)
    }
    pub fn expedition_coats(self) -> Option<[u32; 4]> {
        None
    }

    pub fn around(at: Coord, seed: u32) -> Self {
        // The district centre is also an exact point on the wind lattice.
        let origin = at.map(|a| ((i64::from(a) + 10 * M).div_euclid(20 * M) * 20) as i32);
        Self { origin, seed }
    }
    fn site(self, x: i32, z: i32) -> Site {
        basin::valley(self.origin[0] + x, self.origin[1] + z)
    }
    fn key(self, x: i32, z: i32) -> u32 {
        basin::hash(x + self.origin[0], z + self.origin[1], self.seed)
    }
    pub fn feet(self, at: Coord) -> V {
        let [x, z] = std::array::from_fn(|i| {
            (i64::from(at[i]) - M * i64::from(self.origin[i])) as f32 / M as f32
        });
        V(x, self.height(x, z), z)
    }
    fn tiles(self, step: i32, extent: i32) -> impl Iterator<Item = [i32; 2]> {
        let range = |o: i32| {
            ((o - extent).div_euclid(step)..=(o + extent).div_euclid(step))
                .map(move |i| i * step - o)
        };
        let xs = range(self.origin[0]);
        range(self.origin[1]).flat_map(move |z| xs.clone().map(move |x| [x, z]))
    }
    pub fn grove(self) -> Vec<Tree> {
        let mut trees = Vec::new();
        for [x, z] in self.tiles(32, 84) {
            let mut rng = Noise::seed(self.key(x, z));
            for i in 0..17 {
                let u = x as f32 + rng.next() * 32.;
                let v = z as f32 + rng.next() * 32.;
                let (a, b) = (u.round() as i32, v.round() as i32);
                let site = self.site(a, b);
                let h = rng.between(4.3, 11.7);
                if site.bank < 1.3
                    || site.trail < 3.
                    || site.bank < 12. && i > 5
                    || u * u + v * v > 84. * 84.
                {
                    continue;
                }
                trees.push(Tree {
                    at: V(u, self.height(u, v) - 0.096, v),
                    height: h,
                    maple: i % 5 == 0,
                    key: self.key(a, b) ^ 0x1704644d,
                });
            }
        }
        trees
    }
    fn river(self, m: &mut Mesh) {
        let mut grid = Vec::with_capacity(CELLS);
        for z in -RADIUS..=RADIUS {
            for x in -RADIUS..=RADIUS {
                grid.push(self.site(x, z));
            }
        }
        let sample = |x: i32, z: i32| {
            if x.abs() <= RADIUS && z.abs() <= RADIUS {
                grid[((z + RADIUS) * SIDE + x + RADIUS) as usize]
            } else {
                self.site(x, z)
            }
        };
        let mut points = Vec::with_capacity(CELLS);
        for z in -RADIUS..=RADIUS {
            for x in -RADIUS..=RADIUS {
                let s = sample(x, z);
                let n = V(
                    sample(x - 1, z).y - sample(x + 1, z).y,
                    2.,
                    sample(x, z - 1).y - sample(x, z + 1).y,
                )
                .unit();
                let dry = fade(s.y * 0.34 + 0.29);
                let turf = V::rgb(0x485339)
                    .blend(V::rgb(0x787342), dry)
                    .blend(V::rgb(0x246551), fade((s.y - 2.) / 7.2));
                let grit = V::rgb(0x866950).blend(V::rgb(0xad875e), fade((s.bank + 0.5) * 0.65));
                let tint = turf
                    .blend(grit, 1. - fade((s.trail - 0.53) / 1.04))
                    .blend(V::rgb(0x907c58), 1. - fade((s.bank - 0.35) / 2.1))
                    .blend(V::rgb(0x5c7468), fade((0.91 - n.1) * 4.2));
                points.push((V(x as f32, s.y, z as f32), n, tint, s.bank));
            }
        }
        for z in 0..SIDE - 1 {
            for x in 0..SIDE - 1 {
                let i = (z * SIDE + x) as usize;
                let j = i + SIDE as usize;
                let tri = [i, j, i + 1, i + 1, j, j + 1];
                for k in tri {
                    let (p, n, c, _) = points[k];
                    m.vertex(p, n, c, GROUND);
                }
                if tri.iter().any(|&k| points[k].0.1 < 0.) {
                    for k in tri {
                        let (p, _, _, bank) = points[k];
                        let tint =
                            V::rgb(0x187075).blend(V::rgb(0x73ced0), fade((bank + 4.6) / 5.1));
                        m.vertex(V(p.0, 0., p.2), Y, tint, STREAM);
                    }
                }
            }
        }
    }
    fn woods(self, m: &mut Mesh) {
        for tree in self.grove() {
            let mut rng = Noise::seed(tree.key);
            let p = tree.at;
            let d = p.dot(p);
            let h = tree.height;
            if tree.maple {
                let leaves = if d < 27. * 27. { 23 } else { 4 };
                meadow::maple(m, p, h * 0.88, h * 0.032, leaves, 0.69, &mut rng);
            } else {
                cover::spruce(m, &tree, &mut rng);
            }
        }
        for [x, z] in self.tiles(32, 74) {
            ruins::build(m, self, x, z);
        }
    }

    pub fn district(self) -> Result<Mesh> {
        let mut m = Mesh::default();
        m.sky();
        let range = highlands::Highlands::new(V::default());
        for patch in range.patches() {
            range.emit(&mut m, patch, 1, 27.);
        }
        self.river(&mut m);
        self.woods(&mut m);
        cover::bank(&mut m, self);
        ensure!(
            m.count() <= VERTEX_LIMIT,
            "District exceeds the vertex budget"
        );
        Ok(m)
    }
}
