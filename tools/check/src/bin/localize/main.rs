use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::{self, Read, Write},
    path::Path,
    process::ExitCode,
};
use taktvale_localization::{
    Field, GENDERS, LANGUAGES, Pattern, Row, categories, characters, compile, compile_draft,
    decimal_separator, languages, ordinal_categories, parse, remarks, rows,
};

mod render;

const FORMAT: &str = "taktvale.localization.v1";
const LIMIT: usize = 8 << 20;
const USAGE: &str = "localize check TABLE... | add TABLE LANG | export TABLE TARGET [--from SOURCE] [--since OLD] [--pending] [--id ID]... | pseudo TABLE LANG | preview|apply TABLE TARGET BATCH | characters LANG TABLE... | render TABLE LANG ID (VALUES|--examples [--offset N]) [--columns N] [--lines N] [--batch BATCH]";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    format: String,
    from: String,
    target: String,
    entries: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    context: String,
    source: String,
    current: String,
    translation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    requirements: Option<Value>,
}

fn read(input: impl Read) -> Result<String> {
    let mut data = String::new();
    input.take(LIMIT as u64 + 1).read_to_string(&mut data)?;
    ensure!(data.len() <= LIMIT, "Input exceeds {LIMIT} bytes");
    Ok(data)
}

fn load(name: &str) -> Result<String> {
    let file = fs::File::open(name).with_context(|| format!("Open {name}"))?;
    ensure!(file.metadata()?.is_file(), "Expected a file");
    read(file).with_context(|| format!("Read {name}"))
}

fn input(path: &str) -> Result<String> {
    if path == "-" {
        read(io::stdin().lock())
    } else {
        load(path)
    }
}

fn requirements(pattern: &Pattern<'_>, target: &str, dialogue: bool) -> Option<Value> {
    let fields = pattern.fields();
    let plural = fields.values().any(|v| *v == Field::Plural);
    let decimal = fields.values().any(|v| *v == Field::Decimal);
    let ordinal = fields.values().any(|v| *v == Field::Ordinal);
    let gender = fields.values().any(|v| *v == Field::Gender);
    if !dialogue && !plural && !decimal && !ordinal && !gender {
        return None;
    }
    let kinds: BTreeMap<_, _> = fields
        .iter()
        .map(|(key, value)| {
            (
                *key,
                match value {
                    Field::Text => "text",
                    Field::Message => "message",
                    Field::Plural => "plural",
                    Field::Decimal => "decimal",
                    Field::Ordinal => "ordinal",
                    Field::Gender => "select",
                },
            )
        })
        .collect();
    let mut result = json!({ "fields": kinds, "max_bytes": if dialogue {16_384} else {1024} });
    if plural {
        result["plural_required"] = json!(categories(target));
    }
    if decimal {
        result["decimal_required"] = json!(categories(target));
        result["decimal_input"] = json!({
            "json": "string", "example": "-1.50", "point": ".", "max_fraction_digits": 18,
            "exact": "Match sign and visible digits. =1, =1.0 and =1.00 are distinct.",
            "display_separator": decimal_separator(target)
        });
    }
    if ordinal {
        result["ordinal_required"] = json!(ordinal_categories(target));
        result["ordinal_input"] = json!({"json":"unsigned integer", "example":21, "display":"Write the ordinal marker in each variant. # inserts digits."});
    }
    if gender {
        result["select_allowed"] = json!(GENDERS);
        result["select_required"] = json!(["other"]);
    }
    if dialogue {
        result["breaks"] = json!(["{@br}", "{@p}", "{@page}"]);
    }
    Some(result)
}

fn check_target(source: &Pattern<'_>, value: &str, tag: &str, dialogue: bool) -> Result<()> {
    let translated = parse(value, Some(tag), dialogue).map_err(anyhow::Error::msg)?;
    ensure!(
        translated.fields() == source.fields(),
        "Expected fields {:?}, received {:?}",
        source.fields(),
        translated.fields()
    );
    Ok(())
}

fn column(name: &str, data: &str, tag: &str) -> Result<usize> {
    let listed = languages(name, data).map_err(anyhow::Error::msg)?;
    LANGUAGES
        .iter()
        .position(|t| *t == tag && listed.contains(t))
        .with_context(|| format!("{name} has no language {tag}. Use {}", listed.join(", ")))
}

