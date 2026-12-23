use super::*;
use crate::frontier::campaign::{
    Progress,
    outline::{self, LAST_BELL},
};

fn changed(f: impl FnOnce(&mut Value)) -> Built<Book> {
    let mut source: Value = serde_json::from_slice(LAST_BELL).unwrap();
    f(&mut source);
    outline::compose(&serde_json::to_vec(&source).unwrap())
}

#[test]
fn two_sweeps_keep_their_own_geometry_and_timing() {
    let book = outline::compose(LAST_BELL).unwrap();
    let first = &book.templates()[1];
    let next = &book.templates()[2];
    assert_eq!(first.rules, 3);
    assert_eq!(first.boss.moves, next.boss.moves);
    assert_ne!(first.boss.health, next.boss.health);
    let [_, slow, fast, _] = first.boss.moves.as_slice() else {
        panic!()
    };
    assert_eq!(slow.kind, Pattern::Sweep);
    assert_eq!(fast.kind, slow.kind);
    assert_eq!([slow.windup, fast.windup], [72, 21]);
    assert_eq!([slow.reach, fast.reach], [17818, 12288]);
    assert_eq!(first.weapons.light.path[0], [1, -4915, 3604, 5816]);
    assert_eq!(first.weapons.heavy.cost, 34);
    let plan = first.boss.phases.as_ref().unwrap();
    assert_eq!(plan.opening, [0, 1]);
    assert_eq!(plan.shifts[0].cycle, [3, 2]);
    assert_eq!(plan.shifts[1].cycle, [2, 1, 0]);
    let restored = Book::read_project(&serde_json::to_vec(&book.project()).unwrap()).unwrap();
    assert_eq!(book.id(), restored.id());
    let report = Progress::new(&restored).check().unwrap();
    assert_eq!(report["completed_paths"], 2, "{}", report["paths"]);
}

#[test]
fn an_editor_rename_does_not_invalidate_a_delivered_seal() {
    let book = outline::compose(LAST_BELL).unwrap();
    let renamed = changed(|s| {
        s["encounters"][0]["id"] = "bronze-bell".into();
        for i in 1..=2 {
            s["chapters"][i]["encounter"] = "bronze-bell".into();
        }
        let g = &mut s["encounters"][0];
        g["moves"][3]["id"] = "wave".into();
        g["phases"]["shifts"][0]["cycle"][0] = "wave".into();
    })
    .unwrap();
    assert_eq!(renamed.id(), book.id());
    let checkpoint = Progress::new(&book)
        .rehearse("rope")
        .unwrap()
        .progress
        .encode();
    let restored = Progress::read(&renamed, &checkpoint)
        .unwrap()
        .rehearse("tide")
        .unwrap();
    let full = Progress::new(&book).rehearse("rope,tide").unwrap();
    assert_eq!(restored.progress.encode(), full.progress.encode());
    assert_eq!(restored.report["complete"], true);
    let modified = changed(|s| s["encounters"][0]["moves"][1]["windup"] = json!(73)).unwrap();
    assert!(Progress::read(&modified, &checkpoint).is_err());
}

