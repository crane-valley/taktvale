use super::{Budget, DEN_CLEAR, WATER_LEVEL, ground::Ground};
use anyhow::Result;
use std::f32::consts::TAU;
use taktvale_action::frontier::{Kind, Mission, Prop, PropKind};
use taktvale_bellback::{
    math::{V, X, Y, Z},
    mesh::{GLOW, GOLD, Mesh, Noise, PLANT, STONE, WOOD},
};

struct Reserves {
    sites: Vec<(V, f32)>,
    quiet: Vec<(V, f32)>,
    walks: Vec<(V, V)>,
    legs: Vec<(V, V)>,
}

impl Reserves {
    fn new(mission: &Mission, ground: &Ground<'_>) -> Self {
        let local = |at| ground.district.local(at);
        let mut sites: Vec<_> = mission
            .land
            .sites
            .iter()
            .map(|s| {
                let radius = match s.kind {
                    Kind::Hearth => 8.1,
                    Kind::Forge | Kind::Beacon => 5.4,
                    Kind::Den => DEN_CLEAR,
                    _ => 2.8,
                };
                (local(s.at), radius)
            })
            .collect();
        sites.extend(mission.spawn.map(|at| (local(at), 3.6)));
        sites.extend(
            mission
                .land
                .props
                .iter()
                .map(|p| (local(p.at), p.radius_cm() as f32 * 0.01 + 0.45)),
        );
        let mut quiet: Vec<_> = mission
            .land
            .sites
            .iter()
            .map(|s| {
                let radius = match s.kind {
                    Kind::Hearth => 3.65,
                    Kind::Forge => 3.05,
                    Kind::Beacon => 1.80,
                    Kind::Den => DEN_CLEAR,
                    _ => 1.42,
                };
                (local(s.at), radius)
            })
            .collect();
        quiet.extend(mission.spawn.map(|at| (local(at), 0.97)));
        quiet.extend(
            mission
                .land
                .props
                .iter()
                .map(|p| (local(p.at), p.radius_cm() as f32 * 0.01 + 0.13)),
        );
        let mut walks = Vec::new();
        let mut legs = Vec::new();
        for (spawn, route) in mission.spawn.iter().zip(&mission.routes) {
            let mut from = local(*spawn);
            for name in route {
                if let Some(i) = mission.land.index(name) {
                    let to = local(mission.land.sites[i].at);
                    walks.push((
                        V(from.0.min(to.0), 0., from.2.min(to.2)),
                        V(from.0.max(to.0), 0., from.2.max(to.2)),
                    ));
                    legs.push((from, to));
                    from = to;
                }
            }
        }
        Self {
            sites,
            quiet,
            walks,
            legs,
        }
    }

    fn clear(&self, p: V, radius: f32) -> bool {
        let horizontal = |q: V| (p.0 - q.0).hypot(p.2 - q.2);
        // Reserve the full boxes of route legs. Actual guided paths may change on edits.
        p.0.abs().max(p.2.abs()) >= DEN_CLEAR + radius
            && self
                .sites
                .iter()
                .all(|&(q, margin)| horizontal(q) >= margin + radius)
            && self.walks.iter().all(|&(lo, hi)| {
                horizontal(V(p.0.clamp(lo.0, hi.0), 0., p.2.clamp(lo.2, hi.2))) >= 2.15 + radius
            })
    }
    fn detail(&self, p: V, radius: f32) -> bool {
        let p = V(p.0, 0., p.2);
        if p.0.abs().max(p.2.abs()) < DEN_CLEAR + radius
            || self
                .quiet
                .iter()
                .any(|&(q, margin)| (p - q).length() < margin + radius)
        {
            return false;
        }
        self.legs.iter().all(|&(a, b)| {
            let axis = b - a;
            let touch = ((p - a).dot(axis) / axis.dot(axis).max(0.001)).clamp(0., 1.);
            (p - (a + axis * touch)).length() >= 0.55 + radius
        })
    }
}

