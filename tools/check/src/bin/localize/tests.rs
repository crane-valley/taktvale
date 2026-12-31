use super::*;
use tempfile::TempDir;

fn sample(wood: &str, count: &str) -> String {
    format!(
        "id\t{}\tcontext\r\nWood\tWood\t{wood}{}\tResource name\r\nStock\tStock {{n}}\t{count}{}\tAmount in storage",
        LANGUAGES.join("\t"),
        "\tWood".repeat(8),
        "\tStock {n}".repeat(8)
    )
}

struct Files {
    root: TempDir,
    table: String,
    batch: String,
}

impl Files {
    fn new(data: &str) -> Self {
        let root = tempfile::tempdir().unwrap();
        let table = root
            .path()
            .join("Public game.tsv")
            .to_str()
            .unwrap()
            .to_owned();
        let batch = root.path().join("job.json").to_str().unwrap().to_owned();
        fs::write(&table, data).unwrap();
        Self { root, table, batch }
    }

    fn update(&self, verb: &str, job: &impl Serialize) -> Result<Value> {
        fs::write(&self.batch, serde_json::to_vec(job)?).unwrap();
        execute(&[
            verb.into(),
            self.table.clone(),
            "ja".into(),
            self.batch.clone(),
        ])
    }
}

#[test]
fn filter_drafts_and_compare_by_id_even_after_a_reorder() {
    let current = sample("", "在庫 {qty}");
    let files = Files::new(&current);
    let mut draft = export(&files.table, "ja", &["--pending".into()]).unwrap();
    assert_eq!(draft.entries.len(), 2);
    assert_eq!(draft.entries[0].reason.as_deref(), Some("missing"));
    assert_eq!(draft.entries[1].reason.as_deref(), Some("invalid"));
    assert_eq!(draft.entries[1].context, "Amount in storage");
    draft.entries[0].translation = Some("木材".into());
    let preview = files.update("preview", &draft).unwrap();
    assert_eq!(preview["written"], false);
    assert_eq!(preview["changed"], json!(["Wood"]));
    assert_eq!(preview["complete"], false);
    assert_eq!(load(&files.table).unwrap(), current);
    assert_eq!(files.update("apply", &draft).unwrap()["written"], true);
    assert_eq!(load(&files.table).unwrap(), sample("木材", "在庫 {qty}"));
    let check = ["check".into(), files.table.clone()];
    assert!(execute(&check).is_err());
    let mut rest = export(&files.table, "ja", &["--pending".into()]).unwrap();
    assert_eq!(rest.entries.len(), 1);
    rest.entries[0].translation = Some("在庫 {n}".into());
    assert_eq!(files.update("apply", &rest).unwrap()["complete"], true);
    assert_eq!(execute(&check).unwrap()["messages"], 2);
    assert_eq!(load(&files.table).unwrap(), sample("木材", "在庫 {n}"));

    let old = sample("木材", "在庫 {n}").replace("Stock {n}", "Old {n}");
    let lines: Vec<_> = old.lines().collect();
    fs::write(&files.batch, [lines[0], lines[2], lines[1]].join("\n")).unwrap();
    let changes = export(&files.table, "ja", &["--since".into(), files.batch.clone()]).unwrap();
    assert_eq!(changes.entries.len(), 1);
    let entry = &changes.entries[0];
    assert_eq!(entry.reason.as_deref(), Some("source_changed"));
    assert_eq!(entry.previous_source.as_deref(), Some("Old {n}"));
    assert_eq!(entry.source, "Stock {n}");
}

