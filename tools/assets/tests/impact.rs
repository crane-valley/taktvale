use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};
use taktvale_assets::{Graph, cook::Recipe, impact::analyze};

const A: &str = "11111111-1111-4111-8111-111111111111";
const B: &str = "22222222-2222-4222-8222-222222222222";
const C: &str = "33333333-3333-4333-8333-333333333333";
const D: &str = "44444444-4444-4444-8444-444444444444";
const E: &str = "55555555-5555-4555-8555-555555555555";
static TEST_ID: AtomicU64 = AtomicU64::new(0);

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Result<Self> {
        let number = TEST_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!(".cook-impact-{}-{number}", std::process::id()));
        fs::create_dir(&path)?;
        let fixture = Self(path);
        for side in ["old", "new"] {
            fs::create_dir(fixture.0.join(side))?;
        }
        Ok(fixture)
    }

    fn write(&self, side: &str, assets: &[Value], products: &[Value]) -> Result<()> {
        for document in assets {
            let id = document["id"].as_str().context("Asset ID")?;
            let path = self.0.join(side).join(format!("{id}.json"));
            fs::write(path, document.to_string())?;
        }
        self.plan(side, &plan(products).to_string())
    }

    fn plan(&self, side: &str, text: &str) -> Result<()> {
        fs::write(self.plan_path(side), text)?;
        Ok(())
    }

    fn plan_path(&self, side: &str) -> PathBuf {
        self.0.join(format!("{side}.json"))
    }

    fn graph(&self, side: &str) -> Result<Graph> {
        Graph::open(&self.0.join(side))
    }

    fn analyze(&self) -> Result<Value> {
        analyze(
            &self.graph("old")?,
            &self.plan_path("old"),
            &self.graph("new")?,
            &self.plan_path("new"),
        )
    }

    fn command(&self) -> Result<(bool, Value)> {
        let output = Command::new(env!("CARGO_BIN_EXE_taktvale-assets"))
            .arg("cook-impact")
            .arg(self.0.join("old"))
            .arg(self.plan_path("old"))
            .arg(self.0.join("new"))
            .arg(self.plan_path("new"))
            .output()?;
        Ok((
            output.status.success(),
            serde_json::from_slice(&output.stdout)?,
        ))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn identity(text: &str) -> Value {
    json!({
        "algorithm": "blake3-256",
        "digest": blake3::hash(text.as_bytes()).to_hex().to_string(),
        "bytes": text.len(),
    })
}

fn asset(id: &str, kind: &str, source: &str, dependencies: &[&str]) -> Value {
    json!({
        "version": 1, "id": id, "type": kind, "dependencies": dependencies,
        "settings": {}, "source": identity(source),
    })
}

fn slot(name: &str, root: &str, roles: &[(&str, &str, &str)]) -> Value {
    let dependencies = roles
        .iter()
        .map(|(consumer, dependency, role)| {
            json!({"consumer": consumer, "dependency": dependency, "role": role})
        })
        .collect::<Vec<_>>();
    json!({
        "name": name,
        "root": root,
        "recipe": {
            "version": 1,
            "target": {"platform": "common", "profile": "collision-v1"},
            "product": "collision",
            "format_version": 1,
            "importer": {"version": "1.2", "build": identity("importer")},
            "cooker": {"version": "2.3", "build": identity("cooker")},
            "configuration": identity("{}"),
            "dependencies": dependencies,
        },
    })
}

fn client(mut slot: Value) -> Value {
    slot["recipe"]["target"] = json!({"platform": "windows-x64-d3d12", "profile": "full"});
    slot["recipe"]["product"] = json!("render-geometry");
    slot
}

fn plan(products: &[Value]) -> Value {
    json!({"version": 1, "products": products})
}

fn replace(document: &Value, pointer: &str, value: Value) -> Value {
    let mut changed = document.clone();
    *changed.pointer_mut(pointer).unwrap() = value;
    changed
}

fn product<'a>(report: &'a Value, name: &str) -> &'a Value {
    report["products"]
        .as_array()
        .unwrap()
        .iter()
        .find(|product| product["name"] == name)
        .unwrap()
}

