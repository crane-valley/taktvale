//! Scenic geometry stays outside the collision model. The playable meadow is level.
use crate::{
    mesh::{GLOW, Mesh, Noise, PLANT, STONE, TURF, WATER, WOOD},
    scene::{Scene, origin},
    session::{Session, metres},
    vector::{V, X, Y, Z},
};
use anyhow::{Context, Result};
use std::f32::consts::TAU;

const GRASS_LEVEL: f32 = -0.012;
const WATER_LEVEL: f32 = -0.59;

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn mottling(p: V, phase: f32) -> f32 {
    0.5 + 0.25 * (p.0 * 0.87 + p.2 * 0.47 + phase).sin()
        + 0.17 * (p.2 * 1.58 - p.0 * 0.39 - phase * 0.71).sin()
        + 0.08 * (p.0 * 5.1 + p.2 * 2.3 + phase).cos()
}

struct Meadow {
    lo: V,
    hi: V,
    goal: V,
    along: V,
    clearing: Option<(V, f32)>,
    phase: f32,
}

impl Meadow {
    fn verge(&self, p: V) -> f32 {
        (p.0 - self.lo.0)
            .min(self.hi.0 - p.0)
            .min((p.2 - self.lo.2).min(self.hi.2 - p.2))
    }

    fn trail(&self, p: V) -> f32 {
        let side = self.along.cross(Y);
        let dx = (p - self.goal).dot(self.along);
        let centre = self.goal.dot(side)
            + 0.23 * (dx * 0.66).sin()
            + 0.13 * ((dx * 1.65 + self.phase).sin() - self.phase.sin());
        let width = 0.52 + 0.095 * (dx * 1.05 + self.phase).cos();
        let trail = (p.dot(side) - centre).abs() / width;
        if let Some((hearth, radius)) = self.clearing {
            trail.min((p.0 - hearth.0).hypot(p.2 - hearth.2) / radius)
        } else {
            trail
        }
    }

    fn paint(&self, p: V) -> V {
        let grain = mottling(p, self.phase);
        let mids = V::rgb(0x587443).blend(V::rgb(0x849451), grain);
        let dry = ease(0.55 + 0.75 * (p.0 * 0.34 - p.2 * 0.24 + self.phase).sin());
        let grass = V::rgb(0x235949).blend(mids, ease(self.verge(p) * 0.7 + 0.32 * grain));
        let grass = grass.blend(V::rgb(0xb0a04a), dry * grain * 0.31);
        let path = V::rgb(0x92643c).blend(V::rgb(0xcc9d67), ease(grain * 1.1));
        grass.blend(path, 0.95 * ease((1.23 - self.trail(p)) / 0.48))
    }

    fn ground(&self, mesh: &mut Mesh) {
        let extent = self.hi - self.lo;
        let nx = (4. * extent.0).ceil().clamp(1., 256.) as usize;
        let nz = (4. * extent.2).ceil().clamp(1., 256.) as usize;
        let mut points = Vec::with_capacity((nx + 1) * (nz + 1));
        for z in 0..=nz {
            for x in 0..=nx {
                let p = self.lo
                    + X * (extent.0 * x as f32 / nx as f32)
                    + Z * (extent.2 * z as f32 / nz as f32)
                    + Y * GRASS_LEVEL;
                points.push((p, self.paint(p)));
            }
        }
        for z in 0..nz {
            for x in 0..nx {
                let a = z * (nx + 1) + x;
                let (b, c, d) = (a + 1, a + nx + 2, a + nx + 1);
                let indices = if (x ^ z) & 1 == 0 {
                    [a, d, c, a, c, b]
                } else {
                    [a, d, b, b, d, c]
                };
                for i in indices {
                    let (position, colour) = points[i];
                    mesh.vertex(position, Y, colour, TURF);
                }
            }
        }
    }

