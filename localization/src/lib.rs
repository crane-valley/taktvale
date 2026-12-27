//! Compile UTF-8 game catalogs into a checked, self-contained Rust message type.
//! This crate is a build dependency. The player needs neither a parser nor files.
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fmt::Write,
    fs,
    path::PathBuf,
};

pub const LANGUAGES: [&str; 10] = [
    "en", "ja", "zh-CN", "zh-TW", "ko", "de", "fr", "es-ES", "pt-BR", "ru",
];

/// Cargo build script entry point. Paths are relative to the package root.
pub fn build(paths: &[&str]) {
    let files: Vec<_> = paths
        .iter()
        .map(|path| {
            println!("cargo:rerun-if-changed={path}");
            fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))
        })
        .collect();
    let sources: Vec<_> = paths
        .iter()
        .copied()
        .zip(files.iter().map(String::as_str))
        .collect();
    let module = compile(&sources).unwrap_or_else(|e| panic!("{e}"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    fs::write(out.join("messages.rs"), module).expect("write game catalog");
}

#[derive(Default)]
struct Compiler {
    ids: BTreeSet<String>,
    variants: String,
    arms: String,
    dynamic: bool,
}

/// Accept named fields in any order. A field with a :msg suffix is itself a
/// message, so a missing font can retry the whole sentence in one language.
type Fields<'a> = BTreeMap<&'a str, bool>;

struct Pattern<'a> {
    fields: Fields<'a>,
    parts: Vec<(&'a str, &'a str)>,
}

fn parse(mut line: &str) -> Result<Pattern<'_>, String> {
    if line.trim().is_empty()
        || line.len() > 1024
        || line.chars().any(|c| {
            c.is_control()
                || c.len_utf16() != 1
                || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
        })
    {
        return Err("expected one nonempty BMP label of at most 1024 bytes".into());
    }
    let mut fields = Fields::new();
    let mut parts = Vec::new();
    while let Some((prefix, rest)) = line.split_once('{') {
        let Some((token, suffix)) = rest.split_once('}') else {
            return Err("unclosed field".into());
        };
        let (key, nested) = token
            .strip_suffix(":msg")
            .map_or((token, false), |k| (k, true));
        if prefix.contains('}')
            || !key.starts_with(|c: char| c.is_ascii_lowercase())
            || !key
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
            || matches!(key, "self" | "super" | "crate")
        {
            return Err(format!("invalid field {token:?}"));
        }
        if fields.insert(key, nested).is_some() {
            return Err(format!("repeated field {key}"));
        }
        parts.push((prefix, key));
        line = suffix;
    }
    if line.contains('}') {
        return Err("unexpected closing brace".into());
    }
    if !line.is_empty() {
        parts.push((line, ""));
    }
    Ok(Pattern { fields, parts })
}

/// A draft may contain empty cells. Use `compile` to validate all translations.
#[derive(Debug, Clone, Copy)]
pub struct Row<'a> {
    pub id: &'a str,
    pub text: [&'a str; LANGUAGES.len()],
    pub context: &'a str,
}

/// Read the structure shared by the compiler and translation tools. The
/// optional final context column never becomes part of the generated code.
pub fn rows<'a>(name: &str, input: &'a str) -> Result<Vec<Row<'a>>, String> {
    let mut lines = input.lines();
    let header = format!("id\t{}", LANGUAGES.join("\t"));
    let first = lines.next().unwrap_or_default();
    let notes = first.strip_suffix("\tcontext") == Some(header.as_str());
    if !notes && first != header {
        return Err(format!(
            "{name}:1: expected {header:?} with optional context"
        ));
    }
    let mut ids = BTreeSet::new();
    let mut records = Vec::new();
    for (index, line) in lines.enumerate() {
        let number = index + 2;
        let mut cells = line.split('\t');
        let id = cells.next().unwrap();
        if !id.starts_with(|c: char| c.is_ascii_uppercase())
            || !id.bytes().all(|c| c.is_ascii_alphanumeric())
            || matches!(id, "Self" | "Literal" | "LANGUAGES")
        {
            return Err(format!("{name}:{number}: invalid message ID {id:?}"));
        }
        if !ids.insert(id) {
            return Err(format!("{name}:{number}: duplicate message {id}"));
        }
        let mut text = [""; LANGUAGES.len()];
        for (cell, tag) in text.iter_mut().zip(LANGUAGES) {
            *cell = cells
                .next()
                .ok_or_else(|| format!("{name}:{number}: {id}: missing {tag}"))?;
        }
        let context = if notes {
            cells
                .next()
                .filter(|v| {
                    !v.trim().is_empty() && v.len() <= 1024 && !v.chars().any(char::is_control)
                })
                .ok_or_else(|| format!("{name}:{number}: {id}: expected short context"))?
        } else {
            ""
        };
        if cells.next().is_some() {
            return Err(format!("{name}:{number}: {id}: extra column"));
        }
        records.push(Row { id, text, context });
    }
    if records.is_empty() {
        return Err(format!("{name}: empty catalog"));
    }
    Ok(records)
}

