//! Keep the recorded simulation in its original local frame. Check the derived
//! contacts and recovery independently at ten widely separated world anchors.
use super::{ASSET, Save, replay, traveler};
use serde_json::{Value, json};
use taktvale_action::space3::{self, LocalPosition, WorldAnchor};
use taktvale_compound::{
    Contact, Displacement, METRE, Point, Pose, Position, REGION, Result, Rig, Travel, WORLD_LIMIT,
    Walk, World,
};

struct Placement {
    anchor: Position,
    frame: WorldAnchor,
    world: World,
}

impl Placement {
    fn new(p: Point) -> Result<Self> {
        let anchor = Position::split(p)?;
        let origin = space3::Position::from_parts(anchor.region, anchor.local)
            .map_err(|_| "anchor outside the action world")?;
        Ok(Self {
            anchor,
            frame: WorldAnchor::new(origin),
            world: World::default(),
        })
    }

    fn absolute(&self, p: Point) -> Result<Point> {
        let [x, y, z] = p.map(i32::try_from);
        let local = LocalPosition([
            x.map_err(|_| "local x overflow")?,
            y.map_err(|_| "local y overflow")?,
            z.map_err(|_| "local z overflow")?,
        ]);
        let at = self
            .frame
            .world_position(local)
            .map_err(|_| "world overflow")?;
        let placed = self.anchor.translated(Displacement(p))?;
        if (at.region(), at.local()) != (placed.region, placed.local) {
            return Err("collision placement disagrees with action".into());
        }
        Ok(at.world())
    }

    fn update(&mut self, rig: &Rig, source: &Pose) -> Result<()> {
        let mut placed = source.clone();
        for b in &mut placed.bones {
            b.position = self.absolute(b.position)?;
        }
        self.world.place("guardian", rig, &placed)
    }

    fn observe(&self, mut walk: Walk) -> Result<(Vec<Contact>, Travel)> {
        walk.feet = self.absolute(walk.feet)?;
        let contacts = self.world.probe(walk.capsule()?)?.contacts;
        let mut trial = self.world.walk(walk)?;
        let at = space3::Position::new(trial.feet).map_err(|_| "foot outside world")?;
        let local = self
            .frame
            .local_position(at)
            .ok_or("foot outside local frame")?;
        trial.feet = Position::split(trial.feet)?.relative_to(self.anchor)?.0;
        if local.0.map(i64::from) != trial.feet {
            return Err("collision recovery disagrees with action".into());
        }
        Ok((contacts, trial))
    }
}

fn offsets() -> Vec<Point> {
    let far = 4096 * METRE + 1;
    let mut out = vec![[-REGION - 1, -1, -REGION + 1], [far, -far, far]];
    for corner in 0..8 {
        out.push(std::array::from_fn(|axis| {
            if corner & (1 << axis) == 0 {
                -WORLD_LIMIT + REGION + 1
            } else {
                WORLD_LIMIT - REGION - 1
            }
        }));
    }
    out
}

pub(super) fn compare(save: &Save) -> Result<Value> {
    let rig = Rig::read(ASSET)?;
    let mut reference = Placement::new([0; 3])?;
    let offsets = offsets();
    let mut copies = offsets
        .iter()
        .copied()
        .map(Placement::new)
        .collect::<Result<Vec<_>>>()?;
    let mut boundaries = 0_u64;
    let mut samples = 0_u64;
    let mut penetrating = 0_u64;
    replay(save, |hunt, t| {
        let local = hunt.guardian_pose();
        reference.update(&rig, &local)?;
        for placed in &mut copies {
            placed.update(&rig, &local)?;
        }
        boundaries += 1;
        for (slot, m) in hunt.state().members.iter().enumerate() {
            if m.hp == 0 {
                continue;
            }
            let walk = traveler(m);
            let baseline = reference.observe(walk)?;
            samples += 1;
            penetrating += u64::from(!baseline.1.initial.is_empty());
            for (p, placed) in offsets.iter().zip(&copies) {
                let (contacts, travel) = placed.observe(walk)?;
                if contacts != baseline.0 {
                    return Err(format!(
                        "contact mismatch at boundary {t}, slot {slot}, anchor {p:?}"
                    ));
                }
                if travel != baseline.1 {
                    return Err(format!(
                        "movement mismatch at boundary {t}, slot {slot}, anchor {p:?}"
                    ));
                }
            }
        }
        Ok(())
    })?;
    if samples == 0 {
        return Err("no live encounter samples to compare".into());
    }
    Ok(json!({
        "version":1,"model":"bellback","end":save.tick,"state":save.state,"trace":save.trace,
        "anchors_grid_units":offsets, "living_boss_boundaries":boundaries,
        "reference_seat_samples":samples, "reference_penetrations":penetrating,
        "matched_translations":samples * offsets.len() as u64,
        "matched_penetrations":penetrating * offsets.len() as u64
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserve_recorded_contacts_and_pushes_at_all_ten_anchors() {
        let report = compare(&crate::sample(1).unwrap()).unwrap();
        assert_eq!(report["matched_translations"], 14240);
        assert_eq!(report["matched_penetrations"], 3220);
        let anchors = offsets();
        assert_eq!(anchors.len(), 10);
        let cells = anchors
            .iter()
            .skip(2)
            .map(|&p| Position::split(p).unwrap().region.map(i32::signum))
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(cells.len(), 8);
    }

    #[test]
    fn all_corrected_positions_survive_each_world_translation() {
        let report = compare(&crate::sample(2).unwrap()).unwrap();
        assert_eq!(report["matched_translations"], 14280);
        assert_eq!(report["reference_penetrations"], 0);
        assert_eq!(report["matched_penetrations"], 0);
        let seam = Placement::new([-1, 0, 1]).unwrap();
        assert!(seam.absolute([i64::from(i32::MAX) + 1, 0, 0]).is_err());
    }

    #[test]
    fn reject_a_foot_above_the_world_and_a_capsule_crossing_its_side() {
        let p = Placement::new([WORLD_LIMIT - 1, 0, 0]).unwrap();
        let mut w = Walk {
            feet: [1, 0, 0],
            radius: 1,
            height: 2,
            delta: [0; 3],
            escape: 0,
        };
        assert!(p.observe(w).is_err());
        w.feet[0] = 0;
        assert!(p.observe(w).is_err());
        w.feet[0] = -1;
        assert_eq!(p.observe(w).unwrap().1.feet, w.feet);
    }
}
