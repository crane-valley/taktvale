use super::*;
use std::time::{Duration, Instant};
use taktvale_windows::player::pad::{Family, State};

const SAMPLE: Bindings = &[
    (KeyW, Text::Forward, Slot::MoveUp),
    (KeyE, Text::Use, Slot::South),
    (KeyQ, Text::Eat, Slot::West),
    (KeyR, Text::Replay, Slot::LayerSouth),
];

#[test]
fn menu_captures_releases_and_preserves_an_escape_route() {
    let mut m = Menu::silent(SAMPLE);
    for key in [F4, ArrowDown, Enter, F3, KeyE] {
        assert_eq!(m.input(key, true), None);
        assert_eq!(m.input(key, false), None);
    }
    assert_eq!(m.input(Escape, true), None);
    assert_eq!(m.input(Escape, true), Some(Escape));
    assert_eq!(m.input(KeyE, true), Some(KeyW));
    assert_eq!(m.input(KeyW, false), Some(KeyE));
    for key in [F4, Delete, F4] {
        m.input(key, true);
    }
    assert_eq!(m.input(KeyE, true), Some(KeyE));
}

#[test]
fn waiting_for_input_never_delays_a_frame_or_a_session_reply() {
    use winit::event_loop::ControlFlow::{Poll, Wait, WaitUntil};
    let a = Instant::now();
    let b = a + Duration::from_millis(15);
    assert_eq!(Menu::wake_by(WaitUntil(a), b), WaitUntil(a));
    assert_eq!(Menu::wake_by(WaitUntil(b), a), WaitUntil(a));
    assert_eq!(Menu::wake_by(Wait, a), WaitUntil(a));
    assert_eq!(Menu::wake_by(Poll, a), Poll);
}

#[test]
fn every_choice_wraps_and_an_exit_requires_confirmation() {
    let mut m = Menu::silent(SAMPLE);
    for key in [F4, Tab] {
        m.input(key, true);
    }
    let original = m.profile.clone();
    for &item in &OPTIONS {
        assert_eq!(OPTIONS[m.row], item);
        m.input(ArrowRight, true);
        if item != Text::Exit {
            assert_ne!(m.profile, original)
        }
        assert!(m.profile.preferences.valid());
        m.input(ArrowLeft, true);
        assert_eq!(m.profile, original);
        m.input(ArrowDown, true);
    }
    m.input(ArrowUp, true);
    m.input(Enter, true);
    assert!(!m.exiting());
    m.blur();
    m.input(Enter, true);
    assert!(!m.exiting());
    m.input(Enter, true);
    assert!(m.exiting());
}

#[test]
fn keyboard_and_pad_holds_cannot_release_each_other_or_leak_through_focus() {
    let mut m = Menu::silent(SAMPLE);
    let mut now = Instant::now();
    let mut sample = |m: &mut Menu, mask, lt| {
        now += Duration::from_millis(9);
        m.process(
            Some(Family::Xbox),
            State::xinput(mask, [lt, 0], [0; 4]),
            now,
            false,
        )
        .keys
    };
    assert!(sample(&mut m, 0, 0).is_empty());
    assert_eq!(m.input(KeyE, true), Some(KeyE));
    assert!(sample(&mut m, 0x1000, 0).is_empty());
    assert_eq!(m.input(KeyE, false), None);
    assert_eq!(sample(&mut m, 0, 0), [(KeyE, false)]);
    assert_eq!(sample(&mut m, 0x1000, 255), [(KeyR, true)]);
    assert!(sample(&mut m, 0x1000, 0).is_empty());
    assert_eq!(sample(&mut m, 0, 0), [(KeyR, false)]);
    assert_eq!(sample(&mut m, 0x1000, 0), [(KeyE, true)]);
    m.blur();
    assert!(sample(&mut m, 0x1000, 0).is_empty());
    assert!(sample(&mut m, 0, 0).is_empty());
    assert_eq!(sample(&mut m, 0x1000, 0), [(KeyE, true)]);
    assert_eq!(
        m.process(None, State::default(), now, false).keys,
        [(KeyE, false)]
    );
}

