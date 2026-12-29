//! An independent, data-only catalog beside a verified base release.
use super::{
    Access, Compression, Cook, Cooked, INDEX, Install, NOTICES, Role, Sections, audit, install,
    path, prior_policy, resolve_lists, stage_named, text,
};
use crate::{
    Store, parse_object, read_bounded,
    release::{Keys, policy},
    store,
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};
use taktvale_pack::{
    hash,
    release::{AddonCatalog, AddonId, Policy, publish::Publisher},
};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Expansion,
    Language,
}

impl Kind {
    pub(super) fn bind(self, id: u32) -> Result<AddonId> {
        let id = std::num::NonZeroU32::new(id).context("expected a nonzero add-on ID")?;
        Ok(match self {
            Self::Expansion => AddonId::Expansion(id),
            Self::Language => AddonId::Language(id),
        })
    }
}

pub(super) fn requested(kind: &OsStr, id: &OsStr) -> Result<AddonId> {
    let kind = match text(kind)? {
        "expansion" => Kind::Expansion,
        "language" => Kind::Language,
        _ => anyhow::bail!("expected expansion or language"),
    };
    let raw = text(id)?;
    let number = raw.parse::<u32>()?;
    ensure!(
        number.to_string() == raw,
        "expected a decimal add-on ID without signs or leading zeros"
    );
    kind.bind(number)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    version: u32,
    game: u64,
    #[serde(deserialize_with = "crate::string_enum")]
    kind: Kind,
    id: u32,
    minimum_base_revision: u64,
    maximum_base_revision: u64,
    store: PathBuf,
    notices: PathBuf,
    #[serde(default, deserialize_with = "crate::string_enum")]
    compression: Compression,
    groups: Sections,
}

struct Binding<'a> {
    base: &'a Install,
    policy: Policy,
    id: AddonId,
}