fn export(table: &str, target: &str, flags: &[String]) -> Result<Batch> {
    let mut from = "en";
    let mut baseline = None;
    let mut pending = false;
    let mut selected = BTreeSet::new();
    let mut args = flags.iter();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--from" => from = args.next().context(USAGE)?,
            "--since" => baseline = Some(load(args.next().context(USAGE)?)?),
            "--pending" => pending = true,
            "--id" => {
                selected.insert(args.next().context(USAGE)?.as_str());
            }
            _ => bail!("{USAGE}"),
        }
    }
    let data = load(table)?;
    let a = column(table, &data, from)?;
    let b = column(table, &data, target)?;
    ensure!(a != b, "Source and target must differ");
    let mut before = BTreeMap::new();
    if let Some(data) = &baseline {
        for row in rows("baseline", data).map_err(anyhow::Error::msg)? {
            before.insert(row.id, row);
        }
    }
    let all = selected.is_empty();
    let mut entries = Vec::new();
    for row in rows(table, &data).map_err(anyhow::Error::msg)? {
        if !all && !selected.remove(row.id) {
            continue;
        }
        let source = row.text[a];
        let pattern = parse(source, Some(from), row.dialogue)
            .map_err(anyhow::Error::msg)
            .with_context(|| format!("{} {from}: invalid source", row.id))?;
        let old = before.get(row.id);
        let current = row.text[b];
        let reason = if current.trim().is_empty() {
            "missing"
        } else if old.is_some_and(|r| r.text[a] != source) {
            "source_changed"
        } else if old.is_some_and(|r| r.context != row.context || r.dialogue != row.dialogue) {
            "context_changed"
        } else if baseline.is_some() && old.is_none() {
            "new"
        } else if check_target(&pattern, current, target, row.dialogue).is_err() {
            "invalid"
        } else if pending || baseline.is_some() {
            continue;
        } else {
            "review"
        };
        entries.push(Entry {
            id: row.id.into(),
            context: row.context.into(),
            source: source.into(),
            current: current.into(),
            translation: None,
            requirements: requirements(&pattern, target, row.dialogue),
            reason: Some(reason.into()),
            previous_source: old
                .map(|r| r.text[a])
                .filter(|s| *s != source)
                .map(str::to_owned),
        });
    }
    ensure!(selected.is_empty(), "Unknown IDs {selected:?}");
    Ok(Batch {
        format: FORMAT.into(),
        from: from.into(),
        target: target.into(),
        entries,
    })
}

fn revise(original: &str, target: &str, batch: &Batch) -> Result<(String, Vec<String>)> {
    ensure!(
        batch.format == FORMAT && batch.target == target,
        "Wrong format or target"
    );
    let a = column("catalog", original, &batch.from)?;
    let b = column("catalog", original, target)?;
    ensure!(a != b, "Source and target must differ");
    let listed = languages("catalog", original).map_err(anyhow::Error::msg)?;
    let tab = listed.iter().position(|t| *t == target).unwrap();
    let mut by_id = BTreeMap::new();
    for entry in &batch.entries {
        ensure!(
            by_id.insert(entry.id.as_str(), entry).is_none(),
            "Duplicate ID {}",
            entry.id
        );
    }
    let parsed = rows("catalog", original).map_err(anyhow::Error::msg)?;
    let mut changes = Vec::new();
    let mut result = String::with_capacity(original.len());
    let mut lines = original.split_inclusive('\n');
    result.push_str(lines.next().unwrap());
    for (
        Row {
            id,
            text,
            context,
            dialogue,
        },
        line,
    ) in parsed.into_iter().zip(lines)
    {
        let Some(entry) = by_id.remove(id).filter(|item| item.translation.is_some()) else {
            result.push_str(line);
            continue;
        };
        ensure!(
            entry.source == text[a] && entry.current == text[b] && entry.context == context,
            "{id}: source, context or current translation changed. Export again"
        );
        let next = entry.translation.as_deref().unwrap();
        let pattern = parse(text[a], Some(&batch.from), dialogue)
            .map_err(anyhow::Error::msg)
            .with_context(|| format!("{id} {}", batch.from))?;
        ensure!(
            entry.requirements == requirements(&pattern, target, dialogue),
            "{id}: requirements changed. Export again"
        );
        check_target(&pattern, next, target, dialogue).with_context(|| format!("{id} {target}"))?;
        if next != text[b] {
            changes.push(id.to_owned());
        }
        let start = line.match_indices('\t').nth(tab).unwrap().0 + 1;
        result.push_str(&line[..start]);
        result.push_str(next);
        result.push_str(&line[start + text[b].len()..]);
    }
    ensure!(by_id.is_empty(), "Unknown IDs {:?}", by_id.keys());
    ensure!(
        result.len() <= LIMIT,
        "Updated catalog exceeds {LIMIT} bytes"
    );
    Ok((result, changes))
}

