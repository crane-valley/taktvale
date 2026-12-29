//! Produce literal depot mappings for one authenticated native installation.
pub(in crate::release) mod delivery;
pub(in crate::release) mod optional;
use super::Policy;
use super::{
    Access, INDEX, Install, NOTICES, PLAYER, Role, audit, install, parse_object, path,
    read_bounded, reserve, signing, store,
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fmt::Write,
    fs,
    path::Path,
};
use taktvale_pack::release::MAX_GROUPS;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    version: u32,
    app: u32,
    game: u64,
    target: u32,
    primary: u32,
    depots: Vec<Named>,
    #[serde(default)]
    isolate_base: bool,
    #[serde(default)]
    optional: Vec<optional::Entry>,
    #[serde(default, deserialize_with = "signing::requested")]
    code_signing: Option<std::path::PathBuf>,
}

#[derive(Deserialize)]
struct Named(#[serde(deserialize_with = "crate::object")] Depot);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Depot {
    id: u32,
    groups: Vec<u32>,
}

enum Layout {
    Player,
    Isolated(super::Hash),
    Addon {
        id: taktvale_pack::release::AddonId,
        base: super::Hash,
    },
}

struct Scripts {
    catalog: super::Hash,
    binding: super::Hash,
    files: BTreeMap<String, String>,
    depots: BTreeMap<u32, Vec<String>>,
}

impl Scripts {
    fn generate(
        plan: &Plan,
        install: &Install,
        optional: &BTreeMap<String, u32>,
        preview: bool,
    ) -> Result<Self> {
        ensure!(
            plan.app != 0 && plan.primary != 0,
            "zero app or primary depot ID"
        );
        ensure!(
            (1..=MAX_GROUPS + 1).contains(&plan.depots.len()),
            "invalid depot count"
        );
        let mut remaining: BTreeSet<_> = install
            .catalog
            .groups()
            .iter()
            .map(|group| group.id())
            .collect();
        let mut depots = BTreeMap::new();
        for Named(depot) in &plan.depots {
            ensure!(
                depot.id != 0 && !depots.contains_key(&depot.id),
                "zero or duplicate depot ID"
            );
            ensure!(
                depot.id == plan.primary || !depot.groups.is_empty(),
                "empty data depot"
            );
            let mut names = Vec::new();
            if depot.id == plan.primary {
                names.extend([INDEX.to_owned(), NOTICES.to_owned(), PLAYER.to_owned()]);
            }
            for id in &depot.groups {
                ensure!(remaining.remove(id), "unknown or repeated group {id}");
                names.push(
                    install
                        .catalog
                        .group(*id)
                        .context("missing group")?
                        .file_name(),
                );
            }
            names.sort_unstable();
            depots.insert(depot.id, names);
        }
        ensure!(depots.contains_key(&plan.primary), "missing primary depot");
        ensure!(remaining.is_empty(), "unassigned release groups");

        let pin = install.verified_index()?.0;
        let layout = if plan.isolate_base {
            Layout::Isolated(optional::binding(plan.app, pin, &depots, optional)?)
        } else {
            Layout::Player
        };
        Self::render(
            plan.app,
            preview,
            install.catalog.revision(),
            pin,
            depots,
            layout,
        )
    }

    fn render(
        app_id: u32,
        preview: bool,
        revision: u64,
        pin: super::Hash,
        depots: BTreeMap<u32, Vec<String>>,
        layout: Layout,
    ) -> Result<Self> {
        let (directory, destination, label, binding) = match layout {
            Layout::Player => ("Taktvale".to_owned(), ".".to_owned(), "Revision", pin),
            Layout::Isolated(binding) => (
                "Taktvale".to_owned(),
                "Taktvale/".to_owned(),
                "Isolated",
                binding,
            ),
            Layout::Addon { id, base } => {
                let directory = id.directory_name();
                let binding = taktvale_pack::hash(format!("TVADD001 {base} {pin}").as_bytes());
                let destination = format!("{directory}/");
                (directory, destination, "Add-on", binding)
            }
        };
        let description = format!("{label} {revision} {binding}");
        let mut files = BTreeMap::new();
        let mut app = format!(
            "\"AppBuild\"\n{{\n\t\"AppID\" \"{app_id}\"\n\t\"Desc\" \"{description}\"\n\t\"ContentRoot\" \"../{directory}\"\n\t\"BuildOutput\" \"../depot-output\"\n\t\"Preview\" \"{}\"\n\t\"Depots\"\n\t{{\n",
            u8::from(preview)
        );
        for (id, names) in &depots {
            let filename = format!("depot_build_{id}.vdf");
            writeln!(&mut app, "\t\t\"{id}\" \"{filename}\"")?;
            let mut script = format!("\"DepotBuild\"\n{{\n\t\"DepotID\" \"{id}\"\n");
            for name in names {
                // Names come solely from the catalog format and native player constants.
                writeln!(
                    &mut script,
                    "\t\"FileMapping\"\n\t{{\n\t\t\"LocalPath\" \"{name}\"\n\t\t\"DepotPath\" \"{destination}\"\n\t\t\"Recursive\" \"0\"\n\t}}"
                )?;
            }
            script.push_str("}\n");
            files.insert(filename, script);
        }
        app.push_str("\t}\n}\n");
        files.insert(format!("app_build_{app_id}.vdf"), app);
        Ok(Self {
            catalog: pin,
            binding,
            files,
            depots,
        })
    }