    fn details(&self, mesh: &mut Mesh, keep_clear: &[[V; 2]], rng: &mut Noise) {
        let extent = self.hi - self.lo;
        let nx = (extent.0 * 5.5).ceil().clamp(1., 112.) as usize;
        let nz = (extent.2 * 5.5).ceil().clamp(1., 112.) as usize;
        for z in 0..nz {
            for x in 0..nx {
                let p = self.lo
                    + X * (extent.0 * (x as f32 + rng.next()) / nx as f32)
                    + Z * (extent.2 * (z as f32 + rng.next()) / nz as f32)
                    + Y * GRASS_LEVEL;
                if self.clearing.is_some_and(|(fire, radius)| {
                    (p.0 - fire.0).hypot(p.2 - fire.2) < radius * 0.72
                }) {
                    continue;
                }
                let trail = self.trail(p);
                let edge = self.verge(p);
                if edge < 0.16
                    || keep_clear.iter().any(|[lo, hi]| {
                        p.0 >= lo.0 - 0.33
                            && p.0 <= hi.0 + 0.33
                            && p.2 >= lo.2 - 0.33
                            && p.2 <= hi.2 + 0.33
                    })
                {
                    continue;
                }

                let pocket = mottling(p, self.phase + 2.3);
                if trail < 1.22 {
                    if rng.next() < 0.32 {
                        gravel(mesh, p, rng);
                    }
                } else if rng.next()
                    < 0.19 + 0.56 * ease((pocket - 0.17) / 0.65) + 0.32 * (1. - ease(edge))
                {
                    let size = rng.between(0.68, 1.38);
                    tussock(mesh, p, size, false, rng);
                    if edge > 0.29 && pocket > 0.59 && rng.next() < 0.19 {
                        wildflowers(mesh, p, rng);
                    }
                }
            }
        }
    }
}

fn gravel(mesh: &mut Mesh, p: V, rng: &mut Noise) {
    let tint = rng.choice(&[0xa58b69, 0xb99d76, 0xc4ae8c, 0x988775, 0xb5a182]);
    let angle = rng.between(0., TAU);
    let along = X.offset(angle);
    let across = Z.offset(angle);
    let r = rng.between(0.021, 0.098);
    let p = p + Y * 0.014;
    let crown = p + Y * rng.between(0.008, 0.018) + along * (r * 0.22);
    let a = p - along * r;
    let b = p + across * (r * 0.66);
    let c = p + along * (r * 0.79);
    let d = p - across * (r * 0.54);
    for (a, b) in [(a, b), (b, c), (c, d), (d, a)] {
        mesh.tri([a, b, crown], Y, tint, STONE);
    }
}

fn tussock(mesh: &mut Mesh, p: V, size: f32, bank: bool, rng: &mut Noise) {
    let palette = if bank {
        [0x42694f, 0x50794f, 0x669052, 0x788c49, 0x8a9a5d]
    } else {
        [0x4c734b, 0x688844, 0x75984e, 0x869b55, 0xa2ad69]
    };
    let spin = rng.between(0., TAU);
    let base = V::rgb(palette[0]);
    for blade in 0..6 {
        let angle = spin + blade as f32 * 2.399 + rng.between(-0.28, 0.28);
        let outward = Z.offset(angle);
        let side = X.offset(angle);
        let h = size * rng.between(0.071, 0.154);
        let w = h * rng.between(0.105, 0.175);
        let p = p + outward * (h * 0.22);
        let knee = p + Y * (h * 0.54) + outward * (h * 0.25);
        let tip = p + Y * h + outward * (h * rng.between(0.43, 0.94));
        let tint = V::rgb(rng.choice(&palette[1..]));
        let lower = [(p - side * w, base), (p + side * w, base)];
        let upper = [
            (knee - side * (w * 0.7), tint),
            (knee + side * (w * 0.7), tint),
        ];
        let n = (Y * 0.52 + outward).unit();
        for (pos, colour) in [lower[0], upper[0], upper[1], lower[0], upper[1], lower[1]] {
            mesh.vertex(pos, n, colour, PLANT);
        }
        let n = (Y * 0.74 + outward * 0.44).unit();
        for (pos, colour) in [upper[0], (tip, tint), upper[1]] {
            mesh.vertex(pos, n, colour, PLANT);
        }
    }
}