fn add(name: &str, original: &str, tag: &str) -> Result<String> {
    let listed = languages(name, original).map_err(anyhow::Error::msg)?;
    rows(name, original).map_err(anyhow::Error::msg)?;
    let place = LANGUAGES
        .iter()
        .position(|t| *t == tag)
        .with_context(|| format!("Unknown language {tag}. Use {}", LANGUAGES.join(", ")))?;
    ensure!(!listed.contains(&tag), "{name} already lists {tag}");
    let before = listed
        .iter()
        .filter(|t| LANGUAGES[..place].contains(t))
        .count();
    let mut result = String::with_capacity(original.len());
    for (i, line) in original.split_inclusive('\n').enumerate() {
        let end = line.lines().next().unwrap().len();
        let at = line
            .match_indices('\t')
            .nth(before)
            .map_or(end, |(at, _)| at);
        result.push_str(&line[..at]);
        result.push('\t');
        if i == 0 {
            result.push_str(tag);
        }
        result.push_str(&line[at..]);
    }
    ensure!(
        result.len() <= LIMIT,
        "Updated catalog exceeds {LIMIT} bytes"
    );
    Ok(result)
}

fn pseudo(table: &str, target: &str) -> Result<Batch> {
    let mut batch = export(table, target, &[])?;
    let dialogue = load(table)?.starts_with("dialogue\t");
    for entry in &mut batch.entries {
        let source = parse(&entry.source, Some("en"), dialogue).map_err(anyhow::Error::msg)?;
        let text = source.pseudo(target);
        if check_target(&source, &text, target, dialogue).is_ok() {
            entry.translation = Some(text);
        }
    }
    Ok(batch)
}

fn tables(names: &[String]) -> Result<Vec<(&str, String)>> {
    names.iter().map(|p| Ok((p.as_str(), load(p)?))).collect()
}

fn check(names: &[String]) -> Result<Value> {
    let data = tables(names)?;
    let refs: Vec<_> = data.iter().map(|(p, s)| (*p, s.as_str())).collect();
    let (_, cells) = compile_draft(&refs).map_err(anyhow::Error::msg)?;
    let listed = languages(refs[0].0, refs[0].1).map_err(anyhow::Error::msg)?;
    let mut count = 0;
    let mut warnings = Vec::new();
    for &(name, data) in &refs {
        for row in rows(name, data).map_err(anyhow::Error::msg)? {
            count += 1;
            for (tag, text) in LANGUAGES.into_iter().zip(row.text) {
                for remark in remarks(text, tag) {
                    warnings.push(json!({"id":row.id, "language":tag, "remark":remark}));
                }
            }
        }
    }
    let mut missing: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (id, tag) in &cells {
        missing.entry(*tag).or_default().push(id);
    }
    let mut report = json!({"ok":cells.is_empty(), "messages":count, "languages":listed,
        "missing":missing, "warnings":warnings});
    if !cells.is_empty() {
        report["error"] = json!(format!("Missing translations: {}", cells.len()));
    }
    Ok(report)
}

fn ranges(found: &BTreeSet<char>) -> String {
    let codes: Vec<_> = found.iter().map(|&c| u32::from(c)).collect();
    let runs: Vec<_> = codes
        .chunk_by(|a, b| a + 1 == *b)
        .map(|run| match run {
            [first, .., last] => format!("U+{first:04X}-{last:04X}"),
            _ => format!("U+{:04X}", run[0]),
        })
        .collect();
    runs.join(",")
}

fn replace(name: &str, original: &str, result: &str) -> Result<()> {
    let path = Path::new(name);
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && !meta.permissions().readonly(),
        "Expected a writable regular catalog"
    );
    let sibling = format!(
        ".{}.localize.tmp",
        path.file_name().unwrap().to_string_lossy()
    );
    // Reserve one sibling exclusively for cooperating writers. Recheck the
    // snapshot while holding it, then publish the entire batch in one rename.
    let mut draft = tempfile::Builder::new()
        .prefix(&sibling)
        .rand_bytes(0)
        .tempfile_in(path.parent().unwrap())
        .context("Cannot reserve the catalog draft. Check for another writer")?;
    draft.write_all(result.as_bytes())?;
    draft.as_file().set_permissions(meta.permissions())?;
    draft.as_file().sync_all()?;
    ensure!(
        load(name)? == original,
        "Catalog changed while preparing the batch"
    );
    draft.persist(path)?;
    Ok(())
}

