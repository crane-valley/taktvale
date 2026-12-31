include!(concat!(env!("OUT_DIR"), "/messages.rs"));

#[cfg(alder_display)]
impl taktvale_player::phrase::Phrase for Message<'_> {
    fn text(&self, tag: &str) -> std::borrow::Cow<'_, str> {
        self.render(tag)
    }
    fn literal(&self) -> Option<&str> {
        match self {
            Self::Literal(text) => Some(text),
            _ => None,
        }
    }
}

impl<'a> Message<'a> {
    pub fn prompt(key: &'a str, action: &'a Self) -> Self {
        Self::Prompt { key, action }
    }
}

#[cfg(all(test, alder_display))]
mod tests {
    use super::Message as M;
    use taktvale_player::phrase::{line, stroke_line};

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
