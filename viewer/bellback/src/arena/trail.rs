//! Static landscape for the expedition; simulation cells remain the source of terrain.

mod ground;
mod growth;

use anyhow::{Result, anyhow, ensure};
use taktvale_action::frontier::{Cell, Kind, Mission};
use taktvale_bellback::{math::V, mesh::Mesh};

const WATER_LEVEL: f32 = -1.05;
const TRAIL_GROUND: f32 = 40.;
const TRAIL_WATER: f32 = 41.;
const MAX_VERTICES: usize = 1_500_000;
const STRIDE: usize = 40;
const DEN_CLEAR: f32 = 17.;

struct District {
    den: Cell,
    lo: Cell,
    hi: Cell,
}

impl District {
    fn new(mission: &Mission) -> Result<Self> {
        mission
            .land
            .check()
            .map_err(|code| anyhow!("Invalid expedition land: {code}"))?;
        let den = mission.land.landmark(Kind::Den);
        let [lo, hi] = taktvale_bellback::journey::terrain_bounds(mission)?;
        Ok(Self { den, lo, hi })
    }

    fn local(&self, at: Cell) -> V {
        V(
            (at[0] - self.den[0]) as f32,
            0.,
            (at[1] - self.den[1]) as f32,
        )
    }

    fn contains(&self, at: Cell) -> bool {
        (0..2).all(|i| (self.lo[i]..=self.hi[i]).contains(&at[i]))
    }
}

struct Budget {
    start: usize,
}

impl Budget {
    fn room(&self, mesh: &Mesh, vertices: usize) -> Result<()> {
        let used = (mesh.data.len() - self.start) / STRIDE;
        ensure!(
            used <= MAX_VERTICES && vertices <= MAX_VERTICES - used,
            "Expedition landscape exceeds {MAX_VERTICES} vertices"
        );
        Ok(())
    }
}

pub(crate) fn landscape(
    m: &mut Mesh,
    mission: &Mission,
    marks: &[taktvale_bellback::landmarks::Landmark],
    record: &mut impl FnMut(super::Layer, u32),
) -> Result<()> {
    let district = District::new(mission)?;
    ensure!(
        m.data.len().is_multiple_of(3 * STRIDE),
        "Expedition mesh must start at a triangle boundary"
    );
    let budget = Budget {
        start: m.data.len(),
    };
    let result = (|| {
        let terrain = ground::Ground::new(&mission.land, &district);
        terrain.draw(m, &budget)?;
        record(super::Layer::Terrain, m.count());
        growth::populate(m, mission, &terrain, &budget, marks, record)?;
        budget.room(m, 0)
    })();
    if result.is_err() {
        m.data.truncate(budget.start);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use taktvale_action::frontier::compose;
    use taktvale_bellback::math::Y;
    #[test]
    fn the_playable_valley_fits_the_stage_and_follows_the_land() -> Result<()> {
        let mission = compose::example().map_err(anyhow::Error::msg)?.mission;
        let district = District::new(&mission)?;
        let terrain = ground::Ground::new(&mission.land, &district);
        for site in &mission.land.sites {
            let p = district.local(site.at);
            let base = mission.land.surface(site.at).height_cm as f32 * 0.01 + WATER_LEVEL;
            assert!((terrain.height(p.0, p.2) - base).abs() <= 0.016);
        }
        let mut m = Mesh::default();
        landscape(&mut m, &mission, &[], &mut |_, _| {})?;
        assert!(m.count() > 50_000 && m.count() as usize <= MAX_VERTICES);
        let b = Budget { start: 0 };
        assert!(b.room(&m, MAX_VERTICES).is_err());
        let at = m.data.len();
        m.vertex(Y, Y, Y, TRAIL_GROUND);
        assert!(landscape(&mut m, &mission, &[], &mut |_, _| {}).is_err());
        assert_eq!(m.data.len(), at + STRIDE);
        Ok(())
    }
}
