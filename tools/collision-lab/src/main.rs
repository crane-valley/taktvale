//! Diagnose intersections with a logical Bellback rig by replaying a verified journal.
mod anchors;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env,
    fs::File,
    io::{Read, Write},
    path::Path,
    process::ExitCode,
};
use taktvale_action::{
    frontier::{Journal, MAX_SAVE, Save, Stage, compose},
    hunt::{
        Hunt, Member,
        guardian::{self, ASSET},
    },
};
use taktvale_compound::{Result, Rig, Walk, World};

fn sample(rules: u8) -> Result<Save> {
    let mut b = compose::example()?;
    b.mission.rules = rules;
    if rules == 1 {
        b.mission.boss.health = 470;
    }
    Ok(compose::compose(b.mission, &b.sheet)
        .map_err(|e| e.code)?
        .save)
}

fn read(path: &Path) -> Result<Save> {
    let f = File::open(path).map_err(|e| e.to_string())?;
    if !f.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("expected a regular file".into());
    }
    let mut bytes = Vec::new();
    f.take(MAX_SAVE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ok(Save::read(&bytes)?)
}

fn traveler(m: &Member) -> Walk {
    guardian::traveler(m.body.feet().world())
}

fn trial(source: &Save, end: u32) -> Result<Save> {
    source.verify()?;
    if source.mission.rules != 1 || end > source.tick {
        return Err("expected a rules 1 recording and an existing boundary".into());
    }
    let mut mission = source.mission.clone();
    mission.rules = 2;
    let mut log = Journal::new(mission)?;
    for t in 0..end {
        log.step(source.at(t)?)?;
    }
    Ok(log.save())
}

fn snapshot(h: &Hunt) -> Value {
    let walks: Vec<_> = h
        .state()
        .members
        .iter()
        .enumerate()
        .filter(|(_, m)| m.hp > 0)
        .map(|(i, m)| json!({"id":format!("seat-{i}"),"walk":traveler(m)}))
        .collect();
    json!({"version":1,"pose":h.guardian_pose(),"walks":walks})
}

#[derive(Default)]
struct Summary {
    boundaries: u32,
    samples: u32,
    overlaps: u32,
    head: u32,
    cleared: u32,
    trapped: u32,
    by_shape: BTreeMap<String, u32>,
    first_head: Option<Value>,
    peak_head: Option<Value>,
    max_margin: i64,
    head_ranges: Vec<(usize, u32, u32)>,
    last: [Option<usize>; 4],
}

fn range(stats: &mut Summary, slot: usize, t: u32) {
    if let Some(i) = stats.last[slot]
        && stats.head_ranges[i].2 + 1 == t
    {
        stats.head_ranges[i].2 = t;
    } else {
        stats.last[slot] = Some(stats.head_ranges.len());
        stats.head_ranges.push((slot, t, t));
    }
}

fn audit_boundary(h: &Hunt, t: u32, stats: &mut Summary, rig: &Rig, w: &mut World) -> Result<()> {
    w.place("guardian", rig, &h.guardian_pose())?;
    stats.boundaries += 1;
    for (slot, m) in h.state().members.iter().enumerate() {
        if m.hp == 0 {
            continue;
        }
        stats.samples += 1;
        let walk = traveler(m);
        let q = w.probe(walk.capsule()?)?;
        let mut margin = 0;
        let mut overlap = false;
        for c in q.contacts {
            if c.response != taktvale_compound::Response::Block || c.tangent {
                continue;
            }
            overlap = true;
            if c.part == "head" {
                margin = margin.max(c.radius_sum - c.distance_floor);
            }
            *stats.by_shape.entry(c.key.shape).or_default() += 1;
        }
        if overlap {
            stats.overlaps += 1;
        }
        if margin == 0 {
            continue;
        }
        stats.head += 1;
        range(stats, slot, t);
        let travel = w.walk(walk)?;
        if travel.trapped {
            stats.trapped += 1;
        } else {
            let second = w.walk(Walk {
                feet: travel.feet,
                ..walk
            })?;
            if !second.initial.is_empty() {
                return Err("escape left a penetration".into());
            }
            stats.cleared += 1;
        }
        if stats.first_head.is_none() || margin > stats.max_margin {
            let row = json!({"boundary":t,"slot":slot,"feet":walk.feet,
                "head_margin_upper_units":margin,"trial":travel});
            stats.first_head.get_or_insert_with(|| row.clone());
            stats.peak_head = Some(row);
            stats.max_margin = margin;
        }
    }
    Ok(())
}

fn replay(save: &Save, mut at: impl FnMut(&Hunt, u32) -> Result<()>) -> Result<()> {
    save.verify()?;
    let mut log = Journal::new(save.mission.clone())?;
    for t in 0..=save.tick {
        if t > 0 {
            log.step(save.at(t - 1)?)?;
        }
        let game = log.game();
        if game.state().stage == Stage::Encounter && game.hunt().state().boss.hp > 0 {
            at(game.hunt(), t)?;
        }
    }
    if log.save() != *save {
        return Err("diagnostic replay diverged".into());
    }
    Ok(())
}

