use super::{
    Capture, Menu, Text,
    overlay::{Canvas, logical},
    preferences::{Background, Controller, OPTIONS},
    strings::{NAMES, action_count},
};
use crate::game_text::Message as M;
use taktvale_windows::player::{
    Language,
    pad::{Button, Family},
};
use winit::{
    event::{MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::KeyCode::*,
};

const GOLD: u32 = 0xffc575;
const MINT: u32 = 0x9ce4d0;
const TEXT: u32 = 0xf2f7f5;
const MUTED: u32 = 0xafc5cb;
const OPTION_TOP: f32 = 135.;
const OPTION_STEP: f32 = 44.;
const FIRST: f32 = 209.;
const STEP: f32 = 46.;
const HEIGHT: f32 = 46.;

#[derive(Default)]
pub(super) struct Panel {
    pub(super) fonts: super::labels::Fonts,
    pub pointer: Option<[f32; 2]>,
}

struct Painter<'a> {
    canvas: &'a mut Canvas,
    language: Language,
    scale: f32,
    panel: &'a Panel,
}

impl Painter<'_> {
    fn word(&mut self, rect: [f32; 3], height: f32, text: Text, tint: u32) {
        self.line(
            rect,
            height,
            text.get(self.language),
            text.get(Language::English),
            tint,
        )
    }

    fn literal(&mut self, rect: [f32; 3], height: f32, label: &str, tint: u32) {
        self.line(rect, height, label, label, tint)
    }

    fn button(
        &mut self,
        [mut x, y, mut w]: [f32; 3],
        height: f32,
        device: Family,
        key: Button,
        layer: bool,
    ) {
        let size = height * self.scale;
        if layer {
            let prefix = if device == Family::Xbox {
                "LT +"
            } else {
                "L2 +"
            };
            self.literal([x, y, 2.5 * size], height, prefix, MINT);
            x += 2.7 * size;
            w -= 2.7 * size;
        }
        if device == Family::DualSense && self.canvas.face(key, [x, y], size, MINT) {
            return;
        }
        self.line(
            [x, y, w],
            height,
            key.symbol(device),
            key.label(device),
            MINT,
        )
    }

    fn line(
        &mut self,
        [x, y, width]: [f32; 3],
        height: f32,
        value: &str,
        fallback: &str,
        tint: u32,
    ) {
        // Rasterize for the actual back buffer. One mask pixel maps to one
        // output pixel unless a row needs to shrink or hits the size bound.
        let density = self.canvas.density();
        let wanted = height * self.scale * density;
        let height = wanted.round().clamp(10., 96.) as u16;
        let Some(mask) = self
            .panel
            .fonts
            .get(self.language, value, height)
            .or_else(|| self.panel.fonts.get(Language::English, fallback, height))
        else {
            self.canvas.fallback([x, y, width], fallback, tint);
            return;
        };
        let pixel = if (10.0..=96.0).contains(&wanted) {
            density.recip()
        } else {
            wanted / (f32::from(height) * density)
        };
        let scale = (width / f32::from(mask.width))
            .min(39. / f32::from(mask.height))
            .min(pixel);
        self.mask([x, y], &mask, scale, tint);
    }

    fn label(&mut self, rect: [f32; 3], height: f32, message: M<'_>, tint: u32) {
        self.line(
            rect,
            height,
            &message.render(self.language.tag()),
            &message.render("en"),
            tint,
        );
    }

    fn mask(
        &mut self,
        [x, y]: [f32; 2],
        mask: &taktvale_windows::player::text::Mask,
        scale: f32,
        tint: u32,
    ) {
        let [x, top] = self
            .canvas
            .snap([x, y - f32::from(mask.height) * scale / 2.]);
        for run in &mask.runs {
            self.canvas.fill(
                [
                    x + f32::from(run.x) * scale,
                    top + f32::from(run.y) * scale,
                    f32::from(run.width) * scale,
                    scale,
                ],
                tint,
                f32::from(run.coverage) / 8.,
            );
        }
    }
}

impl Menu {
    fn start_row(&self) -> usize {
        self.row
            .saturating_sub(4)
            .min(self.actions.len().saturating_sub(7))
    }

