//! Logical coordinates in the workspace are independent of the game camera.
mod inspect;
mod timeline;

use super::{
    editor::{Command as C, *},
    icons::{Icon, icon},
    ink::*,
    project::{Kind, Time},
};
use crate::{gpu::Mode, math::metres};

const BASE: u32 = 0x141719;
const SURFACE: u32 = 0x1b1f22;
const FIELD: u32 = 0x242a2e;
const LINE: u32 = 0x30363b;
const HOVER: u32 = 0x303a40;
const DIM: u32 = 0x808e97;
const MID: u32 = 0xacb7bf;
const LIGHT: u32 = 0xe3e9eb;
const MINT: u32 = 0x6de3c0;
const TEAL: u32 = 0x17443d;
const GOLD: u32 = 0xffbd70;
const RED: u32 = 0xff807d;
const BLUE: u32 = 0x78b4fb;
const PURPLE: u32 = 0xc1a0ff;
const TOP: f32 = 55.;
const BAR: f32 = 28.;
const SIDE: f32 = 344.;
pub const ROWS: usize = 8;
pub const REVIEW_ROWS: usize = 11;
pub type Entry = (Field, String);
#[derive(Clone, Copy)]
pub struct Size {
    pub w: f32,
    pub h: f32,
    pub scale: f32,
    pub scene: Rect,
    pub side: f32,
    pub line: f32,
}
impl Size {
    pub fn new([w, h]: [u32; 2], dpi: f32) -> Self {
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        let scale = dpi.clamp(1., 3.).min(w / 1330.).min(h / 855.).max(0.001);
        let (w, h) = (w / scale, h / scale);
        let side = w - SIDE;
        let width = side.min((h - TOP - 175.) * 16. / 9.);
        let height = width * 9. / 16.;
        let line = (h - 207.).max(TOP + height);
        let scene = Rect(
            (side - width) * 0.5,
            TOP + (line - TOP - height) * 0.5,
            width,
            height,
        );
        Self {
            w,
            h,
            scale,
            scene,
            side,
            line,
        }
    }
}
#[derive(Default)]
pub struct Layout {
    pub data: Vec<u8>,
    pub hits: Vec<(Rect, C)>,
}
impl Layout {
    pub fn hit(&self, point: Pt) -> Option<(Rect, C)> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.inside(point))
            .copied()
    }
}
struct Ui<'a> {
    g: Ink<'a>,
    size: Size,
    ed: &'a Editor,
    cursor: Pt,
    edit: Option<&'a Entry>,
    hits: Vec<(Rect, C)>,
}
fn title(text: &str) -> String {
    let mut b = text.as_bytes().to_vec();
    b.make_ascii_lowercase();
    if let Some(first) = b.first_mut() {
        first.make_ascii_uppercase();
    }
    String::from_utf8_lossy(&b).replace('-', " ")
}
impl Ui<'_> {
    fn area(&mut self, r: Rect, c: C) -> bool {
        self.hits.push((r, c));
        r.inside(self.cursor)
    }
    fn btn(&mut self, r: Rect, cmd: C, ic: Icon, enabled: bool) {
        let h = enabled && self.area(r, cmd);
        if h {
            self.g.round(r, 5., HOVER);
        }
        icon(
            &mut self.g,
            r.mid(),
            16.,
            if h {
                MINT
            } else if enabled {
                MID
            } else {
                0x535e67
            },
            ic,
        );
    }
    fn text_button(&mut self, r: Rect, cmd: C, ic: Icon, name: &str, colour: u32) {
        let h = self.area(r, cmd);
        self.g.round(r, 5., if h { HOVER } else { FIELD });
        let y = r.mid()[1];
        let start = r.0 + 0.5 * (r.2 - self.g.fonts.width(name, Bold, 13.) - 23.);
        icon(&mut self.g, [start + 7., y], 15., colour, ic);
        self.g.text([start + 23., y], name, Bold, 13., LIGHT);
    }
    fn heading(&mut self) {
        let Size { w, .. } = self.size;
        self.g.rect(Rect(0., 0., w, TOP), SURFACE);
        self.g.rect(Rect(0., TOP - 1., w, 1.), LINE);
        let logo = |x: f32, y: f32| [x + 17., y + 15.];
        for (a, b, c, col) in [
            ((0., 1.), (13., 6.), (10., 12.), 0x91f1cd),
            ((10., 12.), (13., 6.), (26., 1.), 0x47bdad),
            ((0., 1.), (10., 12.), (6., 14.), 0x3ca895),
            ((26., 1.), (22., 13.), (10., 12.), 0x76e2bc),
            ((10., 12.), (22., 13.), (14., 24.), 0x41bd9c),
            ((10., 12.), (14., 24.), (8., 19.), 0x98f6d2),
        ] {
            self.g
                .tri([logo(a.0, a.1), logo(b.0, b.1), logo(c.0, c.1)], col);
        }
        self.g.text([52., 27.], "Taktvale", Bold, 18., LIGHT);
        self.g.rect(Rect(146., 16., 1., 23.), LINE);
        self.g
            .text([164., 27.], self.ed.p().garden.name(), Bold, 14., LIGHT);
        let dirty = self.ed.p().id() != self.ed.saved;
        self.g
            .circle([287., 27.], 3.3, if dirty { GOLD } else { MINT });
        if let Some(review) = &self.ed.pending {
            let n = review.edits;
            let description = if n == 1 {
                "1 edit".into()
            } else {
                format!("{n} edits")
            };
            self.g.centre(
                [0.5 * w, 27.],
                &format!("Preview   /   inbox.json   /   {description}"),
                Bold,
                14.,
                GOLD,
            );
            self.text_button(
                Rect(w - 236., 11., 106., 32.),
                C::Reject,
                Icon::Undo,
                "Discard",
                MID,
            );
            self.text_button(
                Rect(w - 122., 11., 106., 32.),
                C::Accept,
                Icon::Check,
                "Accept",
                MINT,
            );
            return;
        }
        self.btn(
            Rect(304., 11., 32., 32.),
            C::Undo,
            Icon::Undo,
            !self.ed.undo.is_empty(),
        );
        self.btn(
            Rect(338., 11., 32., 32.),
            C::Redo,
            Icon::Redo,
            !self.ed.redo.is_empty(),
        );
        self.text_button(
            Rect(383., 11., 110., 32.),
            C::Import,
            Icon::Import,
            "Review edit",
            MINT,
        );

        let x = w * 0.5 - 8.;
        let r = Rect(x - 43., 10., 89., 34.);
        let high = self.area(r, C::Play);
        self.g.round(r, 6., if high { 0x92f4cd } else { MINT });
        icon(
            &mut self.g,
            [r.0 + 20., 27.],
            15.,
            0x102e27,
            if self.ed.playing {
                Icon::Pause
            } else {
                Icon::Play
            },
        );
        self.g.text(
            [r.0 + 36., 27.],
            if self.ed.playing { "Pause" } else { "Play" },
            Bold,
            14.,
            0x102e27,
        );
        self.btn(Rect(x - 121., 11., 31., 32.), C::Begin, Icon::Start, true);
        self.btn(Rect(x - 86., 11., 31., 32.), C::Back, Icon::Back, true);
        self.btn(
            Rect(x + 57., 11., 31., 32.),
            C::Forward,
            Icon::Forward,
            true,
        );
        self.btn(Rect(x + 92., 11., 31., 32.), C::End, Icon::End, true);
        let light = self.ed.p().light;
        let (ic, tint) = match light {
            Time::Day => (Icon::Sun, GOLD),
            Time::Dusk => (Icon::Half, GOLD),
            Time::Night => (Icon::Moon, BLUE),
        };
        self.text_button(
            Rect(w - 323., 11., 89., 32.),
            C::Light,
            ic,
            light.name(),
            tint,
        );
        self.text_button(
            Rect(w - 226., 11., 106., 32.),
            C::Capture,
            Icon::Photo,
            "Capture",
            MID,
        );
        self.text_button(
            Rect(w - 112., 11., 96., 32.),
            C::Save,
            Icon::Save,
            "Save",
            MINT,
        );
    }
    fn game(&mut self) {
        let Rect(x, y, w, h) = self.size.scene;
        self.g.rect(
            Rect(0., TOP, self.size.side, self.size.line - TOP),
            0x0e1012,
        );
        self.g.image(self.size.scene);
        self.area(self.size.scene, C::Move);
        let shot = self.ed.p().shot().unwrap();
        let label = title(&shot.name);
        let width = (self.g.fonts.width(&label, Bold, 13.) + 75.).clamp(105., 250.);
        let r = Rect(x + 15., y + 15., width, 31.);
        let active = self.area(r, C::NextShot);
        self.g.soft(r, 6., BASE, if active { 0.96 } else { 0.85 });
        icon(
            &mut self.g,
            [r.0 + 17., r.mid()[1]],
            15.,
            MINT,
            Icon::Camera,
        );
        self.g
            .fit([r.0 + 34., r.mid()[1]], &label, Bold, 13., LIGHT, r.2 - 62.);
        icon(
            &mut self.g,
            [r.0 + r.2 - 16., r.mid()[1]],
            11.,
            MID,
            Icon::Down,
        );

        let x1 = x + w - 236.;
        self.g.soft(Rect(x1, y + 15., 221., 31.), 6., BASE, 0.85);
        for (i, (mode, name)) in [
            (Mode::Colour, "Lit"),
            (Mode::Depth, "Depth"),
            (Mode::Contact, "Contact"),
        ]
        .into_iter()
        .enumerate()
        {
            let x = x1 + 3. + [0., 48., 110.][i];
            let r = Rect(x, y + 18., [46., 60., 71.][i], 25.);
            let high = self.area(r, C::Mode(mode));
            let selected = self.ed.mode == mode;
            if selected || high {
                self.g.round(r, 4., if selected { TEAL } else { HOVER });
            }
            self.g.centre(
                r.mid(),
                name,
                Bold,
                12.,
                if selected { MINT } else { LIGHT },
            );
        }
        let r = Rect(x1 + 187., y + 16., 31., 29.);
        let hovered = self.area(r, C::Marks);
        icon(
            &mut self.g,
            r.mid(),
            15.,
            if self.ed.marks || hovered { MINT } else { MID },
            Icon::Focus,
        );
        let shot = self.ed.p().shot().unwrap();
        let data = format!("{:.1} deg    16:9", shot.fov_y);
        self.g
            .soft(Rect(x + 15., y + h - 41., 133., 26.), 5., BASE, 0.79);
        self.g
            .text([x + 27., y + h - 28.], &data, Mono, 11.8, LIGHT);
        if self.ed.marks || matches!(self.ed.selected, Selection::Bird(_) | Selection::Prop(_)) {
            let Ok(lens) = self.ed.view() else { return };
            let p = self.ed.p();
            let objects = p
                .beacons
                .iter()
                .enumerate()
                .map(|(i, v)| (Selection::Bird(i), v.at, GOLD))
                .chain(
                    p.props
                        .iter()
                        .enumerate()
                        .map(|(i, v)| (Selection::Prop(i), v.at, v.kind.colour())),
                );
            for (selection, point, c) in objects {
                let Some((a, b)) = lens.project(metres(point, [0; 3])) else {
                    continue;
                };
                let selected = self.ed.selected == selection;
                if !selected && !self.ed.marks {
                    continue;
                }
                let centre = [x + w * a, y + h * b];
                if a * w < 18. || a * w > w - 18. || b * h < 65. || b * h > h - 50. {
                    continue;
                }
                let r = Rect(centre[0] - 13., centre[1] - 13., 26., 26.);
                let high = self.area(r, C::Select(selection));
                self.g.soft(r, 13., BASE, 0.86);
                icon(
                    &mut self.g,
                    centre,
                    15.,
                    if high { LIGHT } else { c },
                    Icon::Diamond,
                );
                if selected {
                    icon(&mut self.g, centre, 38., MINT, Icon::Focus);
                }
            }
        }
    }
}
pub fn draw(fonts: &Fonts, size: Size, ed: &Editor, cursor: Pt, edit: Option<&Entry>) -> Layout {
    let mut ui = Ui {
        g: Ink::new(fonts, size.w, size.h),
        size,
        ed,
        cursor,
        edit,
        hits: vec![],
    };
    ui.g.rect(Rect(0., 0., size.w, size.h), BASE);
    ui.heading();
    ui.game();
    if ed.pending.is_some() {
        ui.review();
    } else {
        ui.panel();
    }
    ui.timeline();
    ui.footer();
    Layout {
        data: ui.g.data,
        hits: ui.hits,
    }
}
