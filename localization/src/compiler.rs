use crate::{Decimal, Field, Pattern, decimal_separator, parse, pattern::Part};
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

/// The message ID and language of each empty cell.
pub type Missing = Vec<(String, &'static str)>;

#[derive(Default)]
struct Compiler {
    languages: Vec<&'static str>,
    draft: bool,
    missing: Missing,
    ids: BTreeSet<String>,
    variants: String,
    arms: String,
    dynamic: bool,
    plural: bool,
    decimal: bool,
    ordinal: bool,
    gender: bool,
}

/// A draft may contain empty cells. Use `compile` to validate all translations.
/// The text follows LANGUAGES and stays empty for languages outside the header.
#[derive(Debug, Clone, Copy)]
pub struct Row<'a> {
    pub id: &'a str,
    pub text: [&'a str; LANGUAGES.len()],
    pub dialogue: bool,
    pub context: &'a str,
}

/// Read the languages a catalog lists in its header.
pub fn languages(name: &str, input: &str) -> Result<Vec<&'static str>, String> {
    let header = input.lines().next().unwrap_or_default();
    let columns = header.strip_suffix("\tcontext").unwrap_or(header);
    let (kind, tags) = columns.split_once('\t').unwrap_or_default();
    let mut listed = LANGUAGES.to_vec();
    listed.retain(|tag| tags.split('\t').any(|t| t == *tag));
    if !matches!(kind, "id" | "dialogue")
        || listed.first() != Some(&"en")
        || listed.join("\t") != tags
    {
        return Err(format!(
            "{name}:1: expected id or dialogue, en, any of {} in this order and optional context, separated by tabs",
            LANGUAGES[1..].join(", ")
        ));
    }
    Ok(listed)
}

/// Read the structure shared by the compiler and translation tools. The
/// optional final context column never becomes part of the generated code.
pub fn rows<'a>(name: &str, input: &'a str) -> Result<Vec<Row<'a>>, String> {
    let listed = languages(name, input)?;
    let mut lines = input.lines();
    let first = lines.next().unwrap_or_default();
    let dialogue = first.starts_with("dialogue\t");
    let notes = first.ends_with("\tcontext");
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
            if !listed.contains(&tag) {
                continue;
            }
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
        records.push(Row {
            id,
            text,
            context,
            dialogue,
        });
    }
    if records.is_empty() {
        return Err(format!("{name}: empty catalog"));
    }
    Ok(records)
}

