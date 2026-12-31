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
    let reversed = parse("{value} / {name:msg}", Some("ja"), false).unwrap();
    let args = [
        ("name", Argument::Text("a")),
        ("value", Argument::Text("2")),
    ]
    .into();
    assert_eq!(reversed.preview("ja", &args).unwrap().text, "2 / a");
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

#[test]
fn integer_cardinals_cover_the_supported_locale_boundaries() {
    for tag in LANGUAGES {
        let expected = match tag {
            "en" | "de" => ["other", "one", "other", "other"],
            "fr" | "pt-BR" => ["one", "one", "other", "many"],
            "es-ES" => ["other", "one", "other", "many"],
            "ru" => ["many", "one", "few", "many"],
            _ => ["other"; 4],
        };
        assert_eq!(
            [0, 1, 2, 1_000_000].map(|n| cardinal(tag, n)),
            expected,
            "{tag}"
        );
        for n in [0, 1, 2, 3, 5, 11, 21, 1_000_000, u64::MAX] {
            assert!(categories(tag).contains(&cardinal(tag, n)));
        }
    }
    for (label, counts) in [
        ("one", &[1, 21, 101, 121][..]),
        ("few", &[2, 3, 4, 22, 24, 102, 104, 124]),
        (
            "many",
            &[
                0,
                5,
                10,
                11,
                12,
                13,
                14,
                15,
                20,
                100,
                111,
                112,
                114,
                u64::MAX,
            ],
        ),
    ] {
        for &count in counts {
            assert_eq!(cardinal("ru", count), label);
        }
    }
}

#[test]
fn match_exact_values_first_and_interpolate_only_the_chosen_sentence() {
    let pattern=parse("{n, plural, one {# boat} other {# boats} =0 {None} =1 {Exactly ## #}}. {who, select, female {Her turn} other {Next turn}}.",Some("en"),false).unwrap();
    let args = |n, g| [("n", Argument::Count(n)), ("who", Argument::Gender(g))].into();
    assert_eq!(
        pattern.preview("en", &args(1, "female")).unwrap().text,
        "Exactly # 1. Her turn."
    );
    assert_eq!(
        pattern.preview("en", &args(0, "neuter")).unwrap().text,
        "None. Next turn."
    );
    assert_eq!(
        pattern.preview("en", &args(7, "other")).unwrap().text,
        "7 boats. Next turn."
    );
    let exact = pattern.preview("en", &args(0, "neuter")).unwrap();
    assert_eq!(exact.choices, [("who", "other"), ("n", "=0")].into());
    assert!(pattern.preview("en", &args(1, "unknown")).is_err());
    assert!(
        pattern
            .preview(
                "en",
                &[
                    ("n", Argument::Text("7")),
                    ("who", Argument::Gender("male"))
                ]
                .into()
            )
            .is_err()
    );
    let mixed = parse(
        "{n, plural, one {#} other {#}} / {m, plural, one {#} other {#}}",
        Some("en"),
        false,
    )
    .unwrap();
    let args = [("n", Argument::Count(1)), ("m", Argument::Count(2))].into();
    assert_eq!(mixed.preview("en", &args).unwrap().text, "1 / 2");
}

#[test]
fn reject_ambiguous_cases_and_argument_loss_at_any_depth() {
    for invalid in [
        "{n, plural, one {#}}",
        "{n, plural, other {#}}",
        "{n, plural, one {#} one {#} other {#}}",
        "{n, plural, one {#} other {#} few {#}}",
        "{n, plural, one {#} other {#} =01 {#}}",
        "{n, plural, one {#} other {#} =18446744073709551616 {#}}",
        "{n, plural, one {} other {#}}",
        "{n, plural, one {#} other {x} =0 {x} =0 {x}}",
        "{n, ordinal, other {#}}",
        "{n, select, male {#}}",
        "{n, select, unknown {x} other {y}}",
        "{n, select, male {x} other {y}",
        "{n, select, other {{n}}}",
        "{n, select, other {}}",
        "{n, select, other {x} trailing}",
        "{n, select, male {{item}} other {{item:msg}}}",
        "{n, select, male {{count, plural, one {{a}} other {# {a}}}} other {none}}",
        "{n, select, other {{name}}} {name}",
        "{n, plural, one {{s}} other {{x}}}",
        "{n, plural, one {x} other {y}} {n}",
        "{n, plural, one {a} other {z}}}",
        "{@p}",
        "{@br}",
        "{@page}",
        "{@wrong}",
        "x\u{2028}bad",
    ] {
        assert!(parse(invalid, Some("en"), false).is_err(), "{invalid}");
    }
    let nested = (0..5).fold("x".to_owned(), |s, i| {
        format!("{{a{i}, select, other {{{s}}}}}")
    });
    assert!(parse(&nested, Some("en"), true).is_err());
    let simple = "{n, plural, one {#} other {#}}";
    for lang in ["fr", "pt-BR", "es-ES", "ru", "ja", "zh-CN", "fr-FR"] {
        assert!(parse(simple, Some(lang), false).is_err(), "{lang}");
    }
    let invalid = table("Boats", simple, "{n}");
    assert!(
        compile(&[("game", &invalid)])
            .unwrap_err()
            .contains("Boats ja")
    );
}