    pub(super) fn message(&self) -> Text {
        if matches!(self.status, Text::Live | Text::Edited)
            && self.options
            && OPTIONS[self.row] == Text::Controller
            && self.profile.preferences.controller == Controller::DualSense
            && self.pad.reader.as_ref().is_some_and(|c| !c.raw_available())
        {
            Text::Missing
        } else if self.online && self.status == Text::Live {
            Text::Online
        } else {
            self.status
        }
    }

    fn close_button(&self) -> Button {
        // East is a binding candidate while listening for a button.
        if self.capture == Some(Capture::Pad) {
            Button::Menu
        } else {
            Button::East
        }
    }

    pub(super) fn draw(&self, canvas: &mut Canvas) {
        if !self.open {
            return;
        }
        let language = self.language();
        let p = &self.profile.preferences;
        let mut paint = Painter {
            canvas,
            language,
            scale: f32::from(p.text_size) / 100.,
            panel: &self.panel,
        };
        if self.reader.position.is_some() {
            self.reading(&mut paint);
            return;
        }
        paint.canvas.fill([134., 35., 1012., 650.], 0x0a1822, 0.985);
        paint.canvas.fill([134., 35., 1012., 4.], GOLD, 1.);
        let device = self.family();
        let shortcut = |paint: &mut Painter<'_>, rect, keyboard, key| {
            if self.pad.last_pad {
                paint.button(rect, 16., device, key, false);
            } else {
                paint.literal(rect, 16., keyboard, MINT);
            }
        };
        for (x, tab, active) in [
            (168., Text::Controls, !self.options),
            (500., Text::Options, self.options),
        ] {
            paint.word([x, 85., 310.], 24., tab, if active { TEXT } else { MUTED });
            if active {
                paint.canvas.fill([x, 109., 284., 3.], MINT, 1.)
            }
        }
        if self.capture.is_none() {
            shortcut(&mut paint, [845., 85., 96.], "Tab", Button::RightBumper);
            paint.word([945., 85., 174.], 16., Text::Tab, MUTED);
        }
        if self.options {
            for (i, &item) in OPTIONS.iter().enumerate() {
                let y = OPTION_TOP + (i as f32 + 0.5) * OPTION_STEP;
                let active = self.row == i;
                if active {
                    paint.canvas.fill([151., y - 21., 978., 42.], 0x254653, 1.)
                }
                paint.word([176., y, 399.], 21., item, if active { GOLD } else { TEXT });
                if active && item != Text::Exit {
                    paint.literal([598., y, 28.], 22., "<", GOLD);
                    paint.literal([1086., y, 28.], 22., ">", GOLD);
                }
                let field = [643., y, 430.];
                let caption = match item {
                    Text::Language if p.language == "system" => Some(Text::System),
                    Text::Display => Some(if p.borderless {
                        Text::Borderless
                    } else {
                        Text::Window
                    }),
                    Text::Inactive => Some(match p.background {
                        Background::Pause => Text::Stop,
                        Background::Continue => Text::Continue,
                        Background::Reduce => Text::Reduce,
                    }),
                    Text::Controller if p.controller == Controller::Auto => Some(Text::Auto),
                    Text::Mode => Some(if p.toggle { Text::Toggle } else { Text::Hold }),
                    Text::FrameCap if p.frame_cap.is_none() => Some(Text::ByGame),
                    Text::Exit if self.status == Text::Confirm => Some(Text::Confirm),
                    _ => None,
                };
                if let Some(caption) = caption {
                    paint.word(field, 20., caption, MINT);
                } else {
                    match item {
                        Text::Language => {
                            paint.line(field, 20., NAMES.get(language), language.tag(), MINT)
                        }
                        Text::Controller => paint.literal(
                            field,
                            20.,
                            match p.controller {
                                Controller::Xbox => "Xbox / XInput",
                                Controller::DualSense => "DualSense",
                                _ => "DualSense / Steam Input",
                            },
                            MINT,
                        ),
                        Text::FrameCap => {
                            if let Some(fps) = p.frame_cap {
                                paint.literal(field, 20., &format!("{fps} FPS"), MINT)
                            }
                        }
                        Text::Size => paint.literal(field, 20., &format!("{}%", p.text_size), MINT),
                        Text::Sensitivity => {
                            paint.literal(field, 20., &format!("{}%", p.sensitivity), MINT)
                        }
                        _ => {}
                    }
                }
            }
        } else {
            if self.row == 0 {
                paint.canvas.fill([151., 124., 978., 42.], 0x254653, 1.)
            }
            paint.word(
                [176., 145., 384.],
                19.,
                Text::Volume,
                if self.row == 0 { GOLD } else { TEXT },
            );
            paint.canvas.fill([583., 142., 304., 7.], 0x385764, 1.);
            if self.profile.volume != 0 {
                paint.canvas.fill(
                    [583., 142., 3.04 * f32::from(self.profile.volume), 7.],
                    MINT,
                    1.,
                )
            }
            let value = [918., 145., 195.];
            if self.profile.volume == 0 {
                paint.word(value, 17., Text::Muted, TEXT);
            } else if self.sound.unavailable() {
                paint.word(value, 17., Text::Offline, TEXT);
            } else {
                paint.literal(value, 18., &format!("{}%", self.profile.volume), TEXT);
            }
            paint.line(
                [176., 187., 257.],
                16.,
                &action_count(language, self.actions.len()),
                &action_count(Language::English, self.actions.len()),
                MUTED,
            );
            paint.literal(
                [448., 187., 101.],
                16.,
                &format!("{} / {}", self.row, self.actions.len()),
                MUTED,
            );
            paint.word([583., 187., 242.], 16., Text::Keyboard, MUTED);
            paint.literal(
                [857., 187., 252.],
                16.,
                if device == Family::Xbox {
                    "Xbox"
                } else {
                    "DualSense"
                },
                MUTED,
            );
            let start = self.start_row();
            for (i, &(code, name, slot)) in self.actions.iter().enumerate().skip(start).take(7) {
                let y = FIRST + (i - start) as f32 * STEP;
                let selected = i + 1 == self.row;
                if selected {
                    paint
                        .canvas
                        .fill([151., y, 978., HEIGHT - 2.], 0x254653, 1.);
                    paint.canvas.fill([151., y, 4., HEIGHT - 2.], GOLD, 1.);
                }
                let y = y + 21.;
                paint.word(
                    [176., y, 390.],
                    20.,
                    name,
                    if selected { GOLD } else { TEXT },
                );
                let capturing = |kind| selected && self.capture == Some(kind);
                paint.literal(
                    [583., y, 234.],
                    19.,
                    if capturing(Capture::Key) {
                        "..."
                    } else {
                        self.profile.label(code)
                    },
                    MINT,
                );
                let rect = [857., y, 252.];
                if capturing(Capture::Pad) {
                    paint.literal(rect, 19., "...", MINT);
                } else if let Some((key, layer)) = slot.binding(p) {
                    paint.button(rect, 19., device, key, layer);
                } else {
                    paint.word(rect, 18., Text::Stick, MINT)
                }
            }
        }
        paint.canvas.fill([165., 544., 950., 1.], 0x344957, 1.);
        let commands = [
            ("Enter", Button::South, Text::Change),
            ("Del", Button::West, Text::Reset),
            ("S", Button::North, Text::Save),
            ("Esc", self.close_button(), Text::Close),
        ];
        for (i, (key, b, text)) in commands.iter().enumerate() {
            if self.capture.is_some() && *key != "Esc" {
                continue;
            }
            let x = 166. + i as f32 * 242.;
            shortcut(&mut paint, [x, 578., 74.], key, *b);
            paint.word([x + 79., 578., 155.], 16., *text, TEXT);
        }
        let offered =
            self.reader.available() && self.capture.is_none() && self.status != Text::Confirm;
        if offered {
            paint.canvas.fill([874., 613., 244., 46.], 0x193440, 1.);
            shortcut(&mut paint, [890., 636., 56.], "F1", Button::RightStick);
            paint.label([950., 636., 154.], 16., M::FieldNotes, TEXT);
        }
        paint.word(
            [168., 636., if offered { 686. } else { 942. }],
            18.,
            self.message(),
            GOLD,
        );
    }

    fn reading(&self, paint: &mut Painter<'_>) {
        let Some((book, i)) = self
            .reader
            .view(paint.language, paint.canvas.density(), paint.scale)
        else {
            paint.literal([185., 360., 900.], 24., "Esc", TEXT);
            return;
        };
        let page = &book.pages[i];
        let total = book.pages.len();
        paint.language = book.language;
        paint.canvas.fill([148., 89., 984., 542.], 0x0a1822, 0.978);
        paint.canvas.fill([148., 89., 984., 4.], GOLD, 1.);
        paint.canvas.fill([148., 93., 984., 81.], 0x112532, 1.);
        paint.label([202., 132., 666.], 25., book.title, TEXT);
        paint.label(
            [888., 132., 194.],
            19.,
            M::PagePosition {
                page: (i + 1) as u64,
                total: &total.to_string(),
            },
            GOLD,
        );
        paint.canvas.fill([204., 200., 4., 26.], MINT, 1.);
        paint.label([224., 213., 826.], 20., page.speaker, MINT);

        for (row, s) in page.lines.iter().enumerate() {
            if s.is_empty() {
                continue;
            }
            let middle = 248. + (row as f32 + 0.5) * book.step;
            if book.pixels > 0
                && let Some(mask) = self.panel.fonts.get(book.language, s, book.pixels)
            {
                paint.mask([204., middle], &mask, book.scale, TEXT);
            } else {
                paint
                    .canvas
                    .fallback([204., middle, super::reader::WIDTH], s, TEXT);
            }
        }

        paint.canvas.fill([204., 535., 872., 2.], 0x344957, 1.);
        paint.canvas.fill(
            [204., 535., 872. * (i + 1) as f32 / total as f32, 2.],
            GOLD,
            1.,
        );
        for (x, key, pad, label, enabled) in [
            (190., "PgUp", Button::Left, M::Earlier, i > 0),
            (508., "PgDn", Button::Right, M::Later, i + 1 < total),
            (826., "Esc", Button::East, M::BackToMenu, true),
        ] {
            if !enabled {
                continue;
            }
            paint.canvas.fill([x, 560., 264., 46.], 0x193440, 1.);
            let rect = [x + 18., 583., 70.];
            if self.pad.last_pad {
                paint.button(rect, 16., self.family(), pad, false);
            } else {
                paint.literal(rect, 16., key, MINT);
            }
            paint.label([x + 98., 583., 152.], 17., label, TEXT);
        }
    }

    pub fn pointer(&mut self, event: &WindowEvent, size: [u32; 2]) -> bool {
        if !self.open {
            return false;
        }
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.panel.pointer = Some(logical(size, position.x, position.y));
                return false;
            }
            WindowEvent::CursorLeft { .. } => {
                self.panel.pointer = None;
                return false;
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } if state.is_pressed() => {
                if let Some(point) = self.panel.pointer {
                    self.click(point)
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Right,
                state,
                ..
            } if state.is_pressed() => self.command(Escape, Capture::Key),
            WindowEvent::MouseWheel { delta, .. } if self.capture.is_none() => {
                let direction = match delta {
                    MouseScrollDelta::LineDelta(_, v) => *v,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                if direction != 0. {
                    self.command(
                        if direction > 0. { ArrowUp } else { ArrowDown },
                        Capture::Key,
                    );
                }
            }
            _ => return false,
        }
        self.pad.last_pad = false;
        true
    }

    fn click(&mut self, [x, y]: [f32; 2]) {
        if !(151.0..1129.0).contains(&x) {
            return;
        }
        if self.reader.position.is_some() {
            if (560.0..606.).contains(&y) {
                for (left, key) in [(190., PageUp), (508., PageDown), (826., Escape)] {
                    if (left..left + 264.).contains(&x) {
                        self.reader.input(key);
                    }
                }
            }
        } else if self.reader.available()
            && self.capture.is_none()
            && self.status != Text::Confirm
            && (874.0..1118.).contains(&x)
            && (613.0..659.).contains(&y)
        {
            self.command(F1, Capture::Key);
        } else if (554.0..604.).contains(&y) {
            let i = ((x - 160.).max(0.) / 242.) as usize;
            if let Some(&key) = [Enter, Delete, KeyS, Escape].get(i)
                && (key == Escape || self.capture.is_none())
            {
                self.command(key, Capture::Key);
            }
        } else if self.capture.is_none() {
            if (58.0..115.).contains(&y) {
                if x >= 834. || (x >= 482.) != self.options {
                    self.command(Tab, Capture::Key);
                }
            } else if self.options
                && (OPTION_TOP..OPTION_TOP + OPTIONS.len() as f32 * OPTION_STEP).contains(&y)
            {
                self.row = ((y - OPTION_TOP) / OPTION_STEP) as usize;
                self.command(
                    if OPTIONS[self.row] == Text::Exit {
                        Enter
                    } else if x < 640. {
                        ArrowLeft
                    } else {
                        ArrowRight
                    },
                    Capture::Key,
                );
            } else if !self.options && (124.0..166.).contains(&y) {
                self.row = 0;
                if (568.0..=902.).contains(&x) {
                    self.profile.volume = (((x - 583.) / 30.4).round().clamp(0., 10.) as u8) * 10;
                    self.status = Text::Edited;
                }
            } else if !self.options && (FIRST..FIRST + 7. * STEP).contains(&y) {
                let i = self.start_row() + ((y - FIRST) / STEP) as usize;
                if i < self.actions.len() {
                    self.row = i + 1;
                    if x >= 564. {
                        self.command(
                            Enter,
                            if x >= 840. {
                                Capture::Pad
                            } else {
                                Capture::Key
                            },
                        )
                    }
                }
            }
        }
    }
}

