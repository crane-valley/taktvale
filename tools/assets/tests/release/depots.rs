use super::{call, write};
use anyhow::Result;
use serde_json::json;
use std::{fs, path::Path};

pub(super) fn verify(profile: &Path, root: &Path, keys: &[&[u8; 32]]) -> Result<()> {
    let layout = root.join("layout.json");
    let main = json!({"id":101,"groups":[1]});
    let data = json!({"id":102,"groups":[2]});
    let plan = json!({"version":1,"game":9,"target":3,"app":100,"primary":101,
        "depots":[data,main]});
    let dir = root.join("depot-preview");
    let prepare = "prepare-depots";
    let check = "check-depots";
    let preview = &[profile, &layout, root, Path::new("preview")];
    let candidate = &[profile, &layout, root, Path::new("candidate")];
    for invalid in [
        json!({"app":0}),
        json!({"target":4}),
        json!({"game":10}),
        json!({"version":2}),
        json!({"primary":103}),
        json!({"primary":0}),
        json!({"branch":"publish"}),
        json!({"depots":[]}),
        json!({"code_signing":layout}),
        json!({"depots":[main]}),
        json!({"depots":[main,main]}),
        json!({"depots":[main,{"id":102,"groups":[1,2]}]}),
        json!({"depots":[main,{"id":102,"groups":[2,2]}]}),
        json!({"depots":[main,{"id":102,"groups":[]}]}),
        json!({"depots":[main,{"id":102,"groups":[3]}]}),
        json!({"depots":[main,{"id":0,"groups":[2]}]}),
        json!({"depots":[main,{"id":102,"groups":[2],"path":"*"}]}),
        json!({"depots":[main,[102,[2]]]}),
    ] {
        let mut bad = plan.clone();
        bad.as_object_mut()
            .unwrap()
            .extend(invalid.as_object().unwrap().clone());
        write(&layout, &bad)?;
        call(prepare, preview, keys, false)?;
        assert!(!dir.exists());
    }
    write(&layout, &plan)?;
    call(
        prepare,
        &[profile, &layout, root, Path::new("live")],
        keys,
        false,
    )?;
    call(prepare, candidate, keys, false)?;
    assert!(!root.join("depot-candidate").exists());
    let cache = root.join("depot-output");
    fs::write(&cache, b"wrong file type")?;
    call(prepare, preview, keys, false)?;
    fs::remove_file(&cache)?;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("Taktvale"), &cache)?;
        call(prepare, preview, keys, false)?;
        fs::remove_file(&cache)?;
    }
    let extra = root.join("Taktvale/unlisted");
    fs::write(&extra, b"private")?;
    call(prepare, preview, keys, false)?;
    assert!(!dir.exists());
    fs::remove_file(&extra)?;
    let first = call(prepare, preview, keys, true)?;
    assert_eq!(first["preview"], true);
    assert_eq!(first["uploaded"], false);
    assert_eq!(first["full_verified"], true);
    assert_eq!(first["code_signature_verified"], false);
    assert_eq!(first["depots"][0]["id"], 101);
    assert_eq!(
        first["depots"][1]["files"],
        json!(["group-00000002.tvseal"])
    );
    let bytes: u64 = first["depots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["bytes"].as_u64().unwrap())
        .sum();
    assert_eq!(first["install_bytes"], bytes);
    assert_eq!(first, call(check, preview, keys, true)?);
    call(prepare, preview, keys, false)?;
    call(check, candidate, keys, false)?;
    let app = dir.join("app_build_100.vdf");
    let script = fs::read_to_string(&app)?;
    assert!(script.contains(first["catalog_blake3_256"].as_str().unwrap()));
    assert!(script.contains("\"ContentRoot\" \"../Taktvale\""));
    assert!(script.contains("\"BuildOutput\" \"../depot-output\""));
    assert!(script.contains("\"102\" \"depot_build_102.vdf\""));
    assert!(script.contains("\"Preview\" \"1\""));
    assert!(script.contains("\"101\" \"depot_build_101.vdf\""));
    assert!(!script.contains("SetLive"));
    assert_eq!(
        fs::read_to_string(dir.join("depot_build_102.vdf"))?,
        "\"DepotBuild\"\n{\n\t\"DepotID\" \"102\"\n\t\"FileMapping\"\n\t{\n\t\t\"LocalPath\" \"group-00000002.tvseal\"\n\t\t\"DepotPath\" \".\"\n\t\t\"Recursive\" \"0\"\n\t}\n}\n"
    );
    let main_script = fs::read_to_string(dir.join("depot_build_101.vdf"))?;
    let names = &first["depots"][0]["files"];
    assert_eq!(names.as_array().unwrap().len(), 4);
    for name in names.as_array().unwrap() {
        assert!(main_script.contains(&format!("\"LocalPath\" {name}")));
    }
    assert!(!main_script.contains('*'));
    fs::write(
        &app,
        script.replace("\"Preview\" \"1\"", "\"Preview\" \"0\""),
    )?;
    call(check, preview, keys, false)?;
    call(prepare, candidate, keys, false)?;
    fs::write(&app, &script)?;
    let foreign = dir.join("extra.vdf");
    fs::write(&foreign, b"")?;
    call(check, preview, keys, false)?;
    fs::remove_file(foreign)?;
    let mut other = plan.clone();
    other["app"] = json!(201);
    write(&layout, &other)?;
    call(prepare, candidate, keys, false)?;
    other["app"] = plan["app"].clone();
    other["depots"] = json!([{"id":101,"groups":[]},{"id":102,"groups":[1,2]}]);
    write(&layout, &other)?;
    call(prepare, candidate, keys, false)?;
    assert!(!root.join("depot-candidate").exists());
    let mut reordered = plan.clone();
    reordered["depots"] = json!([main, data]);
    write(&layout, &reordered)?;
    assert_eq!(first, call(check, preview, keys, true)?);
    let ready = call(prepare, candidate, keys, true)?;
    assert_eq!(ready["preview"], false);
    assert_eq!(ready["uploaded"], false);
    assert_eq!(ready["depots"], first["depots"]);
    assert_eq!(ready, call(check, candidate, keys, true)?);
    let script_path = dir.join("depot_build_101.vdf");
    fs::write(&script_path, main_script.replace("catalog.tvset", "*"))?;
    call(check, preview, keys, false)?;
    call(check, candidate, keys, false)?;
    fs::write(script_path, main_script)?;
    let candidate_file = root.join("depot-candidate/app_build_100.vdf");
    let ready_script = script.replace("\"Preview\" \"1\"", "\"Preview\" \"0\"");
    assert_eq!(fs::read_to_string(&candidate_file)?, ready_script);
    fs::write(&candidate_file, &script)?;
    call(check, candidate, keys, false)?;
    fs::write(&candidate_file, &ready_script)?;
    let extra = root.join("depot-candidate/extra.vdf");
    fs::write(&extra, b"")?;
    call(check, candidate, keys, false)?;
    fs::remove_file(extra)?;
    #[cfg(unix)]
    {
        let saved = root.join("outside.vdf");
        fs::rename(&candidate_file, &saved)?;
        std::os::unix::fs::symlink(&saved, &candidate_file)?;
        call(check, candidate, keys, false)?;
        fs::remove_file(&candidate_file)?;
        fs::rename(saved, &candidate_file)?;
    }
    assert_eq!(ready, call(check, candidate, keys, true)?);
    let group = root.join("Taktvale/group-00000002.tvseal");
    let original = fs::read(&group)?;
    let mut damaged = original.clone();
    *damaged.last_mut().unwrap() ^= 1;
    fs::write(&group, damaged)?;
    call(check, preview, keys, false)?;
    fs::write(group, original)?;
    fs::remove_file(&app)?;
    call(check, preview, keys, false)?;
    Ok(())
}
