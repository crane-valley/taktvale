use super::*;

const MISSING: &[&str] = &[
    "asn1-rs-impl-0.2.0",
    "dunce-1.0.5",
    "gpu-alloc-0.6.2",
    "gpu-alloc-types-0.3.1",
    "gpu-descriptor-0.3.2",
    "gpu-descriptor-types-0.2.0",
    "naga-26.0.0",
    "profiling-1.0.18",
    "spirv-0.3.0+sdk-1.3.268.0",
    "wgpu-core-deps-windows-linux-android-26.0.0",
];

const ZSTD_LICENSES: &[(&str, &str, &[&str])] = &[
    ("zstd-safe-8.4.0", "BSD-3-Clause", &["LICENSE"]),
    (
        "zstd-sys-2.2.0+zstd.1.6.0",
        "BSD-3-Clause AND BSD-2-Clause",
        &["LICENSE", "LICENSE.BSD-3-CLAUSE", "LICENSE.BSD-2-CLAUSE"],
    ),
];

const NATIVE_APACHE: &[(&str, &str, &str)] = &[
    (
        "blake3-1.8.9",
        "CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception",
        "LICENSE_A2",
    ),
    (
        "constant_time_eq-0.6.2",
        "CC0-1.0 OR MIT-0 OR Apache-2.0",
        "LICENSE-APACHE",
    ),
];

fn companion(file: &str) -> bool {
    let upper = file.to_ascii_uppercase();
    [
        "LICENSE",
        "LICENCE",
        "NOTICE",
        "COPYING",
        "COPYRIGHT",
        "UNLICENSE",
    ]
    .iter()
    .any(|s| upper.starts_with(s))
}

fn checked_id(name: &str, ver: &str) -> Result<String> {
    ensure!(
        !name.is_empty()
            && !ver.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            && ver
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".+-".contains(&b)),
        "Invalid package name or version"
    );
    Ok(format!("{name}-{ver}"))
}

fn choice(name: &str, expression: &str) -> Result<&'static str> {
    if let Some(&(_, terms, _)) = ZSTD_LICENSES.iter().find(|&&(id, _, _)| name == id) {
        ensure!(
            expression == terms,
            "Review license for {name}: {expression}"
        );
        return Ok(terms);
    }
    if NATIVE_APACHE
        .iter()
        .any(|&(id, terms, _)| name == id && expression == terms)
    {
        return Ok("Apache-2.0");
    }
    if matches!(
        (name, expression),
        ("asn1-rs-impl-0.2.0", "MIT/Apache-2.0")
            | ("dunce-1.0.5", "CC0-1.0 OR MIT-0 OR Apache-2.0")
    ) || MISSING.contains(&name) && matches!(expression, "Apache-2.0" | "MIT OR Apache-2.0")
    {
        return Ok("Apache-2.0");
    }
    Ok(match expression {
        "(MIT OR Apache-2.0) AND Unicode-3.0" => "MIT AND Unicode-3.0",
        "Apache-2.0 AND MIT" => "Apache-2.0 AND MIT",
        "Apache-2.0" => "Apache-2.0",
        "ISC" => "ISC",
        "Apache-2.0 OR ISC OR MIT" if name == "rustls-0.23.49" => "MIT",
        "BSD-3-Clause" if name == "subtle-2.6.1" => "BSD-3-Clause",
        "Apache-2.0 AND ISC" if name == "ring-0.17.14" => "Apache-2.0 AND ISC",
        "ISC AND (Apache-2.0 OR ISC)" if name == "aws-lc-rs-1.20.0" => "Apache-2.0 AND ISC",
        "ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0)"
            if name == "aws-lc-sys-0.48.0" =>
        {
            "Apache-2.0 AND ISC AND MIT AND BSD-3-Clause"
        }
        "Zlib" => "Zlib",
        "CC0-1.0" if name == "hexf-parse-0.2.1" => "CC0-1.0",
        "MIT"
        | "MIT OR Apache-2.0"
        | "MIT/Apache-2.0"
        | "Apache-2.0/MIT"
        | "Unlicense OR MIT"
        | "Apache-2.0 OR MIT"
        | "0BSD OR MIT OR Apache-2.0"
        | "BSD-2-Clause OR Apache-2.0 OR MIT"
        | "Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT"
        | "Zlib OR Apache-2.0 OR MIT"
        | "MIT OR Zlib OR Apache-2.0"
        | "MIT OR Apache-2.0 OR Zlib" => "MIT",
        _ => bail!("Review license for {name}: {expression}"),
    })
}

