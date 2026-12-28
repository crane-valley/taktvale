// CLDR 49 ordinal rules for the ten catalog languages.
fn ordinal(tag: &str, n: u64) -> &'static str {
    match tag {
        "en" if !(11..=13).contains(&(n % 100)) => match n % 10 {
            1 => "one",
            2 => "two",
            3 => "few",
            _ => "other",
        },
        "fr" if n == 1 => "one",
        "es-ES" if matches!(n % 10, 1 | 3) && n % 100 != 11 => "one",
        _ => "other",
    }
}
