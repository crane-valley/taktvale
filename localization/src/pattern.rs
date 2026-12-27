//! Parse the same pattern for the compiler, translation checks and preview.
use crate::{LANGUAGES, cardinal};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Text,
    Message,
    Plural,
    Gender,
}

type Fields<'a> = BTreeMap<&'a str, Field>;

pub struct Pattern<'a> {
    pub(crate) fields: Fields<'a>,
    pub(crate) parts: Vec<Part<'a>>,
}

pub(crate) enum Part<'a> {
    Text(&'a str),
    Insert(&'a str),
    Count(&'a str),
    Choice(&'a str, Vec<(&'a str, Pattern<'a>)>),
}

pub fn categories(tag: &str) -> &'static [&'static str] {
    match tag {
        "en" | "de" => &["one", "other"],
        "es-ES" | "fr" | "pt-BR" => &["one", "many", "other"],
        "ru" => &["one", "few", "many", "other"],
        _ => &["other"],
    }
}

pub const GENDERS: [&str; 4] = ["male", "female", "neuter", "other"];

fn name(key: &str) -> bool {
    key.starts_with(|c: char| c.is_ascii_lowercase())
        && key
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        && !matches!(key, "self" | "super" | "crate")
}

fn add<'a>(fields: &mut Fields<'a>, key: &'a str, ty: Field) -> Result<(), String> {
    if !name(key) {
        return Err(format!("invalid field {key:?}"));
    }
    if fields.insert(key, ty).is_some() {
        return Err(format!("repeated field {key}"));
    }
    Ok(())
}

/// Use a canonical tag when checking a target. An unspecified tag only
/// checks the structure, as in the original two-string translation helper.
pub fn parse<'a>(line: &'a str, tag: Option<&str>, dialogue: bool) -> Result<Pattern<'a>, String> {
    if let Some(lang) = tag
        && !LANGUAGES.contains(&lang)
    {
        return Err(format!("unknown language {lang}"));
    }
    let limit = if dialogue { 16_384 } else { 1024 };
    if line.len() > limit
        || line.chars().any(|c| {
            c.is_control()
                || c.len_utf16() != 1
                || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
        })
    {
        return Err(format!(
            "expected BMP text of at most {limit} bytes without control characters"
        ));
    }
    Parser {
        rest: line,
        tag,
        dialogue,
    }
    .sequence(0, None)
}

struct Parser<'a, 't> {
    rest: &'a str,
    tag: Option<&'t str>,
    dialogue: bool,
}

