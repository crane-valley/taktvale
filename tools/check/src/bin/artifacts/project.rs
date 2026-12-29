//! The checkout and the caller's working directory can differ. Only manifests
//! are relative to the checkout. Worker, scene and evidence paths stay literal.
use super::*;

struct Recipe {
    group: &'static str,
    steps: Vec<Command>,
    // A package takes its output path before --clean, a playkit after all options.
    after_output: Option<Vec<OsString>>,
}

fn recipe(root: &Path, project: &Path, task: &str, args: &[OsString]) -> Result<Recipe> {
    let cargo = |dir: &str, verb: &str, flags: &[&str]| {
        let mut cmd = child_command(&env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        cmd.arg(verb)
            .args(flags)
            .arg("--manifest-path")
            .arg(project.join(dir).join("Cargo.toml"));
        cmd
    };
    let single = |group, mut cmd: Command, args: &[OsString]| {
        cmd.arg("--").args(args);
        Recipe {
            group,
            steps: vec![cmd],
            after_output: None,
        }
    };
    let package = |group, dir, flags: &[&str], before: &[OsString], after: &[OsString]| {
        let mut test = cargo(dir, "test", flags);
        // The packager owns stdout for its digest or machine-readable report.
        test.stdout(std::io::stderr());
        let mut build = cargo(dir, "run", flags);
        build.arg("--").args(before);
        Recipe {
            group,
            steps: vec![test, build],
            after_output: Some(after.to_vec()),
        }
    };
    let check = "tools/check";
    Ok(match (task, args) {
        ("quick", []) => {
            let mut fmt = cargo(check, "fmt", &["--all"]);
            fmt.arg("--check");
            let mut lint = cargo(check, "clippy", &["--locked", "--all-targets"]);
            lint.args(["--", "-D", "warnings"]);
            Recipe {
                group: "check",
                steps: vec![fmt, lint, cargo(check, "test", &["--locked"])],
                after_output: None,
            }
        }
        ("check", [op, rest @ ..]) if op == "locks" => {
            let mode = match rest {
                [_] => "--locked",
                [_, flag] if flag == "--frozen" => "--frozen",
                _ => bail!("Expected check locks CHECKOUT [--frozen]"),
            };
            single("check", cargo(check, "run", &[mode]), args)
        }
        ("check", [_, ..]) => single(
            "check",
            cargo(check, "run", &["--release", "--locked"]),
            args,
        ),
        ("viewer", _) => {
            let mut cmd = cargo("viewer", "run", &["--release", "--locked"]);
            if cfg!(target_os = "linux")
                && let Some(root) = env::var_os("TAKTVALE_VIEWER_RUNTIME").map(PathBuf::from)
                && root.is_absolute()
                && root.is_dir()
            {
                // Keep optional viewer binaries and libraries out of the launcher.
                let lib = root.join("lib/x86_64-linux-gnu");
                for (name, mut dirs) in [
                    ("PATH", vec![root.join("bin")]),
                    ("LD_LIBRARY_PATH", vec![lib.clone(), lib.join("pulseaudio")]),
                ] {
                    if let Some(old) = env::var_os(name).filter(|s| !s.is_empty()) {
                        dirs.extend(env::split_paths(&old));
                    }
                    cmd.env(name, env::join_paths(dirs)?);
                }
            }
            single("viewer", cmd, args)
        }
        ("workflow", [mode, output, tail @ ..])
            if (mode == "portable" || mode == "kits")
                && (tail.is_empty()
                    || matches!(tail, [flag, file] if flag == "--edits" && !file.is_empty())) =>
        {
            taktvale_check::workflow_paths(project, root, Path::new(output))?;
            let mut params = vec![
                mode.clone(),
                output.clone(),
                project.into(),
                env::current_exe()?.into_os_string(),
                root.into(),
            ];
            params.extend_from_slice(tail);
            single(
                "workflow",
                cargo(check, "run", &["--frozen", "--bin", "project-workflow"]),
                &params,
            )
        }
        ("workflow", _) => bail!("Expected workflow portable|kits NEW_DIRECTORY [--edits FILE]"),
        ("consumer", [mode]) => single(
            "consumer",
            cargo(check, "run", &["--locked", "--bin", "consumer"]),
            &[project.into(), mode.clone()],
        ),
        ("consumer", _) => bail!("Expected consumer portable|warp|desktop"),
        ("localize", _) => single(
            "check",
            cargo(check, "run", &["--frozen", "--bin", "localize"]),
            args,
        ),
        ("build-report", _) => single(
            "report",
            cargo(check, "run", &["--frozen", "--bin", "build-report"]),
            args,
        ),
        ("package", [flag, params @ ..]) if flag == "--release" => {
            let valid = match params {
                [_, _] => true,
                [_, _, previous, _, _] => previous == "--previous",
                _ => false,
            };
            ensure!(
                valid && params.iter().all(|arg| !arg.is_empty()),
                "Expected package --release PROFILE PLAN [--previous REVISION INSTALL]"
            );
            // Only the publisher consumes the private input stream. It builds
            // the game with a closed stdin and never executes the result.
            let mut cmd = cargo(
                "tools/assets",
                "run",
                &["--locked", "--features", "release"],
            );
            cmd.args(["--", "package-release"]).args(params);
            Recipe {
                group: "release",
                steps: vec![cmd],
                after_output: Some(Vec::new()),
            }
        }
        ("package", _) => {
            match args {
                [] => {}
                [flag] if cfg!(windows) && flag == "--clean" => {}
                [flag, base]
                    if cfg!(target_os = "linux") && flag == "--clean" && !base.is_empty() => {}
                _ if cfg!(windows) => {
                    bail!("Expected package [--clean]. The store supplies OUTPUT")
                }
                _ => bail!("Expected package [--clean UBUNTU_BASE]. The store supplies OUTPUT"),
            }
            package(
                "action",
                "action",
                &["--locked", "--example", "package"],
                &[],
                args,
            )
        }
        ("playkit", [name, rest @ ..]) => {
            let dir = match name.to_str() {
                Some("viewer") => "viewer".to_owned(),
                Some(
                    name @ ("alder-reach" | "bellback" | "fir-creek" | "ridgewater"
                    | "timber-crossing"),
                ) => format!("viewer/{name}"),
                _ => bail!("Expected a playkit crate name, such as viewer or bellback"),
            };
            package(
                "playkit",
                &dir,
                &[
                    "--frozen",
                    "--release",
                    "--no-default-features",
                    "--example",
                    "playkit",
                ],
                rest,
                &[],
            )
        }
        _ => bail!("{USAGE}"),
    })
}

fn setting(name: &str) -> Result<Option<String>> {
    let Some(value) = env::var_os(name) else {
        return Ok(None);
    };
    let value = value
        .into_string()
        .map_err(|_| anyhow::anyhow!("Invalid {name}"))?;
    store::validate(&value).with_context(|| format!("Invalid {name}"))?;
    Ok(Some(value))
}

fn checkout_key(project: &Path) -> String {
    let digest = blake3::hash(project.as_os_str().as_encoded_bytes()).to_hex();
    format!("tree-{}", &digest[..20])
}

fn execute(steps: &mut [Command], target: &Path) -> Result<ExitStatus> {
    let (last, checks) = steps.split_last_mut().context("Missing build step")?;
    for cmd in checks {
        let status = launch(cmd.env("CARGO_TARGET_DIR", target))?;
        if !status.success() {
            return Ok(status);
        }
    }
    launch(last.env("CARGO_TARGET_DIR", target))
}

pub(super) fn run(
    root: &Path,
    checkout: &Path,
    task: &str,
    args: &[OsString],
) -> Result<ExitStatus> {
    let project = std::path::absolute(checkout)?;
    let mut recipe = recipe(root, &project, task, args)?;
    let requested = setting("TAKTVALE_BUILD_KEY")?;
    let name = match setting("TAKTVALE_BUILD_LANE")? {
        Some(lane) => format!("{}-{lane}", recipe.group),
        None => recipe.group.to_owned(),
    };
    let open = |kind| {
        Group::open(root, kind, &name, true).with_context(|| {
            format!("Open {name}. For parallel builds choose a separate TAKTVALE_BUILD_LANE")
        })
    };
    let cargo = open(Kind::Cargo)?;
    let key = match requested {
        Some(key) => key,
        None => cargo.default_key(&checkout_key(&project.canonicalize()?))?,
    };
    let Some(tail) = recipe.after_output else {
        return managed(&cargo, &key, |target| execute(&mut recipe.steps, target));
    };
    // Lock both groups before invalidating a warm Cargo receipt. Each install
    // gets a new name even when the checkout and the compilation key are reused.
    let stage = open(Kind::Stage)?;
    let id = match setting("TAKTVALE_STAGE_KEY")? {
        Some(id) => id,
        None => {
            let stamp = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)?
                .as_nanos();
            format!("{stamp}-{}", std::process::id())
        }
    };
    stage.check_fresh_stage(&id)?;
    managed(&cargo, &key, |target| {
        managed(&stage, &id, |_| {
            let output = stage.product(&id);
            eprintln!("Retained package directory: {}", output.display());
            let cmd = recipe.steps.last_mut().context("Missing packager")?;
            cmd.env("TAKTVALE_STAGE", &output).arg(output).args(tail);
            execute(&mut recipe.steps, target)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_packages_accept_only_a_plan_and_an_optional_base() -> Result<()> {
        let root = std::env::current_dir()?;
        let args = [
            "--release",
            "policy.json",
            "a plan.json",
            "--previous",
            "3",
            "old install",
        ]
        .map(OsString::from);
        let build = recipe(&root, &root, "package", &args)?;
        assert_eq!(build.group, "release");
        assert_eq!(build.steps.len(), 1);
        let argv: Vec<_> = build.steps[0].get_args().collect();
        assert_eq!(argv[argv.len() - 6], "package-release");
        assert_eq!(&argv[argv.len() - 5..], &args[1..]);
        assert!(build.after_output.unwrap().is_empty());
        assert!(recipe(&root, &root, "package", &args[..3]).is_ok());
        for n in [1, 2, 4, 5] {
            let err = recipe(&root, &root, "package", &args[..n]).err().unwrap();
            assert!(err.to_string().contains("package --release"));
        }
        for i in 1..args.len() {
            let mut missing = args.clone();
            missing[i].clear();
            assert!(recipe(&root, &root, "package", &missing).is_err());
        }
        Ok(())
    }

    #[test]
    fn workflow_passes_one_literal_edit_path_to_the_runner() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let repo = tmp.path().join("repo");
        fs::create_dir(&repo)?;
        let output = tmp.path().join("first run");
        let args = [
            "portable".into(),
            output.as_os_str().to_owned(),
            "--edits".into(),
            "two games.json".into(),
        ];
        let build = recipe(tmp.path(), &repo, "workflow", &args)?;
        let argv: Vec<_> = build.steps[0].get_args().collect();
        assert_eq!(&argv[argv.len() - 2..], &args[2..]);
        assert!(recipe(tmp.path(), &repo, "workflow", &args[..3]).is_err());
        let mut wrong = args;
        wrong[2] = "--extra".into();
        assert!(recipe(tmp.path(), &repo, "workflow", &wrong).is_err());
        Ok(())
    }
}