pub(super) fn populate(
    m: &mut Mesh,
    mission: &Mission,
    land: &Ground<'_>,
    budget: &Budget,
) -> Result<()> {
    let salt = mission.land.seed ^ 0x62b3_519d;
    for (i, p) in mission.land.props.iter().enumerate() {
        if land.district.contains(p.at) {
            let q = land.district.local(p.at);
            prop(
                m,
                q + Y * land.height(q.0, q.2),
                *p,
                land,
                salt.wrapping_add(i as u32 * 2757),
                budget,
            )?;
        }
    }

    let reserves = Reserves::new(mission, land);
    let lo = land.district.local(land.district.lo);
    let hi = land.district.local(land.district.hi);
    let mut rng = Noise::seed(salt);
    let mut trees = 0;
    let mut maples = 0;
    for z in ((lo.2 as i32 + 3)..hi.2 as i32 - 2).step_by(6) {
        for x in ((lo.0 as i32 + 3)..hi.0 as i32 - 2).step_by(6) {
            if trees >= 126 {
                break;
            }
            let a = x as f32 + rng.between(-1.9, 1.9);
            let b = z as f32 + rng.between(-2.2, 2.2);
            let y = land.height(a, b);
            let p = V(a, y, b);
            let verge = land.surface(p);
            let stand = (a * 0.074 + b * 0.124).sin() * 0.25 + 0.73;
            if y < WATER_LEVEL + 0.35
                || verge.shore_cm < 105
                || verge.trail_cm < 290
                || rng.next() > stand
                || !reserves.clear(p, 3.05)
                || (land.height(a + 0.9, b + 0.9) - y).abs() > 0.76
            {
                continue;
            }
            trees += 1;
            let h = rng.between(4.1, 8.6);
            if maples < 40 && y < 18. && rng.next() < 0.48 && reserves.clear(p, h * 0.98) {
                maples += 1;
                budget.room(m, 7_900)?;
                maple(m, p, h, 0.20, 21, 1., &mut rng);
            } else {
                budget.room(m, 1_250)?;
                pine(m, p, h, 0.19, 1., &mut rng);
            }
        }
    }

    details(m, land, budget, &reserves, lo, hi, salt)?;
    Ok(())
}

fn details(
    m: &mut Mesh,
    land: &Ground<'_>,
    budget: &Budget,
    reserves: &Reserves,
    lo: V,
    hi: V,
    salt: u32,
) -> Result<()> {
    let mut rng = Noise::seed(salt ^ 0x850a_7f21);
    let spacing = 0.76;
    let nx = ((hi.0 - lo.0) / spacing) as usize;
    let nz = ((hi.2 - lo.2) / spacing) as usize;
    let mut cells: Vec<_> = (0..nx * nz).collect();
    for i in (1..cells.len()).rev() {
        let j = (rng.next() * (i + 1) as f32) as usize;
        cells.swap(i, j.min(i));
    }
    let base = m.count();
    for cell in cells {
        // Mix the placement order so the limit applies evenly around the whole valley.
        if m.count() - base >= 625_000 || budget.room(m, 360).is_err() {
            break;
        }
        let x = lo.0 + (cell % nx) as f32 * spacing + rng.between(0.03, 0.72);
        let z = lo.2 + (cell / nx) as f32 * spacing + rng.between(0.03, 0.72);
        let y = land.height(x, z);
        let p = V(x, y, z);
        let s = land.surface(p);
        let slope = land.slope(p, 0.48);
        if y < WATER_LEVEL - 0.16 || !reserves.detail(p, 0.26) || s.trail_cm < 37 {
            continue;
        }
        let wet = y < WATER_LEVEL + 0.60 && s.shore_cm < 155;
        let beach = s.shore_cm.abs() < 204;
        let shoulder = (55..=280).contains(&s.trail_cm);
        let broad = (x * 0.17 + z * 0.10).sin() * (z * 0.19 - x * 0.063).cos();
        let chance = if wet {
            0.91
        } else if slope > 1.10 {
            0.59
        } else if shoulder {
            0.94
        } else {
            0.66 + 0.16 * broad
        };
        if rng.next() >= chance {
            continue;
        }
        let kind = rng.next();
        if slope > 1.10 && broad > 0.20 && kind > 0.73 && reserves.detail(p, 0.43) {
            blades(m, land, p, false, &mut rng);
        } else if slope > 1.10 || kind < if beach || shoulder { 0.22 } else { 0.09 } {
            gravel(m, land, p, beach, &mut rng);
        } else if wet {
            blades(m, land, p, true, &mut rng);
        } else if kind < 0.33 && broad > -0.22 && reserves.detail(p, 0.55) {
            fern(m, land, p, &mut rng);
        } else if kind < 0.40 && broad > -0.05 {
            flowers(m, land, p, &mut rng);
        } else if kind < 0.51 {
            leaf_litter(m, land, p, &mut rng);
        } else if kind > 0.96 && slope < 0.88 && reserves.clear(p, 1.15) {
            shrub(m, p, rng.between(0.34, 0.68), &mut rng);
        } else {
            blades(m, land, p, false, &mut rng);
        }
    }
    Ok(())
}

