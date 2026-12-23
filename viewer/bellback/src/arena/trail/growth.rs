use super::{Budget, DEN_CLEAR, WATER_LEVEL, ground::Ground};
use crate::arena::Layer;
use anyhow::{Context, Result};
use taktvale_action::frontier::{Kind, Mission, Prop, PropKind};
use taktvale_bellback::{
    math::{V, Y},
    meadow::{
        Terrain, blades, fern, flowers, gravel, lantern, leaf_litter, maple, pine, rock, shrub,
    },
    mesh::{Mesh, Noise},
};

impl Terrain for Ground<'_> {
    fn height(&self, x: f32, z: f32) -> f32 {
        Ground::height(self, x, z)
    }
}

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
    marks: &[taktvale_bellback::landmarks::Landmark],
    record: &mut impl FnMut(Layer, u32),
) -> Result<()> {
    let salt = mission.land.seed ^ 0x62b3_519d;
    for (i, p) in mission.land.props.iter().enumerate() {
        if land.district.contains(p.at) {
            if let Some(item) = marks
                .iter()
                .find(|item| item.land_seed == mission.land.seed && item.at == p.at)
            {
                budget.room(m, taktvale_bellback::landmarks::Landmark::MAX_BASE_VERTICES)?;
                item.paint_base(m, item.base(mission).context("Off-map landmark")?);
                record(Layer::Landmark { at: p.at }, m.count());
                continue;
            }
            let q = land.district.local(p.at);
            prop(
                m,
                q + Y * land.height(q.0, q.2),
                *p,
                land,
                salt.wrapping_add(i as u32 * 2757),
                budget,
            )?;
            record(Layer::Prop { at: p.at }, m.count());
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

    record(Layer::Grove, m.count());
    details(m, land, budget, &reserves, lo, hi, salt)?;
    record(Layer::GroundCover, m.count());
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