fn study(save: &Save, frame: Option<u32>) -> Result<Value> {
    if frame.is_some_and(|n| n > save.tick) {
        return Err("frame past end".into());
    }
    let rig = Rig::read(ASSET)?;
    let mut world = World::default();
    let mut stats = Summary::default();
    let mut captured = None;
    replay(save, |hunt, t| {
        if let Some(f) = frame {
            if f == t {
                captured = Some(snapshot(hunt));
            }
            Ok(())
        } else {
            audit_boundary(hunt, t, &mut stats, &rig, &mut world)
        }
    })?;
    if frame.is_some() {
        return captured.ok_or_else(|| "expected a live encounter boundary".into());
    }
    let total = stats.head_ranges.len();
    stats.head_ranges.truncate(64);
    Ok(
        json!({"version":1,"model":"bellback","end":save.tick,"state":save.state,"trace":save.trace,
        "living_boss_boundaries":stats.boundaries,"standing_seat_samples":stats.samples,
        "overlapping_seat_samples":stats.overlaps,"head_seat_samples":stats.head,
        "cleared_head_trials":stats.cleared,"trapped_head_trials":stats.trapped,"by_shape":stats.by_shape,"first_head":stats.first_head,"peak_head":stats.peak_head,
        "ranges":total,"head_ranges_slot_first_last":stats.head_ranges}),
    )
}

fn run() -> Result<Value> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (src, frame) = match args.as_slice() {
        [op, s] if op == "scan" || op == "anchors" => (s, None),
        [op, s, b] if op == "frame" || op == "trial" => (
            s,
            Some(
                b.to_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or("expected a boundary")?,
            ),
        ),
        _ => {
            return Err(
                "taktvale-collision-lab (scan|anchors) (SAVE|--sample|--legacy) | (frame|trial) SOURCE BOUNDARY"
                    .into(),
            );
        }
    };
    let save = if src == "--sample" {
        sample(2)?
    } else if src == "--legacy" {
        sample(1)?
    } else {
        read(Path::new(src))?
    };
    if args[0] == "trial" {
        Ok(json!(trial(&save, frame.ok_or("expected a boundary")?)?))
    } else if args[0] == "anchors" {
        anchors::compare(&save)
    } else {
        study(&save, frame)
    }
}

fn main() -> ExitCode {
    let result = run().and_then(|out| {
        let mut sink = std::io::stdout().lock();
        serde_json::to_writer(&mut sink, &out).map_err(|e| e.to_string())?;
        sink.write_all(b"\n").map_err(|e| e.to_string())
    });
    if let Err(e) = result {
        eprintln!("{}", json!({"error":e}));
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taktvale_compound::{Pose, Position};

    #[test]
    fn reproduce_both_head_intervals_without_changing_the_journal() {
        let save = sample(1).unwrap();
        let original = save.clone();
        let r = study(&save, None).unwrap();
        assert_eq!(r["head_ranges_slot_first_last"], json!([[0, 935, 1256]]));
        assert_eq!(r["head_seat_samples"], 322);
        assert_eq!(r["cleared_head_trials"], 322);
        assert_eq!(r["trapped_head_trials"], 0);
        for id in ["chin", "skull", "muzzle"] {
            assert_eq!(r["by_shape"][id], 68);
        }
        assert_eq!(r["first_head"]["trial"]["push"], json!([0, 0, 331]));
        assert_eq!(save, original);
        let frame = study(&save, Some(1246)).unwrap();
        let walk: Walk = serde_json::from_value(frame["walks"][0]["walk"].clone()).unwrap();
        let pose: Pose = serde_json::from_value(frame["pose"].clone()).unwrap();
        let mut w = World::default();
        w.place("guardian", &Rig::read(ASSET).unwrap(), &pose)
            .unwrap();
        let travel = w.walk(walk).unwrap();
        assert_eq!(travel.initial.len(), 4);
        assert_eq!(travel.feet, [0, 0, 23024]);
        assert_eq!(
            w.walk(Walk {
                feet: travel.feet,
                ..walk
            })
            .unwrap()
            .initial,
            []
        );
    }

    #[test]
    fn reject_invalid_anchors_and_damaged_histories_even_before_corruption() {
        let mut save = sample(1).unwrap();
        assert!(study(&save, Some(0)).is_err());
        assert!(study(&save, Some(save.tick + 1)).is_err());
        save.lanes[3].pop();
        save.lanes[3].push('?');
        assert!(study(&save, Some(1246)).is_err());
    }

    #[test]
    fn match_space3_coordinates_including_negative_and_far_edges() {
        use taktvale_action::space3;
        let l = space3::LIMIT;
        for x in [
            -l - 1,
            -l,
            -l + 1,
            -space3::REGION - 1,
            -1,
            0,
            1,
            space3::REGION,
            l - 2,
            l - 1,
            l,
        ] {
            let p = [x, -1, -l + 1];
            let old = space3::Position::new(p);
            let current = Position::split(p);
            assert_eq!(old.is_ok(), current.is_ok());
            if let (Ok(a), Ok(b)) = (old, current) {
                assert_eq!(a.region(), b.region);
                assert_eq!(a.local(), b.local);
                assert_eq!(a.world(), b.world().unwrap());
            }
        }
    }

    #[test]
    fn same_recorded_inputs_remove_the_penetration_without_editing_the_source() {
        let source = sample(1).unwrap();
        let corrected = trial(&source, 1256).unwrap();
        assert_eq!(corrected.mission.rules, 2);
        for (old, new) in source.lanes.iter().zip(&corrected.lanes) {
            assert_eq!(&old[..1256], new);
        }
        assert_eq!(
            study(&corrected, None).unwrap()["overlapping_seat_samples"],
            0
        );
        assert_eq!(
            study(&sample(2).unwrap(), None).unwrap()["overlapping_seat_samples"],
            0
        );
        assert!(trial(&corrected, 10).is_err());
        assert!(trial(&source, source.tick + 1).is_err());
        let mut broken = source;
        broken.lanes[0].pop();
        assert!(trial(&broken, 0).is_err());
    }
}
