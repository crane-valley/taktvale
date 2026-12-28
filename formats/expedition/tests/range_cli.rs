use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{self, Command},
};
use taktvale_action::{
    camp::Plan,
    frontier::{campaign::outline, crew::Recording},
};
use taktvale_expedition::{self as trip, book, game, identity};

fn invoke(dir: &Path, args: &[&str], code: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_taktvale-expedition"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(code), "{args:?} {value}");
    value
}

#[test]
fn only_the_pinned_index_and_the_selected_bytes_are_needed() {
    let dir = std::env::temp_dir().join(format!("taktvale-input-{}", process::id()));
    fs::create_dir(&dir).unwrap();
    let run = |args: &[&str], code| invoke(&dir, args, code);
    assert_eq!(run(&["schema"], 0)["ranges"]["format"], "TVSPAN01");
    let recording = Recording::read(include_bytes!(
        "../../../action/tests/frame_schema/published/emberford.json"
    ))
    .unwrap();
    let mut product = trip::cook(&recording).unwrap();
    fs::write(dir.join("trip"), &product).unwrap();
    let id = identity(&product);
    let wrong = "0".repeat(64);
    assert_eq!(
        run(&["ranges", "index", "trip", &wrong, "index"], 2)["error"],
        "product_digest"
    );
    assert!(!dir.join("index").exists());
    let receipt = run(&["ranges", "index", "trip", &id, "index"], 0);
    let pin = receipt["index_blake3_256"].as_str().unwrap();
    let inspect =
        |pin: &str, at: &str, code| run(&["ranges", "input", "trip", "index", pin, at], code);
    assert_eq!(inspect(&id, "0", 2)["error"], "index_digest");
    for arg in ["-1", "x", "3518", "4294967296"] {
        assert_eq!(inspect(pin, arg, 2)["error"], "input_position");
    }
    let selected = inspect(pin, "1729", 0);
    assert_eq!(
        selected["input"],
        json!(recording.local().at(1729).unwrap())
    );
    assert_eq!(selected["range"]["bytes"], 160);
    assert_eq!(selected["whole_product_verified"], false);
    product[0] ^= 1;
    fs::write(dir.join("trip"), &product).unwrap();
    assert_eq!(inspect(pin, "1729", 0), selected);
    assert_eq!(run(&["run", "trip", &id], 2)["error"], "product_digest");
    product[selected["range"]["offset"].as_u64().unwrap() as usize] ^= 1;
    fs::write(dir.join("trip"), &product).unwrap();
    assert_eq!(inspect(pin, "1729", 2)["error"], "range_digest");

    let src = include_bytes!("../../../action/tests/frame_schema/published/hearthstead.json");
    fs::write(dir.join("in.json"), src).unwrap();
    let plan = run(&["ranges", "cook-plan", "in.json", "plan"], 0);
    fs::remove_file(dir.join("in.json")).unwrap();
    let full = plan["file_blake3_256"].as_str().unwrap();
    let result = run(&["ranges", "run-plan", "plan", full], 0);
    assert_eq!(result["operations"], 83);
    let receipt = run(&["ranges", "index", "plan", full, "plan-index"], 0);
    let pin = receipt["index_blake3_256"].as_str().unwrap();
    assert_eq!(
        run(&["ranges", "index", "plan", full, "plan-index"], 2)["error"],
        "output_exists"
    );
    let found = run(&["ranges", "input", "plan", "plan-index", pin, "70"], 0);
    assert_eq!(found["input"], json!(Plan::read(src).unwrap().inputs[70]));
    assert_eq!(found["range"]["bytes"], 456);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_opaque_scene_needs_the_right_common_id_and_no_extraction_replaces_a_file() {
    let dir = std::env::temp_dir().join(format!("taktvale-part-{}", process::id()));
    fs::create_dir(&dir).unwrap();
    let run = |args: &[&str], code| invoke(&dir, args, code);
    let source = outline::compose(outline::SAMPLE).unwrap();
    let scene = b"opaque scene";
    let mut product = game::cook(&source, scene).unwrap();
    let file = dir.join("product");
    fs::write(&file, &product).unwrap();
    let receipt = run(
        &["ranges", "index", "product", &identity(&product), "index"],
        0,
    );
    let pin = receipt["index_blake3_256"].as_str().unwrap();
    let part = run(&["ranges", "book", "product", "index", pin, "common"], 0);
    let shared = part["file_blake3_256"].as_str().unwrap();
    let common = book::cook(&source).unwrap();
    assert_eq!(fs::read(dir.join("common")).unwrap(), common);
    let extract =
        |id: &str, to: &str, code| run(&["ranges", "scene", "product", "index", pin, id, to], code);
    assert_eq!(
        extract(&identity(scene), "view", 2)["error"],
        "scene_dependency"
    );
    *product.last_mut().unwrap() ^= 1;
    fs::write(&file, &product).unwrap();
    assert_eq!(extract(shared, "view", 2)["error"], "range_digest");
    assert!(!dir.join("view").exists());
    *product.last_mut().unwrap() ^= 1;
    fs::write(&file, &product).unwrap();
    assert_eq!(
        extract(shared, "view", 0)["file_blake3_256"],
        identity(scene)
    );
    assert_eq!(fs::read(dir.join("view")).unwrap(), scene);
    assert_eq!(extract(shared, "common", 2)["error"], "output_exists");
    assert_eq!(fs::read(dir.join("common")).unwrap(), common);
    fs::remove_dir_all(dir).unwrap();
}
