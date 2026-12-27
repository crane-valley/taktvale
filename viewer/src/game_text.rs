//! Generated data belongs to the current player. Never record a translated line.
use std::borrow::Cow;

include!(concat!(env!("OUT_DIR"), "/messages.rs"));

/// Separate commands on the same visual line. Within a command, the
/// translator chooses where each named value (including a binding) goes.
pub fn line<'a>(tag: &str, messages: &[Message<'a>]) -> Cow<'a, str> {
    if let [only] = messages {
        return only.render(tag);
    }
    let mut output = String::new();
    for message in messages {
        let label = message.render(tag);
        if !label.is_empty() {
            if !output.is_empty() {
                output.push_str("    ");
            }
            output.push_str(&label);
        }
    }
    output.into()
}

/// The silent capture path has only Latin strokes and a few symbols.
pub fn stroke_line(messages: &[Message<'_>]) -> String {
    let mut ascii = String::new();
    for symbol in line("en", messages).chars() {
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

impl<'a> Message<'a> {
    pub fn prompt(key: &'a str, action: &'a Self) -> Self {
        Self::Prompt { key, action }
    }
}

#[cfg(test)]
mod tests {
    use super::{Message as M, *};

    #[test]
    fn translations_accept_values_as_data_and_fall_back_as_a_unit() {
        assert_eq!(stroke_line(&[M::Literal("← / → · ×")]), "LEFT / RIGHT - X");
        let message = M::prompt("{key}%", &M::Gather);
        let labels = [message, M::Literal(""), M::prompt("Y", &M::Settings)];
        assert_eq!(line("ja", &labels), "{key}%  採取    Y  設定");
        assert_eq!(line("xx", &labels), line("en", &labels));
        assert_eq!(line("zh-cn", &[M::Gather]), "采集");
        assert_eq!(line("zh-TW", &[M::Gather]), "採集");
        assert_eq!(line("ru", &[M::Time { tick: "42" }]), "Такт 42");
        assert_eq!(line("fr", &[M::Literal("自作の題名")]), "自作の題名");
    }
}