#[test]
fn dialogue_can_be_long_and_authored_breaks_compile_to_plain_text() {
    let text = "Talk{@br}Again{@p}Then{@page}End";
    assert_eq!(
        parse(text, Some("en"), true)
            .unwrap()
            .preview("en", &Default::default())
            .unwrap()
            .text,
        "Talk\nAgain\n\nThen\x0cEnd"
    );
    let catalog = table("Speech", text, text).replacen("id\t", "dialogue\t", 1);
    let module = compile(&[("story", &catalog)]).unwrap();
    assert!(!module.contains("{@"));
    assert!(parse(&"a".repeat(16_384), Some("en"), true).is_ok());
    assert!(parse(&"a".repeat(16_385), Some("en"), true).is_err());
    assert!(parse("bad{@unknown}", Some("en"), true).is_err());
    assert!(parse("{@page}", Some("en"), true).is_err());
}

#[test]
fn signed_decimal_input_is_lossless_and_bounded() {
    for digits in [
        "0",
        "-0",
        "-0.000",
        "0.009",
        "1.00",
        "-9223372036854775808",
        "18446744073709551615.999999999999999999",
    ] {
        let value = digits.parse::<Decimal>().unwrap();
        let mut output = String::new();
        value.write_to(&mut output, "en");
        assert_eq!(output, digits);
    }
    for (units, places, source) in [
        (0, 1, "0.0"),
        (-105, 2, "-1.05"),
        (1, 18, "0.000000000000000001"),
        (i64::MIN, 0, "-9223372036854775808"),
        (i64::MIN, 18, "-9.223372036854775808"),
    ] {
        assert_eq!(
            Decimal::from_scaled(units, places),
            Some(source.parse().unwrap())
        );
    }
    assert!(Decimal::from_scaled(1, 19).is_none());
    for bad in [
        "",
        "-",
        "+1",
        "0.",
        ".1",
        "1.0.0",
        "01",
        "-00",
        "--1",
        "1.-0",
        "1.+1",
        "1e2",
        " 1",
        "1 ",
        "1,0",
        "１２",
        "NaN",
        "1.0000000000000000000",
        "18446744073709551616",
        "-18446744073709551616.0",
    ] {
        assert!(bad.parse::<Decimal>().is_err(), "{bad:?}");
    }
}

#[test]
fn fraction_digits_can_change_cardinal_agreement() {
    let inputs = [
        "0.0",
        "-0.5",
        "1.0",
        "1.00",
        "-1.001",
        "1.999999999999999999",
        "2.0",
        "1000000.0",
    ];
    for tag in LANGUAGES {
        let expected = match tag {
            "fr" | "pt-BR" => ["one", "one", "one", "one", "one", "one", "other", "other"],
            "es-ES" => [
                "other", "other", "one", "one", "other", "other", "other", "other",
            ],
            _ => ["other"; 8],
        };
        assert_eq!(
            inputs.map(|s| s.parse::<Decimal>().unwrap().category(tag)),
            expected,
            "{tag}"
        );
        for n in [0, 1, 2, 11, 21, 22, 25, 1_000_000, u64::MAX] {
            let value: Decimal = format!("-{n}").parse().unwrap();
            assert_eq!(value.category(tag), cardinal(tag, n));
        }
        let mut out = String::new();
        "-0.010".parse::<Decimal>().unwrap().write_to(&mut out, tag);
        let comma = matches!(tag, "fr" | "de" | "ru" | "es-ES" | "pt-BR");
        assert_eq!(out, if comma { "-0,010" } else { "-0.010" }, "{tag}");
    }
}

