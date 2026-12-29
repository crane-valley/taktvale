//! A conservative source inventory, independent of the current checkout's target directory.
use super::*;
mod audit;
mod proof;
pub use audit::audit;
pub(super) use audit::boundary;
pub use proof::proof;
#[cfg(test)]
mod tests;

const RECIPES: &str = "tools/check/src/bin/build-report/products.json";

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Recipe {
    id: String,
    inputs: Vec<String>,
    needs: Vec<String>,
    external: Vec<String>,
}

#[derive(Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Consumer {
    inputs: Names,
    needs: Names,
    external: Names,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Inventory {
    files: Files,
    consumers: BTreeMap<String, Consumer>,
    path_dependencies: Vec<Value>,
    unknown: Names,
    unmatched_patterns: Names,
    recipe_sha256: String,
    embedded_recipes: bool,
}

impl Inventory {
    fn add(&mut self, name: &str, sources: &[&str], needs: &[&str], external: &[&str]) {
        let consumer = self.consumers.entry(name.into()).or_default();
        for pattern in sources {
            if pattern.ends_with('/') {
                consumer.inputs.extend(
                    self.files
                        .keys()
                        .filter(|p| p.starts_with(pattern))
                        .cloned(),
                );
            } else if self.files.contains_key(*pattern) {
                consumer.inputs.insert((*pattern).into());
            }
        }
        consumer.needs.extend(needs.iter().map(|n| n.to_string()));
        consumer
            .external
            .extend(external.iter().map(|n| n.to_string()));
    }

    fn cargo(&mut self, root: &Path) -> Result<()> {
        let crates: Names = self
            .files
            .keys()
            .filter_map(|p| p.strip_suffix("/Cargo.toml").map(str::to_owned))
            .collect();
        let mut resolution = Vec::new();
        for dir in &crates {
            let manifest = format!("{dir}/Cargo.toml");
            let metadata: Value =
                serde_json::from_slice(&output(cargo().current_dir(root).args([
                    "metadata",
                    "--format-version",
                    "1",
                    "--frozen",
                    "--no-deps",
                    "--manifest-path",
                    &manifest,
                ]))?)?;
            let packages = metadata["packages"]
                .as_array()
                .context("Missing packages")?;
            // With --no-deps Cargo still returns every workspace member,
            // even when invoked with a single member's manifest.
            let workspace = relative(
                root,
                Path::new(
                    metadata["workspace_root"]
                        .as_str()
                        .context("Missing Cargo workspace")?,
                ),
            )?;
            let prefix = if workspace.is_empty() {
                String::new()
            } else {
                format!("{workspace}/")
            };
            let definition = format!("{prefix}Cargo.toml");
            ensure!(
                self.files.contains_key(&definition),
                "Untracked workspace {definition}"
            );
            let mut manifests = Names::from([definition]);
            let mut selected = None;
            for member in packages {
                let path = relative(
                    root,
                    Path::new(
                        member["manifest_path"]
                            .as_str()
                            .context("Missing member manifest")?,
                    ),
                )?;
                ensure!(
                    self.files.contains_key(&path),
                    "Untracked workspace member {path}"
                );
                if path == manifest {
                    ensure!(
                        selected.replace(member).is_none(),
                        "Duplicate Cargo package {path}"
                    );
                }
                manifests.insert(path);
            }
            let Some(package) = selected else {
                ensure!(
                    workspace == *dir && !packages.is_empty(),
                    "Missing Cargo package for {dir}"
                );
                continue; // A virtual workspace has no targets of its own.
            };
            let owner = format!("crate:{dir}");
            let tests = format!("checks:{dir}");
            self.add(
                &owner,
                &[
                    &format!("{prefix}Cargo.lock"),
                    &format!("{dir}/build.rs"),
                    &format!("{dir}/src/"),
                    "toolchain.lock",
                ],
                &[],
                &["rustc", "cargo"],
            );
            // Resolving one member still reads its siblings' manifests.
            self.consumers
                .get_mut(&owner)
                .unwrap()
                .inputs
                .extend(manifests);
            self.add(
                &tests,
                &[
                    &format!("{dir}/tests/"),
                    &format!("{dir}/examples/"),
                    &format!("{dir}/benches/"),
                ],
                &[&owner],
                &[],
            );
            for target in package["targets"]
                .as_array()
                .context("Missing Cargo targets")?
            {
                let is_check = matches!(
                    target["kind"][0].as_str(),
                    Some("test" | "example" | "bench")
                );
                let path = relative(
                    root,
                    Path::new(
                        target["src_path"]
                            .as_str()
                            .context("Missing target source")?,
                    ),
                )?;
                ensure!(
                    self.files.contains_key(&path),
                    "Untracked target source {path}"
                );
                self.add(if is_check { &tests } else { &owner }, &[&path], &[], &[]);
            }
            for member in packages {
                for dep in member["dependencies"]
                    .as_array()
                    .context("Missing dependencies")?
                {
                    let Some(local) = dep["path"].as_str() else {
                        continue;
                    };
                    let path = relative(root, Path::new(local))?;
                    ensure!(
                        crates.contains(&path),
                        "Unregistered dependency {path} in {dir}"
                    );
                    let sibling = !std::ptr::eq(member, package);
                    if sibling || dep["kind"] == "dev" {
                        resolution.push((owner.clone(), format!("crate:{path}")));
                    }
                    if sibling {
                        continue;
                    }
                    let consumer = if dep["kind"] == "dev" { &tests } else { &owner };
                    self.add(consumer, &[], &[&format!("crate:{path}")], &[]);
                    if path == "rhi/d3d12" {
                        for f in dep["features"].as_array().context("Missing features")? {
                            let shader = f.as_str().context("Invalid shader feature")?;
                            self.add(consumer, &[], &[&format!("shader:{shader}")], &[]);
                        }
                    }
                    self.path_dependencies.push(json!({"from":dir, "to":path, "kind":dep["kind"], "target":dep["target"],
                    "features":dep["features"],"optional":dep["optional"],"default_features":dep["uses_default_features"]}));
                }
            }
        }
        for (owner, dependency) in resolution {
            self.resolution_manifests(&owner, dependency);
        }
        Ok(())
    }