#[test]
fn source_can_be_japanese_and_parallel_edits_keep_other_languages() {
    let original = sample("木", "在庫 {n}");
    let files = Files::new(&original);
    let mut change = export(&files.table, "ja", &[]).unwrap();
    change.entries[0].translation = Some("木材".into());
    let other = original.replace("\tWood\tWood\t", "\t木料\t木材\t");
    assert_ne!(original, other);
    fs::write(&files.table, &other).unwrap();
    files.update("apply", &change).unwrap();
    assert_eq!(
        load(&files.table).unwrap(),
        other.replace("\t木\t", "\t木材\t")
    );
    assert!(files.update("apply", &change).is_err());

    let mut english = export(
        &files.table,
        "en",
        &["--from".into(), "ja".into(), "--id".into(), "Wood".into()],
    )
    .unwrap();
    assert_eq!(english.entries.len(), 1);
    assert_eq!(english.entries[0].source, "木材");
    english.entries[0].translation = Some("Timber".into());
    let (output, ids) = revise(&load(&files.table).unwrap(), "en", &english).unwrap();
    assert!(output.contains("Wood\tTimber\t木材\t"));
    assert_eq!(ids, ["Wood"]);
    assert!(export(&files.table, "en", &[]).is_err());
    assert!(export(&files.table, "unknown", &[]).is_err());
    assert!(export(&files.table, "ja", &["--id".into(), "Gone".into()]).is_err());
}

#[test]
fn stale_or_invalid_batches_cannot_partially_modify_the_file() {
    let original = sample("木", "在庫 {n}");
    let files = Files::new(&original);
    let mut draft = export(&files.table, "ja", &[]).unwrap();
    draft.entries[0].translation = Some("木材".into());
    let good = serde_json::to_value(draft).unwrap();
    for bad in ["", "{}", "{n:msg}", "{k}", "bad\t{n}", "bad\n{n}", "{n}{n}"] {
        let mut job = good.clone();
        job["entries"][1]["translation"] = json!(bad);
        assert!(files.update("apply", &job).is_err());
    }
    for key in ["id", "source", "current", "context", "path"] {
        let mut job = good.clone();
        job["entries"][0][key] = json!("New");
        assert!(files.update("apply", &job).is_err());
    }
    for key in ["format", "target", "path"] {
        let mut job = good.clone();
        job[key] = json!("zh-CN");
        assert!(files.update("apply", &job).is_err());
    }
    let mut duplicate = good.clone();
    duplicate["entries"][1] = good["entries"][0].clone();
    assert!(files.update("apply", &duplicate).is_err());
    assert_eq!(load(&files.table).unwrap(), original);

    let reserved = files.root.path().join(".Public game.tsv.localize.tmp");
    fs::write(&reserved, "other writer").unwrap();
    assert!(files.update("apply", &good).is_err());
    assert_eq!(load(&reserved.to_string_lossy()).unwrap(), "other writer");
    assert_eq!(load(&files.table).unwrap(), original);
}

#[test]
fn missing_notes_are_optional_and_catalog_sets_reject_conflicting_ids() {
    let original = sample("木材", "在庫 {n}");
    let plain = original
        .lines()
        .map(|s| s.rsplit_once('\t').unwrap().0)
        .collect::<Vec<_>>()
        .join("\n");
    let files = Files::new(&plain);
    let job = export(&files.table, "ja", &[]).unwrap();
    assert!(job.entries[0].context.is_empty());
    assert_eq!(files.update("apply", &job).unwrap()["written"], false);
    let duplicate = ["check".into(), files.table.clone(), files.table.clone()];
    assert!(execute(&duplicate).is_err());
}

fn passage() -> String {
    let mut cells = [""; 10];
    cells[0] = "{who, select, male {He has} other {They have}} {n, plural, one {# key} other {# keys}}.{@page}{name}, {item:msg}";
    cells[1] =
        "{who, select, other {所持品}}は{n, plural, other {鍵#個}}。{@page}{name}、{item:msg}";
    format!(
        "dialogue\t{}\tcontext\nNote\t{}\tFirst page in a journal\n",
        LANGUAGES.join("\t"),
        cells.join("\t")
    )
}

