//! Release commands keep secrets out of arguments, environment variables,
//! profile documents and machine-readable results.
mod keyset;
mod package;
mod player;
mod signing;
mod symbols;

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
    wrapping: Option<Zeroizing<[u8; 32]>>,
}

fn keys(sign: bool, encrypt: bool) -> Result<Keys> {
    let mut signing = Zeroizing::new([0; 32]);
    let mut content = encrypt.then(|| Zeroizing::new([0; 32]));
    if sign || encrypt {
        let mut fields: Vec<&mut [u8]> = Vec::with_capacity(2);
        if sign {
            fields.push(&mut *signing);
        }
        if let Some(bytes) = &mut content {
            fields.push(&mut **bytes);
        }
        taktvale_pack::release::read_key_pipe(&mut fields).context("invalid key input")?;
    }
    Ok(Keys {
        signing,
        content,
        wrapping: None,
    })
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
            out["stored_bytes"] = json!(span.stored_bytes());
            out["blake3_256"] = json!(blake3::hash(span.bytes()).to_hex().as_str());
        }
        Request::Batch(limit, ids) => {
            let batch = release.load(&ids, limit)?;
            out["batch_bytes"] = json!(batch.plan().bytes());
            out["stored_bytes"] = json!(batch.plan().stored_bytes());
            out["batch_reads"] = json!(batch.plan().reads());
            out["products"] = json!(batch.iter().map(|(p, _)|json!({
            "id":p.id, "kind":p.kind, "version":p.version, "bytes":p.bytes, "blake3_256":p.digest.to_hex().as_str()
        })).collect::<Vec<_>>());
        }
    }
    Ok(out)
}

fn install_limit(rest: &[OsString]) -> Result<u64> {
    match rest {
        [] => Ok(u64::MAX),
        [flag, n] if flag == "--max-install-bytes" => Ok(text(n)?.parse::<u64>()?),
        _ => anyhow::bail!("expected --max-install-bytes N"),
    }
}

fn package_command(access: &keyset::Access, args: &[OsString]) -> Result<Value> {
    match args {
        [op, ..] if op == "prepare-addon-depot" || op == "check-addon-depot" => {
            package::depots::optional::command(access, args)
        }
        [op, ..] if op == "check-addon-delivery" => {
            package::depots::delivery::addon::command(access, args)
        }
        [op, ..] if op == "package-addon" || op == "check-addon" || op == "apply-addon-update" => {
            package::addons::command(access, args)
        }
        [op, profile, plan, rest @ ..] if op == "package-release" => {
            package::command(access, profile, plan, rest)
        }
        [op, profile, root] if op == "check-package" || op == "audit-package" => {
            package::check(access, profile, root, op == "audit-package")
        }
        [op, profile, plan, root, mode] if op == "prepare-depots" || op == "check-depots" => {
            package::depots::command(access, profile, plan, root, mode, op == "prepare-depots")
        }
        [op, first, layout, old, second, plan, new, record] if op == "check-delivery" => {
            package::depots::delivery::command(
                access,
                [first, layout, old],
                [second, plan, new],
                record,
            )
        }
        [op, profile, root, sep, args @ ..] if op == "launch-package" && sep == "--" => {
            package::launch(access, profile, root, args)
        }
        [op, profile, revision, root, update, output, rest @ ..] if op == "apply-update" => {
            let limit = install_limit(rest)?;
            package::apply(access, profile, revision, root, update, output, limit)
        }
        _ => {
            anyhow::bail!(
                "expected package-release, check-package, audit-package, prepare-depots, check-depots, check-delivery, apply-update, launch-package, package-addon, check-addon, apply-addon-update, prepare-addon-depot, check-addon-depot or check-addon-delivery"
            )
        }
    }
}

