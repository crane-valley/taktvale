use super::*;

fn table(id: &str, english: &str, other: &str) -> String {
    format!(
        "id\t{}\n{id}\t{english}{}\n",
        LANGUAGES.join("\t"),
        format!("\t{other}").repeat(9)
    )
}

#[test]
fn rows_are_typed_and_inputs_remain_data() {
    let input = table("Stock", "{name:msg}: {value}", r#"{value} / "{name:msg}"\"#);
    let compiled = compile(&[("stock", &input)]).unwrap();
    assert!(compiled.contains("r#name: &'a Message<'a>"));
    assert!(compiled.contains("r#value: &'a str"));
    assert!(compiled.contains(r#"\""#));
    let parts = parse("{value} / {name:msg}").unwrap().parts;
    assert_eq!(parts, [("", "value"), (" / ", "name")]);
    assert_eq!(compile(&[("stock", &input)]).unwrap(), compiled);
}

#[test]
fn broken_catalogs_fail_at_the_source_row() {
    let valid = table("Day", "Day {n}", "{n}日目");
    for bad in [
        valid.replacen("zh-CN", "zh-TW", 1),
        valid.replacen("Day\t", "Self\t", 1),
        valid.replacen("Day\t", "LANGUAGES\t", 1),
        valid.trim_end().rsplit_once('\t').unwrap().0.to_owned(),
        valid.trim_end().to_owned() + "\textra",
        valid.clone() + "\n",
        String::new(),
        valid.lines().next().unwrap().to_owned(),
    ] {
        assert!(compile(&[("chapter", &bad)]).is_err());
    }
    let err = compile(&[("one", &valid), ("two", &valid)]).unwrap_err();
    assert!(err.contains("two:2") && err.contains("duplicate"));
    for value in [
        "",
        "  ",
        "{}",
        "{n",
        "{n} }",
        "{n}{n}",
        "{n:msg}",
        "{bad-key}",
        "a\u{0}",
        "a\u{202e}",
        "{n}😀",
        "{k}",
        "nothing",
        &"x".repeat(1025),
    ] {
        let err = compile(&[("story", &table("Day", "Day {n}", value))]).unwrap_err();
        assert!(err.contains("story:2: Day ja"), "{err}");
    }
    assert!(compile(&[]).is_err());
    assert!(compile(&[("bad", &table("A }", "no", "no"))]).is_err());
    assert!(compile(&[("bad", &table("Id", "{self}", "{self}"))]).is_err());
}

#[test]
fn literal_only_products_need_no_interpolator() {
    let one = table("Settings", "Settings", "設定");
    let two = table("Go", "Go", "進む").replace('\n', "\r\n");
    let module = compile(&[("common", &one), ("game", &two)]).unwrap();
    assert!(!module.contains("fn join("));
    assert!(module.contains("Self::Go => std::borrow::Cow::Borrowed"));
    assert!(module.contains("Self::Settings => std::borrow::Cow::Borrowed"));
}

#[test]
fn translator_context_and_partial_drafts_are_only_authoring_data() {
    let plain = table("Map", "Map {n}", "{n}番の地図");
    let annotated = plain.replacen('\n', "\tcontext\n", 1).trim_end().to_owned()
        + "\tShort map title above the scene";
    assert_eq!(
        compile(&[("game", &plain)]),
        compile(&[("game", &annotated)])
    );
    let draft = annotated.replacen("{n}番の地図", "", 1);
    let entry = rows("game", &draft).unwrap()[0];
    assert_eq!(entry.text[1], "");
    assert_eq!(entry.context, "Short map title above the scene");
    assert!(compile(&[("game", &draft)]).is_err());
    assert!(translation(entry.text[0], "地図 {n}").is_ok());
    assert!(translation(entry.text[0], "地図 {n:msg}").is_err());
    assert!(
        rows(
            "game",
            &annotated.replace("Short map title above the scene", "")
        )
        .is_err()
    );
}
