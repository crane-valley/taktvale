use super::*;
use crate::{
    FIRST_BUILDING, Input, Mode, Refusal, Status, Task,
    brief::{Blocked, Brief, Cause, Extension, Problem},
    store::{GAP, HEAD, delta, snapshot, tests::Scratch},
};
use std::sync::LazyLock;
use taktvale_host::publication::faults::{Contents, contents, install};

const QUAY: &[u8] = include_bytes!("../../../content/copper-quay.json");
const GROVE: [u8; 3] = [9, 2, 6];
const CLIFF: [u8; 3] = [3, 8, 7];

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

fn ship(home: &Store, tip: &str, returned: [u8; 3]) -> Result<Delivery> {
    home.delivery(
        tip,
        Shipment {
            storehouse: FIRST_BUILDING,
            sent: [4, 2, 2],
            returned,
            journey: "a finished journey",
        },
    )
}

#[test]
fn recovery_at_the_checkpoint_commits_either_zero_or_one_delivery() {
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
    for file in [0, 1, 2, 3] {
        let root = Scratch::new();
        let mut s = root.restore(&prefix);
        let at = s.at + 1;
        assert!(at.is_multiple_of(GAP));
        assert_eq!(s.tip(), before);
        let shipment = ship(&s, &before, GROVE).unwrap();
        let end = shipment.report()["next_tip"].as_str().unwrap().to_owned();
        match file {
            0 => install(&delta(at), "replaced", None),
            1 => install(&snapshot(at / GAP), "replaced", None),
            2 => install(HEAD, "verified", None),
            _ => install(HEAD, "replaced", None),
        }
        assert!(s.deliver(shipment).is_err());
        assert!(matches!(ship(&s, &before, GROVE), Err("reopen_settlement")));
        drop(s);
        let mut live = root.open();
        if file != 3 {
            assert_eq!(live.tip(), before);
            let advice = ship(&live, &before, GROVE).unwrap();
            live.deliver(advice).unwrap();
        }
        assert_eq!(live.tip(), end);
        assert!(matches!(
            ship(&live, &before, GROVE),
            Err("settlement_changed")
        ));
        assert!(live.camp().ledger().balanced);
        drop(live);
        assert_eq!(root.open().tip(), end);
    }
}

#[test]
fn branch_after_return_matches_each_live_input_and_can_cross_more_checkpoints() {
    let lodge = || Extension::read(include_bytes!("../../../content/quay-lodge.json")).unwrap();
    let fires = || Extension::read(include_bytes!("../../../content/quay-fires.json")).unwrap();
    for returned in [GROVE, CLIFF] {
        let source = Scratch::new();
        let mut s = village(&source);
        let payment = ship(&s, &s.tip(), returned).unwrap();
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
            if returned == CLIFF { 6 } else { 0 }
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
        if returned == GROVE {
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
        let spec = Extension::read(include_bytes!("../../../content/quay-lodge.json")).unwrap();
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
    let mut map = crate::Plan::read(crate::SAMPLE.as_bytes()).unwrap().map;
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
