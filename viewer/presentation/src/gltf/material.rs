//! Opaque base colour in texture space, converted to linear light by the stage.
use super::{
    Image,
    data::{Data, default_num, fields, floats, id, list},
};
use anyhow::{Context, Result, ensure};
use std::io::Cursor;

#[derive(Clone, Copy)]
pub(super) struct Material {
    pub image: usize,
    pub factor: [f32; 3],
    pub double_sided: bool,
}

fn decode(bytes: &[u8], budget: &mut usize) -> Result<Image> {
    let mut input = Cursor::new(bytes);
    let mut decoder = png::Decoder::new(&mut input);
    decoder.set_limits(png::Limits { bytes: 64 << 20 });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder.read_info()?;
    let (w, h) = reader.info().size();
    ensure!(
        (1..=4096).contains(&w)
            && (1..=4096).contains(&h)
            && reader.info().animation_control.is_none(),
        "Invalid base colour dimensions or animated PNG"
    );
    let len = (w * h * 4) as usize;
    *budget = budget
        .checked_sub(len)
        .context("Decoded textures exceed 64 MiB")?;
    ensure!(
        reader.output_color_type() == (png::ColorType::Rgba, png::BitDepth::Eight)
            && reader.output_buffer_size() == Some(len),
        "Expected 8-bit RGB or RGBA PNG"
    );
    let mut rgba = vec![0; len];
    ensure!(
        reader.next_frame(&mut rgba)?.buffer_size() == len,
        "Short PNG frame"
    );
    reader.finish()?;
    ensure!(
        input.position() == bytes.len() as u64,
        "Trailing bytes after PNG"
    );
    Ok(Image { size: [w, h], rgba })
}

pub(super) fn read(data: &Data<'_>) -> Result<(Vec<Image>, Vec<Material>)> {
    let root = &data.root;
    let mut images = Vec::new();
    let mut remaining = 64usize << 20;
    let mut encoded = 64usize << 20;
    for (i, image) in list(root, "images", 64)?.iter().enumerate() {
        fields(image, &["bufferView", "mimeType"])?;
        ensure!(image["mimeType"] == "image/png", "Expected embedded PNG");
        let bytes = data.image(&image["bufferView"])?;
        encoded = encoded
            .checked_sub(bytes.len())
            .context("Encoded textures exceed 64 MiB")?;
        images.push(decode(bytes, &mut remaining).with_context(|| format!("Image {i}"))?);
    }
    let samplers = list(root, "samplers", 64)?;
    for sampler in samplers {
        fields(sampler, &["magFilter", "minFilter", "wrapS", "wrapT"])?;
        ensure!(
            default_num(sampler, "magFilter", 9729)? == 9729
                && matches!(default_num(sampler, "minFilter", 9729)?, 9729 | 9985 | 9987)
                && default_num(sampler, "wrapS", 10497)? == 10497
                && default_num(sampler, "wrapT", 10497)? == 10497,
            "Expected linear filtering and repeat wrapping"
        );
    }
    let mut textures = Vec::new();
    for texture in list(root, "textures", 64)? {
        fields(texture, &["sampler", "source"])?;
        if let Some(sampler) = texture.get("sampler") {
            id(sampler, samplers.len())?;
        }
        textures.push(id(&texture["source"], images.len())?);
    }
    let mut materials = Vec::new();
    for m in list(root, "materials", 128)? {
        fields(
            m,
            &[
                "pbrMetallicRoughness",
                "doubleSided",
                "alphaMode",
                "emissiveFactor",
            ],
        )?;
        ensure!(
            m.get("alphaMode").is_none_or(|mode| mode == "OPAQUE")
                && m.get("emissiveFactor")
                    .map(floats)
                    .transpose()?
                    .unwrap_or([0.; 3])
                    == [0.; 3],
            "Only opaque non-emissive materials are supported"
        );
        let pbr = &m["pbrMetallicRoughness"];
        fields(
            pbr,
            &[
                "baseColorTexture",
                "baseColorFactor",
                "metallicFactor",
                "roughnessFactor",
            ],
        )?;
        for key in ["metallicFactor", "roughnessFactor"] {
            ensure!(
                pbr.get(key)
                    .is_none_or(|v| v.as_f64().is_some_and(|n| (0.0..=1.).contains(&n))),
                "Invalid {key}"
            );
        }
        let color = &pbr["baseColorTexture"];
        fields(color, &["index", "texCoord"])?;
        ensure!(
            default_num(color, "texCoord", 0)? == 0,
            "Expected TEXCOORD_0"
        );
        let image = textures[id(&color["index"], textures.len())?];
        let [r, g, b, a] = pbr
            .get("baseColorFactor")
            .map(floats)
            .transpose()?
            .unwrap_or([1.; 4]);
        ensure!(
            [r, g, b, a].iter().all(|n| (0.0..=1.).contains(n)),
            "Invalid base colour factor"
        );
        let double_sided = match m.get("doubleSided") {
            None => false,
            Some(v) => v.as_bool().context("Expected doubleSided flag")?,
        };
        materials.push(Material {
            image,
            factor: [r, g, b],
            double_sided,
        });
    }
    Ok((images, materials))
}
