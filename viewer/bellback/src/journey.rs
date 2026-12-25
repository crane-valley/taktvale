//! Render the same resources, shelters, wildlife and travelers as the expedition viewer.
use crate::{math::*, mesh::*};
use anyhow::{Result, ensure};
use taktvale_action::{
    frontier::{self, Cell, Game, Kind, Land, Mission, Stage},
    wilds::{self, feed::View},
};
#[path = "../../src/expedition/wilds/fauna.rs"]
mod fauna;
#[path = "../../src/expedition/frontier/field.rs"]
mod field;
pub mod pickup;

mod land {
    use super::*;
    #[derive(Clone, Copy)]
    pub(super) struct Chart<'a> {
        pub land: Option<&'a Land>,
        pub origin: Cell,
    }
    impl Chart<'_> {
        pub(crate) fn expedition_coats(self) -> Option<[u32; 4]> {
            self.land.map(|_| crate::battle::models::COATS)
        }

        pub fn feet(self, at: Cell) -> V {
            let [x, z] = std::array::from_fn(|i| {
                (i64::from(at[i]) - i64::from(self.origin[i]) * i64::from(frontier::M)) as f32
                    / frontier::M as f32
            });
            V(x, self.ground(x, z), z)
        }
        pub fn cell(self, at: Cell) -> V {
            self.feet(frontier::units(at))
        }
        pub fn ground(self, x: f32, z: f32) -> f32 {
            let (i, j) = (x.floor() as i32, z.floor() as i32);
            let (u, v) = (x - i as f32, z - j as f32);
            let Some(land) = self.land else {
                return crate::basin::interpolate(x, z, |i, j| {
                    crate::basin::valley(self.origin[0] + i, self.origin[1] + j).y
                });
            };
            let h = |a, b| {
                land.surface([self.origin[0] + i + a, self.origin[1] + j + b])
                    .height_cm as f32
                    * 0.01
                    - 1.05
            };
            if u + v <= 1. {
                h(0, 0) * (1. - u - v) + h(1, 0) * u + h(0, 1) * v
            } else {
                h(1, 1) * (u + v - 1.) + h(0, 1) * (1. - u) + h(1, 0) * (1. - v)
            }
        }
    }
}
use land::Chart;

/// Draw a single verified observer snapshot with the same characters as the expedition.
pub fn wildlife(m: &mut Mesh, origin: Cell, view: &View, eye: V, observer: u64) {
    let chart = Chart { land: None, origin };
    fauna::populate(
        m,
        chart,
        view.actors(),
        eye,
        view.tick() as f32 / 60.,
        observer,
    );
}

