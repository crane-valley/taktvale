//! Release commands keep secrets out of arguments, environment variables,
//! profile documents and machine-readable results.
mod package;
mod player;

use crate::{
    pack::{path, pin},
    parse_object, read_bounded, store,
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, IsTerminal, Read},
    path::Path,
};
use taktvale_pack::{
    Hash,
    release::{
        Policy, Protection, Release,
        publish::{Publisher, public_key},
    },
};
use zeroize::Zeroizing;

const LIMIT: usize = 256 << 20;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    version: u32,
    game: u64,
    target: u32,
    revision: u64,
    protection: String,
    publisher: String,
    mod_publisher: Option<String>,
}

fn public(value: &str) -> Result<[u8; 32]> {
    ensure!(
        value.len() == 64 && value.bytes().all(crate::hex),
        "expected 32-byte public key in lowercase hex"
    );
    Ok(*Hash::from_hex(value)?.as_bytes())
}

fn policy(file: &OsStr) -> Result<Policy> {
    let profile: Profile = parse_object(&read_bounded(&path(Path::new(file))?, 4096)?)
        .map_err(|_| anyhow::anyhow!("invalid release profile"))?;
    ensure!(profile.version == 1, "unsupported release profile");
    let policy = Policy {
        game: profile.game,
        target: profile.target,
        revision: profile.revision,
        protection: match profile.protection.as_str() {
            "signed" => Protection::Signed,
            "encrypted" => Protection::Encrypted,
            _ => anyhow::bail!("unsupported protection mode"),
        },
        publisher: public(&profile.publisher)?,
        mod_publisher: profile.mod_publisher.as_deref().map(public).transpose()?,
    };
    policy.validate()?;
    Ok(policy)
}

struct Keys {
    signing: Zeroizing<[u8; 32]>,
    content: Option<Zeroizing<[u8; 32]>>,
}

fn keys(sign: bool, encrypt: bool) -> Result<Keys> {
    let mut signing = Zeroizing::new([0; 32]);
    let mut content = encrypt.then(|| Zeroizing::new([0; 32]));
    if sign || encrypt {
        let mut input = io::stdin().lock();
        ensure!(
            !input.is_terminal(),
            "provide binary keys through a private pipe"
        );
        if sign {
            input
                .read_exact(&mut *signing)
                .context("expected signing seed")?;
        }
        if let Some(bytes) = &mut content {
            input
                .read_exact(&mut **bytes)
                .context("expected content key")?;
        }
        match input.read_exact(&mut *Zeroizing::new([0; 1])) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => (),
            Err(e) => return Err(e.into()),
            Ok(()) => anyhow::bail!("unexpected key input length"),
        }
    }
    Ok(Keys { signing, content })
}

fn text(value: &OsStr) -> Result<&str> {
    value.to_str().context("expected UTF-8 argument")
}

fn open(file: &OsStr) -> Result<File> {
    store::regular(&path(Path::new(file))?)
}