fn package(root: &Path, crate_dir: &Path, out: &Path, id: &str, terms: &str) -> Result<()> {
    fs::create_dir(out)?;
    let mut texts = Vec::new();
    for item in fs::read_dir(crate_dir)? {
        let item = item?;
        let file = item.file_name();
        let Some(name) = file.to_str() else { continue };
        if companion(name) && item.file_type()?.is_file() {
            data::copy(item.path(), out.join(name))?;
            texts.push(name.to_ascii_uppercase());
        }
    }
    if terms == "CC0-1.0" {
        fs::write(out.join("CC0-1.0.txt"), include_bytes!("CC0-1.0.txt"))?;
    } else if terms == "Apache-2.0" && MISSING.contains(&id) {
        data::copy(root.join("LICENSE"), out.join("Apache-2.0.txt"))?;
    } else {
        ensure!(
            texts
                .iter()
                .any(|n| n.starts_with("LICEN") || n.starts_with("COPYING")),
            "Review missing license for {id}"
        );
        if let Some(&(_, _, files)) = ZSTD_LICENSES.iter().find(|&&(name, _, _)| name == id) {
            for &file in files {
                ensure!(
                    texts.iter().any(|text| text == file),
                    "Missing {file} for {id}"
                );
            }
        }
        if id == "aws-lc-sys-0.48.0" {
            data::copy(crate_dir.join("aws-lc/LICENSE"), out.join("LICENSE-AWS-LC"))?;
        }
        if id == "ring-0.17.14" {
            for required in ["LICENSE-BORINGSSL", "LICENSE-OTHER-BITS"] {
                ensure!(
                    texts.iter().any(|t| t == required),
                    "Missing {required} for {id}"
                );
            }
        }
        if terms.contains("Unicode-3.0") {
            ensure!(
                texts.iter().any(|t| t.contains("UNICODE")),
                "Missing Unicode terms"
            );
        }
        if terms == "Apache-2.0 AND MIT" {
            ensure!(
                texts.iter().any(|t| t.contains("MIT")) && texts.len() > 1,
                "Missing combined terms for {id}"
            );
        }
        if let Some(&(_, _, file)) = NATIVE_APACHE.iter().find(|&&(name, _, _)| name == id) {
            ensure!(
                texts.iter().any(|text| text == file),
                "Missing Apache-2.0 text for {id}"
            );
        }
    }
    Ok(())
}

fn shared_support(name: &str, license: &Value, target: &str) -> bool {
    license == "Apache-2.0"
        && (matches!(
            name,
            "taktvale-mesh-codec"
                | "taktvale-compound"
                | "taktvale-localization"
                | "taktvale-shell"
        ) || (name == "taktvale-windows" && target == "x86_64-pc-windows-msvc"))
}

