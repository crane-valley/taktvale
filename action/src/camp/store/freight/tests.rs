use super::*;
use crate::camp::{FIRST_BUILDING, brief::Brief, store::tests::Scratch};
use crate::frontier::campaign::{Progress, outline};

const QUAY: &[u8] = include_bytes!("../../../../examples/copper-quay.json");
const CONTRACT: &[u8] = include_bytes!("../../../../examples/copper-wake.json");

fn village(root: &Scratch) -> Store {
    let product = Brief::read(QUAY).unwrap().compose().unwrap();
    let plan = product.plan;
    let mut store = Store::create(&root.path(), plan.map.clone()).unwrap();
    store.run_plan(&plan, plan.inputs.len()).unwrap();
    assert_eq!(store.camp().digest(), product.state);
    assert_eq!(store.camp().buildings()[0].stock, [4, 2, 2, 2, 0]);
    store
}

fn story() -> Book {
    outline::compose(CONTRACT).unwrap()
}

fn booked(s: &Store) -> Book {
    s.provision(&s.tip(), FIRST_BUILDING, story()).unwrap()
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
    let a = s.delivery(&book, &forest).unwrap();
    let b = s.delivery(&book, &cliff).unwrap();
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
        s.delivery(&book, &forest),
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
    let book = s.provision(&s.tip(), FIRST_BUILDING, mixed).unwrap();
    for route in ["ferry,grove", "ferry,cliff"] {
        let stalled = Progress::new(&book).rehearse(route).unwrap();
        assert_eq!(stalled.report["failed"]["outcome"]["stage"], "frozen");
        assert_eq!(stalled.report["deliveries"].as_array().unwrap().len(), 1);
        assert!(matches!(
            s.delivery(&book, &stalled.progress.encode()),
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
        s.provision("old", FIRST_BUILDING, story()),
        Err("settlement_changed")
    ));
    assert!(matches!(
        s.provision(&tip, FIRST_BUILDING + 1, story()),
        Err("storehouse_required")
    ));
    let too_much = edited(|p| p["depot"]["stone"] = json!(3));
    assert!(matches!(
        s.provision(&tip, FIRST_BUILDING, too_much),
        Err("storehouse_shortage")
    ));
    let free = edited(|p| {
        p.as_object_mut().unwrap().remove("depot");
    });
    assert!(matches!(
        s.provision(&tip, FIRST_BUILDING, free),
        Err("empty_depot")
    ));
    let heavy = edited(|p| p["chapters"][2]["bounty"]["stone"] = json!(99));
    let loaded = s.provision(&tip, FIRST_BUILDING, heavy).unwrap();
    let paid = finish(&loaded, "ferry,cliff");
    assert!(matches!(s.delivery(&loaded, &paid), Err("storehouse_full")));
    assert!(matches!(
        s.provision(&tip, FIRST_BUILDING, loaded),
        Err("already_provisioned")
    ));
    assert!(matches!(
        s.delivery(&story(), &paid),
        Err("unprovisioned_campaign")
    ));
    assert!(matches!(
        s.delivery(&booked(&s), &paid),
        Err("campaign_changed")
    ));
    assert_eq!(s.view(), origin);
}

#[test]
fn a_new_revision_invalidates_the_advice_and_every_saved_prefix() {
    use crate::camp::{Input, Key, Request, Status, Task};
    let root = Scratch::new();
    let mut s = village(&root);
    let original = booked(&s);
    let first = finish(&original, "ferry");
    let paid = finish(&original, "ferry,grove");
    let mut fake: Value = serde_json::from_slice(&paid).unwrap();
    fake["head"] = json!("0".repeat(64));
    assert!(matches!(
        s.delivery(&original, &serde_json::to_vec(&fake).unwrap()),
        Err("progress_changed")
    ));
    let old = s.delivery(&original, &paid).unwrap();
    s.step(&s.tip(), Input::Advance(1)).unwrap();
    assert!(s.deliver(old).is_err());
    let backed = booked(&s);
    assert_ne!(backed.id(), original.id());
    assert!(matches!(
        s.delivery(&original, &paid),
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
        s.provision(&s.tip(), FIRST_BUILDING, story()),
        Err("orders_pending")
    ));
}

#[test]
fn stock_can_be_taken_after_moving_the_closed_world() {
    use crate::camp::{Input, Item, Key, Request, Status, Task};
    let root = Scratch::new();
    let mut s = village(&root);
    let book = booked(&s);
    let paid = finish(&book, "ferry,cliff");
    let load = s.delivery(&book, &paid).unwrap();
    let after = load.report()["after"].clone();
    s.deliver(load).unwrap();
    let file = root.path().with_file_name("closed.tvc");
    s.export(&file).unwrap();
    let new_root = Scratch::new();
    let mut other = Store::import(&file, &new_root.path()).unwrap();
    assert_eq!(s.tip(), other.tip());
    assert!(matches!(
        other.delivery(&book, &paid),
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

#[test]
fn recovery_at_the_checkpoint_commits_either_zero_or_one_delivery() {
    use crate::camp::{
        Input,
        store::{GAP, HEAD, delta, snapshot},
    };
    use crate::publication::faults::install;
    let mut journey = None;
    for file in [0, 1, 2, 3] {
        let root = Scratch::new();
        let mut s = village(&root);
        while !(s.at + 1).is_multiple_of(GAP) {
            s.step(&s.tip(), Input::Advance(1)).unwrap();
        }
        let at = s.at + 1;
        let book = booked(&s);
        let paid = journey.get_or_insert_with(|| finish(&book, "ferry,grove"));
        let shipment = s.delivery(&book, paid).unwrap();
        let before = s.tip();
        let end = shipment.report()["next_tip"].as_str().unwrap().to_owned();
        match file {
            0 => install(&delta(at), "replaced", None),
            1 => install(&snapshot(at / GAP), "replaced", None),
            2 => install(HEAD, "verified", None),
            _ => install(HEAD, "replaced", None),
        }
        assert!(s.deliver(shipment).is_err());
        assert!(matches!(s.delivery(&book, paid), Err("reopen_settlement")));
        drop(s);
        let mut live = root.open();
        if file != 3 {
            assert_eq!(live.tip(), before);
            let advice = live.delivery(&book, paid).unwrap();
            live.deliver(advice).unwrap();
        }
        assert_eq!(live.tip(), end);
        assert!(matches!(
            live.delivery(&book, paid),
            Err("settlement_changed")
        ));
        assert!(live.camp().ledger().balanced);
        drop(live);
        assert_eq!(root.open().tip(), end);
    }
}
