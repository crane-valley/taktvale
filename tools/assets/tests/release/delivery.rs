use super::write;
use anyhow::Result;
use serde_json::{Value, json};
use std::{fs, path::Path};

pub(super) fn fixture(before: &Value, after: &Value) -> Value {
    let snapshot = |receipt: &Value, build: u64| {
        let depots: Vec<_> = receipt["depots"].as_array().unwrap().iter().enumerate().map(|(i, depot)| {
            json!({"id":depot["id"],"manifest":(u64::MAX - 10 * build - i as u64).to_string()})
        }).collect();
        json!({"revision":receipt["revision"],"build":build,
        "catalog_blake3_256":receipt["catalog_blake3_256"],"depots":depots})
    };
    json!({"version":1,"app":before["app"],"origin":"fixture","before":snapshot(before,1),
        "after":snapshot(after,2),"state":"complete","isolated_remote_update":true,
        "download_bytes":1234,"expected_download_bytes":1234,"elapsed_ms":2345})
}

pub(super) fn addon_fixture(base: &Value, before: &Value, after: &Value) -> Value {
    let mut record = fixture(before, after);
    for key in ["before", "after"] {
        let mounts = record[key]["depots"].as_array_mut().unwrap();
        for entry in base["depots"].as_array().unwrap() {
            mounts.push(json!({"id":entry["id"],"manifest":entry["id"].to_string()}));
        }
    }
    json!({"version":1,"directory":before["directory"],
        "base_catalog_blake3_256":base["catalog_blake3_256"],
        "base_layout_blake3_256":base["layout_blake3_256"],"delivery":record})
}

pub(super) fn exercise(
    old: [&Path; 3],
    new: [&Path; 3],
    earlier: &Value,
    invoke: impl Fn(&[&Path], bool) -> Result<Value>,
) -> Result<()> {
    let [first, layout, start] = old;
    let [second, plan, end] = new;
    let prepare = Path::new("prepare-depots");
    let candidate = Path::new("candidate");
    invoke(&[prepare, first, layout, start, candidate], true)?;
    invoke(&[prepare, second, plan, end, Path::new("preview")], true)?;
    let revised = invoke(&[prepare, second, plan, end, candidate], true)?;
    let record = fixture(earlier, &revised);
    let file = end.join("record.json");
    let check = Path::new("check-delivery");
    let args = [check, first, layout, start, second, plan, end, &file];
    write(&file, &record)?;
    let result = invoke(&args, true)?;
    assert_eq!(result["observation"], record);
    assert_eq!(result["remote_verified"], false);
    assert_eq!(result["full_verified"], true);
    assert_eq!(result["changed_depots"], json!([102]));
    let mut boundary = record.clone();
    boundary["before"]["depots"][0]["manifest"] = json!("1");
    boundary["after"]["depots"][0]["manifest"] = json!(u64::MAX.to_string());
    write(&file, &boundary)?;
    assert_eq!(invoke(&args, true)?["observation"], boundary);
    write(&file, &record)?;
    assert_eq!(
        result["local_update"]["files"],
        json!(["catalog.tvset", "group-00000001.tvseal"])
    );
    invoke(
        &[check, second, plan, end, first, layout, start, &file],
        false,
    )?;
    for (field, value) in [
        ("/app", json!(1)),
        ("/version", json!(2)),
        ("/origin", json!("estimate")),
        ("/state", json!("paused")),
        ("/isolated_remote_update", json!(false)),
        ("/elapsed_ms", json!(0)),
        ("/download_bytes", json!(0)),
        ("/expected_download_bytes", json!(1235)),
        ("/before/build", json!(2)),
        ("/after/build", json!(0)),
        ("/after/build", json!("3")),
        ("/before/depots/0/manifest", json!(1)),
        ("/after/depots/0/manifest", json!("0")),
        ("/after/depots/0/manifest", json!("+1")),
        ("/after/revision", json!(7)),
        (
            "/before/catalog_blake3_256",
            revised["catalog_blake3_256"].clone(),
        ),
        ("/after/depots", json!([])),
        ("/before/depots/0/id", json!(44)),
        ("/before/depots/0/manifest", json!("0001")),
        ("/after/depots/0/manifest", json!("18446744073709551616")),
        (
            "/before/depots/0/manifest",
            record["after"]["depots"][0]["manifest"].clone(),
        ),
        (
            "/after/depots",
            json!([{"id":102,"manifest":"1"},{"id":102,"manifest":"2"}]),
        ),
    ] {
        let mut bad = record.clone();
        *bad.pointer_mut(field).unwrap() = value;
        write(&file, &bad)?;
        invoke(&args, false)?;
    }
    let mut extra = record.clone();
    extra["download_bytes"] = json!(0);
    extra["expected_download_bytes"] = json!(0);
    write(&file, &extra)?;
    invoke(&args, false)?;
    let mut extra = record.clone();
    extra["before"]["notes"] = json!("unrecognized");
    write(&file, &extra)?;
    invoke(&args, false)?;
    write(&file, &record)?;
    for path in [
        start.join("Taktvale/group-00000001.tvseal"),
        end.join("Taktvale/group-00000001.tvseal"),
        start.join("depot-preview/app_build_101.vdf"),
        end.join("depot-candidate/app_build_101.vdf"),
    ] {
        let saved = fs::read(&path)?;
        let mut damaged = saved.clone();
        *damaged.last_mut().unwrap() ^= 1;
        fs::write(&path, damaged)?;
        invoke(&args, false)?;
        fs::write(path, saved)?;
    }
    assert_eq!(invoke(&args, true)?, result);
    Ok(())
}
