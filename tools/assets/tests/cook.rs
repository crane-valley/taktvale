use anyhow::Result;
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
use taktvale_assets::{
    Graph, Identity,
    cook::{CookKey, DependencyUse, Product, Recipe, Target, Tool},
};

const A: &str = "11111111-1111-4111-8111-111111111111";
const B: &str = "22222222-2222-4222-8222-222222222222";
const C: &str = "33333333-3333-4333-8333-333333333333";
const D: &str = "44444444-4444-4444-8444-444444444444";
static TEST_ID: AtomicU64 = AtomicU64::new(0);

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Result<Self> {
        let number = TEST_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(".cook-{}-{number}", std::process::id()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }

    fn put(&self, name: &str, document: Value) -> Result<()> {
        fs::write(self.0.join(name), serde_json::to_vec_pretty(&document)?)?;
        Ok(())
    }

    fn open(&self) -> Result<Graph> {
        Graph::open(&self.0)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Ok(entries) = fs::read_dir(&self.0) {
            for entry in entries.flatten() {
                let _ = fs::remove_file(entry.path());
            }
        }
        let _ = fs::remove_dir(&self.0);
    }
}

fn identity(text: &[u8]) -> Identity {
    Identity::new(blake3::hash(text).to_hex().to_string(), text.len() as u64).unwrap()
}

fn document(id: &str, kind: &str, bytes: &[u8], edges: &[&str], settings: Value) -> Value {
    json!({
        "version": 1, "id": id, "type": kind, "dependencies": edges,
        "settings": settings, "source": identity(bytes),
    })
}

fn common() -> Target {
    Target::Common {
        profile: "collision-v1".into(),
    }
}

fn client() -> Target {
    Target::WindowsX64D3D12 {
        profile: "full".into(),
    }
}

fn recipe(fingerprint: &Identity, dependencies: &[DependencyUse]) -> Recipe {
    Recipe {
        version: 1,
        target: common(),
        product: Product::Collision,
        format_version: 1,
        importer: Tool {
            version: "1.2".into(),
            build: fingerprint.clone(),
        },
        cooker: Tool {
            version: "2.3".into(),
            build: fingerprint.clone(),
        },
        configuration: fingerprint.clone(),
        dependencies: dependencies.to_vec(),
    }
}

fn edge(consumer: &'static str, dependency: &'static str, role: &'static str) -> DependencyUse {
    DependencyUse {
        consumer: consumer.into(),
        dependency: dependency.into(),
        role: role.into(),
    }
}

#[test]
fn key_normalizes_document_names_json_and_dependency_order() -> Result<()> {
    let fixture = Fixture::new()?;
    let fingerprint = identity(b"tools-and-configuration");
    let roles = [edge(A, B, "geometry"), edge(A, C, "mask")];

    fixture.put(
        "a.json",
        document(A, "mesh", b"root", &[C, B], json!({"scale": 1})),
    )?;
    fixture.put("b.json", document(B, "mesh", b"vertices", &[], json!({})))?;
    fixture.put("c.json", document(C, "texture", b"pixels", &[], json!({})))?;
    let first = fixture.open()?.cook_key(A, &recipe(&fingerprint, &roles))?;

    fs::rename(fixture.0.join("b.json"), fixture.0.join("renamed.json"))?;
    fixture.put(
        "a.json",
        document(
            A,
            "mesh",
            b"root",
            &[B, C],
            json!({"scale": 1.0, "flip_v": null}),
        ),
    )?;
    let reverse_roles = [roles[1].clone(), roles[0].clone()];
    let graph = fixture.open()?;
    assert_eq!(
        graph.cook_key(A, &recipe(&fingerprint, &reverse_roles))?,
        first
    );
    assert_eq!(CookKey::VERSION, 1);
    assert_eq!(
        first.to_string(),
        concat!(
            "taktvale-cook-v1:blake3-256:",
            "a9fe854a487d675caed75e74428d331771725571a7be9706f3659425e812e23e"
        )
    );
    assert_eq!(first.digest().len(), 32);

    // A role is an edge property, even when the dependency set is unchanged.
    let swapped = [edge(A, B, "mask"), edge(A, C, "geometry")];
    assert_ne!(graph.cook_key(A, &recipe(&fingerprint, &swapped))?, first);
    Ok(())
}