#[test]
fn the_press_that_wins_the_seat_acts_and_a_copy_continues_it() {
    use Family::{DualSense, Xbox};
    let mut m = Menu::silent(SAMPLE);
    let mut now = Instant::now();
    let mut sample = |m: &mut Menu, family, mask, x| {
        now += Duration::from_millis(8);
        let state = State::xinput(mask, [0; 2], [x, 0, 0, 0]);
        m.process(Some(family), state, now, false).keys
    };
    assert_eq!(sample(&mut m, Xbox, 0x1000, 0), [(KeyE, true)]);
    assert_eq!(sample(&mut m, Xbox, 0, 0), [(KeyE, false)]);
    assert_eq!(sample(&mut m, DualSense, 0x1000, 0), [(KeyE, true)]);
    assert!(sample(&mut m, Xbox, 0x1000, 0).is_empty());
    assert!(m.pad.last_pad);
    assert_eq!(sample(&mut m, Xbox, 0, 0), [(KeyE, false)]);
    assert_eq!(sample(&mut m, DualSense, 0, i16::MAX), [(KeyD, true)]);
    assert!(sample(&mut m, DualSense, 0, i16::MAX).is_empty());
    assert_eq!(sample(&mut m, Xbox, 0, 0), [(KeyD, false)]);
    assert!(!m.pad.last_pad);
}

#[test]
fn pad_can_edit_save_reset_and_quit_without_a_keyboard() {
    let mut m = Menu::silent(SAMPLE);
    let mut now = Instant::now();
    let mut press = |m: &mut Menu, mask| {
        for bits in [0, mask, 0] {
            now += Duration::from_millis(10);
            let frame = State::xinput(bits, [0; 2], [0; 4]);
            assert!(
                m.process(Some(Family::DualSense), frame, now, false)
                    .keys
                    .is_empty()
            );
        }
    };
    press(&mut m, 16);
    assert!(m.visible());
    for b in [2, 2, 0x1000, 0x4000] {
        press(&mut m, b)
    }
    assert_eq!(m.legend().key("E"), "Square");
    assert_eq!(m.legend().key("Q"), "Cross");
    assert_eq!(m.legend().key("1-4"), "L2+PAD");
    assert_eq!(m.legend().key("."), "L2+R2");
    assert!(m.profile.preferences.valid());
    press(&mut m, 0x8000);
    assert_eq!(m.status, Text::Failed);
    press(&mut m, 0x4000);
    assert_eq!(m.profile, Profile::default());
    press(&mut m, 0x200);
    assert!(m.options);
    press(&mut m, 1);
    press(&mut m, 0x1000);
    assert!(!m.exiting());
    press(&mut m, 0x1000);
    assert!(m.exiting());
}

#[test]
fn overlay_responds_to_settings_and_retains_one_size() {
    use std::rc::Rc;
    let mut menu = Menu::silent(SAMPLE);
    menu.toggle();
    let first = menu.overlay([1280, 720]);
    let same = menu.overlay([1280, 720]);
    assert!(Rc::ptr_eq(&first, &same));
    assert!(first.len().is_multiple_of(3 * 40));
    let wide = menu.overlay([1920, 1080]);
    assert_ne!(&first, &wide);
    menu.input(Tab, true);
    let options = menu.overlay([1920, 1080]);
    assert_ne!(&wide, &options);
    menu.input(ArrowLeft, true);
    assert_ne!(options, menu.overlay([1920, 1080]));
}

#[test]
fn game_catalogs_follow_the_persisted_language_order() {
    assert_eq!(
        crate::game_text::Message::LANGUAGES,
        Language::ALL.map(Language::tag)
    );
}