impl<'a> Parser<'a, '_> {
    fn token(&mut self, separators: &[char]) -> Result<(&'a str, char), String> {
        let at = self
            .rest
            .find(separators)
            .ok_or("unclosed field or variant")?;
        let (token, tail) = self.rest.split_at(at);
        self.rest = &tail[1..];
        Ok((token, tail.as_bytes()[0] as char))
    }

    fn sequence(&mut self, depth: usize, number: Option<&'a str>) -> Result<Pattern<'a>, String> {
        let mut fields = Fields::new();
        let mut parts = Vec::new();
        loop {
            let n = self
                .rest
                .find(|c| c == '{' || c == '}' || c == '#' && number.is_some())
                .unwrap_or(self.rest.len());
            if n > 0 {
                parts.push(Part::Text(&self.rest[..n]));
                self.rest = &self.rest[n..];
            }
            if self.rest.is_empty() {
                if depth > 0 {
                    return Err("unclosed variant".into());
                }
                break;
            }
            let c = self.rest.as_bytes()[0];
            self.rest = &self.rest[1..];
            match c {
                b'}' if depth == 0 => return Err("unexpected closing brace".into()),
                b'}' => break,
                b'#' => {
                    if let Some(tail) = self.rest.strip_prefix('#') {
                        self.rest = tail;
                        parts.push(Part::Text("#"));
                    } else {
                        parts.push(Part::Count(number.unwrap()));
                    }
                }
                _ => {
                    let (token, end) = self.token(&['}', ','])?;
                    if end == ',' {
                        let key = token.trim();
                        let (selector, _) = self.token(&[','])?;
                        let ty = match selector.trim() {
                            "plural" => Field::Plural,
                            "select" => Field::Gender,
                            _ => return Err(format!("{key}: expected plural or select")),
                        };
                        add(&mut fields, key, ty)?;
                        let number = if ty == Field::Plural {
                            Some(key)
                        } else {
                            number
                        };
                        let variants = self.variants(key, ty, depth, number)?;
                        for (&nested, &kind) in &variants[0].1.fields {
                            add(&mut fields, nested, kind)?;
                        }
                        parts.push(Part::Choice(key, variants));
                    } else if token.starts_with('@') {
                        if !self.dialogue {
                            return Err("use a dialogue table for explicit breaks".into());
                        }
                        parts.push(Part::Text(match token {
                            "@br" => "\n",
                            "@p" => "\n\n",
                            "@page" => "\x0c",
                            _ => return Err(format!("unknown break {token}")),
                        }));
                    } else {
                        let (key, ty) = token
                            .strip_suffix(":msg")
                            .map_or((token, Field::Text), |k| (k, Field::Message));
                        add(&mut fields, key, ty)?;
                        parts.push(Part::Insert(key));
                    }
                }
            }
        }
        if parts
            .iter()
            .all(|part| matches!(part, Part::Text(s) if s.trim().is_empty()))
        {
            return Err("expected a nonempty message or variant".into());
        }
        Ok(Pattern { fields, parts })
    }

    fn variants(
        &mut self,
        key: &str,
        ty: Field,
        depth: usize,
        number: Option<&'a str>,
    ) -> Result<Vec<(&'a str, Pattern<'a>)>, String> {
        if depth >= 4 {
            return Err("at most four nested selectors".into());
        }
        let mut arms: Vec<(&str, Pattern<'a>)> = Vec::new();
        let mut seen = BTreeSet::new();
        let required: &[&str] = match (ty, self.tag) {
            (Field::Plural, Some(tag)) => categories(tag),
            _ => &["other"],
        };
        loop {
            let (label, end) = self.token(&['{', '}'])?;
            let label = label.trim();
            if end == '}' {
                if !label.is_empty() {
                    return Err(format!("{key}: expected a variant body after {label}"));
                }
                break;
            }
            let allowed = if ty == Field::Gender {
                GENDERS.contains(&label)
            } else if let Some(exact) = label.strip_prefix('=') {
                exact.parse::<u64>().is_ok_and(|n| n.to_string() == exact)
            } else if self.tag.is_some() {
                required.contains(&label)
            } else {
                matches!(label, "one" | "few" | "many" | "other")
            };
            if !allowed || !seen.insert(label) {
                return Err(format!("{key}: invalid or duplicate {ty:?} case {label:?}"));
            }
            let body = self
                .sequence(depth + 1, number)
                .map_err(|e| format!("{key}.{label}: {e}"))?;
            if let Some((first, pattern)) = arms.first()
                && pattern.fields != body.fields
            {
                return Err(format!("{key}: fields differ between {first} and {label}"));
            }
            arms.push((label, body));
        }
        for &case in required {
            if !seen.contains(case) {
                return Err(format!("{key}: missing {case} variant"));
            }
        }
        Ok(arms)
    }
}

/// A message argument in the editor is its already translated text. Values
/// never enter the parser. A player uses the generated Rust types instead.
#[derive(Clone, Copy, Debug)]
pub enum Argument<'a> {
    Text(&'a str),
    Gender(&'a str),
    Count(u64),
}

/// The exact labels that produced the text, including defaults and =number cases.
#[derive(Debug, Default)]
pub struct Preview<'a> {
    pub text: String,
    pub choices: BTreeMap<&'a str, &'a str>,
}

impl<'a> Pattern<'a> {
    pub fn fields(&self) -> &BTreeMap<&'a str, Field> {
        &self.fields
    }

    /// Boundary values for a translation preview, including explicit numbers
    /// inside any variant. These are examples, not a proof of coverage.
    pub fn example_counts(&self, tag: &str) -> BTreeMap<&str, BTreeSet<u64>> {
        fn visit<'a>(pattern: &'a Pattern<'_>, counts: &mut BTreeMap<&'a str, BTreeSet<u64>>) {
            for part in &pattern.parts {
                if let Part::Choice(key, cases) = part {
                    for (case, branch) in cases {
                        if let Some(value) = case.strip_prefix('=') {
                            counts
                                .entry(key)
                                .or_default()
                                .insert(value.parse().unwrap());
                        }
                        visit(branch, counts);
                    }
                }
            }
        }
        let mut counts = BTreeMap::new();
        for (&key, kind) in &self.fields {
            if *kind == Field::Plural {
                let mut values = BTreeSet::from([0, 1, 2]);
                match tag {
                    "ru" => values.extend([4, 5, 11, 12, 14, 20, 21, 22, 25]),
                    "fr" | "pt-BR" | "es-ES" => values.extend([1_000_000, 1_000_001]),
                    _ => (),
                }
                counts.insert(key, values);
            }
        }
        visit(self, &mut counts);
        counts
    }

    pub fn preview(
        &self,
        tag: &str,
        args: &BTreeMap<&str, Argument<'_>>,
    ) -> Result<Preview<'a>, String> {
        if !LANGUAGES.contains(&tag) || args.len() != self.fields.len() {
            return Err("check language and argument names".into());
        }
        for (key, kind) in &self.fields {
            match (kind, args.get(key)) {
                (Field::Text | Field::Message, Some(Argument::Text(_)))
                | (Field::Plural, Some(Argument::Count(_))) => (),
                (Field::Gender, Some(Argument::Gender(v))) if GENDERS.contains(v) => (),
                _ => return Err(format!("missing or invalid {kind:?} argument {key}")),
            }
        }
        let mut output = Preview::default();
        self.append(tag, args, &mut output);
        Ok(output)
    }

    fn append(&self, tag: &str, args: &BTreeMap<&str, Argument<'_>>, out: &mut Preview<'a>) {
        for part in &self.parts {
            match part {
                Part::Text(s) => out.text.push_str(s),
                Part::Insert(k) => {
                    let Argument::Text(s) = args[k] else {
                        unreachable!()
                    };
                    out.text.push_str(s)
                }
                Part::Count(k) => {
                    let Argument::Count(n) = args[k] else {
                        unreachable!()
                    };
                    out.text.push_str(&n.to_string())
                }
                Part::Choice(k, arms) => {
                    let value = args[k];
                    let category = match value {
                        Argument::Gender(label) => label,
                        Argument::Count(n) => cardinal(tag, n),
                        _ => unreachable!(),
                    };
                    let find = |label: &str| arms.iter().find(|(l, _)| *l == label);
                    let exact = if let Argument::Count(n) = value {
                        find(&format!("={n}"))
                    } else {
                        None
                    };
                    let (label, arm) = exact
                        .or_else(|| find(category))
                        .or_else(|| find("other"))
                        .unwrap();
                    out.choices.insert(k, label);
                    arm.append(tag, args, out);
                }
            }
        }
    }
}