/// Check a proposed cell against its source before the other languages are ready.
pub fn translation(source: &str, value: &str) -> Result<(), String> {
    if parse(source)?.fields != parse(value)?.fields {
        return Err("named fields or their types differ from the source".into());
    }
    Ok(())
}

impl Compiler {
    fn row(&mut self, row: Row<'_>) -> Result<(), String> {
        let id = row.id;
        if !self.ids.insert(id.to_owned()) {
            return Err(format!("duplicate message {id}"));
        }
        let mut patterns: Vec<Pattern<'_>> = Vec::new();
        for (tag, cell) in LANGUAGES.into_iter().zip(row.text) {
            let pattern = parse(cell).map_err(|e| format!("{id} {tag}: {e}"))?;
            if let Some(first) = patterns.first()
                && first.fields != pattern.fields
            {
                return Err(format!("{id} {tag}: named fields differ from English"));
            }
            patterns.push(pattern);
        }
        let fields = &patterns[0].fields;
        if fields.is_empty() {
            writeln!(self.variants, "{id},").unwrap();
            let labels: Vec<_> = patterns.iter().map(|p| p.parts[0].0).collect();
            writeln!(
                self.arms,
                "Self::{id} => std::borrow::Cow::Borrowed({labels:?}[column]),"
            )
            .unwrap();
            return Ok(());
        }
        self.dynamic = true;
        write!(self.variants, "{id} {{").unwrap();
        write!(self.arms, "Self::{id} {{").unwrap();
        for (key, nested) in fields {
            let ty = if *nested {
                "&'a Message<'a>"
            } else {
                "&'a str"
            };
            write!(self.variants, "r#{key}: {ty},").unwrap();
            write!(self.arms, "r#{key}: arg_{key},").unwrap();
        }
        self.variants.push_str("},\n");
        self.arms.push_str("} => {\n");
        for (key, nested) in fields {
            if *nested {
                writeln!(self.arms, "let arg_{key} = arg_{key}.render_at(column);").unwrap();
            }
        }
        self.arms.push_str("let values: &[&str] = &[\"\",");
        for (key, nested) in fields {
            let borrow = if *nested { "&" } else { "" };
            write!(self.arms, "{borrow}arg_{key},").unwrap();
        }
        self.arms
            .push_str("];\nlet rows: &[&[(&str, usize)]] = &[\n");
        for pattern in &patterns {
            self.arms.push_str("&[");
            for (prefix, key) in &pattern.parts {
                let i = fields.keys().position(|k| k == key).map_or(0, |i| 1 + i);
                write!(self.arms, "({prefix:?}, {i}),").unwrap();
            }
            self.arms.push_str("],\n");
        }
        self.arms
            .push_str("];\njoin(rows[column], values).into()\n},\n");
        Ok(())
    }
}

/// Generate a module with Message variants and a render(tag) method. Input
/// ordering controls only the order of the generated definitions.
pub fn compile(sources: &[(&str, &str)]) -> Result<String, String> {
    let mut compiler = Compiler::default();
    for &(name, input) in sources {
        for (i, row) in rows(name, input)?.into_iter().enumerate() {
            compiler
                .row(row)
                .map_err(|e| format!("{name}:{}: {e}", i + 2))?;
        }
    }
    if compiler.ids.is_empty() {
        return Err("no game catalogs".into());
    }
    let Compiler {
        variants,
        arms,
        dynamic,
        ..
    } = compiler;
    let join = if dynamic {
        r#"
fn join(parts: &[(&str, usize)], values: &[&str]) -> String {
    let len = parts.iter().map(|&(s, i)| s.len() + values[i].len()).sum();
    let mut text = String::with_capacity(len);
    for &(s, i) in parts {
        text.push_str(s);
        text.push_str(values[i]);
    }
    text
}
"#
    } else {
        ""
    };
    Ok(format!(
        r#"
#[derive(Debug, Clone, Copy)]
pub enum Message<'a> {{
    Literal(&'a str),
    {variants}
}}

impl<'a> Message<'a> {{
    pub const LANGUAGES: [&'static str; {len}] = {LANGUAGES:?};

    pub fn render(self, tag: &str) -> std::borrow::Cow<'a, str> {{
        let column = Self::LANGUAGES.iter().position(|t| t.eq_ignore_ascii_case(tag)).unwrap_or(0);
        self.render_at(column)
    }}

    fn render_at(self, column: usize) -> std::borrow::Cow<'a, str> {{
        match self {{
            Self::Literal(value) => value.into(),
            {arms}
        }}
    }}
}}

{join}
"#,
        len = LANGUAGES.len()
    ))
}

#[cfg(test)]
mod tests;