fn wildflowers(mesh: &mut Mesh, p: V, rng: &mut Noise) {
    let petals = rng.choice(&[0xffe5b6, 0xf9b64a, 0xd9a5ef, 0xf5753b, 0xef9ba5]);
    for i in 0..3 {
        let a = i as f32 * 2.4 + rng.between(0., 0.75);
        let q = p + Z.offset(a) * rng.between(0.025, 0.117);
        let top = q + Y * rng.between(0.14, 0.23) + Z.offset(a) * 0.018;
        mesh.tri([q - X * 0.007, q + X * 0.007, top], Z, 0x5d7641, PLANT);
        let u = X.offset(a) * 0.043;
        let v = Z.offset(a) * 0.038 + Y * 0.017;
        mesh.quad([top - u, top - v, top + u, top + v], Y, petals, PLANT);
        let core = top + Y * 0.0018;
        mesh.tri(
            [core + u * 0.27, core + v * 0.28, core - u * 0.28],
            Y,
            0xefbc54,
            PLANT,
        );
    }
}

fn edge_profile(p: V, phase: f32) -> f32 {
    0.58 * (p.0 * 2.13 + p.2 * 0.96 + phase).sin() + 0.42 * (p.2 * 3.17 - p.0 * 1.77 - phase).cos()
}

fn cliff(mesh: &mut Mesh, lo: V, hi: V, phase: f32, rng: &mut Noise) {
    let corners = [lo, V(hi.0, 0., lo.2), hi, V(lo.0, 0., hi.2)];
    let outs = [-Z, X, Z, -X];
    let layers = [
        (GRASS_LEVEL, 0., 0., 0x5a7245),
        (-0.087, 0.048, 0.028, 0x46583e),
        (-0.159, 0.142, 0.045, 0x716351),
        (-0.283, 0.117, 0.046, 0x534e50),
        (-0.368, 0.216, 0.048, 0x74675c),
        (-0.511, 0.264, 0.031, 0x5c6259),
        (-0.686, 0.343, 0.034, 0x405d55),
    ];
    for i in 0..4 {
        let a = corners[i];
        let b = corners[(i + 1) % 4];
        let out = outs[i];
        let side = (b - a).unit();
        let steps = ((b - a).length() * 2.6).ceil().clamp(1., 167.) as usize;
        let row = |j: usize, l: usize| {
            let t = j as f32 / steps as f32;
            let at = a.blend(b, t);
            let jog =
                (j as f32 * 2.32 + phase).sin() * 0.104 * ease(t * 18.) * ease((1. - t) * 18.);
            let out = match j {
                0 => out + outs[(i + 3) % 4],
                j if j == steps => out + outs[(i + 1) % 4],
                _ => out,
            };
            let (y, reach, uneven, colour) = layers[l];
            let cut = edge_profile(at + out * (l as f32 * 0.16), phase);
            let grain = 0.86 + 0.24 * (0.5 + 0.5 * cut);
            let p = at + side * jog + out * (reach + uneven * cut) + Y * (y + uneven * cut * 0.61);
            #[cfg(feature = "cooked-materials")]
            let colour = if l >= 2 {
                crate::materials::tint(colour, crate::materials::rock(p))
            } else {
                colour
            };
            (p, V::rgb(colour) * grain)
        };
        let column = |j| -> [_; 7] { std::array::from_fn(|l| row(j, l)) };
        let mut left = column(0);
        for j in 1..=steps {
            let right = column(j);
            for l in 0..layers.len() - 1 {
                let [a, b, c, d] = [left[l], right[l], right[l + 1], left[l + 1]];
                for [p, q, r] in [[a, b, c], [a, c, d]] {
                    let n = (q.0 - p.0).cross(r.0 - p.0).unit();
                    let n = if n.dot(out) < 0. { -n } else { n };
                    for (p, tint) in [p, q, r] {
                        mesh.vertex(p, n, tint, STONE);
                    }
                }
            }
            left = right;
        }
        stones_and_water(mesh, a, b, out, phase, rng);
    }
}

