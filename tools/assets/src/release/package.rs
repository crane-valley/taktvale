//! Assemble a new player installation and optionally a changed-files-only update.
pub(super) mod addons;
mod audit;
pub(super) mod depots;
pub(super) mod grouping;
mod install;
pub(super) mod mods;
pub(super) mod settings;

use super::{
    keyset::{Access, Role},
    path, player, signing, symbols, text,
};
use crate::{Store, pack, parse_object, read_bounded, store};
use anyhow::{Context, Result, ensure};
use install::{INDEX, Install, NOTICES, PLAYER};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs::{self, File},
    path::{Path, PathBuf},
};
use taktvale_pack::{
    Hash, hash,
    release::{Group, MAX_GROUPS, Policy, Protection, publish::Publisher},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    version: u32,
    game: u64,
    store: PathBuf,
    manifest: PathBuf,
    bin: String,
    #[serde(default)]
    features: Vec<String>,
    #[serde(default, deserialize_with = "signing::requested")]
    code_signing: Option<PathBuf>,
    #[serde(default, deserialize_with = "settings::tag")]
    preset: Option<settings::Preset>,
    #[serde(default, deserialize_with = "settings::tag")]
    compression: Option<Compression>,
    #[serde(default, deserialize_with = "settings::flag")]
    omit_caller_locations: Option<bool>,
    #[serde(default, deserialize_with = "signing::requested")]
    symbol_archive: Option<PathBuf>,
    notices: PathBuf,
    groups: Sections,
}

#[derive(Clone, Copy, Default, Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Compression {
    #[default]
    None,
    Paged,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Sections {
    Manual(Vec<Named>),
    Planned(PathBuf),
}

#[derive(Deserialize)]
struct Named(#[serde(deserialize_with = "crate::object")] Section);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Section {
    id: u32,
    list: PathBuf,
}

fn prior_policy(policy: Policy, revision: &OsStr) -> Result<Policy> {
    let revision = text(revision)?.parse()?;
    ensure!(
        (1..policy.revision).contains(&revision),
        "expected an older release"
    );
    Ok(Policy { revision, ..policy })
}

fn previous(policy: Policy, revision: &OsStr, root: &OsStr) -> Result<Install> {
    Install::open(Path::new(root), prior_policy(policy, revision)?)
}

fn finish(pending: &Path, root: &Path, name: &str) -> Result<()> {
    let dest = root.join(name);
    #[cfg(unix)]
    File::open(pending)?.sync_all()?;
    #[cfg(not(windows))]
    fs::rename(pending, dest)?;
    #[cfg(windows)]
    {
        // Indexers can briefly hold a newly inspected player open.
        let mut attempts = 0;
        loop {
            match fs::rename(pending, &dest) {
                Ok(()) => break,
                Err(e) if attempts < 5 && matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                    std::thread::sleep(std::time::Duration::from_millis(20 << attempts));
                    attempts += 1;
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
    #[cfg(unix)]
    {
        File::open(root)?.sync_all()?;
        File::open(root.parent().context("missing staging parent")?)?.sync_all()?;
    }
    Ok(())
}

// Only the publisher may write here. Exclusive creation lets it discard
// the entire new directory if any write or readback fails.
pub(super) fn reserve(output: &Path, build: impl FnOnce(&Path) -> Result<Value>) -> Result<Value> {
    let create = &mut fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        create.mode(0o700);
    }
    create
        .create(output)
        .context("expected a new output directory")?;
    let publish = || build(&store::directory(output)?);
    publish().map_err(|error| match fs::remove_dir_all(output) {
        Ok(()) => error,
        Err(cleanup) => error.context(format!(
            "could not discard incomplete release at {}: {cleanup}",
            output.display()
        )),
    })
}

fn stage(output: &Path, build: impl FnOnce(&Path, &Path) -> Result<Value>) -> Result<Value> {
    stage_named(output, "Taktvale", build)
}

fn stage_named(
    output: &Path,
    name: &str,
    build: impl FnOnce(&Path, &Path) -> Result<Value>,
) -> Result<Value> {
    reserve(output, |root| {
        let pending = root.join(".installing");
        fs::create_dir(&pending)?;
        let report = build(root, &pending)?;
        finish(&pending, root, name)?;
        Ok(report)
    })
}

struct Cooked {
    groups: Vec<Group>,
    sealed: Vec<u32>,
    reused: Vec<u32>,
    paged: Vec<u32>,
}

struct Cook<'a, C> {
    store: &'a Store,
    compression: Compression,
    publisher: Publisher<'a>,
    addon: Option<taktvale_pack::release::AddonId>,
    old: Option<&'a Install<C>>,
    scratch: &'a Path,
    dest: &'a Path,
}

impl<C: install::Manifest> Cook<'_, C> {
    fn groups(&self, lists: grouping::Lists) -> Result<Cooked> {
        let mut groups = Vec::new();
        let mut sealed = Vec::new();
        let mut reused = Vec::new();
        let mut paged = Vec::new();
        for (id, (list, digest)) in lists {
            let (group, compressed) = self
                .group(id, &list, digest)
                .with_context(|| format!("group {id}"))?;
            if compressed {
                paged.push(id);
            }
            if group.sealed_revision() == self.publisher.policy.revision {
                sealed.push(id);
            } else {
                reused.push(id);
            }
            groups.push(group);
        }
        Ok(Cooked {
            groups,
            sealed,
            reused,
            paged,
        })
    }
    fn group(&self, id: u32, list: &Path, digest: Hash) -> Result<(Group, bool)> {
        let bytes = pack::list_bytes(list)?;
        ensure!(hash(&bytes) == digest, "pack list changed during build");
        let (target, inputs) = pack::inputs(&bytes)?;
        if let Some(old) = self.old
            && let Some(group) = old.catalog.group(id)
        {
            let mut file = store::regular(&old.root.join(group.file_name()))?;
            let length = file.metadata()?.len();
            let previous = old
                .catalog
                .open_group(id, &mut file, self.publisher.content_key)?;
            let paged = previous.is_paged();
            if (!paged || self.compression == Compression::Paged)
                && previous.matches_inputs(&inputs)?
            {
                drop(previous);
                install::copy(file, &self.dest.join(group.file_name()), length, false)?;
                return Ok((group, paged));
            }
        }
        let mut scratch = store::scratch(self.scratch)?;
        let mut paged = None;
        if self.compression == Compression::Paged {
            paged = taktvale_pack::build::try_write_paged(&mut scratch, target, &inputs, |p| {
                pack::object(self.store, p)
            })?;
            if paged.is_none() {
                drop(scratch);
                scratch = store::scratch(self.scratch)?;
            }
        }
        let pin = match paged {
            Some(pin) => pin,
            None => pack::write(self.store, &mut scratch, target, &inputs)?,
        };
        let mut file = File::create_new(self.dest.join(Group::name_for(id)))?;
        let group = match self.addon {
            Some(addon) => self
                .publisher
                .seal_addon_group(addon, id, scratch, pin, &mut file)?,
            None => self.publisher.seal_group(id, scratch, pin, &mut file)?,
        };
        install::finish_file(file, false)?;
        Ok((group, paged.is_some()))
    }
}

