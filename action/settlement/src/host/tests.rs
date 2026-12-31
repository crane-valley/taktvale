use super::*;
use std::{
    env, fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
use taktvale_host::publication::faults::install;

pub(super) struct Scratch(PathBuf);

impl Scratch {
    pub(super) fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = env::temp_dir().join(format!(
            "taktvale-camp-{}-{}-\u{6797}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    pub(super) fn path(&self) -> PathBuf {
        self.0.join("world")
    }
    pub(super) fn create(&self, stop: usize) -> Store {
        let mut store = found(&sample().map).unwrap().create(&self.path()).unwrap();
        store.run_plan(&sample(), stop).unwrap();
        store
    }
    pub(super) fn open(&self) -> Store {
        Store::open(&self.path()).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sample() -> Plan {
    Plan::read(SAMPLE.as_bytes()).unwrap()
}

fn issue(generation: u32, number: u32) -> Input {
    Input::Issue(Request {
        id: Key(1, generation, number),
        task: Task::Eat,
    })
}

fn step(store: &mut Store, input: Input) -> Status {
    store.step(&store.tip(), input).unwrap().status
}

#[test]
fn a_plan_continues_in_a_reopened_or_moved_world() {
    let whole = Scratch::new();
    let done = whole.create(64);
    assert_eq!(
        done.camp().digest(),
        "08f60fe3e2f124824b28ae567f34e7a4861a8e9c70c2b9cd76dd5dedb678154a"
    );
    assert_eq!(done.plan().unwrap(), sample());
    for stop in [8, 12, 13, 21, 35] {
        let disk = Scratch::new();
        drop(disk.create(stop));
        let file = disk.0.join("moved");
        disk.open().export(&file).unwrap();
        let moved = Store::unpack(&fs::read(&file).unwrap()).unwrap();
        for mut store in [disk.open(), moved.create(&disk.0.join("copy")).unwrap()] {
            if stop == 8 {
                assert_eq!(store.camp().pending(1).unwrap().len(), 2);
                assert_eq!(store.camp().players()[0].at, [254, 254]);
            }
            store.run_plan(&sample(), stop + 1).unwrap();
            if stop == 8 {
                assert_eq!(store.camp().players()[0].at, [258, 254]);
                assert_eq!(store.camp().progress()[0].highest, 4);
            }
            store.run_plan(&sample(), 64).unwrap();
            assert_eq!(store.camp(), done.camp());
            assert_eq!(store.pack(), done.pack());
        }
    }
}

#[test]
fn an_interrupted_order_is_answered_once() {
    for (stage, stored) in [("partial", false), ("cleared", true)] {
        let disk = Scratch::new();
        let mut store = disk.create(21);
        let order = Input::Issue(store.camp().next(1, Task::Eat).unwrap());
        install("append", stage, None);
        assert!(store.step(&store.tip(), order).is_err());
        assert_eq!(store.view()["requires_reopen"], true);
        assert_eq!(store.confirm(&store.tip()), Err("reopen_settlement"));
        drop(store);
        let mut store = disk.open();
        assert_eq!(store.cursor(), 21 + u64::from(stored));
        let expected = if stored {
            Status::Cached
        } else {
            Status::Committed
        };
        assert_eq!(step(&mut store, order), expected);
        let camp = store.camp().clone();
        assert_eq!(step(&mut store, order), Status::Cached);
        assert_eq!(store.camp(), &camp);
        assert!(camp.ledger().balanced);
    }
}

#[test]
fn receipts_wait_for_their_acknowledgement() {
    let disk = Scratch::new();
    let mut store = disk.create(0);
    let events: Vec<_> = (1..=HISTORY as u32)
        .map(|n| Event::Input(issue(1, n)))
        .collect();
    store.append(&events).unwrap();
    let next = HISTORY as u32 + 1;
    assert_eq!(step(&mut store, issue(1, next)), Status::Backpressure);
    assert_eq!(step(&mut store, issue(1, 1)), Status::Cached);
    assert_eq!(store.notify(&store.tip(), 1).unwrap(), 1);
    drop(store);
    let mut store = disk.open();
    let camp = store.camp().clone();
    assert_eq!(step(&mut store, issue(1, 1)), Status::Resync);
    for n in [2, next] {
        assert_eq!(step(&mut store, issue(1, n)), Status::Cached);
    }
    assert_eq!(store.camp(), &camp);
    assert_eq!(store.camp().progress()[0].retained, HISTORY);
    let renew = Input::Renew {
        player: 1,
        generation: 1,
    };
    assert_eq!(step(&mut store, renew), Status::Busy);
    assert_eq!(store.notify(&store.tip(), HISTORY).unwrap(), HISTORY);
    assert_eq!(store.notify(&store.tip(), HISTORY).unwrap(), 0);
    assert_eq!(step(&mut store, renew), Status::Updated);
    assert_eq!(step(&mut store, issue(2, 1)), Status::Committed);
    assert_eq!(store.notify(&store.tip(), 1).unwrap(), 1);
    drop(store);
    let mut store = disk.open();
    assert!(store.camp().lookup(Key(1, 2, 1)).is_some());
    assert_eq!(step(&mut store, issue(1, 1)), Status::Resync);
}

#[test]
fn a_plan_must_continue_the_stored_history() {
    let disk = Scratch::new();
    let mut store = disk.create(8);
    let tip = store.tip();
    assert!(store.run_plan(&sample(), 7).is_err());
    assert!(store.run_plan(&sample(), 65).is_err());
    for edit in [
        |plan: &mut Plan| plan.inputs.swap(1, 2),
        |plan: &mut Plan| plan.map.content += 1,
        |plan: &mut Plan| plan.inputs[63] = Input::Advance(0),
    ] {
        let mut plan = sample();
        edit(&mut plan);
        assert!(store.run_plan(&plan, 9).is_err());
    }
    assert!(store.step(&tip, Input::Advance(0)).is_err());
    assert!(store.step("stale", Input::Advance(1)).is_err());
    assert!(store.notify(&tip, 0).is_err());
    assert_eq!(store.tip(), tip);
    store.run_plan(&sample(), 64).unwrap();
}

#[test]
fn only_canonical_maps_and_events_enter_a_world() {
    let map = sample().map;
    let mut padded = json(&map).unwrap();
    padded.push(b' ');
    assert!(Store::new(padded).is_err());
    let mut wrong = map.clone();
    wrong.format += 1;
    assert!(found(&wrong).is_err());

    let mut store = found(&map).unwrap();
    store.append(&[Event::Input(Input::Advance(1))]).unwrap();
    let (_, log) = store.part(0, 1, usize::MAX);
    assert_eq!(log.len(), 17);
    for i in 0..log.len() {
        for flip in [1, 0x80] {
            let mut bytes = log.to_vec();
            bytes[i] ^= flip;
            let mut other = found(&map).unwrap();
            if other.replay(&bytes, |_, _, _| {}).is_ok() {
                assert!((13..17).contains(&i), "{i}");
            }
        }
    }
}