/// First entry into a trunk, crown or roof along the camera arm.
/// An actor already under a shelter must still be able to look out.
fn obstacle(eye: V, ray: V, base: V, half: V) -> Option<f32> {
    let mut near = 0.0_f32;
    let mut far = 1.0_f32;
    for ((p, d), r) in (eye - base)
        .array()
        .into_iter()
        .zip(ray.array())
        .zip(half.array())
    {
        if d.abs() < 1e-6 {
            if p.abs() > r {
                return None;
            }
        } else {
            let a = (-r - p) / d;
            let b = (r - p) / d;
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
    }
    (near > 0. && near <= far).then_some(near)
}

pub fn extents(m: &Mission) -> Result<[Cell; 2]> {
    let (mut lo, mut hi) = (m.spawn[0], m.spawn[0]);
    for pt in m.spawn.into_iter().chain(m.land.sites.iter().map(|s| s.at)) {
        for axis in 0..2 {
            lo[axis] = lo[axis].min(pt[axis]);
            hi[axis] = hi[axis].max(pt[axis]);
        }
    }
    ensure!(
        (0..2).all(|i| hi[i].abs_diff(lo[i]) <= 160),
        "The native trail supports a span of at most 160 m per axis across sites and spawns"
    );
    Ok([lo, hi])
}
pub fn terrain_bounds(m: &Mission) -> Result<[Cell; 2]> {
    let [min, max] = extents(m)?;
    Ok([
        min.map(|v| v.saturating_sub(32)),
        max.map(|v| v.saturating_add(32)),
    ])
}
pub struct Trip<'a> {
    game: &'a Game,
    slot: usize,
    chart: Chart<'a>,
}
impl<'a> Trip<'a> {
    pub fn new(game: &'a Game, slot: usize) -> Result<Self> {
        ensure!(slot < 4, "Invalid expedition traveler");
        let land = &game.mission().land;
        let origin = land.landmark(Kind::Den);
        Ok(Self {
            game,
            slot,
            chart: Chart {
                land: Some(land),
                origin,
            },
        })
    }
    fn game(&self) -> &Game {
        self.game
    }
    fn at(&self) -> u32 {
        self.game.state().tick
    }
    pub fn fighting(&self) -> bool {
        self.game.state().stage == Stage::Encounter
    }
    pub fn feet(&self) -> V {
        if self.fighting() {
            metres(
                self.game.hunt().state().members[self.slot]
                    .body
                    .feet()
                    .world(),
                [0; 3],
            )
        } else {
            self.chart.feet(self.game.state().team[self.slot].at)
        }
    }
    // Keep the original work site in frame when the traveler immediately
    // advances to another objective. Resume following after leaving it.
    pub fn subject(&self, site: usize) -> V {
        let actor = self.feet();
        let Some(target) = self.game.mission().land.sites.get(site) else {
            return actor;
        };
        let at = self.chart.cell(target.at);
        let d = at - actor;
        actor + d * (0.62 * (1. - (d.length() - 3.) * 0.2).clamp(0., 1.))
    }
    pub fn destination(&self) -> Option<V> {
        self.game
            .next_site(self.slot)
            .map(|s| self.chart.cell(self.game.mission().land.sites[s].at))
    }
    pub fn waypoint(&self) -> Option<V> {
        self.game.next_point(self.slot).map(|p| self.chart.feet(p))
    }
    pub fn ground(&self, x: f32, z: f32) -> f32 {
        self.chart.ground(x, z)
    }
    pub fn clearance(&self, start: V, ray: V) -> f32 {
        self.clearance_with(start, ray, &[])
    }
    pub fn clearance_with(&self, start: V, ray: V, marks: &[crate::landmarks::Landmark]) -> f32 {
        use frontier::PropKind;
        let length = ray.length();
        let mut reach = length;
        let mut check = |center, half| {
            if let Some(t) = obstacle(start, ray, center, half) {
                reach = reach.min(length * t - 0.22);
            }
        };
        let land = &self.game.mission().land;
        for item in &land.props {
            let radius = item.radius_cm() as f32 * 0.01;
            let mark = if item.kind == PropKind::Boulder {
                marks
                    .iter()
                    .find(|m| m.land_seed == land.seed && m.at == item.at)
            } else {
                None
            };
            let height = match item.kind {
                PropKind::Pine | PropKind::Maple => 6.5,
                PropKind::Boulder => mark.map_or(radius * 0.95, |m| m.height()),
                PropKind::Lantern => 3.1,
            };
            let p = self.chart.cell(item.at);
            check(
                p + Y * (height * 0.5),
                V(radius, height * 0.5 + 0.12, radius),
            );
            if let Some((hub, half)) = mark.and_then(|m| m.sail_bounds(p)) {
                check(hub, half);
            }
            if matches!(item.kind, PropKind::Pine | PropKind::Maple) {
                let (width, low, high) = match item.kind {
                    PropKind::Pine => (1.7, 1.62, 7.9),
                    _ => (2.8, 3.86, 8.6),
                };
                check(
                    p + Y * ((low + high) * 0.5),
                    V(width, (high - low) * 0.5, width),
                );
            }
        }
        for s in &land.sites {
            let (offset, width) = match s.kind {
                Kind::Forge => (2.15, 2.15),
                Kind::Hearth if self.game.state().camp.fire => (3.27, 2.66),
                _ => continue,
            };
            let mut center = self.chart.cell(s.at) - Z * offset;
            if s.kind == Kind::Hearth {
                center.1 = self.ground(center.0, center.2);
            }
            check(center + Y * 3.08, V(width, 0.74, 1.93));
            check(center + Y * 1.22 - Z * 1.15, V(width, 1.22, 0.26));
        }
        for i in 1..=48 {
            let t = i as f32 / 48.;
            if t * length > reach {
                break;
            }
            let p = start + ray * t;
            if p.1 < self.ground(p.0, p.2) + 0.18 {
                reach = length * (t - 1. / 48.);
                break;
            }
        }
        reach.max(0.15)
    }

