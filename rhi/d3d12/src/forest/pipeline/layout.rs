use super::{Pass, TileFilter};
use anyhow::{Context, Result};
use std::slice;
use windows::Win32::Graphics::{Direct3D::ID3DBlob, Direct3D12::*};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Register {
    pub(crate) space: u32,
    pub(crate) register: u32,
}

const fn r(space: u32, register: u32) -> Register {
    Register { space, register }
}

#[derive(Clone)]
pub(crate) struct Bindings {
    pub(crate) camera: Option<u32>,
    pub(crate) material: Option<u32>,
    pub(crate) previous: Option<u32>,
    pub(crate) srv_table: u32,
    pub(crate) srvs: &'static [Register],
    pub(crate) uav_table: Option<u32>,
    pub(crate) uavs: &'static [Register],
    samplers: &'static [u32],
    camera_register: Register,
}

impl Bindings {
    pub(crate) fn for_pass(pass: Pass) -> Self {
        use Pass::*;
        // Union of the live vertex and pixel registers, ordered exactly as
        // descriptors must be written to each table.
        let (srvs, samplers): (&'static [Register], &'static [u32]) = match pass {
            // Both paths bind the same table. Only cutouts sample the second SRV.
            Shadow | SolidShadow => (const { &[r(0, 25), r(1, 0)] }, &[2, 26]),
            BounceSource => (const { &[r(0, 3), r(0, 5), r(0, 7), r(1, 0)] }, &[2, 4, 6]),
            Gather => (const { &[r(2, 0)] }, &[6]),
            ReturnLight => (const { &[r(0, 5), r(2, 0)] }, &[6]),
            TrackProps | TrackPlants | TrackTerrain => (
                const {
                    &[
                        r(0, 1),
                        r(0, 3),
                        r(0, 5),
                        r(0, 7),
                        r(0, 25),
                        r(1, 0),
                        r(1, 1),
                        r(1, 2),
                        r(2, 0),
                        r(0, 30),
                    ]
                },
                &[2, 4, 6, 26],
            ),
            Scene | Reflection | Terrain | TerrainMirror | Plants | PlantsMirror => (
                const {
                    &[
                        r(0, 1),
                        r(0, 3),
                        r(0, 5),
                        r(0, 7),
                        r(0, 25),
                        r(1, 0),
                        r(1, 1),
                        r(1, 2),
                        r(2, 0),
                    ]
                },
                &[2, 4, 6, 26],
            ),
            Sky | ReflectionSky => (const { &[r(0, 1)] }, &[6]),
            SimulateEffects => (const { &[r(0, 25), r(0, 27)] }, &[26]),
            Embers => (const { &[r(0, 29), r(1, 5)] }, &[]),
            SpriteColour => (const { &[r(0, 29)] }, &[]),
            Accumulate => (const { &[r(1, 4), r(1, 5), r(2, 1), r(2, 3)] }, &[]),
            Scatter => (const { &[r(0, 3), r(1, 4), r(1, 5)] }, &[4, 6]),
            Finish | Film => (
                const { &[r(0, 1), r(0, 3), r(1, 4), r(1, 5), r(1, 6), r(1, 7)] },
                &[4, 6],
            ),
            Focus => (const { &[r(1, 4), r(1, 5)] }, &[6]),
        };
        let camera = (pass != ReturnLight).then_some(0);
        let material = matches!(
            pass,
            Shadow
                | SolidShadow
                | Scene
                | Reflection
                | Terrain
                | TerrainMirror
                | Plants
                | PlantsMirror
                | TrackProps
                | TrackPlants
                | TrackTerrain
        )
        .then_some(1);
        let previous = matches!(pass, TrackProps | TrackPlants).then_some(2);
        let srv_table = u32::from(camera.is_some())
            + u32::from(material.is_some())
            + u32::from(previous.is_some());
        let uavs: &'static [Register] = if pass == SimulateEffects {
            const { &[r(0, 28)] }
        } else {
            &[]
        };
        Self {
            camera,
            material,
            previous,
            srv_table,
            srvs,
            uav_table: (!uavs.is_empty()).then_some(srv_table + 1),
            uavs,
            samplers,
            camera_register: if pass == Accumulate { r(2, 2) } else { r(0, 0) },
        }
    }
}

fn descriptor(register: Register) -> D3D12_ROOT_PARAMETER {
    D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_CBV,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            Descriptor: D3D12_ROOT_DESCRIPTOR {
                ShaderRegister: register.register,
                RegisterSpace: register.space,
            },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    }
}