#[test]
fn export_target_specific_rules_and_revalidate_every_edited_case() {
    let original = passage();
    let files = Files::new(&original);
    let mut batch = export(
        &files.table,
        "ru",
        &["--from".into(), "ja".into(), "--pending".into()],
    )
    .unwrap();
    let info = batch.entries[0].requirements.as_ref().unwrap();
    assert_eq!(
        info["plural_required"],
        json!(["one", "few", "many", "other"])
    );
    assert_eq!(info["select_required"], json!(["other"]));
    assert_eq!(
        info["fields"],
        json!({"n":"plural","who":"select","name":"text","item":"message"})
    );
    let valid = "{who, select, other {Найдено}} {n, plural, one {# ключ} few {# ключа} many {# ключей} other {# ключа}}.{@p}{name} {item:msg}";
    for broken in [
        valid.replace(" few {# ключа}", ""),
        valid.replace("{item:msg}", "{item}"),
        valid.replace("{name}", ""),
        valid.replace("other {Найдено}", "female {Найдено}"),
        valid.replace("one {# ключ}", "one {# {extra}}"),
        valid.replace("{@p}", "{@wait}"),
        valid.replace("many {# ключей}", "many {# ключей} many {#}"),
    ] {
        batch.entries[0].translation = Some(broken);
        assert!(revise(&original, "ru", &batch).is_err());
    }
    batch.entries[0].translation = Some(valid.into());
    assert!(revise(&original, "ru", &batch).is_ok());
    batch.entries[0].requirements = None;
    assert!(revise(&original, "ru", &batch).is_err());
    assert_eq!(load(&files.table).unwrap(), original);
    let bad = original.replace("鍵#個", "鍵#個} one {鍵");
    fs::write(&files.table, bad).unwrap();
    let pending = export(&files.table, "ja", &["--pending".into()]).unwrap();
    assert_eq!(pending.entries[0].reason.as_deref(), Some("invalid"));
}

#[test]
fn render_many_proposed_samples_without_publishing_and_detect_stale_work() {
    let original = passage();
    let files = Files::new(&original);
    let mut proposal = export(&files.table, "ja", &[]).unwrap();
    let value =
        "{who, select, other {荷物}}は{n, plural, other {鍵#個}}。{@br}{name}{@page}{item:msg}";
    proposal.entries[0].translation = Some(value.into());
    files.update("preview", &proposal).unwrap();
    let path = files.root.path().join("values.json");
    let args = [
        "render".into(),
        files.table.clone(),
        "ja".into(),
        "Note".into(),
        path.to_str().unwrap().into(),
        "--batch".into(),
        files.batch.clone(),
        "--columns".into(),
        "24".into(),
        "--lines".into(),
        "2".into(),
    ];
    let sample = json!({"n":5,"who":"neuter","name":"{n}","item":"工具"});
    let samples = json!([sample,{"n":0,"who":"female","name":"A","item":"B"}]);
    fs::write(&path, samples.to_string()).unwrap();
    let preview = execute(&args).unwrap();
    assert_eq!(preview["written"], false);
    assert_eq!(
        preview["results"][0]["pages"],
        json!([["荷物は鍵5個。", "{n}"], ["工具"]])
    );
    assert_eq!(preview["results"][0]["emergency_wraps"], 0);
    assert_eq!(
        preview["results"][0]["choices"],
        json!({"who":"other","n":"other"})
    );
    assert_eq!(preview["results"][1]["text"], "荷物は鍵0個。\nA\x0cB");
    assert_eq!(load(&files.table).unwrap(), original);
    assert!(execute(&args[..args.len() - 1]).is_err());
    for bad in [
        json!(33),
        json!({}),
        json!([]),
        json!([sample, null]),
        json!(vec![&sample; 65]),
    ] {
        fs::write(&path, bad.to_string()).unwrap();
        assert!(execute(&args).is_err());
    }
    for (key, val) in [
        ("n", json!(-1)),
        ("n", json!(1.25)),
        ("n", json!("3")),
        ("who", json!("invalid")),
        ("extra", json!(3)),
        ("item", json!("\n")),
    ] {
        let mut bad = sample.clone();
        bad[key] = val;
        fs::write(&path, bad.to_string()).unwrap();
        assert!(execute(&args).is_err());
    }
    fs::write(&path, sample.to_string()).unwrap();
    let mut narrow = args.clone();
    narrow[8] = "1".into();
    assert!(execute(&narrow).is_err());
    narrow[8] = "0".into();
    assert!(execute(&narrow).is_err());
    fs::write(&files.table, original.replace("First page", "Second page")).unwrap();
    assert!(execute(&args).is_err());
}

