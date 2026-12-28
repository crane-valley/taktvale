//! One JSON chunk and one embedded buffer. Check the final byte of every
//! accessor before letting a reader walk it, including interleaved layouts.
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;

pub(super) const BYTE: u32 = 5121;
pub(super) const SHORT: u32 = 5123;
pub(super) const UINT: u32 = 5125;
pub(super) const FLOAT: u32 = 5126;

pub(super) fn fields(value: &Value, allowed: &[&str]) -> Result<()> {
    for key in value.as_object().context("Expected a glTF object")?.keys() {
        ensure!(
            allowed.contains(&key.as_str())
                || key == "extras"
                || (key == "name" && value[key].is_string()),
            "Unsupported glTF field {key}"
        );
    }
    Ok(())
}

pub(super) fn list<'a>(v: &'a Value, key: &str, max: usize) -> Result<&'a [Value]> {
    let Some(a) = v.get(key) else { return Ok(&[]) };
    let values = a
        .as_array()
        .with_context(|| format!("Expected array {key}"))?;
    ensure!((1..=max).contains(&values.len()), "Invalid {key} count");
    Ok(values)
}

pub(super) fn one<'a>(v: &'a Value, key: &str) -> Result<&'a Value> {
    list(v, key, 1)?
        .first()
        .with_context(|| format!("Expected one {key} entry"))
}

pub(super) fn number(v: &Value) -> Result<usize> {
    usize::try_from(v.as_u64().context("Expected nonnegative integer")?).context("Integer overflow")
}

pub(super) fn id(v: &Value, limit: usize) -> Result<usize> {
    let index = number(v)?;
    ensure!(index < limit, "glTF index {index} out of range");
    Ok(index)
}

pub(super) fn default_num(v: &Value, key: &str, fallback: usize) -> Result<usize> {
    Ok(v.get(key).map(number).transpose()?.unwrap_or(fallback))
}

pub(super) fn floats<const N: usize>(v: &Value) -> Result<[f32; N]> {
    let a = v.as_array().context("Expected an array of numbers")?;
    ensure!(a.len() == N, "Expected {N} numbers");
    let mut result = [0.; N];
    for (out, x) in result.iter_mut().zip(a) {
        *out = x.as_f64().context("Expected a number")? as f32;
        ensure!(out.is_finite(), "Non-finite value");
    }
    Ok(result)
}

fn word(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[..4].try_into().expect("checked four bytes"))
}

fn chunk<'a>(bytes: &mut &'a [u8], kind: &[u8; 4]) -> Result<&'a [u8]> {
    let (head, rest) = bytes.split_at_checked(8).context("Short GLB chunk")?;
    let len = word(head) as usize;
    ensure!(
        head[4..] == *kind && len.is_multiple_of(4),
        "Invalid GLB chunk type or alignment"
    );
    let (data, tail) = rest.split_at_checked(len).context("Truncated GLB chunk")?;
    *bytes = tail;
    Ok(data)
}

struct View<'a> {
    bytes: &'a [u8],
    offset: usize,
    stride: Option<usize>,
    target: Option<usize>,
    accessors: usize,
}

pub(super) struct Accessor<'a> {
    pub count: usize,
    pub component: u32,
    pub normalized: bool,
    lanes: usize,
    bytes: &'a [u8],
    stride: usize,
    size: usize,
    packed: bool,
    vertex: bool,
    index: bool,
}

impl<'a> Accessor<'a> {
    fn read(a: &Value, views: &[View<'a>]) -> Result<Self> {
        fields(
            a,
            &[
                "bufferView",
                "byteOffset",
                "componentType",
                "normalized",
                "count",
                "type",
                "min",
                "max",
            ],
        )?;
        let view = &views[id(&a["bufferView"], views.len())?];
        let offset = default_num(a, "byteOffset", 0)?;
        let count = number(&a["count"])?;
        let component = u32::try_from(number(&a["componentType"])?)?;
        let size = match component {
            BYTE => 1,
            SHORT => 2,
            UINT | FLOAT => 4,
            _ => bail!("Unsupported component type"),
        };
        let lanes = match a["type"].as_str() {
            Some("SCALAR") => 1,
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            Some("VEC4") => 4,
            Some("MAT4") if component == FLOAT => 16,
            _ => bail!("Unsupported accessor shape"),
        };
        let normalized = match a.get("normalized") {
            None => false,
            Some(v) => v.as_bool().context("Invalid normalized flag")?,
        };
        ensure!(
            !normalized || matches!(component, BYTE | SHORT),
            "Invalid normalized component"
        );
        let stride = view.stride.unwrap_or(size * lanes);
        ensure!(
            count != 0
                && stride >= size * lanes
                && offset.is_multiple_of(size)
                && view.offset.is_multiple_of(size),
            "Invalid accessor alignment or count"
        );
        let len = (count - 1)
            .checked_mul(stride)
            .and_then(|n| n.checked_add(lanes * size))
            .context("Accessor overflow")?;
        let bytes = view
            .bytes
            .get(offset..)
            .and_then(|b| b.get(..len))
            .context("Accessor exceeds view")?;
        Ok(Self {
            count,
            component,
            normalized,
            lanes,
            bytes,
            stride,
            size,
            packed: view.stride.is_none() && view.target.is_none(),
            vertex: view.target != Some(34963)
                && (view.accessors == 1 || view.stride.is_some())
                && offset.is_multiple_of(4)
                && stride.is_multiple_of(4),
            index: view.target != Some(34962) && view.stride.is_none(),
        })
    }

    pub fn attribute(&self, count: usize) -> Result<()> {
        ensure!(
            self.vertex && self.count == count,
            "Invalid vertex count, stride or alignment"
        );
        Ok(())
    }

    pub fn indices(&self) -> Result<()> {
        ensure!(
            self.index && !self.normalized && self.component != FLOAT,
            "Invalid index accessor"
        );
        Ok(())
    }

    pub fn packed(&self) -> Result<()> {
        ensure!(
            self.packed && self.component == FLOAT,
            "Expected packed floats"
        );
        Ok(())
    }

    fn raw(&self, i: usize, lane: usize) -> u32 {
        let b = &self.bytes[i * self.stride + lane * self.size..];
        match self.component {
            BYTE => b[0].into(),
            SHORT => u16::from_le_bytes([b[0], b[1]]).into(),
            _ => word(b),
        }
    }

    pub fn integers<const N: usize>(&self, i: usize) -> Result<[u32; N]> {
        ensure!(
            i < self.count && N == self.lanes && self.component != FLOAT && !self.normalized,
            "Expected {N} unsigned components"
        );
        Ok(std::array::from_fn(|j| self.raw(i, j)))
    }

    pub fn values<const N: usize>(&self, i: usize) -> Result<[f32; N]> {
        ensure!(
            i < self.count && N == self.lanes && (self.component == FLOAT || self.normalized),
            "Expected {N} float or normalized components"
        );
        let values = std::array::from_fn(|j| {
            let v = self.raw(i, j);
            match self.component {
                BYTE => v as f32 / 255.,
                SHORT => v as f32 / 65535.,
                _ => f32::from_bits(v),
            }
        });
        ensure!(
            values.iter().all(|v| v.is_finite()),
            "Non-finite accessor value"
        );
        Ok(values)
    }
}

pub(super) struct Data<'a> {
    pub root: Value,
    views: Vec<View<'a>>,
    accessors: Vec<Accessor<'a>>,
}

