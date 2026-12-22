//! Transfer one verified weapon path back into editable source, then resolve the cues again.
use super::{Files, source};
use anyhow::{Context, Error, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};
use std::path::Path;
use taktvale_action::frontier::{
    Mission,
    crew::{Placement, Recording},
    world::MAX_WORLD_SAVE,
};

type Row = [i64; 4];

#[derive(Deserialize)]
struct Source<'a> {
    #[serde(borrow)]
    weapons: Weapons<'a>,
}
#[derive(Deserialize)]
struct Weapons<'a> {
    #[serde(borrow)]
    light: Swing<'a>,
    #[serde(borrow)]
    heavy: Swing<'a>,
}
#[derive(Deserialize)]
struct Swing<'a> {
    #[serde(borrow)]
    path: &'a RawValue,
}

fn offset(data: &[u8], raw: &RawValue) -> Result<usize> {
    let bytes = raw.get().as_bytes();
    let start = bytes
        .as_ptr()
        .addr()
        .checked_sub(data.as_ptr().addr())
        .context("Expected a borrowed path")?;
    ensure!(
        data.get(start..).is_some_and(|s| s.starts_with(bytes)),
        "Invalid path range"
    );
    Ok(start)
}

fn patch(data: &[u8], heavy: bool, rows: &[Row]) -> Result<Vec<u8>> {
    let source: Source<'_> = serde_json::from_slice(data)?;
    let path = if heavy {
        source.weapons.heavy.path
    } else {
        source.weapons.light.path
    };
    let fields: Vec<[&RawValue; 4]> = serde_json::from_str(path.get())?;
    let mut out = Vec::new();
    let mut cursor = 0;
    if fields.len() == rows.len() {
        // Use the source slices so equal numbers elsewhere and artist formatting stay untouched.
        for (numbers, row) in fields.iter().zip(rows) {
            for (number, value) in numbers.iter().zip(row) {
                if number.get().parse::<i64>()? != *value {
                    let start = offset(data, number)?;
                    out.extend_from_slice(&data[cursor..start]);
                    out.extend_from_slice(value.to_string().as_bytes());
                    cursor = start + number.get().len();
                }
            }
        }
    } else {
        let start = offset(data, path)?;
        out.extend_from_slice(&data[..start]);
        serde_json::to_writer(&mut out, rows)?;
        cursor = start + path.get().len();
    }
    out.extend_from_slice(&data[cursor..]);
    Ok(out)
}

fn paths(original: &Mission, changed: &Mission) -> Result<bool> {
    let heavy = original.weapons.heavy.path != changed.weapons.heavy.path;
    let light = original.weapons.light.path != changed.weapons.light.path;
    ensure!(
        heavy != light,
        "Expected a change to exactly one weapon path"
    );
    let mut check = original.clone();
    if heavy {
        check
            .weapons
            .heavy
            .path
            .clone_from(&changed.weapons.heavy.path);
    } else {
        check
            .weapons
            .light
            .path
            .clone_from(&changed.weapons.light.path);
    }
    ensure!(
        check == *changed,
        "The strike study also changed the mission"
    );
    Ok(heavy)
}

pub(super) fn apply(files: &mut Files, dir: &Path) -> Result<Value> {
    let project = source::compile(files)?;
    let tape = |name: &str| {
        Recording::read(&source::read(&dir.join(name), MAX_WORLD_SAVE)?)
            .with_context(|| format!("Cannot read {name}"))
    };
    let before = tape("before.json")?;
    ensure!(
        before == project.take.recording,
        "Study does not start from this project guide"
    );
    let after = tape("after.json")?;
    let Recording::Placed(edited) = &after else {
        anyhow::bail!("Expected a placed after.json");
    };
    let world = edited.verify().map_err(Error::msg)?;
    let origin = Placement {
        anchor: world.anchor(),
        first_tick: world.first_tick(),
    };
    ensure!(
        project.take.placement == Some(origin),
        "Study changed the world placement"
    );
    let (original, variant) = (before.local(), after.local());
    ensure!(
        variant.tick <= original.tick
            && (variant.tick == original.tick || world.game().finished())
            && original
                .lanes
                .iter()
                .zip(&variant.lanes)
                .all(|(source, new)| source.starts_with(new)),
        "The study must replay the original commands through the shared end"
    );
    let heavy = paths(&original.mission, &variant.mission)?;
    let verb = if heavy { "heavy" } else { "light" };
    let rows = if heavy {
        &variant.mission.weapons.heavy.path
    } else {
        &variant.mission.weapons.light.path
    };
    let new_bytes = patch(&files["mission.json"], heavy, rows)?;
    let old = Mission::read(&files["mission.json"]).map_err(Error::msg)?;
    let new = Mission::read(&new_bytes).map_err(Error::msg)?;
    ensure!(
        paths(&old, &new)? == heavy && new.weapons == variant.mission.weapons,
        "Path edit changed on import"
    );
    files.insert("mission.json", new_bytes);
    Ok(
        json!({"pointer":format!("/weapons/{verb}/path"),"source_trace":original.trace,
        "fixed_inputs":{"boundary":variant.tick,"trace":variant.trace,"world":edited.summary()}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserve_the_source_around_the_selected_path() -> Result<()> {
        let input =
            br#"{ "weapons": { "heavy": {"path":[[1,2,3,4]]}, "light":{"path":[[1,2,3,4]]} } }"#;
        let new = patch(input, false, &[[1, -200, 3, 4]])?;
        assert_eq!(
            &new,
            br#"{ "weapons": { "heavy": {"path":[[1,2,3,4]]}, "light":{"path":[[1,-200,3,4]]} } }"#
        );
        let resized = patch(&new, true, &[[1, 2, 3, 4], [1, 3, 5, 6]])?;
        assert_eq!(&resized,br#"{ "weapons": { "heavy": {"path":[[1,2,3,4],[1,3,5,6]]}, "light":{"path":[[1,-200,3,4]]} } }"#);
        Ok(())
    }

    #[test]
    fn reject_additional_mission_edits() {
        let src = Mission::read(&source::example()["mission.json"]).unwrap();
        assert!(paths(&src, &src).is_err());
        let mut change = src.clone();
        change.weapons.light.path[0][2] += 1;
        assert!(!paths(&src, &change).unwrap());
        change.weapons.heavy.path[0][2] += 1;
        assert!(paths(&src, &change).is_err());
        change.weapons.light.path[0][2] -= 1;
        change.boss.health += 1;
        assert!(paths(&src, &change).is_err());
    }
}