#[test]
fn ordinal_cases_include_teen_exceptions_and_repeating_endings() {
    let inputs = [
        0,
        1,
        2,
        3,
        4,
        11,
        12,
        13,
        21,
        22,
        23,
        101,
        111,
        112,
        113,
        u64::MAX,
    ];
    for tag in LANGUAGES {
        let expected = match tag {
            "en" => [
                "other", "one", "two", "few", "other", "other", "other", "other", "one", "two",
                "few", "one", "other", "other", "other", "other",
            ],
            "es-ES" => [
                "other", "one", "other", "one", "other", "other", "other", "one", "one", "other",
                "one", "one", "other", "other", "one", "other",
            ],
            "fr" => [
                "other", "one", "other", "other", "other", "other", "other", "other", "other",
                "other", "other", "other", "other", "other", "other", "other",
            ],
            _ => ["other"; 16],
        };
        assert_eq!(inputs.map(|n| ordinal(tag, n)), expected, "{tag}");
        let used: std::collections::BTreeSet<_> = expected.into_iter().collect();
        assert_eq!(used, ordinal_categories(tag).iter().copied().collect());
    }
}

#[test]
fn decimal_and_ordinal_cases_keep_their_argument_types() {
    let source =
        "{n, decimal, =1 {whole} =1.0 {tenths} =-0.00 {below} one {singular} other {# metres}}";
    let p = parse(source, Some("en"), false).unwrap();
    let render = |value| p.preview("en", &[("n", value)].into());
    for (digits, chosen, text) in [
        ("1", "=1", "whole"),
        ("1.0", "=1.0", "tenths"),
        ("1.00", "other", "1.00 metres"),
        ("-0.00", "=-0.00", "below"),
        ("0.00", "other", "0.00 metres"),
        ("-1", "one", "singular"),
    ] {
        let preview = render(Argument::Decimal(digits.parse().unwrap())).unwrap();
        assert_eq!(preview.text, text);
        assert_eq!(preview.choices["n"], chosen);
    }
    assert!(render(Argument::Count(1)).is_err());
    assert!(render(Argument::Text("1.00")).is_err());
    assert!(p.example_counts("en").is_empty());
    assert!(p.example_decimals("en")["n"].contains("-0.00"));
    let ranks = "{n, ordinal, one {#st} two {#nd} few {#rd} other {#th}}";
    assert!(translation(ranks, "{n, ordinal, other {第#}}").is_ok());
    assert!(translation(source, ranks).is_err());
    assert!(translation(source, "{n, plural, other {#}}").is_err());
    let p = parse(ranks, Some("en"), false).unwrap();
    assert!(
        p.preview("en", &[("n", Argument::Count(1))].into())
            .is_err()
    );
    assert!(p.example_decimals("en").is_empty());
    for invalid in [
        "{n, ordinal, one {#} two {#} other {#}}",
        "{n, ordinal, one {#} two {#} few {#} many {#} other {#}}",
        "{n, ordinal, one {#} two {#} few {#} other {#} =1.5 {a}}",
        "{n, ordinal, one {#} two {#} few {#} other {#} =-1 {a}}",
        "{n, decimal, other {#}}",
        "{n, decimal, one {#} two {#} other {#}}",
        "{n, decimal, one {#} other {#} =1,5 {a}}",
        "{n, decimal, one {#} other {#} =1.0 {a} =1.0 {b}}",
        "{n, decimal, one {#} other {#} =01.0 {a}}",
        "{n, decimal, one {#} other {#} =1e2 {a}}",
        "{n, decimal, one {#} other {#} =1.0000000000000000000 {a}}",
    ] {
        assert!(parse(invalid, Some("en"), false).is_err(), "{invalid}");
    }
}