impl<'a> Data<'a> {
    pub fn read(bytes: &'a [u8]) -> Result<Self> {
        ensure!(
            (12..=64 << 20).contains(&bytes.len())
                && &bytes[..4] == b"glTF"
                && word(&bytes[4..]) == 2
                && word(&bytes[8..]) as usize == bytes.len(),
            "Invalid GLB 2 header or size"
        );
        let mut rest = &bytes[12..];
        let json = chunk(&mut rest, b"JSON")?;
        ensure!(json.len() <= 1 << 20, "GLB JSON exceeds 1 MiB");
        let mut bin = chunk(&mut rest, b"BIN\0")?;
        ensure!(rest.is_empty(), "Trailing GLB data");
        let root = super::json::read(json)?;
        fields(
            &root,
            &[
                "asset",
                "scene",
                "scenes",
                "nodes",
                "meshes",
                "skins",
                "animations",
                "buffers",
                "bufferViews",
                "accessors",
                "images",
                "textures",
                "samplers",
                "materials",
            ],
        )?;
        let asset = &root["asset"];
        fields(asset, &["version", "generator", "copyright", "minVersion"])?;
        ensure!(
            asset["version"] == "2.0" && asset.get("minVersion").is_none_or(|m| m == "2.0"),
            "Expected glTF 2.0"
        );
        let buffer = one(&root, "buffers")?;
        fields(buffer, &["byteLength"])?;
        let len = number(&buffer["byteLength"])?;
        ensure!(
            len > 0
                && len <= bin.len()
                && bin.len() - len < 4
                && bin[len..].iter().all(|b| *b == 0),
            "Invalid BIN length or padding"
        );
        bin = &bin[..len];
        let mut views = Vec::new();
        for v in list(&root, "bufferViews", 4096)? {
            fields(
                v,
                &["buffer", "byteOffset", "byteLength", "byteStride", "target"],
            )?;
            let offset = default_num(v, "byteOffset", 0)?;
            let size = number(&v["byteLength"])?;
            let stride = v.get("byteStride").map(number).transpose()?;
            let target = v.get("target").map(number).transpose()?;
            ensure!(
                v["buffer"] == 0
                    && size > 0
                    && matches!(target, None | Some(34962 | 34963))
                    && stride.is_none_or(|n| (4..=252).contains(&n) && n.is_multiple_of(4)),
                "Invalid buffer view"
            );
            let bytes = bin
                .get(offset..)
                .and_then(|b| b.get(..size))
                .context("View exceeds buffer")?;
            views.push(View {
                bytes,
                offset,
                stride,
                target,
                accessors: 0,
            });
        }
        let input = list(&root, "accessors", 4096)?;
        for a in input {
            let view = id(&a["bufferView"], views.len())?;
            views[view].accessors += 1;
        }
        let mut accessors = Vec::new();
        for (i, a) in input.iter().enumerate() {
            accessors.push(Accessor::read(a, &views).with_context(|| format!("Accessor {i}"))?);
        }
        Ok(Self {
            root,
            views,
            accessors,
        })
    }

    pub fn image(&self, v: &Value) -> Result<&'a [u8]> {
        let view = &self.views[id(v, self.views.len())?];
        ensure!(
            view.stride.is_none() && view.target.is_none() && view.accessors == 0,
            "Invalid image view"
        );
        Ok(view.bytes)
    }

    pub fn accessor(&self, v: &Value) -> Result<&Accessor<'a>> {
        Ok(&self.accessors[id(v, self.accessors.len())?])
    }

    pub fn bounds<const N: usize>(&self, v: &Value) -> Result<([f32; N], [f32; N])> {
        let a = &self.root["accessors"][id(v, self.accessors.len())?];
        Ok((floats(&a["min"])?, floats(&a["max"])?))
    }
}