#[test]
fn equivalent_declarations_leave_products_unchanged() -> Result<()> {
    let fixture = Fixture::new()?;
    let roles = [(A, B, "geometry"), (A, C, "mask")];
    let first = slot("first", A, &roles);
    let second = slot("second", B, &[]);
    let mut root = asset(A, "mesh", "root", &[B, C]);
    root["settings"] = json!({"scale": 1});
    let vertices = asset(B, "mesh", "vertices", &[]);
    let pixels = asset(C, "texture", "pixels", &[]);
    fixture.write(
        "old",
        &[
            root.clone(),
            vertices.clone(),
            pixels.clone(),
            asset(D, "binary", "unrelated", &[]),
        ],
        &[first.clone(), second.clone()],
    )?;

    root["dependencies"] = json!([C, B]);
    root["settings"] = json!({"scale": 1.0, "flip_v": null});
    fixture.write(
        "new",
        &[
            root,
            vertices,
            pixels,
            asset(D, "shader", "unrelated and changed", &[]),
        ],
        &[second.clone(), slot("first", A, &[roles[1], roles[0]])],
    )?;
    let descriptions = fixture.0.join("new");
    fs::rename(
        descriptions.join(format!("{A}.json")),
        descriptions.join("renamed.json"),
    )?;

    let graph = fixture.graph("old")?;
    let key = |product: &Value| -> Result<String> {
        let path = fixture.0.join("recipe.json");
        fs::write(&path, product["recipe"].to_string())?;
        let root = product["root"].as_str().context("Product root")?;
        Ok(graph.cook_key(root, &Recipe::open(&path)?)?.to_string())
    };
    let (first_key, second_key) = (key(&first)?, key(&second)?);
    assert_eq!(
        fixture.analyze()?,
        json!({
            "ok": true,
            "version": 1,
            "payloads_verified": false,
            "rebuild": [],
            "products": [
                {
                    "name": "first", "status": "unchanged",
                    "before": first_key, "after": first_key,
                    "reasons": [], "reasons_omitted": 0,
                },
                {
                    "name": "second", "status": "unchanged",
                    "before": second_key, "after": second_key,
                    "reasons": [], "reasons_omitted": 0,
                },
            ],
        })
    );
    Ok(())
}

#[test]
fn shared_inputs_rebuild_only_their_dependents() -> Result<()> {
    let fixture = Fixture::new()?;
    let assets = |shared: &str, client_only: &str| {
        [
            asset(A, "scene", "common root", &[C, E]),
            asset(B, "mesh", client_only, &[C]),
            asset(C, "binary", shared, &[]),
            asset(D, "mesh", "standalone", &[]),
            asset(E, "mesh", "part", &[C]),
        ]
    };
    let products = [
        slot(
            "collision",
            A,
            &[(A, C, "bounds"), (A, E, "mesh"), (E, C, "vertex-data")],
        ),
        client(slot("geometry", B, &[(B, C, "vertex-data")])),
        slot("standalone", D, &[]),
    ];
    fixture.write("old", &assets("shared v1", "client v1"), &products)?;

    fixture.write("new", &assets("shared v2", "client v1"), &products)?;
    let report = fixture.analyze()?;
    assert_eq!(report["rebuild"], json!(["collision", "geometry"]));
    for name in ["collision", "geometry"] {
        let changed = product(&report, name);
        assert_eq!(changed["status"], "changed");
        assert_ne!(changed["before"], changed["after"]);
        assert_eq!(
            changed["reasons"],
            json!([{
                "kind": "asset_changed", "asset": C, "field": "source",
                "before": identity("shared v1"), "after": identity("shared v2"),
            }])
        );
    }
    assert_eq!(product(&report, "standalone")["status"], "unchanged");

    fixture.write("new", &assets("shared v1", "client v2"), &products)?;
    let report = fixture.analyze()?;
    assert_eq!(report["rebuild"], json!(["geometry"]));
    assert_eq!(product(&report, "collision")["status"], "unchanged");
    Ok(())
}

