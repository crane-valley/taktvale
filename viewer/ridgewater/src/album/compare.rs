//! Match a retake against the original tick, subject and occurrence. A
//! one-shot retake need not have the same index in the two albums.
use super::*;
use std::collections::BTreeMap;

type Key = (u32, u64, usize);
fn shots(script: &Script) -> BTreeMap<Key, usize> {
    let mut map = BTreeMap::new();
    let mut order = BTreeMap::<_, usize>::new();
    for (i, cue) in script.cues.iter().enumerate() {
        let count = order.entry((cue.tick, cue.subject)).or_default();
        map.insert((cue.tick, cue.subject, *count), i);
        *count += 1;
    }
    map
}
fn fields(a: &Value, b: &Value, names: &[&'static str]) -> Vec<&'static str> {
    names
        .iter()
        .copied()
        .filter(|&k| !equivalent(&a[k], &b[k], false))
        .collect()
}
pub(super) fn compare(a: &Album, b: &Album) -> Result<Value> {
    let (left, right) = (&a.manifest, &b.manifest);
    ensure!(
        left["record"]["history_sha256"] == right["record"]["history_sha256"]
            && left["record"]["slot"] == right["record"]["slot"],
        "Different view histories. Compare retakes of the same observation"
    );
    let edits = fields(
        &left["camera"],
        &right["camera"],
        &["size", "samples", "shadow_size", "wind", "lighting"],
    );
    let mut matches = Vec::new();
    let mut removed = Vec::new();
    let mut other = shots(&b.script);
    let mut changed = 0;
    for ((tick, subject, occurrence), i) in shots(&a.script) {
        let Some(j) = other.remove(&(tick, subject, occurrence)) else {
            removed.push(i + 1);
            continue;
        };
        let (prev, next) = (&a.frames[i], &b.frames[j]);
        ensure!(
            prev["subject"] == next["subject"],
            "Different subject at tick {tick}"
        );
        let settings = fields(
            &left["camera"]["cues"][i],
            &right["camera"]["cues"][j],
            &["eye_m", "aim_m", "fov_y"],
        );
        let equal = prev["rgba_sha256"] == next["rgba_sha256"] && a.script.size == b.script.size;
        if !equal {
            changed += 1;
        }
        matches.push(
            json!({"tick":tick,"subject":subject,"occurrence":occurrence+1,
            "before":i+1,"after":j+1,"camera_edits":settings,"same_pixels":equal,
            "same_png":prev["png_sha256"]==next["png_sha256"]}),
        );
    }
    matches.sort_by_key(|row| row["before"].as_u64());
    removed.sort_unstable();
    let mut added = other.into_values().map(|i| i + 1).collect::<Vec<_>>();
    added.sort_unstable();
    Ok(
        json!({"ok":true,"history_sha256":left["record"]["history_sha256"],
        "same_observation_file":left["sha256"]==right["sha256"],"same_executable":left["executable_sha256"]==right["executable_sha256"],
        "same_shaders":left["shader"]==right["shader"],"setting_edits":edits,
        "matching_shots":matches.len(),"changed_images":changed,"removed":removed,"added":added,"matches":matches}),
    )
}