fn radial(a: f32) -> V {
    Z.offset(a)
}

fn prop(
    m: &mut Mesh,
    p: V,
    spec: Prop,
    land: &Ground<'_>,
    seed: u32,
    budget: &Budget,
) -> Result<()> {
    let mut rng = Noise::seed(seed);
    let base = p - Y * 0.13;
    let radius = spec.radius_cm() as f32 * 0.01;
    let crown_clearance = (p.0.abs().max(p.2.abs()) - DEN_CLEAR - 0.11).max(0.4);
    match spec.kind {
        PropKind::Pine => {
            budget.room(m, 1_250)?;
            let height = rng.between(6.2, 8.7);
            pine(
                m,
                base,
                height,
                radius,
                (crown_clearance / (0.37 * height)).min(1.),
                &mut rng,
            );
        }
        PropKind::Maple => {
            budget.room(m, 7_900)?;
            let height = rng.between(5.9, 8.6);
            maple(
                m,
                base,
                height,
                radius,
                35,
                (crown_clearance / (0.98 * height)).min(1.),
                &mut rng,
            );
        }
        PropKind::Boulder => {
            budget.room(m, 320)?;
            rock(m, land, p, radius, &mut rng);
        }
        PropKind::Lantern => {
            budget.room(m, 830)?;
            lantern(m, base);
        }
    }
    Ok(())
}

fn rock(m: &mut Mesh, land: &Ground<'_>, p: V, size: f32, rng: &mut Noise) {
    let shades = [0x53554c, 0x545b52, 0x6d6d61, 0x5e5d51, 0x686655];
    let turn = rng.between(0., TAU);
    let radii: [f32; 8] = std::array::from_fn(|_| rng.between(0.78, 1.));
    let ring = |scale: f32, height: f32| {
        std::array::from_fn::<V, 8, _>(|i| {
            let r = radial(turn + TAU * i as f32 / 8.) * (size * scale * radii[i]);
            let x = p.0 + r.0;
            let z = p.2 + r.2;
            let vein = (turn + i as f32 * 1.938).sin();
            let skew = if height < 0. { 0. } else { height * 0.15 };
            V(
                x + skew * size,
                land.height(x, z) + (height + skew * vein) * size,
                z - skew * size,
            )
        })
    };
    let foot = ring(0.80, -0.14);
    let face = ring(1., 0.27);
    let shoulder = ring(0.71, 0.63);
    let crown = p + V(0.07 * size, 0.79 * size, -0.11 * size);
    for i in 0..8 {
        let j = (i + 1) % 8;
        let out = V(face[i].0 - p.0, 0.24, face[i].2 - p.2);
        m.quad([foot[i], foot[j], face[j], face[i]], out, 0x414a40, STONE);
        m.quad(
            [face[i], face[j], shoulder[j], shoulder[i]],
            out + Y,
            rng.choice(&shades),
            STONE,
        );
        m.tri(
            [shoulder[i], shoulder[j], crown],
            Y,
            rng.choice(&[0x3a5031, 0x594e40, 0x334e38, 0x506343, 0x575849]),
            STONE,
        );
    }
}

fn shrub(m: &mut Mesh, p: V, size: f32, rng: &mut Noise) {
    let tones = [0x3a4a31, 0x55572f, 0x794329, 0x8b5b2d, 0x64522e];
    for j in 0..3 {
        let q = p + Y * (size * 0.24) + radial(j as f32 * 2.40) * (size * 0.64);
        m.stone(
            q,
            V(size * 0.73, size * 0.52, size * 0.68),
            5,
            rng.choice(&tones),
            PLANT,
        );
    }
}