#[test]
fn compare_each_key_and_reverse_the_change_across_a_diamond() -> Result<()> {
    let fixture = Fixture::new()?;
    let assets = [
        asset(A, "scene", "scene", &[B, C]),
        asset(B, "mesh", "mesh", &[D]),
        asset(C, "material", "material", &[D]),
        asset(D, "binary", "shared", &[]),
        asset(E, "binary", "other", &[]),
    ];
    let products = [
        client(slot(
            "scene",
            A,
            &[
                (A, B, "mesh"),
                (A, C, "material"),
                (B, D, "vertices"),
                (C, D, "mask"),
            ],
        )),
        slot("mesh", B, &[(B, D, "vertices")]),
        slot("other", E, &[]),
    ];
    fixture.write("old", &assets, &products)?;
    let old = fixture.graph("old")?;
    let old_plan = fixture.plan_path("old");
    let new_plan = fixture.plan_path("new");
    for (i, expected) in [
        &["scene"][..],
        &["mesh", "scene"],
        &["scene"],
        &["mesh", "scene"],
        &["other"],
    ]
    .iter()
    .enumerate()
    {
        let mut changed = assets.clone();
        changed[i]["source"] = identity("replacement");
        fixture.write("new", &changed, &products)?;
        let new = fixture.graph("new")?;
        let forward = analyze(&old, &old_plan, &new, &new_plan)?;
        let reverse = analyze(&new, &new_plan, &old, &old_plan)?;
        assert_eq!(forward["rebuild"], json!(expected));
        assert_eq!(reverse["rebuild"], forward["rebuild"]);
        for entry in &products {
            let name = entry["name"].as_str().context("Product name")?;
            let root = entry["root"].as_str().context("Product root")?;
            let path = fixture.0.join("recipe.json");
            fs::write(&path, entry["recipe"].to_string())?;
            let recipe = Recipe::open(&path)?;
            let before = old.cook_key(root, &recipe)?.to_string();
            let after = new.cook_key(root, &recipe)?.to_string();
            let forward = product(&forward, name);
            let reverse = product(&reverse, name);
            assert_eq!(forward["before"], before);
            assert_eq!(forward["after"], after);
            assert_eq!(reverse["before"], after);
            assert_eq!(reverse["after"], before);
            assert_eq!(
                forward["reasons"].as_array().unwrap().len(),
                usize::from(before != after)
            );
        }
    }
    Ok(())
}

#[test]
fn full_plans_keep_all_added_and_removed_names() -> Result<()> {
    let fixture = Fixture::new()?;
    let products = |side: &str| {
        (0..128)
            .rev()
            .map(|index| slot(&format!("{side}.+_{index:058}"), A, &[]))
            .collect::<Vec<_>>()
    };
    for side in ["old", "new"] {
        let entries = products(side);
        fixture.write(side, &[asset(A, "mesh", "one", &[])], &entries)?;
        let mut text = plan(&entries).to_string();
        text.push_str(&" ".repeat((1 << 20) - text.len()));
        fixture.plan(side, &text)?;
    }
    let report = fixture.analyze()?;
    let added = products("new")
        .into_iter()
        .rev()
        .map(|item| item["name"].clone())
        .collect::<Vec<_>>();
    assert_eq!(report["rebuild"], json!(added));
    assert_eq!(report["products"].as_array().unwrap().len(), 256);
    Ok(())
}

#[test]
fn asset_changes_are_reported_by_field() -> Result<()> {
    let fixture = Fixture::new()?;
    let products = [slot("product", A, &[])];
    fixture.write("old", &[asset(A, "mesh", "before", &[])], &products)?;
    let mut changed = asset(A, "binary", "after", &[]);
    changed["settings"] = json!({"scale": 2.0, "flip_v": false});
    fixture.write("new", &[changed], &products)?;
    assert_eq!(
        product(&fixture.analyze()?, "product")["reasons"],
        json!([
            {
                "kind": "asset_changed", "asset": A, "field": "type",
                "before": "mesh", "after": "binary",
            },
            {
                "kind": "asset_changed", "asset": A, "field": "source",
                "before": identity("before"), "after": identity("after"),
            },
            {
                "kind": "asset_changed", "asset": A, "field": "settings.scale",
                "before": null, "after": 2.0,
            },
            {
                "kind": "asset_changed", "asset": A, "field": "settings.flip_v",
                "before": null, "after": false,
            },
        ])
    );
    Ok(())
}

