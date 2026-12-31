use std::borrow::Cow;

include!(concat!(env!("OUT_DIR"), "/messages.rs"));

impl taktvale_player::phrase::Phrase for Message<'_> {
    fn text(&self, tag: &str) -> Cow<'_, str> {
        self.render(tag)
    }
    fn literal(&self) -> Option<&str> {
        match self {
            Self::Literal(text) => Some(text),
            _ => None,
        }
    }
}
