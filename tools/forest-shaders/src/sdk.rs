use super::identity;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Component, Path, PathBuf, Prefix},
    process::Command,
};

pub struct Dxc {
    files: [PathBuf; 3],
    sdk_version: String,
}

impl Dxc {
    pub fn from_sdk(executable: &Path) -> Result<Self> {
        ensure!(
            cfg!(all(windows, target_arch = "x86_64")),
            "DXC requires a Windows x64 build host"
        );
        ensure!(
            executable.is_absolute(),
            "DXC requires an absolute Windows SDK path"
        );
        let installed = PathBuf::from(
            env::var_os("ProgramFiles(x86)")
                .context("Windows Program Files (x86) is unavailable")?,
        )
        .join("Windows Kits")
        .join("10")
        .join("bin")
        .canonicalize()
        .context("Locate installed Windows SDK binaries")?;
        ensure!(
            matches!(installed.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::VerbatimDisk(_))),
            "Windows SDK must be installed on a local drive"
        );
        let exe = executable
            .canonicalize()
            .context("Locate selected DXC executable")?;
        let relative = exe
            .strip_prefix(&installed)
            .context("Select DXC from the installed Windows SDK")?;
        let parts = relative
            .iter()
            .map(|part| part.to_str())
            .collect::<Option<Vec<_>>>()
            .context("The SDK path must contain valid Unicode")?;
        let [version, arch, name] = parts.as_slice() else {
            anyhow::bail!("Expected the Windows SDK bin/<version>/x64/dxc.exe");
        };
        ensure!(
            version.split('.').count() == 4
                && version.split('.').all(|part| part.parse::<u16>().is_ok())
                && arch.eq_ignore_ascii_case("x64")
                && name.eq_ignore_ascii_case("dxc.exe"),
            "Expected the Windows SDK bin/<version>/x64/dxc.exe"
        );
        let suite = [
            exe.clone(),
            companion(&exe, "dxcompiler.dll")?,
            companion(&exe, "dxil.dll")?,
        ];
        ensure!(
            suite.iter().all(|path| path.is_file()),
            "The DXC executable and its DLLs must be files"
        );
        Ok(Self {
            sdk_version: (*version).to_owned(),
            files: suite,
        })
    }

    pub fn input_files(&self) -> &[PathBuf] {
        &self.files
    }

    pub(super) fn command(&self) -> Command {
        let mut command = Command::new(&self.files[0]);
        command.current_dir(
            self.files[0]
                .parent()
                .expect("DXC SDK executable has a parent"),
        );
        command
    }

    pub(super) fn identities(&self) -> Result<Value> {
        let [exe, compiler, validator] = &self.files;
        let executable = identity("dxc.exe", &read(exe)?);
        Ok(json!({
            "sdk_version": self.sdk_version,
            "executable": executable,
            "libraries": [
                identity("dxcompiler.dll", &read(compiler)?),
                identity("dxil.dll", &read(validator)?),
            ],
        }))
    }
}

pub(super) fn create_shader_dir(path: &Path) -> Result<PathBuf> {
    fs::create_dir(path)
        .with_context(|| format!("create fresh output directory {}", path.display()))?;
    // DXC can fail without diagnostics once a generated filename exceeds MAX_PATH.
    // Canonicalize the existing directory so both input and output use verbatim paths.
    path.canonicalize()
        .context("resolve the DXC output directory")
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).with_context(|| format!("read the SDK toolchain file {}", path.display()))
}

fn companion(executable: &Path, name: &str) -> Result<PathBuf> {
    let path = executable
        .with_file_name(name)
        .canonicalize()
        .with_context(|| format!("Locate SDK companion {name}"))?;
    ensure!(
        path.parent() == executable.parent()
            && path
                .file_name()
                .and_then(|file| file.to_str())
                .is_some_and(|file| file.eq_ignore_ascii_case(name)),
        "The SDK companion {name} must be beside dxc.exe"
    );
    Ok(path)
}

#[cfg(all(test, windows))]
#[test]
#[ignore = "requires the Windows SDK x64 DXC"]
fn dxc_reads_and_writes_beyond_max_path() -> Result<()> {
    let exe = env::var_os("TAKTVALE_DXC").context("set TAKTVALE_DXC to the SDK compiler")?;
    let dxc = Dxc::from_sdk(Path::new(&exe))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let root = env::temp_dir().join(format!("taktvale-dxc-{}-{stamp}", std::process::id()));
    fs::create_dir(&root)?;
    let result = (|| -> Result<()> {
        let nested = root.join("a".repeat(130));
        fs::create_dir(&nested)?;
        let dir = create_shader_dir(&nested.join("b".repeat(130)))?;
        let input = dir.join("stage.hlsl");
        let output = dir.join("settlement_sun_vs.dxil");
        fs::write(
            &input,
            "float4 main(float4 p : POSITION) : SV_Position { return p; }",
        )?;
        super::run_dxc(
            dxc.command()
                .args(["-T", "vs_6_0", "-E", "main", "-Fo"])
                .arg(&output)
                .arg(&input),
        )?;
        ensure!(
            fs::read(output)?.starts_with(b"DXBC"),
            "Invalid shader container"
        );
        Ok(())
    })();
    fs::remove_dir_all(&root)?;
    result
}