impl Binding<'_> {
    fn open(&self, root: &Path) -> Result<Install<AddonCatalog>> {
        let install = Install::read(root, |bytes| {
            AddonCatalog::open(bytes, &self.base.catalog, self.policy, self.id)
        })?;
        store::disjoint(&self.base.root, &install.root)?;
        Ok(install)
    }

    fn previous(&self, revision: &OsStr, root: &OsStr) -> Result<Install<AddonCatalog>> {
        Self {
            policy: prior_policy(self.policy, revision)?,
            ..*self
        }
        .open(Path::new(root))
    }

    fn report(&self, install: &Install<AddonCatalog>, keys: &Keys, total: u64) -> Result<Value> {
        let policy = self.policy;
        let scanned = audit::inspect(install, keys)?;
        let range = install.catalog.base_revisions();
        let (kind, number) = match self.id {
            AddonId::Expansion(id) => ("expansion", id),
            AddonId::Language(id) => ("language", id),
        };
        Ok(json!({
            "ok":true,"game":policy.game,"target":policy.target,
            "kind":kind,"id":number,"revision":policy.revision,"directory":self.id.directory_name(),
            "base_revision":self.base.catalog.revision(),"base_groups_verified":false,
            "base_catalog_blake3_256":self.base.verified_index()?.0.to_hex().as_str(),
            "minimum_base_revision":range.start(),"maximum_base_revision":range.end(),
            "catalog_blake3_256":install.verified_index()?.0.to_hex().as_str(),
            "install_bytes":total,"full_verified":true,"audited_product_bytes":scanned
        }))
    }

    fn build(&self, access: &Access, plan: Plan, rest: &[OsString]) -> Result<Value> {
        let policy = self.policy;
        let compatible = plan.minimum_base_revision..=plan.maximum_base_revision;
        ensure!(
            plan.version == 1 && plan.game == policy.game,
            "wrong add-on plan version or game"
        );
        ensure!(
            plan.minimum_base_revision != 0 && compatible.contains(&self.base.catalog.revision()),
            "incompatible base revision"
        );
        let (old, output) = match rest {
            [output] => (None, output),
            [flag, revision, root, output] if flag == "--previous" => {
                (Some(self.previous(revision, root)?), output)
            }
            _ => anyhow::bail!("expected [--previous REVISION INSTALL] NEW_DIRECTORY"),
        };
        let output = path(Path::new(output))?;
        store::disjoint(&output, &self.base.root)?;
        let lists = resolve_lists(plan.groups, policy, &output, None)?;
        let store = Store::open(&plan.store)?;
        store::disjoint(&output, store.root())?;
        let notices = install::notices(store::regular(&path(&plan.notices)?)?)?;
        if let Some(old) = &old {
            store::disjoint(&output, &old.root)?;
            old.verify_metadata().context("invalid previous add-on")?;
        }
        stage_named(&output, &self.id.directory_name(), |root, dest| {
            let keys = access.read(policy, Role::Publisher)?;
            let key = keys.content.as_deref();
            let publisher = Publisher {
                policy,
                seed: &keys.signing,
                content_key: key,
            };
            publisher.validate_base_keys()?;
            if let Some(old) = &old {
                old.verify_groups(key).context("invalid previous add-on")?;
            }
            let cook = Cook {
                addon: Some(self.id),
                store: &store,
                compression: plan.compression,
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
            let catalog = cook.publisher.sign_addon(
                &self.base.catalog,
                self.id,
                compatible,
                hash(&notices),
                &groups,
            )?;
            install::write(&dest.join(NOTICES), &notices)?;
            install::write(&dest.join(INDEX), &catalog)?;
            let current = self.open(dest)?;
            let total = current.verify(key)?;
            let mut report = self.report(&current, &keys, total)?;
            report["sealed"] = json!(sealed);
            report["reused"] = json!(reused);
            report["paged"] = json!(paged);
            if let Some(old) = &old {
                report["update"] = current.rehearse(root, old, total, key, |dir| self.open(dir))?;
            }
            Ok(report)
        })
    }

    fn apply(&self, access: &Access, args: &[OsString]) -> Result<Value> {
        let [revision, prior, update, output, tail @ ..] = args else {
            anyhow::bail!("expected REVISION INSTALL UPDATE NEW_DIRECTORY [--max-install-bytes N]")
        };
        let limit = super::super::install_limit(tail)?;
        let old = self.previous(revision, prior)?;
        let update = self.open(Path::new(update))?;
        let output = path(Path::new(output))?;
        store::disjoint(&output, &self.base.root)?;
        store::disjoint(&output, &old.root)?;
        store::disjoint(&output, &update.root)?;
        store::disjoint(&old.root, &update.root)?;
        update.check_update(&old)?;
        let keys = access.read(self.policy, Role::Runtime)?;
        let key = keys.content.as_deref();
        old.verify(key).context("invalid previous add-on")?;
        stage_named(&output, &self.id.directory_name(), |_, dest| {
            let (installed, total) = update.apply(&old, dest, |dir| self.open(dir), key, limit)?;
            self.report(&installed, &keys, total)
        })
    }
}

pub(in crate::release) fn command(access: &Access, args: &[OsString]) -> Result<Value> {
    let [op, base_profile, base_root, profile, rest @ ..] = args else {
        anyhow::bail!("expected a base profile, installation and add-on profile")
    };
    let base_policy = policy(base_profile)?;
    let policy = access.profile(profile)?;
    ensure!(
        policy.game == base_policy.game
            && policy.target == base_policy.target
            && policy.mod_publisher.is_none()
            && base_policy.mod_publisher != Some(policy.publisher),
        "incompatible add-on profile"
    );
    let base = Install::open(Path::new(base_root), base_policy)?;
    base.verify_metadata()
        .context("invalid base installation metadata")?;
    let bind = |id| Binding {
        base: &base,
        policy,
        id,
    };
    match rest {
        [file, options @ ..] if op == "package-addon" => {
            let plan: Plan = parse_object(&read_bounded(&path(Path::new(file))?, 1 << 20)?)
                .map_err(|_| anyhow::anyhow!("invalid add-on plan"))?;
            bind(plan.kind.bind(plan.id)?).build(access, plan, options)
        }
        [kind, id, root] if op == "check-addon" => {
            let binding = bind(requested(kind, id)?);
            let install = binding.open(Path::new(root))?;
            let keys = access.read(policy, Role::Runtime)?;
            let total = install.verify(keys.content.as_deref())?;
            binding.report(&install, &keys, total)
        }
        [kind, id, options @ ..] if op == "apply-addon-update" => {
            bind(requested(kind, id)?).apply(access, options)
        }
        _ => anyhow::bail!("invalid add-on arguments"),
    }
}
