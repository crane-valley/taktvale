use super::{Temp, call, create_player, inventory, list, write};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path};
use taktvale_pack::release::publish;

const PLAYER: &str = if cfg!(windows) {
    "player.exe"
} else {
    "player"
};

pub(super) fn named_symbol(
    bytes: &[u8],
    elf: &[u8],
    pe: &[u8],
) -> Result<(usize, u64, Option<u64>)> {
    let mut base = 0;
    let mut found = None;
    let mut functions = Vec::new();
    let hex =
        |value: &[u8]| -> Result<u64> { Ok(u64::from_str_radix(std::str::from_utf8(value)?, 16)?) };
    for (i, line) in bytes.split(|b| *b == b'\n').enumerate() {
        if let Some(data) = line
            .trim_ascii()
            .strip_prefix(b"Preferred load address is ")
        {
            base = hex(data)?;
        }
        let fields: Vec<_> = line
            .split(u8::is_ascii_whitespace)
            .filter(|s| !s.is_empty())
            .collect();
        if fields.len() < 5 {
            continue;
        }
        let (name, value) = if cfg!(windows) {
            if fields[3] != b"f" {
                continue;
            }
            (fields[1], fields[2])
        } else {
            if fields[3] != b"1" || !line.get(65..).is_some_and(|s| s.starts_with(fields[4])) {
                continue;
            }
            (fields[4], fields[0])
        };
        if cfg!(windows) {
            let start = hex(value)?
                .checked_sub(base)
                .context("invalid PE address")?;
            functions.push(start);
            // The pinned PE names end with the encoded crate and its path
            // after the crate disambiguator. ELF names are demangled.
            if name.starts_with(b"_R") && name.ends_with(pe) {
                ensure!(found.is_none(), "ambiguous PE symbol");
                found = Some((i + 1, start, None));
            }
        } else if name == elf {
            ensure!(found.is_none(), "ambiguous ELF symbol");
            let start = hex(value)?;
            let end = start
                .checked_add(hex(fields[2])?)
                .context("invalid ELF size")?;
            found = Some((i + 1, start, Some(end)));
        }
    }
    let (line, start, end) = found.context("missing expected code symbol")?;
    // PE rows have no size. Public and static functions can be in separate
    // lists, so the next higher address need not be on the following line.
    let end = end.or_else(|| functions.into_iter().filter(|&n| n > start).min());
    Ok((line, start, end))
}

fn probe(bytes: &[u8]) -> Result<(usize, u64)> {
    let (line, start, _) = named_symbol(
        bytes,
        b"fixture::archive_probe",
        b"_7fixture13archive_probe",
    )?;
    Ok((line, start))
}