pub fn command(args: &[OsString]) -> Result<Option<Value>> {
    Ok(Some(match args {
        [op] if op == "release-help" => json!({
            "ok": true,
            "profile": {"version":1, "game":"u64", "target":"u32", "revision":"u64",
                "protection":["signed","encrypted"], "publisher":"Ed25519 public key, lowercase hex",
                "mod_publisher":"optional separate Ed25519 public key, lowercase hex"},
            "presets":package::settings::presets(),
            "package_plan": {
                "version":1, "game":"u64", "store":"object store", "manifest":"Cargo.toml",
                "bin":"Cargo binary name", "notices":"approved UTF-8 file",
                "features":"optional list of additional Cargo features for this player",
                "preset":"optional name from presets, must agree with the trusted profile and explicit settings",
                "omit_caller_locations":"optional boolean for the pinned compiler, defaults to the preset value or false in manual mode",
                "symbol_archive":"optional absolute path to a new, separate private directory for a linker map and record",
                "compression":"optional none or paged, defaults to the preset value or none in manual mode",
                "code_signing":"optional absolute path to a trusted PE signing configuration",
                "groups":[{"id":"nonzero u32", "list":"build-pack input list"}]
            },
            "planned_groups":"The groups field also accepts an absolute plan-groups directory. plan-groups needs no key input.",
            "commands":[
                "new-keyset GAME TARGET FIRST_REVISION NEW_DIRECTORY",
                "rotate-keyset AUTHORITY FIRST_REVISION NEW_DIRECTORY",
                "retire-keyset AUTHORITY NEW_FILE",
                "with-keyset AUTHORITY ENVELOPE PACKAGE_COMMAND ...",
                "launch-package PROFILE INSTALL -- PLAYER_ARGS...",
                "release-public",
                "seal-pack PROFILE SOURCE INDEX_DIGEST NEW_FILE",
                "seal-mod PROFILE SOURCE INDEX_DIGEST PROTECTED_BASE NEW_FILE",
                "seal-group-mod PROFILE SOURCE INDEX_DIGEST INSTALL GROUP NEW_FILE",
                "make-mod-kit PROFILE INSTALL GROUP NEW_FILE",
                "make-mod KIT KIT_DIGEST INPUT_DIRECTORY NEW_DIRECTORY",
                "review-mod PROFILE INSTALL GROUP SUBMISSION",
                "approve-mod PROFILE INSTALL GROUP SUBMISSION REVIEW_DIGEST NEW_FILE",
                "check-mod PROFILE INSTALL GROUP FILE FILE_DIGEST",
                "check-release PROFILE FILE [--mod FILE]",
                "load-release PROFILE FILE BUDGET [--mod FILE] ID...",
                "window-release PROFILE FILE BUDGET [--mod FILE] ID OFFSET LENGTH",
                "build-player MANIFEST BIN [--omit-caller-locations] NEW_FILE",
                "check-player FILE",
                "check-symbols PLAYER ARCHIVE RECORD_DIGEST",
                "locate-symbol PLAYER ARCHIVE RECORD_DIGEST RVA_HEX",
                "check-code-signature SETTINGS FILE",
                "plan-groups PROFILE LIST RULES [--previous DIRECTORY] NEW_DIRECTORY",
                "release-settings PROFILE PLAN",
                "package-release PROFILE PLAN [--previous REVISION INSTALL] NEW_DIRECTORY",
                "package-addon BASE_PROFILE BASE_INSTALL PROFILE PLAN [--previous REVISION INSTALL] NEW_DIRECTORY",
                "check-addon BASE_PROFILE BASE_INSTALL PROFILE KIND ID INSTALL",
                "apply-addon-update BASE_PROFILE BASE_INSTALL PROFILE KIND ID REVISION INSTALL UPDATE NEW_DIRECTORY [--max-install-bytes N]",
                "check-package PROFILE INSTALL",
                "audit-package PROFILE INSTALL",
                "prepare-depots PROFILE PLAN RELEASE preview|candidate",
                "check-depots PROFILE PLAN RELEASE preview|candidate",
                "prepare-addon-depot BASE_PROFILE LAYOUT BASE_RELEASE PROFILE KIND ID RELEASE preview|candidate",
                "check-addon-depot BASE_PROFILE LAYOUT BASE_RELEASE PROFILE KIND ID RELEASE preview|candidate",
                "check-addon-delivery BASE_PROFILE LAYOUT BASE_RELEASE KIND ID OLD_PROFILE OLD_RELEASE NEW_PROFILE NEW_RELEASE RECORD",
                "check-delivery OLD_PROFILE OLD_PLAN OLD_RELEASE NEW_PROFILE NEW_PLAN NEW_RELEASE RECORD",
                "apply-update PROFILE REVISION INSTALL UPDATE NEW_DIRECTORY [--max-install-bytes N]"
            ],
            "keysets":"Supply two distinct 32-byte vault keys for new-keyset and rotate-keyset, publishing then runtime. with-keyset takes just the publishing wrapping key and publisher.tvkey for package-release and package-addon, or the runtime wrapping key and runtime.tvkey for check-package, audit-package, prepare-depots, check-depots, check-delivery, apply-update, launch-package, check-addon, apply-addon-update, prepare-addon-depot, check-addon-depot or check-addon-delivery. Pin the current authority separately.",
            "addons":"Use expansion or language and a nonzero decimal ID without a sign or leading zeros. Supply only add-on keys. package-addon uses the same order as package-release. check-addon, apply-addon-update, check-addon-delivery and both add-on depot commands use runtime access. Base metadata is checked without the base content key.",
            "stdin":"Private binary pipe. First the 32-byte signing seed for release-public, sealing, approve-mod, package-release and package-addon. For encrypted packs or installations supply the 32-byte content key after any required seed. check-package, audit-package, prepare-depots, check-depots, check-delivery, apply-update, check-addon, apply-addon-update, prepare-addon-depot, check-addon-depot, check-addon-delivery and launch-package never take a signing seed. launch-package requires encryption, no mod authority and just the content key. Use only the separate mod seed for approve-mod. make-mod needs no keys. make-mod-kit, review-mod and check-mod need only the content key for encrypted installations. Close the pipe. See keysets for managed commands.",
            "paths":"Use absolute local paths and new destination files or directories."
        }),
        [op, profile, list, rules, rest @ ..] if op == "plan-groups" => {
            let (prior, dest) = match rest {
                [output] => (None, output),
                [flag, dir, output] if flag == "--previous" => (Some(dir.as_os_str()), output),
                _ => anyhow::bail!("expected [--previous DIRECTORY] NEW_DIRECTORY"),
            };
            package::grouping::command(policy(profile)?, list, rules, prior, dest)?
        }
        [op, ..]
            if op == "make-mod-kit"
                || op == "make-mod"
                || op == "review-mod"
                || op == "approve-mod"
                || op == "check-mod" =>
        {
            package::mods::command(args)?
        }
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
        [op, game, target, first, output] if op == "new-keyset" => {
            keyset::create(game, target, first, output)?
        }
        [op, authority, first, output] if op == "rotate-keyset" => {
            keyset::rotate(authority, first, output)?
        }
        [op, authority, output] if op == "retire-keyset" => keyset::retire(authority, output)?,
        [op, profile, plan] if op == "release-settings" => package::preview(profile, plan)?,
        [op, authority, envelope, rest @ ..] if op == "with-keyset" => {
            package_command(&keyset::Access::managed(authority, envelope)?, rest)?
        }
        [op, ..]
            if op == "package-release"
                || op == "package-addon"
                || op == "check-addon"
                || op == "apply-addon-update"
                || op == "check-package"
                || op == "audit-package"
                || op == "prepare-depots"
                || op == "prepare-addon-depot"
                || op == "check-addon-depot"
                || op == "check-addon-delivery"
                || op == "check-depots"
                || op == "check-delivery"
                || op == "apply-update"
                || op == "launch-package" =>
        {
            package_command(&keyset::Access::raw(), args)?
        }
        [op, manifest, bin, output] if op == "build-player" => {
            ensure!(
                !output.as_encoded_bytes().starts_with(b"--"),
                "expected an output path after build-player options"
            );
            player::build(Path::new(manifest), text(bin)?, Path::new(output), false)?
        }
        [op, manifest, bin, flag, output]
            if op == "build-player" && flag == "--omit-caller-locations" =>
        {
            player::build(Path::new(manifest), text(bin)?, Path::new(output), true)?
        }
        [op, file] if op == "check-player" => player::check(Path::new(file))?,
        [op, file, archive, digest] if op == "check-symbols" => {
            symbols::check(Path::new(file), Path::new(archive), text(digest)?, None)?
        }
        [op, file, archive, digest, rva] if op == "locate-symbol" => symbols::check(
            Path::new(file),
            Path::new(archive),
            text(digest)?,
            Some(text(rva)?),
        )?,
        [op, settings, file] if op == "check-code-signature" => {
            signing::check(Path::new(settings), Path::new(file))?
        }
        _ => return Ok(None),
    }))
}