fn blades(m: &mut Mesh, land: &Ground<'_>, p: V, reeds: bool, rng: &mut Noise) {
    let tones = if reeds {
        [0x6b5628, 0x827548, 0x928054, 0x6a713e]
    } else {
        [0x556032, 0x747542, 0x937639, 0x6e7c38]
    };
    for j in 0_u32..8 {
        let a = TAU * j as f32 / 8. + rng.between(-0.33, 0.33);
        let side = X.offset(a);
        let along = side.cross(Y);
        let root = p + along * rng.between(0.023, 0.255);
        let root = V(root.0, land.height(root.0, root.2) - 0.018, root.2);
        let h = rng.between(0.17, if reeds { 0.66 } else { 0.32 });
        let w = h * rng.between(0.064, 0.104);
        let q = root + Y * (h * 0.58) + along * (h * 0.26);
        let t = root + Y * h + along * (h * 0.67);
        let color = rng.choice(&tones);
        m.quad(
            [
                root - side * w,
                root + side * w,
                q + side * (w * 0.68),
                q - side * (w * 0.68),
            ],
            along,
            color,
            PLANT,
        );
        m.tri(
            [q - side * (w * 0.68), q + side * (w * 0.68), t],
            along,
            color,
            PLANT,
        );
        if reeds && j.is_multiple_of(3) {
            m.tri(
                [
                    t - side * 0.022 - Y * 0.012,
                    t + side * 0.026,
                    t + Y * 0.081,
                ],
                along,
                0xa0824b,
                PLANT,
            );
        }
    }
}

fn gravel(m: &mut Mesh, land: &Ground<'_>, p: V, beach: bool, rng: &mut Noise) {
    let tones = if beach {
        [0x6e705d, 0x7d775c, 0x53594d, 0x5b6357]
    } else {
        [0x756950, 0x67604c, 0x847659, 0x59594a]
    };
    for _ in 0..7 {
        let q = p + radial(rng.between(0., TAU)) * rng.between(0.025, 0.30);
        let radius = rng.between(0.030, 0.100);
        let angle = rng.between(0., TAU);
        let top = V(q.0, land.height(q.0, q.2) + radius * 0.29, q.2);
        let corner = |i: usize| {
            let v = q + radial(angle + TAU * i as f32 / 4.) * radius;
            V(v.0, land.height(v.0, v.2) + 0.005, v.2)
        };
        let color = rng.choice(&tones);
        for i in 0..4 {
            m.tri([corner(i), corner(i + 1), top], Y, color, STONE);
        }
    }
}

fn leaf_litter(m: &mut Mesh, land: &Ground<'_>, p: V, rng: &mut Noise) {
    let tones = [0x82512c, 0x84402d, 0x9c5b32, 0x8a652f, 0x6e3e26];
    for _ in 0..9 {
        let q = p + radial(rng.between(0., TAU)) * rng.between(0.02, 0.27);
        let a = radial(rng.between(0., TAU)) * rng.between(0.038, 0.079);
        let b = a.cross(Y) * 0.59;
        let surface = |v: V, lift: f32| V(v.0, land.height(v.0, v.2) + lift, v.2);
        let a0 = surface(q - a, 0.008);
        let a1 = surface(q + a, 0.009);
        let spine = surface(q, 0.017);
        let tone = rng.choice(&tones);
        m.tri([a0, surface(q - b, 0.008), spine], Y, tone, PLANT);
        m.tri([spine, surface(q - b, 0.008), a1], Y, tone, PLANT);
        m.tri(
            [a0, spine, surface(q + b, 0.006)],
            Y,
            rng.choice(&tones),
            PLANT,
        );
        m.tri([spine, a1, surface(q + b, 0.006)], Y, tone, PLANT);
    }
}

fn flowers(m: &mut Mesh, land: &Ground<'_>, p: V, rng: &mut Noise) {
    let petal = rng.choice(&[0xaa8164, 0xa39550, 0xc2a479, 0x907298, 0x806b9a, 0xb48b71]);
    for i in 0..6 {
        let a = radial(i as f32 * 2.40 + rng.between(-0.55, 0.57));
        let b = a.cross(Y);
        let q = p + a * rng.between(0.03, 0.27);
        let q = V(q.0, land.height(q.0, q.2) - 0.012, q.2);
        let h = rng.between(0.12, 0.33);
        let top = q + Y * h + a * 0.042;
        m.quad(
            [
                q - b * 0.009,
                q + b * 0.009,
                top + b * 0.006,
                top - b * 0.006,
            ],
            a,
            0x596837,
            PLANT,
        );
        for sign in [-1., 1.] {
            let f = q.blend(top, 0.47 + sign * 0.06);
            m.tri(
                [f, f + Y * 0.043, f + b * (sign * 0.079) + Y * 0.064],
                Y,
                0x637344,
                PLANT,
            );
        }
        let opening = rng.between(0.024, 0.049);
        for j in 0..5 {
            let angle = TAU * j as f32 / 5. + i as f32 * 0.27;
            let ray = radial(angle) * opening;
            let wing = ray.cross(Y) * 0.55;
            m.tri(
                [
                    top,
                    top + ray + wing + Y * 0.018,
                    top + ray - wing + Y * 0.012,
                ],
                Y,
                petal,
                PLANT,
            );
        }
        m.tri(
            [
                top + a * 0.014 + Y * 0.004,
                top - a * 0.010,
                top + b * 0.013,
            ],
            Y,
            0xc59e52,
            PLANT,
        );
    }
}