/// Check a proposed cell against its source before the other languages are ready.
pub fn translation(source: &str, value: &str) -> Result<(), String> {
    if parse(source, None, false)?.fields != parse(value, None, false)?.fields {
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
        let mut patterns: Vec<(Pattern<'_>, &str)> = Vec::new();
        for (tag, cell) in LANGUAGES.into_iter().zip(row.text) {
            if !self.languages.contains(&tag) {
                continue;
            }
            let (cell, tag, column) = if self.draft && tag != "en" && cell.trim().is_empty() {
                self.missing.push((id.to_owned(), tag));
                (row.text[0], "en", "0")
            } else {
                (cell, tag, "column")
            };
            let pattern =
                parse(cell, Some(tag), row.dialogue).map_err(|e| format!("{id} {tag}: {e}"))?;
            if let Some((first, _)) = patterns.first()
                && first.fields != pattern.fields
            {
                return Err(format!("{id} {tag}: named fields differ from English"));
            }
            patterns.push((pattern, column));
        }
        let fields = &patterns[0].0.fields;
        if fields.is_empty() {
            writeln!(self.variants, "{id},").unwrap();
            let labels: Vec<_> = patterns.iter().map(|(p, _)| p.literal()).collect();
            writeln!(
                self.arms,
                "Self::{id} => std::borrow::Cow::Borrowed({labels:?}[column]),"
            )
            .unwrap();
            return Ok(());
        }
        let mut selectors = false;
        write!(self.variants, "{id} {{").unwrap();
        write!(self.arms, "Self::{id} {{").unwrap();
        for (key, kind) in fields {
            let ty = match kind {
                Field::Text => "&'a str",
                Field::Message => "&'a Message<'a>",
                Field::Plural | Field::Ordinal => {
                    self.plural |= *kind == Field::Plural;
                    self.ordinal |= *kind == Field::Ordinal;
                    selectors = true;
                    "u64"
                }
                Field::Decimal => {
                    self.decimal = true;
                    selectors = true;
                    "Decimal"
                }
                Field::Gender => {
                    self.gender = true;
                    selectors = true;
                    "Gender"
                }
            };
            write!(self.variants, "r#{key}: {ty},").unwrap();
            write!(self.arms, "r#{key}: arg_{key},").unwrap();
        }
        self.variants.push_str("},\n");
        self.arms.push_str("} => {\n");
        for (key, kind) in fields {
            if *kind == Field::Message {
                writeln!(self.arms, "let arg_{key} = arg_{key}.render_at(column);").unwrap();
            }
        }
        if selectors {
            self.arms
                .push_str("let mut out = String::new();\nmatch column {\n");
            for (i, (pattern, column)) in patterns.iter().enumerate() {
                writeln!(self.arms, "{i} => {{").unwrap();
                pattern.emit(&mut self.arms, fields, column);
                self.arms.push_str("},\n");
            }
            self.arms
                .push_str("_ => unreachable!(),\n}\nout.into()\n},\n");
        } else {
            self.dynamic = true;
            self.arms.push_str("let values: &[&str] = &[\"\",");
            for (key, kind) in fields {
                let borrow = if *kind == Field::Message { "&" } else { "" };
                write!(self.arms, "{borrow}arg_{key},").unwrap();
            }
            self.arms
                .push_str("];\nlet rows: &[&[(&str, usize)]] = &[\n");
            for (pattern, _) in &patterns {
                self.arms.push_str("&[");
                let mut prefix = String::new();
                for part in &pattern.parts {
                    match part {
                        Part::Text(s) => prefix.push_str(s),
                        Part::Insert(key) => {
                            let i = fields.keys().position(|k| k == key).unwrap() + 1;
                            write!(self.arms, "({prefix:?}, {i}),").unwrap();
                            prefix.clear();
                        }
                        _ => unreachable!(),
                    }
                }
                if !prefix.is_empty() {
                    write!(self.arms, "({prefix:?}, 0),").unwrap();
                }
                self.arms.push_str("],\n");
            }
            self.arms
                .push_str("];\njoin(rows[column], values).into()\n},\n");
        }
        Ok(())
    }
}

impl Pattern<'_> {
    fn literal(&self) -> String {
        self.parts
            .iter()
            .map(|part| match part {
                Part::Text(s) => *s,
                _ => unreachable!(),
            })
            .collect()
    }

    fn characters(&self, fields: &BTreeMap<&str, Field>, tag: &str, found: &mut BTreeSet<char>) {
        for part in &self.parts {
            match part {
                Part::Text(s) => {
                    let shown = |c: &char| !c.is_control() && !crate::hidden(*c);
                    found.extend(s.chars().filter(shown))
                }
                Part::Insert(_) => {}
                Part::Count(k) => {
                    found.extend('0'..='9');
                    if fields[k] == Field::Decimal {
                        found.extend(['-', decimal_separator(tag)]);
                    }
                }
                Part::Choice(_, arms) => {
                    for (_, arm) in arms {
                        arm.characters(fields, tag, found);
                    }
                }
            }
        }
    }

    // Compile alternatives to nested matches. Never expand a cross product
    // of independent selectors or interpret any author text as Rust.
    fn emit(&self, code: &mut String, fields: &BTreeMap<&str, Field>, column: &str) {
        for part in &self.parts {
            match part {
                Part::Text(s) if s.chars().count() == 1 => {
                    writeln!(code, "out.push({:?});", s.chars().next().unwrap()).unwrap()
                }
                Part::Text(s) => writeln!(code, "out.push_str({s:?});").unwrap(),
                Part::Insert(k) => {
                    let borrow = if fields[k] == Field::Message { "&" } else { "" };
                    writeln!(code, "out.push_str({borrow}arg_{k});").unwrap();
                }
                Part::Count(k) if fields[k] == Field::Decimal => {
                    writeln!(
                        code,
                        "arg_{k}.write_to(&mut out, Self::LANGUAGES[{column}]);"
                    )
                    .unwrap();
                }
                Part::Count(k) => writeln!(code, "out.push_str(&arg_{k}.to_string());").unwrap(),
                Part::Choice(k, arms) => {
                    let kind = fields[k];
                    let gender = kind == Field::Gender;
                    if arms.len() == 1 {
                        if gender {
                            writeln!(code, "let _ = arg_{k}.key();").unwrap();
                        }
                        arms[0].1.emit(code, fields, column);
                        continue;
                    }
                    let rule = match kind {
                        Field::Gender => format!("arg_{k}.key()"),
                        Field::Plural => format!("cardinal(Self::LANGUAGES[{column}], arg_{k})"),
                        Field::Ordinal => format!("ordinal(Self::LANGUAGES[{column}], arg_{k})"),
                        Field::Decimal => format!("arg_{k}.category(Self::LANGUAGES[{column}])"),
                        _ => unreachable!(),
                    };
                    let mut exact = String::new();
                    for (case, _) in arms {
                        if let Some(n) = case.strip_prefix('=') {
                            if kind == Field::Decimal {
                                let parts = n.parse::<Decimal>().unwrap().parts();
                                write!(exact, "{parts:?} => {case:?},").unwrap();
                            } else {
                                write!(exact, "{n} => {case:?},").unwrap();
                            }
                        }
                    }
                    if exact.is_empty() {
                        writeln!(code, "match {rule} {{").unwrap();
                    } else {
                        let extract = if kind == Field::Decimal {
                            ".parts()"
                        } else {
                            ""
                        };
                        writeln!(code, "let chosen = match arg_{k}{extract} {{ {exact} _ => {rule} }}; match chosen {{").unwrap();
                    }
                    for (label, body) in arms.iter().filter(|(case, _)| *case != "other") {
                        writeln!(code, "{label:?} => {{").unwrap();
                        body.emit(code, fields, column);
                        code.push_str("},\n");
                    }
                    code.push_str("_ => {\n");
                    arms.iter()
                        .find(|(case, _)| *case == "other")
                        .unwrap()
                        .1
                        .emit(code, fields, column);
                    code.push_str("}\n}\n");
                }
            }
        }
    }
}

