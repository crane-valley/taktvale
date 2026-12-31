use super::{
    SOURCE, SOURCES,
    compat::{PUBLISHED, compare},
    examples, joined,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{env, fs::File, io::Read, process::Command};

const RELEASES: &[(&str, &str)] = &[(
    PUBLISHED,
    "06a2122b529d8beae61831b495ca60b5c6f895bed039e8f377ad742041fe0e8c",
)];

#[test]
fn the_product_preserves_every_published_layout() {
    // The Linux PR checkout has both parents. Check its base even if this
    // change also edits the snapshot and its checksum. Windows has a shallow checkout.
    if env::var("GITHUB_EVENT_NAME").as_deref() == Ok("pull_request")
        && env::var("RUNNER_OS").as_deref() == Ok("Linux")
    {
        let git = |args: &[&str]| {
            let result = Command::new("git").args(args).output().unwrap();
            let error = String::from_utf8_lossy(&result.stderr);
            assert!(result.status.success(), "{args:?}: {error}");
            String::from_utf8(result.stdout).unwrap()
        };
        let prior = SOURCES
            .map(|(path, _)| path)
            .into_iter()
            .filter_map(|path| {
                let listed = git(&["ls-tree", "--full-tree", "--name-only", "HEAD^1", path]);
                (!listed.is_empty()).then(|| git(&["cat-file", "blob", &format!("HEAD^1:{path}")]))
            });
        let prior: Vec<_> = prior.collect();
        if !prior.is_empty() {
            compare(&joined(prior), &SOURCE).unwrap();
        }
    }
    let mut previous = PUBLISHED;
    for &(schema, digest) in RELEASES {
        assert_eq!(
            format!("{:x}", Sha256::digest(schema)),
            digest,
            "Published schema changed"
        );
        compare(previous, schema).unwrap();
        previous = schema;
    }
    let added = compare(previous, &SOURCE).unwrap();
    assert_eq!(
        added, 0,
        "Record the new layout alongside the old ones in a new release snapshot"
    );
}

fn proposal(key: &str, fallback: &str) -> Result<String, String> {
    let Some(path) = env::var_os(key) else {
        return Ok(fallback.to_owned());
    };
    let mut text = String::new();
    File::open(&path)
        .and_then(|file| file.take(65_537).read_to_string(&mut text))
        .map_err(|e| format!("{key} {path:?}: {e}"))?;
    Ok(text)
}

#[test]
fn compare_layouts() -> Result<(), String> {
    let base = proposal("TAKTVALE_SCHEMA_BASE", RELEASES.last().unwrap().0)?;
    let next = proposal("TAKTVALE_SCHEMA_CANDIDATE", &SOURCE)?;
    let added = compare(&base, &next)?;
    println!(
        "All prior layouts retained. Additional layouts: {added}. No migration or admission implied."
    );
    Ok(())
}

fn rejected(candidate: &Value, expected: &str) {
    let actual = compare(PUBLISHED, &candidate.to_string()).unwrap_err();
    assert!(
        actual.contains(expected),
        "expected {expected:?}, got {actual:?}"
    );
}

#[test]
fn a_valid_schema_can_still_break_published_bytes() {
    let mut next = examples();
    next["frames"][0]["fields"]
        .as_array_mut()
        .unwrap()
        .reverse();
    next["frames"][1]["fields"][0]["type"]["enum8"]
        .as_array_mut()
        .unwrap()
        .reverse();
    next["frames"].as_array_mut().unwrap().reverse();
    assert_eq!(compare(PUBLISHED, &next.to_string()), Ok(0));

    let mut next = examples();
    next["frames"][0]["version"] = json!(2);
    rejected(&next, "missing published ExpeditionSubmission v1");
    let mut next = examples();
    next["frames"][1]["name"] = json!("TownOrder");
    rejected(&next, "missing published SettlementInput v1");
    let mut next = examples();
    next["frames"][0]["fields"][0]["offset"] = json!(4);
    next["frames"][0]["fields"][1]["offset"] = json!(0);
    rejected(&next, "ExpeditionSubmission v1 changed");
    let mut next = examples();
    next["frames"][1]["fields"].as_array_mut().unwrap().pop();
    next["frames"][1]["bytes"] = json!(20);
    rejected(&next, "SettlementInput v1 changed");
}

fn append_version(schema: &mut Value, mut record: Value, version: u16) {
    record["version"] = json!(version);
    schema["frames"].as_array_mut().unwrap().push(record);
}

#[test]
fn extending_a_closed_enum_requires_a_new_layout() {
    let mut extended = examples();
    extended["frames"][1]["fields"][0]["type"]["enum8"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"Repair","value":12}));
    rejected(&extended, "SettlementInput v1 changed");

    let mut next = examples();
    append_version(&mut next, extended["frames"][1].clone(), 2);
    let published = next.to_string();
    assert_eq!(compare(PUBLISHED, &published), Ok(1));

    next["frames"][2]["fields"][0]["type"]["enum8"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert!(
        compare(&published, &next.to_string())
            .unwrap_err()
            .contains("SettlementInput v2 changed")
    );
}