fn stones_and_water(mesh: &mut Mesh, a: V, b: V, out: V, phase: f32, rng: &mut Noise) {
    let steps = ((b - a).length() * 1.45).ceil().clamp(1., 93.) as usize;
    let across = (b - a).unit();
    for k in 0..steps {
        let t = (k as f32 + rng.between(0.12, 0.88)) / steps as f32;
        let p = a.blend(b, t);
        let field = mottling(p, phase + 5.);
        if !(0.015..=0.985).contains(&t) || rng.next() > 0.45 + field * 0.65 {
            continue;
        }
        let scatter = rng.between(0.24, 0.43);
        let size = rng.between(0.13, 0.29);
        let rock = p + out * scatter + Y * rng.between(-0.54, -0.46);
        let tone = rng.choice(&[0x63675e, 0x758278, 0x827770, 0x5c6669, 0x747d6a]);
        #[cfg(feature = "cooked-materials")]
        let tone = crate::materials::tint(tone, crate::materials::rock(rock));
        mesh.stone(rock, V(size * 1.24, size * 0.86, size), 6, tone, STONE);
        if field > 0.56 {
            let q = rock + across * (size * 1.23) + out * 0.095 - Y * 0.085;
            mesh.stone(q, V(size * 0.67, size * 0.51, size * 0.58), 5, tone, STONE);
            tussock(mesh, rock + Y * (size * 0.58) - out * 0.05, 1.1, true, rng);
        }
        if rng.next() < 0.62 {
            let p = V(rock.0, WATER_LEVEL + 0.004, rock.2) + out * (size * 0.97);
            for (w, offset, colour) in [(0.85, 0., 0x679991), (1.22, 0.17, 0x437d77)] {
                let p = p + out * offset;
                let a = p - across * (w * size) - out * (size * 0.40);
                let b = p + across * (w * size * 0.86) - out * (size * 0.27);
                let m = p + across * (size * 0.17) + out * (size * 0.38);
                mesh.tri([a, m, m - out * 0.021], Y, colour, STONE);
                mesh.tri([m, b, m - out * 0.021], Y, colour, STONE);
            }
        }
    }
}

fn spruce(mesh: &mut Mesh, at: V, h: f32, distant: bool, rng: &mut Noise) {
    let palette = if distant {
        [0x325e5d, 0x3c6a67, 0x477872, 0x56877c]
    } else {
        [0x214944, 0x2d6150, 0x3d6f55, 0x548060]
    };
    let spin = rng.between(0., TAU);
    let radius = h * rng.between(0.192, 0.254);
    mesh.taper(
        at,
        at + Y * (h * 0.81),
        [h * 0.024, h * 0.008],
        5,
        0x554940,
        WOOD,
    );
    for tier in 0..5 {
        let f = tier as f32 * 0.25;
        let crown = at + Y * (h * (0.58 + 0.42 * f)) + X * (h * f * 0.05);
        let reach = radius * (1. - f * 0.68);
        let dir = |i: usize| Z.offset(spin + i as f32 * TAU / 7. + f * 1.21);
        let y = h * (0.29 + 0.52 * f);
        for i in 0..7 {
            let [a, b] = [dir(i), dir(i + 1)];
            let p = at + a * (reach * 0.64) + Y * y;
            let q = at + b * (reach * 0.64) + Y * y;
            let e = at
                + (a + b) * (reach * rng.between(0.48, 0.66))
                + Y * (y - h * rng.between(0.035, 0.115));
            let tint = if f > 0.61 { palette[3] } else { palette[2] };
            mesh.tri([crown, p, e], a, tint, PLANT);
            mesh.tri([crown, e, q], b, palette[1], PLANT);
            mesh.tri([p, q, e], -Y, palette[0], PLANT);
        }
    }
}

