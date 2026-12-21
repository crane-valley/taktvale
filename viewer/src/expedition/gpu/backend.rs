#[cfg(feature = "fir-creek")]
use wgpu::Backend;
use wgpu::{Backends, InstanceDescriptor};

#[cfg(feature = "fir-creek")]
pub(super) const WGPU_VERSION: &str = "26.0.1";
#[cfg(feature = "fir-creek")]
pub(super) const HAL_VERSION: &str = "26.0.6";
#[cfg(feature = "fir-creek")]
const NAGA_VERSION: &str = "26.0.0";

pub(crate) fn vulkan() -> InstanceDescriptor {
    InstanceDescriptor {
        backends: Backends::VULKAN,
        ..InstanceDescriptor::from_env_or_default()
    }
}

#[cfg(feature = "fir-creek")]
#[derive(Default)]
pub(crate) enum Selection {
    #[default]
    Vulkan,
    #[cfg(all(
        target_os = "windows",
        target_arch = "x86_64",
        feature = "dx12-reference"
    ))]
    Dx12(Dxc),
}

#[cfg(feature = "fir-creek")]
impl Selection {
    pub(crate) fn parse(backend: Option<&str>, dxc: Option<&str>) -> anyhow::Result<Self> {
        use anyhow::{bail, ensure};
        match backend.unwrap_or("vulkan") {
            "vulkan" => {
                ensure!(dxc.is_none(), "--dxc requires --backend dx12");
                Ok(Self::Vulkan)
            }
            "dx12" => {
                #[cfg(all(
                    target_os = "windows",
                    target_arch = "x86_64",
                    feature = "dx12-reference"
                ))]
                {
                    use anyhow::Context;
                    Ok(Self::Dx12(Dxc::read(dxc.context(
                        "DX12 requires --dxc with an absolute Windows SDK path",
                    )?)?))
                }
                #[cfg(not(all(
                    target_os = "windows",
                    target_arch = "x86_64",
                    feature = "dx12-reference"
                )))]
                bail!("DX12 reference requires Windows x64 and --features dx12-reference");
            }
            _ => bail!("Choose --backend vulkan or --backend dx12"),
        }
    }

    pub(super) fn descriptor(&self) -> (Backend, InstanceDescriptor) {
        match self {
            Self::Vulkan => (Backend::Vulkan, vulkan()),
            #[cfg(all(
                target_os = "windows",
                target_arch = "x86_64",
                feature = "dx12-reference"
            ))]
            Self::Dx12(dxc) => {
                let mut descriptor = InstanceDescriptor {
                    backends: Backends::DX12,
                    ..InstanceDescriptor::from_env_or_default()
                };
                // wgpu-hal 26.0.6 fails DX12 initialization if this compiler fails to load.
                descriptor.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::DynamicDxc {
                    dxc_path: dxc.path.clone(),
                    max_shader_model: wgpu::DxcShaderModel::V6_0,
                };
                (Backend::Dx12, descriptor)
            }
        }
    }

    pub(super) fn compiler(&self) -> serde_json::Value {
        use serde_json::json;
        match self {
            Self::Vulkan => json!({"name":"naga", "version":NAGA_VERSION, "output":"SPIR-V"}),
            #[cfg(all(
                target_os = "windows",
                target_arch = "x86_64",
                feature = "dx12-reference"
            ))]
            Self::Dx12(dxc) => json!({
                "name":"dynamic-dxc", "frontend":"naga", "frontend_version":NAGA_VERSION,
                "sdk_version":dxc.sdk_version, "dxcompiler_sha256":dxc.compiler_sha256,
                "sdk_dxil_sha256":dxc.dxil_sha256, "shader_model":"6_0", "output":"DXIL"
            }),
        }
    }
}

#[cfg(all(
    target_os = "windows",
    target_arch = "x86_64",
    feature = "dx12-reference"
))]
pub(crate) struct Dxc {
    path: String,
    sdk_version: String,
    compiler_sha256: String,
    dxil_sha256: String,
}