fn fern(m: &mut Mesh, land: &Ground<'_>, p: V, rng: &mut Noise) {
    let p = V(p.0, land.height(p.0, p.2) - 0.026, p.2);
    let phase = rng.between(0., TAU);
    for j in 0..5 {
        let forward = radial(phase + j as f32 * TAU / 5. + rng.between(-0.27, 0.27));
        let side = forward.cross(Y);
        let reach = rng.between(0.32, 0.54);
        let arc = |u: f32| p + forward * (reach * u * u) + Y * (reach * (1.52 * u - 1.24 * u * u));
        for i in 0..6 {
            let t = (i as f32 + 0.55) / 7.;
            let q = arc(t);
            let r = arc(t + 0.13);
            let size = reach * (0.23 - 0.19 * t);
            for sign in [-1., 1.] {
                let tip = q + side * (sign * size) + forward * (size * 0.67) + Y * 0.007;
                m.tri(
                    [q, r, tip],
                    Y,
                    rng.choice(&[0x4a672f, 0x5d743c, 0x6f8246, 0x536b37]),
                    PLANT,
                );
            }
            m.tri([q - side * 0.007, q + side * 0.007, r], Y, 0x6b733a, PLANT);
        }
    }
}

fn pine(m: &mut Mesh, root: V, h: f32, radius: f32, spread: f32, rng: &mut Noise) {
    let colors = [0x253d2e, 0x284534, 0x334c38, 0x405840, 0x27483a];
    let width = h * spread;
    let lean = radial(rng.between(0., TAU)) * (0.079 * width);
    m.taper(
        root,
        root + Y * h + lean,
        [radius, radius * 0.12],
        7,
        0x3c352b,
        WOOD,
    );
    for i in 0..6 {
        let u = (i as f32 / 6. + rng.between(-0.022, 0.032)).abs();
        let p = root + Y * (h * (0.30 + u * 0.65)) + lean * u;
        let radius = width * (0.226 - u * 0.172) * rng.between(0.91, 1.08);
        let turn = rng.between(0., TAU);
        let skirt: [V; 9] = std::array::from_fn(|j| {
            p + radial(turn + TAU * j as f32 / 9.) * (radius * rng.between(0.63, 1.10))
                + Y * (radius * rng.between(-0.38, -0.11))
        });
        let shoulders = skirt.map(|v| v.blend(p, 0.44) + Y * (radius * 0.35));
        let top = p + Y * (h * 0.23) + lean * 0.22;
        for j in 0..9 {
            let next = (j + 1) % 9;
            m.quad(
                [skirt[j], skirt[next], shoulders[next], shoulders[j]],
                Y,
                rng.choice(&colors),
                PLANT,
            );
            m.tri(
                [shoulders[j], shoulders[next], top],
                Y,
                rng.choice(&colors),
                PLANT,
            );
            m.tri([p - Y * 0.12, skirt[next], skirt[j]], -Y, 0x1b3027, PLANT);
        }
    }
}