#[derive(Clone, Copy)]
enum Parent<'a> {
    Pack(&'a OsStr),
    Group(&'a OsStr, u32),
}

fn seal(
    profile: &OsStr,
    input: &OsStr,
    digest: &OsStr,
    base: Option<Parent<'_>>,
    output: &OsStr,
) -> Result<Value> {
    let policy = policy(profile)?;
    let index = pin(text(digest)?)?;
    let plain = open(input)?;
    let keys = keys(true, policy.protection == Protection::Encrypted)?;
    let publisher = Publisher {
        policy,
        seed: &keys.signing,
        content_key: keys.content.as_deref(),
    };
    let dest = path(Path::new(output))?;
    let directory = dest.parent().context("output directory")?;
    store::new_destination(directory, &dest)?;
    ensure!(
        base.is_none() || policy.mod_publisher.is_some(),
        "mods disabled"
    );
    let mut parent = base
        .map(|base| match base {
            Parent::Pack(file) => Release::open(open(file)?, policy, publisher.content_key),
            Parent::Group(root, id) => {
                package::group(policy, Path::new(root), id, publisher.content_key, &dest)
            }
        })
        .transpose()?;
    if let Some(parent) = &mut parent {
        parent.verify()?;
    }
    store::publish_new(directory, &dest, |file| {
        if let Some(parent) = &mut parent {
            publisher.seal_mod(plain, index, parent.mod_parent(), &mut *file)?;
            parent.mount_mod(file.try_clone()?, publisher.content_key, LIMIT as u64)?;
            parent.unmount_mod();
        } else {
            publisher.seal(plain, index, &mut *file)?;
        }
        Ok((
            index,
            json!({
                "ok":true,"index_blake3_256":index.to_hex().as_str(),
                "file_bytes":file.metadata()?.len(),"revision":policy.revision,
                "mod":base.is_some(),"encrypted":keys.content.is_some(),"full_verified":true
            }),
        ))
    })
}

enum Request {
    Full,
    Batch(usize, Vec<u32>),
    Window(usize, u32, u64, usize),
}

fn budget(value: &OsStr) -> Result<usize> {
    let n = text(value)?.parse()?;
    ensure!(n <= LIMIT, "read budget exceeds 256 MiB");
    Ok(n)
}

fn inspect(
    profile: &OsStr,
    file: &OsStr,
    overlay: Option<&OsStr>,
    request: Request,
) -> Result<Value> {
    let policy = policy(profile)?;
    let keys = keys(false, policy.protection == Protection::Encrypted)?;
    let mut release = Release::open(open(file)?, policy, keys.content.as_deref())?;
    if let Some(layer) = overlay {
        release.mount_mod(open(layer)?, keys.content.as_deref(), LIMIT as u64)?;
    }
    let mut out = json!({
        "ok":true,"game":policy.game,"target":policy.target,"revision":policy.revision,
        "index_blake3_256":release.base_pin().to_hex().as_str(),
        "mod_index_blake3_256":release.mod_pin().map(|pin|pin.to_hex().to_string()),
        "mod":overlay.is_some(),"encrypted":keys.content.is_some(),"full_verified":matches!(request, Request::Full)
    });
    match request {
        Request::Full => {
            release.verify()?;
            out["products"] = json!(release.products().len());
        }
        Request::Window(limit, id, offset, len) => {
            let span = release.window(id, offset, len, limit)?;
            out["id"] = json!(id);
            out["offset"] = json!(offset);
            out["length"] = json!(len);
            out["read_bytes"] = json!(span.read_bytes());
            out["blake3_256"] = json!(blake3::hash(span.bytes()).to_hex().as_str());
        }
        Request::Batch(limit, ids) => {
            let batch = release.load(&ids, limit)?;
            out["batch_bytes"] = json!(batch.plan().bytes());
            out["batch_reads"] = json!(batch.plan().reads());
            out["products"] = json!(batch.iter().map(|(p, _)|json!({
            "id":p.id, "kind":p.kind, "version":p.version, "bytes":p.bytes, "blake3_256":p.digest.to_hex().as_str()
        })).collect::<Vec<_>>());
        }
    }
    Ok(out)
}

pub fn command(args: &[OsString]) -> Result<Option<Value>> {
    Ok(Some(match args {
        [op] if op == "release-help" => json!({
            "ok": true,
            "profile": {"version":1, "game":"u64", "target":"u32", "revision":"u64",
                "protection":["signed","encrypted"], "publisher":"Ed25519 public key, lowercase hex",
                "mod_publisher":"optional separate Ed25519 public key, lowercase hex"},
            "package_plan": {
                "version":1, "game":"u64", "store":"object store", "manifest":"Cargo.toml",
                "bin":"Cargo binary name", "notices":"approved UTF-8 file",
                "groups":[{"id":"nonzero u32", "list":"build-pack input list"}]
            },
            "commands":[
                "release-public",
                "seal-pack PROFILE SOURCE INDEX_DIGEST NEW_FILE",
                "seal-mod PROFILE SOURCE INDEX_DIGEST PROTECTED_BASE NEW_FILE",
                "seal-group-mod PROFILE SOURCE INDEX_DIGEST INSTALL GROUP NEW_FILE",
                "check-release PROFILE FILE [--mod FILE]",
                "load-release PROFILE FILE BUDGET [--mod FILE] ID...",
                "window-release PROFILE FILE BUDGET [--mod FILE] ID OFFSET LENGTH",
                "build-player MANIFEST BIN NEW_FILE",
                "check-player FILE",
                "package-release PROFILE PLAN [--previous REVISION INSTALL] NEW_DIRECTORY",
                "check-package PROFILE INSTALL",
                "apply-update PROFILE REVISION INSTALL UPDATE NEW_DIRECTORY"
            ],
            "stdin":"Private binary pipe. First the 32-byte signing seed for release-public, sealing and package-release only. For encrypted packs or installations supply the 32-byte content key after any required seed. check-package and apply-update never take a signing seed. Close the pipe.",
            "paths":"Use absolute local paths and new destination files or directories."
        }),
        [op] if op == "release-public" => {
            let key = public_key(&keys(true, false)?.signing)?;
            json!({"ok":true,"publisher":Hash::from_bytes(key).to_hex().as_str()})
        }
        [op, profile, source, digest, output] if op == "seal-pack" => {
            seal(profile, source, digest, None, output)?
        }
        [op, profile, source, digest, base, output] if op == "seal-mod" => {
            seal(profile, source, digest, Some(Parent::Pack(base)), output)?
        }
        [op, profile, source, digest, install, id, output] if op == "seal-group-mod" => {
            let group = Parent::Group(install, text(id)?.parse()?);
            seal(profile, source, digest, Some(group), output)?
        }
        [op, profile, file] if op == "check-release" => {
            inspect(profile, file, None, Request::Full)?
        }
        [op, profile, file, flag, layer] if op == "check-release" && flag == "--mod" => {
            inspect(profile, file, Some(layer), Request::Full)?
        }
        [op, profile, file, limit, args @ ..] if op == "load-release" || op == "window-release" => {
            let (overlay, ids) = match args {
                [flag, layer, rest @ ..] if flag == "--mod" => (Some(layer.as_os_str()), rest),
                _ => (None, args),
            };
            let limit = budget(limit)?;
            let request = if op == "load-release" {
                ensure!(
                    (1..=taktvale_pack::MAX_PRODUCTS).contains(&ids.len()),
                    "expected product IDs"
                );
                let ids = ids
                    .iter()
                    .map(|arg| Ok(text(arg)?.parse::<u32>()?))
                    .collect::<Result<Vec<_>>>()?;
                Request::Batch(limit, ids)
            } else {
                let [id, offset, len] = ids else {
                    anyhow::bail!("expected ID OFFSET LENGTH")
                };
                Request::Window(
                    limit,
                    text(id)?.parse()?,
                    text(offset)?.parse()?,
                    text(len)?.parse()?,
                )
            };
            inspect(profile, file, overlay, request)?
        }
        [op, profile, plan, rest @ ..] if op == "package-release" => {
            package::command(profile, plan, rest)?
        }
        [op, profile, root] if op == "check-package" => package::check(profile, root)?,
        [op, profile, revision, root, update, output] if op == "apply-update" => {
            package::apply(profile, revision, root, update, output)?
        }
        [op, manifest, bin, output] if op == "build-player" => {
            player::build(Path::new(manifest), text(bin)?, Path::new(output))?
        }
        [op, file] if op == "check-player" => player::check(Path::new(file))?,
        _ => return Ok(None),
    }))
}