#[test]
fn recipe_and_root_changes_are_reported_by_field() -> Result<()> {
    let fixture = Fixture::new()?;
    let assets = [
        asset(A, "mesh", "first", &[]),
        asset(B, "mesh", "second", &[]),
    ];
    let original = slot("product", A, &[]);
    fixture.write("old", &assets, std::slice::from_ref(&original))?;

    for (field, after) in [
        ("target.profile", json!("collision-v2")),
        ("product", json!("navigation")),
        ("format_version", json!(2)),
        ("importer.version", json!("1.3")),
        ("importer.build", identity("changed")),
        ("cooker.version", json!("2.4")),
        ("cooker.build", identity("changed")),
        ("configuration", identity("changed")),
    ] {
        let pointer = format!("/recipe/{}", field.replace('.', "/"));
        let before = original.pointer(&pointer).context("Recipe field")?;
        let changed = replace(&original, &pointer, after.clone());
        fixture.write("new", &assets, &[changed])?;
        let report = fixture.analyze()?;
        assert_eq!(report["rebuild"], json!(["product"]), "{field}");
        assert_eq!(
            product(&report, "product")["reasons"],
            json!([{
                "kind": "recipe_changed", "field": field,
                "before": before, "after": after,
            }])
        );
    }

    fixture.write("new", &assets, &[client(original.clone())])?;
    assert_eq!(
        product(&fixture.analyze()?, "product")["reasons"],
        json!([
            {
                "kind": "recipe_changed", "field": "target.platform",
                "before": "common", "after": "windows-x64-d3d12",
            },
            {
                "kind": "recipe_changed", "field": "target.profile",
                "before": "collision-v1", "after": "full",
            },
            {
                "kind": "recipe_changed", "field": "product",
                "before": "collision", "after": "render-geometry",
            },
        ])
    );

    fixture.write("new", &assets, &[slot("product", B, &[])])?;
    assert_eq!(
        product(&fixture.analyze()?, "product")["reasons"],
        json!([
            {"kind": "root_changed", "before": A, "after": B},
            {"kind": "asset_added", "asset": B},
            {"kind": "asset_removed", "asset": A},
        ])
    );
    Ok(())
}

#[test]
fn edge_and_role_changes_precede_closure_membership() -> Result<()> {
    let fixture = Fixture::new()?;
    let assets = |dependency: &str| {
        [
            asset(A, "mesh", "root", &[dependency]),
            asset(B, "mesh", "first", &[D]),
            asset(C, "mesh", "second", &[]),
            asset(D, "binary", "nested", &[]),
        ]
    };
    let nested = (B, D, "vertex-data");
    fixture.write(
        "old",
        &assets(B),
        &[slot("product", A, &[(A, B, "base"), nested])],
    )?;

    fixture.write(
        "new",
        &assets(B),
        &[slot("product", A, &[(A, B, "detail"), nested])],
    )?;
    assert_eq!(
        product(&fixture.analyze()?, "product")["reasons"],
        json!([{
            "kind": "dependency_role_changed", "consumer": A, "dependency": B,
            "before": "base", "after": "detail",
        }])
    );

    fixture.write("new", &assets(C), &[slot("product", A, &[(A, C, "base")])])?;
    assert_eq!(
        product(&fixture.analyze()?, "product")["reasons"],
        json!([
            {"kind": "dependency_removed", "consumer": A, "dependency": B, "role": "base"},
            {"kind": "dependency_added", "consumer": A, "dependency": C, "role": "base"},
            {"kind": "asset_added", "asset": C},
            {"kind": "asset_removed", "asset": B},
            {"kind": "asset_removed", "asset": D},
        ])
    );
    Ok(())
}

#[test]
fn added_and_removed_products_and_empty_plans() -> Result<()> {
    let fixture = Fixture::new()?;
    let assets = [asset(A, "mesh", "root", &[])];
    let kept = slot("kept", A, &[]);
    fixture.write("old", &assets, &[slot("gone", A, &[]), kept.clone()])?;
    fixture.write("new", &assets, &[kept, slot("fresh", A, &[])])?;
    let report = fixture.analyze()?;
    let key = &product(&report, "kept")["after"];
    assert_eq!(report["rebuild"], json!(["fresh"]));
    assert_eq!(
        report["products"],
        json!([
            {
                "name": "fresh", "status": "added", "before": null, "after": key,
                "reasons": [{"kind": "product_added", "root": A}], "reasons_omitted": 0,
            },
            {
                "name": "gone", "status": "removed", "before": key, "after": null,
                "reasons": [{"kind": "product_removed", "root": A}], "reasons_omitted": 0,
            },
            {
                "name": "kept", "status": "unchanged", "before": key, "after": key,
                "reasons": [], "reasons_omitted": 0,
            },
        ])
    );

    fixture.write("new", &[], &[])?;
    let report = fixture.analyze()?;
    assert_eq!(report["rebuild"], json!([]));
    assert_eq!(product(&report, "gone")["status"], "removed");
    assert_eq!(product(&report, "kept")["status"], "removed");

    fixture.write("old", &[], &[])?;
    assert_eq!(
        fixture.analyze()?,
        json!({
            "ok": true, "version": 1, "payloads_verified": false,
            "rebuild": [], "products": [],
        })
    );
    Ok(())
}