#[test]
fn only_the_languages_in_the_header_are_checked_and_generated() {
    let two = "id\ten\tja\nBoats\t{n, plural, one {# boat} other {# boats}}\t{n, plural, other {船#隻}}\n";
    let module = compile(&[("game", two)]).unwrap();
    assert!(module.contains(r#"LANGUAGES: [&'static str; 2] = ["en", "ja"];"#));
    for bad in [
        two.replacen("\tja", "\tru", 1),
        two.replace("{船#隻}", "{船#隻} one {船}"),
        two.replace("{n, plural, other {船#隻}}", ""),
        two.replace("{n, plural, other {船#隻}}", "船{n}隻"),
        two.trim_end().rsplit_once('\t').unwrap().0.to_owned(),
        two.trim_end().to_owned() + "\t船",
    ] {
        let err = compile(&[("game", &bad)]).unwrap_err();
        assert!(err.contains("game:2: Boats"), "{err}");
    }
    for (header, listed) in [
        ("id\ten", &["en"][..]),
        ("id\ten\tja\tde\tcontext", &["en", "ja", "de"]),
        ("dialogue\ten\tfr", &["en", "fr"]),
    ] {
        assert_eq!(languages("game", header).unwrap(), listed);
    }
    let sparse = rows("game", "id\ten\tde\nWood\tWood\tHolz\n").unwrap()[0].text;
    assert_eq!(sparse, ["Wood", "", "", "", "", "Holz", "", "", "", ""]);
}

#[test]
fn headers_name_known_languages_once_in_order_after_english() {
    for header in [
        "",
        "id",
        "id\t",
        "id\tcontext",
        "id\tja",
        "id\tja\ten",
        "id\ten\tde\tja",
        "id\ten\tja\tja",
        "id\ten\tja\tit",
        "id\ten\tJA",
        "id\ten\tja\t",
        "id\ten\tcontext\tja",
        "id\ten\tja\tcontext\tcontext",
        "text\ten\tja",
        "id en ja",
    ] {
        let err = compile(&[("story", &format!("{header}\nDay\tDay\t日\n"))]).unwrap_err();
        assert!(
            err.starts_with("story:1: expected id or dialogue, en, any of ja, zh-CN,"),
            "{header:?}: {err}"
        );
    }
}

#[test]
fn a_product_needs_the_same_languages_in_every_catalog() {
    let terms = "id\ten\tja\nGo\tGo\t進む\n";
    for story in ["dialogue\ten\nDay\tDay\n", "id\ten\tko\nDay\tDay\t날\n"] {
        assert_eq!(
            compile(&[("terms", terms), ("story", story)]).unwrap_err(),
            "story:1: expected the same languages as terms: en, ja"
        );
    }
}

#[test]
fn a_complete_catalog_keeps_its_generated_code() {
    let catalog = "id\ten\tja\nWood\tWood\t木材\nStock\t{item:msg}: {count}\t{count}個の{item:msg}\nBoats\t{n, plural, =0 {none} one {# boat} other {# boats}}\t{n, plural, =0 {なし} other {船#隻}}\nWay\t{d, decimal, one {# mile} other {# miles}} {p, ordinal, one {#st} two {#nd} few {#rd} other {#th}}\t{p, ordinal, other {#番}}{d, decimal, other {#里}}\n";
    let arms = r#"
Self::Wood => std::borrow::Cow::Borrowed(["Wood", "木材"][column]),
Self::Stock {r#count: arg_count,r#item: arg_item,} => {
let arg_item = arg_item.render_at(column);
let values: &[&str] = &["",arg_count,&arg_item,];
let rows: &[&[(&str, usize)]] = &[
&[("", 2),(": ", 1),],
&[("", 1),("個の", 2),],
];
join(rows[column], values).into()
},
Self::Boats {r#n: arg_n,} => {
let mut out = String::new();
match column {
0 => {
let chosen = match arg_n { 0 => "=0", _ => cardinal(Self::LANGUAGES[column], arg_n) }; match chosen {
"=0" => {
out.push_str("none");
},
"one" => {
out.push_str(&arg_n.to_string());
out.push_str(" boat");
},
_ => {
out.push_str(&arg_n.to_string());
out.push_str(" boats");
}
}
},
1 => {
let chosen = match arg_n { 0 => "=0", _ => cardinal(Self::LANGUAGES[column], arg_n) }; match chosen {
"=0" => {
out.push_str("なし");
},
_ => {
out.push('船');
out.push_str(&arg_n.to_string());
out.push('隻');
}
}
},
_ => unreachable!(),
}
out.into()
},
Self::Way {r#d: arg_d,r#p: arg_p,} => {
let mut out = String::new();
match column {
0 => {
match arg_d.category(Self::LANGUAGES[column]) {
"one" => {
arg_d.write_to(&mut out, Self::LANGUAGES[column]);
out.push_str(" mile");
},
_ => {
arg_d.write_to(&mut out, Self::LANGUAGES[column]);
out.push_str(" miles");
}
}
out.push(' ');
match ordinal(Self::LANGUAGES[column], arg_p) {
"one" => {
out.push_str(&arg_p.to_string());
out.push_str("st");
},
"two" => {
out.push_str(&arg_p.to_string());
out.push_str("nd");
},
"few" => {
out.push_str(&arg_p.to_string());
out.push_str("rd");
},
_ => {
out.push_str(&arg_p.to_string());
out.push_str("th");
}
}
},
1 => {
out.push_str(&arg_p.to_string());
out.push('番');
arg_d.write_to(&mut out, Self::LANGUAGES[column]);
out.push('里');
},
_ => unreachable!(),
}
out.into()
},
"#;
    let module = compile(&[("game", catalog)]).unwrap();
    assert!(module.contains(arms.trim_start()), "{module}");
    assert_eq!(
        compile_draft(&[("game", catalog)]).unwrap(),
        (module, vec![])
    );
}

#[test]
fn an_empty_cell_in_a_draft_takes_english_text_with_english_numbers() {
    let draft = "id\ten\tja\tru\nWood\tWood\t木材\t\nKeys\t{item:msg}: {n, plural, one {# key} other {# keys}}\t{item:msg}の鍵{n, plural, other {#本}}\t \nWay\t{d, decimal, one {# mile} other {# miles}}{p, ordinal, one {#st} two {#nd} few {#rd} other {#th}}\t\t\n";
    let (module, missing) = compile_draft(&[("game", draft)]).unwrap();
    let listed: Vec<_> = missing
        .iter()
        .map(|(id, tag)| (id.as_str(), *tag))
        .collect();
    assert_eq!(
        listed,
        [("Wood", "ru"), ("Keys", "ru"), ("Way", "ja"), ("Way", "ru")]
    );
    for (code, count) in [
        (r#"["Wood", "木材", "Wood"][column]"#, 1),
        ("arg_item.render_at(column)", 1),
        ("match cardinal(Self::LANGUAGES[column], arg_n)", 1),
        ("match cardinal(Self::LANGUAGES[0], arg_n)", 1),
        ("match arg_d.category(Self::LANGUAGES[0])", 2),
        ("arg_d.write_to(&mut out, Self::LANGUAGES[0])", 4),
        ("match ordinal(Self::LANGUAGES[0], arg_p)", 2),
    ] {
        assert_eq!(module.matches(code).count(), count, "{code}");
    }
    let strict = compile(&[("game", draft)]).unwrap_err();
    assert!(strict.starts_with("game:2: Wood ru"), "{strict}");
    for (text, broken) in [("木材", "{"), ("\tWood\t", "\t\t"), ("{#本}", "{}")] {
        assert!(compile_draft(&[("game", &draft.replacen(text, broken, 1))]).is_err());
    }
}

#[test]
fn characters_come_from_every_branch_and_from_printed_numbers() {
    let catalog = "dialogue\ten\tja\tde\nWay\t{n, decimal, =0.0 {Here} one {# mile} other {# miles}}{@br}{who}\t{n, decimal, =0.0 {ここ} other {#里}}{@br}{who}\t{n, decimal, =0.0 {Da} one {# km} other {ü\u{ad}ber # km}}{@br}{who}\nKeys\t{n, plural, one {a key} other {keys}}\t{n, plural, other {鍵}}\t{n, plural, one {Amt} other {Ämter}}\n";
    let list = |tag| characters(&[("game", catalog)], tag).map(String::from_iter);
    assert_eq!(list("ja").unwrap(), "-.0123456789こ里鍵");
    assert_eq!(list("de").unwrap(), " ,-0123456789ADabekmrtÄü");
    let words = "id\ten\nKeys\t{n, plural, one {key} other {keys}}\n";
    assert_eq!(
        characters(&[("game", words)], "en").map(String::from_iter),
        Ok("eksy".into())
    );
    let error = list("fr").unwrap_err();
    assert_eq!(error, "game has no language fr. Use en, ja, de");
}

#[test]
fn remarks_name_slips_and_leave_sound_text_alone() {
    for (tag, slip, sound) in [
        ("de", "scho\u{308}n", "schön"),
        ("ko", "\u{1112}\u{1161}\u{11ab}", "한"),
        ("ja", "か\u{3099}", "が"),
        ("en", "{n} %", "{n}% of the % signs"),
        (
            "ru",
            "{n, plural, other {# %}}",
            "{n, plural, other {#\u{a0}%}}",
        ),
        ("fr", "50 %", "50\u{202f}%"),
        ("fr", "50  %", "50% {@br} % off"),
        ("fr", "Course : {n}", "Course\u{202f}: {n}"),
        ("fr", "« Oui\u{a0}»", "«\u{a0}Oui\u{a0}»"),
        ("ru", "HUDпанель", "HUD-панель {item:msg}"),
        ("ru", "пáпа", "папа"),
        ("zh-CN", "木の斧", "木斧"),
        ("ko", "ドア", "문"),
    ] {
        assert_eq!(remarks(slip, tag).len(), 1, "{slip}");
        assert!(remarks(sound, tag).is_empty(), "{sound}");
    }
    assert!(remarks("Ready ? ドア 50 ", "ja").is_empty());
}

#[test]
fn a_stand_in_keeps_fields_breaks_and_exact_cases() {
    for (tag, source, text) in [
        (
            "ru",
            "{n, plural, =0 {None} one {# key} other {# keys ##}}.{@page}Bye {item:msg}",
            "[{n, plural, =0 {Noneжщ} one {# keysы ##} few {# keysюфя ##} many {# keysжщ ##} other {# keysыю ##}}.{@page}Byeфя {item:msg}]",
        ),
        (
            "de",
            "{who, select, male {He said ##} other {They}} #1{@p}Go{@br}{name}",
            "[{who, select, male {Heä saidöü ##} other {Theyßä}} #1{@p}Goöü{@br}{name}]",
        ),
    ] {
        let source = parse(source, Some("en"), true).unwrap();
        assert_eq!(source.pseudo(tag), text);
    }
}

#[test]
fn shipped_tables_have_no_slips_and_take_stand_ins_for_every_language() {
    for table in [
        include_str!("../../viewer/player/src/words.tsv"),
        include_str!("../../viewer/player/src/menu/phrases.tsv"),
        include_str!("../../viewer/alder-reach/src/client/camp/strings.tsv"),
        include_str!("../../viewer/alder-reach/src/client/camp/dialogue.tsv"),
        include_str!("../../viewer/emberford/src/strings.tsv"),
    ] {
        for row in rows("table", table).unwrap() {
            for (tag, cell) in LANGUAGES.into_iter().zip(row.text) {
                assert!(remarks(cell, tag).is_empty(), "{} {tag}: {cell}", row.id);
            }
            let source = parse(row.text[0], Some("en"), row.dialogue).unwrap();
            let args: std::collections::BTreeMap<_, _> = source
                .fields()
                .iter()
                .map(|(key, kind)| {
                    let value = match kind {
                        Field::Text | Field::Message => Argument::Text(""),
                        Field::Plural => Argument::Count(5),
                        Field::Ordinal => Argument::Ordinal(5),
                        Field::Decimal => Argument::Decimal("5".parse().unwrap()),
                        Field::Gender => Argument::Gender("other"),
                    };
                    (*key, value)
                })
                .collect();
            let before = source.preview("en", &args).unwrap().text;
            for tag in LANGUAGES.into_iter().skip(1) {
                let text = source.pseudo(tag);
                let target = parse(&text, Some(tag), row.dialogue).unwrap();
                assert_eq!(target.fields(), source.fields());
                let after = target.preview(tag, &args).unwrap().text;
                let tenths = |text: &str, parts: usize| text.chars().count() * parts;
                let wide = matches!(tag, "ja" | "zh-CN" | "zh-TW" | "ko");
                assert!(wide || tenths(&after, 10) >= tenths(&before, 13), "{after}");
            }
        }
    }
}