#[test]
fn examples_preview_target_boundaries_nested_exact_cases_and_defaults() {
    let original = passage();
    let files = Files::new(&original);
    let mut job = export(&files.table, "ru", &[]).unwrap();
    job.entries[0].translation = Some(
        "{who, select, female {{n, plural, =37 {Особый ключ} one {# ключ} few {# ключа} many {# ключей} other {# ключа}}} other {{n, plural, one {# ключ} few {# ключа} many {# ключей} other {# ключа}}}}{@page}{name} {item:msg}".into()
    );
    fs::write(&files.batch, serde_json::to_vec(&job).unwrap()).unwrap();
    let args = [
        "render".into(),
        files.table.clone(),
        "ru".into(),
        "Note".into(),
        "--examples".into(),
        "--batch".into(),
        files.batch.clone(),
    ];
    let report = execute(&args).unwrap();
    let cases = report["results"].as_array().unwrap();
    assert_eq!(cases.len(), 52);
    let find = |who: &str, n: u64| {
        cases
            .iter()
            .find(|v| v["values"]["who"] == who && v["values"]["n"] == n)
            .unwrap()
    };
    assert_eq!(find("female", 37)["choices"]["n"], "=37");
    assert_eq!(
        find("female", 37)["pages"],
        json!([["Особый ключ"], ["[name] [item]"]])
    );
    assert_eq!(
        find("neuter", 37)["choices"],
        json!({"who":"other","n":"many"})
    );
    assert_eq!(find("male", 12)["choices"]["n"], "many");
    assert_eq!(find("female", 21)["choices"]["n"], "one");
    assert_eq!(find("other", 22)["choices"]["n"], "few");
    assert_eq!(load(&files.table).unwrap(), original);
    let plural = "{n, plural, one {#} many {#} other {#}}";
    let p = parse(plural, Some("fr"), true).unwrap();
    assert_eq!(
        render::examples(&p, "fr", None).unwrap().0[3]["n"],
        1_000_000
    );
    let multiple = (0..4)
        .map(|i| format!("{{g{i}, select, other {{label}}}}"))
        .collect::<String>();
    let p = parse(&multiple, Some("de"), true).unwrap();
    assert!(render::examples(&p, "de", None).is_err());
    let p = parse("Hello", Some("de"), true).unwrap();
    assert_eq!(render::examples(&p, "de", None).unwrap().0, json!([{}]));
}

