//! Assemble a new player installation and optionally a changed-files-only update.
mod install;

use super::{keys, path, player, policy, text};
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
    notices: PathBuf,
    groups: Vec<Named>,
}

#[derive(Deserialize)]
struct Named(#[serde(deserialize_with = "crate::object")] Section);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Section {
    id: u32,
    list: PathBuf,
}

fn previous(policy: Policy, revision: &OsStr, root: &OsStr) -> Result<Install> {
    let revision = text(revision)?.parse()?;
    ensure!(
        (1..policy.revision).contains(&revision),
        "expected an older release"
    );
    Install::open(Path::new(root), Policy { revision, ..policy })
}

fn finish(pending: &Path, root: &Path) -> Result<()> {
    let dest = root.join("Taktvale");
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

// Reserve the entire new output exclusively. The install name appears last.
// Only this publisher may write in this private directory.
fn stage(output: &Path, build: impl FnOnce(&Path, &Path) -> Result<Value>) -> Result<Value> {
    let create = &mut fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        create.mode(0o700);
    }
    create
        .create(output)
        .context("expected a new output directory")?;
    let publish = || -> Result<Value> {
        let root = store::directory(output)?;
        let pending = root.join(".installing");
        fs::create_dir(&pending)?;
        let report = build(&root, &pending)?;
        finish(&pending, &root)?;
        Ok(report)
    };
    publish().map_err(|error| match fs::remove_dir_all(output) {
        Ok(()) => error,
        Err(cleanup) => error.context(format!(
            "could not discard incomplete release at {}: {cleanup}",
            output.display()
        )),
    })
}

struct Cook<'a> {
    store: &'a Store,
    publisher: Publisher<'a>,
    old: Option<&'a Install>,
    scratch: &'a Path,
    dest: &'a Path,
}

impl Cook<'_> {
    fn group(&self, id: u32, list: &Path, digest: Hash) -> Result<Group> {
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
            if previous.matches_inputs(&inputs)? {
                drop(previous);
                install::copy(file, &self.dest.join(group.file_name()), length, false)?;
                return Ok(group);
            }
        }
        let mut scratch = store::scratch(self.scratch)?;
        let pin = pack::write(self.store, &mut scratch, target, &inputs)?;
        let mut file = File::create_new(self.dest.join(Group::name_for(id)))?;
        let group = self.publisher.seal_group(id, scratch, pin, &mut file)?;
        install::finish_file(file, false)?;
        Ok(group)
    }
}

fn build(policy: Policy, plan: &OsStr, old: Option<Install>, output: &OsStr) -> Result<Value> {
    let plan: Plan = parse_object(&read_bounded(&path(Path::new(plan))?, 1 << 20)?)
        .map_err(|_| anyhow::anyhow!("invalid release plan"))?;
    ensure!(
        plan.version == 1 && plan.game == policy.game,
        "wrong plan version or game"
    );
    ensure!(
        (1..=MAX_GROUPS).contains(&plan.groups.len()),
        "invalid group count"
    );
    let mut lists = BTreeMap::new();
    for Named(section) in plan.groups {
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
    let output = path(Path::new(output))?;
    let store = Store::open(&plan.store)?;
    store::disjoint(&output, store.root())?;
    if let Some(old) = &old {
        store::disjoint(&output, &old.root)?;
        old.verify_metadata()
            .context("invalid previous installation")?;
        if policy.protection == Protection::Signed {
            old.verify_groups(None)
                .context("invalid previous installation")?;
        }
    }
    let notices = install::notices(store::regular(&path(&plan.notices)?)?)?;
    stage(&output, |root, dest| {
        let player = dest.join(PLAYER);
        let (player_digest, _) = player::stage(
            &plan.manifest,
            &plan.bin,
            &plan.features,
            &player,
            Some(root),
        )?;
        install::write(&dest.join(NOTICES), &notices)?;

        let keys = keys(true, policy.protection == Protection::Encrypted)?;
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
            store: &store,
            publisher,
            old: old.as_ref(),
            scratch: root,
            dest,
        };
        let mut groups = Vec::new();
        let mut sealed = Vec::new();
        let mut reused = Vec::new();
        for (id, (list, digest)) in lists {
            let group = cook
                .group(id, &list, digest)
                .with_context(|| format!("group {id}"))?;
            if group.sealed_revision() == policy.revision {
                sealed.push(id);
            } else {
                reused.push(id);
            }
            groups.push(group);
        }
        let catalog = cook
            .publisher
            .sign_catalog(player_digest, hash(&notices), &groups)?;
        install::write(&dest.join(INDEX), &catalog)?;
        let current = Install::open(dest, policy)?;
        let total = current.verify(key)?;
        let mut report = json!({
            "ok":true,"revision":policy.revision,"install_bytes":total,
            "sealed":sealed,"reused":reused,"full_verified":true
        });
        if let Some(old) = &old {
            let update = root.join("update");
            let (bytes, files) = current.delta(old, &update)?;
            let extracted = root.join("install test").join("Taktvale");
            fs::create_dir_all(&extracted)?;
            let patch = Install::open(&update, policy)?;
            ensure!(patch.same_files(&current), "unexpected update catalog");
            let installed = patch.apply(old, &extracted, policy, key, u64::MAX)?;
            ensure!(installed == total, "reconstructed size mismatch");
            #[cfg(unix)]
            {
                File::open(&update)?.sync_all()?;
                File::open(&extracted)?.sync_all()?;
                File::open(root.join("install test"))?.sync_all()?;
            }
            let removed: Vec<_> = old
                .catalog
                .groups()
                .iter()
                .filter(|g| current.catalog.group(g.id()).is_none())
                .map(Group::id)
                .collect();
            report["update"] = json!({
                "bytes":bytes,"files":files,"removed":removed,"install_verified":true,
                "previous_revision":old.catalog.revision(),"unchanged_bytes":total-bytes
            });
        }
        Ok(report)
    })
}

pub(super) fn command(profile: &OsStr, plan: &OsStr, rest: &[OsString]) -> Result<Value> {
    let policy = policy(profile)?;
    match rest {
        [output] => build(policy, plan, None, output),
        [flag, revision, root, output] if flag == "--previous" => build(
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

pub(super) fn check(profile: &OsStr, root: &OsStr) -> Result<Value> {
    let policy = policy(profile)?;
    let install = Install::open(Path::new(root), policy)?;
    let keys = keys(false, policy.protection == Protection::Encrypted)?;
    let bytes = install.verify(keys.content.as_deref())?;
    Ok(
        json!({"ok":true,"revision":policy.revision,"install_bytes":bytes,
        "groups":install.catalog.groups().len(),"full_verified":true}),
    )
}

pub(super) fn apply(
    profile: &OsStr,
    revision: &OsStr,
    root: &OsStr,
    update: &OsStr,
    output: &OsStr,
    limit: u64,
) -> Result<Value> {
    let policy = policy(profile)?;
    let old = previous(policy, revision, root)?;
    let update = Install::open(Path::new(update), policy)?;
    let output = path(Path::new(output))?;
    store::disjoint(&output, &old.root)?;
    store::disjoint(&output, &update.root)?;
    update.check_update(&old)?;
    let keys = keys(false, policy.protection == Protection::Encrypted)?;
    let key = keys.content.as_deref();
    old.verify(key).context("invalid previous installation")?;
    stage(&output, |_, dest| {
        let total = update.apply(&old, dest, policy, key, limit)?;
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
