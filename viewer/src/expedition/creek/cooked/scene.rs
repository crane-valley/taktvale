//! Editable data in a TVFC site. Tables preserve key order and the authored walk order.
use super::super::scene::{Camp, Forest, Prop, Scene, Shot, Sky, Stop, Stream};
use crate::forest_pack::fields::{Reader, Writer};
use anyhow::{Result, ensure};
use std::collections::BTreeMap;

pub(super) fn write(w: &mut Writer, s: &Scene) -> Result<()> {
    w.word(s.version);
    w.word(s.seed);
    let sky = &s.sky;
    w.name(&sky.probe)?;
    w.floats(sky.sun_degrees);
    w.floats([
        sky.sun_power,
        sky.sky_power,
        sky.haze,
        sky.exposure,
        sky.leaf_transmission,
    ]);
    let water = s.creek;
    w.floats([water.width, water.ripple, water.flow, water.absorption]);
    w.floats([s.forest.fir, s.forest.undergrowth, s.forest.moss]);
    let camp = s.camp;
    w.floats(camp.position);
    w.floats([camp.yaw, camp.flame, camp.lantern]);
    w.floats(camp.canvas);
    w.byte(s.landmarks.len().try_into()?);
    for (name, p) in &s.landmarks {
        w.name(name)?;
        w.name(&p.model)?;
        w.floats(p.position);
        w.floats([p.yaw, p.scale, p.offset, p.roll]);
    }
    w.byte(s.cameras.len().try_into()?);
    for (name, c) in &s.cameras {
        w.name(name)?;
        w.floats(c.eye);
        w.floats(c.aim);
        w.floats([c.focal, c.aperture_mm]);
    }
    w.byte(s.walk.len().try_into()?);
    for k in &s.walk {
        w.word(k.tick);
        w.floats(k.position);
        w.floats([k.height]);
        w.floats(k.aim);
    }
    Ok(())
}

pub(super) fn read(r: &mut Reader<'_>) -> Result<Scene> {
    let version = r.word()?;
    let seed = r.word()?;
    let probe = r.name()?;
    let sun_degrees = r.floats()?;
    let [sun_power, sky_power, haze, exposure, leaf_transmission] = r.floats()?;
    let [width, ripple, flow, absorption] = r.floats()?;
    let [fir, undergrowth, moss] = r.floats()?;
    let position = r.floats()?;
    let [yaw, flame, lantern] = r.floats()?;
    let canvas = r.floats()?;
    let mut landmarks = BTreeMap::new();
    for _ in 0..r.count(0, 96)? {
        let name = r.name()?;
        ensure!(
            landmarks
                .last_key_value()
                .is_none_or(|(prev, _)| prev < &name),
            "Unordered landmarks"
        );
        let model = r.name()?;
        let position = r.floats()?;
        let [yaw, scale, offset, roll] = r.floats()?;
        landmarks.insert(
            name,
            Prop {
                model,
                position,
                yaw,
                scale,
                offset,
                roll,
            },
        );
    }
    let mut cameras = BTreeMap::new();
    for _ in 0..r.count(1, 24)? {
        let name = r.name()?;
        ensure!(
            cameras
                .last_key_value()
                .is_none_or(|(prev, _)| prev < &name),
            "Unordered cameras"
        );
        let eye = r.floats()?;
        let aim = r.floats()?;
        let [focal, aperture_mm] = r.floats()?;
        cameras.insert(
            name,
            Shot {
                eye,
                aim,
                focal,
                aperture_mm,
            },
        );
    }
    let mut walk = Vec::new();
    for _ in 0..r.count(2, 64)? {
        walk.push(Stop {
            tick: r.word()?,
            position: r.floats()?,
            height: r.floats::<1>()?[0],
            aim: r.floats()?,
        });
    }
    let scene = Scene {
        version,
        seed,
        sky: Sky {
            probe,
            sun_degrees,
            sun_power,
            sky_power,
            haze,
            exposure,
            leaf_transmission,
        },
        creek: Stream {
            width,
            ripple,
            flow,
            absorption,
        },
        forest: Forest {
            fir,
            undergrowth,
            moss,
        },
        camp: Camp {
            position,
            yaw,
            flame,
            lantern,
            canvas,
        },
        landmarks,
        cameras,
        walk,
    };
    scene.validate_values()?;
    Ok(scene)
}
