use serde_json::{Value, json};
use taktvale_action::camp::{brief::*, *};

fn map() -> Map {
    Plan::read(SAMPLE.as_bytes()).unwrap().map
}

fn read(data: Value) -> Result<Brief, &'static str> {
    Brief::read(&serde_json::to_vec(&data).unwrap())
}

fn compose(steps: Value) -> Result<Product, Problem> {
    read(json!({"version":1,"steps":steps})).unwrap().compose()
}

fn replay(product: &Product) -> Camp {
    let plan = Plan::read(&serde_json::to_vec(&product.plan).unwrap()).unwrap();
    let mut c = Camp::new(plan.map).unwrap();
    let mut cursor = 0;
    for s in &product.spans {
        assert_eq!(s.first, cursor);
        for &input in &plan.inputs[s.first..s.end] {
            let r = c.apply(input);
            assert_eq!(
                r.status,
                match input {
                    Input::Advance(_) => Status::Updated,
                    Input::Ack(_) => Status::Acknowledged,
                    Input::Issue(_) => Status::Committed,
                    _ => panic!("Unexpected instruction"),
                }
            );
            assert!(
                r.receipts
                    .iter()
                    .all(|r| !matches!(r.effect, Effect::Refused(_)))
            );
            assert!(c.ledger().balanced);
        }
        for p in c.progress() {
            assert_eq!(p.acknowledged, p.highest);
            assert_eq!(p.waiting, 0);
        }
        assert_eq!(s.tick, c.tick());
        cursor = s.end;
    }
    assert_eq!(cursor, plan.inputs.len());
    assert_eq!(c.digest(), product.state);
    c
}

#[test]
fn hearthstead_supplies_the_cabin_and_shelters_all_four_seats() {
    let p = Brief::read(EXAMPLE.as_bytes()).unwrap().compose().unwrap();
    assert_eq!(p.spans.len(), 12);
    assert_eq!(p.plan.inputs.len(), 83);
    assert_eq!(
        p.state,
        "15b7654a4174e4e32731cca0bdca1297163ed44fede35705f327b4365b2c969d"
    );
    let camp = replay(&p);
    assert_eq!(p.names["granary"], FIRST_BUILDING);
    assert_eq!(p.names["lodge"], FIRST_BUILDING + 1);
    assert_eq!(p.names["kiln"], FIRST_BUILDING + 2);
    assert_eq!(camp.buildings()[0].stock, [0; 5]);
    assert_eq!(camp.players()[1].pack[Item::Axe as usize], 1);
    let mut before = Camp::new(p.plan.map).unwrap();
    for &input in &p.plan.inputs[..p.spans[11].first] {
        before.apply(input);
    }
    assert_eq!(before.tick(), 0);
    assert_eq!(camp.tick(), 600);
    assert_eq!(before.players(), camp.players());
    assert!(camp.progress().iter().all(|p| p.highest > 0));
}

#[test]
fn equidistant_targets_follow_ids_even_if_source_order_changes() {
    let mut m = map();
    m.sources.truncate(2);
    for (i, node) in m.sources.iter_mut().enumerate() {
        node.item = Item::Timber;
        node.at = [253 + 2 * i as u16, 254];
    }
    let run = |m: &Map| {
        read(json!({"version":1,"map":m,"steps":[
            {"stock":{"player":1,"item":"timber","count":1}},
            {"stock":{"player":1,"item":"timber","count":1}}
        ]}))
        .unwrap()
        .compose()
        .unwrap()
    };
    let a = run(&m);
    m.sources.reverse();
    let b = run(&m);
    assert_eq!(a.plan.inputs, b.plan.inputs);
    assert_eq!(a.plan.inputs.len(), 2);
    assert!(matches!(
        a.plan.inputs[0],
        Input::Issue(Request {
            task: Task::Gather(100),
            ..
        })
    ));
    assert_eq!(a.spans[1].first, a.spans[1].end);
    replay(&b);
}

#[test]
fn recipes_reserve_each_crafted_dependency_before_the_final_spend() {
    let mut m = map();
    m.recipes.cabin = [1, 1, 1, 1, 1];
    let p = read(json!({"version":1,"map":m,"steps":[
        {"build":{"player":1,"kind":"cabin","at":[259,259],"name":"house"}}
    ]}))
    .unwrap()
    .compose()
    .unwrap();
    let camp = replay(&p);
    assert_eq!(camp.buildings()[0].kind, Structure::Cabin);
    assert_eq!(camp.buildings()[0].at, [259, 259]);
    assert_eq!(camp.ledger().spent, [5, 2, 1, 2, 1]);
}

#[test]
fn gathering_waits_only_when_the_brief_advances_the_clock() {
    let mut m = map();
    m.sources.truncate(1);
    m.sources[0].capacity = 1;
    let source = |tick| {
        json!({"version":1,"map":m,"steps":[
            {"stock":{"player":1,"item":"timber","count":1}},
            {"advance":tick},
            {"stock":{"player":1,"item":"timber","count":2}}
        ]})
    };
    let problem = read(source(599)).unwrap().compose().unwrap_err();
    assert_eq!((problem.step, problem.boundary, problem.tick), (2, 3, 599));
    assert!(matches!(
        problem.cause,
        Cause::Unavailable {
            item: Item::Timber,
            held: 1,
            needed: 2
        }
    ));
    assert_eq!(problem.player.unwrap().pack[0], 1);
    let p = read(source(600)).unwrap().compose().unwrap();
    assert_eq!(replay(&p).players()[0].pack[0], 2);
}