fn ranges(
    registers: &[Register],
    kind: D3D12_DESCRIPTOR_RANGE_TYPE,
) -> Vec<D3D12_DESCRIPTOR_RANGE> {
    registers
        .iter()
        .enumerate()
        .map(|(offset, register)| D3D12_DESCRIPTOR_RANGE {
            RangeType: kind,
            NumDescriptors: 1,
            BaseShaderRegister: register.register,
            RegisterSpace: register.space,
            OffsetInDescriptorsFromTableStart: offset as u32,
        })
        .collect()
}

fn table(ranges: &[D3D12_DESCRIPTOR_RANGE]) -> D3D12_ROOT_PARAMETER {
    D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                NumDescriptorRanges: ranges.len() as u32,
                pDescriptorRanges: ranges.as_ptr(),
            },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    }
}

fn sampler(register: u32, tile: TileFilter) -> D3D12_STATIC_SAMPLER_DESC {
    let clamp = D3D12_TEXTURE_ADDRESS_MODE_CLAMP;
    let wrap = D3D12_TEXTURE_ADDRESS_MODE_WRAP;
    let linear = D3D12_FILTER_MIN_MAG_MIP_LINEAR;
    let comparison = D3D12_COMPARISON_FUNC_LESS_EQUAL;
    let (filter, address, compare) = match register {
        2 => (
            if tile.anisotropy > 1 {
                D3D12_FILTER_ANISOTROPIC
            } else {
                linear
            },
            wrap,
            D3D12_COMPARISON_FUNC_ALWAYS,
        ),
        4 => (
            D3D12_FILTER_COMPARISON_MIN_MAG_LINEAR_MIP_POINT,
            clamp,
            comparison,
        ),
        6 => (linear, clamp, D3D12_COMPARISON_FUNC_ALWAYS),
        26 => (
            D3D12_FILTER_MIN_MAG_LINEAR_MIP_POINT,
            clamp,
            D3D12_COMPARISON_FUNC_ALWAYS,
        ),
        _ => unreachable!("unknown woodland sampler"),
    };
    D3D12_STATIC_SAMPLER_DESC {
        Filter: filter,
        AddressU: address,
        AddressV: address,
        AddressW: clamp,
        MipLODBias: if register == 2 { tile.mip_bias } else { 0.0 },
        MaxAnisotropy: if register == 2 { tile.anisotropy } else { 1 },
        ComparisonFunc: compare,
        BorderColor: D3D12_STATIC_BORDER_COLOR_TRANSPARENT_BLACK,
        MinLOD: 0.0,
        MaxLOD: 32.0,
        ShaderRegister: register,
        RegisterSpace: 0,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    }
}

fn blob_bytes(blob: &ID3DBlob) -> &[u8] {
    // SAFETY: The blob owns its buffer and reports its size. The byte slice
    // cannot outlive the borrowed blob.
    unsafe {
        let size = blob.GetBufferSize();
        if size == 0 {
            return &[];
        }
        slice::from_raw_parts(blob.GetBufferPointer().cast(), size)
    }
}

fn serialize(bindings: &Bindings, tile: TileFilter, input_layout: bool) -> Result<ID3DBlob> {
    let srv_ranges = ranges(bindings.srvs, D3D12_DESCRIPTOR_RANGE_TYPE_SRV);
    let uav_ranges = ranges(bindings.uavs, D3D12_DESCRIPTOR_RANGE_TYPE_UAV);
    let samplers: Vec<_> = bindings
        .samplers
        .iter()
        .map(|&reg| sampler(reg, tile))
        .collect();

    let mut params = Vec::with_capacity(4);
    if bindings.camera.is_some() {
        params.push(descriptor(bindings.camera_register));
    }
    if bindings.material.is_some() {
        params.push(descriptor(r(1, 3)));
    }
    if bindings.previous.is_some() {
        params.push(descriptor(r(2, 2)));
    }
    params.push(table(&srv_ranges));
    if bindings.uav_table.is_some() {
        params.push(table(&uav_ranges));
    }
    let desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: params.len() as u32,
        pParameters: params.as_ptr(),
        NumStaticSamplers: samplers.len() as u32,
        pStaticSamplers: if samplers.is_empty() {
            std::ptr::null()
        } else {
            samplers.as_ptr()
        },
        Flags: if input_layout {
            D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT
        } else {
            D3D12_ROOT_SIGNATURE_FLAG_NONE
        },
    };
    let mut signature = None;
    let mut diagnostics = None;
    // SAFETY: All descriptor lists and their backing arrays outlive this
    // synchronous serializer, and the blob out-pointers are writable.
    unsafe {
        D3D12SerializeRootSignature(
            &desc,
            D3D_ROOT_SIGNATURE_VERSION_1_0,
            &mut signature,
            Some(&mut diagnostics),
        )
    }
    .with_context(|| {
        diagnostics
            .as_ref()
            .map(|blob| {
                String::from_utf8_lossy(blob_bytes(blob))
                    .trim_end_matches('\0')
                    .to_owned()
            })
            .unwrap_or_else(|| "serialize forest root signature".to_owned())
    })?;
    signature.context("root signature serializer returned no bytecode")
}

