//! Attribute an actual native build, retaining only repository-relative names.
use super::*;

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capture {
    pub product: String,
    pub target: String,
    pub compiler: String,
    pub cargo: String,
    pub profile: String,
    pub flags: String,
    pub features: Vec<String>,
    pub packages: Vec<Value>,
    pub binary: String,
    pub inputs: Files,
    pub compiled: BTreeMap<String, Names>,
    pub bin_inputs: Names,
    pub script_inputs: BTreeMap<String, Names>,
    pub watched: BTreeMap<String, Names>,
    pub generated: Files,
    pub sdk: Files,
    pub shaders: Vec<Value>,
    pub action: Option<region::Legacy>,
    pub kit: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolated_inputs: Option<Files>,
}

pub fn product(bin: &str) -> Result<(&'static str, &'static [&'static str])> {
    Ok(match bin {
        "taktvale-online" => ("action", &["online-play"]),
        "taktvale" | "taktvale-party" | "taktvale-camp" => ("action", &[]),
        "taktvale-settlement-check" => ("action/settlement", &[]),
        "taktvale-expedition-check" => ("action/expedition", &[]),
        "taktvale-encounter" => ("formats/encounter", &[]),
        "taktvale-bellback" => ("viewer/bellback", &[]),
        "taktvale-alder" => ("viewer/alder-reach", &[]),
        "taktvale-crossing" => ("viewer/timber-crossing", &[]),
        "taktvale-ridgewater" => ("viewer/ridgewater", &[]),
        "taktvale-fir-creek" => ("viewer/fir-creek", &["fir-creek", "native-forest"]),
        "taktvale-viewer" => ("viewer", &["vault"]),
        "taktvale-3d" | "taktvale-art" => ("viewer", &[]),
        "taktvale-expedition" => ("formats/expedition", &[]),
        "taktvale-strike" => ("tools/strikes", &[]),
        _ => bail!("Unsupported product {bin}"),
    })
}

fn text(value: &Value) -> Result<&str> {
    value.as_str().context("Incomplete Cargo message")
}

// A drive prefix has no following space. Rustc escapes spaces, not ordinary
// Windows directory separators. Reject unsupported forms instead of guessing.
fn dep_info(data: &str) -> Result<Vec<PathBuf>> {
    let (_, paths) = data
        .lines()
        .next()
        .and_then(|l| l.split_once(": "))
        .context("Missing dep-info rule")?;
    let mut word = String::new();
    let mut result = Vec::new();
    for ch in paths.chars().chain([' ']) {
        if ch != ' ' {
            word.push(ch);
        } else if word.ends_with('\\') {
            word.pop();
            word.push(' ');
        } else if !word.is_empty() {
            result.push(PathBuf::from(std::mem::take(&mut word)));
        }
    }
    ensure!(
        word.is_empty() && !result.is_empty(),
        "Unsupported dep-info"
    );
    Ok(result)
}

fn deps(path: &Path, base: &Path) -> Result<BTreeSet<PathBuf>> {
    let data =
        fs::read_to_string(path).with_context(|| format!("Read dep-info {}", path.display()))?;
    dep_info(&data)?
        .into_iter()
        .map(|p| {
            let input = base.join(p);
            input
                .canonicalize()
                .with_context(|| format!("Resolve {}", input.display()))
        })
        .collect()
}

fn tool(name: &str) -> Result<String> {
    Ok(String::from_utf8(output(Command::new(name).arg("-Vv"))?)?
        .trim()
        .into())
}

struct Messages {
    executable: Option<PathBuf>,
    manifests: BTreeMap<String, PathBuf>,
    libraries: BTreeMap<String, BTreeSet<PathBuf>>,
    builds: BTreeMap<String, PathBuf>,
    binary_id: String,
    scripts: BTreeMap<String, Value>,
    packages: BTreeSet<String>,
}

impl Messages {
    fn parse(data: &[u8], bin: &str) -> Result<Self> {
        let mut result = Self {
            executable: None,
            manifests: BTreeMap::new(),
            libraries: BTreeMap::new(),
            builds: BTreeMap::new(),
            binary_id: String::new(),
            scripts: BTreeMap::new(),
            packages: BTreeSet::new(),
        };
        let mut success = false;
        for line in data.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
            let msg: Value = serde_json::from_slice(line)?;
            match text(&msg["reason"])? {
                "build-finished" => success = msg["success"] == true,
                "compiler-artifact" => {
                    let target = text(&msg["target"]["name"])?;
                    let id = text(&msg["package_id"])?;
                    let local = id.starts_with("path+");
                    let package = if local {
                        id.rsplit_once('#').context("Missing package name")?.1
                    } else {
                        id
                    };
                    result.packages.insert(serde_json::to_string(&json!({
                        "package":package,"target":target,"kind":msg["target"]["kind"],
                        "features":msg["features"],"profile":msg["profile"]
                    }))?);
                    if !local {
                        continue;
                    }
                    result
                        .manifests
                        .insert(id.into(), PathBuf::from(text(&msg["manifest_path"])?));
                    if target == bin && msg["target"]["kind"][0] == "bin" {
                        result.binary_id = id.to_string();
                        ensure!(
                            result
                                .executable
                                .replace(PathBuf::from(text(&msg["executable"])?))
                                .is_none(),
                            "More than one executable"
                        );
                    }
                    if msg["target"]["kind"][0] == "custom-build" {
                        let dep = Path::new(text(&msg["filenames"][0])?).with_extension("d");
                        ensure!(
                            result.builds.insert(id.into(), dep).is_none(),
                            "Ambiguous build script"
                        );
                    }
                    if msg["target"]["kind"][0] == "lib" {
                        let path = Path::new(text(&msg["filenames"][0])?);
                        let stem = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .and_then(|s| s.strip_prefix("lib"))
                            .context("Expected a Rust library")?;
                        result
                            .libraries
                            .entry(id.into())
                            .or_default()
                            .insert(path.with_file_name(format!("{stem}.d")));
                    }
                }
                "build-script-executed" => {
                    let id = text(&msg["package_id"])?;
                    if id.starts_with("path+") {
                        ensure!(
                            result.scripts.insert(id.into(), msg).is_none(),
                            "Ambiguous script output"
                        );
                    }
                }
                _ => (),
            }
        }
        ensure!(success, "No completed build");
        Ok(result)
    }
}

