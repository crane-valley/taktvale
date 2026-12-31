#![cfg(feature = "compiler")]

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use taktvale_localization::{Argument, LANGUAGES, compile, compile_draft, parse, rows};

macro_rules! table {
    ($path:literal) => {
        ($path, include_str!(concat!("../../viewer/", $path)))
    };
}

#[test]
fn a_game_adds_its_own_terms_to_the_shared_catalog() {
    let camp = compile(&[
        table!("player/src/words.tsv"),
        table!("player/src/menu/phrases.tsv"),
        table!("alder-reach/src/client/camp/strings.tsv"),
        table!("alder-reach/src/client/camp/dialogue.tsv"),
    ])
    .unwrap();

    let program = format!("pub mod camp {{ {camp} }}\n")
        + r#"
fn main() {
    use camp::Message as C;
    assert_eq!(C::PagePosition { page:11, total:"25" }.render("en"), "11th of 25");
    assert_eq!(C::PagePosition { page:21, total:"25" }.render("en"), "21st of 25");
    assert!(C::Telling { actor:camp::Gender::Male, count:11 }.render("ru").contains("11 досок"));
    for tag in C::LANGUAGES {
        let wood = C::Timber.render(tag);
        let offer = C::GivePlayer { item: &C::Timber, player: "{7}" }.render(tag);
        assert!(offer.contains(&*wood) && offer.contains("{7}"));
    }
    let give = C::GivePlayer { item: &C::Timber, player: "7" };
    assert_eq!(give.render("unknown"), "Give Timber to P7");
    assert_eq!(give.render("JA"), "P7 に木材を渡す");
}
"#;
    run("players", &program);
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(name: &str, source: &str) {
    let parent = Path::new(env!("CARGO_TARGET_TMPDIR"));
    fs::create_dir_all(parent).unwrap();
    let dir = parent.join(format!("catalog-{name}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let _scratch = Scratch(dir.clone());
    fs::write(dir.join("example.rs"), source).unwrap();
    let exe = dir.join(format!("catalog{}", env::consts::EXE_SUFFIX));
    let build = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .current_dir(&dir)
        .args(["--edition=2024", "-Dwarnings", "example.rs", "-o"])
        .arg(&exe)
        .status()
        .unwrap();
    assert!(build.success());
    assert!(Command::new(exe).status().unwrap().success());
}

#[test]
fn generated_nested_choices_match_the_agent_preview() {
    let cells: Vec<_> = LANGUAGES.iter().map(|lang| {
        let case = |label:&str| format!("{label} {{## # {{who, select, female {{she}} male {{he}} neuter {{it}} other {{they}}}} {{item:msg}} {{place}} {label}}}");
        let labels = taktvale_localization::categories(lang);
        let cases = labels.iter().map(|s|case(s)).chain([case("=0"),case("=21")]).collect::<Vec<_>>().join(" ");
        format!("{{n, plural, {cases}}}{{@br}}#{{@page}}OK")
    }).collect();
    let table = format!(
        "dialogue\t{}\nDescribe\t{}\n",
        LANGUAGES.join("\t"),
        cells.join("\t")
    );
    let row = rows("dialogue", &table).unwrap()[0];
    let mut code = compile(&[("dialogue", &table)]).unwrap();
    let mut cases = Vec::new();
    for (i, lang) in LANGUAGES.iter().enumerate() {
        let pattern = parse(row.text[i], Some(lang), true).unwrap();
        for gender in ["female", "male", "neuter", "other"] {
            for n in [
                0,
                1,
                2,
                4,
                5,
                10,
                11,
                12,
                14,
                15,
                20,
                21,
                22,
                25,
                101,
                111,
                112,
                1_000_000,
                u64::MAX,
            ] {
                let values = [
                    ("n", Argument::Count(n)),
                    ("who", Argument::Gender(gender)),
                    ("item", Argument::Text("a {n}")),
                    ("place", Argument::Text("there")),
                ]
                .into();
                let preview = pattern.preview(lang, &values).unwrap();
                cases.push((*lang, gender, n, preview.text));
            }
        }
    }
    code.push_str(&format!("fn main() {{\nlet cases = {cases:?};\n"));
    code.push_str(
        r#"
    for (tag,gender,n,expected) in cases {
        let who = match gender {
            "female" => Gender::Female,
            "male" => Gender::Male,
            "neuter" => Gender::Neuter,
            "other" => Gender::Other,
            _ => unreachable!(),
        };
        let item = Message::Literal("a {n}");
        let line = Message::Describe { n, who, item:&item, place:"there" }.render(tag);
        assert_eq!(line, expected, "{tag} {gender} {n}");
    }
}
"#,
    );
    run("preview", &code);
}

#[test]
fn generated_number_rules_match_every_preview_including_nested_exact_matches() {
    let mut cells = Vec::new();
    let mut cases = Vec::new();
    for tag in LANGUAGES {
        let ranks = taktvale_localization::ordinal_categories(tag)
            .iter()
            .copied()
            .chain(["=12", "=18446744073709551615"])
            .map(|label| format!("{label} {{#/{label}}}"))
            .collect::<Vec<_>>()
            .join(" ");
        let quantities = taktvale_localization::categories(tag).iter().copied()
            .chain(["=1", "=1.0", "=-0.00", "=18446744073709551615.000000000000000001"])
            .map(|label| format!("{label} {{{label} {{who, select, female {{## #}} other {{#}}}} {{rank, ordinal, {ranks}}} #}}"))
            .collect::<Vec<_>>().join(" ");
        let line = format!("{{quantity, decimal, {quantities}}}");
        let p = parse(&line, Some(tag), true).unwrap();
        let ranks = p.example_counts(tag);
        for &digits in &p.example_decimals(tag)["quantity"] {
            for &rank in &ranks["rank"] {
                let values = [
                    ("quantity", Argument::Decimal(digits.parse().unwrap())),
                    ("rank", Argument::Ordinal(rank)),
                    ("who", Argument::Gender("female")),
                ]
                .into();
                let preview = p.preview(tag, &values).unwrap();
                cases.push((tag, digits.to_owned(), rank, preview.text));
            }
        }
        cells.push(line);
    }
    let table = format!(
        "dialogue\t{}\nSummary\t{}\n",
        LANGUAGES.join("\t"),
        cells.join("\t")
    );
    let mut program = compile(&[("numbers", &table)]).unwrap();
    program.push_str(&format!("fn main() {{\nlet cases = {cases:?};\n"));
    program.push_str(
        r#"
    for (tag, digits, rank, expected) in cases {
        let quantity = digits.parse::<Decimal>().unwrap();
        let line = Message::Summary { quantity, rank, who:Gender::Female }.render(tag);
        assert_eq!(line, expected, "{tag} {digits} {rank}");
    }
}
"#,
    );
    run("numbers", &program);
}

#[test]
fn a_catalog_can_select_words_without_printing_digits() {
    let table = |kind: &str, labels: fn(&str) -> &'static [&'static str]| {
        let cells = LANGUAGES.map(|tag| {
            let variants = labels(tag)
                .iter()
                .map(|k| format!("{k} {{{k}}}"))
                .collect::<Vec<_>>()
                .join(" ");
            format!("{{n, {kind}, {variants}}}")
        });
        let data = format!(
            "id\t{}\nWords\t{}\n",
            LANGUAGES.join("\t"),
            cells.join("\t")
        );
        compile(&[("words", &data)]).unwrap()
    };
    let quantity = table("decimal", taktvale_localization::categories);
    let position = table("ordinal", taktvale_localization::ordinal_categories);
    assert!(!quantity.contains("fn ordinal("));
    assert!(!position.contains("fn cardinal("));
    assert!(!position.contains("struct Decimal"));
    let program = format!("pub mod a {{ {quantity} }}\npub mod b {{ {position} }}\n")
        + r#"
fn main() {
    let n = a::Decimal::from_scaled(10, 1).unwrap();
    assert_eq!(a::Message::Words { n }.render("en"), "other");
    assert_eq!(b::Message::Words { n:22 }.render("en"), "two");
}
"#;
    run("words", &program);
}

