//! Compile the historical and experimental layouts together, outside the product.
use super::{
    compat::{PUBLISHED, compare},
    examples, generate,
};
use serde_json::json;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn experiment() -> String {
    let mut schema = examples();
    let frames = schema["frames"].as_array_mut().unwrap();
    for mut v2 in frames.clone() {
        v2["version"] = json!(2);
        let width = v2["bytes"].as_u64().unwrap();
        v2["bytes"] = json!(width + 5);
        if v2["name"] == "SettlementInput" {
            let tags = v2["fields"][0]["type"]["enum8"].as_array_mut().unwrap();
            tags.retain(|tag| tag["name"] != "Renew");
        }
        let fields = v2["fields"].as_array_mut().unwrap();
        fields.push(json!({"id":10, "name":"presence", "offset":width,
            "type":{"enum8":[{"name":"Absent","value":0},{"name":"Present","value":1}]}}));
        fields.push(json!({"id":11, "name":"note", "offset":width + 1, "type":"u32"}));
        frames.push(v2);
    }
    schema.to_string()
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn generated_readers_and_writers_cross_versions_without_losing_values() {
    let candidate = experiment();
    assert_eq!(compare(PUBLISHED, &candidate), Ok(2));

    // Compile only the fixtures built above. Proposal paths never supply executable input.
    let out = Path::new(env!("OUT_DIR")).join(format!("exchange-{}", std::process::id()));
    fs::create_dir(&out).unwrap();
    let _scratch = Scratch(out.clone());
    fs::write(out.join("published.rs"), generate(PUBLISHED).unwrap()).unwrap();
    fs::write(out.join("experiment.rs"), generate(&candidate).unwrap()).unwrap();
    let program = out.join(format!("exchange{}", env::consts::EXE_SUFFIX));
    let driver = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/frame_schema/exchange.rs");
    let built = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .env("EXCHANGE_DIR", &out)
        .current_dir(&out)
        .arg("--edition=2024")
        .arg(driver)
        .arg("-o")
        .arg(&program)
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let test = Command::new(program).output().unwrap();
    assert!(
        test.status.success(),
        "{}: {}",
        test.status,
        String::from_utf8_lossy(&test.stderr)
    );
}