#[test]
fn cycles_use_local_names_and_phases_must_fit_each_chapter() {
    let reject = |pointer: &str, value: Value, expected: &str| {
        let failure = changed(|s| *s.pointer_mut(pointer).unwrap() = value)
            .err()
            .unwrap();
        assert_eq!(failure.field, expected, "{pointer} {}", failure.code);
    };
    for (p, v) in [
        ("/encounters/0/id", json!("spark")),
        ("/encounters/0/base", json!("bronze-tide")),
        ("/encounters/0/moves/0/windup", json!(0)),
        ("/encounters/0/moves/1/reach_cm", json!(1201)),
        ("/encounters/0/moves/2/id", json!("long-arc")),
        ("/encounters/0/moves/3/radius_cm", json!(-1)),
        ("/encounters/0/phases/opening/0", json!("crash")),
        ("/encounters/0/phases/shifts/1/at_hp", json!(1240)),
        ("/encounters/0/phases/shifts/1/cycle", json!([])),
        ("/encounters/0/light/path_cm/0/0", json!(2)),
        ("/encounters/0/light/path_cm/1/1", json!(-401)),
        ("/encounters/0/light/path_cm/2/2", json!(601)),
        ("/encounters/0/light/path_cm/3/3", json!(-2)),
        ("/encounters/0/light/cost", json!(101)),
    ] {
        reject(p, v, p);
    }
    reject(
        "/chapters/2/health",
        json!(1240),
        "/encounters/0/phases/shifts/0/at_hp",
    );
    reject(
        "/encounters/0/phases/shifts/0/cycle/0",
        json!("toll"),
        "/encounters/0/moves/3/id",
    );
    assert_eq!(
        changed(|s| s["chapters"][1]["shift"] = json!({"at_hp":10,"cycle":["sweep"]}))
            .err()
            .unwrap()
            .code,
        "use_encounter_phases"
    );
}

#[test]
fn named_boundaries_match_the_recorded_party_and_collision_probes() {
    let (book, report) = outline::review(LAST_BELL).unwrap();
    let start = Progress::new(&book).rehearse("rope").unwrap().progress;
    assert!(report["trials"][0].get("attacks").is_none());
    for (i, id) in [(1, "tide"), (2, "kiln")] {
        let world = start.start(id).unwrap();
        let mut game = frontier::Game::new(world.game().mission().clone()).unwrap();
        let trial = &report["trials"][i];
        assert_eq!(trial["id"], id);
        let mut active = [None; 4];
        let mut hit = [None; 4];
        let mut counts = [[0_u32; 4]; 4];
        while !game.finished() {
            let (_, checks) = game.inspect(game.scripted()).unwrap();
            let boundary = game.state().tick;
            for c in checks
                .iter()
                .filter(|c| c.candidate.attacker == hunt::ADVERSARY)
            {
                let slot = game.hunt().state().boss.cast.unwrap().index as usize;
                active[slot].get_or_insert(boundary);
                if c.result == hunt::Decision::Hit {
                    hit[slot].get_or_insert(boundary);
                    counts[slot][c.candidate.target as usize] += 1;
                }
            }
        }
        for j in 0..4 {
            let row = &trial["attacks"][j];
            assert_eq!(row["first_active"], json!(active[j]));
            assert_eq!(row["first_hit"], json!(hit[j]));
            assert_eq!(row["hits_by_seat"], json!(counts[j]));
        }
        assert_eq!(trial["trace"], game.report()["trace"]);
    }
}

#[test]
fn simple_cycles_wrap_and_a_late_move_can_remain_unseen() {
    let mut draft: Value = serde_json::from_slice(LAST_BELL).unwrap();
    let foe = &mut draft["encounters"][0];
    foe.as_object_mut().unwrap().remove("phases");
    foe["moves"].as_array_mut().unwrap().truncate(2);
    draft["chapters"][2]["health"] = json!(1);
    let (book, report) = outline::review(&serde_json::to_vec(&draft).unwrap()).unwrap();
    assert_eq!(book.templates()[1].rules, 2);
    let tide = &report["trials"][1]["attacks"];
    for i in 0..2 {
        assert!(tide[i]["casts_by_phase"][0].as_u64().unwrap() > 1);
    }
    let unseen = &report["trials"][2]["attacks"][1];
    assert_eq!(unseen["id"], "long-arc");
    assert_eq!(unseen["casts_by_phase"], json!([0, 0, 0, 0, 0]));
    assert_eq!(unseen["hits_by_seat"], json!([0, 0, 0, 0]));
    for key in ["first_cast", "first_active", "first_hit"] {
        assert_eq!(unseen.get(key), Some(&Value::Null));
    }
}