    // Only dependency manifests are needed to resolve examples and siblings.
    // Walk Cargo edges before adding asset or recipe edges.
    fn resolution_manifests(&mut self, owner: &str, dependency: String) {
        let mut pending = vec![dependency];
        let mut seen = Names::new();
        while let Some(name) = pending.pop() {
            let Some(dir) = name.strip_prefix("crate:") else {
                continue;
            };
            if seen.insert(name.clone()) {
                pending.extend(self.consumers[&name].needs.iter().cloned());
                self.add(owner, &[&format!("{dir}/Cargo.toml")], &[], &[]);
            }
        }
    }

    fn recipes(&mut self, data: &[u8]) -> Result<()> {
        self.recipe_sha256 = digest(data);
        let recipes: Vec<Recipe> = serde_json::from_slice(data)?;
        ensure!(!recipes.is_empty(), "Empty product inventory");
        let mut ids = Names::new();
        for recipe in recipes {
            let id = recipe.id;
            ensure!(
                !id.is_empty() && ids.insert(id.clone()),
                "Invalid or duplicate recipe {id}"
            );
            for root in std::iter::once(&id).chain(&recipe.needs) {
                if (root.starts_with("crate:") || root.starts_with("checks:"))
                    && !self.consumers.contains_key(root)
                {
                    ensure!(self.embedded_recipes, "Unknown Cargo root {root}");
                    // Earlier archives can predate whole products. Keep an
                    // explicit gap instead of inventing their source inputs.
                    self.unmatched_patterns.insert(format!("missing {root}"));
                    self.consumers.entry(root.clone()).or_default();
                }
            }
            for pattern in &recipe.inputs {
                let found = if pattern.ends_with('/') {
                    self.files.keys().any(|path| path.starts_with(pattern))
                } else {
                    self.files.contains_key(pattern)
                };
                if !found {
                    self.unmatched_patterns.insert(format!("{id} {pattern}"));
                }
            }
            self.add(
                &id,
                &recipe.inputs.iter().map(String::as_str).collect::<Vec<_>>(),
                &[],
                &[],
            );
            let consumer = self.consumers.get_mut(&id).unwrap();
            consumer.needs.extend(recipe.needs);
            consumer.external.extend(recipe.external);
        }
        Ok(())
    }

    fn dependents(&self, roots: &Names) -> Names {
        let mut result = roots.clone();
        loop {
            let prior = result.len();
            for (name, consumer) in &self.consumers {
                if !consumer.needs.is_disjoint(&result) {
                    result.insert(name.clone());
                }
            }
            if result.len() == prior {
                return result;
            }
        }
    }

    fn prerequisites(&self, owner: &str) -> Result<Names> {
        let mut stack = vec![owner];
        let mut seen = Names::new();
        while let Some(id) = stack.pop() {
            let node = self
                .consumers
                .get(id)
                .with_context(|| format!("Unknown consumer {id}"))?;
            if seen.insert(id.to_owned()) {
                ensure!(
                    !node.needs.contains(owner),
                    "Dependency cycle involving {owner}"
                );
                stack.extend(node.needs.iter().map(String::as_str));
            }
        }
        Ok(seen)
    }