#[test]
fn removing_a_symbol_reserves_its_number_and_name_across_later_versions() {
    let mut next = examples();
    let original = next["frames"][1].clone();
    let mut smaller = original.clone();
    smaller["fields"].as_array_mut().unwrap().pop();
    smaller["bytes"] = json!(20);
    smaller["fields"][0]["type"]["enum8"]
        .as_array_mut()
        .unwrap()
        .pop();
    append_version(&mut next, smaller.clone(), 2);
    append_version(&mut next, smaller.clone(), 5);
    assert_eq!(compare(PUBLISHED, &next.to_string()), Ok(2));

    let mut inserted = next.clone();
    append_version(&mut inserted, smaller.clone(), 3);
    assert!(
        compare(&next.to_string(), &inserted.to_string())
            .unwrap_err()
            .contains("cannot insert")
    );

    for (id, name, expected) in [
        (9, "reserved", "retired reserved"),
        (9, "extension", "retired reserved"),
        (12, "reserved", "cannot renumber"),
        (12, "extension", ""),
    ] {
        let mut proposal = next.clone();
        let mut fields = original.clone();
        fields["fields"][0] = smaller["fields"][0].clone();
        fields["fields"][8]["id"] = json!(id);
        fields["fields"][8]["name"] = json!(name);
        append_version(&mut proposal, fields, 6);
        if expected.is_empty() {
            assert_eq!(compare(PUBLISHED, &proposal.to_string()), Ok(3));
        } else {
            rejected(&proposal, expected);
        }
    }
    for (value, name, expected) in [
        (11, "Renew", "retired Renew"),
        (11, "Other", "retired Renew"),
        (17, "Renew", "cannot renumber"),
        (17, "Other", ""),
    ] {
        let mut proposal = next.clone();
        let mut tags = smaller.clone();
        tags["fields"][0]["type"]["enum8"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":name, "value":value}));
        append_version(&mut proposal, tags, 6);
        if expected.is_empty() {
            assert_eq!(compare(PUBLISHED, &proposal.to_string()), Ok(3));
        } else {
            rejected(&proposal, expected);
        }
    }
}

#[test]
fn every_field_and_variant_keeps_its_identity_in_place_and_across_versions() {
    let published = examples();
    for (i, frame) in published["frames"].as_array().unwrap().iter().enumerate() {
        let reject_change = |pointer: &str, value: Value, reason: &str| {
            let mut edited = published.clone();
            *edited["frames"][i].pointer_mut(pointer).unwrap() = value;
            let mut added = published.clone();
            append_version(&mut added, edited["frames"][i].clone(), 2);
            for (proposal, expected) in [(&edited, "v1 changed"), (&added, reason)] {
                let text = proposal.to_string();
                super::generate(&text).unwrap();
                let error = compare(PUBLISHED, &text).unwrap_err();
                assert!(
                    error.contains(expected),
                    "{}{pointer}: {error}",
                    frame["name"]
                );
            }
        };

        for (j, field) in frame["fields"].as_array().unwrap().iter().enumerate() {
            let path = format!("/fields/{j}");
            reject_change(&format!("{path}/id"), json!(65535), "cannot renumber");
            reject_change(&format!("{path}/name"), json!("renamed"), "cannot change");
            let replacement = match field["type"].as_str() {
                Some("u8") => "zero8",
                Some("u32") => "zero32",
                Some("zero32") => "u32",
                _ => "u8",
            };
            reject_change(&format!("{path}/type"), json!(replacement), "cannot change");
            if let Some(tags) = field["type"]["enum8"].as_array() {
                for k in 0..tags.len() {
                    let tag = format!("{path}/type/enum8/{k}");
                    reject_change(&format!("{tag}/name"), json!("Renamed"), "cannot change");
                    reject_change(&format!("{tag}/value"), json!(255), "cannot renumber");
                }
            }
        }
    }
}

#[test]
fn check_both_operands_before_comparison() {
    for bad in [
        "{}",
        "garbage",
        &" ".repeat(65_537),
        r#"[1,"little",[["Example",1,1,[[1,"field",0,"u8"]]]]]"#,
        r#"{"format":1,"endian":"little","frames":[["Example",1,1,[[1,"field",0,"u8"]]]]}"#,
        r#"{"format":1,"endian":"little","frames":[{"name":"Example","version":1,"bytes":1,"fields":[{"id":1,"name":"tag","offset":0,"type":{"enum8":[["Move",1]]}}]}]}"#,
        r#"{"format":1,"endian":"little","frames":[{"name":"Example","version":1,"bytes":1,"fields":[[1,"field",0,"u8"]]}]}"#,
    ] {
        assert!(
            compare(PUBLISHED, bad)
                .unwrap_err()
                .starts_with("candidate schema:")
        );
        assert!(
            compare(bad, PUBLISHED)
                .unwrap_err()
                .starts_with("published schema:")
        );
    }
}