fn maple(m: &mut Mesh, root: V, h: f32, radius: f32, leaves: usize, spread: f32, rng: &mut Noise) {
    const TONES: [[u32; 6]; 3] = [
        [0x8d2215, 0x641b14, 0xa13317, 0xb74517, 0x8b2e20, 0xaa6026],
        [0x885020, 0xb36726, 0xa67629, 0xb58628, 0xb25e20, 0x987e28],
        [0x672421, 0x8e3427, 0xaf4825, 0xa45027, 0xad6a29, 0x802a20],
    ];
    let tones = &TONES[(rng.next() * TONES.len() as f32) as usize % TONES.len()];
    let curl = radial(rng.between(0., TAU));
    let width = h * spread;
    let fork = root + Y * (h * 0.48) + curl * width * 0.060;
    let stem = fork + Y * (h * 0.27) + curl * width * 0.065;
    m.taper(root, fork, [radius, radius * 0.59], 8, 0x4d3a2b, WOOD);
    m.taper(
        fork,
        stem,
        [radius * 0.60, radius * 0.31],
        7,
        0x543d31,
        WOOD,
    );
    m.taper(
        stem,
        stem + Y * (h * 0.18),
        [radius * 0.32, 0.02],
        6,
        0x5a4231,
        WOOD,
    );
    for j in 0..6 {
        let axis = radial(j as f32 * 2.4 + rng.between(-0.36, 0.36));
        let side = axis.cross(Y);
        let a = fork.blend(stem, rng.between(0.08, 0.87));
        let b = a + axis * width * rng.between(0.12, 0.20) + Y * h * 0.13;
        let c = b + axis * width * rng.between(0.10, 0.21) + Y * h * 0.11;
        m.taper(a, b, [radius * 0.36, radius * 0.21], 6, 0x543b31, WOOD);
        m.taper(b, c, [radius * 0.23, 0.022], 5, 0x654733, WOOD);
        for sign in [-1., 1.] {
            let tip = c + side * (sign * width * 0.14) + Y * h * rng.between(-0.036, 0.073);
            // Densely shaded inner foliage holds the crown together at a distance.
            for clump in [-1., 1.] {
                let knot = tip + axis * (width * clump * 0.048) + Y * (h * 0.014 * clump);
                m.stone(
                    knot,
                    V(width * 0.14, h * 0.068, width * 0.113),
                    5,
                    tones[if clump < 0. { 1 } else { 2 }],
                    PLANT,
                );
            }
            m.taper(b.blend(c, 0.56), tip, [0.033, 0.012], 5, 0x765035, WOOD);
            for _ in 0..leaves {
                let p = tip
                    + radial(rng.between(0., TAU)) * (width * 0.188 * rng.next().sqrt())
                    + Y * h * rng.between(-0.070, 0.091);
                let a = X.offset(rng.between(0., TAU));
                let b = (a.cross(Y) + Y * rng.between(-0.64, 0.69)).unit();
                let n = b.cross(a).unit();
                let size = width * rng.between(0.030, 0.065);
                let colour = rng.choice(tones);
                let rib = p + n * (size * 0.22);
                let foot = p - b * (size * 0.52);
                let tip = p + b * size;
                m.tri([foot, p - a * size * 0.69, rib], n, colour, PLANT);
                m.tri([rib, p - a * size * 0.69, tip], n, colour, PLANT);
                m.tri(
                    [foot, rib, p + a * size * 0.62],
                    n,
                    rng.choice(tones),
                    PLANT,
                );
            }
        }
    }
}

fn lantern(m: &mut Mesh, p: V) {
    const WOOD_RED: u32 = 0x76291a;
    const ROOF: u32 = 0x283734;
    m.taper(p, p + Y * 0.21, [0.25, 0.21], 8, 0x41433a, STONE);
    m.taper(
        p + Y * 0.20,
        p + Y * 2.32,
        [0.086, 0.072],
        8,
        WOOD_RED,
        WOOD,
    );
    let top = p + Y * 2.34;
    m.block(top, V(0.58, 0.11, 0.55), ROOF, WOOD);
    m.block(top + Y * 0.22, V(0.51, 0.42, 0.48), 0xef8840, GLOW);
    for x in [-0.26, 0.26] {
        for z in [-0.25, 0.25] {
            m.block(top + V(x, 0.22, z), V(0.045, 0.49, 0.046), WOOD_RED, WOOD);
        }
    }
    for along in [X, Z] {
        let side = along.cross(Y);
        for sign in [-1., 1.] {
            let bar = top + Y * 0.18 + side * (0.269 * sign);
            m.box_axes(bar, along * 0.52, Y * 0.028, side * 0.025, 0x613123, WOOD);
        }
    }
    m.taper(top + Y * 0.44, top + Y * 0.71, [0.46, 0.12], 8, ROOF, STONE);
    m.taper(
        top + Y * 0.71,
        top + Y * 0.82,
        [0.078, 0.026],
        7,
        0x865728,
        GOLD,
    );
}