pub(super) fn create(
    device: &ID3D12Device,
    bindings: &Bindings,
    tile: TileFilter,
    input_layout: bool,
) -> Result<ID3D12RootSignature> {
    let signature = serialize(bindings, tile, input_layout)?;
    // SAFETY: The serialized blob remains alive while the device consumes it.
    unsafe { device.CreateRootSignature(0, blob_bytes(&signature)) }
        .context("create forest root signature")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_cutout_tile_uses_the_near_sun_bias() {
        let tile = crate::forest::SUN_CUTOUTS[0].1;
        let cutout = sampler(2, tile);
        assert!(cutout.Filter == D3D12_FILTER_ANISOTROPIC);
        assert_eq!(cutout.MaxAnisotropy, 2);
        assert_eq!(cutout.MipLODBias, -0.125);
        for register in [4, 6, 26] {
            let other = sampler(register, tile);
            assert_eq!(other.MaxAnisotropy, 1);
            assert_eq!(other.MipLODBias, 0.0);
        }
        let far = sampler(2, crate::forest::SUN_CUTOUTS[1].1);
        assert_eq!(far.MaxAnisotropy, 2);
        assert_eq!(far.MipLODBias, 0.0);
        let material = sampler(2, TileFilter::unbiased(8));
        assert_eq!(material.MaxAnisotropy, 8);
        assert_eq!(material.MipLODBias, 0.0);
    }

    #[test]
    fn depth_only_shares_the_cutout_table_but_omits_the_pixel_shader() {
        let opaque = Bindings::for_pass(Pass::SolidShadow);
        let masked = Bindings::for_pass(Pass::Shadow);
        assert_eq!(opaque.srvs, masked.srvs);
        assert_eq!(opaque.samplers, masked.samplers);
        assert_eq!(opaque.camera, masked.camera);
        assert_eq!(opaque.material, masked.material);
        assert_eq!(opaque.srv_table, masked.srv_table);
        let solid = Pass::SolidShadow.draw(Default::default()).unwrap();
        let alpha = Pass::Shadow.draw(Default::default()).unwrap();
        assert_eq!(solid.pixel, None);
        assert_eq!(alpha.pixel, Some("occlude"));
        assert_eq!(solid.vertex, alpha.vertex);
        assert!(solid.depth == alpha.depth && solid.samples == alpha.samples);
    }

    #[test]
    fn history_tables_extend_the_scene_without_shifting_mirror_descriptors() -> Result<()> {
        let mirror = Bindings::for_pass(Pass::Reflection);
        for pass in [Pass::TrackTerrain, Pass::TrackPlants, Pass::TrackProps] {
            let b = Bindings::for_pass(pass);
            assert_eq!(b.camera, Some(0));
            assert_eq!(b.material, Some(1));
            assert_eq!(b.previous, (pass != Pass::TrackTerrain).then_some(2));
            assert_eq!(b.srv_table, if b.previous.is_some() { 3 } else { 2 });
            assert_eq!(b.srvs.split_last(), Some((&r(0, 30), mirror.srvs)));
            serialize(&b, TileFilter::unbiased(8), true)?;
        }
        let post = Bindings::for_pass(Pass::Accumulate);
        assert_eq!(post.camera_register, r(2, 2));
        assert_eq!(post.srv_table, 1);
        assert_eq!(post.srvs, &[r(1, 4), r(1, 5), r(2, 1), r(2, 3)]);
        serialize(&post, TileFilter::unbiased(2), false)?;
        Ok(())
    }
}