    pub fn visible(&self) -> Result<()> {
        let [lo, hi] = extents(self.game.mission())?;
        let at = self.game.state().team[self.slot].at;
        ensure!(
            (0..2).all(
                |i| ((lo[i] - 16) * frontier::M..=(hi[i] + 16) * frontier::M).contains(&at[i])
            ),
            "Camera traveler left the native terrain at boundary {}",
            self.at()
        );
        Ok(())
    }
    pub fn populate(&self, m: &mut Mesh, lens: Lens, mode: Mode, indicators: bool) -> Result<()> {
        self.populate_animated(m, lens, mode, indicators, None)
            .map(|_| ())
    }

    pub fn populate_animated(
        &self,
        m: &mut Mesh,
        lens: Lens,
        mode: Mode,
        indicators: bool,
        travelers: Option<pickup::Travelers<'_>>,
    ) -> Result<Vec<pickup::Gesture>> {
        let mut gestures = Vec::new();
        let focus = self.feet();
        if mode == Mode::Contact {
            if !self.fighting() {
                for person in self.game.state().team {
                    let p = self.chart.feet(person.at);
                    m.halo(
                        p + Y * 0.11,
                        X,
                        Z,
                        frontier::BODY_CM as f32 * 0.01,
                        0x73f4dd,
                        WIRE,
                    );
                }
                for prop in &self.game.mission().land.props {
                    let p = self.chart.cell(prop.at);
                    if (p - focus).length() < 44. {
                        m.halo(
                            p + Y * 0.11,
                            X,
                            Z,
                            prop.radius_cm() as f32 * 0.01,
                            0xff8041,
                            WIRE,
                        );
                    }
                }
            }
            return Ok(gestures);
        }
        if !self.fighting() {
            let view =
                View::sample(self.game.wildlife(), self.slot as u8).map_err(anyhow::Error::msg)?;
            let seconds = self.game.wildlife().tick() as f32 / 60.;
            let player = self.slot as u64 + 1;
            if let Some(players) = travelers {
                if let Some(s) = players.style {
                    s.check()?;
                }
                let mut motion = pickup::Performance {
                    players,
                    lens,
                    gestures: &mut gestures,
                };
                fauna::populate_with(
                    m,
                    self.chart,
                    view.actors(),
                    lens.eye,
                    seconds,
                    player,
                    |m, id, walker| motion.dress(self, m, id, walker),
                );
            } else {
                fauna::populate(m, self.chart, view.actors(), lens.eye, seconds, player);
            }
            ensure!(!m.draws.is_empty(), "Missing the selected traveler");
        }
        if travelers.is_some_and(|players| players.style.is_some()) {
            self.place_sites(m, focus, indicators, pickup::stack);
        } else {
            self.sites(m, focus, indicators);
        }
        m.lights.sort_by(|a, b| {
            let d = |p: V| (p - focus).length();
            d(a.at).total_cmp(&d(b.at))
        });
        if !self.fighting()
            && let Some(players) = travelers
        {
            players.history.afterglow(self, m, focus);
        }
        Ok(gestures)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn segment_stops_before_occluders_and_ignores_obstacles_behind_it() {
        let cube = V(1., 1., 1.);
        assert_eq!(obstacle(-X * 3., X * 4., V::default(), cube), Some(0.5));
        assert_eq!(obstacle(X * 3., -X * 4., V::default(), cube), Some(0.5));
        assert!(obstacle(V::default(), X * 3., V::default(), cube).is_none());
        assert!(obstacle(Y * 2., X * 3., X * 2., cube).is_none());
        assert!(obstacle(V::default(), X, X * 3., cube).is_none());
        assert!(obstacle(V::default(), X, -X * 3., cube).is_none());
    }
}