#[test]
fn site_and_transfer_errors_point_to_the_blocked_step() {
    let site = json!({"build":{"player":1,"kind":"storehouse","name":"shed","at":[253,253]}});
    let duplicate = compose(json!([site, site])).unwrap_err();
    assert_eq!(duplicate.step, 1);
    assert!(matches!(duplicate.cause, Cause::NameTaken { .. }));
    let blocked =
        compose(json!([site,{"build":{"player":2,"kind":"hearth","name":"fire","at":[253,253]}}]))
            .unwrap_err();
    assert!(matches!(
        blocked.cause,
        Cause::Refused {
            reason: Refusal::Occupied,
            ..
        }
    ));
    let store = compose(json!([site,{"take":{"player":3,"from":"shed","item":"stone","count":1}}]))
        .unwrap_err();
    assert!(matches!(
        store.cause,
        Cause::Refused {
            reason: Refusal::Missing,
            ..
        }
    ));
    let orphan =
        compose(json!([{"give":{"player":1,"to":"shed","item":"stone","count":1}}])).unwrap_err();
    assert!(matches!(orphan.cause, Cause::UnknownStore { .. }));
    assert_eq!(orphan.boundary, 0);
}

#[test]
fn raw_orders_do_not_automatically_walk_or_gather() {
    let blocked = compose(json!([{"order":{"player":1,"task":{"gather":126}}}])).unwrap_err();
    assert!(matches!(
        blocked.cause,
        Cause::Refused {
            reason: Refusal::Range,
            ..
        }
    ));
    let p = compose(json!([
        {"walk":{"player":1,"to":[116,345]}},
        {"order":{"player":1,"task":{"gather":126}}},
        {"walk":{"player":1,"to":[511,511]}}
    ]))
    .unwrap();
    let camp = replay(&p);
    assert_eq!(camp.players()[0].at, [511, 511]);
    assert_eq!(camp.players()[0].pack[0], 1);
}

#[test]
fn reject_unknown_or_unbounded_inputs_before_simulation() {
    for step in [
        json!({"advance":0}),
        json!({"advance":MAX_ADVANCE+1}),
        json!({"stock":{"player":1,"item":"fruit","count":33}}),
        json!({"stock":{"player":1,"item":"fruit","count":1,"free":true}}),
        json!({"walk":{"player":0,"to":[0,0]}}),
        json!({"walk":{"player":5,"to":[0,0]}}),
        json!({"walk":{"player":2,"to":[512,0]}}),
        json!({"give":{"player":1,"to":0,"item":"stone","count":1}}),
        json!({"take":{"player":4,"from":"../shed","item":"fruit","count":2}}),
        json!({"order":{"player":3,"task":{"walk":[-9,1]}}}),
        json!({"order":{"player":3,"id":[3,1,2],"task":"eat"}}),
    ] {
        assert!(read(json!({"version":1,"steps":[step]})).is_err());
    }
    let mut m = map();
    m.recipes.board = [0, 0, 0, 1, 0];
    assert!(read(json!({"version":1,"map":m,"steps":[{"advance":1}]})).is_err());
    assert!(read(json!({"version":2,"steps":[{"advance":1}]})).is_err());
    assert!(read(json!({"version":1,"map":null,"steps":[{"advance":1}]})).is_err());
    assert!(read(json!({"version":1,"steps":[]})).is_err());
    assert!(read(json!({"version":1,"steps":vec![json!({"advance":1});MAX_STEPS+1]})).is_err());
    assert!(Brief::read(&vec![b' '; MAX_BYTES + 1]).is_err());
}

#[test]
fn expansion_limit_never_leaves_an_order_without_its_acknowledgement() {
    let mut steps = vec![json!({"walk":{"player":1,"to":[0,0]}})];
    for i in 0..15 {
        let x = if i % 2 == 0 { 511 } else { 0 };
        steps.push(json!({"walk":{"player":1,"to":[x,x]}}));
    }
    steps.push(json!({"walk":{"player":1,"to":[255,255]}}));
    let full = compose(json!(steps)).unwrap();
    assert_eq!(full.plan.inputs.len(), MAX_ACTIONS);
    replay(&full);
    steps.insert(0, json!({"advance":1}));
    let problem = compose(json!(steps)).unwrap_err();
    assert_eq!(problem.boundary, MAX_ACTIONS - 1);
    assert!(matches!(problem.cause, Cause::InputLimit));
}

#[test]
fn a_single_free_slot_can_use_a_more_distant_one_unit_yield() {
    let mut m = map();
    m.sources.truncate(2);
    m.sources[0].capacity = 32;
    let mut far = m.sources[0];
    far.id = 102;
    far.at = [271, 255];
    far.capacity = 1;
    m.sources.push(far);
    m.recipes.axe = [0, 1, 0, 0, 0];
    let steps = json!([
        {"stock":{"player":1,"item":"axe","count":1}},
        {"stock":{"player":1,"item":"timber","count":31}}
    ]);
    let p = read(json!({"version":1,"map":m,"steps":steps}))
        .unwrap()
        .compose()
        .unwrap();
    let camp = replay(&p);
    assert_eq!(camp.players()[0].pack, [31, 0, 0, 0, 1]);
    assert_eq!(camp.nodes()[2].remaining, 0);
    assert_eq!(camp.nodes()[0].remaining, 2);
}

#[test]
fn report_the_shortfall_at_the_actual_source_of_a_transfer() {
    let result = compose(json!([
        {"build":{"player":1,"kind":"storehouse","name":"pantry","at":[253,254]}},
        {"give":{"player":2,"to":"pantry","item":"stone","count":1}},
        {"stock":{"player":3,"item":"stone","count":4}},
        {"take":{"player":3,"from":"pantry","item":"stone","count":3}}
    ]))
    .unwrap_err();
    assert!(matches!(
        result.cause,
        Cause::Refused {
            reason: Refusal::Missing,
            missing: Some([0, 2, 0, 0, 0]),
            ..
        }
    ));
}
