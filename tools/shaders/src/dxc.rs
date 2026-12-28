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
use taktvale_gpu::{Class, Dimension, Sample, Stages};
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
}

#[derive(Clone, Copy, Debug)]
pub struct Source<'a> {
    pub file: &'a Path,
    pub entry: &'a str,
    pub stage: Stages,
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

impl Compiler {
    pub fn beside(dxc: &Path) -> Result<Self> {
        let folder = dxc.parent().ok_or("dxc has no folder")?;
        let load = |file: &str| {
            let path = folder.join(file);
            let long = wide(&path);
            // SAFETY: The path is terminated and outlives the call.
            unsafe { LoadLibraryExW(PCWSTR(long.as_ptr()), None, LOAD_WITH_ALTERED_SEARCH_PATH) }
                .map_err(|e| format!("{}: {e}", path.display()))
        };
        // Older releases sign through this library, newer ones on their own.
        if folder.join("dxil.dll").exists() {
            load("dxil.dll")?;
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
            })
        }
    }

    pub fn compile(&self, source: &Source, form: Form) -> Result<Compiled> {
        let bytes =
            std::fs::read(source.file).map_err(|e| format!("{}: {e}", source.file.display()))?;
        let profile = match source.stage {
            Stages::VERTEX => "vs_6_0",
            Stages::FRAGMENT => "ps_6_0",
            Stages::COMPUTE => "cs_6_0",
            other => return Err(format!("{other:?} is no single stage")),
        };
        let mut args = vec![wide(source.file)];
        for a in [
            "-E",
            source.entry,
            "-T",
            profile,
            "-HV",
            "2021",
            "-WX",
            "-Ges",
            "-O3",
        ] {
            args.push(wide(a))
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
            if form == Form::Spirv {
                self.validate(&code)?;
                let interface = spirv::read(&code, source.stage)?;
                return Ok(Compiled { code, interface });
            }
            if code.get(4..20).is_none_or(|sign| sign == [0; 16]) {
                return Err("the compiler did not sign the code".into());
            }
            let found = output(DXC_OUT_REFLECTION).ok_or("no reflection came out")?;
            let interface = self.reflect(&found, source.stage)?;
            Ok(Compiled { code, interface })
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
            let flags = r.GetRequiresFlags();
            if flags != 0 {
                out.requires
                    .push(format!("the optional features {flags:#x}"))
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
        D3D_RETURN_TYPE_FLOAT => Some(Sample::Float),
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
