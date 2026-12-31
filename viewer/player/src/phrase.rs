use std::borrow::Cow;

pub trait Phrase: Sync {
    fn text(&self, tag: &str) -> Cow<'_, str>;
    fn literal(&self) -> Option<&str> {
        None
    }
}

pub fn line<P: Phrase>(tag: &str, phrases: &[P]) -> String {
    let texts = phrases.iter().map(|p| p.text(tag));
    let shown: Vec<_> = texts.filter(|text| !text.is_empty()).collect();
    shown.join("    ")
}

pub fn stroke_line<P: Phrase>(phrases: &[P]) -> String {
    let mut ascii = String::new();
    for symbol in line("en", phrases).chars() {
        match symbol {
            '←' => ascii.push_str("LEFT"),
            '→' => ascii.push_str("RIGHT"),
            '×' => ascii.push('X'),
            '·' | '–' => ascii.push('-'),
            ':' => ascii.push(' '),
            ch => ascii.push(ch.to_ascii_uppercase()),
        }
    }
    ascii
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Plain(&'static str);
    impl Phrase for Plain {
        fn text(&self, _: &str) -> Cow<'_, str> {
            self.0.into()
        }
    }

    #[test]
    fn empty_phrases_leave_no_gap_and_strokes_have_only_plain_letters() {
        let row = [Plain("a"), Plain(""), Plain("b")];
        assert_eq!(line("en", &row), "a    b");
        assert_eq!(stroke_line(&[Plain("← / → · ×")]), "LEFT / RIGHT - X");
    }
}