fn manual(sections: Vec<Named>, policy: Policy) -> Result<grouping::Lists> {
    ensure!(
        (1..=MAX_GROUPS).contains(&sections.len()),
        "invalid group count"
    );
    let mut lists = BTreeMap::new();
    for Named(section) in sections {
        let id = section.id;
        ensure!(
            id != 0 && !lists.contains_key(&id),
            "zero or duplicate group ID"
        );
        // Keep one list in memory at a time and pin the validated bytes across Cargo.
        let bytes = pack::list_bytes(&section.list)?;
        let (target, inputs) = pack::inputs(&bytes)?;
        ensure!(target == policy.target, "wrong pack target for group {id}");
        taktvale_pack::build::validate(&inputs).with_context(|| format!("group {id}"))?;
        lists.insert(id, (section.list, hash(&bytes)));
    }
    Ok(lists)
}

fn resolve_lists(
    sections: Sections,
    policy: Policy,
    output: &Path,
    archive: Option<&Path>,
) -> Result<grouping::Lists> {
    Ok(match sections {
        Sections::Manual(sections) => manual(sections, policy)?,
        Sections::Planned(root) => {
            let root = store::directory(&root)?;
            store::disjoint(output, &root)?;
            if let Some(dir) = archive {
                store::disjoint(dir, &root)?;
            }
            grouping::lists(&root, policy)?
        }
    })
}

fn resolve(policy: Policy, plan: &OsStr) -> Result<(Plan, settings::Settings)> {
    let plan: Plan = parse_object(&read_bounded(&path(Path::new(plan))?, 1 << 20)?)
        .map_err(|_| anyhow::anyhow!("invalid release plan"))?;
    ensure!(
        plan.version == 1 && plan.game == policy.game,
        "wrong plan version or game"
    );
    let settings = settings::Settings::resolve(&plan, policy)?;
    Ok((plan, settings))
}

pub(super) fn preview(profile: &OsStr, plan: &OsStr) -> Result<Value> {
    let policy = super::policy(profile)?;
    let (plan, settings) = resolve(policy, plan)?;
    Ok(
        json!({"ok":true, "game":policy.game,"target":policy.target,"revision":policy.revision,
        "settings":settings.report(&plan,policy)}),
    )
}

