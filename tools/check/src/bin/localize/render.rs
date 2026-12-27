use super::*;
use taktvale_localization::{Argument, layout::paginate};
use unicode_width::UnicodeWidthStr;

pub(super) fn run(
    table: &str,
    lang: &str,
    id: &str,
    values: &str,
    flags: &[String],
) -> Result<Value> {
    let column = column(lang)?;
    let mut columns = 48_u32;
    let mut lines = 5_usize;
    let mut batch = None;
    let mut args = flags.iter();
    while let Some(flag) = args.next() {
        let value = args.next().context(USAGE)?;
        match flag.as_str() {
            "--columns" => columns = value.parse()?,
            "--lines" => lines = value.parse()?,
            "--batch" if batch.is_none() => batch = Some(value),
            _ => bail!("{USAGE}"),
        }
    }
    ensure!(
        (1..=512).contains(&columns) && (1..=100).contains(&lines),
        "Expected 1..512 columns and 1..100 lines"
    );
    let mut catalog = load(table)?;
    if let Some(path) = batch {
        ensure!(path != "-" || values != "-", "Only one input can use stdin");
        let job: Batch = serde_json::from_str(&input(path)?)?;
        catalog = revise(&catalog, lang, &job)?.0;
    }
    let row = rows(table, &catalog)
        .map_err(anyhow::Error::msg)?
        .into_iter()
        .find(|r| r.id == id)
        .context("Unknown message ID")?;
    let pattern = parse(row.text[column], Some(lang), row.dialogue).map_err(anyhow::Error::msg)?;
    let automatic = values == "--examples";
    let values: Value = if automatic {
        examples(&pattern, lang)?
    } else {
        serde_json::from_str(&input(values)?)?
    };
    let samples = match &values {
        Value::Array(cases) => cases.as_slice(),
        _ => std::slice::from_ref(&values),
    };
    ensure!((1..=64).contains(&samples.len()), "Provide 1..64 samples");
    let mut results = Vec::new();
    for (i, sample) in samples.iter().enumerate() {
        let mut result =
            one(&pattern, lang, sample, columns, lines).with_context(|| format!("sample {i}"))?;
        if automatic {
            result["values"] = sample.clone();
        }
        results.push(result);
    }
    Ok(
        json!({"ok":true, "written":false, "target":lang, "id":id, "columns":columns, "lines":lines,
        "unit":"estimated_columns", "results":results}),
    )
}

pub(super) fn examples(pattern: &Pattern<'_>, lang: &str) -> Result<Value> {
    let counts = pattern.example_counts(lang);
    let mut samples = vec![json!({})];
    for (&name, kind) in pattern.fields() {
        let options: Vec<Value> = match kind {
            Field::Text | Field::Message => vec![json!(format!("[{name}]"))],
            Field::Gender => GENDERS.into_iter().map(Value::from).collect(),
            Field::Plural => counts[name].iter().copied().map(Value::from).collect(),
        };
        ensure!(
            samples.len() * options.len() <= 64,
            "More than 64 combinations. Pass explicit JSON samples instead of --examples"
        );
        if let [value] = &options[..] {
            for sample in &mut samples {
                sample[name] = value.clone();
            }
            continue;
        }
        let mut next = Vec::new();
        for sample in samples {
            for option in &options {
                let mut case = sample.clone();
                case[name] = option.clone();
                next.push(case);
            }
        }
        samples = next;
    }
    Ok(Value::Array(samples))
}

fn one(
    pattern: &Pattern<'_>,
    lang: &str,
    sample: &Value,
    columns: u32,
    lines: usize,
) -> Result<Value> {
    let obj = sample.as_object().context("Expected an object")?;
    let mut args = BTreeMap::new();
    for (&name, field) in pattern.fields() {
        let v = obj.get(name).with_context(|| format!("Missing {name}"))?;
        let arg = match field {
            Field::Plural => Argument::Count(
                v.as_u64()
                    .with_context(|| format!("{name} expects a nonnegative integer"))?,
            ),
            Field::Gender => Argument::Gender(
                v.as_str()
                    .with_context(|| format!("{name} expects a gender"))?,
            ),
            Field::Text | Field::Message => {
                let s = v.as_str().with_context(|| format!("{name} expects text"))?;
                ensure!(
                    s.len() <= 16_384 && !s.chars().any(|c| c.is_control() || c.len_utf16() != 1),
                    "{name} expects at most 16384 bytes of plain BMP text"
                );
                Argument::Text(s)
            }
        };
        args.insert(name, arg);
    }
    ensure!(
        args.len() == obj.len(),
        "Unexpected argument. Expected {:?}",
        pattern.fields()
    );
    let preview = pattern.preview(lang, &args).map_err(anyhow::Error::msg)?;
    let text = preview.text;
    let layout = paginate(&text, columns, lines, |s| u32::try_from(s.width()).ok())
        .map_err(|e| anyhow::anyhow!("Cannot lay out sample: {e:?}"))?;
    let pages: Vec<Vec<_>> = layout
        .pages
        .iter()
        .map(|p| p.iter().map(|l| l.text).collect())
        .collect();
    let emergency = layout
        .pages
        .iter()
        .flatten()
        .filter(|l| l.emergency)
        .count();
    Ok(json!({"text":text,"choices":preview.choices,"pages":pages,"emergency_wraps":emergency}))
}
