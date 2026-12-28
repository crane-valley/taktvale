//! Build-time compiler for fixed, little-endian wire records.
use serde::Deserialize;
use std::{collections::BTreeSet, fmt::Write};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Schema {
    format: u16,
    endian: String,
    frames: Vec<Frame>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    name: String,
    version: u16,
    bytes: u16,
    fields: Vec<Field>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Field {
    id: u16,
    name: String,
    offset: u16,
    #[serde(rename = "type")]
    kind: Kind,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    U8,
    U32,
    Zero8,
    Zero32,
    Enum8(Vec<Tag>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tag {
    name: String,
    value: u8,
}

fn type_name(s: &str) -> bool {
    s.len() <= 48
        && s.starts_with(|c: char| c.is_ascii_uppercase())
        && s.bytes().all(|c| c.is_ascii_alphanumeric())
        && s != "Self"
}

fn field_name(s: &str) -> bool {
    s.len() <= 48
        && s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        && !matches!(s, "self" | "super" | "crate")
}

fn enum_name(frame: &str, key: &str) -> String {
    let mut suffix = key.to_owned();
    suffix[..1].make_ascii_uppercase();
    format!("{frame}{suffix}")
}

impl Frame {
    fn validate(&mut self, name: &str, types: &mut BTreeSet<String>) -> Result<(), String> {
        if !type_name(&self.name) || self.version == 0 || !types.insert(name.into()) {
            return Err(format!("Invalid or duplicate frame {name}"));
        }
        if !(1..=256).contains(&self.bytes) || !(1..=64).contains(&self.fields.len()) {
            return Err(format!("{name} exceeds the fixed record limits"));
        }
        self.fields.sort_by_key(|f| f.offset);
        let mut names = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut next = 0;
        for field in &mut self.fields {
            let key = &field.name;
            if !field_name(key) || !names.insert(key) || field.id == 0 || !ids.insert(field.id) {
                return Err(format!(
                    "Invalid or duplicate field {name}.{key} ({})",
                    field.id
                ));
            }
            if field.offset != next {
                return Err(format!("Expected {name}.{key} at offset {next}"));
            }
            next += match field.kind {
                Kind::U32 | Kind::Zero32 => 4,
                _ => 1,
            };
            if let Kind::Enum8(tags) = &mut field.kind {
                let ty = enum_name(name, key);
                let mut variants = BTreeSet::new();
                let mut values = BTreeSet::new();
                if !types.insert(ty) || key.contains('_') || !(1..=255).contains(&tags.len()) {
                    return Err(format!("Invalid enum {name}.{key}"));
                }
                tags.sort_by_key(|t| t.value);
                for tag in tags {
                    if !type_name(&tag.name)
                        || !variants.insert(&tag.name)
                        || !values.insert(tag.value)
                    {
                        return Err(format!(
                            "Invalid or duplicate tag {name}.{key}.{}",
                            tag.name
                        ));
                    }
                }
            }
        }
        if next != self.bytes
            || self
                .fields
                .iter()
                .all(|f| matches!(f.kind, Kind::Zero8 | Kind::Zero32))
        {
            return Err(format!("Invalid layout for {name}, covered {next} bytes"));
        }
        Ok(())
    }

    fn emit(&self, name: &str, out: &mut String) {
        let mut members = String::new();
        let mut encode = String::new();
        let mut read = String::new();
        let mut decode = String::new();
        for field in &self.fields {
            let key = &field.name;
            let i = field.offset;
            writeln!(members, "    // Field {} at {i} ({key})", field.id).unwrap();
            let method = match field.kind {
                Kind::U32 | Kind::Zero32 => "u32",
                _ => "byte",
            };
            if matches!(field.kind, Kind::Zero8 | Kind::Zero32) {
                writeln!(encode, "        __out.{method}(0)?;").unwrap();
                writeln!(
                    read,
                    "        if __in.{method}()? != 0 {{ return Err(DecodeError::Reserved); }}"
                )
                .unwrap();
                continue;
            }
            writeln!(read, "        let r#{key} = __in.{method}()?;").unwrap();
            let ty = if let Kind::Enum8(tags) = &field.kind {
                let ty = enum_name(name, key);
                writeln!(out, "#[derive(Clone, Copy, Debug, Eq, PartialEq)]\n#[repr(u8)]\npub(crate) enum {ty} {{").unwrap();
                writeln!(encode, "        __out.byte(self.r#{key} as u8)?;").unwrap();
                writeln!(decode, "            r#{key}: match r#{key} {{").unwrap();
                for Tag { name, value } in tags {
                    writeln!(out, "    {name} = {value},").unwrap();
                    writeln!(decode, "                {value} => {ty}::{name},").unwrap();
                }
                out.push_str("}\n");
                decode.push_str(
                    "                _ => return Err(DecodeError::Tag),\n            },\n",
                );
                ty
            } else {
                writeln!(encode, "        __out.{method}(self.r#{key})?;").unwrap();
                writeln!(decode, "            r#{key},").unwrap();
                if matches!(field.kind, Kind::U32) {
                    "u32"
                } else {
                    "u8"
                }
                .into()
            };
            writeln!(members, "    pub(crate) r#{key}: {ty},").unwrap();
        }
        writeln!(
            out,
            "#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct {name} {{
{members}}}
impl {name} {{
    pub(crate) const BYTES: usize = {};
    pub(crate) fn encode(self) -> crate::binary::WriteResult<[u8; Self::BYTES]> {{
        crate::binary::fixed(|out| self.write(out))
    }}
    pub(crate) fn write(self, __out: &mut crate::binary::Writer<'_>) -> crate::binary::WriteResult<()> {{
{encode}        Ok(())
    }}
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {{
        if bytes.len() != Self::BYTES {{ return Err(DecodeError::Length); }}
        let mut __in = crate::binary::Reader::new(bytes);
{read}        __in.finish()?;
        Ok(Self {{
{decode}        }})
    }}
}}",
            self.bytes
        )
        .unwrap();
    }
}

pub fn generate(source: &str) -> Result<String, String> {
    if source.len() > 65_536 {
        return Err("Schema exceeds 64 KiB".into());
    }
    let mut schema: Schema = serde_json::from_str(source).map_err(|e| e.to_string())?;
    if schema.format != 1 || schema.endian != "little" || !(1..=32).contains(&schema.frames.len()) {
        return Err("Expected one to 32 little-endian frames in schema format 1".into());
    }
    schema
        .frames
        .sort_by(|a, b| (&a.name, a.version).cmp(&(&b.name, b.version)));
    let mut types = BTreeSet::new();
    let mut out = String::from(
        "// Generated from frames.json\n#[derive(Debug, Eq, PartialEq)]\npub(crate) enum DecodeError { Length, Tag, Reserved }\nimpl From<crate::binary::Bounds> for DecodeError {\n    fn from(_: crate::binary::Bounds) -> Self { Self::Length }\n}\n",
    );
    for frame in &mut schema.frames {
        let name = format!("{}V{}", frame.name, frame.version);
        frame.validate(&name, &mut types)?;
        frame.emit(&name, &mut out);
    }
    Ok(out)
}
