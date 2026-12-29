use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
use taktvale_assets::{Description, Graph, Identity, Status, Store};

const A: &str = "11111111-1111-4111-8111-111111111111";
const B: &str = "22222222-2222-4222-8222-222222222222";
const C: &str = "33333333-3333-4333-8333-333333333333";
static TEST_ID: AtomicU64 = AtomicU64::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let id = TEST_ID.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(".test-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn dir(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir(&path).unwrap();
        path
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn description(id: &str, dependencies: &[&str], source: &Identity) -> String {
    serde_json::json!({
        "version": 1, "id": id, "type": "binary", "dependencies": dependencies, "settings": {}, "source": source,
    }).to_string()
}

#[test]
fn staged_registration_race_and_verified_ranges() {
    let scratch = Scratch::new();
    let original = scratch.dir("store");
    let input = scratch.0.join("input");
    fs::write(&input, b"original content").unwrap();
    let jobs: Vec<_> = (0..4)
        .map(|_| {
            let root = original.clone();
            let input = input.clone();
            std::thread::spawn(move || Store::open(&root).unwrap().register(&input).unwrap())
        })
        .collect();
    let results: Vec<_> = jobs.into_iter().map(|j| j.join().unwrap()).collect();
    assert_eq!(
        results
            .iter()
            .filter(|(_, s)| *s == Status::Published)
            .count(),
        1
    );
    let id = &results[0].0;
    assert!(results.iter().all(|(item, _)| item == id));
    assert_eq!(fs::read_dir(&original).unwrap().count(), 1);
    let store = Store::open(&original).unwrap();
    assert_eq!(store.verified_range(id, 9, 7).unwrap(), b"content");
    assert!(store.verified_range(id, u64::MAX, 1).is_err());
    fs::write(original.join(id.digest()), b"doctored content").unwrap();
    assert!(store.verify(id).is_err());
    assert!(store.register(&input).is_err());
    assert_eq!(
        fs::read(original.join(id.digest())).unwrap(),
        b"doctored content"
    );
    assert_eq!(fs::read_dir(&original).unwrap().count(), 1);
}

#[test]
fn ids_survive_rename_and_cache_only_requested_closure() {
    let scratch = Scratch::new();
    let original = scratch.dir("store");
    let cache = scratch.dir("cache");
    let graph = scratch.dir("descriptions");
    let store = Store::open(&original).unwrap();
    let cache = Store::open(&cache).unwrap();
    let input = scratch.0.join("input");
    fs::write(&input, b"same").unwrap();
    let (id, _) = store.register(&input).unwrap();
    fs::write(&input, b"unrelated").unwrap();
    let (unrelated, _) = store.register(&input).unwrap();
    fs::write(graph.join("a.json"), description(A, &[B], &id)).unwrap();
    fs::write(graph.join("b.json"), description(B, &[], &id)).unwrap();
    fs::write(graph.join("c.json"), description(C, &[], &unrelated)).unwrap();
    fs::rename(graph.join("b.json"), graph.join("renamed.json")).unwrap();
    let graph = Graph::open(&graph).unwrap();
    let first = graph.materialize(&store, &cache, A).unwrap();
    assert_eq!(first.iter().map(|x| x.id).collect::<Vec<_>>(), [B, A]);
    assert_eq!(first.iter().map(|x| x.transferred_bytes).sum::<u64>(), 4);
    assert_eq!(fs::read_dir(cache.root()).unwrap().count(), 1);
    assert_eq!(fs::read_dir(original).unwrap().count(), 2);
    let offline = Store::open(&scratch.dir("empty")).unwrap();
    assert_eq!(
        graph
            .materialize(&offline, &cache, A)
            .unwrap()
            .iter()
            .map(|x| x.transferred_bytes)
            .sum::<u64>(),
        0
    );
    fs::write(cache.root().join(id.digest()), b"oops").unwrap();
    assert!(graph.materialize(&store, &cache, A).is_err());
    store.verify(&id).unwrap();
    assert!(graph.materialize(&store, &store, A).is_err());
}

#[test]
fn rejects_invalid_ids_fields_and_graphs() {
    let scratch = Scratch::new();
    let id = Identity::new("0".repeat(64), 0).unwrap();
    let valid = description(A, &[], &id);
    for invalid in [
        valid.replace(r#""settings":{}"#, r#""settings":[]"#),
        valid.replace(r#""type":"binary""#, r#""type":{"binary":null}"#),
        valid.replace(
            r#""algorithm":"blake3-256""#,
            r#""algorithm":{"blake3-256":null}"#,
        ),
        format!(
            r#"[1,"{A}","binary",[],{{}},{}]"#,
            serde_json::to_string(&id).unwrap()
        ),
        format!("{valid} {{}}"),
        valid.replace(r#""version":1"#, r#""version":2"#),
        valid.replace(r#""settings":{}"#, r#""settings":{"cmd":"test"}"#),
        valid.replace(r#""settings":{}"#, r#""settings":{"scale":1,"scale":2}"#),
        valid.replace(r#""settings":{}"#, r#""settings":{},"settings":{}"#),
        valid.replace(A, "11111111-1111-4111-A111-111111111111"),
        valid.replace("blake3-256", "blake3"),
        valid.replace("0".repeat(64).as_str(), "../outside"),
        description(A, &[B, B], &id),
    ] {
        assert!(Description::parse(invalid.as_bytes()).is_err(), "{invalid}");
    }
    fs::write(scratch.0.join("a.json"), description(A, &[B], &id)).unwrap();
    let missing = Graph::open(&scratch.0).err().unwrap();
    assert!(format!("{missing:#}").contains(B));
    fs::write(scratch.0.join("b.json"), description(B, &[A], &id)).unwrap();
    let cycle = Graph::open(&scratch.0).err().unwrap();
    assert!(format!("{cycle:#}").contains(&format!("{A} -> {B} -> {A}")));
    fs::write(scratch.0.join("c.json"), description(B, &[], &id)).unwrap();
    assert!(format!("{:#}", Graph::open(&scratch.0).err().unwrap()).contains("Conflicting"));
}

#[cfg(unix)]
#[test]
fn rejects_symlink_roots_and_objects() {
    use std::os::unix::fs::symlink;
    let scratch = Scratch::new();
    let root = scratch.dir("store");
    let alias = scratch.0.join("alias");
    symlink(&root, &alias).unwrap();
    assert!(Store::open(&alias).is_err());
    let file = scratch.0.join("input");
    fs::write(&file, b"bytes").unwrap();
    let store = Store::open(&root).unwrap();
    let (id, _) = store.register(&file).unwrap();
    fs::remove_file(root.join(id.digest())).unwrap();
    symlink(&file, root.join(id.digest())).unwrap();
    assert!(store.verify(&id).is_err());
    assert!(store.register(&file).is_err());
}

#[test]
fn ignores_interrupted_stage_and_does_not_publish_invalid_source() {
    let scratch = Scratch::new();
    let original = scratch.dir("store");
    let cache = scratch.dir("cache");
    let input = scratch.0.join("input");
    fs::write(&input, b"valid").unwrap();
    let store = Store::open(&original).unwrap();
    let cache = Store::open(&cache).unwrap();
    let (identity, _) = store.register(&input).unwrap();
    fs::write(original.join(".pending-interrupted"), b"incomplete").unwrap();
    fs::write(original.join(identity.digest()), b"other").unwrap();
    assert!(store.cache(&cache, &identity).is_err());
    assert_eq!(fs::read_dir(cache.root()).unwrap().count(), 0);
    fs::write(original.join(identity.digest()), b"valid").unwrap();
    assert_eq!(
        store.cache(&cache, &identity).unwrap(),
        (Status::Published, 5)
    );
    assert_eq!(
        fs::read(original.join(".pending-interrupted")).unwrap(),
        b"incomplete"
    );
}

#[test]
fn bounded_descriptions_and_payload_ranges() {
    let scratch = Scratch::new();
    let original = scratch.dir("store");
    let graph = scratch.dir("descriptions");
    let input = scratch.0.join("input");
    let payload = vec![0x71; 1024 * 1024 + 3];
    fs::write(&input, &payload).unwrap();
    let store = Store::open(&original).unwrap();
    let (id, _) = store.register(&input).unwrap();
    let max = 16 * 1024;
    let mut document = description(A, &[], &id).into_bytes();
    document.resize(max, b' ');
    fs::write(graph.join("a.JSON"), &document).unwrap();
    assert_eq!(Graph::open(&graph).unwrap().ids().collect::<Vec<_>>(), [A]);
    document.push(b' ');
    assert!(Description::parse(&document).is_err());
    fs::write(graph.join("a.JSON"), &document).unwrap();
    assert!(format!("{:#}", Graph::open(&graph).err().unwrap()).contains("size limit"));

    let ceiling = 4u64 << 30;
    assert!(Identity::new("a".repeat(64), ceiling).is_ok());
    assert!(Identity::new("a".repeat(64), ceiling + 1).is_err());
    assert!(store.verified_range(&id, 2, 1024 * 1024 + 1).is_err());
    assert_eq!(
        store.verified_range(&id, 2, 1024 * 1024).unwrap(),
        &payload[2..payload.len() - 1]
    );
    assert!(store.verified_range(&id, id.bytes(), 0).unwrap().is_empty());
    assert!(store.verified_range(&id, id.bytes() + 1, 0).is_err());
    fs::write(original.join(id.digest()), vec![0x72; payload.len()]).unwrap();
    assert!(store.verified_range(&id, id.bytes(), 0).is_err());
}

#[test]
fn rejects_conflicting_sizes_before_publication_and_normalizes_sets() {
    let scratch = Scratch::new();
    let graph = scratch.dir("descriptions");
    let id = Identity::new("c".repeat(64), 3).unwrap();
    let wrong = Identity::new(id.digest().to_owned(), 4).unwrap();
    let original = description(A, &[C, B], &id);
    let reordered = description(A, &[B, C], &id).replace(
        r#""settings":{}"#,
        r#""settings":{"scale":null,"flip_v":null}"#,
    );
    let normalize =
        |text: &str| serde_json::to_string(&Description::parse(text.as_bytes()).unwrap()).unwrap();
    assert_eq!(normalize(&original), normalize(&reordered));

    fs::write(graph.join("renamed.json"), original).unwrap();
    fs::write(graph.join("a.json"), description(B, &[], &id)).unwrap();
    fs::write(graph.join("b.json"), description(C, &[], &wrong)).unwrap();
    let error = format!("{:#}", Graph::open(&graph).err().unwrap());
    assert!(error.contains(&format!(
        "Asset {C} source.bytes 4 conflicts with asset {A} source.bytes 3"
    )));

    fs::write(graph.join("b.json"), description(C, &[], &id)).unwrap();
    fs::write(graph.join("a.json"), description(B, &[A], &id)).unwrap();
    let first = format!("{:#}", Graph::open(&graph).err().unwrap());
    fs::write(graph.join("renamed.json"), reordered).unwrap();
    let second = format!("{:#}", Graph::open(&graph).err().unwrap());
    let trace = format!("Dependency cycle {A} -> {B} -> {A}");
    assert!(first.contains(&trace));
    assert!(second.contains(&trace));
    assert!(first.contains("dependencies[1]"));
    assert!(second.contains("dependencies[0]"));
}

#[test]
fn depth_limit_includes_already_visited_dependencies() {
    let scratch = Scratch::new();
    let source = Identity::new("a".repeat(64), 1).unwrap();
    let id = |i: u32| format!("00000000-0000-4000-8000-{i:012x}");
    for i in 0u32..128 {
        let previous = id(i.saturating_sub(1));
        let dependencies = [previous.as_str()];
        let dependencies = if i == 0 { &[][..] } else { &dependencies };
        fs::write(
            scratch.0.join(format!("{i:03}.json")),
            description(&id(i), dependencies, &source),
        )
        .unwrap();
    }
    assert_eq!(Graph::open(&scratch.0).unwrap().ids().count(), 128);
    fs::write(
        scratch.0.join("next.json"),
        description(&id(128), &[&id(127)], &source),
    )
    .unwrap();
    assert!(
        format!("{:#}", Graph::open(&scratch.0).err().unwrap())
            .contains("Dependency depth exceeded")
    );
}

#[test]
fn cache_publication_race_preserves_original_and_rejects_a_corrupt_hit() {
    use std::sync::{Arc, Barrier};

    let scratch = Scratch::new();
    let store_path = scratch.dir("store");
    let cache_path = scratch.dir("cache");
    let input = scratch.0.join("input");
    let payload = vec![0x91; 1024 * 1024];
    fs::write(&input, &payload).unwrap();
    let store = Store::open(&store_path).unwrap();
    let identity = store.register(&input).unwrap().0;
    let barrier = Arc::new(Barrier::new(4));
    let jobs = (0..4)
        .map(|_| {
            let store = store_path.clone();
            let cache = cache_path.clone();
            let identity = identity.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let store = Store::open(&store).unwrap();
                let cache = Store::open(&cache).unwrap();
                barrier.wait();
                store.cache(&cache, &identity).unwrap()
            })
        })
        .collect::<Vec<_>>();
    let results = jobs
        .into_iter()
        .map(|job| job.join().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        results
            .iter()
            .filter(|(status, _)| *status == Status::Published)
            .count(),
        1
    );
    assert!(
        results
            .iter()
            .all(|&(_, bytes)| bytes == 0 || bytes == identity.bytes())
    );
    assert_eq!(fs::read_dir(&cache_path).unwrap().count(), 1);
    let cache = Store::open(&cache_path).unwrap();
    let mut modified = payload;
    modified[0] = 0;
    fs::write(cache_path.join(identity.digest()), &modified).unwrap();
    assert!(store.cache(&cache, &identity).is_err());
    assert_eq!(
        fs::read(cache_path.join(identity.digest())).unwrap(),
        modified
    );
    store.verify(&identity).unwrap();
}

#[cfg(windows)]
#[test]
fn rejects_windows_streams_and_case_aliases() {
    let scratch = Scratch::new();
    let root = scratch.dir("Store");
    let input = scratch.0.join("source.bin");
    let stream = scratch.0.join("source.bin:alternate");
    fs::write(&input, b"regular").unwrap();
    let store = Store::open(&root).unwrap();
    assert!(
        format!("{:#}", store.register(&stream).unwrap_err()).contains("alternate data streams")
    );
    let alias = scratch.0.join("sToRe");
    // A case-sensitive parent needs both spellings for the conservative check.
    fs::create_dir_all(alias.join("nested")).unwrap();
    let alias = Store::open(&alias).unwrap();
    let identity = store.register(&input).unwrap().0;
    assert!(format!("{:#}", store.cache(&alias, &identity).unwrap_err()).contains("disjoint"));
    let nested = Store::open(&scratch.0.join("sToRe").join("nested")).unwrap();
    assert!(store.cache(&nested, &identity).is_err());
    assert!(store.register(&root).is_err());
}

#[test]
fn registry_packages_match_reviewed_licenses() {
    let codec = include_str!("../../../viewer/mesh-codec/Cargo.lock").replace("\r\n", "\n");
    let shaders = include_str!("../../forest-shaders/Cargo.lock").replace("\r\n", "\n");
    let action = include_str!("../../../action/Cargo.lock").replace("\r\n", "\n");
    let inspector = concat!(
        "name = \"object\"\nversion = \"0.39.1\"\n",
        "source = \"registry+https://github.com/rust-lang/crates.io-index\"\n",
        "checksum = \"2e5a6c098c7a3b6547378093f5cc30bc54fd361ce711e05293a5cc589562739b\"",
    );
    let lock = include_str!("../Cargo.lock").replace("\r\n", "\n");
    let mut found = false;
    for package in lock.split("[[package]]\n").skip(1) {
        let id = package.lines().take(4).collect::<Vec<_>>();
        if matches!(
            id[0],
            "name = \"taktvale-assets\"" | "name = \"taktvale-pack\""
        ) {
            assert_eq!(id[2], "dependencies = [");
            continue;
        }
        assert!(id[2].starts_with("source = \"registry+") && id[3].starts_with("checksum = "));
        let record = id.join("\n");
        if id[0] == "name = \"object\"" {
            assert_eq!(record, inspector);
            found = true;
        } else {
            assert!(
                shaders.contains(&record) || action.contains(&record) || codec.contains(&record),
                "Review the license inventory for {}",
                id[0]
            );
        }
    }
    assert!(found, "review player inspector notices");
}