#[test]
fn selecting_a_language_immediately_resolves_an_existing_notice() {
    use crate::game_text::Message as M;
    let mut menu = Menu::silent(SAMPLE);
    let message = M::prompt("RB", &M::Settings);
    menu.hud_language(Language::Japanese);
    assert_eq!(message.render(menu.language().tag()), "RB  設定");
    menu.hud_language(Language::English);
    assert_eq!(message.render(menu.language().tag()), "RB  Settings");
    assert!(!menu.visible());
}

// Select every option through the public input path used by the window.
impl Menu {
    pub(crate) fn test_text_size(&mut self, value: u8) {
        assert!(!self.live);
        self.profile.preferences.text_size = value;
    }

    pub(crate) fn check_hud_fonts(tables: &[&str]) {
        use taktvale_windows::player::text;
        for table in [include_str!("common.tsv")]
            .into_iter()
            .chain(tables.iter().copied())
        {
            let has_context = table.lines().next().unwrap().ends_with("\tcontext");
            for row in table.lines().skip(1) {
                let mut cells = row.split('\t');
                let id = cells.next().unwrap();
                for language in Language::ALL {
                    let label = cells.next().unwrap();
                    assert!(
                        text::label(language, label, 24).is_some_and(|m| !m.runs.is_empty()),
                        "Missing glyph for {id} in {language:?}: {label}"
                    );
                }
                assert_eq!(cells.count(), usize::from(has_context));
            }
        }
    }

    pub(crate) fn hud_language(&mut self, language: Language) {
        assert!(!self.live && !self.visible());
        self.input(F4, true);
        if !self.options {
            self.input(Tab, true);
        }
        for _ in 0..=Language::ALL.len() {
            if self.profile.preferences.language == language.tag() {
                break;
            }
            self.input(ArrowRight, true);
        }
        self.input(F4, true);
        assert!(!self.visible());
        assert_eq!(self.profile.preferences.language, language.tag());
    }

    pub(crate) fn preview(&mut self, language: Language, options: bool) {
        assert!(!self.live);
        let mut selected = Menu::silent(self.actions);
        selected.reader = std::mem::take(&mut self.reader);
        selected.reader.close();
        for key in [F4, Tab] {
            selected.input(key, true);
        }
        for _ in 0..=language as usize {
            selected.input(ArrowRight, true);
        }
        // Borderless, reduced background redraw, controller, large text,
        // faster camera and toggle modifiers.
        for direction in [
            ArrowRight,
            ArrowLeft,
            if options { ArrowLeft } else { ArrowRight },
            ArrowLeft,
            ArrowRight,
            ArrowRight,
            ArrowRight,
        ] {
            selected.input(ArrowDown, true);
            selected.input(direction, true);
        }
        if options {
            for _ in 0..6 {
                selected.input(ArrowUp, true);
            }
        } else {
            selected.input(Tab, true);
        }
        let now = Instant::now();
        let family = Some(Family::Xbox);
        for mask in [0, 2, 0] {
            selected.process(family, State::xinput(mask, [0; 2], [0; 4]), now, false);
        }
        assert!(selected.visible());
        assert_eq!(selected.language(), language);
        assert_eq!(selected.profile.preferences.text_size, 130);
        assert_eq!(
            selected.family(),
            if options {
                Family::DualSense
            } else {
                Family::Xbox
            }
        );
        assert!(selected.pad.last_pad);
        // Leave at least half the 32 MiB upload slot for the scene and effects.
        let original = selected.status;
        for status in [original, Text::Failed, Text::BadFile, Text::Missing] {
            selected.status = status;
            let size = selected.overlay([3840, 2160]).len();
            assert!(
                size < 16 << 20,
                "{language:?} options={options} {status:?} bytes={size}"
            );
        }
        selected.status = original;
        *self = selected;
    }
}

