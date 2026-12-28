use taktvale_gpu::*;

pub fn buffer(
    loader: &mut impl Loader,
    name: &str,
    uses: BufferUse,
    after: Access,
    bytes: &[u8],
) -> Result<NewBuffer> {
    let desc = BufferDesc {
        name,
        size: bytes.len() as u64,
        uses: uses | BufferUse::COPY_TARGET,
    };
    let new = loader.create_buffer(&desc, after)?;
    loader.write_buffer(new, 0, bytes)?;
    Ok(new)
}

/// `images` gives the first `mips` mips.
pub fn texture<'a>(
    loader: &mut impl Loader,
    desc: &TextureDesc,
    after: Access,
    mips: u32,
    mut images: impl FnMut(u32, u32) -> &'a [u8],
) -> Result<NewTexture> {
    let texture = loader.create_texture(
        &TextureDesc {
            uses: desc.uses | TextureUse::COPY_TARGET,
            ..*desc
        },
        after,
    )?;
    for mip in 0..mips {
        let size = desc.mip_size(mip);
        for layer in 0..desc.slices(mip) {
            let to = NewPart {
                texture,
                mip,
                layer,
                origin: [0, 0],
            };
            loader.write_texture(to, size, desc.format.row_bytes(size[0]), images(mip, layer))?
        }
    }
    Ok(texture)
}
