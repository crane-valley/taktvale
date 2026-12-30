use crate::{
    check::{Form, Found, Input, Interface, What},
    spirv,
};
use std::{
    ffi::{OsStr, c_void},
    io::Write,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use taktvale_gpu::{Class, Dimension, Sample, ShaderFeatures, Stages};
use windows::{
    Win32::{
        Graphics::{
            Direct3D::{Dxc::*, *},
            Direct3D12::*,
        },
        System::LibraryLoader::*,
    },
    core::{GUID, HRESULT, Interface as _, PCSTR, PCWSTR, s},
};

pub type Result<T> = std::result::Result<T, String>;
type Create = unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;

pub struct Compiler {
    utils: IDxcUtils,
    compiler: IDxcCompiler3,
    includes: IDxcIncludeHandler,
    validator: PathBuf,
    files: Vec<PathBuf>,
}

#[derive(Clone, Copy, Debug)]
pub struct Source<'a> {
    pub file: &'a Path,
    pub entry: &'a str,
    pub stage: Stages,
    pub needs: ShaderFeatures,
    pub defines: &'a [(&'a str, String)],
    pub folders: &'a [&'a Path],
}

pub struct Compiled {
    pub code: Vec<u8>,
    pub interface: Interface,
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}
fn text(e: windows::core::Error) -> String {
    e.to_string()
}
fn name(s: PCSTR) -> String {
    if s.is_null() {
        return String::new();
    }
    // SAFETY: A name in a reflection is a terminated string that lives as long
    // as the reflection, which every caller holds.
    unsafe { s.to_string() }.unwrap_or_default()
}

fn common(file: &Path, entry: &str, target: &str) -> Vec<Vec<u16>> {
    let flags = [
        "-E", entry, "-T", target, "-HV", "2021", "-WX", "-Ges", "-O3",
    ];
    let mut args = vec![wide(file)];
    args.extend(flags.map(wide));
    args
}
fn signed(code: &[u8]) -> Result<()> {
    if code.get(4..20).is_none_or(|sign| sign == [0; 16]) {
        return Err("the compiler did not sign the code".into());
    }
    Ok(())
}

// By the bit in `GetRequiresFlags`.
const REQUIRES: [&str; 29] = [
    "doubles",
    "early depth and stencil",
    "UAVs at every stage",
    "64 UAVs",
    "minimum precision",
    "double extensions of 11.1",
    "shader extensions of 11.1",
    "comparison filtering of level 9",
    "tiled resources",
    "a stencil reference",
    "inner coverage",
    "typed UAV loads of additional formats",
    "rasterizer ordered views",
    "viewport and array index from any shader",
    "wave operations",
    "64 bit integers",
    "a view id",
    "barycentrics",
    "native 16 bit operations",
    "a shading rate",
    "ray tracing tier 1.1",
    "sampler feedback",
    "64 bit atomics on typed resources",
    "64 bit atomics on shared memory",
    "derivatives in mesh shaders",
    "indexing the resource heap",
    "indexing the sampler heap",
    "wave matrices",
    "64 bit atomics on heap resources",
];

impl Compiler {
    pub(crate) fn files(&self) -> &[PathBuf] {
        &self.files
    }
    pub fn beside(dxc: &Path) -> Result<Self> {
        let folder = dxc.parent().ok_or("dxc has no folder")?;
        let load = |file: &str| {
            let path = folder.join(file);
            let long = wide(&path);
            // SAFETY: The path is terminated and outlives the call.
            unsafe { LoadLibraryExW(PCWSTR(long.as_ptr()), None, LOAD_WITH_ALTERED_SEARCH_PATH) }
                .map_err(|e| format!("{}: {e}", path.display()))
        };
        let mut files = vec![folder.join("dxcompiler.dll")];
        // Older releases sign through this library, newer ones on their own.
        if folder.join("dxil.dll").exists() {
            load("dxil.dll")?;
            files.push(folder.join("dxil.dll"))
        }
        let library = load("dxcompiler.dll")?;
        // SAFETY: The export has had this signature since its first release. The
        // library is never unloaded.
        unsafe {
            let create = GetProcAddress(library, s!("DxcCreateInstance"))
                .ok_or("dxcompiler.dll has no DxcCreateInstance")?;
            let create: Create = std::mem::transmute(create);
            let (mut utils, mut compiler) = (std::ptr::null_mut(), std::ptr::null_mut());
            create(&CLSID_DxcUtils, &IDxcUtils::IID, &mut utils)
                .ok()
                .map_err(text)?;
            create(&CLSID_DxcCompiler, &IDxcCompiler3::IID, &mut compiler)
                .ok()
                .map_err(text)?;
            let utils = IDxcUtils::from_raw(utils);
            let includes = utils.CreateDefaultIncludeHandler().map_err(text)?;
            Ok(Self {
                utils,
                compiler: IDxcCompiler3::from_raw(compiler),
                includes,
                validator: folder.join("spirv-val.exe"),
                files,
            })
        }
    }

