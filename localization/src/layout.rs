//! Left-to-right dialogue using a caller's whole-line advance measurements.
//! The same breaker serves a font-backed player and an editor's column estimate.
use super::hidden;
use std::borrow::Cow;
use unicode_linebreak::{BreakClass, break_property, linebreaks};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, PartialEq, Eq)]
pub struct Line<'a> {
    /// What to draw: the source without soft hyphens, zero-width spaces and
    /// word joiners. It ends with a hyphen where a word is cut.
    pub text: Cow<'a, str>,
    /// The part of the text this line shows, with all its characters.
    pub source: &'a str,
    pub width: u32,
    /// True only for a split inside an otherwise unbreakable word.
    pub emergency: bool,
}
impl Line<'_> {
    /// How many characters of the source a player sees here, spaces aside. The
    /// lines of a text have the same sum at every width, so the sum of those
    /// before a page can keep the place of a reader.
    pub fn letters(&self) -> usize {
        let shown = |c: &char| !c.is_whitespace() && !hidden(*c);
        self.source.chars().filter(shown).count()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Layout<'a> {
    pub pages: Vec<Vec<Line<'a>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidBounds,
    InvalidText,
    MissingMetrics,
    TooNarrow,
}

/// Fit the complete text without shrinking it or truncating the last page.
/// Measure the full slice in the same units as width, including any padding.
/// A newline starts a line, a blank line separates paragraphs and a form feed
/// starts a page. Consume ordinary spaces at a soft wrap, never a no-break space.
/// The language is a tag as the catalogs write it. "ko" ends lines at spaces and
/// "ja" at phrases, any other tag wherever Unicode allows a break.
pub fn paginate<'a>(
    text: &'a str,
    language: &str,
    width: u32,
    rows: usize,
    mut measure: impl FnMut(&str) -> Option<u32>,
) -> Result<Layout<'a>, Error> {
    if width == 0 || rows == 0 {
        return Err(Error::InvalidBounds);
    }
    if text.len() > 65_536
        || text.trim().is_empty()
        || text.chars().any(|c| {
            (c.is_control() && !matches!(c, '\n' | '\x0c')) || matches!(c, '\u{2028}' | '\u{2029}')
        })
    {
        return Err(Error::InvalidText);
    }
    let mut result = Layout { pages: Vec::new() };
    for section in text.split('\x0c') {
        let mut page = Vec::new();
        let mut gap = false;
        for hard in section.split('\n') {
            if hard.chars().all(|c| c.is_whitespace() || hidden(c)) {
                gap = !page.is_empty();
                continue;
            }
            let mut lines = wrap(hard, language, width, &mut measure)?.into_iter();
            let space = (rows - page.len()).saturating_sub(usize::from(gap));
            // Avoid stranding just the start of a new passage at the foot of
            // the page. Keep a short paragraph together when it fits on a fresh one.
            if !page.is_empty() && lines.len() > space && (space < 2 || gap && lines.len() <= rows)
            {
                result.pages.push(std::mem::take(&mut page));
            }
            if gap && !page.is_empty() {
                page.push(Line {
                    text: Cow::Borrowed(""),
                    source: "",
                    width: 0,
                    emergency: false,
                });
            }
            gap = false;
            while lines.len() > 0 {
                let free = rows - page.len();
                // Leave at least two lines for the next page when possible.
                let spare = free >= 3 && lines.len() - 1 == free;
                page.extend(lines.by_ref().take(free - usize::from(spare)));
                if lines.len() > 0 {
                    result.pages.push(std::mem::take(&mut page));
                }
            }
        }
        if !page.is_empty() {
            result.pages.push(page);
        }
    }
    if result.pages.is_empty() {
        return Err(Error::InvalidText);
    }
    Ok(result)
}

#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Rank {
    Cluster,
    Emergency,
    Ordinary,
    Phrase,
}

struct Boundary {
    end: usize,
    rank: Rank,
    hyphen: bool,
}

fn letter(c: char) -> bool {
    use BreakClass::*;
    c.is_alphabetic() && matches!(break_property(c as u32), Alphabetic | HebrewLetter)
}

