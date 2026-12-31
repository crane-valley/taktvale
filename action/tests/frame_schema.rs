#[path = "frame_schema/compat.rs"]
mod compat;
#[path = "frame_schema/evolution.rs"]
mod evolution;
#[path = "frame_schema/trial.rs"]
mod trial;

use serde_json::{Value, json};
use std::sync::LazyLock;
use taktvale_host::schema::generate;

const SOURCES: [(&str, &str); 2] = [
    (
        "action/expedition/src/frames.json",
        include_str!("../expedition/src/frames.json"),
    ),
    (
        "action/settlement/src/frames.json",
        include_str!("../settlement/src/frames.json"),
    ),
];
static SOURCE: LazyLock<String> = LazyLock::new(|| joined(SOURCES.map(|(_, text)| text)));

fn joined<T: AsRef<str>>(parts: impl IntoIterator<Item = T>) -> String {
    let mut parts = parts
        .into_iter()
        .map(|text| serde_json::from_str::<Value>(text.as_ref()).unwrap());
    let mut all = parts.next().unwrap();
    for mut part in parts {
        let frames = part["frames"].as_array_mut().unwrap();
        all["frames"].as_array_mut().unwrap().append(frames);
        assert_eq!(all["format"], part["format"]);
    }
    all.to_string()
}

fn frames() -> Value {
    serde_json::from_str(&SOURCE).unwrap()
}

fn examples() -> Value {
    serde_json::from_str(compat::PUBLISHED).unwrap()
}

#[test]
fn the_build_is_independent_of_declaration_order_and_whitespace() {
    let expected = generate(&SOURCE).unwrap();
    let mut source = frames();
    for record in source["frames"].as_array_mut().unwrap() {
        let fields = record["fields"].as_array_mut().unwrap();
        for field in &mut *fields {
            if let Some(tags) = field.pointer_mut("/type/enum8") {
                tags.as_array_mut().unwrap().reverse();
            }
        }
        fields.reverse();
    }
    source["frames"].as_array_mut().unwrap().reverse();
    assert_eq!(generate(&source.to_string()).unwrap(), expected);
}

#[test]
fn published_field_numbers_stay_bound_to_the_same_names() {
    let source = frames();
    for (name, names) in [
        ("ExpeditionSubmission", &["binding", "tick", "code"][..]),
        (
            "SettlementInput",
            &[
                "tag",
                "meta",
                "count",
                "padding",
                "player",
                "generation",
                "number",
                "object",
                "reserved",
            ][..],
        ),
    ] {
        let record = source["frames"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == name && r["version"] == 1)
            .unwrap();
        let fields = record["fields"].as_array().unwrap();
        assert_eq!(fields.len(), names.len());
        for (i, key) in names.iter().enumerate() {
            assert!(fields.iter().any(|f| f["id"] == i + 1 && f["name"] == *key));
        }
    }
}

#[test]
fn a_new_version_has_distinct_types_and_cannot_replace_version_one() {
    let mut source = examples();
    let original = generate(&source.to_string()).unwrap();
    let mut next = source["frames"][1].clone();
    let list = source["frames"].as_array_mut().unwrap();
    list.push(next.clone());
    assert!(generate(&source.to_string()).is_err());
    next["version"] = json!(2);
    next["fields"][0]["type"]["enum8"][0]["value"] = json!(21);
    source["frames"][2] = next;
    let rust = generate(&source.to_string()).unwrap();
    assert!(rust.starts_with(&original));
    assert!(rust.contains("21 => SettlementInputV2Tag::Walk"));
}

#[test]
fn bad_names_types_ranges_offsets_and_tags_stop_generation() {
    for (pointer, replacement) in [
        ("/format", json!(2)),
        ("/endian", json!("big")),
        ("/frames", json!([])),
        ("/frames/0/version", json!(0)),
        ("/frames/0/bytes", json!(10)),
        ("/frames/0/bytes", json!(257)),
        ("/frames/0/fields", json!([])),
        ("/frames/0/fields/1/offset", json!(3)),
        ("/frames/0/fields/1/offset", json!(5)),
        ("/frames/0/fields/0/offset", json!(65535)),
        ("/frames/0/fields/0/type", json!("usize")),
        ("/frames/0/fields/1/id", json!(1)),
        ("/frames/0/fields/0/id", json!(0)),
        ("/frames/0/fields/1/name", json!("binding")),
        ("/frames/0/fields/0/name", json!("self")),
        ("/frames/0/fields/0/name", json!("x\n}")),
        ("/frames/1/name", json!("Ok;")),
        ("/frames/1/fields/0/type/enum8", json!([])),
        ("/frames/1/fields/0/type/enum8/0/name", json!("Gather")),
        ("/frames/1/fields/0/type/enum8/0/name", json!("Self")),
        ("/frames/1/fields/0/type/enum8/0/value", json!(2)),
        ("/frames/1/fields/0/type/enum8/0/value", json!(256)),
    ] {
        let mut source = examples();
        *source.pointer_mut(pointer).unwrap() = replacement;
        assert!(generate(&source.to_string()).is_err(), "{pointer}");
    }
    let mut extra = examples();
    extra["frames"][0]["fields"][0]["unknown"] = json!(0);
    assert!(generate(&extra.to_string()).is_err());
    assert!(generate(&SOURCE.replacen('{', r#"{"format":1,"#, 1)).is_err());
    assert!(generate(&format!("{}{}", " ".repeat(65_536), *SOURCE)).is_err());
}
