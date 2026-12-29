use super::{call, inventory, write};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
use taktvale_pack::release::publish;

pub(super) fn add_leaves(root: &Path) -> Result<()> {
    let path = root.join("recipe-2.json");
    let mut recipe: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let products = recipe["products"]
        .as_array_mut()
        .context("missing products")?;
    for (id, replaceable) in [(2, false), (10, true)] {
        let mut extra = products[0].clone();
        extra["id"] = json!(id);
        extra["kind"] = json!(5);
        extra["version"] = json!(7);
        extra["replaceable"] = json!(replaceable);
        products.push(extra);
    }
    write(&path, &recipe)
}

pub(super) struct Approved {
    review_pin: String,
    file: PathBuf,
    digest: String,
    submission: PathBuf,
}

impl Approved {
    pub(super) fn stale(
        &self,
        policy: &Path,
        install: &Path,
        reading: &[&[u8; 32]],
        signing: &[&[u8; 32]],
    ) -> Result<()> {
        let dest = self.file.with_extension("stale");
        let approval = call(
            "approve-mod",
            &[
                policy,
                install,
                Path::new("2"),
                &self.submission,
                Path::new(&self.review_pin),
                &dest,
            ],
            signing,
            false,
        )?;
        assert_eq!(approval["cause"], "changed mod request");
        assert!(!dest.exists());
        let check = call(
            "check-mod",
            &[
                policy,
                install,
                Path::new("2"),
                &self.file,
                Path::new(&self.digest),
            ],
            reading,
            false,
        )?;
        assert_eq!(check["cause"], "release policy or base mismatch");
        let review = call(
            "review-mod",
            &[policy, install, Path::new("2"), &self.submission],
            reading,
            false,
        )?;
        assert_eq!(review["cause"], "changed mod request");
        Ok(())
    }
}