#[test]
fn a_catalog_with_two_languages_renders_english_for_every_other_tag() {
    let mut program = compile(&[
        ("terms", "id\ten\tja\nWood\tWood\t木材\nStock\t{item:msg}: {count}\t{count}個の{item:msg}\n"),
        ("story", "dialogue\ten\tja\tcontext\nBoats\t{n, plural, one {# boat} other {# boats}}\t{n, plural, other {船#隻}}\tHarbour sign\n"),
    ])
    .unwrap();
    program.push_str(
        r#"
fn main() {
    let stock = Message::Stock { item: &Message::Wood, count: "4" };
    let boats = Message::Boats { n: 1 };
    assert_eq!(Message::LANGUAGES, ["en", "ja"]);
    assert_eq!([stock.render("ja"), boats.render("JA")], ["4個の木材", "船1隻"]);
    for tag in ["en", "ru", "zh-CN", "unknown"] {
        assert_eq!([stock.render(tag), boats.render(tag)], ["Wood: 4", "1 boat"]);
    }
}
"#,
    );
    run("two-languages", &program);
}

#[test]
fn an_unfinished_row_counts_as_english_does_around_translated_terms() {
    let table = concat!(
        "id\ten\tru\n",
        "Wood\tWood\t\u{434}\u{435}\u{440}\u{435}\u{432}\u{43e}\n",
        "Keys\t{item:msg}: {n, plural, one {# key} other {# keys}}\t\n",
    );
    let (mut program, missing) = compile_draft(&[("text", table)]).unwrap();
    assert_eq!(missing, [("Keys".to_owned(), "ru")]);
    program.push_str(
        r#"
fn main() {
    let keys = |n| Message::Keys { item: &Message::Wood, n }.render("ru").into_owned();
    let wood = Message::Wood.render("ru");
    assert_ne!(wood, "Wood");
    assert_eq!([keys(1), keys(21)], [format!("{wood}: 1 key"), format!("{wood}: 21 keys")]);
}
"#,
    );
    run("draft", &program);
}
