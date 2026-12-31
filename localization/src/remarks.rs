/// Likely slips in the text of one cell, as the catalog writes it. An empty
/// list says nothing about its meaning.
pub fn remarks(text: &str, tag: &str) -> Vec<&'static str> {
    let letters: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    if text.chars().any(|c| {
        matches!(c, '\u{300}'..='\u{36f}' | '\u{3099}' | '\u{309a}'
            | '\u{1100}'..='\u{11ff}' | '\u{a960}'..='\u{a97f}' | '\u{d7b0}'..='\u{d7ff}')
    }) {
        found.push("combining mark or single Hangul jamo. Use the composed letter");
    }
    if text.match_indices('%').any(|(at, _)| {
        let number = text[..at].trim_end_matches(' ');
        let control = number
            .rfind('{')
            .is_some_and(|i| number[i..].starts_with("{@"));
        number.len() < at
            && number.ends_with(|c: char| c.is_ascii_digit() || c == '#' || c == '}' && !control)
    }) {
        found.push("ordinary space before %. Remove it or use U+202F or U+00A0");
    }
    if tag == "fr"
        && letters
            .windows(2)
            .any(|pair| matches!(pair, [' ', ';' | ':' | '!' | '?' | '»'] | ['«', ' ']))
    {
        found.push("ordinary space beside ; : ! ? or a guillemet. Use U+202F or U+00A0");
    }
    if tag == "ru"
        && text.split(|c: char| !c.is_alphabetic()).any(|word| {
            word.contains(|c: char| c < '\u{250}')
                && word.contains(|c: char| matches!(c, '\u{400}'..='\u{52f}'))
        })
    {
        found.push("Latin and Cyrillic letters in one word");
    }
    if matches!(tag, "zh-CN" | "zh-TW" | "ko")
        && text.chars().any(|c| {
            matches!(c, '\u{3041}'..='\u{309f}' | '\u{30a1}'..='\u{30fa}'
                | '\u{30fc}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}' | '\u{ff66}'..='\u{ff9f}')
        })
    {
        found.push("Japanese kana");
    }
    found
}
