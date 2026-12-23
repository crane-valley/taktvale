use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    process::{self, Command},
};
use taktvale_action::{
    camp::{brief::Brief, store::Store},
    frontier::campaign::{Book, Progress, outline},
};
use taktvale_expedition::{book, game, identity};

struct Port(PathBuf);

impl Port {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("tv-load-{}-pier", process::id()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn invoke(&self, args: &[&str], status: i32) -> Value {
        let cmd = Command::new(env!("CARGO_BIN_EXE_taktvale-expedition"))
            .arg("book")
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap();
        assert_eq!(
            cmd.status.code(),
            Some(status),
            "{args:?} {}",
            String::from_utf8_lossy(&cmd.stdout)
        );
        serde_json::from_slice(&cmd.stdout).unwrap()
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn base() -> Book {
    outline::compose(include_bytes!("../../../action/examples/copper-wake.json")).unwrap()
}

#[test]
fn only_a_provisioned_game_at_the_previewed_end_can_pay() {
    let p = Port::new();
    let world = p.0.join("village");
    let plan = Brief::read(include_bytes!("../../../action/examples/copper-quay.json"))
        .unwrap()
        .compose()
        .unwrap()
        .plan;
    let mut store = Store::create(&world, plan.map.clone()).unwrap();
    store.run_plan(&plan, plan.inputs.len()).unwrap();
    let tip = store.tip();
    let bytes = book::cook(&base()).unwrap();
    let id = identity(&bytes);
    fs::write(p.0.join("before.tvb"), &bytes).unwrap();
    let scene = include_bytes!("../../../viewer/bellback/examples/trail.json");
    let original = game::cook(&base(), scene).unwrap();
    fs::write(p.0.join("before.tvg"), &original).unwrap();
    let provision = [
        "provision",
        "before.tvb",
        &id,
        "village",
        &tip,
        "10000",
        "after.tvb",
    ];
    assert_eq!(p.invoke(&provision, 2)["error"], "settlement_open");
    drop(store);
    let dispatch = p.invoke(&provision, 0);
    assert_eq!(p.invoke(&provision, 2)["error"], "output_exists");
    let expected = dispatch["file_blake3_256"].as_str().unwrap();
    let view = p.invoke(&["inspect", "after.tvb", expected], 0);
    assert_eq!(view["outpost"]["tip"], tip);
    assert_eq!(view["manifest_version"], 2);
    let loaded = fs::read(p.0.join("after.tvb")).unwrap();
    let bound = book::open(&loaded, expected).unwrap();
    let a = book::recook(&bound.book, &bytes, &id).unwrap();
    assert_eq!(a.bytes, loaded);
    assert_eq!(a.reused, vec![1, 2, 3]);
    assert_eq!(a.bytes.len(), bytes.len() + 36);
    let rebuild = Book::read_project(&serde_json::to_vec(&bound.book.project()).unwrap()).unwrap();
    assert_eq!(book::cook(&rebuild).unwrap(), a.bytes);
    let portable = p.invoke(
        &[
            "provision",
            "before.tvg",
            &identity(&original),
            "village",
            &tip,
            "10000",
            "after.tvg",
        ],
        0,
    );
    let file = portable["file_blake3_256"].as_str().unwrap();
    let output = fs::read(p.0.join("after.tvg")).unwrap();
    let opened = game::open(&output, file).unwrap();
    assert_eq!(opened.scene, scene);
    assert_eq!(opened.product, loaded);
    assert_ne!(dispatch["campaign"], dispatch["original_campaign"]);
    assert_eq!(portable["campaign"], dispatch["campaign"]);
    p.invoke(&["run", "after.tvb", expected, "ferry", "first"], 0);
    let check = ["cargo", "after.tvg", file, "village", "first"];
    assert_eq!(p.invoke(&check, 2)["error"], "journey_incomplete");
    p.invoke(
        &[
            "resume",
            "after.tvb",
            expected,
            "first",
            "grove",
            "finished",
        ],
        0,
    );
    let receipt = fs::read(p.0.join("finished")).unwrap();
    assert!(Progress::read(&base(), &receipt).is_err());
    let preview = ["cargo", "after.tvg", file, "village", "finished"];
    let summary = p.invoke(&preview, 0);
    assert_eq!(summary["committed"], false);
    assert_eq!(summary["sent"], json!([4, 2, 2, 0, 0]));
    let pay = |target: &str, status| {
        p.invoke(
            &[
                "deliver",
                "after.tvb",
                expected,
                "village",
                "finished",
                target,
            ],
            status,
        )
    };
    assert_eq!(pay(&tip, 2)["error"], "different_delivery");
    assert_eq!(Store::open(&world).unwrap().tip(), tip);
    let final_tip = summary["next_tip"].as_str().unwrap();
    let changes = pay(final_tip, 0);
    assert_eq!(changes["committed"], true);
    assert_eq!(changes["after"], summary["after"]);
    assert_eq!(pay(final_tip, 2)["error"], "settlement_changed");
    let home = Store::open(&world).unwrap();
    assert_eq!(home.tip(), final_tip);
    assert_eq!(json!(home.camp().buildings()[0].stock), changes["after"]);
    assert!(home.camp().ledger().balanced);
}

#[test]
fn plain_manifests_do_not_accept_an_outpost_or_an_empty_binding() {
    for (version, origin) in [(1, true), (2, false), (3, true)] {
        let mut v = base().project();
        v["campaign"]["version"] = json!(version);
        if origin {
            v["campaign"]["outpost"] = json!({"tip":"a".repeat(64),"storehouse":10000});
        }
        assert!(Book::read_project(&serde_json::to_vec(&v).unwrap()).is_err());
    }
    for (name, id) in [
        ("0".repeat(63), 10000),
        ("X".repeat(64), 10000),
        ("b".repeat(64), 0),
    ] {
        let mut v = base().project();
        v["campaign"]["version"] = json!(2);
        v["campaign"]["outpost"] = json!({"tip":name,"storehouse":id});
        assert!(Book::read_project(&serde_json::to_vec(&v).unwrap()).is_err());
    }
}
