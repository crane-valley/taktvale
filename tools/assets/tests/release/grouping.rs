use super::{Temp, call, create_player, inventory, write};
use anyhow::Result;
use serde_json::{Value, json};
use std::{fs, path::Path};
use taktvale_assets::Store;
use taktvale_pack::release::publish;

const PLAN: &str = "plan-groups";

fn profile(file: &Path, key: &[u8; 32], revision: u64) -> Result<()> {
    let publisher = blake3::Hash::from_bytes(publish::public_key(key)?);
    write(
        file,
        &json!({"version":1,"game":9,"target":3,"revision":revision,
        "protection":"encrypted","publisher":publisher.to_hex().as_str()}),
    )
}

fn rules(limit: u64) -> Value {
    json!({"version":1,"game":9,"target":3,"max_group_bytes":limit})
}

fn list(products: Value) -> Value {
    json!({"version":1,"target":3,"products":products})
}

#[test]
fn planned_groups_publish_exact_sizes_and_reuse_unchanged_components() -> Result<()> {
    let temp = Temp::new("planner")?;
    let root = &temp.0;
    let signer = publish::random_key()?;
    let content = publish::random_key()?;
    let signing = &[&*signer, &*content];
    let objects = root.join("objects");
    fs::create_dir(&objects)?;
    let store = Store::open(&objects)?;
    let input = |id, data: &[u8], deps: &[u32]| -> Result<Value> {
        let source = root.join("data");
        fs::write(&source, data)?;
        let (cooked, _) = store.register(&source)?;
        Ok(json!({"id":id,"kind":1,"version":1,"cooked":cooked,"dependencies":deps}))
    };
    let policy = root.join("profile.json");
    profile(&policy, &signer, 1)?;
    let inventory_file = root.join("inventory.json");
    let controls = root.join("rules.json");
    let previous = root.join("assignment");
    let plan = root.join("release.json");
    let a = root.join("first");
    let b = root.join("second");
    let manifest = root.join("game/Cargo.toml");
    create_player(root, &manifest)?;
    let notices = root.join("notices");
    fs::write(&notices, "Synthetic input")?;
    let package = |assignment: &Path| {
        write(
            &plan,
            &json!({
                "version":1,"game":9,"store":objects,"manifest":manifest,"bin":"fixture",
                "features":["shipping"],"notices":notices,"groups":assignment
            }),
        )
    };
    let mut products = vec![
        input(10, &vec![3; 65537], &[12, 11])?,
        input(11, b"leaf", &[])?,
        input(12, b"part", &[])?,
        input(20, b"before", &[])?,
        input(21, b"stable", &[])?,
    ];
    write(&inventory_file, &list(json!(products)))?;
    let mut settings = rules(66288);
    settings["frequent"] = json!([20]);
    write(&controls, &settings)?;
    let run = |dest: &Path, ok| call(PLAN, &[&policy, &inventory_file, &controls, dest], &[], ok);
    let first = run(&previous, true)?;
    assert_eq!(first["objects_verified"], false);
    let groups = &first["assignment"]["groups"];
    assert_eq!(groups.as_array().unwrap().len(), 3);
    assert_eq!(groups[0]["sealed_bytes"], 66288);
    assert_eq!(groups[0]["history"], json!([[10, 0], [11, 0], [12, 0]]));
    assert_eq!(groups[1]["frequency"], "frequent");
    run(&previous, false)?;
    products[0]["dependencies"] = json!([11, 12]);
    products.reverse();
    write(&inventory_file, &list(json!(products)))?;
    let reordered = root.join("reordered");
    assert_eq!(first, run(&reordered, true)?);
    assert_eq!(inventory(&previous)?, inventory(&reordered)?);
    settings["max_group_bytes"] = json!(66287);
    write(&controls, &settings)?;
    let rejected = root.join("too small");
    run(&rejected, false)?;
    assert!(!rejected.exists());

    package(&previous)?;
    let publish = "package-release";
    let nested = previous.join("release");
    let rejected = call(publish, &[&policy, &plan, &nested], signing, false)?;
    assert_eq!(
        rejected["cause"],
        "Store, cache and descriptions must be disjoint"
    );
    assert!(!nested.exists());
    let file = previous.join("group-00000001.json");
    let original = fs::read(&file)?;
    fs::write(&file, b"{}")?;
    let rejected = call(publish, &[&policy, &plan, &a], signing, false)?;
    assert_eq!(rejected["cause"], "planned list changed for group 1");
    assert!(!a.exists());
    fs::write(&file, original)?;
    call(publish, &[&policy, &plan, &a], signing, true)?;
    let old = a.join("Taktvale");
    for group in groups.as_array().unwrap() {
        let id = group["id"].as_u64().unwrap();
        let name = format!("group-{id:08x}.tvseal");
        assert_eq!(group["sealed_bytes"], fs::metadata(old.join(name))?.len());
    }
    profile(&policy, &signer, 2)?;
    let rejected = call(publish, &[&policy, &plan, &b], signing, false)?;
    assert_eq!(rejected["cause"], "wrong assignment policy or revision");
    assert!(!b.exists());
    products[1] = input(20, b"after", &[])?;
    write(&inventory_file, &list(json!(products)))?;
    write(&controls, &rules(66288))?;
    let next = root.join("next assignment");
    let prev = Path::new("--previous");
    let report = call(
        PLAN,
        &[&policy, &inventory_file, &controls, prev, &previous, &next],
        &[],
        true,
    )?;
    assert_eq!(report["same_lists"], json!([1, 3]));
    assert_eq!(report["assignment"]["groups"][1]["frequency"], "occasional");
    package(&next)?;
    let second = call(
        publish,
        &[&policy, &plan, prev, Path::new("1"), &old, &b],
        signing,
        true,
    )?;
    assert_eq!(second["reused"], json!([1, 3]));
    assert_eq!(
        second["update"]["files"],
        json!(["catalog.tvset", "group-00000002.tvseal"])
    );
    assert_eq!(second["update"]["install_verified"], true);
    Ok(())
}