    fn owners(&self) -> Result<BTreeMap<String, Names>> {
        let mut owners = BTreeMap::<String, Names>::new();
        for owner in self.consumers.keys() {
            for id in self.prerequisites(owner)? {
                let n = &self.consumers[&id];
                for file in &n.inputs {
                    ensure!(
                        self.files.contains_key(file),
                        "Missing inventory file {file}"
                    );
                    owners
                        .entry(file.clone())
                        .or_default()
                        .insert(owner.clone());
                }
            }
        }
        Ok(owners)
    }
}

pub fn inventory(root: &Path, list: Option<&String>) -> Result<Inventory> {
    let names = match list {
        None => output(
            Command::new("git")
                .current_dir(root)
                .args(["ls-files", "--cached", "-z"]),
        )?,
        Some(path) => read(Path::new(path))?,
    };
    let mut report = Inventory::default();
    ensure!(
        names.ends_with(&[0]),
        "Expected NUL-terminated tracked paths"
    );
    for name in std::str::from_utf8(&names)?.split_terminator('\0') {
        let path = file(root, name)?;
        ensure!(
            report.files.insert(name.into(), hash(&path)?).is_none(),
            "Duplicate path {name}"
        );
    }
    ensure!(
        report.files.contains_key("toolchain.lock"),
        "Missing toolchain.lock"
    );
    report.cargo(root)?;
    if report.files.contains_key(RECIPES) {
        report.recipes(&read(&file(root, RECIPES)?)?)?;
    } else {
        // Older revisions have no reviewed product graph of their own.
        report.embedded_recipes = true;
        report.recipes(include_bytes!("products.json"))?;
    }
    let owners = report.owners()?;
    report.unknown = report
        .files
        .keys()
        .filter(|name| !owners.contains_key(*name))
        .cloned()
        .collect();
    Ok(report)
}

pub fn inputs(graph: Inventory, consumer: &str) -> Result<Value> {
    let owners = graph.owners()?;
    let prerequisites = graph.prerequisites(consumer)?;
    let external: Names = prerequisites
        .iter()
        .flat_map(|id| graph.consumers[id].external.iter().cloned())
        .collect();
    let mut files = graph.files;
    files.retain(|path, _| owners.get(path).is_some_and(|ids| ids.contains(consumer)));
    Ok(json!({"format":1, "ok":graph.unmatched_patterns.is_empty(),
        "advisory_only":true, "skip_checks":false, "consumer":consumer,
        "prerequisites":prerequisites, "external":external, "files":files,
        "unmatched_patterns":graph.unmatched_patterns, "recipe_sha256":graph.recipe_sha256}))
}

pub fn impact(before: Inventory, after: Inventory) -> Result<Value> {
    let left = before.owners()?;
    let right = after.owners()?;
    let mut changes = Vec::new();
    let mut affected = Names::new();
    let mut unknown = Names::new();
    for name in before
        .files
        .keys()
        .chain(after.files.keys())
        .collect::<BTreeSet<_>>()
    {
        let change = match (before.files.get(name), after.files.get(name)) {
            (None, Some(_)) => "added",
            (Some(_), None) => "removed",
            (a, b) if a != b => "modified",
            _ if left.get(name) != right.get(name) => "owners_changed",
            _ => continue,
        };
        for (tree, owners) in [(&before, &left), (&after, &right)] {
            if let Some(names) = owners.get(name) {
                affected.extend(names.iter().cloned());
            } else if tree.files.contains_key(name) {
                unknown.insert(name.clone());
            }
        }
        changes.push(
            json!({"path":name,"change":change,"before":left.get(name),"after":right.get(name)}),
        );
    }
    // An option or external prerequisite can change without a different file list.
    let mut updated = Names::new();
    for id in before.consumers.keys().chain(after.consumers.keys()) {
        if before.consumers.get(id) != after.consumers.get(id) {
            updated.insert(id.clone());
        }
    }
    affected.extend(updated.iter().cloned());
    for graph in [&before, &after] {
        affected.extend(graph.dependents(&updated));
    }
    Ok(json!({"format":1,"advisory_only":true,"skip_checks":false,
            "changes":changes,"affected":affected,"unknown":unknown,
            "changed_consumers":updated, "unmatched_patterns":[before.unmatched_patterns,after.unmatched_patterns],
            "recipes":[before.recipe_sha256,after.recipe_sha256]}))
}
