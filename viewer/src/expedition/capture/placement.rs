//! Strict comparison of two renderings at distinct locations in one world.
use super::{CAMERAS, finish, load, measure};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::Path;
use taktvale_action::{room3::Room, space3::Point};

pub fn compare_translated(a: &Path, b: &Path) -> Result<()> {
    let (left, right) = (load(a)?, load(b)?);
    let translation = check(&left, &right)?;
    let mut result = measure(a, b, &left, &right, false, &CAMERAS)?;
    result["translation"] = translation;
    finish(result)
}

// Both manifests have already been replayed and checked against their
// recorded cameras. Only a recognized local artwork frame can be shared.
fn check(left: &Value, right: &Value) -> Result<Value> {
    let scene = |v: &Value| -> Result<Room> { Ok(Room::read(&serde_json::to_vec(&v["scene"])?)?) };
    let (src, dst) = (scene(left)?, scene(right)?);
    let spawn = dst.initial().body.feet();
    let shift = spawn.delta_from(src.initial().body.feet()).0;
    ensure!(
        shift != [0; 3] && src.relocated(spawn)?.scene() == dst.scene(),
        "Expected one nonzero translation of the same room and route"
    );
    ensure!(
        left["frame"]["tick"] == right["frame"]["tick"],
        "Different capture ticks"
    );
    for manifest in [left, right] {
        ensure!(
            manifest.get("translated_art").is_some() || manifest["origin"] == json!([0, 0, 0]),
            "The shifted room needs a capture with its local artwork"
        );
    }
    let from: Point = serde_json::from_value(left["origin"].clone())?;
    let to: Point = serde_json::from_value(right["origin"].clone())?;
    ensure!(
        (0..3).all(|i| from[i].checked_add(shift[i]) == Some(to[i])),
        "View origins did not follow the room"
    );
    let (mut a, mut b) = (src.initial(), dst.initial());
    for &input in src.inputs() {
        let (next, mut events) = src
            .step(a, input)
            .with_context(|| format!("Source tick {}", a.tick))?;
        let (placed, observed) = dst
            .step(b, input)
            .with_context(|| format!("Placed tick {}", b.tick))?;
        for contact in &mut events.contacts {
            for (value, offset) in contact.at.iter_mut().zip(shift) {
                *value += offset;
            }
        }
        ensure!(
            observed == events
                && next.tick == placed.tick
                && next.lit == placed.lit
                && placed.body.feet().delta_from(next.body.feet()).0 == shift
                && next.body.support() == placed.body.support()
                && next.body.vertical() == placed.body.vertical(),
            "Relative state or events changed at input {}",
            a.tick
        );
        a = next;
        b = placed;
    }
    Ok(json!({
        "translation_units":shift,
        "source_layout":src.layout_id(), "placed_layout":dst.layout_id(),
        "capture_tick":left["frame"]["tick"],"inputs_checked":a.tick
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use taktvale_action::{
        room3::SAMPLE,
        space3::{Displacement, LIMIT},
    };

    #[test]
    fn verify_the_whole_route_even_when_the_camera_is_early() -> Result<()> {
        for (sample, art) in [
            (SAMPLE, "lantern_tor"),
            (include_str!("../../../scenes/lotus.json"), "lotus_crossing"),
        ] {
            let base = Room::read(sample.as_bytes())?;
            let offset = Displacement([-LIMIT + 1_000_001, LIMIT - 1_000_002, -1]);
            let dest =
                base.relocated(base.initial().body.feet().checked_offset(offset).unwrap())?;
            let a = json!({"scene":base.scene(), "frame":{"tick":1}, "origin":[0,0,0]});
            let b = json!({"scene":dest.scene(), "frame":{"tick":1}, "origin":offset.0,"translated_art":art});
            assert_eq!(check(&a, &b)?["inputs_checked"], base.inputs().len());
            assert_eq!(
                check(&b, &a)?["translation_units"],
                json!(offset.0.map(|d| -d))
            );
            assert!(check(&a, &a).is_err());
            for (pointer, value) in [
                (
                    "/scene/route/1/ticks",
                    json!(base.scene().route[1].ticks + 1),
                ),
                ("/scene/return_y", json!(dest.scene().return_y - 1)),
                ("/frame/tick", json!(2)),
                ("/origin/2", json!(0)),
            ] {
                let mut edited = b.clone();
                *edited.pointer_mut(pointer).unwrap() = value;
                assert!(check(&a, &edited).is_err(), "{pointer}");
            }
            let mut old = b;
            old.as_object_mut().unwrap().remove("translated_art");
            assert!(check(&a, &old).is_err());
        }
        Ok(())
    }
}