#[cfg(all(
    target_os = "windows",
    target_arch = "x86_64",
    feature = "dx12-reference"
))]
impl Dxc {
    fn read(path: &str) -> anyhow::Result<Self> {
        use anyhow::{Context, ensure};
        use std::{
            env, fs,
            path::{Component, Path, PathBuf, Prefix},
        };
        let selected = Path::new(path);
        ensure!(
            selected.is_absolute(),
            "--dxc must be an absolute Windows SDK path"
        );
        let sdk = PathBuf::from(
            env::var_os("ProgramFiles(x86)")
                .context("Windows Program Files (x86) is unavailable")?,
        )
        .join("Windows Kits")
        .join("10")
        .join("bin")
        .canonicalize()
        .context("Installed Windows SDK binary directory not found")?;
        ensure!(
            matches!(sdk.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::VerbatimDisk(_))),
            "Windows SDK must be on a local drive"
        );
        let path = selected
            .canonicalize()
            .context("Find the selected DXC DLL")?;
        let relative = path
            .strip_prefix(&sdk)
            .context("Select DXC from the installed Windows SDK binary directory")?;
        let components: Vec<_> = relative.iter().filter_map(|part| part.to_str()).collect();
        let [version, arch, file] = components.as_slice() else {
            anyhow::bail!("Expected the Windows SDK bin/<version>/x64/dxcompiler.dll")
        };
        ensure!(
            version.split('.').count() == 4
                && version.split('.').all(|part| part.parse::<u16>().is_ok())
                && arch.eq_ignore_ascii_case("x64")
                && file.eq_ignore_ascii_case("dxcompiler.dll")
                && relative.iter().count() == 3,
            "Expected the Windows SDK bin/<version>/x64/dxcompiler.dll"
        );
        let dxil = path
            .with_file_name("dxil.dll")
            .canonicalize()
            .context("The SDK DXIL companion DLL is missing")?;
        ensure!(
            path.parent() == dxil.parent()
                && dxil
                    .file_name()
                    .and_then(|file| file.to_str())
                    .is_some_and(|file| file.eq_ignore_ascii_case("dxil.dll")),
            "The SDK DXIL companion DLL must reside beside dxcompiler.dll"
        );
        ensure!(
            path.is_file() && dxil.is_file(),
            "The Windows SDK compiler and companion must be files"
        );
        let digest = |file| Ok::<_, anyhow::Error>(crate::capture::digest(&fs::read(file)?));
        Ok(Self {
            path: path
                .to_str()
                .context("The SDK path is not valid Unicode")?
                .to_owned(),
            sdk_version: (*version).to_owned(),
            compiler_sha256: digest(&path)?,
            dxil_sha256: digest(&dxil)?,
        })
    }
}

#[cfg(all(test, feature = "fir-creek"))]
mod tests {
    use super::*;

    #[test]
    fn recorded_versions_match_the_viewer_lockfile() {
        let lock = include_str!("../../../Cargo.lock");
        for (name, version) in [
            ("wgpu", WGPU_VERSION),
            ("wgpu-hal", HAL_VERSION),
            ("naga", NAGA_VERSION),
        ] {
            let expected = format!("name = \"{name}\"\nversion = \"{version}\"");
            assert!(
                lock.replace("\r\n", "\n").contains(&expected),
                "update the recorded {name} version"
            );
        }
    }

    #[test]
    fn backend_selection_is_explicit_and_vulkan_by_default() {
        for selection in [
            Selection::parse(None, None),
            Selection::parse(Some("vulkan"), None),
        ] {
            let (backend, descriptor) = selection.unwrap().descriptor();
            assert_eq!(backend, Backend::Vulkan);
            assert_eq!(descriptor.backends, Backends::VULKAN);
        }
        assert!(Selection::parse(Some("vulkan"), Some("dxcompiler.dll")).is_err());
        assert!(Selection::parse(Some("dx12"), None).is_err());
        assert!(Selection::parse(Some("dx12"), Some("dxcompiler.dll")).is_err());
        assert!(Selection::parse(Some("auto"), None).is_err());
    }
}