    fn report(&self, mut sizes: install::Sizes) -> Result<Vec<Value>> {
        let mut entries = Vec::new();
        for (id, names) in &self.depots {
            let mut bytes = 0u64;
            for name in names {
                bytes += sizes.remove(name).context("unverified depot file")?;
            }
            entries.push(json!({"id":id,"files":names,"bytes":bytes}));
        }
        ensure!(sizes.is_empty(), "unmapped installation files");
        Ok(entries)
    }

    fn verify(&self, directory: &Path) -> Result<()> {
        let root = store::directory(directory)?;
        install::inventory(&root, self.files.keys())?;
        for (name, expected) in &self.files {
            ensure!(
                read_bounded(&root.join(name), expected.len())? == expected.as_bytes(),
                "unexpected depot script {name}"
            );
        }
        Ok(())
    }

    fn publish(&self, dest: &Path) -> Result<()> {
        reserve(dest, |root| {
            for (name, text) in &self.files {
                install::write(&root.join(name), text.as_bytes())?;
            }
            self.verify(root)?;
            #[cfg(unix)]
            fs::File::open(root)?.sync_all()?;
            Ok(Value::Null)
        })?;
        Ok(())
    }
}

fn preview_mode(mode: &OsStr) -> Result<bool> {
    Ok(match mode.to_str() {
        Some("preview") => true,
        Some("candidate") => false,
        _ => anyhow::bail!("expected preview or candidate script mode"),
    })
}

fn script_directory(root: &Path, preview: bool, prepare: bool) -> Result<std::path::PathBuf> {
    let folder = if preview {
        "depot-preview"
    } else {
        "depot-candidate"
    };
    let dest = root.join(folder);
    if prepare {
        ensure!(
            fs::symlink_metadata(&dest).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
            "expected a new script directory"
        );
    }
    let output = root.join("depot-output");
    match fs::symlink_metadata(&output) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
        Ok(_) => {
            store::directory(&output)?;
        }
    }
    Ok(dest)
}

struct Build {
    optional: BTreeMap<String, u32>,
    policy: Policy,
    signer: Option<String>,
    plan: Plan,
    install: Install,
    sizes: install::Sizes,
    scripts: Scripts,
    dest: std::path::PathBuf,
}

impl Build {
    fn candidate(policy: Policy, plan: &OsStr, release: &OsStr) -> Result<Self> {
        Self::open(policy, plan, release, false, false)
    }

    fn open(
        policy: Policy,
        plan: &OsStr,
        release: &OsStr,
        preview: bool,
        prepare: bool,
    ) -> Result<Self> {
        let plan: Plan = parse_object(&read_bounded(&path(Path::new(plan))?, 1 << 20)?)
            .map_err(|_| anyhow::anyhow!("invalid depot plan"))?;
        ensure!(
            plan.version == 1 && plan.game == policy.game && plan.target == policy.target,
            "wrong depot plan version, game or target"
        );
        let root = store::directory(Path::new(release))?;
        let optional = optional::routes(&plan)?;
        let dest = script_directory(&root, preview, prepare)?;
        let install = Install::open(&root.join("Taktvale"), policy)?;
        let sizes = install.verify_metadata()?;
        let file = install.root.join(PLAYER);
        let signer = if let Some(settings) = plan.code_signing.as_deref() {
            let (pin, identity) = signing::verified_signature(settings, &file)?;
            ensure!(
                pin == install.catalog.player(),
                "player changed during inspection"
            );
            Some(identity)
        } else {
            signing::preflight(None, &file, install.catalog.player())
                .context("depot player policy mismatch")?;
            None
        };
        if !preview {
            Scripts::generate(&plan, &install, &optional, true)?
                .verify(&root.join("depot-preview"))
                .context("expected a matching depot preview")?;
        }
        let scripts = Scripts::generate(&plan, &install, &optional, preview)?;
        if !prepare {
            scripts.verify(&dest)?;
        }
        Ok(Self {
            optional,
            policy,
            signer,
            plan,
            install,
            sizes,
            scripts,
            dest,
        })
    }

    fn inspect(&mut self, keys: &crate::release::Keys) -> Result<u64> {
        self.sizes
            .extend(self.install.verify_groups(keys.content.as_deref())?);
        let scanned = audit::inspect(&self.install, keys)?;
        self.install.verified_index()?;
        Ok(scanned)
    }
}

pub(in crate::release) fn command(
    access: &Access,
    profile: &OsStr,
    plan: &OsStr,
    release: &OsStr,
    mode: &OsStr,
    prepare: bool,
) -> Result<Value> {
    let preview = preview_mode(mode)?;
    let policy = access.profile(profile)?;
    let keys = access.read(policy, Role::Runtime)?;
    let mut build = Build::open(policy, plan, release, preview, prepare)?;
    let scanned = build.inspect(&keys)?;
    let Build {
        optional,
        plan,
        sizes,
        scripts,
        dest,
        ..
    } = build;
    let total: u64 = sizes.values().sum();
    let depots = scripts.report(sizes)?;
    let catalog = scripts.catalog;
    if prepare {
        scripts.publish(&dest)?;
    }
    Ok(
        json!({"ok":true,"full_verified":true,"app":plan.app,"primary":plan.primary,
        "isolate_base":plan.isolate_base,"optional_depots":optional.len(),
        "layout_blake3_256":plan.isolate_base.then(||scripts.binding.to_hex().to_string()),
        "game":policy.game,"target":policy.target,"revision":policy.revision,
        "preview":preview,"uploaded":false,"code_signature_verified":plan.code_signing.is_some(),
        "install_bytes":total,"audited_product_bytes":scanned,
        "catalog_blake3_256":catalog.to_hex().as_str(),"depots":depots}),
    )
}