#[test]
fn truncated_reasons_are_counted_and_keep_the_rebuild_list() -> Result<()> {
    let fixture = Fixture::new()?;
    let ids = (0..40)
        .map(|i| format!("{i:08x}-0000-4000-8000-000000000000"))
        .collect::<Vec<_>>();
    let dependencies = ids.iter().map(String::as_str).collect::<Vec<_>>();
    let roles = dependencies
        .iter()
        .map(|&id| (A, id, "part"))
        .collect::<Vec<_>>();
    for side in ["old", "new"] {
        let mut assets = ids
            .iter()
            .map(|id| asset(id, "binary", side, &[]))
            .collect::<Vec<_>>();
        assets.push(asset(A, "scene", "root", &dependencies));
        assets.push(asset(B, "binary", side, &[]));
        fixture.write(
            side,
            &assets,
            &[slot("wide", A, &roles), slot("narrow", B, &[])],
        )?;
    }

    let report = fixture.analyze()?;
    assert_eq!(report["rebuild"], json!(["narrow", "wide"]));
    let wide = product(&report, "wide");
    let listed = wide["reasons"]
        .as_array()
        .context("Reasons")?
        .iter()
        .map(|reason| reason["asset"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(listed, dependencies[..32]);
    assert_eq!(wide["reasons_omitted"], json!(8));
    assert_eq!(product(&report, "narrow")["reasons_omitted"], json!(0));
    Ok(())
}

#[test]
fn invalid_plans_fail_on_either_side() -> Result<()> {
    let fixture = Fixture::new()?;
    let assets = [
        asset(A, "mesh", "root", &[B]),
        asset(B, "binary", "part", &[]),
        asset(D, "shader", "shader", &[]),
    ];
    let entry = slot("product", A, &[(A, B, "geometry")]);
    let valid = plan(std::slice::from_ref(&entry));
    for side in ["old", "new"] {
        fixture.write(side, &assets, &[])?;
    }

    let mut cases = [
        ("/version", json!(2), "Unsupported cook plan version"),
        ("/products", json!({}), "Invalid cook plan"),
        (
            "/products/0",
            json!(["product", A, entry["recipe"]]),
            "Invalid cook plan",
        ),
        ("/products/0/name", json!(""), "products[0].name"),
        ("/products/0/name", json!("Product"), "products[0].name"),
        ("/products/0/name", json!("a/b"), "products[0].name"),
        (
            "/products/0/name",
            json!("a".repeat(65)),
            "products[0].name",
        ),
        ("/products/0/root", json!("root"), "Cook root UUID"),
        ("/products/0/root", json!(C), "Missing asset"),
        ("/products/0/root", json!(D), "unsupported shader"),
        ("/products/0/recipe", json!([]), "Invalid cook plan"),
        (
            "/products/0/recipe/version",
            json!(2),
            "Unsupported cook recipe version",
        ),
        (
            "/products/0/recipe/target",
            json!({"platform": "windows-x64-d3d12", "profile": "full"}),
            "incompatible with the cook target",
        ),
        (
            "/products/0/recipe/target/platform",
            json!("unknown"),
            "Invalid cook plan",
        ),
        (
            "/products/0/recipe/dependencies",
            json!([]),
            "Missing cook role",
        ),
        (
            "/products/0/recipe/dependencies/0/role",
            json!("../part"),
            "Cook role for asset",
        ),
    ]
    .into_iter()
    .map(|(pointer, value, expected)| (replace(&valid, pointer, value).to_string(), expected))
    .collect::<Vec<_>>();

    let mut unknown = valid.clone();
    unknown["products"][0]["command"] = json!("run");
    cases.push((unknown.to_string(), "Invalid cook plan"));
    cases.push((
        plan(&[entry.clone(), entry.clone()]).to_string(),
        "Duplicate product name product",
    ));
    let crowded = (0..129)
        .map(|i| replace(&entry, "/name", json!(format!("p{i}"))))
        .collect::<Vec<_>>();
    cases.push((plan(&crowded).to_string(), "Too many products"));
    for text in [
        "",
        "[1,[]]",
        r#"{"version":1}"#,
        r#"{"version":1,"products":[]} {}"#,
        r#"{"version":1,"version":1,"products":[]}"#,
    ] {
        cases.push((text.into(), "Invalid cook plan"));
    }

    for (text, expected) in &cases {
        for (side, other, label) in [("old", "new", "Old plan"), ("new", "old", "New plan")] {
            fixture.plan(side, text)?;
            fixture.plan(other, &valid.to_string())?;
            let error = format!("{:#}", fixture.analyze().expect_err(expected));
            assert!(
                error.starts_with(label) && error.contains(*expected),
                "Expected {expected}, got {error}"
            );
        }
    }
    Ok(())
}

#[test]
fn plan_files_must_be_absolute_and_bounded() -> Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("old", &[], &[])?;
    fixture.plan("new", &" ".repeat((1 << 20) + 1))?;
    let error = format!("{:#}", fixture.analyze().unwrap_err());
    assert!(error.contains("size limit"), "{error}");

    // This file exists relative to the package root, so reaching the parser
    // would mean that the relative path was accepted.
    let graph = fixture.graph("old")?;
    let relative = Path::new("tests/impact.rs");
    let result = analyze(&graph, relative, &graph, &fixture.plan_path("old"));
    let error = format!("{:#}", result.unwrap_err());
    assert!(error.contains("explicit absolute path"), "{error}");
    Ok(())
}

#[cfg(unix)]
#[test]
fn linked_plan_files_are_rejected() -> Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("old", &[], &[])?;
    std::os::unix::fs::symlink(fixture.plan_path("old"), fixture.plan_path("new"))?;
    assert!(fixture.analyze().is_err());
    Ok(())
}