#[test]
fn key_tracks_transitive_bytes_and_logical_identity() -> Result<()> {
    let fixture = Fixture::new()?;
    let fingerprint = identity(b"tool");
    fixture.put("a.json", document(A, "scene", b"root", &[B], json!({})))?;
    fixture.put("b.json", document(B, "mesh", b"mesh", &[C], json!({})))?;
    fixture.put("c.json", document(C, "binary", b"old", &[], json!({})))?;
    fixture.put("d.json", document(D, "binary", b"old", &[], json!({})))?;
    let roles = [edge(A, B, "mesh"), edge(B, C, "vertex-data")];
    let request = recipe(&fingerprint, &roles);
    let original = fixture.open()?.cook_key(A, &request)?;

    fixture.put("c.json", document(C, "binary", b"new", &[], json!({})))?;
    assert_ne!(fixture.open()?.cook_key(A, &request)?, original);
    fixture.put("c.json", document(C, "binary", b"old", &[], json!({})))?;
    assert_eq!(fixture.open()?.cook_key(A, &request)?, original);

    fixture.put("b.json", document(B, "mesh", b"mesh", &[D], json!({})))?;
    let rebound = [edge(A, B, "mesh"), edge(B, D, "vertex-data")];
    assert_ne!(
        fixture
            .open()?
            .cook_key(A, &recipe(&fingerprint, &rebound))?,
        original
    );
    Ok(())
}

#[test]
fn target_settings_format_and_tool_versions_are_key_inputs() -> Result<()> {
    let fixture = Fixture::new()?;
    let fingerprint = identity(b"old build");
    let changed = identity(b"new build");
    fixture.put("root.json", document(A, "mesh", b"root", &[], json!({})))?;
    let graph = fixture.open()?;
    let original = graph.cook_key(A, &recipe(&fingerprint, &[]))?;
    let variants = [
        Recipe {
            target: Target::Common {
                profile: "collision-v2".into(),
            },
            ..recipe(&fingerprint, &[])
        },
        Recipe {
            target: client(),
            product: Product::RenderGeometry,
            ..recipe(&fingerprint, &[])
        },
        Recipe {
            product: Product::Navigation,
            ..recipe(&fingerprint, &[])
        },
        Recipe {
            format_version: 2,
            ..recipe(&fingerprint, &[])
        },
        Recipe {
            importer: Tool {
                version: "1.3".into(),
                build: fingerprint.clone(),
            },
            ..recipe(&fingerprint, &[])
        },
        Recipe {
            cooker: Tool {
                version: "2.3".into(),
                build: changed.clone(),
            },
            ..recipe(&fingerprint, &[])
        },
        Recipe {
            configuration: changed.clone(),
            ..recipe(&fingerprint, &[])
        },
    ];
    for variant in variants {
        assert_ne!(graph.cook_key(A, &variant)?, original);
    }

    let incompatible = Recipe {
        product: Product::RenderGeometry,
        ..recipe(&fingerprint, &[])
    };
    assert!(graph.cook_key(A, &incompatible).is_err());
    let unversioned = Recipe {
        format_version: 0,
        ..recipe(&fingerprint, &[])
    };
    assert!(graph.cook_key(A, &unversioned).is_err());

    let mut resized = document(A, "mesh", b"root", &[], json!({}));
    resized["source"]["bytes"] = json!(5);
    fixture.put("root.json", resized)?;
    assert_ne!(
        fixture.open()?.cook_key(A, &recipe(&fingerprint, &[]))?,
        original
    );

    fixture.put(
        "root.json",
        document(A, "mesh", b"root", &[], json!({"flip_v": false})),
    )?;
    assert_ne!(
        fixture.open()?.cook_key(A, &recipe(&fingerprint, &[]))?,
        original
    );
    fixture.put("root.json", document(A, "binary", b"root", &[], json!({})))?;
    assert_ne!(
        fixture.open()?.cook_key(A, &recipe(&fingerprint, &[]))?,
        original
    );
    Ok(())
}