// The top-level Cargo .d file also contains rerun-if-changed paths. Use
// rustc's own per-unit .d to distinguish files compiled into the executable.
// The pinned Cargo promotes the binary out of this per-package directory.
fn binary_deps(exe: &Path, id: &str, root: &Path, binary: &str) -> Result<BTreeSet<PathBuf>> {
    let name = id
        .rsplit_once('#')
        .and_then(|(_, p)| p.split_once('@'))
        .context("Missing local package name")?
        .0;
    let units = exe
        .parent()
        .context("Missing profile")?
        .join("build")
        .join(name);
    let file = portable(Path::new(exe.file_name().context("Missing binary")?))?.replace('-', "_");
    let mut found = None;
    for unit in fs::read_dir(units)? {
        let artifact = unit?.path().join("out").join(&file);
        if artifact.is_file() && hash(&artifact)? == binary {
            let inputs = deps(&artifact.with_extension("d"), root)?;
            ensure!(
                found.as_ref().is_none_or(|prior| prior == &inputs),
                "Ambiguous binary inputs"
            );
            found = Some(inputs);
        }
    }
    found.context("Missing matching binary dep-info for pinned Cargo")
}

impl Capture {
    fn collect(&mut self, root: &Path, messages: &Messages) -> Result<()> {
        let exe = messages.executable.as_ref().context("Missing executable")?;
        let mut all = deps(&exe.with_extension("d"), root)?;
        let mut out_dirs = Vec::new();
        let mut action_env = None;
        let mut rerun = vec![];
        for (id, manifest) in &messages.manifests {
            if let Some(msg) = messages.scripts.get(id) {
                let owner = relative(root, manifest.parent().context("Missing manifest parent")?)?;
                out_dirs.push((owner, Path::new(text(&msg["out_dir"])?).canonicalize()?));
            }
        }
        let mut record = |inputs: BTreeSet<PathBuf>, set: &mut Names| -> Result<()> {
            for path in inputs {
                if path.starts_with(root) && !out_dirs.iter().any(|(_, dir)| path.starts_with(dir))
                {
                    set.insert(relative(root, &path)?);
                }
                all.insert(path);
            }
            Ok(())
        };
        for (id, manifest) in &messages.manifests {
            let dir = manifest.parent().context("Missing manifest parent")?;
            let name = relative(root, dir)?;
            self.inputs
                .insert(relative(root, manifest)?, hash(manifest)?);
            if id == &messages.binary_id {
                record(
                    binary_deps(exe, id, dir, &self.binary)?,
                    &mut self.bin_inputs,
                )?;
            }
            if let Some(paths) = messages.libraries.get(id) {
                let files = self.compiled.entry(name.clone()).or_default();
                for dep in paths {
                    record(deps(dep, dir)?, files)?;
                }
            }
            if let Some(dep) = messages.builds.get(id) {
                record(
                    deps(dep, dir)?,
                    self.script_inputs.entry(name.clone()).or_default(),
                )?;
            }
        }
        for (id, msg) in &messages.scripts {
            let manifest = messages
                .manifests
                .get(id)
                .context("Unattributed build script")?;
            let dir = manifest.parent().context("Missing manifest parent")?;
            let name = relative(root, dir)?;
            let out = Path::new(text(&msg["out_dir"])?).canonicalize()?;
            let parent = out.parent().context("Missing Cargo build directory")?;
            let log = parent.join("run/stdout");
            let log = if log.is_file() {
                log
            } else {
                parent.join("output")
            };
            let declarations = fs::read_to_string(&log)
                .with_context(|| format!("Read Cargo build declarations for {name}"))?;
            let mut watched = Names::new();
            for line in declarations.lines() {
                if let Some(raw) = line
                    .strip_prefix("cargo:rerun-if-changed=")
                    .or_else(|| line.strip_prefix("cargo::rerun-if-changed="))
                {
                    let input = dir
                        .join(raw)
                        .canonicalize()
                        .with_context(|| format!("Resolve declared input {raw}"))?;
                    if input.starts_with(root) {
                        let path = relative(root, &input)?;
                        if name == "action" {
                            rerun.push(path.clone());
                        }
                        watched.insert(path);
                    }
                    all.insert(input);
                }
            }
            self.watched.insert(name.clone(), watched);
            if name == "action" {
                action_env = Some(&msg["env"]);
            }
        }
        let mut emitted = Vec::new();
        for path in &all {
            if let Some((owner, dir)) = out_dirs.iter().find(|(_, dir)| path.starts_with(dir)) {
                let name = portable(path.strip_prefix(dir)?)?;
                emitted.push((owner.as_str(), name, path.as_path()));
            } else if path.starts_with(root) {
                self.inputs.insert(relative(root, path)?, hash(path)?);
            } else {
                let leaf = path
                    .file_name()
                    .and_then(|x| x.to_str())
                    .context("Invalid external name")?;
                ensure!(
                    matches!(
                        leaf.to_ascii_lowercase().as_str(),
                        "dxc.exe" | "dxcompiler.dll" | "dxil.dll"
                    ),
                    "Unclassified external build input: {leaf}"
                );
                ensure!(
                    self.sdk
                        .insert(leaf.to_ascii_lowercase(), hash(path)?)
                        .is_none(),
                    "Multiple SDK inputs named {leaf}"
                );
            }
        }
        for (owner, name, path) in emitted {
            if name.ends_with("/manifest.json") && owner == "rhi/d3d12" {
                self.shaders
                    .push(super::shaders::verify(root, path, &all, &self.sdk)?);
            }
            ensure!(
                self.generated
                    .insert(format!("{owner}/{name}"), hash(path)?)
                    .is_none(),
                "Duplicate generated product"
            );
        }
        if let Some(env) = action_env {
            self.action = Some(region::legacy(root, self, env, &rerun)?);
        }
        Ok(())
    }
}