fn product(id: u32, size: u64, version: u32) -> Value {
    json!({"id":id,"kind":1,"version":version,"dependencies":[],
        "cooked":{"algorithm":"blake3-256","digest":"1".repeat(64),"bytes":size}})
}

#[test]
fn grouping_rejects_ambiguous_inputs_and_bounds_whole_components() -> Result<()> {
    let temp = Temp::new("group-errors")?;
    let root = &temp.0;
    let policy = root.join("profile.json");
    let authority = publish::random_key()?;
    profile(&policy, &authority, 2)?;
    let controls = root.join("rules.json");
    let source = root.join("list.json");
    let output = root.join("new");
    let run = |ok| call(PLAN, &[&policy, &source, &controls, &output], &[], ok);
    let first = product(1, 100, 1);
    let mut child = product(2, 100, 1);
    child["dependencies"] = json!([1]);
    let mut broken = first.clone();
    broken["dependencies"] = json!([2]);
    let mut twice = child.clone();
    twice["dependencies"] = json!([1, 1]);
    write(&controls, &rules(1 << 20))?;
    for data in [
        json!([]),
        json!([child]),
        json!([first, first]),
        json!([child, broken]),
        json!([twice, first]),
        json!([product(0, 10, 1)]),
        json!([product(1, 0, 1)]),
    ] {
        write(&source, &list(data))?;
        run(false)?;
        assert!(!output.exists());
    }
    write(&source, &list(json!([first, child])))?;
    for change in [
        json!({"game":10}),
        json!({"target":99}),
        json!({"version":0}),
        json!({"max_group_bytes":0}),
        json!({"frequent":[1,1]}),
        json!({"occasional":[3]}),
        json!({"frequent":[1],"occasional":[1]}),
        json!({"extra":true}),
    ] {
        let mut spec = rules(1 << 20);
        spec.as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        write(&controls, &spec)?;
        run(false)?;
        assert!(!output.exists());
    }
    let mut hints = rules(1 << 20);
    hints["frequent"] = json!([1]);
    write(&controls, &hints)?;
    let ok = run(true)?;
    assert_eq!(ok["assignment"]["groups"][0]["frequency"], "frequent");
    assert_eq!(
        ok["assignment"]["groups"][0]["history"],
        json!([[1, 0], [2, 0]])
    );
    let size = 1u64 << 32;
    write(&controls, &rules(5 * size))?;
    write(
        &source,
        &list(json!([product(1, size, 1), product(2, size, 1)])),
    )?;
    let large = root.join("large");
    let ok = call(PLAN, &[&policy, &source, &controls, &large], &[], true)?;
    assert_eq!(ok["assignment"]["groups"].as_array().unwrap().len(), 2);
    let mut huge = product(2, size, 1);
    huge["dependencies"] = json!([1]);
    write(&source, &list(json!([product(1, size, 1), huge])))?;
    let refused = root.join("oversized");
    call(PLAN, &[&policy, &source, &controls, &refused], &[], false)?;
    assert!(!refused.exists());
    Ok(())
}