fn far_bank(mesh: &mut Mesh, lo: V, hi: V, phase: f32, rng: &mut Noise) {
    let left = lo.0 - 8.;
    let len = hi.0 - lo.0 + 17.;
    let steps = (len * 1.3).ceil().clamp(1., 106.) as usize;
    let bank = |x: f32| lo.2 - 2.75 - 0.75 * (x * 0.29 + phase).cos() - 0.37 * (x * 0.97).sin();
    let row = |x: f32, z: f32, height: f32| {
        V(
            x,
            height + (x * 0.79 + phase + z * 0.64).cos() * 0.14,
            bank(x) - z,
        )
    };
    let strata = [
        (-0.29, -0.76, 0x3e6055),
        (0.10, -0.39, 0x596357),
        (0.59, -0.06, 0x3b684e),
        (2.5, 0.11, 0x426a52),
        (5.9, 0.36, 0x395f54),
        (11.2, 0.54, 0x3a625a),
    ];
    for i in 0..steps {
        for j in 0..strata.len() - 1 {
            let x = left + len * i as f32 / steps as f32;
            let x2 = left + len * (i + 1) as f32 / steps as f32;
            let (za, ya, colour) = strata[j];
            let (zb, yb, _) = strata[j + 1];
            let colour = V::rgb(colour);
            for [p, q, r] in [
                [row(x, za, ya), row(x2, za, ya), row(x2, zb, yb)],
                [row(x, za, ya), row(x2, zb, yb), row(x, zb, yb)],
            ] {
                let n = (q - p).cross(r - p).unit();
                for p in [p, q, r] {
                    let grain = 0.85 + 0.28 * mottling(p, phase);
                    mesh.vertex(p, n, colour * grain, TURF);
                }
            }
        }
    }
    for (line, (z, height)) in [(1.31, -0.075), (3.75, 0.15), (7.8, 0.35)]
        .into_iter()
        .enumerate()
    {
        let count = (len / (0.92 + line as f32 * 0.15)).ceil().clamp(1., 89.) as usize;
        for i in 0..count {
            let slot = (i as f32 + rng.between(0.05, 0.94)) / count as f32;
            let x = left + slot * len;
            let p = row(x, z + rng.between(-0.31, 0.39), height);
            let pocket = mottling(p, phase + line as f32);
            if rng.next() < 0.74 + 0.35 * pocket {
                let h = rng.between(2.1, 4.7) + line as f32 * 0.67;
                spruce(mesh, p, h, line > 0, rng);
                let w = rng.between(0.43, 1.27);
                mesh.stone(p - Y * 0.09, V(w, w * 0.63, w * 0.91), 7, 0x466a49, TURF);
                for j in 0..4 {
                    let q = p + Z.offset(j as f32 * 2.4) * (w * 0.69);
                    let r = rng.between(0.15, 0.44);
                    let c = rng.choice(&[0x325746, 0x617a3c, 0x477457, 0x677f49, 0x487a58]);
                    mesh.stone(q, V(r, r * 0.85, r), 6, c, PLANT);
                }
            }
            if line == 0 {
                let q = row(x, rng.between(-0.11, 0.46), -0.37);
                let r = rng.between(0.28, 0.61);
                let tint = rng.choice(&[0x687a66, 0x697977, 0x597261]);
                mesh.stone(q, V(r * 1.44, r * 0.68, r), 6, tint, STONE);
                tussock(mesh, q + Y * (r * 0.41), 1.51, true, rng);
            }
        }
    }
}

