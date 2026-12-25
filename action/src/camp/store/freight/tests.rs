use super::*;
use crate::camp::{FIRST_BUILDING, Input, Refusal, brief::Brief, store::tests::Scratch};
use crate::frontier::campaign::{Progress, outline};
use crate::publication::faults::{Contents, contents};
use std::sync::LazyLock;

const QUAY: &[u8] = include_bytes!("../../../../examples/copper-quay.json");
const CONTRACT: &[u8] = include_bytes!("../../../../examples/copper-wake.json");

fn village(root: &Scratch) -> Store {
    static VILLAGE: LazyLock<(Contents, String)> = LazyLock::new(|| {
        let seed = Scratch::new();
        let product = Brief::read(QUAY).unwrap().compose().unwrap();
        let plan = product.plan;
        let mut store = Store::create(&seed.path(), plan.map.clone()).unwrap();
        store.run_plan(&plan, plan.inputs.len()).unwrap();
        assert_eq!(store.camp().digest(), product.state);
        drop(store);
        (contents(&seed.path()), product.state)
    });
    let store = root.restore(&VILLAGE.0);
    assert_eq!(store.camp().digest(), VILLAGE.1);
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
    let (prefix, before) = {
        let seed = Scratch::new();
        let mut s = village(&seed);
        while !(s.at + 1).is_multiple_of(GAP) {
            s.step(&s.tip(), Input::Advance(1)).unwrap();
        }
        let tip = s.tip();
        drop(s);
        (contents(&seed.path()), tip)
    };
    let mut journey = None;
    for file in [0, 1, 2, 3] {
        let root = Scratch::new();
        let mut s = root.restore(&prefix);
        let at = s.at + 1;
        assert!(at.is_multiple_of(GAP));
        assert_eq!(s.tip(), before);
        let book = booked(&s);
        let paid = journey.get_or_insert_with(|| finish(&book, "ferry,grove"));
        let shipment = s.delivery(&book, paid).unwrap();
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

#[test]
fn branch_after_return_matches_each_live_input_and_can_cross_more_checkpoints() {
    use crate::camp::brief::{Blocked, Cause, Extension, Problem};
    let lodge = || Extension::read(include_bytes!("../../../../examples/quay-lodge.json")).unwrap();
    let fires = || Extension::read(include_bytes!("../../../../examples/quay-fires.json")).unwrap();
    for route in ["ferry,grove", "ferry,cliff"] {
        let source = Scratch::new();
        let mut s = village(&source);
        let book = booked(&s);
        let payment = s.delivery(&book, &finish(&book, route)).unwrap();
        let departure = s.transfer().unwrap();
        let projected = payment.preview_extension(&lodge()).unwrap();
        assert_eq!(projected["tip"], payment.report()["next_tip"]);
        assert_eq!(s.transfer().unwrap(), departure);
        s.deliver(payment).unwrap();
        let original = s.view();
        let branch = Scratch::new();
        let proposal = s.preview_extension(lodge()).unwrap();
        let report = proposal.report().clone();
        assert_eq!(projected, report);
        assert_eq!(s.view(), original);
        assert_eq!(report["names"]["building10000"], FIRST_BUILDING);
        assert_eq!(report["names"]["lodge"], FIRST_BUILDING + 2);
        assert_eq!(report["inputs"].as_array().unwrap().len(), 8);
        let mut built = proposal
            .publish(report["preview_id"].as_str().unwrap(), &branch.path())
            .unwrap();
        assert_eq!(
            built.camp().buildings()[0].stock[1],
            if route.ends_with("cliff") { 6 } else { 0 }
        );
        assert_eq!(built.camp().buildings()[0].stock[3], 0);
        assert_eq!(built.camp().nodes(), s.camp().nodes());
        assert_eq!(built.tip(), report["next_tip"]);
        assert_eq!(built.cursor(), report["next_cursor"]);
        assert_eq!(built.view()["ordinal"], report["next_ordinal"]);
        assert_eq!(built.camp().digest(), report["after"]["state"]);
        assert_eq!(s.view(), original);
        let inputs: Vec<Input> = serde_json::from_value(report["inputs"].clone()).unwrap();
        for input in inputs {
            s.step(&s.tip(), input).unwrap();
        }
        assert_eq!(built.tip(), s.tip());
        assert_eq!(built.camp(), s.camp());
        assert_eq!(built.view()["receivers"], s.view()["receivers"]);
        let a = branch.path().with_file_name("planned.tvc");
        let b = source.path().with_file_name("replayed.tvc");
        built.export(&a).unwrap();
        s.export(&b).unwrap();
        assert_eq!(s.transfer().unwrap(), std::fs::read(&b).unwrap());
        assert_eq!(std::fs::read(a).unwrap(), std::fs::read(b).unwrap());
        let more = built.preview_extension(fires());
        if route.ends_with("grove") {
            assert!(matches!(
                more,
                Err(Blocked::Step {
                    problem: Problem {
                        step: 0,
                        cause: Cause::Refused {
                            reason: Refusal::Missing,
                            missing: Some([0, 2, 0, 0, 0]),
                            ..
                        },
                        ..
                    }
                })
            ));
        } else {
            let extra = more.unwrap();
            let receipt = extra.report().clone();
            assert_eq!(receipt["inputs"].as_array().unwrap().len(), 26);
            let target = Scratch::new();
            let end = extra
                .publish(receipt["preview_id"].as_str().unwrap(), &target.path())
                .unwrap();
            assert_eq!(end.camp().buildings()[0].stock, [0, 0, 7, 0, 0]);
            assert_eq!(end.camp().buildings().len(), 6);
            assert!(end.camp().ledger().balanced);
        }
        for _ in 0..37 {
            let step = Input::Advance(11);
            built.step(&built.tip(), step).unwrap();
            s.step(&s.tip(), step).unwrap();
        }
        drop(built);
        let reopened = branch.open();
        assert_eq!(reopened.camp(), s.camp());
        assert_eq!(reopened.tip(), s.tip());
    }
}

#[test]
fn supply_limits_also_reach_raw_tasks_and_invalid_orders_never_publish() {
    use crate::camp::brief::{Blocked, Cause, Extension, Problem};
    let root = Scratch::new();
    let s = village(&root);
    let make = |task: Value| {
        let body = json!({"version":1,"supply":{"storehouse":10000},"steps":[{"order":{"player":2,"task":task}}]});
        Extension::read(&serde_json::to_vec(&body).unwrap()).unwrap()
    };
    for task in [
        json!({"gather":100}),
        json!({"take":{"from":10001,"item":"stone","count":1}}),
    ] {
        assert!(matches!(
            s.preview_extension(make(task)),
            Err(Blocked::Step {
                problem: Problem {
                    cause: Cause::SupplyRestricted {
                        storehouse: FIRST_BUILDING,
                        ..
                    },
                    ..
                }
            })
        ));
    }
    let taken = json!({"version":1,"supply":"gather","steps":[{"build":{"player":3,"kind":"cabin","at":[260,234],"name":"building10000"}}]});
    assert!(matches!(
        s.preview_extension(Extension::read(&serde_json::to_vec(&taken).unwrap()).unwrap()),
        Err(Blocked::Step {
            problem: Problem {
                cause: Cause::NameTaken { .. },
                ..
            }
        })
    ));
    let blocked = Scratch::new();
    let pending = blocked.create(8);
    assert!(matches!(
        pending.preview_extension(make(json!("eat"))),
        Err(Blocked::OrdersPending { .. })
    ));
}

#[test]
fn interruption_never_commits_any_prefix_to_the_parent_or_an_incomplete_fork() {
    use crate::camp::brief::Extension;
    use crate::publication::faults::install;
    let base = Scratch::new();
    let source = village(&base);
    let before = source.view();
    for (name, phase, complete) in [
        ("checkpoint-0.tvc", "partial", false),
        ("checkpoint-0.tvc", "replaced", false),
        ("head.tvc", "verified", false),
        ("head.tvc", "replaced", true),
    ] {
        let root = Scratch::new();
        let spec = Extension::read(include_bytes!("../../../../examples/quay-lodge.json")).unwrap();
        let build = source.preview_extension(spec).unwrap();
        let report = build.report().clone();
        install(name, phase, None);
        assert!(
            build
                .publish(report["preview_id"].as_str().unwrap(), &root.path())
                .is_err()
        );
        if complete {
            let recovered = root.open();
            assert_eq!(recovered.tip(), report["next_tip"]);
            assert_eq!(recovered.camp().digest(), report["after"]["state"]);
        } else {
            assert!(Store::open(&root.path()).is_err());
        }
        assert_eq!(source.view(), before);
    }
    drop(source);
    assert_eq!(base.open().tip(), before["tip"]);
}

#[test]
fn extension_uses_the_existing_map_generation_and_account_barriers() {
    use crate::camp::{
        Input, Mode, Status, Task,
        brief::{Blocked, Extension},
    };
    let root = Scratch::new();
    let make = |supply: Value, steps: Value| {
        let v = json!({"version":1,"supply":supply,"steps":steps});
        Extension::read(&serde_json::to_vec(&v).unwrap()).unwrap()
    };
    let spec = || {
        make(
            json!("gather"),
            json!([
                {"build":{"player":1,"kind":"storehouse","at":[259,236],"name":"pantry"}},
                {"walk":{"player":1,"to":[249,245]}}
            ]),
        )
    };
    let mut map = crate::camp::Plan::read(crate::camp::SAMPLE.as_bytes())
        .unwrap()
        .map;
    map.recipes.storehouse = [0, 0, 1, 0, 0];
    let mut s = Store::create(&root.path(), map).unwrap();
    let empty = || make(json!({"storehouse":10000}), json!([{"advance":1}]));
    assert!(matches!(
        s.preview_extension(empty()),
        Err(Blocked::MissingStorehouse { .. })
    ));
    let req = s.camp().next(1, Task::Walk([0, 1])).unwrap();
    s.step(&s.tip(), Input::Issue(req)).unwrap();
    assert!(matches!(
        s.preview_extension(spec()),
        Err(Blocked::OrdersPending { player: 1 })
    ));
    s.notify(&s.tip(), 1).unwrap();
    let renewed = s
        .step(
            &s.tip(),
            Input::Renew {
                player: 1,
                generation: 1,
            },
        )
        .unwrap();
    assert_eq!(renewed.status, Status::Updated);
    let branch = s.preview_extension(spec()).unwrap();
    let preview = branch.report().clone();
    assert_eq!(preview["inputs"][0]["issue"]["id"], json!([1, 2, 1]));
    assert_eq!(preview["inputs"][0]["issue"]["task"]["gather"], 102);
    let target = Scratch::new();
    let mut closed = branch
        .publish(preview["preview_id"].as_str().unwrap(), &target.path())
        .unwrap();
    let paused = closed
        .step(
            &closed.tip(),
            Input::Set {
                chunk: 1,
                mode: Mode::Unloaded,
            },
        )
        .unwrap();
    assert_eq!(paused.status, Status::Updated);
    assert!(matches!(
        closed.preview_extension(empty()),
        Err(Blocked::InactiveStorehouse { id: 10000 })
    ));
}
