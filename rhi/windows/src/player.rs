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

/// Cardinal categories for whole counts displayed without an exponent.
/// Fractional quantities, ordinal numbers and ranges need separate rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cardinal {
    One,
    Few,
    Many,
    Other,
}

impl Language {
    pub fn cardinal(self, n: usize) -> Cardinal {
        use Cardinal::*;
        match self {
            Self::Japanese | Self::Simplified | Self::Traditional | Self::Korean => Other,
            Self::Russian => match (n % 10, n % 100) {
                (1, 11) | (2..=4, 12..=14) => Many,
                (1, _) => One,
                (2..=4, _) => Few,
                _ => Many,
            },
            Self::French | Self::Brazilian if n == 0 => One,
            Self::French | Self::Brazilian | Self::Spanish
                if n > 0 && n.is_multiple_of(1_000_000) =>
            {
                Many
            }
            _ if n == 1 => One,
            _ => Other,
        }
    }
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

    /// Use an exact match for persisted and storefront values. Desktop
    /// preferences may carry a country or script, e.g. en-GB or zh-Hant-HK.
    pub fn preferred(saved: Option<Self>, steam: Option<&str>, desktop: &str) -> Self {
        saved
            .or_else(|| steam.and_then(Self::from_steam))
            .or_else(|| {
                let mut parts = desktop.split(['-', '_']);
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
            })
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
                Language::preferred(Some(lang), Some("english"), "ja-JP"),
                lang
            );
            assert_eq!(Language::preferred(None, Some(lang.steam()), "ru-RU"), lang);
            assert_eq!(Language::preferred(None, None, lang.tag()), lang);
        }
        for (tag, lang) in [
            ("ZH_hant_HK", Language::Traditional),
            ("zh-Hans", Language::Simplified),
            ("zh-MO", Language::Traditional),
            ("pt-PT", Language::Brazilian),
            ("fr-CA", Language::French),
            ("zz", Language::English),
        ] {
            assert_eq!(Language::preferred(None, Some("unknown"), tag), lang);
        }
        assert_eq!(Language::from_steam("portuguese"), None);
        assert_eq!(Language::from_tag("zh"), None);
        assert_eq!(Language::from_tag("es-MX"), None);
    }

    #[test]
    fn whole_counts_obey_the_locale_including_exceptions() {
        use Cardinal::*;
        use Language::*;
        for lang in Language::ALL {
            let forms = [0, 1, 2, 1_000_000].map(|n| lang.cardinal(n));
            let expected = match lang {
                English | German => [Other, One, Other, Other],
                French | Brazilian => [One, One, Other, Many],
                Spanish => [Other, One, Other, Many],
                Russian => [Many, One, Few, Many],
                Japanese | Simplified | Traditional | Korean => [Other; 4],
            };
            assert_eq!(forms, expected);
        }
        assert_eq!(
            [11, 12, 14, 21, 22, 24, 25, 111, 112].map(|n| Russian.cardinal(n)),
            [Many, Many, Many, One, Few, Few, Many, Many, Many]
        );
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