#[test]
fn history_is_bounded_and_retired_groups_are_never_reassigned() -> Result<()> {
    let temp = Temp::new("history")?;
    let root = &temp.0;
    let policy = root.join("profile.json");
    let authority = publish::random_key()?;
    let controls = root.join("rules.json");
    let source = root.join("inventory.json");
    write(&controls, &rules(1 << 20))?;
    let stage = |n: u64| root.join(format!("revision-{n}"));
    let plan = |n: u64, products: Value| -> Result<Value> {
        profile(&policy, &authority, n)?;
        write(&source, &list(products))?;
        let output = stage(n);
        if n == 1 {
            call(PLAN, &[&policy, &source, &controls, &output], &[], true)
        } else {
            call(
                PLAN,
                &[
                    &policy,
                    &source,
                    &controls,
                    Path::new("--previous"),
                    &stage(n - 1),
                    &output,
                ],
                &[],
                true,
            )
        }
    };
    let stable = product(5, 100, 1);
    let first = plan(1, json!([stable, product(6, 50, 1)]))?;
    assert_eq!(first["assignment"]["groups"].as_array().unwrap().len(), 1);
    for n in 2..=12 {
        let changing = product(6, 50, n.min(4) as u32);
        let report = plan(n, json!([stable, changing]))?;
        let groups = &report["assignment"]["groups"];
        assert_eq!(groups[0]["id"], 1);
        assert_eq!(groups[0]["history"], json!([[5, 0]]));
        assert_eq!(groups[1]["id"], 2);
        if n == 4 {
            assert_eq!(groups[1]["frequency"], "frequent");
            assert_eq!(groups[1]["history"], json!([[6, 7]]));
        }
        if n == 12 {
            assert_eq!(groups[1]["frequency"], "stable");
            assert_eq!(groups[1]["history"], json!([[6, 0]]));
            assert_eq!(report["same_lists"], json!([1, 2]));
        }
    }
    let removed = plan(13, json!([stable]))?;
    assert_eq!(removed["removed"], json!([2]));
    let added = plan(14, json!([stable, product(7, 50, 1)]))?;
    assert_eq!(added["assignment"]["groups"][1]["id"], 3);
    assert_eq!(added["same_lists"], json!([1]));
    let prior = stage(14);
    let wrong = stage(15);
    let refuse = || {
        call(
            PLAN,
            &[
                &policy,
                &source,
                &controls,
                Path::new("--previous"),
                &prior,
                &wrong,
            ],
            &[],
            false,
        )
    };
    refuse()?;
    profile(&policy, &authority, 15)?;
    let record = prior.join("assignment.json");
    let original: Value = serde_json::from_slice(&fs::read(&record)?)?;
    for (field, value) in [
        ("/allocated_through", json!(1)),
        ("/encrypted", json!(false)),
        ("/groups/0/history/0/0", json!(99)),
        ("/groups/0/history/0/1", json!(255)),
        ("/groups/0/sealed_bytes", json!(10)),
        ("/groups/0/list_blake3_256", json!("0".repeat(64))),
    ] {
        let mut bad = original.clone();
        *bad.pointer_mut(field).unwrap() = value;
        write(&record, &bad)?;
        refuse()?;
        assert!(!wrong.exists());
    }
    Ok(())
}

#[test]
fn expiration_alone_preserves_membership_and_respects_preexisting_ids() -> Result<()> {
    let temp = Temp::new("recent changes")?;
    let root = &temp.0;
    let policy = root.join("profile.json");
    let signer = publish::random_key()?;
    let controls = root.join("rules.json");
    let source = root.join("inventory.json");
    let mut hints = rules(1 << 20);
    hints["reserve_through"] = json!(60);
    write(&controls, &hints)?;
    let mut prior = None;
    for n in 1..=12u64 {
        profile(&policy, &signer, n)?;
        let left = product(1, 300, n.min(2) as u32);
        let right = product(2, 90, if n == 12 { 4 } else { n.min(3) as u32 });
        write(&source, &list(json!([right, left])))?;
        let dest = root.join(format!("plan-{n}"));
        let mut args = vec![policy.as_path(), &source, &controls];
        if let Some(dir) = prior.as_deref() {
            args.extend([Path::new("--previous"), dir]);
        }
        args.push(&dest);
        let result = call(PLAN, &args, &[], true)?;
        let groups = result["assignment"]["groups"].as_array().unwrap();
        assert_eq!(groups[0]["id"], 61);
        if (4..=11).contains(&n) {
            assert_eq!(result["same_lists"], json!([61]));
            assert_eq!(groups.len(), 1);
        }
        if n == 10 {
            assert_eq!(groups[0]["history"], json!([[1, 0], [2, 128]]));
            assert_eq!(groups[0]["frequency"], "occasional");
        }
        if n == 12 {
            assert_eq!(groups[1]["id"], 62);
        }
        write(&controls, &rules(1 << 20))?;
        prior = Some(dest);
    }
    let mut joined = product(2, 90, 4);
    joined["dependencies"] = json!([1]);
    write(&source, &list(json!([joined, product(1, 300, 2)])))?;
    profile(&policy, &signer, 13)?;
    let from = prior.unwrap();
    let dest = root.join("joined");
    let result = call(
        PLAN,
        &[
            &policy,
            &source,
            &controls,
            Path::new("--previous"),
            &from,
            &dest,
        ],
        &[],
        true,
    )?;
    assert_eq!(result["removed"], json!([61, 62]));
    assert_eq!(result["assignment"]["groups"][0]["id"], 63);
    let mut spec = rules(1 << 20);
    spec["reserve_through"] = json!(u32::MAX);
    write(&controls, &spec)?;
    let refused = root.join("limit");
    let fail = call(PLAN, &[&policy, &source, &controls, &refused], &[], false)?;
    assert_eq!(fail["cause"], "group IDs exhausted");
    write(&controls, &rules(408))?;
    let rows: Vec<_> = (1..=1025).map(|id| product(id, 20, 1)).collect();
    write(&source, &list(json!(rows)))?;
    let fail = call(PLAN, &[&policy, &source, &controls, &refused], &[], false)?;
    assert_eq!(fail["cause"], "group limit reached");
    assert!(!refused.exists());
    Ok(())
}