#[test]
fn the_button_offered_to_close_a_pad_exchange_never_becomes_a_binding() {
    use super::Slot;
    use std::time::Instant;
    use taktvale_windows::player::pad::State;
    for family in [Family::Xbox, Family::DualSense] {
        let mut menu = Menu::silent(&[
            (KeyE, Text::Use, Slot::South),
            (KeyQ, Text::Eat, Slot::East),
        ]);
        let mut press = |mask| {
            for bits in [0, mask, 0] {
                menu.process(
                    Some(family),
                    State::xinput(bits, [0; 2], [0; 4]),
                    Instant::now(),
                    false,
                );
            }
        };
        for mask in [16, 2, 0x1000] {
            press(mask);
        }
        assert!(menu.capture == Some(Capture::Pad));
        assert_eq!(menu.close_button(), Button::Menu);
        assert_eq!(
            menu.close_button().label(family),
            if family == Family::Xbox {
                "Menu"
            } else {
                "Options"
            }
        );
        menu.process(
            Some(family),
            State::xinput(16, [0; 2], [0; 4]),
            Instant::now(),
            false,
        );
        assert!(!menu.visible());
        assert_eq!(menu.profile, super::Profile::default());
    }
}

#[test]
fn clicks_select_the_drawn_controls_and_keep_out_of_gameplay() {
    let mut menu = Menu::silent(&[(KeyE, Text::Use, super::Slot::South)]);
    assert_eq!(menu.input(F4, true), None);
    menu.click([172., 145.]);
    assert_eq!(menu.profile.volume, 50);
    menu.click([887., 145.]);
    assert_eq!(menu.profile.volume, 100);
    menu.click([600., 230.]);
    assert_eq!(menu.input(KeyI, true), None);
    menu.click([550., 89.]);
    assert!(menu.options);
    menu.click([1030., 201.]);
    assert!(menu.profile.preferences.borderless);
    menu.click([1030., 465.]);
    assert_eq!(menu.profile.preferences.frame_cap, Some(30));
    menu.click([1130., 509.]);
    assert!(!menu.exiting());
    menu.click([920., 578.]);
    assert!(!menu.visible());
    assert_eq!(menu.input(KeyI, true), Some(KeyE));
}

#[test]
fn pointer_reads_only_the_visible_page_controls() {
    use crate::game_text::Message as M;
    let mut menu = Menu::silent(&[]).with_dialogue(M::Tale, &[(M::VoiceTwo, M::Answer)]);
    menu.input(F4, true);
    menu.click([950., 630.]);
    assert!(menu.reader.position.is_some());
    let first = menu.overlay([1280, 720]);
    menu.click([610., 580.]);
    assert_ne!(first, menu.overlay([1280, 720]));
    menu.click([230., 580.]);
    assert_eq!(first, menu.overlay([1280, 720]));
    menu.click([900., 580.]);
    assert!(menu.reader.position.is_none() && menu.visible());
    assert_eq!(menu.profile, super::Profile::default());
}