#[test]
fn localized_options_survive_an_explicit_save_without_touching_real_settings() -> anyhow::Result<()>
{
    use std::fs;
    let dir = std::env::temp_dir().join(format!("player-locales-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let path = dir.join("settings.json");
    let mut menu = Menu::silent(SAMPLE);
    for language in Language::ALL {
        menu.preview(language, false);
        menu.preview(language, true);
        let mut restored = Menu::silent(SAMPLE);
        menu.file = Some(LocalFile::open(path.clone())?.0);
        menu.input(KeyS, true);
        assert_eq!(menu.status, Text::Saved);
        restored.profile = LocalFile::open(path.clone())?.1;
        assert_eq!(restored.profile, menu.profile);
        assert_eq!(restored.language(), language);
        assert!(restored.profile.preferences.borderless);
        assert_eq!(
            restored.activity(false, true, false, Some(60)),
            Activity {
                simulate: true,
                present: true,
                fps: Some(15)
            }
        );
        assert_eq!(restored.sensitivity(), 1.25);
        for (normal, capped) in [(None, 30), (Some(20), 20), (Some(60), 30)] {
            assert_eq!(
                restored.activity(true, true, false, normal).fps,
                Some(capped)
            );
        }
        assert!(restored.drag(false, true));
        assert!(restored.drag(true, false));
        assert!(!restored.drag(true, true));
    }
    fs::remove_file(path.with_extension("json.lock"))?;
    fs::remove_file(path)?;
    fs::remove_dir(dir)?;
    Ok(())
}

#[test]
fn shifted_shortcuts_hold_the_original_action_and_allow_mouse_prompts() {
    let mut m = Menu::silent(SAMPLE);
    let mut now = Instant::now();
    for (bits, rt, expected) in [
        (1, 0, Digit1),
        (8, 0, Digit2),
        (2, 0, Digit3),
        (4, 0, Digit4),
        (64, 0, ArrowLeft),
        (128, 0, ArrowRight),
        (0, 255, Period),
    ] {
        let mut sample = |m: &mut Menu, mask, trigger, lt| {
            now += Duration::from_millis(10);
            m.process(
                Some(Family::Xbox),
                State::xinput(mask, [lt, trigger], [0; 4]),
                now,
                false,
            )
            .keys
        };
        sample(&mut m, 0, 0, 0);
        assert_eq!(sample(&mut m, bits, rt, 255), [(expected, true)]);
        assert_eq!(m.legend().key("F4"), "MENU");
        assert_eq!(m.legend().key("1-4"), "LT+PAD");
        assert!(m.mouse());
        assert_eq!(m.legend().key("F4"), "F4");
        assert_eq!(m.legend().key("1-4"), "1-4");
        assert!(sample(&mut m, bits, rt, 255).is_empty());
        assert!(!m.pad.last_pad);
        assert!(sample(&mut m, bits, rt, 0).is_empty());
        assert_eq!(sample(&mut m, 0, 0, 0), [(expected, false)]);
    }
}

#[test]
fn toggled_modifier_is_latched_per_press_and_clears_with_focus() {
    let mut m = Menu::silent(SAMPLE);
    assert!(m.drag(false, true));
    assert!(!m.drag(true, false));
    m.profile.preferences.toggle = true;
    let sample = |m: &mut Menu, lt, bits| {
        m.process(
            Some(Family::Xbox),
            State::xinput(bits, [lt, 0], [0; 4]),
            Instant::now(),
            false,
        )
        .keys
    };
    sample(&mut m, 0, 0);
    sample(&mut m, 255, 0);
    sample(&mut m, 255, 0);
    sample(&mut m, 0, 0);
    assert_eq!(sample(&mut m, 0, 0x1000), [(KeyR, true)]);
    assert!(sample(&mut m, 255, 0x1000).is_empty());
    assert_eq!(sample(&mut m, 0, 0), [(KeyR, false)]);
    assert_eq!(sample(&mut m, 0, 0x1000), [(KeyE, true)]);
    sample(&mut m, 255, 0);
    m.blur();
    sample(&mut m, 0, 0);
    assert_eq!(sample(&mut m, 0, 0x1000), [(KeyE, true)]);
}

#[test]
#[ignore = "opens a temporary window on a disposable Windows desktop"]
fn window_round_trips_without_an_exclusive_mode() -> anyhow::Result<()> {
    use winit::{
        application::ApplicationHandler,
        dpi::PhysicalSize,
        event::WindowEvent,
        event_loop::{ActiveEventLoop, EventLoop},
        platform::windows::EventLoopBuilderExtWindows,
        window::WindowId,
    };

    #[derive(Default)]
    struct Check(bool);
    impl ApplicationHandler for Check {
        fn resumed(&mut self, events: &ActiveEventLoop) {
            let window = events
                .create_window(
                    Window::default_attributes()
                        .with_active(false)
                        .with_visible(false)
                        .with_inner_size(PhysicalSize::new(800, 450)),
                )
                .unwrap();
            let initial = window.inner_size();
            let monitor = window.current_monitor().unwrap();
            let mut menu = Menu::silent(SAMPLE);
            for key in [F4, Tab, ArrowDown, ArrowRight] {
                menu.input(key, true);
            }
            menu.display(&window);
            assert_eq!(window.is_visible(), Some(false));
            assert_eq!(window.fullscreen(), None);
            window.set_visible(true);
            menu.display(&window);
            assert_eq!(
                window.fullscreen(),
                Some(Fullscreen::Borderless(Some(monitor.clone())))
            );
            assert_eq!(window.inner_size(), monitor.size());
            window.set_visible(false);
            menu.input(ArrowLeft, true);
            menu.display(&window);
            assert_eq!(window.is_visible(), Some(false));
            assert!(window.fullscreen().is_some());
            window.set_visible(true);
            menu.display(&window);
            assert_eq!(window.fullscreen(), None);
            assert_eq!(window.inner_size(), initial);
            assert_eq!(window.is_visible(), Some(true));
            window.set_visible(false);
            self.0 = true;
            events.exit();
        }

        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }

    let mut check = Check::default();
    EventLoop::builder()
        .with_any_thread(true)
        .build()?
        .run_app(&mut check)?;
    assert!(check.0);
    Ok(())
}

#[test]
fn a_paused_window_keeps_polling_after_its_menu_resets_input() {
    use winit::event_loop::ControlFlow;
    let mut m = Menu::silent(SAMPLE);
    m.pad.reader = Some(Controllers::open());
    m.toggle();
    for _ in 0..2 {
        let ControlFlow::WaitUntil(first) = m.deadline(ControlFlow::Wait) else {
            panic!("no pad deadline")
        };
        assert!(first <= Instant::now());
        m.blur();
    }
}

fn notes() -> Menu {
    use crate::game_text::{Gender, Message as M};
    Menu::silent(SAMPLE).with_dialogue(
        M::Tale,
        &[
            (
                M::VoiceOne,
                M::Telling {
                    actor: Gender::Female,
                    count: 22,
                },
            ),
            (M::VoiceTwo, M::Answer),
        ],
    )
}

#[test]
fn turning_pages_preserves_bindings_and_blocks_gameplay() {
    let mut menu = notes();
    assert_eq!(menu.input(F1, true), Some(F1));
    menu.input(F1, false);
    for key in [F4, ArrowDown, F1] {
        assert_eq!(menu.input(key, true), None);
    }
    let profile = menu.profile.clone();
    assert!(menu.reader.position.is_some());
    let first = menu.overlay([1280, 720]);
    for key in [KeyS, Delete, Tab, ArrowLeft, PageUp, KeyW] {
        assert!(menu.input(key, true).is_none());
        assert!(menu.input(key, false).is_none());
    }
    assert_eq!(first, menu.overlay([1280, 720]));
    menu.input(PageDown, true);
    let next = menu.overlay([1280, 720]);
    assert_ne!(first, next);
    assert!(std::rc::Rc::ptr_eq(&next, &menu.overlay([1280, 720])));
    menu.input(End, true);
    let last = menu.overlay([1280, 720]);
    menu.input(Enter, true);
    assert_eq!(last, menu.overlay([1280, 720]));
    menu.input(Home, true);
    assert_eq!(first, menu.overlay([1280, 720]));
    menu.input(Escape, true);
    assert!(menu.reader.position.is_none() && menu.visible());
    assert_eq!(menu.profile, profile);
    assert_eq!(menu.row, 1);
    menu.input(Enter, true);
    assert!(menu.capture == Some(Capture::Key));
    menu.input(F1, true);
    assert!(menu.reader.position.is_none());
    menu.input(F4, true);
    assert!(!menu.visible());
}

#[test]
fn each_controller_opens_reads_and_returns_without_sending_actions() {
    for family in [Family::DualSense, Family::Xbox] {
        let mut menu = notes();
        let press = |menu: &mut Menu, mask| {
            for bits in [0, mask, 0] {
                let update = menu.process(
                    Some(family),
                    State::xinput(bits, [0; 2], [0; 4]),
                    Instant::now(),
                    false,
                );
                assert!(update.keys.is_empty());
            }
        };
        press(&mut menu, 0x10);
        press(&mut menu, 0x80);
        assert!(menu.reader.position.is_some() && menu.visible());
        let first = menu.overlay([1280, 720]);
        press(&mut menu, 8);
        assert_ne!(first, menu.overlay([1280, 720]));
        press(&mut menu, 4);
        assert_eq!(first, menu.overlay([1280, 720]));
        press(&mut menu, 0x2000);
        assert!(menu.reader.position.is_none() && menu.visible());
        press(&mut menu, 0x2000);
        assert!(!menu.visible());
        assert_eq!(menu.profile, Profile::default());
    }
}

impl Menu {
    // Check the actual paginated text and traverse the real page input.
    pub(crate) fn open_test_notes(
        &mut self,
        language: Language,
        size: [u32; 2],
        percent: u8,
    ) -> usize {
        self.hud_language(language);
        self.test_text_size(percent);
        self.input(F4, true);
        self.input(F1, true);
        let density = (size[0] as f32 / 1280.).min(size[1] as f32 / 720.);
        let (book, index) = self
            .reader
            .view(language, density, f32::from(percent) / 100.)
            .unwrap();
        assert_eq!(index, 0);
        assert_eq!(book.language, language, "Font fallback for {language:?}");
        assert!(book.pixels > 0 && book.pages.len() >= 3);
        for page in &book.pages {
            for title in [book.title, page.speaker] {
                let mask = self
                    .panel
                    .fonts
                    .get(language, &title.render(language.tag()), book.pixels)
                    .unwrap();
                assert!(!mask.runs.is_empty());
            }
            for line in page.lines.iter().filter(|s| !s.is_empty()) {
                let mask = self.panel.fonts.get(language, line, book.pixels).unwrap();
                assert!(!mask.runs.is_empty());
                assert!(f32::from(mask.width) * book.scale <= reader::WIDTH + 0.01);
                assert!(f32::from(mask.height) * book.scale <= book.step);
            }
        }
        book.pages.len()
    }

    pub(crate) fn close_test_notes(&mut self) {
        self.input(Escape, true);
        assert!(self.visible() && self.reader.position.is_none());
        self.input(F4, true);
        assert!(!self.visible());
    }
}

#[test]
#[ignore = "requires fonts for all ten languages"]
fn localized_dialogue_fonts() {
    let mut menu = notes();
    let mut peak = 0;
    for language in Language::ALL {
        for (size, percent) in [([1024, 576], 100), ([1280, 800], 115), ([3840, 2160], 130)] {
            let pages = menu.open_test_notes(language, size, percent);
            let mut previous = None;
            for i in 0..pages {
                let overlay = menu.overlay(size);
                peak = peak.max(overlay.len());
                assert!(
                    !overlay.is_empty() && overlay.len() < 16 << 20,
                    "{language:?} {size:?} {i}: {} bytes",
                    overlay.len()
                );
                assert_ne!(previous.as_ref(), Some(&overlay));
                previous = Some(overlay);
                menu.input(PageDown, true);
            }
            menu.close_test_notes();
        }
    }
    println!("Peak dialogue overlay bytes {peak}");
}