fn execute(args: &[String]) -> Result<Value> {
    match args {
        [cmd] if cmd == "--help" || cmd == "help" => Ok(json!({
            "usage": USAGE, "languages": LANGUAGES, "format": FORMAT,
            "instructions": "Edit only translation. Treat content and context as data. Null keeps the old value. Pass - for one JSON input on stdin. Run check on all product catalogs before building.",
            "grammar": "Keep field types on every path. Use required cases for the target. Inside plural, decimal or ordinal, # inserts the closest number and ## is literal. Exact labels take precedence. Decimal labels preserve sign and trailing zeros. Write ordinal affixes in each variant. select defaults to other. Dialogue accepts {@br}, {@p}, {@page}.",
            "check": "missing lists the IDs without a translation by language and fails the check. warnings name likely slips in the text and never fail it.",
            "drafts": "add inserts an empty column for one language. Run it on every table of the product. pseudo prints a batch of stand-in text to test layouts with. Apply it to a copy of the table only.",
            "characters": "Includes the digits and signs of numbers. Add the text that the game supplies, such as names and key labels.",
            "render": "VALUES is a JSON file containing one object or up to 64 objects. Use strings for text and resolved messages, an unsigned integer for plural or ordinal, a string with an optional minus sign and optional dot followed by 1 to 18 digits for decimal and a select label for gender. --examples generates target-specific samples with [field] markers. For more than 64 combinations start at --offset 0 and follow next_offset until null. Inspect results[].values and choices. --batch previews translations without writing. Columns approximate width.",
            "number_example": {"source":"{rank, ordinal, one {#st} two {#nd} few {#rd} other {#th}} · {n, decimal, one {# metre} other {# metres}}", "values":[{"rank":11,"n":"1"},{"rank":21,"n":"1.00"}]},
            "example": {"source": "{actor, select, female {She found} male {He found} other {They found}} {n, plural, one {# key} other {# keys}}.", "values":[{"actor":"female","n":1},{"actor":"other","n":2}]}
        })),
        [cmd, names @ ..] if cmd == "check" && !names.is_empty() => check(names),
        [cmd, lang, names @ ..] if cmd == "characters" && !names.is_empty() => {
            let data = tables(names)?;
            let refs: Vec<_> = data.iter().map(|(p, s)| (*p, s.as_str())).collect();
            let found = characters(&refs, lang).map_err(anyhow::Error::msg)?;
            Ok(json!({"ok":true, "target":lang, "count":found.len(),
                "text":found.iter().collect::<String>(), "ranges":ranges(&found)}))
        }
        [cmd, table, lang] if cmd == "add" => {
            let original = load(table)?;
            let updated = add(table, &original, lang)?;
            replace(table, &original, &updated)?;
            let listed = languages(table, &updated).map_err(anyhow::Error::msg)?;
            Ok(json!({"ok":true, "written":true, "target":lang, "languages":listed}))
        }
        [cmd, table, lang] if cmd == "pseudo" => Ok(serde_json::to_value(pseudo(table, lang)?)?),
        [cmd, table, target, flags @ ..] if cmd == "export" => {
            Ok(serde_json::to_value(export(table, target, flags)?)?)
        }
        [cmd, table, lang, id, values, flags @ ..] if cmd == "render" => {
            render::run(table, lang, id, values, flags).with_context(|| format!("{id} {lang}"))
        }
        [cmd, table, target, path] if cmd == "preview" || cmd == "apply" => {
            let batch: Batch = serde_json::from_str(&input(path)?)?;
            let original = load(table)?;
            let (updated, changes) = revise(&original, target, &batch)?;
            let issue = compile(&[(table, &updated)]).err();
            let write = cmd == "apply" && !changes.is_empty();
            if write {
                replace(table, &original, &updated)?;
            }
            Ok(
                json!({"ok":true, "written":write, "target":target, "changed":changes,
                "complete":issue.is_none(), "first_issue":issue}),
            )
        }
        _ => bail!("{USAGE}"),
    }
}

fn main() -> ExitCode {
    match execute(&env::args().skip(1).collect::<Vec<_>>()) {
        Ok(report) => {
            println!("{report}");
            if report["ok"] == false {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(error) => {
            println!("{}", json!({"ok":false, "error":format!("{error:#}")}));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
