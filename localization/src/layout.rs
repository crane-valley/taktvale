//! Left-to-right dialogue using a caller's whole-line advance measurements.
//! The same breaker serves a font-backed player and an editor's column estimate.
use unicode_linebreak::{BreakClass, break_property, linebreaks};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, PartialEq, Eq)]
pub struct Line<'a> {
    pub text: &'a str,
    pub width: u32,
    /// True only for a split inside an otherwise unbreakable word.
    pub emergency: bool,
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
pub fn paginate(
    text: &str,
    width: u32,
    rows: usize,
    mut measure: impl FnMut(&str) -> Option<u32>,
) -> Result<Layout<'_>, Error> {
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
            if hard.trim().is_empty() {
                gap = !page.is_empty();
                continue;
            }
            let mut lines = wrap(hard, width, &mut measure)?.into_iter();
            let space = (rows - page.len()).saturating_sub(usize::from(gap));
            // Avoid stranding just the start of a new passage at the foot of
            // the page. Keep a short paragraph together when it fits on a fresh one.
            if !page.is_empty() && lines.len() > space && (space < 2 || gap && lines.len() <= rows)
            {
                result.pages.push(std::mem::take(&mut page));
            }
            if gap && !page.is_empty() {
                page.push(Line {
                    text: "",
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

struct Boundary {
    end: usize,
    normal: bool,
}

// Keep punctuation with its neighbour even at an emergency break. Treat
// small kana as non-starters for these horizontal Japanese captions.
fn can_split(left: char, right: char) -> bool {
    use BreakClass::*;
    !matches!(left, '“' | '‘')
        && !matches!(right, '”' | '’')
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

fn wrap<'a>(
    hard: &'a str,
    width: u32,
    measure: &mut impl FnMut(&str) -> Option<u32>,
) -> Result<Vec<Line<'a>>, Error> {
    let mut breaks = linebreaks(hard).map(|(end, _)| end).peekable();
    let mut ends = Vec::new();
    for (offset, grapheme) in hard.grapheme_indices(true) {
        let end = offset + grapheme.len();
        while breaks.peek().is_some_and(|n| *n < end) {
            breaks.next();
        }
        if end == hard.len()
            || can_split(
                grapheme.chars().next().unwrap(),
                hard[end..].chars().next().unwrap(),
            )
        {
            ends.push(Boundary {
                end,
                normal: breaks.peek() == Some(&end),
            });
        }
    }

    let mut lines = Vec::new();
    let mut last_starts = [0, 0];
    let mut start = 0;
    let mut rest = ends.as_slice();
    while start < hard.len() {
        let slice = |i: usize| hard[start..rest[i].end].trim_end_matches(' ');
        let mut fits = |i| {
            let part = slice(i);
            if part.is_empty() {
                Ok(true)
            } else {
                measure(part)
                    .map(|n| n <= width)
                    .ok_or(Error::MissingMetrics)
            }
        };
        // Grow from the cursor. Searching the entire remaining paragraph on
        // every line would repeatedly measure very long suffixes.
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
        if lo == 0 {
            return Err(Error::TooNarrow);
        }
        let i = rest[..lo].iter().rposition(|b| b.normal).unwrap_or(lo - 1);
        let text = slice(i);
        if !text.is_empty() {
            let size = measure(text).ok_or(Error::MissingMetrics)?;
            if size > width {
                return Err(Error::TooNarrow);
            }
            last_starts = [last_starts[1], start];
            lines.push(Line {
                text,
                width: size,
                emergency: !rest[i].normal,
            });
        }
        start = rest[i].end;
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
    // Pick the legal break nearest the midpoint, then check actual advances.
    if let [.., left, right] = &mut lines[..]
        && !left.emergency
        && right.width < width / 3
    {
        let [from, middle] = last_starts;
        let tail = &ends[ends.partition_point(|b| b.end <= from)..];
        let preferred = tail
            .iter()
            .enumerate()
            .take_while(|(_, b)| b.end < middle)
            .filter(|(_, b)| b.normal)
            .min_by_key(|(i, _)| (i + 1).abs_diff(tail.len().div_ceil(2)));
        if let Some((_, boundary)) = preferred {
            let first = hard[from..boundary.end].trim_end_matches(' ');
            let second = hard[boundary.end..].trim_end_matches(' ');
            if !first.is_empty()
                && let (Some(a), Some(b)) = (measure(first), measure(second))
                && a <= width
                && b <= width
                && a.abs_diff(b) < left.width.abs_diff(right.width)
            {
                left.text = first;
                left.width = a;
                right.text = second;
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

    #[test]
    fn measure_complete_runs_and_keep_dialogue_pages_readable() {
        let stream = "Wide text\n\nnext\nline\x0ctail";
        let result = paginate(stream, 7, 3, width).unwrap();
        let lines: Vec<Vec<_>> = result
            .pages
            .iter()
            .map(|p| p.iter().map(|l| l.text).collect())
            .collect();
        assert_eq!(
            lines,
            [vec!["Wide", "text"], vec!["next", "line"], vec!["tail"]]
        );
        let page = paginate("one\n\ntwo", 6, 3, width).unwrap();
        assert_eq!(page.pages[0][1].text, "");
        let result = paginate("AV AV", 3, 2, |s| Some(s.replace("AV", "_").len() as u32)).unwrap();
        assert_eq!(result.pages[0][0].text, "AV AV");
        assert_eq!(result.pages[0][0].width, 3);
    }

    #[test]
    fn balance_short_endings_and_keep_paragraphs_together_when_space_permits() {
        let story = "Then he slid the bowl\n\nNext\nline";
        let r = paginate(story, 18, 3, width).unwrap();
        assert_eq!(r.pages[0][0].text, "Then he slid");
        assert_eq!(r.pages[0][1].text, "the bowl");
        assert_eq!(r.pages[1][0].text, "Next");
        let r = paginate("一二三四五六七八九", 8, 3, width).unwrap();
        assert_eq!(r.pages[0][0].text, "一二三四五");
        assert_eq!(r.pages[0][1].text, "六七八九");
        let r = paginate("one two three four five", 5, 4, width).unwrap();
        assert_eq!(r.pages.iter().map(Vec::len).collect::<Vec<_>>(), [3, 2]);
        let r = paginate("a\n\nb\n\nc", 3, 1, width).unwrap();
        assert_eq!(r.pages.len(), 3);
        let r = paginate("one\n\nthree four", 6, 3, width).unwrap();
        assert_eq!(r.pages[0].len(), 1);
        assert_eq!(r.pages[1].len(), 2);
        let r = paginate("one two", 20, usize::MAX, width).unwrap();
        assert_eq!(r.pages[0][0].text, "one two");
    }

    #[test]
    fn avoid_stranded_punctuation_and_never_split_a_grapheme() {
        for source in [
            "舟の上「朝だ。」次の岸へ。",
            "去码头，带上水！",
            "燈籠（兩盞）帶走。",
            "カッパはケーキが好き。",
        ] {
            let result = paginate(source, 4, 10, width).unwrap();
            let lines = &result.pages[0];
            assert_eq!(lines.iter().map(|l| l.text).collect::<String>(), source);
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
            let r = paginate(&source, 1, 2, width).unwrap();
            assert_eq!(r.pages.len(), 2);
            assert!(r.pages.iter().flatten().all(|l| l.text == word));
        }
        let joined = paginate("A \u{301}B", 1, 3, width).unwrap();
        assert_eq!(joined.pages[0][1].text, " \u{301}");
        let result = paginate("Clair de\u{a0}lune", 7, 2, width).unwrap();
        assert_eq!(result.pages[0][1].text, "de\u{a0}lune");
        assert_eq!(paginate("3\u{202f}m", 2, 2, width), Err(Error::TooNarrow));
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
                let layout = paginate(source, columns, rows, advance).unwrap();
                let mut restored = String::new();
                for page in &layout.pages {
                    assert!((1..=rows).contains(&page.len()));
                    assert_ne!(page.first().unwrap().text, "");
                    assert_ne!(page.last().unwrap().text, "");
                    for line in page.iter().filter(|l| !l.text.is_empty()) {
                        assert_eq!(advance(line.text), Some(line.width));
                        assert!(line.width <= columns);
                        restored.push_str(line.text);
                    }
                }
                assert_eq!(visible(&restored), visible(source));
            }
        }
    }

    #[test]
    fn report_emergency_splits_and_fail_closed_on_missing_metrics() {
        let r = paginate("Lagerbestand", 5, 2, width).unwrap();
        assert_eq!(r.pages[0][0].text, "Lager");
        assert!(r.pages[0][0].emergency);
        assert_eq!(r.pages[1][0].text, "nd");
        assert_eq!(paginate("x", 1, 1, |_| None), Err(Error::MissingMetrics));
        assert_eq!(paginate("x", 1, 1, |_| Some(2)), Err(Error::TooNarrow));
        assert_eq!(paginate("a", 1, 0, width), Err(Error::InvalidBounds));
        for text in ["", "\n", "a\0b", &"a".repeat(65_537)] {
            assert_eq!(paginate(text, 5, 1, width), Err(Error::InvalidText));
        }
        let mut bytes = 0;
        let source = "x".repeat(32_768);
        let result = paginate(&source, 4, 5, |s| {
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
                .map(|l| l.text)
                .collect::<String>(),
            source
        );
    }
}