fn build(
    access: &Access,
    policy: Policy,
    plan: &OsStr,
    old: Option<Install>,
    output: &OsStr,
) -> Result<Value> {
    let (plan, settings) = resolve(policy, plan)?;
    let applied = settings.report(&plan, policy);
    let output = path(Path::new(output))?;
    let archive = plan.symbol_archive.as_deref().map(path).transpose()?;
    if let Some(dir) = &archive {
        store::disjoint(dir, &output)?;
        store::new_destination(dir.parent().context("missing archive parent")?, dir)?;
        if let Some(prior) = &old {
            store::disjoint(dir, &prior.root)?;
        }
    }
    let lists = resolve_lists(plan.groups, policy, &output, archive.as_deref())?;
    let store = Store::open(&plan.store)?;
    store::disjoint(&output, store.root())?;
    if let Some(dir) = &archive {
        store::disjoint(dir, store.root())?;
    }
    let signing = plan
        .code_signing
        .as_deref()
        .map(signing::Settings::read)
        .transpose()?;
    if let Some(old) = &old {
        store::disjoint(&output, &old.root)?;
        old.verify_metadata()
            .context("invalid previous installation")?;
        signing::preflight(
            signing.as_ref(),
            &old.root.join(PLAYER),
            old.catalog.player(),
        )?;
        if policy.protection == Protection::Signed {
            old.verify_groups(None)
                .context("invalid previous installation")?;
        }
    }
    let notices = install::notices(store::regular(&path(&plan.notices)?)?)?;
    let publish = |root: &Path, dest: &Path, private: Option<&Path>| {
        let player = dest.join(PLAYER);
        let (build_digest, build) = player::stage(
            &plan.manifest,
            &plan.bin,
            &plan.features,
            &player,
            Some(root),
            player::Options {
                paged: settings.compression == Compression::Paged,
                omit_caller_locations: settings.omit_caller_locations,
                symbols: private,
            },
        )?;
        let (player_digest, signature) = signing::finish(
            signing.as_ref(),
            &player,
            build_digest,
            old.as_ref()
                .map(|prior| (prior.root.join(PLAYER), prior.catalog.player())),
        )?;
        let symbols = private
            .map(|dir| symbols::finish(dir, &player, player_digest))
            .transpose()?;
        install::write(&dest.join(NOTICES), &notices)?;

        let keys = access.read(policy, Role::Publisher)?;
        let key = keys.content.as_deref();
        let publisher = Publisher {
            policy,
            seed: &keys.signing,
            content_key: key,
        };
        publisher.validate_base_keys()?;
        if let Some(old) = &old
            && key.is_some()
        {
            old.verify_groups(key)
                .context("invalid previous installation")?;
        }
        let cook = Cook {
            addon: None,
            store: &store,
            compression: settings.compression,
            publisher,
            old: old.as_ref(),
            scratch: root,
            dest,
        };
        let Cooked {
            groups,
            sealed,
            reused,
            paged,
        } = cook.groups(lists)?;
        let catalog = cook
            .publisher
            .sign_catalog(player_digest, hash(&notices), &groups)?;
        install::write(&dest.join(INDEX), &catalog)?;
        let current = Install::open(dest, policy)?;
        let total = current.verify(key)?;
        let scanned = audit::inspect(&current, &keys)?;
        let mut report = json!({
            "ok":true,"game":policy.game,"target":policy.target,"revision":policy.revision,"install_bytes":total,
            "paged":paged,
            "settings":applied,
            "omit_caller_locations":settings.omit_caller_locations,
            "build_source_markers":build["source_markers"],
            "sealed":sealed,"reused":reused,"full_verified":true,"audited_product_bytes":scanned
        });
        if let Some(signature) = signature {
            report["code_signature"] = signature;
        }
        if let Some(receipt) = symbols {
            report["symbols"] = receipt;
        }
        if let Some(old) = &old {
            report["update"] =
                current.rehearse(root, old, total, key, |dir| Install::open(dir, policy))?;
        }
        Ok(report)
    };
    symbols::reserve(archive.as_deref(), |private| {
        stage(&output, |root, dest| publish(root, dest, private))
    })
}

pub(super) fn command(
    access: &Access,
    profile: &OsStr,
    plan: &OsStr,
    rest: &[OsString],
) -> Result<Value> {
    let policy = access.profile(profile)?;
    match rest {
        [output] => build(access, policy, plan, None, output),
        [flag, revision, root, output] if flag == "--previous" => build(
            access,
            policy,
            plan,
            Some(previous(policy, revision, root)?),
            output,
        ),
        _ => anyhow::bail!("expected [--previous REVISION INSTALL] NEW_DIRECTORY"),
    }
}

