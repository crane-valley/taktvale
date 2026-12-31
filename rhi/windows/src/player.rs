//! Opt-in desktop player services. Policy and input decoding also run in headless tests.
#[cfg(windows)]
mod native;
pub mod pad;
#[cfg(windows)]
pub use native::{Controllers, system_language};
#[cfg(windows)]
pub mod text;

/// The stable IDs are language tags, never array offsets. Steam keys are
/// supplied by the caller so that the player has no client or SDK dependency.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Language {
    #[default]
    English,
    Japanese,
    Simplified,
    Traditional,
    Korean,
    German,
    French,
    Spanish,
    Brazilian,
    Russian,
}

/// A complete translation row. Adding a language requires updating each row.
pub struct Localized<T>(pub [T; Language::ALL.len()]);

impl<T> Localized<T> {
    pub const fn get(&self, language: Language) -> &T {
        &self.0[language as usize]
    }
}

impl Language {
    pub const ALL: [Self; 10] = [
        Self::English,
        Self::Japanese,
        Self::Simplified,
        Self::Traditional,
        Self::Korean,
        Self::German,
        Self::French,
        Self::Spanish,
        Self::Brazilian,
        Self::Russian,
    ];

    pub fn tag(self) -> &'static str {
        Localized([
            "en", "ja", "zh-CN", "zh-TW", "ko", "de", "fr", "es-ES", "pt-BR", "ru",
        ])
        .get(self)
    }

    pub fn steam(self) -> &'static str {
        Localized([
            "english",
            "japanese",
            "schinese",
            "tchinese",
            "koreana",
            "german",
            "french",
            "spanish",
            "brazilian",
            "russian",
        ])
        .get(self)
    }

    pub fn from_tag(tag: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|l| l.tag().eq_ignore_ascii_case(tag))
    }

    pub fn from_steam(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|l| l.steam().eq_ignore_ascii_case(name))
    }

    fn closest(tag: &str) -> Option<Self> {
        let mut parts = tag.split(['-', '_']);
        let first = parts.next()?;
        if first.eq_ignore_ascii_case("zh") {
            for part in parts {
                if ["Hant", "TW", "MO", "HK"]
                    .iter()
                    .any(|p| part.eq_ignore_ascii_case(p))
                {
                    return Some(Self::Traditional);
                }
                if ["Hans", "CN", "SG"]
                    .iter()
                    .any(|p| part.eq_ignore_ascii_case(p))
                {
                    return Some(Self::Simplified);
                }
            }
            return Some(Self::Simplified);
        }
        Self::ALL.into_iter().find(|l| {
            l.tag()
                .split('-')
                .next()
                .unwrap()
                .eq_ignore_ascii_case(first)
        })
    }

    /// Use an exact match for persisted and storefront values. The desktop
    /// lists its tags in the order of preference, and they may carry a country
    /// or script, e.g. en-GB or zh-Hant-HK. The first with a translation counts.
    pub fn preferred<'a>(
        saved: Option<Self>,
        steam: Option<&str>,
        desktop: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        saved
            .or_else(|| steam.and_then(Self::from_steam))
            .or_else(|| desktop.into_iter().find_map(Self::closest))
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Inactive {
    #[default]
    Pause,
    Continue,
    Reduce,
}

/// A service can receive replies with no local time advancing. Presentation
/// has a separate budget and is never required just to advance the clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Activity {
    pub simulate: bool,
    /// A visible window can paint an invalidated frame even when local
    /// time is paused. Only schedule continuous draws while simulating.
    pub present: bool,
    pub fps: Option<u16>,
}

impl Inactive {
    pub fn activity(
        self,
        focused: bool,
        visible: bool,
        suspended: bool,
        fps: Option<u16>,
    ) -> Activity {
        let foreground = focused && visible;
        let simulate = !suspended && (foreground || self != Self::Pause);
        Activity {
            simulate,
            present: visible && !suspended,
            fps: if !foreground && self == Self::Reduce {
                Some(fps.unwrap_or(15).min(15))
            } else {
                fps
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clients_can_select_and_serialize_every_language_without_steam() {
        for lang in Language::ALL {
            assert_eq!(Language::from_tag(lang.tag()), Some(lang));
            assert_eq!(Language::from_steam(lang.steam()), Some(lang));
            assert_eq!(
                Language::preferred(Some(lang), Some("english"), ["ja-JP"]),
                lang
            );
            assert_eq!(
                Language::preferred(None, Some(lang.steam()), ["ru-RU"]),
                lang
            );
            assert_eq!(Language::preferred(None, None, [lang.tag()]), lang);
        }
        for (tags, lang) in [
            ("ZH_hant_HK", Language::Traditional),
            ("zh-Hans", Language::Simplified),
            ("zh-MO", Language::Traditional),
            ("pt-PT", Language::Brazilian),
            ("fr-CA", Language::French),
            ("zz", Language::English),
            ("nl-NL de-DE", Language::German),
            ("it-IT  fr-FR ja-JP", Language::French),
            ("en-US de-DE", Language::English),
            ("zh-Hant-HK en-US", Language::Traditional),
            ("", Language::English),
        ] {
            let tags = tags.split(' ');
            assert_eq!(Language::preferred(None, Some("unknown"), tags), lang);
        }
        assert_eq!(Language::from_steam("portuguese"), None);
        assert_eq!(Language::from_tag("zh"), None);
        assert_eq!(Language::from_tag("es-MX"), None);
    }

    #[test]
    fn focus_does_not_change_clock_rate_or_request_hidden_presents() {
        use Inactive::*;
        for policy in [Pause, Continue, Reduce] {
            for fps in [None, Some(10), Some(30), Some(120)] {
                for focused in [true, false] {
                    for visible in [true, false] {
                        for suspended in [true, false] {
                            let a = policy.activity(focused, visible, suspended, fps);
                            assert_eq!(
                                a.simulate,
                                !suspended && (focused && visible || policy != Pause)
                            );
                            assert_eq!(a.present, !suspended && visible);
                            assert_eq!(
                                a.fps,
                                if policy == Reduce && !(focused && visible) {
                                    Some(fps.unwrap_or(15).min(15))
                                } else {
                                    fps
                                }
                            );
                        }
                    }
                }
            }
        }
    }
}