pub(super) fn workflow(
    dir: &Path,
    policy: &Path,
    install: &Path,
    base_seed: &[u8; 32],
    signing: &[&[u8; 32]],
    reading: &[&[u8; 32]],
) -> Result<Approved> {
    fs::create_dir(dir)?;
    let before = inventory(install)?;
    let group = Path::new("2");
    let kit = dir.join("kit");
    let export = |id: &Path, dest: &Path, ok| {
        call("make-mod-kit", &[policy, install, id, dest], reading, ok)
    };
    export(Path::new("99"), &kit, false)?;
    if !reading.is_empty() {
        assert_eq!(
            export(Path::new("3"), &kit, false)?["cause"],
            "group has no replaceable data"
        );
    }
    export(group, &install.join("kit"), false)?;
    let issued = export(group, &kit, true)?;
    let spec = fs::read(&kit)?;
    let kit_pin = blake3::hash(&spec).to_hex().to_string();
    assert_eq!(issued["kit_blake3_256"], kit_pin);
    let settings: Value = serde_json::from_slice(&spec)?;
    assert_eq!(
        settings["products"],
        json!([{"id":1,"kind":2,"version":1},{"id":10,"kind":5,"version":7}])
    );
    assert_eq!(settings["encrypted"], !reading.is_empty());
    assert!(!settings.to_string().contains("publisher"));
    export(group, &kit, false)?;
    let input = dir.join("cooked");
    let first = dir.join("first");
    fs::create_dir(&input)?;
    let other = dir.join("other");
    let make = |pin: &str, dest: &Path, ok| {
        call("make-mod", &[&kit, Path::new(pin), &input, dest], &[], ok)
    };
    make(&kit_pin, &first, false)?;
    let unexpected = input.join("product-00000002.bin");
    fs::write(&unexpected, b"unapproved")?;
    make(&kit_pin, &first, false)?;
    fs::remove_file(&unexpected)?;
    let file_name = "product-00000001.bin";
    let item = input.join(file_name);
    for unexpected in ["request.json", "PRODUCT-00000001.bin"] {
        let file = input.join(unexpected);
        fs::write(&file, b"unexpected")?;
        make(&kit_pin, &first, false)?;
        fs::remove_file(file)?;
    }
    fs::create_dir(&item)?;
    make(&kit_pin, &first, false)?;
    fs::remove_dir(&item)?;
    fs::write(&item, b"")?;
    make(&kit_pin, &first, false)?;
    fs::write(&item, b"TVKEY001")?;
    make(&kit_pin, &first, false)?;
    fs::File::create(&item)?.set_len((64 << 20) + 1)?;
    make(&kit_pin, &first, false)?;
    assert!(!first.exists());
    let content = b"replacement content padded here!";
    fs::write(&item, content)?;
    let wrong = blake3::hash(b"unrelated").to_hex().to_string();
    make(&wrong, &first, false)?;
    let mut noncanonical = spec.clone();
    noncanonical.push(b' ');
    for bad in [noncanonical, b"{}".to_vec()] {
        fs::write(&kit, &bad)?;
        make(blake3::hash(&bad).to_hex().as_str(), &first, false)?;
        assert!(!first.exists());
    }
    fs::write(&kit, &spec)?;
    make(&kit_pin, &input.join("inside"), false)?;
    make(&kit_pin, &first, true)?;
    let original = inventory(&first)?;
    make(&kit_pin, &first, false)?;
    assert_eq!(inventory(&first)?, original);
    let review = |dir: &Path, ok| call("review-mod", &[policy, install, group, dir], reading, ok);
    let report = review(&first, true)?;
    let request = first.join("request.json");
    let encoded = fs::read(&request)?;
    let review_pin = blake3::hash(&encoded).to_hex().to_string();
    assert_eq!(report["review_blake3_256"], review_pin);
    assert_eq!(report["catalog_blake3_256"], settings["catalog_blake3_256"]);
    assert_eq!(
        report["request"]["products"][0]["blake3_256"],
        blake3::hash(content).to_hex().as_str()
    );
    assert!(!report.to_string().contains("replacement content"));
    let dest = dir.join("approved.tvseal");
    let approve = |dir: &Path, pin: &str, out: &Path, keys: &[&[u8; 32]], ok| {
        call(
            "approve-mod",
            &[policy, install, group, dir, Path::new(pin), out],
            keys,
            ok,
        )
    };
    let payload = first.join(file_name);
    assert_eq!(
        approve(&first, "bad", &dest, &[], false)?["cause"],
        "Expected lowercase BLAKE3-256"
    );
    let mut tagged = *content;
    tagged[..8].copy_from_slice(b"TVKEY001");
    // A creator can bypass make-mod and submit a consistent request directly.
    let reject_marker = |bytes: &[u8; 32], review_visible: bool| -> Result<()> {
        let altered = std::str::from_utf8(&encoded)?.replace(
            blake3::hash(content).to_hex().as_str(),
            blake3::hash(bytes).to_hex().as_str(),
        );
        fs::write(&payload, bytes)?;
        fs::write(&request, &altered)?;
        if review_visible {
            assert_eq!(
                review(&first, false)?["cause"],
                "possible key material in release"
            );
        }
        assert_eq!(
            approve(
                &first,
                blake3::hash(altered.as_bytes()).to_hex().as_str(),
                &dest,
                signing,
                false
            )?["cause"],
            "possible key material in release"
        );
        Ok(())
    };
    reject_marker(&tagged, true)?;
    if let Some(key) = reading.first() {
        reject_marker(key, true)?;
    }
    reject_marker(signing[0], false)?;
    fs::write(&request, &encoded)?;
    fs::write(&payload, b"unreviewed content")?;
    review(&first, false)?;
    approve(&first, &review_pin, &dest, signing, false)?;
    fs::write(&payload, content)?;
    fs::remove_file(&request)?;
    review(&first, false)?;
    approve(&first, &review_pin, &dest, signing, false)?;
    fs::write(&request, b"{}")?;
    review(&first, false)?;
    fs::write(&request, &encoded)?;
    let extra = first.join("extra");
    fs::write(&extra, b"unexpected")?;
    review(&first, false)?;
    fs::remove_file(&extra)?;
    #[cfg(unix)]
    {
        fs::remove_file(&payload)?;
        std::os::unix::fs::symlink(&item, &payload)?;
        review(&first, false)?;
        approve(&first, &review_pin, &dest, signing, false)?;
        fs::remove_file(&payload)?;
        fs::write(&payload, content)?;
        let original_request = dir.join("original request");
        fs::rename(&request, &original_request)?;
        std::os::unix::fs::symlink(&original_request, &request)?;
        review(&first, false)?;
        approve(&first, &review_pin, &dest, signing, false)?;
        fs::remove_file(&request)?;
        fs::rename(original_request, &request)?;
    }
    fs::remove_file(&item)?;
    fs::write(input.join("product-0000000a.bin"), [0; 64])?;
    fs::write(&item, b"new content")?;
    make(&kit_pin, &other, true)?;
    let changed = review(&other, true)?;
    assert_ne!(changed["review_blake3_256"], review_pin);
    let products = &changed["request"]["products"];
    assert_eq!(products[0]["id"], 1);
    assert_eq!(products[1]["id"], 10);
    let many = dir.join("many.tvseal");
    let pin = changed["review_blake3_256"]
        .as_str()
        .context("missing review digest")?;
    let multiple = approve(&other, pin, &many, signing, true)?;
    assert_eq!(multiple["file_bytes"], changed["sealed_bytes"]);
    let hash = multiple["file_blake3_256"]
        .as_str()
        .context("missing digest")?;
    call(
        "check-mod",
        &[policy, install, group, &many, Path::new(hash)],
        reading,
        true,
    )?;
    approve(&other, &review_pin, &dest, signing, false)?;
    approve(&first, &wrong, &dest, signing, false)?;
    approve(&first, &review_pin, &first.join("inside"), signing, false)?;
    approve(&first, &review_pin, &install.join("inside"), signing, false)?;
    let wrong_seed = publish::random_key()?;
    let mut invalid = signing.to_vec();
    invalid[0] = base_seed;
    approve(&first, &review_pin, &dest, &invalid, false)?;
    invalid[0] = &wrong_seed;
    approve(&first, &review_pin, &dest, &invalid, false)?;
    if !reading.is_empty() {
        invalid[0] = signing[0];
        invalid[1] = &wrong_seed;
        approve(&first, &review_pin, &dest, &invalid, false)?;
    }
    assert!(!dest.exists());
    let approved = approve(&first, &review_pin, &dest, signing, true)?;
    assert_eq!(approved["review_blake3_256"], review_pin);
    assert_eq!(approved["catalog_blake3_256"], report["catalog_blake3_256"]);
    assert_eq!(approved["file_bytes"], report["sealed_bytes"]);
    let bytes = fs::read(&dest)?;
    let digest = blake3::hash(&bytes).to_hex().to_string();
    assert_eq!(approved["file_blake3_256"], digest);
    let check = |pin: &str, ok| {
        call(
            "check-mod",
            &[policy, install, group, &dest, Path::new(pin)],
            reading,
            ok,
        )
    };
    check(&wrong, false)?;
    if !reading.is_empty() {
        for bad in [&[][..], &[&*wrong_seed][..]] {
            call(
                "make-mod-kit",
                &[policy, install, group, &dir.join("missing key")],
                bad,
                false,
            )?;
            call("review-mod", &[policy, install, group, &first], bad, false)?;
            call(
                "check-mod",
                &[policy, install, group, &dest, Path::new(&digest)],
                bad,
                false,
            )?;
        }
    }
    let inside = call(
        "check-mod",
        &[
            policy,
            install,
            group,
            &install.join("catalog.tvset"),
            Path::new(&digest),
        ],
        reading,
        false,
    )?;
    assert_eq!(
        inside["cause"],
        "Store, cache and descriptions must be disjoint"
    );
    let mut verified = check(&digest, true)?;
    verified["review_blake3_256"] = json!(review_pin);
    assert_eq!(verified, approved);
    approve(&first, &review_pin, &dest, signing, false)?;
    assert_eq!(fs::read(&dest)?, bytes);
    let mut corrupt = bytes.clone();
    *corrupt.last_mut().context("empty mod")? ^= 1;
    fs::write(&dest, &corrupt)?;
    check(blake3::hash(&corrupt).to_hex().as_str(), false)?;
    fs::write(&dest, bytes)?;
    check(&digest, true)?;
    assert_eq!(inventory(install)?, before);
    assert_eq!(inventory(&first)?, original);
    Ok(Approved {
        file: dest,
        digest,
        submission: first,
        review_pin,
    })
}
