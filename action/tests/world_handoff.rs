use serde_json::{Value, json};
use std::{
    env, fs,
    path::Path,
    process::{Command, Stdio},
};
use taktvale_action::{
    frontier::{
        Button, Input, Journal, Mission, SAMPLE, Stage,
        world::{Clock, WorldJournal, WorldSave},
    },
    space3::{LIMIT, METRE, Position, REGION, WorldAnchor, WorldTick},
};

fn placed(mission: Mission, origin: [i64; 3]) -> WorldJournal {
    WorldJournal::new(
        Journal::new(mission).unwrap(),
        WorldAnchor::new(Position::new(origin).unwrap()),
        WorldTick((1_u64 << 53) - 2),
    )
    .unwrap()
}

#[test]
fn replay_matches_continuous_travel_and_both_sides_of_the_frozen_valley() {
    let mut world = placed(
        Mission::read(SAMPLE.as_bytes()).unwrap(),
        [-LIMIT + 10000 * REGION - 1, -17, LIMIT - 10000 * REGION + 1],
    );
    // Derive the oracle from the four independently placed positions and
    // the actual admitted events. Do not use the writer's region function.
    let locate = |world: &WorldJournal| {
        let points = world.valley_positions().unwrap().map(Position::world);
        let address = [0, 2].map(|axis| {
            let sum: i128 = points.iter().map(|p| i128::from(p[axis])).sum();
            sum.div_euclid(4 * 32 * 4096) as i64
        });
        (address, world.game().state().stage == Stage::Encounter)
    };
    let mut expected = vec![];
    while !world.game().finished() {
        let before = locate(&world);
        let trace = world.game().trace();
        let commands = world.game().scripted();
        let events = world.step(commands).unwrap();
        let after = locate(&world);
        if before != after {
            let game = world.game();
            expected.push((
                game.state().tick,
                before,
                after,
                trace,
                commands,
                events,
                game.report(),
                game.wildlife().digest(),
                json!(game.hunt().state()),
            ));
        }
    }
    assert_eq!(world.game().state().stage, Stage::Won);
    assert!(expected.len() > 3);
    let end = world.save().unwrap();
    let all = expected.iter().map(|item| item.0).collect::<Vec<_>>();
    assert!(all.contains(&901) && all.contains(&3252));
    for (i, (boundary, from, to, trace, commands, events, run, wildlife, encounter)) in
        expected.into_iter().enumerate()
    {
        let report = end.handoff(boundary).unwrap();
        assert_eq!(report.index.first, Some(all[0]));
        assert_eq!(report.index.count as usize, all.len());
        assert_eq!(report.index.next, all.get(i + 1).copied());
        assert_eq!(report.index.previous, i.checked_sub(1).map(|n| all[n]));
        let before = report.before.unwrap();
        let after = report.after;
        assert_eq!(before.boundary, boundary - 1);
        assert_eq!(before.run["trace"], trace);
        assert_eq!(before.generation, 1 + i as u32);
        assert_eq!(after.generation, before.generation + 1);
        assert_eq!(before.region.cell, from.0);
        assert_eq!(after.region.cell, to.0);
        assert_eq!(before.region.clock == Clock::Encounter, from.1);
        assert_eq!(after.region.clock == Clock::Encounter, to.1);
        assert_eq!(after.run, run);
        assert_eq!(after.wildlife, wildlife);
        assert_eq!(after.encounter, encounter);
        assert_eq!(report.commands, Some(commands));
        assert_eq!(report.events, Some(events));
        let receipt = report.transfer.unwrap();
        assert_eq!(receipt.writer, after.writer);
        assert_eq!(receipt.tip, after.tip);
        assert_eq!(
            receipt.world_tick,
            (world.first_tick().0 + u64::from(boundary)).to_string()
        );
        match boundary {
            901 => assert_eq!(after.clocks, [901, 0]),
            3252 => {
                assert_eq!(before.clocks, [901, 2350]);
                assert_eq!(after.clocks, [901, 2351]);
                assert_eq!(before.positions, after.positions);
            }
            _ => assert_ne!(from.0, to.0),
        }
    }
}

