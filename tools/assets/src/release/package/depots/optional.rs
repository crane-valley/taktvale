//! Route one independently verified data catalog to its own depot.
use super::super::addons::{Kind, requested};
use super::{
    Access, Build, INDEX, Install, Layout, NOTICES, Plan, Role, Scripts, audit, preview_mode,
    script_directory, store,
};
use crate::release::policy;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::{OsStr, OsString},
    fmt::Write,
    path::Path,
};
use taktvale_pack::{Hash, hash, release::AddonCatalog};

const MAX_OPTIONAL_DEPOTS: usize = 1024;

pub(super) fn binding(
    app: u32,
    catalog: Hash,
    depots: &BTreeMap<u32, Vec<String>>,
    routes: &BTreeMap<String, u32>,
) -> Result<Hash> {
    let mut input = format!("TVSET001 isolated {app} {catalog}\n");
    for (depot, files) in depots {
        for name in files {
            writeln!(&mut input, "file {depot} {name}")?;
        }
    }
    for (directory, depot) in routes {
        writeln!(&mut input, "route {directory} {depot}")?;
    }
    Ok(hash(input.as_bytes()))
}

#[derive(Deserialize)]
pub(super) struct Entry(#[serde(deserialize_with = "crate::object")] Route);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Route {
    #[serde(deserialize_with = "crate::string_enum")]
    kind: Kind,
    id: u32,
    depot: u32,
}

pub(super) fn routes(plan: &Plan) -> Result<BTreeMap<String, u32>> {
    ensure!(
        plan.optional.is_empty() || plan.isolate_base,
        "optional depots require an isolated base directory"
    );
    ensure!(
        plan.optional.len() <= MAX_OPTIONAL_DEPOTS,
        "too many optional depots"
    );
    let mut used: BTreeSet<_> = plan.depots.iter().map(|e| e.0.id).collect();
    let mut routes = BTreeMap::new();
    for Entry(route) in &plan.optional {
        let name = route.kind.bind(route.id)?.directory_name();
        ensure!(
            route.depot != 0 && used.insert(route.depot),
            "zero or duplicate depot ID"
        );
        ensure!(
            routes.insert(name, route.depot).is_none(),
            "duplicate add-on route"
        );
    }
    Ok(routes)
}

pub(super) fn selected(base: &Build, name: &str) -> Result<u32> {
    ensure!(
        base.plan.isolate_base,
        "optional depots require an isolated base directory"
    );
    base.optional
        .get(name)
        .copied()
        .context("missing add-on depot route")
}

pub(super) fn base_candidate(
    profile: &OsStr,
    layout: &OsStr,
    release: &OsStr,
    packs: &[&Path],
) -> Result<Build> {
    let root = store::directory(Path::new(release))?;
    for pack in packs {
        store::disjoint(&root, pack)?;
    }
    Build::candidate(policy(profile)?, layout, root.as_os_str())
}

pub(super) struct Pack {
    pub(super) install: Install<AddonCatalog>,
    pub(super) sizes: super::install::Sizes,
    pub(super) scripts: Scripts,
    dest: std::path::PathBuf,
}

impl Pack {
    pub(super) fn open(
        base: &Build,
        id: taktvale_pack::release::AddonId,
        current: super::Policy,
        root: &Path,
        preview: bool,
        prepare: bool,
    ) -> Result<Self> {
        let name = id.directory_name();
        let depot = selected(base, &name)?;
        let dest = script_directory(root, preview, prepare)?;
        let install = Install::read(&root.join(&name), |bytes| {
            AddonCatalog::open(bytes, &base.install.catalog, current, id)
        })?;
        let sizes = install.verify_metadata()?;
        let pin = install.verified_index()?.0;
        let generate = |preview| {
            let mut files = vec![INDEX.to_owned(), NOTICES.to_owned()];
            files.extend(install.catalog.groups().iter().map(|g| g.file_name()));
            files.sort_unstable();
            Scripts::render(
                base.plan.app,
                preview,
                current.revision,
                pin,
                BTreeMap::from([(depot, files)]),
                Layout::Addon {
                    id,
                    base: base.scripts.binding,
                },
            )
        };
        if !preview {
            generate(true)?
                .verify(&root.join("depot-preview"))
                .context("expected a matching add-on preview")?;
        }
        let scripts = generate(preview)?;
        if !prepare {
            scripts.verify(&dest)?;
        }
        Ok(Self {
            install,
            sizes,
            scripts,
            dest,
        })
    }

    pub(super) fn inspect(&mut self, keys: &crate::release::Keys) -> Result<u64> {
        self.sizes
            .extend(self.install.verify_groups(keys.content.as_deref())?);
        let scanned = audit::inspect(&self.install, keys)?;
        self.install.verified_index()?;
        Ok(scanned)
    }
}

pub(in crate::release) fn command(access: &Access, args: &[OsString]) -> Result<Value> {
    let [
        op,
        base_profile,
        layout,
        base_root,
        profile,
        kind,
        number,
        release,
        mode,
    ] = args
    else {
        anyhow::bail!(
            "expected base profile, layout and release, add-on profile, kind, ID, release and mode"
        )
    };
    let prepare = op == "prepare-addon-depot";
    let preview = preview_mode(mode)?;
    let id = requested(kind, number)?;
    let name = id.directory_name();
    let current = access.profile(profile)?;
    let keys = access.read(current, Role::Runtime)?;
    let root = store::directory(Path::new(release))?;
    let base = base_candidate(base_profile, layout, base_root, &[&root])?;
    let mut pack = Pack::open(&base, id, current, &root, preview, prepare)?;
    let scanned = pack.inspect(&keys)?;
    let Pack {
        sizes,
        scripts,
        dest,
        ..
    } = pack;
    let pin = scripts.catalog;
    let base_pin = base.scripts.catalog;
    base.install.verified_index()?;
    let total: u64 = sizes.values().sum();
    let entries = scripts.report(sizes)?;
    if prepare {
        scripts.publish(&dest)?;
    }
    Ok(json!({
        "ok":true,"uploaded":false,"preview":preview,
        "app":base.plan.app,"directory":name,"depots":entries,"game":current.game,
        "target":current.target,"revision":current.revision,
        "catalog_blake3_256":pin.to_hex().as_str(),"install_bytes":total,
        "full_verified":true,"audited_product_bytes":scanned,
        "base_revision":base.install.catalog.revision(),"base_groups_verified":false,
        "base_catalog_blake3_256":base_pin.to_hex().as_str(),
        "base_layout_blake3_256":base.scripts.binding.to_hex().as_str(),
        "layout_blake3_256":scripts.binding.to_hex().as_str(),
        "base_code_signature_verified":base.signer.is_some()
    }))
}