#[test]
fn shaders_and_incomplete_recipes_fail_without_a_key() -> Result<()> {
    let fixture = Fixture::new()?;
    let fingerprint = identity(b"tool");
    fixture.put("a.json", document(A, "mesh", b"common", &[], json!({})))?;
    fixture.put(
        "b.json",
        document(B, "material", b"client", &[C], json!({})),
    )?;
    fixture.put("c.json", document(C, "shader", b"shader", &[D], json!({})))?;
    fixture.put(
        "d.json",
        document(D, "binary", b"include-v1", &[], json!({})),
    )?;
    let graph = fixture.open()?;
    let common_key = graph.cook_key(A, &recipe(&fingerprint, &[]))?;
    let roles = [edge(B, C, "shader"), edge(C, D, "include")];
    let client_recipe = Recipe {
        target: client(),
        product: Product::RenderMaterial,
        ..recipe(&fingerprint, &roles)
    };
    let error = format!("{:#}", graph.cook_key(B, &client_recipe).unwrap_err());
    assert!(error.contains(C) && error.contains("transitive includes"));
    assert!(graph.cook_key(C, &client_recipe).is_err());

    fixture.put(
        "d.json",
        document(D, "binary", b"include-v2", &[], json!({})),
    )?;
    assert_eq!(
        fixture.open()?.cook_key(A, &recipe(&fingerprint, &[]))?,
        common_key
    );

    fixture.put(
        "c.json",
        document(C, "texture", b"texture", &[D], json!({})),
    )?;
    let graph = fixture.open()?;
    assert!(graph.cook_key(B, &recipe(&fingerprint, &[])).is_err());
    let duplicate = [edge(B, C, "base"), edge(B, C, "normal")];
    assert!(
        graph
            .cook_key(B, &recipe(&fingerprint, &duplicate))
            .is_err()
    );
    let invalid = [edge(B, C, "../texture"), edge(C, D, "profile")];
    assert!(graph.cook_key(B, &recipe(&fingerprint, &invalid)).is_err());
    assert!(graph.cook_key(A, &recipe(&fingerprint, &roles)).is_err());
    Ok(())
}

#[test]
fn recipe_file_and_library_have_the_same_key() -> Result<()> {
    let tree = Fixture::new()?;
    let settings = Fixture::new()?;
    tree.put("a.json", document(A, "mesh", b"source", &[B], json!({})))?;
    tree.put("b.json", document(B, "binary", b"part", &[], json!({})))?;
    let graph = tree.open()?;
    let id = identity(b"build");
    let edges = [edge(A, B, "geometry")];
    let input = json!({
        "version":1,"target":{"platform":"common","profile":"collision-v1"},
        "product":"collision","format_version":1,
        "importer":{"version":"1.2","build":id},
        "cooker":{"version":"2.3","build":id},
        "configuration":id,
        "dependencies":[{"consumer":A,"dependency":B,"role":"geometry"}]
    });
    let path = settings.0.join("recipe.json");
    settings.put("recipe.json", input.clone())?;
    let expected = graph.cook_key(A, &recipe(&id, &edges))?;
    assert_eq!(graph.cook_key(A, &Recipe::open(&path)?)?, expected);
    let mut bad = input.clone();
    bad["version"] = json!(2);
    settings.put("recipe.json", bad)?;
    assert!(graph.cook_key(A, &Recipe::open(&path)?).is_err());
    for (key, value) in [
        ("command", json!("run")),
        ("dependencies", json!([[A, B, "geometry"]])),
        ("product", json!({"collision":null})),
        (
            "target",
            json!({"platform":"common","profile":"a","extra":0}),
        ),
        (
            "configuration",
            json!(["blake3-256", id.digest(), id.bytes()]),
        ),
    ] {
        let mut bad = input.clone();
        bad[key] = value;
        settings.put("recipe.json", bad)?;
        assert!(Recipe::open(&path).is_err(), "{key}");
    }
    fs::write(&path, vec![b' '; (1 << 20) + 1])?;
    assert!(Recipe::open(&path).is_err());
    Ok(())
}

#[test]
fn every_space_input_participates_in_the_key() -> Result<()> {
    let tree = Fixture::new()?;
    let profile: Value = serde_json::from_str(include_str!("../examples/space-settings.json"))?;
    let mut doc = document(A, "mesh", b"tool", &[], profile);
    doc["version"] = json!(2);
    let tool = identity(b"sample");
    let key = |d: Value| -> Result<CookKey> {
        tree.put("source.json", d)?;
        tree.open()?.cook_key(A, &recipe(&tool, &[]))
    };
    let original = key(doc.clone())?;
    for (pointer, value) in [
        ("/settings/space/producer", json!("source-2")),
        ("/settings/space/exporter", json!("export-2")),
        ("/settings/space/authored/axes/0", json!("-x")),
        ("/settings/space/payload/axes/0", json!("-x")),
        ("/settings/space/authored/front", json!("-y")),
        ("/settings/space/payload/front", json!("-y")),
        (
            "/settings/space/authored/seconds_per_unit",
            json!([1001, 30000]),
        ),
        (
            "/settings/space/payload/seconds_per_unit",
            json!([1001, 30000]),
        ),
        ("/settings/space/authored/metres_per_unit", json!([1, 100])),
        ("/settings/space/payload/metres_per_unit", json!([1, 100])),
        ("/settings/flip_v", json!(false)),
    ] {
        let mut changed = doc.clone();
        *changed.pointer_mut(pointer).unwrap() = value;
        assert_ne!(key(changed)?, original, "{pointer}");
    }
    assert_eq!(key(doc)?, original);
    Ok(())
}
