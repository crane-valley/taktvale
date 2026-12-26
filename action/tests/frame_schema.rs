//! Exercise the same schema compiler that produced the library under test.
#[path = "../src/schema/generate.rs"]
mod schema;

use schema::generate;
use serde_json::{Value, json};

const SOURCE: &str = include_str!("../src/schema/frames.json");
const RUST: &str = include_str!(concat!(env!("OUT_DIR"), "/frames.rs"));

fn frames() -> Value {
    serde_json::from_str(SOURCE).unwrap()
}

// Give the indexed mutation cases stable targets even when the schema is reordered or extended.
fn examples() -> Value {
    let mut source = frames();
    let list = source["frames"].as_array_mut().unwrap();
    list.retain(|r| {
        r["version"] == 1 && (r["name"] == "ExpeditionSubmission" || r["name"] == "SettlementInput")
    });
    list.sort_by_key(|r| r["name"].to_string());
    for record in list {
        let fields = record["fields"].as_array_mut().unwrap();
        fields.sort_by_key(|f| f["offset"].as_u64().unwrap());
        for field in fields {
            if let Some(tags) = field.pointer_mut("/type/enum8") {
                tags.as_array_mut()
                    .unwrap()
                    .sort_by_key(|t| t["value"].as_u64().unwrap());
            }
        }
    }
    source
}

#[test]
fn the_build_is_independent_of_declaration_order_and_whitespace() {
    assert_eq!(generate(SOURCE).unwrap(), RUST);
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
    assert_eq!(generate(&source.to_string()).unwrap(), RUST);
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
    assert!(generate(&format!("{}{}", " ".repeat(65_536), SOURCE)).is_err());
}