#[test]
fn archive_stays_private_and_identifies_only_the_expected_image() -> Result<()> {
    let temp = Temp::new("link maps")?;
    let root = &temp.0;
    let store = root.join("objects");
    fs::create_dir(&store)?;
    let manifest = root.join("game/Cargo.toml");
    create_player(root, &manifest)?;
    fs::write(
        root.join("game/src/main.rs"),
        r#"#[inline(never)]
fn archive_probe() -> i32 { std::hint::black_box(7) }
fn main() { assert_eq!(archive_probe(), 7); }"#,
    )?;
    let notices = root.join("credits");
    fs::write(&notices, "Synthetic fixture")?;
    let profile = root.join("profile");
    let plan = root.join("plan");
    let archive = root.join("private symbols");
    let first = root.join("first");
    let seed = publish::random_key()?;
    let publisher = blake3::Hash::from_bytes(publish::public_key(&seed)?);
    let policy = |revision| {
        write(
            &profile,
            &json!({"version":1,"game":9,"target":3,"revision":revision,"protection":"signed","publisher":publisher.to_hex().as_str()}),
        )
    };
    policy(1)?;
    let mut recipe = json!({"version":1,"game":9,"store":store,"manifest":manifest,
        "bin":"fixture","features":["shipping"],"notices":notices,"groups":[list(root,1,b"sample")?]});
    #[cfg(windows)]
    {
        let tool = super::signing::tool(root)?;
        let settings = root.join("test signer");
        write(
            &settings,
            &json!({"version":1,"tool":tool,
            "certificate_thumbprint":"a".repeat(40),"timestamp_url":"https://time.invalid/test"}),
        )?;
        recipe["code_signing"] = json!(settings);
    }
    let publish = "package-release";
    for bad in [
        Value::Null,
        json!(false),
        json!("relative"),
        json!(store.join("bad")),
        json!(first),
    ] {
        recipe["symbol_archive"] = bad;
        write(&plan, &recipe)?;
        call(publish, &[&profile, &plan, &first], &[&*seed], false)?;
        assert!(!first.exists() && !store.join("bad").exists());
    }
    recipe["symbol_archive"] = json!(archive);
    write(&plan, &recipe)?;
    let wrong = publish::random_key()?;
    call(publish, &[&profile, &plan, &first], &[&*wrong], false)?;
    assert!(!first.exists() && !archive.exists());
    let report = call(publish, &[&profile, &plan, &first], &[&*seed], true)?;
    let install = first.join("Taktvale");
    let image = install.join(PLAYER);
    #[cfg(windows)]
    assert_eq!(report["code_signature"]["reused"], false);
    let private = inventory(&archive)?;
    assert_eq!(
        private.keys().map(String::as_str).collect::<Vec<_>>(),
        ["player.map", "record.json"]
    );
    let contents = inventory(&install)?;
    assert_eq!(contents.len(), 4);
    assert!(!contents.contains_key("player.map") && !contents.contains_key("record.json"));
    let record = archive.join("record.json");
    let original = fs::read(&record)?;
    let expected = blake3::hash(&original).to_hex().to_string();
    let digest = Path::new(&expected);
    let args: [&Path; 3] = [&image, &archive, digest];
    let receipt = call("check-symbols", &args, &[], true)?;
    assert_eq!(receipt, report["symbols"]);
    let parsed: Value = serde_json::from_slice(&original)?;
    assert_eq!(
        parsed["player_blake3_256"],
        contents[PLAYER].to_hex().as_str()
    );
    let map = archive.join("player.map");
    let bytes = fs::read(&map)?;
    let (line, start) = probe(&bytes)?;
    let rva = format!("{start:x}");
    let lookup = call(
        "locate-symbol",
        &[&image, &archive, digest, Path::new(&rva)],
        &[],
        true,
    )?;
    assert_eq!(lookup["match"]["line"], line);
    assert_eq!(lookup["match"]["displacement"], 0);
    assert!(!lookup.to_string().contains("archive_probe"));
    assert!(!report.to_string().contains("private symbols"));
    for bad in ["invalid", "0", "ffffffffffffffff"] {
        call(
            "locate-symbol",
            &[&image, &archive, digest, Path::new(bad)],
            &[],
            false,
        )?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&archive)?.permissions().mode() & 0o777, 0o700);
        for file in [&map, &record] {
            assert_eq!(fs::metadata(file)?.permissions().mode() & 0o777, 0o600);
        }
    }
    let other = root.join("other");
    let mut changed = fs::read(&image)?;
    changed.push(0);
    fs::write(&other, changed)?;
    call("check-symbols", &[&other, &archive, digest], &[], false)?;
    let reject_lookup = |player: &Path| -> Result<()> {
        let reply = call(
            "locate-symbol",
            &[player, &archive, digest, Path::new(&rva)],
            &[],
            false,
        )?;
        assert_eq!(reply["cause"], "symbol archive or player mismatch");
        assert!(reply.get("match").is_none());
        Ok(())
    };
    reject_lookup(&other)?;
    let mut renamed = bytes.clone();
    let row = renamed.split_mut(|b| *b == b'\n').nth(line - 1).unwrap();
    let name = memchr::memmem::find(row, b"archive_probe").unwrap();
    row[name] = b'x';
    fs::write(&map, renamed)?;
    reject_lookup(&image)?;
    fs::write(&map, &bytes)?;
    #[cfg(windows)]
    for (marker, cause) in [
        ("Timestamp is ", "unexpected map timestamp"),
        ("entry point at ", "unexpected map entry"),
    ] {
        let mut bad = bytes.clone();
        let i = bad
            .windows(marker.len())
            .position(|s| s == marker.as_bytes())
            .unwrap()
            + marker.len();
        let field = bad[i..].iter_mut().find(|v| v.is_ascii_hexdigit()).unwrap();
        *field = if *field == b'1' { b'2' } else { b'1' };
        fs::write(&map, bad)?;
        assert_eq!(call("check-symbols", &args, &[], false)?["cause"], cause);
    }
    let mut bad = bytes.clone();
    #[cfg(unix)]
    let (field, reason) = {
        let section = bad
            .split_mut(|b| *b == b'\n')
            .find(|row| row.get(49..) == Some(b".text".as_slice()))
            .unwrap();
        (&mut section[41], "unexpected map section")
    };
    #[cfg(windows)]
    let (field, reason) = {
        let symbol = bad.split_mut(|b| *b == b'\n').nth(line - 1).unwrap();
        let offset = symbol.len() - symbol.trim_ascii_start().len();
        (&mut symbol[offset + 12], "unexpected map position")
    };
    *field = if *field == b'1' { b'2' } else { b'1' };
    fs::write(&map, bad)?;
    assert_eq!(call("check-symbols", &args, &[], false)?["cause"], reason);
    fs::write(&map, b"missing")?;
    call("check-symbols", &args, &[], false)?;
    fs::write(&map, &bytes)?;
    fs::write(&record, b"{}")?;
    call("check-symbols", &args, &[], false)?;
    fs::write(&record, original)?;
    let extra = archive.join("extra");
    fs::write(&extra, b"unexpected")?;
    call("check-symbols", &args, &[], false)?;
    fs::remove_file(extra)?;
    policy(2)?;
    let second = root.join("second");
    call(publish, &[&profile, &plan, &second], &[&*seed], false)?;
    assert!(!second.exists());
    assert_eq!(private, inventory(&archive)?);
    recipe["symbol_archive"] = json!(root.join("private revision"));
    write(&plan, &recipe)?;
    let updated = call(
        publish,
        &[
            &profile,
            &plan,
            Path::new("--previous"),
            Path::new("1"),
            &install,
            &second,
        ],
        &[&*seed],
        true,
    )?;
    assert_eq!(updated["update"]["files"], json!(["catalog.tvset"]));
    #[cfg(windows)]
    assert_eq!(updated["code_signature"]["reused"], true);
    let revised = root.join("private revision");
    let again = call(
        "locate-symbol",
        &[
            &second.join("Taktvale").join(PLAYER),
            &revised,
            Path::new(updated["symbols"]["record_blake3_256"].as_str().unwrap()),
            Path::new(&rva),
        ],
        &[],
        true,
    )?;
    assert_eq!(again["match"]["symbol_rva"], rva);
    let (next_line, next_start) = probe(&fs::read(revised.join("player.map"))?)?;
    assert_eq!(again["match"]["line"], next_line);
    assert_eq!(next_start, start);
    ensure!(inventory(&second.join("update"))?.len() == 1);
    assert_eq!(inventory(&install)?, contents);
    assert_eq!(inventory(&archive)?, private);
    Ok(())
}
