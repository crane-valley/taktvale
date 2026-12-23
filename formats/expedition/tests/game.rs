use serde_json::Value;
use std::{
    fs,
    process::{self, Command},
};
use taktvale_action::frontier::campaign::outline;
use taktvale_expedition::{book, game, identity};

#[test]
fn changing_the_light_keeps_the_portable_missions_identical() {
    let source = outline::compose(outline::REEDGLASS).unwrap();
    let standalone = book::cook(&source).unwrap();
    let a = game::cook(&source, br#"{"sun":1}"#).unwrap();
    let b = game::cook(&source, br#"{"sun":2}"#).unwrap();
    assert_ne!(identity(&a), identity(&b));
    let lhs = game::open(&a, &identity(&a)).unwrap();
    let rhs = game::open(&b, &identity(&b)).unwrap();
    for g in [&lhs, &rhs] {
        assert_eq!(g.book.id(), source.id());
        assert_eq!(g.product, standalone);
        assert_eq!(g.product_id, identity(&standalone));
        assert_eq!(g.scene_id, identity(g.scene));
    }
    assert_ne!(lhs.scene_id, rhs.scene_id);
    assert_eq!(lhs.scene, br#"{"sun":1}"#);
    assert!(game::open(&a, &identity(&b)).is_err());
    assert!(game::open(&a, &identity(&a).to_uppercase()).is_err());
    assert!(game::cook(&source, &[]).is_err());
    assert!(game::cook(&source, &vec![0; game::MAX_SCENE + 1]).is_err());
    let limit = game::cook(&source, &vec![0; game::MAX_SCENE]).unwrap();
    assert_eq!(
        game::open(&limit, &identity(&limit)).unwrap().scene.len(),
        game::MAX_SCENE
    );
}

#[test]
fn reject_broken_sections_even_when_the_container_id_matches() {
    let source = outline::compose(outline::SAMPLE).unwrap();
    let a = game::cook(&source, b"{}").unwrap();
    let reject = |v: &[u8]| assert!(game::open(v, &identity(v)).is_err());
    for end in [0, 7, 8, 16, 48, 79, 80, a.len() - 2, a.len() - 1] {
        reject(&a[..end]);
    }
    for at in [0, 7, 8, 12, 16, 47, 48, 79, 80, a.len() - 3, a.len() - 1] {
        let mut changed = a.clone();
        changed[at] ^= 1;
        reject(&changed);
    }
    let mut changed = a.clone();
    changed.extend([0]);
    reject(&changed);
    for i in [8, 12] {
        let mut changed = a.clone();
        changed[i..i + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        reject(&changed)
    }
    let mut wrong = a;
    wrong[80] ^= 1;
    let hash = blake3::hash(&wrong[80..wrong.len() - 2]);
    wrong[16..48].copy_from_slice(hash.as_bytes());
    reject(&wrong);
}

#[test]
fn portable_tool_recovers_the_exact_products_without_running_the_player() {
    let dir = std::env::temp_dir().join(format!("taktvale-game-{}", process::id()));
    fs::create_dir(&dir).unwrap();
    let source = outline::compose(outline::REEDGLASS).unwrap();
    let scene = b"{ }\n";
    let g = game::cook(&source, scene).unwrap();
    fs::write(dir.join("River.tvg"), &g).unwrap();
    let id = identity(&g);
    let part = |want: &str, kind: &str, out: &str, exit| {
        let result = Command::new(env!("CARGO_BIN_EXE_taktvale-expedition"))
            .current_dir(&dir)
            .args(["book", "part", "River.tvg", want, kind, out])
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(exit));
        serde_json::from_slice::<Value>(&result.stdout).unwrap()
    };
    for (kind, name, bytes) in [
        ("book", "trip.tvb", book::cook(&source).unwrap()),
        ("scene", "view.json", scene.to_vec()),
    ] {
        assert_eq!(
            part(&"0".repeat(64), kind, name, 2)["error"],
            "game_identity"
        );
        assert!(!dir.join(name).exists());
        let result = part(&id, kind, name, 0);
        assert_eq!(result["file_blake3_256"], identity(&bytes));
        assert_eq!(result["campaign"], source.id());
        assert_eq!(result["bytes"], bytes.len());
        assert_eq!(part(&id, kind, name, 2)["error"], "output_exists");
        assert_eq!(fs::read(dir.join(name)).unwrap(), bytes)
    }
    assert_eq!(part(&id, "extra", "other", 2)["error"], "game_part");
    assert!(!dir.join("other").exists());
    let mut references = Vec::new();
    for (path, digest, file) in [
        ("River.tvg", id, "game.html"),
        (
            "trip.tvb",
            identity(&book::cook(&source).unwrap()),
            "book.html",
        ),
    ] {
        for operation in ["atlas", "atlas-check"] {
            let result = Command::new(env!("CARGO_BIN_EXE_taktvale-expedition"))
                .current_dir(&dir)
                .args(["book", operation, path, &digest, "lanterns,weir", file])
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}");
            let report: Value = serde_json::from_slice(&result.stdout).unwrap();
            assert_eq!(report["file_blake3_256"], digest);
            if operation == "atlas-check" {
                assert_eq!(report["matches"], true);
                references.push(report["visits"].clone());
            }
        }
        let html = fs::read_to_string(dir.join(file)).unwrap();
        assert_eq!(html.contains("--game game.tvg "), path == "River.tvg");
        assert_eq!(html.contains("--book campaign.tvb "), path == "trip.tvb");
        assert_eq!(html.contains("--scene trail.json"), path == "trip.tvb");
        assert!(!html.contains("__PRODUCT_SELECT__"));
        assert!(!html.contains("__FILE_KIND__"));
        assert!(!html.contains("__SCENE_SELECT__"));
    }
    assert_eq!(references[0], references[1]);
    fs::remove_dir_all(dir).unwrap();
}