/// Generate a module with Message variants and a render(tag) method. Input
/// ordering controls only the order of the generated definitions.
pub fn compile(sources: &[(&str, &str)]) -> Result<String, String> {
    generate(sources, false).map(|(module, _)| module)
}

/// Compile a catalog in translation. An empty cell shows the English text of
/// its row and is reported. A malformed cell is still an error.
pub fn compile_draft(sources: &[(&str, &str)]) -> Result<(String, Missing), String> {
    generate(sources, true)
}

/// The characters a language prints from its own cells and number fields. Break
/// controls such as a soft hyphen and text the game passes in are left out.
pub fn characters(sources: &[(&str, &str)], tag: &str) -> Result<BTreeSet<char>, String> {
    let mut found = BTreeSet::new();
    for &(name, input) in sources {
        let listed = languages(name, input)?;
        let column = LANGUAGES
            .iter()
            .position(|t| *t == tag && listed.contains(t))
            .ok_or_else(|| format!("{name} has no language {tag}. Use {}", listed.join(", ")))?;
        for (i, row) in rows(name, input)?.into_iter().enumerate() {
            let pattern = parse(row.text[column], Some(tag), row.dialogue)
                .map_err(|e| format!("{name}:{}: {} {tag}: {e}", i + 2, row.id))?;
            pattern.characters(&pattern.fields, tag, &mut found);
        }
    }
    Ok(found)
}

fn generate(sources: &[(&str, &str)], draft: bool) -> Result<(String, Missing), String> {
    let &(first, input) = sources.first().ok_or("no game catalogs")?;
    let mut compiler = Compiler {
        languages: languages(first, input)?,
        draft,
        ..Compiler::default()
    };
    for &(name, input) in sources {
        if languages(name, input)? != compiler.languages {
            return Err(format!(
                "{name}:1: expected the same languages as {first}: {}",
                compiler.languages.join(", ")
            ));
        }
        for (i, row) in rows(name, input)?.into_iter().enumerate() {
            compiler
                .row(row)
                .map_err(|e| format!("{name}:{}: {e}", i + 2))?;
        }
    }
    let Compiler {
        languages,
        missing,
        variants,
        arms,
        dynamic,
        plural,
        decimal,
        ordinal,
        gender,
        ..
    } = compiler;
    let rules = if plural || decimal {
        include_str!("cardinal.rs")
    } else {
        ""
    };
    let decimals = if decimal {
        include_str!("decimal.rs")
    } else {
        ""
    };
    let ordinals = if ordinal {
        include_str!("ordinal.rs")
    } else {
        ""
    };
    let gender = if gender {
        r#"
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gender { Male, Female, Neuter, Other }

impl Gender {
    fn key(self) -> &'static str {
        match self {
            Self::Male => "male",
            Self::Female => "female",
            Self::Neuter => "neuter",
            Self::Other => "other",
        }
    }
}
"#
    } else {
        ""
    };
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
    let module = format!(
        r#"
#[derive(Debug, Clone, Copy)]
pub enum Message<'a> {{
    Literal(&'a str),
    {variants}
}}

impl<'a> Message<'a> {{
    pub const LANGUAGES: [&'static str; {len}] = {languages:?};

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

{rules}
{decimals}
{ordinals}
{gender}
{join}
"#,
        len = languages.len()
    );
    Ok((module, missing))
}
