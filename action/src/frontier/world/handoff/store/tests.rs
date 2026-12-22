use super::*;
use crate::{
    frontier::{Button, Effect, Input, Journal, Mission, SAMPLE, world::WorldJournal},
    publication::faults,
    space3::{METRE, Position, WorldAnchor, WorldTick},
};
use std::{
    env, fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        let dir = env::temp_dir().join(format!(
            "taktvale-region-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn root(&self) -> PathBuf {
        self.0.join("expedition")
    }
    fn bytes(&self) -> Vec<u8> {
        fs::read(self.root().join(NAME)).unwrap()
    }
    fn create(&self, seed: &WorldSave) -> Value {
        create(&self.root(), seed.clone()).unwrap()
    }
    fn advance(&self, state: &Value, tape: &WorldSave) -> io::Result<Value> {
        let active = &state["active"];
        advance(
            &self.root(),
            active["writer"].as_str().unwrap(),
            active["tip"].as_str().unwrap(),
            tape.expedition().tick,
            Some(tape),
        )
    }
    fn confirm(&self, proof: &Receipt) -> io::Result<Receipt> {
        commit(&self.root(), &proof.writer, proof.boundary, &proof.receipt)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

// Two travelers reach for the same timber while crossing east, then
// immediately reverse. The controller uses recorded input, not the guide.
fn circuit(first: u64, alternate: bool) -> (WorldSave, WorldSave) {
    let mut mission = Mission::read(SAMPLE.as_bytes()).unwrap();
    mission.spawn[0] = [3, 14];
    mission.spawn[1] = [3, 15];
    let anchor = WorldAnchor::new(Position::new([3 * METRE - 1, 0, 0]).unwrap());
    let mut world =
        WorldJournal::new(Journal::new(mission).unwrap(), anchor, WorldTick(first)).unwrap();
    let seed = world.save().unwrap();
    let gather = Input {
        x: 1,
        z: 0,
        button: Button::Use,
    };
    let mut input = [gather, gather, Input::default(), Input::default()];
    if alternate {
        input[3].button = Button::Heavy;
    }
    let events = world.step(input).unwrap();
    assert_eq!(events.actions[0].effect, Effect::Gathered);
    assert_eq!(events.actions[1].effect, Effect::Regrowing);
    let back = Input {
        x: -1,
        ..Input::default()
    };
    world
        .step([back, back, Input::default(), Input::default()])
        .unwrap();
    world.step(Default::default()).unwrap();
    (seed, world.save().unwrap())
}

#[test]
fn an_equal_final_owner_cannot_hide_different_transfer_times() {
    let (seed, tape) = circuit(42, false);
    let mut delayed = seed.verify().unwrap();
    delayed.step(Default::default()).unwrap();
    for tick in 0..2 {
        delayed.step(tape.expedition().at(tick).unwrap()).unwrap();
    }
    let end = tape.handoff(3).unwrap().after;
    let later = delayed.save().unwrap().handoff(3).unwrap().after;
    assert_eq!(end.writer, later.writer);
    assert_eq!(end.world_tick, later.world_tick);
    assert_eq!(end.positions, later.positions);
    assert_ne!(end.ownership, later.ownership);
    assert_eq!(end.ownership, tape.handoff(2).unwrap().after.ownership);
    let tmp = Scratch::new();
    tmp.create(&tape);
    let mut forged: Record = serde_json::from_slice(&tmp.bytes()).unwrap();
    forged.ownership = later.ownership;
    forged.digest = forged.checksum();
    fs::write(tmp.root().join(NAME), serde_json::to_vec(&forged).unwrap()).unwrap();
    assert_eq!(
        inspect(&tmp.root()).unwrap_err().to_string(),
        "ownership_mismatch"
    );
}

#[test]
fn staged_camp_and_return_have_one_owner_and_idempotent_receipts() {
    let (seed, tape) = circuit(u64::MAX - 3, false);
    let (_, alternate) = circuit(u64::MAX - 3, true);
    let join = tape.handoff(1).unwrap();
    let east = join.transfer.as_ref().unwrap();
    let west = &tape.handoff(2).unwrap().transfer.unwrap();
    assert_eq!(join.index.count, 2);
    assert_eq!(join.index.next, Some(2));
    assert_eq!(east.writer, "valley/0/0@2");
    assert_eq!(west.writer, "valley/-1/0@3");
    assert!(tape.handoff(3).unwrap().transfer.is_none());

    let tmp = Scratch::new();
    let root = tmp.root();
    let start = tmp.create(&seed);
    assert_eq!(start["active"]["writer"], "valley/-1/0@1");
    let paused = tmp.advance(&start, &tape).unwrap();
    assert_eq!(paused["active"], start["active"]);
    assert_eq!(paused["pending"]["boundary"], 1);
    assert_eq!(paused["active"]["run"]["survey"]["settlement"]["timber"], 0);
    assert_eq!(inspect(&root).unwrap(), paused);

    let data = tmp.bytes();
    let before = tmp.0.join("before");
    export(&root, &before).unwrap();
    assert_eq!(
        fs::read(before).unwrap(),
        serde_json::to_vec(&seed).unwrap()
    );
    assert!(offer(&root, &root.join("invalid")).is_err());
    for name in ["first", "retry"] {
        let proposed = tmp.0.join(name);
        offer(&root, &proposed).unwrap();
        let saved = WorldSave::read(&fs::read(&proposed).unwrap()).unwrap();
        assert_eq!(saved.expedition().tick, 1);
        assert_eq!(saved.handoff(1).unwrap().transfer.as_ref(), Some(east));
        assert!(offer(&root, &proposed).is_err());
    }
    assert_eq!(
        tmp.advance(&start, &tape).unwrap_err().to_string(),
        "handoff_pending"
    );
    assert!(commit(&root, &west.writer, 1, &east.receipt).is_err());
    assert!(tmp.confirm(west).is_err());
    assert!(
        tmp.confirm(&alternate.handoff(1).unwrap().transfer.unwrap())
            .is_err()
    );
    assert_eq!(tmp.bytes(), data);

    assert_eq!(tmp.confirm(east).unwrap(), *east);
    let holding = inspect(&root).unwrap();
    assert_eq!(holding["active"], json!(join.after));
    assert_eq!(
        holding["active"]["run"]["survey"]["settlement"]["timber"],
        2
    );
    assert!(holding["pending"].is_null());
    assert!(offer(&root, &tmp.0.join("no-proposal")).is_err());
    assert_eq!(
        tmp.advance(&start, &tape).unwrap_err().to_string(),
        "stale_writer"
    );
    assert_eq!(
        tmp.advance(&holding, &alternate).unwrap_err().to_string(),
        "prefix_conflict input=0 slot=3"
    );
    let back = tmp.advance(&holding, &tape).unwrap();
    assert_eq!(back["active"], holding["active"]);
    let waiting = tmp.bytes();
    assert_eq!(tmp.confirm(east).unwrap(), *east);
    assert_eq!(waiting, tmp.bytes());
    assert_eq!(tmp.confirm(west).unwrap(), *west);
    let returned = inspect(&root).unwrap();
    assert_eq!(returned["active"]["writer"], west.writer);
    assert!(advance(&root, "valley/-1/0@1", &west.tip, 3, None).is_err());
    assert!(
        advance(
            &root,
            &west.writer,
            start["active"]["tip"].as_str().unwrap(),
            3,
            None
        )
        .is_err()
    );
    let end = tmp.advance(&returned, &tape).unwrap();
    assert_eq!(end["active"]["world_tick"], u64::MAX.to_string());
    assert_eq!(end["active"]["run"]["survey"]["settlement"]["timber"], 2);
    let final_bytes = tmp.bytes();
    assert_eq!(
        advance(
            &root,
            &west.writer,
            end["active"]["tip"].as_str().unwrap(),
            4,
            None
        )
        .unwrap_err()
        .to_string(),
        "world_tick_overflow"
    );
    assert_eq!(tmp.confirm(east).unwrap(), *east);
    assert_eq!(tmp.confirm(west).unwrap(), *west);
    assert_eq!(tmp.bytes(), final_bytes);
    let final_save = tmp.0.join("result");
    export(&root, &final_save).unwrap();
    assert_eq!(
        fs::read(final_save).unwrap(),
        serde_json::to_vec(&tape).unwrap()
    );
}

#[test]
fn interrupted_prepare_and_commit_expose_only_complete_boundaries() {
    let (seed, tape) = circuit(42, false);
    let proof = tape.handoff(1).unwrap().transfer.unwrap();
    for stage in ["partial", "flushed", "verified", "replaced"] {
        let tmp = Scratch::new();
        let start = tmp.create(&seed);
        let root = tmp.root();
        let held = Files::acquire(&root, false).unwrap();
        assert!(tmp.advance(&start, &tape).is_err());
        drop(held);
        faults::install(NAME, stage, None);
        assert!(tmp.advance(&start, &tape).is_err());
        let recovered = inspect(&root).unwrap();
        assert_eq!(recovered["active"], start["active"]);
        if stage == "replaced" {
            assert_eq!(recovered["pending"]["boundary"], 1);
        } else {
            assert_eq!(recovered, start);
            assert!(tmp.confirm(&proof).is_err());
            tmp.advance(&start, &tape).unwrap();
        }
        faults::install(NAME, stage, None);
        assert!(tmp.confirm(&proof).is_err());
        let state = inspect(&root).unwrap();
        assert_eq!(state["active"]["boundary"], u32::from(stage == "replaced"));
        assert_eq!(state["pending"].is_null(), stage == "replaced");
        assert_eq!(tmp.confirm(&proof).unwrap(), proof);
        assert_eq!(inspect(&root).unwrap()["active"]["tip"], proof.tip);
    }
}

#[test]
fn malformed_or_resealed_ownership_never_publishes() {
    let (seed, tape) = circuit(42, false);
    let tmp = Scratch::new();
    let start = tmp.create(&seed);
    let root = tmp.root();
    let path = root.join(NAME);
    let original = tmp.bytes();
    let mut forged: Record = serde_json::from_slice(&original).unwrap();
    for change in [
        "version",
        "writer",
        "phase",
        "truncated",
        "length",
        "checksum",
    ] {
        let bad = match change {
            "truncated" => original[..original.len() - 1].to_vec(),
            "length" => vec![b' '; LIMIT + 1],
            "checksum" => {
                forged.digest = "0".repeat(64);
                serde_json::to_vec(&forged).unwrap()
            }
            _ => {
                forged = serde_json::from_slice(&original).unwrap();
                match change {
                    "version" => forged.version += 1,
                    "writer" => forged.writer.push('1'),
                    _ => forged.phase = Phase::Prepared,
                }
                forged.digest = forged.checksum();
                serde_json::to_vec(&forged).unwrap()
            }
        };
        fs::write(&path, &bad).unwrap();
        assert!(inspect(&root).is_err());
        assert!(tmp.advance(&start, &tape).is_err());
        assert_eq!(tmp.bytes(), bad);
    }
    fs::write(path, &original).unwrap();
    let (_, other) = circuit(43, false);
    assert_eq!(
        tmp.advance(&start, &other).unwrap_err().to_string(),
        "different_world"
    );
    assert_eq!(tmp.bytes(), original);
}
