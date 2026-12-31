use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    sync::{
        LazyLock,
        atomic::{AtomicUsize, Ordering},
    },
};
use taktvale_action::freight::{delivery, provision};
use taktvale_expedition::frontier::campaign::{Book, Progress, outline};
use taktvale_host::publication::faults::{Contents, contents};
use taktvale_settlement::{
    FIRST_BUILDING, Input, Item, Key, Request, Status, Task,
    brief::Brief,
    host::{Depot, Store, Village, found},
};

const QUAY: &[u8] = include_bytes!("../settlement/content/copper-quay.json");
const CONTRACT: &[u8] = include_bytes!("../expedition/content/copper-wake.json");

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "taktvale-freight-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> PathBuf {
        self.0.join("world")
    }

    fn open(&self) -> Store {
        Store::open(&self.path()).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn village(root: &Scratch) -> Store {
    static VILLAGE: LazyLock<(Contents, String)> = LazyLock::new(|| {
        let seed = Scratch::new();
        let product = Brief::read(QUAY).unwrap().compose().unwrap();
        let plan = product.plan;
        let mut store = found(&plan.map).unwrap().create(&seed.path()).unwrap();
        store.run_plan(&plan, plan.inputs.len()).unwrap();
        assert_eq!(store.camp().digest(), product.state);
        drop(store);
        (contents(&seed.path()), product.state)
    });
    let store = {
        VILLAGE.0.restore(&root.path());
        root.open()
    };
    assert_eq!(store.camp().digest(), VILLAGE.1);
    assert_eq!(store.camp().buildings()[0].stock, [4, 2, 2, 2, 0]);
    store
}

fn story() -> Book {
    outline::compose(CONTRACT).unwrap()
}

fn booked(s: &Store) -> Book {
    provision(s, &s.tip(), FIRST_BUILDING, story()).unwrap()
}

fn finish(book: &Book, route: &str) -> Vec<u8> {
    let run = Progress::new(book).rehearse(route).unwrap();
    assert_eq!(run.report["ok"], true, "{}", run.report);
    run.progress.encode()
}

#[test]
fn each_return_spends_the_depot_and_preserves_unsent_items() {
    let root = Scratch::new();
    let mut s = village(&root);
    let book = booked(&s);
    let old = s.view();
    let forest = finish(&book, "ferry,grove");
    let cliff = finish(&book, "ferry,cliff");
    let a = delivery(&s, &book, &forest).unwrap();
    let b = delivery(&s, &book, &cliff).unwrap();
    assert_eq!(s.view(), old);
    assert_ne!(a.report()["next_tip"], b.report()["next_tip"]);
    assert_ne!(a.report()["returned"], b.report()["returned"]);
    let expected = a.report().clone();
    s.deliver(a).unwrap();
    assert_eq!(expected["next_tip"], s.tip());
    assert_eq!(s.camp().buildings()[0].stock[3..], [2, 0]);
    assert!(s.camp().ledger().balanced);
    assert!(s.deliver(b).is_err());
    assert!(matches!(
        delivery(&s, &book, &forest),
        Err("settlement_changed")
    ));
    drop(s);
    let again = root.open();
    assert_eq!(again.tip(), expected["next_tip"]);
    assert_eq!(json!(again.camp().buildings()[0].stock), expected["after"]);
}

fn edited(edit: impl FnOnce(&mut Value)) -> Book {
    let mut value: Value = serde_json::from_slice(CONTRACT).unwrap();
    edit(&mut value);
    outline::compose(&serde_json::to_vec(&value).unwrap()).unwrap()
}

#[test]
fn mixed_loads_miss_the_hearth_and_cannot_return_even_the_first_bounty() {
    let root = Scratch::new();
    let s = village(&root);
    let before = s.view();
    let mixed = edited(|p| {
        for i in [1, 2] {
            p["chapters"][i]["pack"] = json!({"timber":1,"stone":1,"berries":1});
        }
    });
    let book = provision(&s, &s.tip(), FIRST_BUILDING, mixed).unwrap();
    for route in ["ferry,grove", "ferry,cliff"] {
        let stalled = Progress::new(&book).rehearse(route).unwrap();
        assert_eq!(stalled.report["failed"]["outcome"]["stage"], "frozen");
        assert_eq!(stalled.report["deliveries"].as_array().unwrap().len(), 1);
        assert!(matches!(
            delivery(&s, &book, &stalled.progress.encode()),
            Err("journey_incomplete")
        ));
    }
    assert_eq!(before, s.view());
}

#[test]
fn shortages_overflow_and_unrelated_records_cannot_change_the_village() {
    let root = Scratch::new();
    let s = village(&root);
    let origin = s.view();
    let tip = s.tip();
    assert!(matches!(
        provision(&s, "old", FIRST_BUILDING, story()),
        Err("settlement_changed")
    ));
    assert!(matches!(
        provision(&s, &tip, FIRST_BUILDING + 1, story()),
        Err("storehouse_required")
    ));
    let too_much = edited(|p| p["depot"]["stone"] = json!(3));
    assert!(matches!(
        provision(&s, &tip, FIRST_BUILDING, too_much),
        Err("storehouse_shortage")
    ));
    let free = edited(|p| {
        p.as_object_mut().unwrap().remove("depot");
    });
    assert!(matches!(
        provision(&s, &tip, FIRST_BUILDING, free),
        Err("empty_depot")
    ));
    let heavy = edited(|p| p["chapters"][2]["bounty"]["stone"] = json!(99));
    let loaded = provision(&s, &tip, FIRST_BUILDING, heavy).unwrap();
    let paid = finish(&loaded, "ferry,cliff");
    assert!(matches!(
        delivery(&s, &loaded, &paid),
        Err("storehouse_full")
    ));
    assert!(matches!(
        provision(&s, &tip, FIRST_BUILDING, loaded),
        Err("already_provisioned")
    ));
    assert!(matches!(
        delivery(&s, &story(), &paid),
        Err("unprovisioned_campaign")
    ));
    assert!(matches!(
        delivery(&s, &booked(&s), &paid),
        Err("campaign_changed")
    ));
    assert_eq!(s.view(), origin);
}

#[test]
fn a_new_revision_invalidates_the_advice_and_every_saved_prefix() {
    use crate::{Input, Key, Request, Status, Task};
    let root = Scratch::new();
    let mut s = village(&root);
    let original = booked(&s);
    let first = finish(&original, "ferry");
    let paid = finish(&original, "ferry,grove");
    let mut fake: Value = serde_json::from_slice(&paid).unwrap();
    fake["head"] = json!("0".repeat(64));
    assert!(matches!(
        delivery(&s, &original, &serde_json::to_vec(&fake).unwrap()),
        Err("progress_changed")
    ));
    let old = delivery(&s, &original, &paid).unwrap();
    s.step(&s.tip(), Input::Advance(1)).unwrap();
    assert!(s.deliver(old).is_err());
    let backed = booked(&s);
    assert_ne!(backed.id(), original.id());
    assert!(matches!(
        delivery(&s, &original, &paid),
        Err("settlement_changed")
    ));
    assert!(matches!(
        Progress::read(&backed, &first),
        Err("campaign_changed")
    ));
    let orders = s.camp().progress()[0];
    let hole = Input::Issue(Request {
        id: Key(1, orders.generation, orders.highest + 2),
        task: Task::Eat,
    });
    assert_eq!(s.step(&s.tip(), hole).unwrap().status, Status::Held);
    assert!(matches!(
        provision(&s, &s.tip(), FIRST_BUILDING, story()),
        Err("orders_pending")
    ));
}

#[test]
fn stock_can_be_taken_after_moving_the_closed_world() {
    use crate::{Input, Item, Key, Request, Status, Task};
    let root = Scratch::new();
    let mut s = village(&root);
    let book = booked(&s);
    let paid = finish(&book, "ferry,cliff");
    let load = delivery(&s, &book, &paid).unwrap();
    let after = load.report()["after"].clone();
    s.deliver(load).unwrap();
    let file = root.path().with_file_name("closed.tvc");
    s.export(&file).unwrap();
    let new_root = Scratch::new();
    let mut other = Store::unpack(&fs::read(&file).unwrap())
        .unwrap()
        .create(&new_root.path())
        .unwrap();
    assert_eq!(s.tip(), other.tip());
    assert!(matches!(
        delivery(&other, &book, &paid),
        Err("settlement_changed")
    ));
    let orders = other.camp().progress()[0];
    let id = Key(1, orders.generation, orders.highest + 1);
    let take = Input::Issue(Request {
        id,
        task: Task::Take {
            from: FIRST_BUILDING,
            item: Item::Stone,
            count: 1,
        },
    });
    assert_eq!(
        other.step(&other.tip(), take).unwrap().status,
        Status::Committed
    );
    assert_eq!(
        other.step(&other.tip(), take).unwrap().status,
        Status::Cached
    );
    assert_eq!(
        u64::from(other.camp().buildings()[0].stock[1]) + 1,
        after[1].as_u64().unwrap()
    );
    assert!(other.camp().ledger().balanced);
    assert_eq!(
        s.camp().buildings()[0].stock[1],
        other.camp().buildings()[0].stock[1] + 1
    );
}