    pub fn compile(&self, source: &Source, form: Form) -> Result<Compiled> {
        let short = source.needs.contains(ShaderFeatures::SHORT);
        let stage = match source.stage {
            Stages::VERTEX => "vs",
            Stages::FRAGMENT => "ps",
            Stages::COMPUTE => "cs",
            other => return Err(format!("{other:?} is no single stage")),
        };
        let target = format!("{stage}_6_{}", if short { 2 } else { 0 });
        let mut args = common(source.file, source.entry, &target);
        if short {
            args.push(wide("-enable-16bit-types"))
        }
        if form == Form::Spirv {
            let flags = [
                "-spirv",
                "-fspv-target-env=vulkan1.1",
                "-fspv-entrypoint-name=main",
                "-fvk-use-dx-layout",
                "-fvk-use-dx-position-w",
                "-fvk-support-nonzero-base-instance",
            ];
            args.extend(flags.map(wide));
            let classes = [
                (Class::B, 'b'),
                (Class::T, 't'),
                (Class::U, 'u'),
                (Class::S, 's'),
            ];
            for (class, letter) in classes {
                let by = class.shift().to_string();
                let flag = [format!("-fvk-{letter}-shift"), by, "all".into()];
                args.extend(flag.iter().map(wide))
            }
        }
        for (key, value) in source.defines {
            args.extend([wide("-D"), wide(format!("{key}={value}"))])
        }
        for folder in source.folders {
            args.extend([wide("-I"), wide(folder)])
        }
        let (code, found) = self.run(source.file, &args)?;
        let interface = if form == Form::Spirv {
            self.validate(&code)?;
            spirv::read(&code, source.stage)?
        } else {
            signed(&code)?;
            let found = found.ok_or("no reflection came out")?;
            self.reflect(&found, source.stage)?
        };
        declared(source.needs, interface.needs)?;
        Ok(Compiled { code, interface })
    }

    /// Code for calls that one backend makes outside of the contract. `target`
    /// is a profile of dxc such as `ms_6_5`, and `environment` what SPIR-V is
    /// made for, such as `vulkan1.1`. Nothing compares it with the program.
    pub fn plain(
        &self,
        file: &Path,
        entry: &str,
        target: &str,
        form: Form,
        environment: &str,
    ) -> Result<Vec<u8>> {
        let mut args = common(file, entry, target);
        if form == Form::Spirv {
            let made_for = format!("-fspv-target-env={environment}");
            let flags = ["-spirv", &made_for, "-fspv-entrypoint-name=main"];
            args.extend(flags.map(wide))
        }
        let (code, _) = self.run(file, &args)?;
        if form == Form::Dxil {
            signed(&code)?
        }
        Ok(code)
    }

    fn run(&self, file: &Path, args: &[Vec<u16>]) -> Result<(Vec<u8>, Option<Vec<u8>>)> {
        let bytes = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let args: Vec<PCWSTR> = args.iter().map(|a| PCWSTR(a.as_ptr())).collect();
        let input = DxcBuffer {
            Ptr: bytes.as_ptr().cast(),
            Size: bytes.len(),
            Encoding: DXC_CP_UTF8.0,
        };
        // SAFETY: The source and the arguments outlive the call. Every output is
        // owned by the interface that returned it.
        unsafe {
            let result: IDxcResult = self
                .compiler
                .Compile(&input, Some(&args), &self.includes)
                .map_err(text)?;
            let output = |kind| {
                let (mut file, mut blob) = (None, None::<IDxcBlob>);
                result.GetOutput(kind, &mut file, &mut blob).ok()?;
                let blob = blob?;
                let start = blob.GetBufferPointer().cast::<u8>();
                let size = blob.GetBufferSize();
                (size > 0).then(|| std::slice::from_raw_parts(start, size).to_vec())
            };
            if result.GetStatus().map_err(text)?.is_err() {
                let why = output(DXC_OUT_ERRORS).unwrap_or_default();
                return Err(String::from_utf8_lossy(&why)
                    .trim_end_matches('\0')
                    .to_owned());
            }
            let code = output(DXC_OUT_OBJECT).ok_or("no code came out")?;
            Ok((code, output(DXC_OUT_REFLECTION)))
        }
    }