fn party(dir: &Path, args: &[&str], ok: bool) -> Value {
    let response = Command::new(env!("CARGO_BIN_EXE_taktvale-party"))
        .current_dir(dir)
        .args(["frontier", "regions"])
        .args(args)
        .output()
        .unwrap();
    assert_eq!(response.status.success(), ok, "{response:?}");
    let report: Value = serde_json::from_slice(&response.stdout).unwrap();
    assert_eq!(report["ok"], ok);
    report
}

#[test]
fn independent_processes_confirm_one_step_of_a_deployed_recording() {
    use taktvale_action::frontier::{Deployment, Supplies};
    let mut mission = Mission::read(SAMPLE.as_bytes()).unwrap();
    mission.format = 2;
    mission.deployment = Some(Deployment {
        dispatch: "d".repeat(64),
        supplies: Supplies {
            timber: 2,
            stone: 0,
            berries: 9,
        },
    });
    let mut world = placed(mission, [9 * METRE - 1, 0, 0]);
    let dir = env::temp_dir().join(format!("taktvale-regions-cli-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let seed = serde_json::to_vec(&world.save().unwrap()).unwrap();
    fs::write(dir.join("seed"), &seed).unwrap();
    let mut commands = [Input::default(); 4];
    commands[0].x = 1;
    commands[3].button = Button::Heavy;
    world.step(commands).unwrap();
    let candidate = world.save().unwrap();
    world.step(Default::default()).unwrap();
    let full = world.save().unwrap();
    fs::write(dir.join("complete"), serde_json::to_vec(&full).unwrap()).unwrap();
    let start = party(&dir, &["create", "host", "seed"], true);
    let writer = start["active"]["writer"].as_str().unwrap();
    let tip = start["active"]["tip"].as_str().unwrap();
    let staged = party(
        &dir,
        &["advance", "host", writer, tip, "2", "--tape", "complete"],
        true,
    );
    assert_eq!(staged["active"], start["active"]);
    assert_eq!(staged["pending"]["boundary"], 1);
    party(&dir, &["export", "host", "confirmed"], true);
    assert_eq!(fs::read(dir.join("confirmed")).unwrap(), seed);
    party(&dir, &["offer", "host", "offer"], true);
    assert_eq!(
        WorldSave::read(&fs::read(dir.join("offer")).unwrap()).unwrap(),
        candidate
    );
    let response = Command::new(env!("CARGO_BIN_EXE_taktvale"))
        .args(["--read-only", "frontier", "world", "handoff"])
        .stdin(Stdio::from(fs::File::open(dir.join("offer")).unwrap()))
        .output()
        .unwrap();
    assert!(response.status.success(), "{response:?}");
    let report: Value = serde_json::from_slice(&response.stdout).unwrap();
    let destination = report["transfer"]["writer"].as_str().unwrap();
    let hash = report["transfer"]["receipt"].as_str().unwrap();
    let commit = ["commit", "host", destination, "1", hash];
    assert_eq!(party(&dir, &commit, true), party(&dir, &commit, true));
    assert_eq!(
        party(&dir, &["advance", "host", writer, tip, "2"], false)["message"],
        "stale_writer"
    );
    let current = party(&dir, &["inspect", "host"], true);
    assert_eq!(current["active"], report["after"]);
    let next = current["active"]["tip"].as_str().unwrap();
    let result = party(
        &dir,
        &[
            "advance",
            "host",
            destination,
            next,
            "2",
            "--tape",
            "complete",
        ],
        true,
    );
    assert_eq!(
        result["active"]["run"]["survey"]["settlement"]["berries"],
        9
    );
    party(&dir, &["export", "host", "final"], true);
    assert_eq!(
        fs::read(dir.join("final")).unwrap(),
        serde_json::to_vec(&full).unwrap()
    );
    fs::remove_dir_all(dir).unwrap();
}