#[test]
fn column_preview_marks_unbreakable_word_splits_and_never_interprets_values() {
    let source = sample("木材", "在庫 {n}");
    let files = Files::new(&source);
    fs::write(&files.batch, r#"{"n":"{@page}"}"#).unwrap();
    let args = [
        "render".into(),
        files.table.clone(),
        "en".into(),
        "Stock".into(),
        files.batch.clone(),
        "--columns".into(),
        "5".into(),
        "--lines".into(),
        "1".into(),
    ];
    let report = execute(&args).unwrap();
    assert_eq!(report["results"][0]["text"], "Stock {@page}");
    assert!(report["results"][0]["emergency_wraps"].as_u64().unwrap() > 0);
    assert_eq!(report["results"][0]["pages"].as_array().unwrap().len(), 3);
    assert_eq!(load(&files.table).unwrap(), source);
}

fn number_draft() -> String {
    format!(
        "dialogue\t{}\nRoute\t{{n, decimal, one {{# mile}} other {{# miles}}}}{{@br}}{{pos, ordinal, one {{#st}} two {{#nd}} few {{#rd}} other {{#th}}}}{}\n",
        LANGUAGES.join("\t"),
        "\t".repeat(9)
    )
}

#[test]
fn export_and_preview_preserve_numeric_intent_in_a_pending_translation() {
    let source = number_draft();
    let files = Files::new(&source);
    let mut job = export(&files.table, "es-ES", &["--pending".into()]).unwrap();
    let info = job.entries[0].requirements.clone().unwrap();
    assert_eq!(info["fields"], json!({"n":"decimal","pos":"ordinal"}));
    assert_eq!(info["decimal_required"], json!(["one", "many", "other"]));
    assert_eq!(info["decimal_input"]["display_separator"], ",");
    assert_eq!(info["ordinal_required"], json!(["one", "other"]));
    let valid = "{pos, ordinal, one {#.er} other {#.º}}{@br}{n, decimal, =0.001 {# exact} one {# milla} many {# de millas} other {# millas}}";
    for invalid in [
        valid.replace("one {#.er} ", ""),
        valid.replace("many {# de millas} ", ""),
        valid.replace("ordinal", "select"),
        valid.replace("decimal", "plural"),
    ] {
        job.entries[0].translation = Some(invalid);
        assert!(revise(&source, "es-ES", &job).is_err());
    }
    job.entries[0].translation = Some(valid.into());
    fs::write(&files.batch, serde_json::to_vec(&job).unwrap()).unwrap();
    let args = [
        "render".into(),
        files.table.clone(),
        "es-ES".into(),
        "Route".into(),
        "--examples".into(),
        "--batch".into(),
        files.batch.clone(),
        "--offset".into(),
        "0".into(),
    ];
    let first = execute(&args).unwrap();
    assert_eq!(first["examples_total"], 13 * 15);
    let mut seen = BTreeSet::new();
    let mut page = first;
    let mut found = false;
    loop {
        assert_eq!(page["offset"], seen.len());
        let cases = page["results"].as_array().unwrap();
        assert!(!cases.is_empty() && cases.len() <= 64);
        for case in cases {
            let v = &case["values"];
            assert!(seen.insert(v.to_string()));
            if *v == json!({"n":"1.00","pos":13}) {
                assert_eq!(case["choices"], json!({"n":"one","pos":"one"}));
                assert_eq!(case["pages"], json!([["13.er", "1,00 milla"]]));
                found = true;
            }
            if v["n"] == "0.001" {
                assert_eq!(case["choices"]["n"], "=0.001");
            }
        }
        if page["next_offset"].is_null() {
            break;
        }
        let mut next = args.clone();
        next[8] = page["next_offset"].to_string();
        page = execute(&next).unwrap();
    }
    assert!(found);
    assert_eq!(seen.len(), 195);
    assert_eq!(load(&files.table).unwrap(), source);
    job.entries[0].requirements.as_mut().unwrap()["ordinal_required"] = json!(["other"]);
    assert!(revise(&source, "es-ES", &job).is_err());
}

#[test]
fn render_rejects_lossy_json_and_invalid_sample_windows() {
    let files = Files::new(&number_draft());
    let mut args = vec![
        "render".into(),
        files.table.clone(),
        "en".into(),
        "Route".into(),
        files.batch.clone(),
    ];
    for value in [
        json!({"n":1.0,"pos":1}),
        json!({"n":1,"pos":1}),
        json!({"n":"1,0","pos":1}),
        json!({"n":"01","pos":1}),
        json!({"n":"1.00","pos":"1"}),
        json!({"n":"1.0","pos":1.5}),
        json!({"n":"0.1","pos":-1}),
    ] {
        fs::write(&files.batch, value.to_string()).unwrap();
        assert!(execute(&args).is_err(), "{value}");
    }
    fs::write(
        &files.batch,
        r#"[{"n":"1","pos":11},{"n":"1.00","pos":21}]"#,
    )
    .unwrap();
    let report = execute(&args).unwrap();
    assert_eq!(report["results"][0]["text"], "1 mile\n11th");
    assert_eq!(report["results"][1]["text"], "1.00 miles\n21st");
    args.extend(["--offset".into(), "0".into()]);
    assert!(execute(&args).is_err());
    args[4] = "--examples".into();
    assert!(execute(&args[..5]).is_err());
    args[6] = "150".into();
    assert!(execute(&args).is_err());
    let many = (0..40)
        .map(|i| format!("{{q{i}, ordinal, one {{#}} two {{#}} few {{#}} other {{#}}}}"))
        .collect::<String>();
    let p = parse(&many, Some("en"), true).unwrap();
    assert!(render::examples(&p, "en", Some(0)).is_err());
}

#[test]
fn a_catalog_takes_work_only_for_the_languages_it_lists() {
    let original = "id\ten\tde\tcontext\r\nKeys\t{n, plural, one {# key} other {# keys}}\t\tPocket\r\nWood\tWood\tHolz\tResource name\r\n";
    let files = Files::new(original);
    let (table, batch) = (files.table.as_str(), files.batch.as_str());
    let run = |args: &[&str]| execute(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    let german = "{n, plural, one {# Taste} other {# Tasten}}";
    let mut job = export(table, "de", &["--pending".into()]).unwrap();
    assert_eq!(job.entries.len(), 1);
    job.entries[0].translation = Some(german.into());
    fs::write(batch, serde_json::to_vec(&job).unwrap()).unwrap();
    let preview = run(&["preview", table, "de", batch]).unwrap();
    assert_eq!(preview["complete"], true);
    let render = [
        "render",
        table,
        "de",
        "Keys",
        "--examples",
        "--batch",
        batch,
    ];
    let texts = run(&render).unwrap()["results"].to_string();
    assert!(texts.contains("1 Taste") && texts.contains("2 Tasten"));
    let draft = run(&["check", table]).unwrap();
    assert_eq!(draft["ok"], false);
    assert_eq!(draft["missing"], json!({"de":["Keys"]}));
    assert_eq!(
        run(&["apply", table, "de", batch]).unwrap()["written"],
        true
    );
    let updated = original.replace("\t\t", &format!("\t{german}\t"));
    assert_eq!(load(table).unwrap(), updated);
    let check = run(&["check", table]).unwrap();
    assert_eq!(check["languages"], json!(["en", "de"]));
    assert_eq!(check["ok"], true);
    assert_eq!(check["missing"], json!({}));

    fs::write(
        batch,
        "id\ten\tja\tde\nWood\tWood\t木材\tAltholz\nKeys\tKeys\t鍵\tTasten\n",
    )
    .unwrap();
    let flags = ["--from", "de", "--since", batch, "--id", "Wood"].map(String::from);
    let changes = export(table, "en", &flags).unwrap();
    assert_eq!(
        changes.entries[0].previous_source.as_deref(),
        Some("Altholz")
    );
    let mixed = run(&["check", table, batch]).unwrap_err().to_string();
    assert!(mixed.contains(table) && mixed.contains(batch), "{mixed}");

    job.target = "ja".into();
    fs::write(batch, serde_json::to_vec(&job).unwrap()).unwrap();
    for args in [
        &["export", table, "ja"][..],
        &["export", table, "de", "--from", "ja"],
        &["render", table, "ja", "Wood", "--examples"],
        &["preview", table, "ja", batch],
        &["apply", table, "ja", batch],
    ] {
        let error = format!("{:#}", run(args).unwrap_err());
        assert!(error.contains("has no language ja. Use en, de"), "{error}");
    }
    assert_eq!(load(table).unwrap(), updated);
}

#[test]
fn a_new_language_gets_an_empty_column_in_canonical_order() {
    let plain = "id\ten\r\nWood\tWood\r\nGo\tGo";
    let files = Files::new(plain);
    let run = |command: &str, lang: &str| {
        execute(&[command, &files.table, lang].map(String::from)).map_err(|e| e.to_string())
    };
    assert_eq!(run("add", "ru").unwrap()["languages"], json!(["en", "ru"]));
    assert_eq!(
        load(&files.table).unwrap(),
        "id\ten\tru\r\nWood\tWood\t\r\nGo\tGo\t"
    );
    let noted = "dialogue\ten\tde\tcontext\nWood\tWood\tHolz\tResource name\nGo\tGo\t\tMenu\n";
    fs::write(&files.table, noted).unwrap();
    for lang in ["ru", "ja"] {
        assert_eq!(run("add", lang).unwrap()["written"], true);
    }
    let grown = "dialogue\ten\tja\tde\tru\tcontext\nWood\tWood\t\tHolz\t\tResource name\nGo\tGo\t\t\t\tMenu\n";
    assert_eq!(load(&files.table).unwrap(), grown);
    for (lang, reason) in [
        ("de", "already lists de"),
        ("en", "already lists en"),
        ("it", "Unknown language it"),
    ] {
        let error = run("add", lang).unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
    assert_eq!(load(&files.table).unwrap(), grown);
    let check = execute(&["check".into(), files.table.clone()]).unwrap();
    assert_eq!(check["ok"], false);
    assert_eq!(check["error"], "Missing translations: 5");
    assert_eq!(
        check["missing"],
        json!({"ja":["Wood","Go"],"de":["Go"],"ru":["Wood","Go"]})
    );
}

#[test]
fn a_slip_is_a_warning_and_leaves_the_check_passed() {
    let files = Files::new("id\ten\tfr\nMade\tCrafted: {n}\tFabrication : {n}\nGo\tGo\tAller\n");
    let check = execute(&["check".into(), files.table.clone()]).unwrap();
    assert_eq!(check["ok"], true);
    let warnings = check["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1);
    assert_eq!(
        (&warnings[0]["id"], &warnings[0]["language"]),
        (&json!("Made"), &json!("fr"))
    );
}

#[test]
fn stand_in_text_is_a_batch_that_apply_accepts() {
    let files = Files::new(&passage());
    let run = |args: &[&str]| execute(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    let (table, batch) = (files.table.as_str(), files.batch.as_str());
    let job = run(&["pseudo", table, "ru"]).unwrap();
    assert_eq!(job["format"], FORMAT);
    fs::write(batch, job.to_string()).unwrap();
    let applied = run(&["apply", table, "ru", batch]).unwrap();
    assert_eq!(applied["changed"], json!(["Note"]));
    let missing = run(&["check", table]).unwrap()["missing"].clone();
    assert!(missing["ru"].is_null() && !missing["de"].is_null());
    assert!(run(&["pseudo", table, "en"]).is_err());

    let long = format!("id\ten\tru\nLong\t{}\t\nGo\tGo\t\n", "wood ".repeat(200));
    fs::write(table, long).unwrap();
    let job = run(&["pseudo", table, "ru"]).unwrap();
    assert!(job["entries"][0]["translation"].is_null());
    assert_eq!(job["entries"][1]["translation"], "[Goж]");
}

#[test]
fn characters_are_listed_as_text_and_as_ranges() {
    let files = Files::new(
        "id\ten\tde\nWay\t{n, plural, one {# km} other {# km}}\t{n, plural, one {# m} other {# ä}}\n",
    );
    let words = files.batch.clone();
    fs::write(&words, "id\ten\tde\nTea\tTea\tTee\n").unwrap();
    let mut args = ["characters", "de", &files.table, &words].map(String::from);
    let report = execute(&args).unwrap();
    assert_eq!(report["text"], " 0123456789Temä");
    assert_eq!(
        report["ranges"],
        "U+0020,U+0030-0039,U+0054,U+0065,U+006D,U+00E4"
    );
    args[1] = "fr".into();
    assert!(execute(&args).is_err());
    assert!(execute(&args[..2]).is_err());
}
