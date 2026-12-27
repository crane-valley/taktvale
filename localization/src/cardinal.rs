// CLDR 49 cardinal rules for the ten catalog languages, restricted to
// nonnegative integers in ordinary notation. Used by preview and generated players.
fn cardinal(tag: &str, n: u64) -> &'static str {
    match tag {
        "ru" => match (n % 10, n % 100) {
            (_, 11..=14) => "many",
            (1, _) => "one",
            (2..=4, _) => "few",
            _ => "many",
        },
        "fr" | "pt-BR" if n == 0 => "one",
        "fr" | "pt-BR" | "es-ES" if n != 0 && n.is_multiple_of(1_000_000) => "many",
        "en" | "de" | "fr" | "pt-BR" | "es-ES" if n == 1 => "one",
        _ => "other",
    }
}
