//! Source templates for the two routes through the Beacon Road.
use super::*;
use crate::frontier::{Hill, PropKind, SAMPLE};

pub const MANIFEST: &[u8] = include_bytes!("../../../examples/beacon-road.json");

fn mirror(p: &mut [i32; 2], axis: usize) {
    p[axis] = -p[axis];
}

fn reflect(m: &mut Mission, axis: usize) {
    for p in &mut m.spawn {
        mirror(p, axis);
    }
    for p in &mut m.land.sites {
        mirror(&mut p.at, axis);
    }
    for p in &mut m.land.props {
        mirror(&mut p.at, axis);
    }
    for p in &mut m.land.hills {
        mirror(&mut p.at, axis);
    }
    if axis == 1 {
        m.land.river_z = -m.land.river_z;
    }
}

pub fn templates() -> Result<Vec<Mission>> {
    let mut spark = Mission::read(SAMPLE.as_bytes())?;
    spark.boss.health = 525;
    spark.ticks = 3600;

    let mut ford = spark.clone();
    ford.land.seed = 75905;
    ford.land.river_z = 9;
    ford.land.half_width = 6;
    ford.costs.fire = [4, 2];
    ford.chill_ticks = 36;
    ford.boss.health = 820;
    ford.boss.moves.rotate_right(1);
    reflect(&mut ford, 0);

    let mut quarry = spark.clone();
    quarry.land.seed = 20841;
    quarry.costs.gear = [2, 4];
    quarry.chill_ticks = 30;
    quarry.boss.health = 930;
    quarry.boss.moves.rotate_left(1);
    quarry.land.river_z = -22;
    for p in &mut quarry.land.props {
        if p.kind == PropKind::Maple {
            p.kind = PropKind::Pine
        }
    }
    quarry.land.hills.push(Hill {
        at: [29, 20],
        radius: 22,
        rise_cm: 890,
    });
    reflect(&mut quarry, 1);

    let mut crown = spark.clone();
    crown.land.seed = 807291;
    crown.costs.gear = [3, 3];
    crown.costs.fire = [3, 3];
    crown.boss.health = 1500;
    crown.ticks = 4800;
    crown.land.hills.push(Hill {
        at: [53, 14],
        radius: 33,
        rise_cm: 1300,
    });
    crown.land.river_z = 1;
    crown.land.half_width = 9;
    reflect(&mut crown, 0);
    reflect(&mut crown, 1);
    Ok(vec![spark, ford, quarry, crown])
}