fn east_asian(c: char) -> bool {
    matches!(
        c,
        '\u{1100}'..='\u{11ff}'
            | '\u{2e80}'..='\u{a4cf}'
            | '\u{a960}'..='\u{a97f}'
            | '\u{ac00}'..='\u{d7ff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{fe30}'..='\u{fe6f}'
            | '\u{ff01}'..='\u{ffe6}'
            | '\u{20000}'..='\u{3fffd}'
    )
}

fn ends_phrase(language: &str, left: char, right: char) -> bool {
    use BreakClass::*;
    let class = break_property(left as u32);
    let space = left == '\u{3000}' || matches!(class, Space | ZeroWidthSpace);
    let hiragana = |c: char| ('\u{3041}'..='\u{309f}').contains(&c);
    match language {
        "ko" => space,
        "ja" => {
            space
                || matches!(left, '”' | '’' | '…')
                || matches!(class, ClosePunctuation | CloseParenthesis | Exclamation)
                || hiragana(left) && !matches!(left, 'お' | 'ご') && !hiragana(right)
        }
        _ => true,
    }
}

// Keep punctuation with its neighbour even at an emergency break. Treat
// small kana as non-starters for these horizontal Japanese captions.
fn can_split(left: char, right: char) -> bool {
    use BreakClass::*;
    !matches!(left, '“' | '‘')
        && !matches!(right, '”' | '’' | '\u{ff5e}')
        && !(right == '\u{b7}' && east_asian(left))
        && !hidden(right)
        && !matches!(
            break_property(left as u32),
            OpenPunctuation | NonBreakingGlue | WordJoiner
        )
        && !matches!(
            break_property(right as u32),
            ClosePunctuation
                | CloseParenthesis
                | Exclamation
                | InfixSeparator
                | NonStarter
                | ConditionalJapaneseStarter
                | NonBreakingGlue
                | WordJoiner
        )
}

fn boundaries(hard: &str, language: &str) -> Vec<Boundary> {
    let mut breaks = linebreaks(hard).map(|(end, _)| end).peekable();
    let mut ends = Vec::new();
    let mut last = None;
    for (offset, grapheme) in hard.grapheme_indices(true) {
        let end = offset + grapheme.len();
        while breaks.peek().is_some_and(|n| *n < end) {
            breaks.next();
        }
        let left = grapheme.chars().next().unwrap();
        let mut after = hard[end..].chars();
        let Some(right) = after.next() else {
            ends.push(Boundary {
                end,
                rank: Rank::Phrase,
                hyphen: false,
            });
            break;
        };
        let before = last.replace(left);
        let opens =
            matches!(right, '“' | '‘') && east_asian(left) && after.next().is_some_and(east_asian);
        let closes =
            matches!(left, '”' | '’') && east_asian(right) && before.is_some_and(east_asian);
        let rank = if !can_split(left, right) {
            Rank::Cluster
        } else if breaks.peek() != Some(&end) && !opens && !closes {
            Rank::Emergency
        } else if ends_phrase(language, left, right) {
            Rank::Phrase
        } else {
            Rank::Ordinary
        };
        let cut = if left == '\u{ad}' { before } else { Some(left) };
        ends.push(Boundary {
            end,
            rank,
            hyphen: cut.is_some_and(letter) && letter(right),
        });
    }
    ends
}

fn shown(part: &str, hyphen: bool) -> Cow<'_, str> {
    let part = part.trim_end_matches(|c: char| c == ' ' || hidden(c));
    let mut text = Cow::Borrowed(part);
    if part.contains(hidden) {
        text = Cow::Owned(part.replace(hidden, ""));
    }
    if hyphen && !text.is_empty() {
        text.to_mut().push('-');
    }
    text
}