    fn validate(&self, code: &[u8]) -> Result<()> {
        let place = |e: std::io::Error| format!("{}: {e}", self.validator.display());
        let mut child = Command::new(&self.validator)
            .args(["--target-env", "vulkan1.1", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(place)?;
        let mut to = child.stdin.take().ok_or("the validator does not listen")?;
        to.write_all(code).map_err(place)?;
        drop(to);
        let said = child.wait_with_output().map_err(place)?;
        if said.status.success() {
            return Ok(());
        }
        let text = [said.stdout, said.stderr].concat();
        Err(format!("spirv-val: {}", String::from_utf8_lossy(&text)))
    }

    fn reflect(&self, bytes: &[u8], stage: Stages) -> Result<Interface> {
        let data = DxcBuffer {
            Ptr: bytes.as_ptr().cast(),
            Size: bytes.len(),
            Encoding: 0,
        };
        let mut out = Interface::default();
        // SAFETY: Every description is written by the reflection before it is
        // read, and all of its parts live as long as `r`.
        unsafe {
            let mut r = std::ptr::null_mut();
            let kind = &ID3D12ShaderReflection::IID;
            self.utils
                .CreateReflection(&data, kind, &mut r)
                .map_err(text)?;
            let r = ID3D12ShaderReflection::from_raw(r);
            let mut desc = D3D12_SHADER_DESC::default();
            r.GetDesc(&mut desc).map_err(text)?;
            for i in 0..desc.BoundResources {
                let mut b = D3D12_SHADER_INPUT_BIND_DESC::default();
                r.GetResourceBindingDesc(i, &mut b).map_err(text)?;
                out.resources.push(resource(&r, &b)?)
            }
            for i in 0..desc.InputParameters {
                let mut p = D3D12_SIGNATURE_PARAMETER_DESC::default();
                r.GetInputParameterDesc(i, &mut p).map_err(text)?;
                if stage == Stages::VERTEX && p.SystemValueType == D3D_NAME_UNDEFINED {
                    out.inputs.push(Input {
                        semantic: name(p.SemanticName),
                        index: p.SemanticIndex,
                        integer: p.ComponentType != D3D_REGISTER_COMPONENT_FLOAT32,
                        components: p.Mask.count_ones(),
                    })
                }
            }
            for i in 0..desc.OutputParameters {
                let mut p = D3D12_SIGNATURE_PARAMETER_DESC::default();
                r.GetOutputParameterDesc(i, &mut p).map_err(text)?;
                out.targets +=
                    u32::from(stage == Stages::FRAGMENT && p.SystemValueType == D3D_NAME_TARGET)
            }
            if stage == Stages::COMPUTE {
                let mut size = [0; 3];
                let [x, y, z] = &mut size;
                r.GetThreadGroupSize(Some(x), Some(y), Some(z));
                out.group_size = size
            }
            let typed = D3D_SHADER_REQUIRES_TYPED_UAV_LOAD_ADDITIONAL_FORMATS as u64;
            let flags = r.GetRequiresFlags();
            out.reads_written = flags & typed != 0;
            let own = [
                (D3D_SHADER_REQUIRES_WAVE_OPS, ShaderFeatures::SUBGROUPS),
                (D3D_SHADER_REQUIRES_NATIVE_16BIT_OPS, ShaderFeatures::SHORT),
                (D3D_SHADER_REQUIRES_INT64_OPS, ShaderFeatures::LONG),
            ];
            let mut rest = flags & !typed;
            for (bit, feature) in own {
                if flags & bit as u64 != 0 {
                    out.needs |= feature;
                    rest &= !(bit as u64)
                }
            }
            for bit in (0..64).filter(|b| rest >> b & 1 == 1) {
                let name = REQUIRES.get(bit).map(|r| r.to_string());
                out.requires
                    .push(name.unwrap_or_else(|| format!("the optional feature {bit}")))
            }
        }
        Ok(out)
    }
}

/// # Safety
/// `b` came from `r`.
unsafe fn resource(r: &ID3D12ShaderReflection, b: &D3D12_SHADER_INPUT_BIND_DESC) -> Result<Found> {
    let dimension = match b.Dimension {
        D3D_SRV_DIMENSION_TEXTURE2D => Some(Dimension::D2),
        D3D_SRV_DIMENSION_TEXTURE2DARRAY => Some(Dimension::D2Array),
        D3D_SRV_DIMENSION_TEXTURECUBE => Some(Dimension::Cube),
        D3D_SRV_DIMENSION_TEXTURECUBEARRAY => Some(Dimension::CubeArray),
        D3D_SRV_DIMENSION_TEXTURE3D => Some(Dimension::D3),
        _ => None,
    };
    let sample = match b.ReturnType {
        D3D_RETURN_TYPE_FLOAT | D3D_RETURN_TYPE_UNORM | D3D_RETURN_TYPE_SNORM => {
            Some(Sample::Float)
        }
        D3D_RETURN_TYPE_UINT => Some(Sample::Uint),
        D3D_RETURN_TYPE_SINT => Some(Sample::Sint),
        _ => None,
    };
    let mut fields = vec![];
    let mut bytes = 0;
    if [
        D3D_SIT_CBUFFER,
        D3D_SIT_STRUCTURED,
        D3D_SIT_UAV_RWSTRUCTURED,
    ]
    .contains(&b.Type)
    {
        // SAFETY: As for the caller. A missing part is `None` or an error.
        unsafe {
            let buffer = r
                .GetConstantBufferByName(b.Name)
                .ok_or("a buffer without a layout")?;
            let mut desc = D3D12_SHADER_BUFFER_DESC::default();
            buffer.GetDesc(&mut desc).map_err(text)?;
            bytes = desc.Size;
            let whole = buffer.GetVariableByIndex(0).and_then(|v| v.GetType());
            if let Some(whole) = whole {
                let mut t = D3D12_SHADER_TYPE_DESC::default();
                whole.GetDesc(&mut t).map_err(text)?;
                for i in 0..t.Members {
                    let member = whole
                        .GetMemberTypeByIndex(i)
                        .ok_or("a member without a type")?;
                    let mut m = D3D12_SHADER_TYPE_DESC::default();
                    member.GetDesc(&mut m).map_err(text)?;
                    let size = 4 * m.Rows * m.Columns * m.Elements.max(1);
                    fields.push((name(whole.GetMemberTypeName(i)), m.Offset, size))
                }
            }
        }
    }
    let what = match b.Type {
        D3D_SIT_CBUFFER => What::Constant { bytes },
        D3D_SIT_STRUCTURED => What::Storage {
            stride: b.NumSamples,
        },
        D3D_SIT_UAV_RWSTRUCTURED => What::StorageWrite {
            stride: b.NumSamples,
        },
        D3D_SIT_TEXTURE => What::Sampled { dimension, sample },
        D3D_SIT_UAV_RWTYPED => What::TextureWrite {
            dimension,
            sample,
            format: None,
            read: false,
        },
        D3D_SIT_SAMPLER => What::Sampler {
            compare: b.uFlags & D3D_SIF_COMPARISON_SAMPLER.0 as u32 != 0,
        },
        _ => What::Other,
    };
    Ok(Found {
        name: name(b.Name),
        register: b.BindPoint,
        space: b.Space,
        count: b.BindCount,
        what,
        fields,
    })
}

fn declared(says: ShaderFeatures, needs: ShaderFeatures) -> Result<()> {
    let (more, less) = (needs.without(says), says.without(needs));
    if !more.is_empty() {
        return Err(format!("it needs {more:?} and does not declare it"));
    }
    if !less.is_empty() {
        return Err(format!("it declares {less:?} and does not need it"));
    }
    Ok(())
}