fn fringe(mesh: &mut Mesh, lo: V, hi: V, rng: &mut Noise) {
    let span = hi - lo;
    for (a, side, out, length) in [
        (lo, X, -Z, span.0),
        (lo, Z, -X, span.2),
        (hi, -X, Z, span.0),
        (hi, -Z, X, span.2),
    ] {
        let count = (length * 3.8).round() as usize;
        for i in 0..count {
            let p = a + side * (length * (i as f32 + rng.next()) / count as f32);
            let depth = rng.between(0.09, 0.48);
            let w = rng.between(0.15, 0.44);
            let c = rng.choice(&[0x556759, 0x537359, 0x60734e, 0x727854, 0x547259]);
            let rock = p + out * depth - Y * (w * 0.39);
            #[cfg(feature = "cooked-materials")]
            let c = crate::materials::tint(c, crate::materials::rock(rock));
            mesh.stone(rock, V(w, w, w), 6, c, STONE);
            let c = rng.choice(&[0x416c43, 0x729239, 0x5b8645, 0x495b33]);
            let r = w * 0.54;
            let q = rock + Y * r;
            mesh.stone(q, V(r * 1.22, r, r), 6, c, TURF);
            tussock(mesh, q + Y * (r * 0.54), 1.8, true, rng);
            if rng.next() < 0.4 {
                wildflowers(mesh, q + Y * (r * 0.75), rng);
            }
            if out == -X && rng.next() < 0.36 {
                let p = p + out * rng.between(0.64, 1.62) - Y * 0.36;
                let h = rng.between(1.0, 3.6);
                mesh.stone(p, V(1.17, 0.54, 0.83), 8, 0x385b45, TURF);
                spruce(mesh, p, h, false, rng);
            }
        }
    }
}

pub fn landscape(scene: &Scene, game: &Session<'_>) -> Result<Mesh> {
    let floor = game
        .world
        .solids
        .iter()
        .find(|s| s.id == 1)
        .context("Missing crossing floor")?;
    let root = origin(game);
    let [lo, hi] = [floor.min, floor.max].map(|p| {
        let at = metres(p, root);
        V(at.0, 0., at.2)
    });
    let mut clear = [game.world.tree, game.world.log, game.world.shelter]
        .map(|solid| [metres(solid.min, root), metres(solid.max, root)])
        .to_vec();
    if let Some(rule) = game.world.hauling {
        let c = metres(rule.depot, root);
        let half = V(0.625, 0., 0.475);
        clear.push([c - half, c + half]);
    }
    let goal = metres(game.world.goal, root);
    let mut rng = Noise::seed(scene.forest_seed);
    let phase = rng.between(0., TAU);
    let mut mesh = Mesh::default();
    let p = (lo + hi) * 0.5 + Y * WATER_LEVEL;
    mesh.quad(
        [
            p - X * 150. - Z * 150.,
            p - X * 150. + Z * 150.,
            p + X * 150. + Z * 150.,
            p + X * 150. - Z * 150.,
        ],
        Y,
        0x286d73,
        WATER,
    );
    // Use the original endpoints even after a seek or an AI detour.
    let direction = metres(game.world.goal, game.trail_start);
    let along = if direction.length() > 0. {
        direction.unit()
    } else {
        X
    };
    let meadow = Meadow {
        along,
        clearing: game
            .world
            .survival
            .filter(|_| scene.firebreak > 0.)
            .map(|s| (metres(s.hearth, root), scene.firebreak)),
        lo,
        hi,
        goal,
        phase,
    };
    meadow.ground(&mut mesh);
    meadow.details(&mut mesh, &clear, &mut rng);
    cliff(&mut mesh, lo, hi, phase, &mut rng);
    far_bank(&mut mesh, lo, hi, phase, &mut rng);
    fringe(&mut mesh, lo, hi, &mut rng);
    for i in 0..26 {
        let p = goal + Z.offset(TAU * i as f32 / 26.) * 0.37 + Y * 0.005;
        mesh.quad(
            [p - X * 0.017, p - Z * 0.017, p + X * 0.017, p + Z * 0.017],
            Y,
            0xffdf8a,
            GLOW,
        );
    }
    Ok(mesh)
}
