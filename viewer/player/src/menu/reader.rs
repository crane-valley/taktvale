use super::Menu;
use crate::phrase::Phrase;
use std::cell::{Ref, RefCell};
use taktvale_client::{
    shell::Key,
    windows::player::{Language, text::Metrics},
};
use taktvale_localization::layout::paginate;

type Line = &'static dyn Phrase;
pub type Dialogue = &'static [(Line, Line)];
pub(super) const WIDTH: f32 = 872.;
const HEIGHT: f32 = 261.;

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Position {
    turn: usize,
    offset: usize,
}

pub(super) struct Page {
    start: Position,
    pub speaker: Line,
    pub lines: Vec<String>,
}

pub(super) struct Book {
    key: (Language, u16, u32),
    pub language: Language,
    pub title: Line,
    pub pages: Vec<Page>,
    pub step: f32,
    pub pixels: u16,
    pub scale: f32,
}

impl Book {
    fn index(&self, position: Position) -> usize {
        self.pages
            .partition_point(|p| p.start <= position)
            .saturating_sub(1)
    }

    fn build(
        key: (Language, u16, u32),
        title: Line,
        turns: Dialogue,
        language: Language,
        strokes: bool,
    ) -> Option<Self> {
        let (_, pixels, width) = key;
        let scale = WIDTH / width as f32;
        let font = if strokes {
            None
        } else {
            Some(Metrics::new(language, pixels)?)
        };
        let step = match &font {
            Some(font) => (font.measure("Ag")?[1] as f32 * scale + 7.).ceil(),
            None => 32.,
        };
        let rows = (HEIGHT / step).floor() as usize;
        let mut pages = Vec::new();
        for (turn, &(speaker, message)) in turns.iter().enumerate() {
            let text = message.text(language.tag());
            let layout = paginate(&text, language.tag(), width, rows, |s| match &font {
                Some(f) => Some(f.measure(s)?[0]),
                None => Some((s.chars().count() as f32 * 16. / scale).ceil() as u32),
            })
            .ok()?;
            let mut offset = 0;
            for page in layout.pages {
                let start = Position { turn, offset };
                let mut lines = Vec::new();
                for line in page {
                    if line.text.len() > 1024 {
                        return None;
                    }
                    let hidden = ['\u{ad}', '\u{200b}', '\u{2060}'];
                    let shown = |c: &char| !c.is_whitespace() && !hidden.contains(c);
                    offset += line.source.chars().filter(shown).count();
                    lines.push(line.text.into_owned());
                }
                pages.push(Page {
                    start,
                    speaker,
                    lines,
                });
            }
        }
        Some(Self {
            key,
            language,
            title,
            pages,
            step,
            pixels: if strokes { 0 } else { pixels },
            scale,
        })
    }
}

#[derive(Default)]
pub(super) struct Reader {
    story: Option<(Line, Dialogue)>,
    pub position: Option<Position>,
    book: RefCell<Option<Book>>,
}

impl Menu {
    pub fn with_dialogue(mut self, title: Line, turns: Dialogue) -> Self {
        if !turns.is_empty() {
            self.reader.story = Some((title, turns));
        }
        self
    }
}

impl Reader {
    pub fn available(&self) -> bool {
        self.story.is_some()
    }

    pub fn close(&mut self) {
        self.position = None;
        *self.book.get_mut() = None;
    }

    pub fn input(&mut self, key: Key) {
        let Some(position) = self.position else {
            if key == Key::F1 && self.available() {
                self.position = Some(Position::default());
            }
            return;
        };
        if matches!(key, Key::F1 | Key::Escape) {
            self.close();
            return;
        }
        let Some(book) = self.book.get_mut() else {
            return;
        };
        let i = book.index(position);
        let new = match key {
            Key::ArrowUp | Key::ArrowLeft | Key::PageUp => i.saturating_sub(1),
            Key::ArrowDown | Key::ArrowRight | Key::PageDown | Key::Enter | Key::Space => {
                (i + 1).min(book.pages.len() - 1)
            }
            Key::Home => 0,
            Key::End => book.pages.len() - 1,
            _ => return,
        };
        self.position = Some(book.pages[new].start);
    }

    pub fn view(
        &self,
        language: Language,
        density: f32,
        size: f32,
    ) -> Option<(Ref<'_, Book>, usize)> {
        let (title, turns) = self.story?;
        let position = self.position?;
        // The overlay emits a quad per coverage run. Cap sampling density
        // independently of the player's chosen logical text size.
        let density = density.clamp(0.5, 1.5);
        let key = (
            language,
            (22. * density * size).round() as u16,
            (WIDTH * density).round() as u32,
        );
        let mut slot = self.book.borrow_mut();
        if slot.as_ref().is_none_or(|b| b.key != key) {
            *slot = Book::build(key, title, turns, language, false)
                .or_else(|| Book::build(key, title, turns, Language::English, false))
                .or_else(|| Book::build(key, title, turns, Language::English, true));
        }
        drop(slot);
        let book = Ref::filter_map(self.book.borrow(), Option::as_ref).ok()?;
        let index = book.index(position);
        Some((book, index))
    }
}

#[test]
fn added_hyphens_do_not_move_the_reading_position() {
    struct Word;
    impl Phrase for Word {
        fn text(&self, _: &str) -> std::borrow::Cow<'_, str> {
            "a".repeat(2000).into()
        }
    }
    const TURNS: Dialogue = &[(&super::Message::FieldNotes, &Word)];
    let (language, title) = (Language::English, TURNS[0].0);
    let key = (language, 22, WIDTH as u32);
    let book = Book::build(key, title, TURNS, language, true).unwrap();
    assert!(book.pages.len() > 2);
    for pages in book.pages.windows(2) {
        let letters: usize = pages[0].lines.iter().map(|l| l.matches('a').count()).sum();
        assert!(pages[0].lines[0].ends_with('-'));
        assert_eq!(pages[1].start.offset - pages[0].start.offset, letters);
    }
}

#[test]
fn maintain_the_same_turn_and_reading_position_across_resizes() {
    let title = &super::Message::FieldNotes;
    let mut menu = Menu::silent(&[]).with_dialogue(title, super::tests::NOTES);
    menu.input(Key::F4, true);
    menu.input(Key::F1, true);
    menu.overlay([1280, 720]);
    menu.input(Key::End, true);
    let here = menu.reader.position.unwrap();
    assert_eq!(here.turn, 1);
    assert!(here.offset > 0);
    for (density, scale) in [(1., 1.), (0.8, 1.3), (3., 1.15), (1., 1.)] {
        let (book, i) = menu.reader.view(Language::English, density, scale).unwrap();
        assert!(book.pages[i].start <= here);
        assert!(book.pages.get(i + 1).is_none_or(|next| next.start > here));
        assert_eq!(book.pages[i].start.turn, 1);
    }
    menu.input(Key::F4, true);
    assert!(!menu.visible() && menu.reader.position.is_none());
}
