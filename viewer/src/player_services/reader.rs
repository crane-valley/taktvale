//! A conversation belongs to a player. Only page turns and local font metrics
//! affect the reader, outside of world state, input journals and saved settings.
use super::Menu;
use crate::game_text::Message;
use std::cell::{Ref, RefCell};
use taktvale_localization::layout::paginate;
use taktvale_windows::player::{Language, text::Metrics};
use winit::keyboard::KeyCode::{self, *};

type Line = Message<'static>;
type Conversation = &'static [(Line, Line)];
pub(super) const WIDTH: f32 = 872.;
const HEIGHT: f32 = 261.;

// Retain the passage across reflow, even when a page moves to a new index.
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
        turns: Conversation,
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
            let text = message.render(language.tag());
            let layout = paginate(&text, width, rows, |s| match &font {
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
                    offset += line.text.chars().filter(|c| !c.is_whitespace()).count();
                    lines.push(line.text.to_owned());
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
    story: Option<(Line, Conversation)>,
    pub position: Option<Position>,
    book: RefCell<Option<Book>>,
}

impl Menu {
    pub fn with_dialogue(mut self, title: Line, turns: Conversation) -> Self {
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

    pub fn input(&mut self, key: KeyCode) {
        let Some(position) = self.position else {
            if key == F1 && self.available() {
                self.position = Some(Position::default());
            }
            return;
        };
        if matches!(key, F1 | Escape) {
            self.close();
            return;
        }
        let Some(book) = self.book.get_mut() else {
            return;
        };
        let i = book.index(position);
        let new = match key {
            ArrowUp | ArrowLeft | PageUp => i.saturating_sub(1),
            ArrowDown | ArrowRight | PageDown | Enter | Space => (i + 1).min(book.pages.len() - 1),
            Home => 0,
            End => book.pages.len() - 1,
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
fn maintain_the_same_turn_and_reading_position_across_resizes() {
    use crate::game_text::{Gender, Message as M};
    let mut menu = Menu::silent(&[]).with_dialogue(
        M::Tale,
        &[
            (
                M::VoiceOne,
                M::Telling {
                    actor: Gender::Other,
                    count: 2,
                },
            ),
            (M::VoiceTwo, M::Answer),
        ],
    );
    menu.input(F4, true);
    menu.input(F1, true);
    menu.overlay([1280, 720]);
    menu.input(End, true);
    let here = menu.reader.position.unwrap();
    assert_eq!(here.turn, 1);
    assert!(here.offset > 0);
    for (density, scale) in [(1., 1.), (0.8, 1.3), (3., 1.15), (1., 1.)] {
        let (book, i) = menu.reader.view(Language::English, density, scale).unwrap();
        assert!(book.pages[i].start <= here);
        assert!(book.pages.get(i + 1).is_none_or(|next| next.start > here));
        assert_eq!(book.pages[i].start.turn, 1);
    }
    menu.input(F4, true);
    assert!(!menu.visible() && menu.reader.position.is_none());
}
