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
    let mut columns = 48_u32;
    let mut lines = 5_usize;
    let mut batch = None;
    let mut offset = None;
    let mut args = flags.iter();
    while let Some(flag) = args.next() {
        let value = args.next().context(USAGE)?;
        match flag.as_str() {
            "--offset" if values == "--examples" && offset.is_none() => {
                offset = Some(value.parse()?)
            }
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
    let column = column(table, &catalog, lang)?;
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
    let (values, total) = if automatic {
        examples(&pattern, lang, offset)?
    } else {
        (serde_json::from_str(&input(values)?)?, 0)
    };
    let samples = match &values {
        Value::Array(cases) => cases.as_slice(),
        _ => std::slice::from_ref(&values),
    };
    ensure!((1..=64).contains(&samples.len()), "Provide 1..64 samples");
    let start = offset.unwrap_or(0);
    let mut results = Vec::new();
    for (i, sample) in samples.iter().enumerate() {
        let mut result = one(&pattern, lang, sample, columns, lines)
            .with_context(|| format!("sample {}", start + i))?;
        if automatic {
            result["values"] = sample.clone();
        }
        results.push(result);
    }
    let mut report = json!({"ok":true, "written":false, "target":lang, "id":id, "columns":columns, "lines":lines,
        "unit":"estimated_columns", "results":results});
    if automatic {
        let end = start + samples.len();
        report["examples_total"] = json!(total);
        report["offset"] = json!(start);
        report["next_offset"] = json!((end < total).then_some(end));
    }
    Ok(report)
}

pub(super) fn examples(
    pattern: &Pattern<'_>,
    lang: &str,
    offset: Option<usize>,
) -> Result<(Value, usize)> {
    let counts = pattern.example_counts(lang);
    let decimals = pattern.example_decimals(lang);
    let mut fields = Vec::new();
    let mut total = 1usize;
    for (&name, kind) in pattern.fields() {
        let options: Vec<Value> = match kind {
            Field::Text | Field::Message => vec![json!(format!("[{name}]"))],
            Field::Gender => GENDERS.into_iter().map(Value::from).collect(),
            Field::Plural | Field::Ordinal => {
                counts[name].iter().copied().map(Value::from).collect()
            }
            Field::Decimal => decimals[name].iter().copied().map(Value::from).collect(),
        };
        total = total
            .checked_mul(options.len())
            .context("Too many combinations. Pass explicit JSON samples")?;
        fields.push((name, options));
    }
    ensure!(
        total <= 64 || offset.is_some(),
        "{total} combinations. Use --examples --offset 0 and follow next_offset or pass explicit JSON samples"
    );
    let start = offset.unwrap_or(0);
    ensure!(start < total, "Offset {start} must be below {total}");
    let mut samples = Vec::new();
    for mut index in start..total.min(start.saturating_add(64)) {
        let mut sample = json!({});
        for (key, options) in fields.iter().rev() {
            sample[*key] = options[index % options.len()].clone();
            index /= options.len();
        }
        samples.push(sample);
    }
    Ok((Value::Array(samples), total))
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
            Field::Plural | Field::Ordinal => {
                let n = v
                    .as_u64()
                    .with_context(|| format!("{name} expects a nonnegative integer"))?;
                if *field == Field::Ordinal {
                    Argument::Ordinal(n)
                } else {
                    Argument::Count(n)
                }
            }
            Field::Decimal => {
                let value = v
                    .as_str()
                    .with_context(|| format!("{name} expects a decimal string such as \"1.00\""))?;
                Argument::Decimal(value.parse().map_err(|e| anyhow::anyhow!("{name}: {e}"))?)
            }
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
    let measure = |s: &str| u32::try_from(s.width()).ok();
    let layout = paginate(&text, lang, columns, lines, measure)
        .map_err(|e| anyhow::anyhow!("Cannot lay out sample: {e:?}"))?;
    let pages: Vec<Vec<_>> = layout
        .pages
        .iter()
        .map(|p| p.iter().map(|l| &*l.text).collect())
        .collect();
    let emergency = layout
        .pages
        .iter()
        .flatten()
        .filter(|l| l.emergency)
        .count();
    Ok(json!({"text":text,"choices":preview.choices,"pages":pages,"emergency_wraps":emergency}))
}

#[test]
fn a_preview_breaks_lines_by_the_rule_of_its_language() {
    let pattern = parse("밤하늘에 불꽃놀이가", Some("ko"), true).unwrap();
    let preview = one(&pattern, "ko", &json!({}), 12, 5).unwrap();
    assert_eq!(preview["pages"], json!([["밤하늘에", "불꽃놀이가"]]));
}