fn wrap<'a>(
    hard: &'a str,
    language: &str,
    width: u32,
    measure: &mut impl FnMut(&str) -> Option<u32>,
) -> Result<Vec<Line<'a>>, Error> {
    let ends = boundaries(hard, language);
    let fill = if language == "ja" {
        width.div_ceil(3)
    } else {
        0
    };
    let mut advance = |s: &str| match s {
        "" => Ok(0),
        _ => measure(s).ok_or(Error::MissingMetrics),
    };
    let mut lines: Vec<Line<'a>> = Vec::new();
    let mut last = [(0, Rank::Phrase); 2];
    let mut start = 0;
    let mut rest = ends.as_slice();
    while start < hard.len() {
        let mut fits =
            |i: usize| advance(&shown(&hard[start..rest[i].end], false)).map(|n| n <= width);
        // Grow from the cursor. Searching the entire remaining paragraph on
        // every line would repeatedly measure very long suffixes. Leave hyphens
        // out here: one can be wider than the letters that follow it.
        let mut lo = 0;
        let mut hi = 1;
        while fits(hi - 1)? {
            lo = hi;
            if hi == rest.len() {
                break;
            }
            hi = (hi * 2).min(rest.len());
        }
        while lo + 1 < hi {
            let mid = (lo + hi) / 2;
            if fits(mid - 1)? {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let (i, text, size) = 'chosen: {
            for least in [Rank::Phrase, Rank::Ordinary, Rank::Emergency, Rank::Cluster] {
                for i in (0..lo).rev().filter(|&i| rest[i].rank >= least) {
                    let hyphen = rest[i].hyphen && least > Rank::Cluster;
                    let text = shown(&hard[start..rest[i].end], hyphen);
                    let size = advance(&text)?;
                    if size > width {
                        continue;
                    }
                    if least == Rank::Phrase && size < fill {
                        break;
                    }
                    break 'chosen (i, text, size);
                }
            }
            return Err(Error::TooNarrow);
        };
        let Boundary { end, rank, .. } = rest[i];
        if !text.is_empty() {
            last = [last[1], (start, rank)];
            lines.push(Line {
                text,
                source: &hard[start..end],
                width: size,
                emergency: rank < Rank::Ordinary,
            });
        }
        start = end;
        rest = &rest[i + 1..];
        // Only skip a space at an actual boundary. A following combining
        // mark can make the space part of the next visible cluster.
        while rest
            .first()
            .is_some_and(|b| b.end == start + 1 && hard.as_bytes()[start] == b' ')
        {
            start += 1;
            rest = &rest[1..];
        }
    }
    // One extra measurement of each half can rescue a short last line.
    // Pick the break nearest the midpoint, at a phrase if there is one,
    // then check actual advances.
    if let [.., left, right] = &mut lines[..]
        && !left.emergency
        && right.width < width / 3
    {
        let [(from, rank), (middle, _)] = last;
        let tail: Vec<_> = ends[ends.partition_point(|b| b.end <= from)..]
            .iter()
            .filter(|b| b.rank > Rank::Cluster)
            .collect();
        let preferred = tail
            .iter()
            .enumerate()
            .take_while(|(_, b)| b.end < middle)
            .filter(|(_, b)| b.rank >= rank && !b.hyphen)
            .min_by_key(|(i, b)| {
                let distance = (i + 1).abs_diff(tail.len().div_ceil(2));
                (b.rank < Rank::Phrase, distance)
            });
        if let Some((_, boundary)) = preferred {
            let (one, two) = (&hard[from..boundary.end], &hard[boundary.end..]);
            let (first, second) = (shown(one, false), shown(two, false));
            if !first.is_empty()
                && let (Ok(a), Ok(b)) = (advance(&first), advance(&second))
                && a <= width
                && b <= width
                && a.abs_diff(b) < left.width.abs_diff(right.width)
            {
                left.text = first;
                left.source = one;
                left.width = a;
                right.text = second;
                right.source = two;
                right.width = b;
            }
        }
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn width(s: &str) -> Option<u32> {
        Some(s.graphemes(true).count() as u32)
    }

    fn lines<'a>(text: &'a str, language: &str, columns: u32) -> Vec<Line<'a>> {
        let layout = paginate(text, language, columns, usize::MAX, width).unwrap();
        layout.pages.into_iter().flatten().collect()
    }

    fn texts(text: &str, language: &str, columns: u32) -> Vec<String> {
        let lines = lines(text, language, columns).into_iter();
        lines.map(|l| l.text.into_owned()).collect()
    }

    #[test]
    fn measure_complete_runs_and_keep_dialogue_pages_readable() {
        let stream = "Wide text\n\nnext\nline\x0ctail";
        let result = paginate(stream, "en", 7, 3, width).unwrap();
        let shown = result.pages.iter().flatten();
        assert!(
            shown
                .map(|l| &l.text)
                .all(|t| matches!(t, Cow::Borrowed(_)))
        );
        let lines: Vec<Vec<_>> = result
            .pages
            .iter()
            .map(|p| p.iter().map(|l| &*l.text).collect())
            .collect();
        assert_eq!(
            lines,
            [vec!["Wide", "text"], vec!["next", "line"], vec!["tail"]]
        );
        let page = paginate("one\n\ntwo", "en", 6, 3, width).unwrap();
        assert_eq!(page.pages[0][1].text, "");
        let kerned = |s: &str| Some(s.replace("AV", "_").len() as u32);
        let result = paginate("AV AV", "en", 3, 2, kerned).unwrap();
        assert_eq!(result.pages[0][0].text, "AV AV");
        assert_eq!(result.pages[0][0].width, 3);
    }

    #[test]
    fn balance_short_endings_and_keep_paragraphs_together_when_space_permits() {
        let story = "Then he slid the bowl\n\nNext\nline";
        let r = paginate(story, "en", 18, 3, width).unwrap();
        assert_eq!(r.pages[0][0].text, "Then he slid");
        assert_eq!(r.pages[0][1].text, "the bowl");
        assert_eq!(r.pages[1][0].text, "Next");
        let r = paginate("一二三四五六七八九", "zh-CN", 8, 3, width).unwrap();
        assert_eq!(r.pages[0][0].text, "一二三四五");
        assert_eq!(r.pages[0][1].text, "六七八九");
        let r = paginate("one two three four five", "en", 5, 4, width).unwrap();
        assert_eq!(r.pages.iter().map(Vec::len).collect::<Vec<_>>(), [3, 2]);
        let r = paginate("a\n\nb\n\nc", "en", 3, 1, width).unwrap();
        assert_eq!(r.pages.len(), 3);
        let r = paginate("one\n\nthree four", "en", 6, 3, width).unwrap();
        assert_eq!(r.pages[0].len(), 1);
        assert_eq!(r.pages[1].len(), 2);
        let r = paginate("one two", "en", 20, usize::MAX, width).unwrap();
        assert_eq!(r.pages[0][0].text, "one two");
    }

    #[test]
    fn avoid_stranded_punctuation_and_never_split_a_grapheme() {
        for (source, language) in [
            ("舟の上「朝だ。」次の岸へ。", "ja"),
            ("去码头，带上水！", "zh-CN"),
            ("燈籠（兩盞）帶走。", "zh-TW"),
            ("カッパはケーキが好き。", "ja"),
        ] {
            let lines = lines(source, language, 4);
            assert_eq!(texts(source, language, 4).concat(), source);
            assert!(lines.iter().all(|l| {
                l.width <= 4
                    && !l.text.ends_with(['「', '（'])
                    && !l
                        .text
                        .starts_with(['，', '。', '！', '」', '）', 'ッ', 'ー'])
            }));
        }
        for word in ["e\u{301}", "각", "👨‍👩‍👧‍👦", "🇫🇷"] {
            let source = word.repeat(3);
            let r = paginate(&source, "en", 1, 2, width).unwrap();
            assert_eq!(r.pages.len(), 2);
            assert!(r.pages.iter().flatten().all(|l| l.text == word));
        }
        let joined = paginate("A \u{301}B", "en", 1, 3, width).unwrap();
        assert_eq!(joined.pages[0][1].text, " \u{301}");
        assert_eq!(
            texts("Clair de\u{a0}lune", "fr", 7),
            ["Clair", "de\u{a0}lune"]
        );
    }

    #[test]
    fn marks_and_curly_quotes_stay_on_their_side_of_a_line_end() {
        for source in [
            "他说：“快走吧。”然后走了。",
            "看‘这里’吧。",
            "看‘葛\u{e0100}’吧。",
            "步行3～5步就到。",
            "让·雅克·卢梭来了。",
        ] {
            for columns in 3..=10 {
                let lines = lines(source, "zh-CN", columns);
                assert_eq!(texts(source, "zh-CN", columns).concat(), source);
                assert!(lines.iter().all(|l| {
                    !l.emergency
                        && !l.text.ends_with(['“', '‘'])
                        && !l.text.starts_with(['”', '’', '～', '·'])
                }));
            }
        }
        let source = "He said “go on” to l’Oural · 3·5 rock ’n’ roll";
        for (columns, expected) in [
            (7, "He said|“go on”|to|l’Oural|· 3·5|rock ’|n’ roll"),
            (11, "He said “go|on” to|l’Oural ·|3·5|rock ’n’|roll"),
            (16, "He said “go on”|to l’Oural · 3·5|rock ’n’ roll"),
        ] {
            assert_eq!(texts(source, "en", columns).join("|"), expected);
        }
    }

    #[test]
    fn korean_words_split_only_where_no_space_fits() {
        let source = "밤하늘에 불꽃놀이가 시작되었습니다.";
        for columns in 8..20 {
            assert_eq!(texts(source, "ko", columns).join(" "), source);
        }
        let lines = lines(source, "ko", 5);
        assert_eq!(lines[2].text, "시작되었습");
        assert_eq!(lines[3].text, "니다.");
        assert!(lines.iter().all(|l| !l.emergency));
    }

    #[test]
    fn japanese_lines_end_at_phrases_that_fill_a_third_of_them() {
        for (source, columns, expected) in [
            (
                "暗くなる前に火皿へ油を注ぐ。",
                7,
                "暗くなる前に|火皿へ油を|注ぐ。",
            ),
            (
                "その席は空けておいて。前にお椀をひとつ置いてね。",
                16,
                "その席は空けておいて。|前にお椀をひとつ置いてね。",
            ),
            ("（東）西，南．北！上", 4, "（東）|西，南．|北！上"),
            (
                "東へ大型貨物船接近中です。",
                9,
                "東へ大型貨物船接近|中です。",
            ),
            (
                "一度だけ、力尽きてもうたた寝ですむ。",
                12,
                "一度だけ、|力尽きてもうたた|寝ですむ。",
            ),
            (
                "東へ。大型貨物船接近中です。",
                12,
                "東へ。|大型貨物船接近中です。",
            ),
        ] {
            assert_eq!(texts(source, "ja", columns).join("|"), expected);
        }
    }

    #[test]
    fn other_languages_break_wherever_unicode_allows() {
        for language in ["en", "de", "fr", "es-ES", "pt-BR", "ru", "zh-CN", "zh-TW"] {
            for (source, expected) in [
                (
                    "暗くなる前に火皿へ油を注ぐ。",
                    "暗くなる前に火皿|へ油を注ぐ。",
                ),
                (
                    "밤하늘에 불꽃놀이가 시작되었습니다.",
                    "밤하늘에 불꽃놀|이가 시작되었습|니다.",
                ),
            ] {
                assert_eq!(texts(source, language, 8).join("|"), expected);
            }
        }
    }

    #[test]
    fn a_cut_word_ends_with_a_measured_hyphen() {
        let source = "Das Feuer\u{ad}werk";
        assert_eq!(texts(source, "de", 13), ["Das Feuerwerk"]);
        let broken = lines(source, "de", 10);
        assert_eq!(broken[0].text, "Das Feuer-");
        assert_eq!(broken[0].source, "Das Feuer\u{ad}");
        assert_eq!((broken[0].width, broken[0].emergency), (10, false));
        assert_eq!(texts(source, "de", 9), ["Das", "Feuerwerk"]);
        assert_eq!(texts("Feuer\u{ad}werk", "de", 5), ["Feue-", "rwerk"]);
        for (source, expected) in [
            ("foo-\u{ad}bar", ["foo-", "bar"]),
            ("foo \u{ad}bar", ["foo", "bar"]),
            ("漢\u{ad}字", ["漢", "字"]),
            ("1\u{ad}2", ["1", "2"]),
        ] {
            let columns = source.chars().count() as u32 - 3;
            assert_eq!(texts(source, "de", columns.max(1)), expected);
        }
        for columns in 3..=11 {
            let lines = lines("Das \u{200b}Feuer\u{ad}werk", "de", columns);
            assert_eq!(lines.iter().map(Line::letters).sum::<usize>(), 12);
        }
        assert_eq!(
            texts("東京カタカナ12345", "ja", 3).concat(),
            "東京カタカナ12345"
        );
        let broad = |s: &str| Some((s.len() + 2 * s.matches('-').count()) as u32);
        let whole = paginate("will", "en", 4, 1, broad).unwrap();
        assert_eq!(whole.pages[0][0].text, "will");
    }

    #[test]
    fn only_a_cluster_wider_than_the_column_is_too_narrow() {
        assert_eq!(texts("3\u{202f}m", "fr", 2), ["3\u{202f}", "m"]);
        assert_eq!(texts("漢\u{2060}字\u{2060}。", "ja", 1), ["漢", "字", "。"]);
        assert_eq!(texts("a\u{200b}b\u{2060}c", "en", 3), ["abc"]);
        assert_eq!(texts("a\n\u{200b}\nb", "en", 3), ["a", "", "b"]);
    }

    #[test]
    fn reflow_preserves_all_visible_text_and_fits_each_measured_line() {
        let source = "Au bord de l’eau\u{202f}?\n\n暗くなる前に「一緒に帰ろう。」\n\
                      Wiederaufbau der alten Brücke\x0c한밤중에 등불이 보였다. Там свет.\n\n\
                      E\u{301}clair e\u{301}lan 👩‍🔧 🌙";
        let visible = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        let advance = |s: &str| {
            Some(
                1 + s
                    .graphemes(true)
                    .map(|g| if g.is_ascii() { 1 } else { 2 })
                    .sum::<u32>(),
            )
        };
        for columns in 9..=41 {
            for rows in [1, 2, 3, 4, 7, 20] {
                let layout = paginate(source, "fr", columns, rows, advance).unwrap();
                let mut restored = String::new();
                let mut covered = String::new();
                for page in &layout.pages {
                    assert!((1..=rows).contains(&page.len()));
                    assert_ne!(page.first().unwrap().text, "");
                    assert_ne!(page.last().unwrap().text, "");
                    for line in page.iter().filter(|l| !l.text.is_empty()) {
                        assert_eq!(advance(&line.text), Some(line.width));
                        assert!(line.width <= columns);
                        restored.push_str(line.text.trim_end_matches('-'));
                        covered.push_str(line.source);
                    }
                }
                assert_eq!(visible(&restored), visible(source));
                assert_eq!(visible(&covered), visible(source));
            }
        }
    }

    #[test]
    fn report_emergency_splits_and_fail_closed_on_missing_metrics() {
        let r = paginate("Lagerbestand", "de", 5, 2, width).unwrap();
        assert_eq!(r.pages[0][0].text, "Lage-");
        assert!(r.pages[0][0].emergency);
        assert_eq!(r.pages[1][0].text, "tand");
        let single = |measure: fn(&str) -> Option<u32>| paginate("x", "en", 1, 1, measure);
        assert_eq!(single(|_| None), Err(Error::MissingMetrics));
        assert_eq!(single(|_| Some(2)), Err(Error::TooNarrow));
        assert_eq!(paginate("a", "en", 1, 0, width), Err(Error::InvalidBounds));
        for text in ["", "\n", "a\0b", &"a".repeat(65_537)] {
            assert_eq!(paginate(text, "en", 5, 1, width), Err(Error::InvalidText));
        }
        let mut bytes = 0;
        let source = "1".repeat(32_768);
        let result = paginate(&source, "en", 4, 5, |s| {
            bytes += s.len();
            Some(s.len() as u32)
        })
        .unwrap();
        assert!(bytes < 10 * source.len());
        assert_eq!(
            result
                .pages
                .iter()
                .flatten()
                .map(|l| &*l.text)
                .collect::<String>(),
            source
        );
    }
}
