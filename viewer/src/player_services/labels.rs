//! Share measured font masks between settings, controls and live messages.
use super::Menu;
use crate::game_text::{Message, line};
use std::{cell::RefCell, collections::VecDeque, rc::Rc};
use taktvale_windows::player::{
    Language,
    text::{self, Mask},
};

const MAX_MASKS: usize = 128;
const MAX_RUNS: usize = 256 * 1024;

type Entry = (Language, String, u16, Option<Rc<Mask>>);

fn runs(entry: &Entry) -> usize {
    entry.3.as_ref().map_or(0, |m| m.runs.capacity())
}

#[derive(Default)]
pub(super) struct Fonts(RefCell<VecDeque<Entry>>);

impl Fonts {
    pub(super) fn get(&self, language: Language, label: &str, height: u16) -> Option<Rc<Mask>> {
        if label.is_empty() || label.len() > 1024 {
            return None;
        }
        let mut entries = self.0.borrow_mut();
        let found = entries
            .iter()
            .position(|(l, s, h, _)| (*l, *h) == (language, height) && s == label);
        // A clock or moving waypoint changes often. Keep hot labels when
        // those values cycle through more than a whole cache.
        let entry = if let Some(i) = found {
            entries.remove(i).unwrap()
        } else {
            let entry = (
                language,
                label.to_owned(),
                height,
                text::label(language, label, height).map(Rc::new),
            );
            let size = runs(&entry);
            if size > MAX_RUNS {
                return entry.3;
            }
            let mut total = size + entries.iter().map(runs).sum::<usize>();
            while entries.len() >= MAX_MASKS || total > MAX_RUNS {
                total -= runs(&entries.pop_front().unwrap());
            }
            entry
        };
        let mask = entry.3.clone();
        entries.push_back(entry);
        mask
    }
}

pub(crate) struct Ink {
    mask: Rc<Mask>,
    pixel: f32,
    density: f32,
}

impl Ink {
    pub fn width(&self) -> f32 {
        f32::from(self.mask.width) * self.pixel
    }

    pub fn paint(&self, [x, middle]: [f32; 2], mut fill: impl FnMut([f32; 4], f32)) {
        let snap = |v: f32| (v * self.density).round() / self.density;
        let step = self.pixel;
        let left = snap(x);
        let top = snap(middle - f32::from(self.mask.height) * step * 0.5);
        for run in &self.mask.runs {
            fill(
                [
                    left + f32::from(run.x) * step,
                    top + f32::from(run.y) * step,
                    f32::from(run.width) * step,
                    step,
                ],
                f32::from(run.coverage) / 8.,
            );
        }
    }
}

impl Menu {
    /// Render the whole row again on a font miss. A nested term must use
    /// the same catalog as its sentence, including the fallback pass.
    pub fn ink(&self, row: &[Message<'_>], width: f32, height: f32, density: f32) -> Option<Ink> {
        // Silent command captures are deterministic on hosts with different installed fonts.
        if !self.live && self.profile.preferences.language == "system" {
            return None;
        }
        let density = density.clamp(0.5, 2.);
        let scale = f32::from(self.profile.preferences.text_size) / 100.;
        let pixels = (height * scale * density).round().clamp(10., 64.) as u16;
        let render = |language: Language| {
            self.panel
                .fonts
                .get(language, &line(language.tag(), row), pixels)
        };
        let language = self.language();
        let mask = render(language).or_else(|| {
            // An authored title may use another script regardless of the UI selection.
            if let [Message::Literal(title)] = row
                && !title.is_ascii()
            {
                return [
                    Language::Japanese,
                    Language::Simplified,
                    Language::Traditional,
                    Language::Korean,
                    Language::English,
                ]
                .into_iter()
                .filter(|&font| font != language)
                .find_map(render);
            }
            (language != Language::English)
                .then(|| render(Language::English))
                .flatten()
        })?;
        let pixel = (width / f32::from(mask.width))
            .min((height * 1.5) / f32::from(mask.height))
            .min(density.recip());
        Some(Ink {
            mask,
            pixel,
            density,
        })
    }
}