pub fn install(root: &Path, stage: &Path, packages: &[Value], product: &Product) -> Result<Value> {
    for name in ["LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md"] {
        data::copy(root.join(name), stage.join(name))?;
    }
    let licenses = stage.join("licenses");
    fs::create_dir(&licenses)?;
    let mut index = serde_json::Map::new();
    for p in packages {
        let name = p["name"].as_str().context("Missing crate name")?;
        if p["source"].is_null() {
            ensure!(
                matches!(
                    name,
                    "taktvale-action" | "taktvale-viewer" | "taktvale-history"
                ) || shared_support(name, &p["license"], TARGET)
                    || (matches!(product, Product::Workshop)
                        && matches!(name, "taktvale-assets" | "taktvale-strike")
                        && p["license"] == "Apache-2.0")
                    || (product.native()
                        && matches!(
                            name,
                            "taktvale-fir-creek"
                                | "taktvale-alder"
                                | "taktvale-crossing"
                                | "taktvale-ridgewater"
                                | "taktvale-bellback"
                                | "taktvale-observer"
                                | "taktvale-view"
                                | "taktvale-encounter-index"
                                | "taktvale-encounter"
                                | "taktvale-expedition"
                                | "taktvale-d3d12"
                                | "taktvale-forest-shaders"
                        )
                        && p["license"] == "Apache-2.0"),
                "Review local crate {name}"
            );
            continue;
        }
        ensure!(
            p["source"] == "registry+https://github.com/rust-lang/crates.io-index",
            "Review new crate source"
        );
        let id = checked_id(name, p["version"].as_str().context("Missing version")?)?;
        let terms = choice(&id, p["license"].as_str().context("Missing license")?)?;
        let entry = json!({"license":p["license"],"terms":terms,"repository":p["repository"],"authors":p["authors"]});
        if let Some(found) = index.get(&id) {
            ensure!(found == &entry, "Conflicting metadata for {id}");
            continue;
        }
        let parent = Path::new(p["manifest_path"].as_str().context("Missing manifest")?)
            .parent()
            .context("Missing directory")?;
        package(root, parent, &licenses.join(&id), &id, terms)?;
        index.insert(id, entry);
    }
    let sysroot = String::from_utf8(run(Command::new("rustc").args(["--print", "sysroot"]))?)?;
    let dir = Path::new(sysroot.trim()).join("share/doc/rust");
    data::copy(
        dir.join("COPYRIGHT-library.html"),
        licenses.join("COPYRIGHT-library.html"),
    )?;
    let dest = licenses.join("licenses");
    fs::create_dir(&dest)?;
    for item in fs::read_dir(dir.join("licenses"))? {
        let item = item?;
        ensure!(
            item.file_type()?.is_file(),
            "Unexpected compiler license path"
        );
        data::copy(item.path(), dest.join(item.file_name()))?;
    }
    Ok(Value::Object(index))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_support_is_shared_by_native_and_reference_kits() {
        let windows = "x86_64-pc-windows-msvc";
        let linux = "x86_64-unknown-linux-gnu";
        let license = json!("Apache-2.0");
        assert!(shared_support("taktvale-windows", &license, windows));
        assert!(!shared_support("taktvale-windows", &license, linux));
        assert!(!shared_support("taktvale-windows", &json!("MIT"), windows));
        assert!(!shared_support("taktvale-other", &license, windows));
        for target in [windows, linux] {
            assert!(shared_support("taktvale-mesh-codec", &license, target));
            assert!(shared_support("taktvale-compound", &license, target));
            assert!(shared_support("taktvale-localization", &license, target));
            assert!(shared_support("taktvale-shell", &license, target));
        }
    }

    #[test]
    fn review_each_new_transport_or_native_license() {
        let license = "ISC AND (Apache-2.0 OR ISC)";
        assert_eq!(
            choice("aws-lc-rs-1.20.0", license).unwrap(),
            "Apache-2.0 AND ISC"
        );
        assert!(choice("aws-lc-rs-1.20.1", license).is_err());
        assert!(choice("aws-lc-rs-1.20.0", "ISC AND Unknown").is_err());
        assert!(choice("ring-next", "Apache-2.0 AND ISC").is_err());
    }

    #[test]
    fn review_unknown_terms_and_dependencies() {
        assert_eq!(
            choice("naga-26.0.0", "MIT OR Apache-2.0").unwrap(),
            "Apache-2.0"
        );
        assert!(choice("hexf-parse-0.2.2", "CC0-1.0").is_err());
        assert!(choice("demo-1.0.0", "MIT AND GPL-3.0").is_err());
        for &(id, expression, files) in ZSTD_LICENSES {
            assert_eq!(choice(id, expression).unwrap(), expression);
            assert!(choice("different-version", expression).is_err());
            assert!(choice(id, "MIT").is_err());
            assert!(files.iter().all(|f| companion(f)));
        }
        for &(id, expression, _) in NATIVE_APACHE {
            assert_eq!(choice(id, expression).unwrap(), "Apache-2.0");
            assert!(choice("different-version", expression).is_err());
        }
        for (n, v) in [
            ("../file", "1.0"),
            ("foo/bar", "1"),
            ("file", "1/../../a"),
            ("foo", "1:0"),
        ] {
            assert!(checked_id(n, v).is_err());
        }
        assert!(checked_id("spirv", "0.3.0+sdk-1.3.268.0").is_ok());
        assert!(companion("NOTICES.md"));
    }
}