pub(super) fn group(
    policy: Policy,
    root: &Path,
    id: u32,
    key: Option<&[u8; 32]>,
    dest: &Path,
) -> Result<taktvale_pack::release::Release<File>> {
    let install = Install::open(root, policy)?;
    ensure!(
        !store::within(dest, &install.root),
        "keep mods outside the installation"
    );
    let group = install.catalog.group(id).context("unknown catalog group")?;
    let file = store::regular(&install.root.join(group.file_name()))?;
    install.catalog.open_group(id, file, key)
}

pub(super) fn check(
    access: &Access,
    profile: &OsStr,
    root: &OsStr,
    inspect: bool,
) -> Result<Value> {
    let policy = access.profile(profile)?;
    let install = Install::open(Path::new(root), policy)?;
    let keys = access.read(policy, Role::Runtime)?;
    let bytes = install.verify(keys.content.as_deref())?;
    let mut result = json!({"ok":true,"revision":policy.revision,"install_bytes":bytes,
        "groups":install.catalog.groups().len(),"full_verified":true});
    if inspect {
        result["audited_product_bytes"] = json!(audit::inspect(&install, &keys)?);
    }
    Ok(result)
}

pub(super) fn launch(
    access: &Access,
    profile: &OsStr,
    root: &OsStr,
    args: &[OsString],
) -> Result<Value> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let policy = access.profile(profile)?;
    ensure!(
        policy.protection == Protection::Encrypted,
        "expected encrypted launch profile"
    );
    ensure!(
        policy.mod_publisher.is_none(),
        "launch protocol does not carry a mod authority"
    );
    let install = Install::open(Path::new(root), policy)?;
    let keys = access.read(policy, Role::Runtime)?;
    let content = keys.content.as_deref().context("missing launch key")?;
    let bytes = install.verify(Some(content))?;
    // The trusted launcher must keep the verified directory immutable until exit.
    let environment = [
        "SystemRoot",
        "SystemDrive",
        "WINDIR",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "ProgramData",
        "TEMP",
        "TMP",
        "HOME",
        "LANG",
        "LC_ALL",
        "TMPDIR",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "XDG_DATA_HOME",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_RUNTIME_DIR",
    ]
    .into_iter()
    .filter_map(|name| std::env::var_os(name).map(|value| (name, value)));
    let mut child = Command::new(install.root.join(PLAYER))
        .env_clear()
        .envs(environment)
        .current_dir(&install.root)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("could not start approved player")?;
    let sent = (|| -> Result<()> {
        let mut pipe = child.stdin.take().context("missing launch pipe")?;
        pipe.write_all(&policy.revision.to_le_bytes())?;
        pipe.write_all(&policy.publisher)?;
        pipe.write_all(content)?;
        Ok(())
    })();
    drop(keys);
    // A player that closes stdin early might still be running.
    let stopped = sent.is_err() && child.kill().is_ok();
    let status = child.wait()?;
    if !status.success() || sent.is_err() {
        return Err(anyhow::anyhow!("player exited unsuccessfully")).context(format!(
            "player process ended with {status}, message sent {}, stop requested {stopped}",
            sent.is_ok()
        ));
    }
    Ok(
        json!({"ok":true, "revision":policy.revision, "install_bytes":bytes, "full_verified":true, "player_exited":true}),
    )
}

pub(super) fn apply(
    access: &Access,
    profile: &OsStr,
    revision: &OsStr,
    root: &OsStr,
    update: &OsStr,
    output: &OsStr,
    limit: u64,
) -> Result<Value> {
    let policy = access.profile(profile)?;
    let old = previous(policy, revision, root)?;
    let update = Install::open(Path::new(update), policy)?;
    let output = path(Path::new(output))?;
    store::disjoint(&output, &old.root)?;
    store::disjoint(&output, &update.root)?;
    update.check_update(&old)?;
    let keys = access.read(policy, Role::Runtime)?;
    let key = keys.content.as_deref();
    old.verify(key).context("invalid previous installation")?;
    stage(&output, |_, dest| {
        let (_, total) = update.apply(&old, dest, |dir| Install::open(dir, policy), key, limit)?;
        Ok(json!({"ok":true,"revision":policy.revision,"install_bytes":total,"full_verified":true}))
    })
}

#[test]
fn storage_failure_discards_the_reserved_stage() -> Result<()> {
    let nonce = taktvale_pack::release::publish::random_key()?;
    let tag = blake3::hash(&nonce[..]).to_hex();
    let root = std::env::temp_dir().join(format!("release-stage-{}", &tag[..24]));
    let error = stage(&root, |_, pending| {
        install::write(&pending.join("partial"), b"not activated")?;
        Err(std::io::Error::from(std::io::ErrorKind::StorageFull).into())
    })
    .unwrap_err();
    ensure!(
        error
            .downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.kind() == std::io::ErrorKind::StorageFull)
    );
    ensure!(!root.try_exists()?);
    Ok(())
}