#[test]
fn command_reports_impact_and_fails_without_a_partial_result() -> Result<()> {
    let fixture = Fixture::new()?;
    let products = [slot("product", A, &[])];
    fixture.write("old", &[asset(A, "mesh", "before", &[])], &products)?;
    fixture.write("new", &[asset(A, "mesh", "after", &[])], &products)?;
    let (success, report) = fixture.command()?;
    assert!(success);
    assert_eq!(report["rebuild"], json!(["product"]));
    assert_eq!(report, fixture.analyze()?);

    fixture.write("new", &[asset(A, "mesh", "after", &[A])], &products)?;
    let (success, report) = fixture.command()?;
    assert!(!success);
    assert_eq!(report["ok"], json!(false));
    assert!(
        report["error"]
            .as_str()
            .context("Error message")?
            .contains("Dependency cycle")
    );
    assert!(report.get("rebuild").is_none());
    Ok(())
}

#[test]
fn a_space_edit_invalidates_geometry_and_collision_with_a_reversible_cause() -> Result<()> {
    let fixture = Fixture::new()?;
    let root = asset(A, "scene", "scene", &[B]);
    let mut mesh = asset(B, "mesh", "arm", &[]);
    mesh["version"] = json!(2);
    mesh["settings"] = serde_json::from_str(include_str!("../examples/space-settings.json"))?;
    let untouched = asset(C, "mesh", "box", &[]);
    let products = [
        slot("collision", A, &[(A, B, "rig")]),
        client(slot("geometry", B, &[])),
        slot("standalone", C, &[]),
    ];
    let assets = [root, mesh, untouched];
    fixture.write("old", &assets, &products)?;
    let mut edited = assets.clone();
    edited[1]["settings"]["space"]["payload"]["metres_per_unit"] = json!([1, 100]);
    fixture.write("new", &edited, &products)?;
    let r = fixture.analyze()?;
    assert_eq!(r["rebuild"], json!(["collision", "geometry"]));
    for name in ["collision", "geometry"] {
        let p = product(&r, name);
        assert_ne!(p["before"], p["after"]);
        let reasons = p["reasons"].as_array().unwrap();
        assert_eq!(reasons.len(), 1);
        assert_eq!(reasons[0]["asset"], B);
        assert_eq!(reasons[0]["field"], "settings.space");
        assert_eq!(reasons[0]["before"], assets[1]["settings"]["space"]);
        assert_eq!(reasons[0]["after"], edited[1]["settings"]["space"]);
    }
    fixture.write("new", &assets, &products)?;
    assert_eq!(fixture.analyze()?["rebuild"], json!([]));
    Ok(())
}
