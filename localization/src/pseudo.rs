use crate::{Field, Pattern, categories, ordinal_categories, pattern::Part};
use std::{collections::BTreeMap, fmt::Write, iter::Cycle, str::Chars};

struct Pseudo<'t> {
    tag: &'t str,
    letters: Cycle<Chars<'static>>,
    every: usize,
    owed: usize,
    out: String,
}

impl Pattern<'_> {
    /// Stand-in text to test a layout with: this message in brackets, a third
    /// longer with letters of the target. Fields and authored breaks stay.
    pub fn pseudo(&self, tag: &str) -> String {
        let (letters, columns) = match tag {
            "ja" => ("あ漢カ字", 2),
            "zh-CN" => ("汉语简体", 2),
            "zh-TW" => ("漢語繁體", 2),
            "ko" => ("한글토끼", 2),
            "de" => ("äöüß", 1),
            "fr" => ("éèàçêœ", 1),
            "es-ES" => ("ñáéíóú", 1),
            "pt-BR" => ("ãçõáêé", 1),
            "ru" => ("жщыюфя", 1),
            _ => ("aeiou", 1),
        };
        let every = 3 * columns;
        let mut pseudo = Pseudo {
            tag,
            letters: letters.chars().cycle(),
            every,
            owed: every - 1,
            out: "[".into(),
        };
        pseudo.pattern(self, &self.fields, false);
        pseudo.out.push(']');
        pseudo.out
    }
}

impl Pseudo<'_> {
    fn text(&mut self, text: &str, number: bool) {
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            self.out.push(c);
            if number && c == '#' {
                self.out.push('#');
            }
            self.owed += 1;
            if c.is_alphabetic() && chars.peek().is_none_or(|next| !next.is_alphabetic()) {
                let extra = self.owed / self.every;
                self.owed %= self.every;
                self.out.extend(self.letters.by_ref().take(extra));
            }
        }
    }

    fn pattern(&mut self, pattern: &Pattern<'_>, fields: &BTreeMap<&str, Field>, number: bool) {
        for part in &pattern.parts {
            match part {
                Part::Text("\n") => self.out.push_str("{@br}"),
                Part::Text("\n\n") => self.out.push_str("{@p}"),
                Part::Text("\x0c") => self.out.push_str("{@page}"),
                Part::Text(text) => self.text(text, number),
                Part::Insert(key) => {
                    let kind = if fields[key] == Field::Message {
                        ":msg"
                    } else {
                        ""
                    };
                    write!(self.out, "{{{key}{kind}}}").unwrap();
                }
                Part::Count(_) => self.out.push('#'),
                Part::Choice(key, arms) => {
                    let kind = fields[key];
                    let (selector, required): (_, &[&str]) = match kind {
                        Field::Plural => ("plural", categories(self.tag)),
                        Field::Decimal => ("decimal", categories(self.tag)),
                        Field::Ordinal => ("ordinal", ordinal_categories(self.tag)),
                        _ => ("select", &[]),
                    };
                    let counts = kind != Field::Gender;
                    let (_, other) = arms.iter().find(|(case, _)| *case == "other").unwrap();
                    let kept = arms
                        .iter()
                        .filter(|(case, _)| !counts || case.starts_with('='))
                        .map(|(case, arm)| (*case, arm));
                    write!(self.out, "{{{key}, {selector},").unwrap();
                    for (case, arm) in kept.chain(required.iter().map(|case| (*case, other))) {
                        write!(self.out, " {case} {{").unwrap();
                        self.pattern(arm, fields, number || counts);
                        self.out.push('}');
                    }
                    self.out.push('}');
                }
            }
        }
    }
}