pub fn build(root: &Path, bin: &str, options: &[String]) -> Result<Capture> {
    build_in(root, bin, options, None)
}

pub(super) fn build_in(
    root: &Path,
    bin: &str,
    options: &[String],
    target_dir: Option<&Path>,
) -> Result<Capture> {
    let (dir, required) = product(bin)?;
    let mut features: Vec<String> = required.iter().map(|s| s.to_string()).collect();
    let mut kit = None;
    let mut release = false;
    let mut opts = options.iter();
    while let Some(flag) = opts.next() {
        match flag.as_str() {
            "--release" if !release => release = true,
            "--region-tls" if dir == "action" && features.is_empty() => {
                features.push("region-tls".into())
            }
            "--online-play" if bin == "taktvale-camp" && features.is_empty() => {
                features.push("online-play".into())
            }
            "--kit" if kit.is_none() => {
                kit = Some(Path::new(opts.next().context("Expected kit directory")?))
            }
            _ => bail!("{USAGE}"),
        }
    }
    ensure!(kit.is_none() || release, "Use --release to check a kit");
    let compiler = tool("rustc")?;
    let target = compiler
        .lines()
        .find_map(|s| s.strip_prefix("host: "))
        .context("Missing host")?
        .to_string();
    let flags = match target.as_str() {
        "x86_64-pc-windows-msvc" => "-Ctarget-cpu=x86-64 -Ctarget-feature=+crt-static",
        "x86_64-unknown-linux-gnu" => "-Ctarget-cpu=x86-64",
        _ => bail!("Unsupported host"),
    };
    let mut command = cargo();
    command
        .current_dir(root.join(dir))
        .args([
            "build",
            "--frozen",
            "--message-format=json-render-diagnostics",
            "--no-default-features",
            "--target",
            &target,
            "--bin",
            bin,
        ])
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env("RUSTFLAGS", flags)
        .stderr(std::process::Stdio::inherit());
    if let Some(dir) = target_dir {
        command.arg("--target-dir").arg(dir);
    }
    if release {
        command.arg("--release");
    }
    if !features.is_empty() {
        command.arg("--features").arg(features.join(","));
    }
    let messages = Messages::parse(&output(&mut command)?, bin)?;
    let exe = messages.executable.as_ref().context("Missing executable")?;
    let mut capture = Capture {
        product: bin.into(),
        target,
        compiler,
        cargo: tool("cargo")?,
        profile: if release { "release" } else { "debug" }.into(),
        flags: flags.into(),
        features,
        packages: messages
            .packages
            .iter()
            .map(|s| serde_json::from_str(s))
            .collect::<Result<_, _>>()?,
        binary: hash(exe)?,
        ..Capture::default()
    };
    for file in ["toolchain.lock".to_string(), format!("{dir}/Cargo.lock")] {
        capture.inputs.insert(file.clone(), hash(&root.join(file))?);
    }
    capture.collect(root, &messages)?;
    if dir == "action" {
        let source = &capture
            .action
            .as_ref()
            .context("Missing action build identity")?
            .source;
        if matches!(bin, "taktvale-party" | "taktvale" | "taktvale-online") {
            ensure!(
                fs::read(exe)?
                    .windows(source.len())
                    .any(|b| b == source.as_bytes()),
                "Source id missing in built executable"
            );
        }
    }
    if let Some(kit) = kit {
        capture.kit = Some(package::verify(root, kit, &capture)?);
    }
    Ok(capture)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dep_info_handles_drive_colons_spaces_and_only_the_first_rule() {
        assert_eq!(
            dep_info(
                r"C:\two\ words\app.exe: C:\two\ words\src.rs E:\local\a.rs
ignored: x"
            )
            .unwrap(),
            [
                PathBuf::from(r"C:\two words\src.rs"),
                PathBuf::from(r"E:\local\a.rs")
            ]
        );
        assert!(dep_info("bad").is_err());
    }
}
