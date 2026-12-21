use crate::{gpu::Mode, math::*, play::Play, world::Stage};
use taktvale_action::room3::Room;

const INK: u32 = 0x08171e;
const TEXT: u32 = 0xfff5df;
const AMBER: u32 = 0xf3c379;
const MINT: u32 = 0x93ffde;
const PALE: u32 = 0xceebe4;

// Each pair is a point on an 8 by 12 drawing grid. A space lifts the pen.
fn outline(c: char) -> &'static str {
    match c {
        'A' => "0c408c 1878",
        'B' => "0c00608184755606 5677898a6c0c",
        'C' => "8260201103091b2c6c8a",
        'D' => "0c00507183895c0c",
        'E' => "80000c8c 0666",
        'F' => "80000c 0666",
        'G' => "8260201103080a2c6c8a8757",
        'H' => "000c 808c 0686",
        'I' => "2060 404c 2c6c",
        'J' => "2080 60694c2c0a",
        'K' => "000c 0880 358c",
        'L' => "000c8c",
        'M' => "0c0048808c",
        'N' => "0c008c80",
        'O' => "20607183897b6c2c1b09031120",
        'P' => "0c00608284765606",
        'Q' => "20607183897b6c2c1b09031120 588c",
        'R' => "0c00608184755606 468c",
        'S' => "816020020415365677898a6c2c0b",
        'T' => "0080 404c",
        'U' => "00091b2c6c7b8980",
        'V' => "004c80",
        'W' => "001c467c80",
        'X' => "008c 0c80",
        'Y' => "004680 464c",
        'Z' => "00800c8c",
        '0' => "30507183897b5c3c1b09031130",
        '1' => "12404c 1c7c",
        '2' => "02112060718385760c8c",
        '3' => "0120608183756636 6677898a6c2c0b",
        '4' => "6c600888",
        '5' => "800005355676888a6c2c0b",
        '6' => "816030110307091b3c5c7b898776551507",
        '7' => "00802c",
        '8' => "206081846626040220 2666878a6c2c0a0726",
        '9' => "0b2c5c7b8983715020110315265685",
        '/' => "0c80",
        '-' => "1676",
        '+' => "0686 424a",
        '.' => "4b4c",
        '>' => "12761a",
        _ => "",
    }
}
fn grid(byte: u8) -> f32 {
    f32::from(match byte {
        b'0'..=b'9' => byte - b'0',
        _ => 10 + byte - b'a',
    })
}

#[derive(Default)]
pub struct Hud(pub Vec<u8>);

impl Hud {
    fn tri(&mut self, pts: [[f32; 2]; 3], colour: u32, opacity: f32) {
        let V(r, g, b) = V::rgb(colour);
        for [x, y] in pts {
            for v in [x / 640. - 1., 1. - y / 360., r, g, b, opacity] {
                self.0.extend(v.to_ne_bytes())
            }
        }
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: u32, a: f32) {
        self.tri([[x, y], [x + w, y], [x, y + h]], c, a);
        self.tri([[x + w, y], [x + w, y + h], [x, y + h]], c, a);
    }

    pub fn panel(&mut self, x: f32, y: f32, w: f32, h: f32, accent: u32) {
        self.rect(x, y, w, h, INK, 0.91);
        self.rect(x, y, w, 1., accent, 0.65);
        self.rect(x, y + h - 1., w, 1., accent, 0.31);
        self.rect(x - 2., y + 0.5 * h - 5., 3., 10., accent, 1.);
    }
    pub fn diamond(&mut self, x: f32, y: f32, r: f32, c: u32) {
        self.tri([[x - r, y], [x, y - r * 1.32], [x + r, y]], c, 1.);
        self.tri([[x - r, y], [x, y + r * 1.32], [x + r, y]], c, 0.76);
    }
    pub fn stroke(&mut self, a: [f32; 2], b: [f32; 2], width: f32, c: u32) {
        let [x, y] = a;
        let [u, v] = b;
        let dx = u - x;
        let dy = v - y;
        let r = width * 0.5 / (dx * dx + dy * dy).sqrt().max(0.0001);
        let (sx, sy) = (dx * r, dy * r);
        let [x, y] = [x - sx * 0.59, y - sy * 0.59];
        let [u, v] = [u + sx * 0.59, v + sy * 0.59];
        let (l, m, n, p) = (
            [x - sy, y + sx],
            [x + sy, y - sx],
            [u + sy, v - sx],
            [u - sy, v + sx],
        );
        self.tri([l, m, n], c, 1.);
        self.tri([n, p, l], c, 1.);
    }
    pub fn text(&mut self, x: f32, y: f32, s: f32, message: &str, c: u32) {
        let u = s * 0.524;
        for (k, ch) in message.chars().enumerate() {
            let x = x + (k as f32 * 6. + 0.55) * s;
            for path in outline(ch).split_whitespace() {
                let mut last = None;
                for pair in path.as_bytes().as_chunks::<2>().0 {
                    let pos = [x + grid(pair[0]) * u, y + grid(pair[1]) * u];
                    if let Some(prev) = last {
                        self.stroke(prev, pos, s * 0.773, c);
                    }
                    last = Some(pos);
                }
            }
        }
    }
    pub fn veil(&mut self, rect: [f32; 4], left: f32, right: f32) {
        let [x, y, w, h] = rect;
        let V(r, g, b) = V::rgb(INK);
        let feather = (h * 0.19).min(12.);
        let stops = [
            (y - feather, 0.),
            (y, 1.),
            (y + h, 1.),
            (y + h + feather, 0.),
        ];
        for edge in stops.windows(2) {
            let [(a, oa), (z, oz)] = [edge[0], edge[1]];
            for (u, v, o) in [
                (x, a, left * oa),
                (x + w, a, right * oa),
                (x, z, left * oz),
                (x + w, a, right * oa),
                (x + w, z, right * oz),
                (x, z, left * oz),
            ] {
                for value in [u / 640. - 1., 1. - v / 360., r, g, b, o] {
                    self.0.extend(value.to_ne_bytes());
                }
            }
        }
    }
    pub fn sigil(&mut self, x: f32, y: f32, r: f32, accent: u32) {
        self.diamond(x, y, r + 1.27, INK);
        self.diamond(x, y, r, accent);
        self.diamond(x, y, r - 1.64, INK);
        self.diamond(x, y, r * 0.39, accent);
    }
    pub fn prompt(&mut self, right: f32, y: f32, items: &[(&str, &str)]) {
        let mut x = right;
        for (key, word) in items.iter().rev() {
            let title = word.len() as f32 * 10.45;
            let cap = key.len() as f32 * 9.48 + 14.;
            x -= title + cap + 10.;
            self.rect(x, y, cap, 22., 0xfff7dc, 0.92);
            self.text(x + 7., y + 6., 1.58, key, INK);
            self.text(x + cap + 10., y + 5., 1.74, word, TEXT);
            x -= 20.;
        }
    }
}

pub struct Caption {
    pub view: View,
    pub mode: Mode,
    pub paused: bool,
    pub route: bool,
    pub help: bool,
    pub recording: Option<bool>,
}

pub fn draw(stage: &Stage, room: &Room, play: &Play, lens: Lens, style: Caption) -> Hud {
    let mut ui = Hud::default();
    let title = if stage.original {
        "LANTERN TOR"
    } else if stage.geometry.pond.is_some() {
        "LOTUS CROSSING"
    } else {
        "CUSTOM ROOM"
    };
    let state = play.state();
    ui.veil([0., 26., 275., 78.], 0.94, 0.83);
    ui.veil([275., 26., 105., 78.], 0.83, 0.);
    ui.sigil(60., 65., 19., AMBER);
    ui.diamond(60., 65., 6.5, MINT);
    ui.text(96., 42., 2.53, title, TEXT);
    ui.text(
        96.,
        75.,
        1.84,
        &format!(
            "LIGHTS  {} / {}",
            state.lit.count_ones(),
            room.scene().beacons.len()
        ),
        MINT,
    );
    let view = match style.view {
        View::Fixed => "FIXED",
        View::Orbit => "ORBIT",
        View::Free => "FREE",
    };
    let mode = match style.mode {
        Mode::Colour => view,
        Mode::Contact => "CONTACTS",
        Mode::Depth => "DEPTH",
    };
    ui.veil([918., 26., 86., 44.], 0., 0.76);
    ui.veil([1004., 26., 276., 44.], 0.76, 0.94);
    ui.text(1022., 41., 2., mode, PALE);
    ui.text(1131., 41., 2., &format!("T {}", play.start.tick), TEXT);
    if style.mode == Mode::Contact {
        if let Some(e) = play.events() {
            for (i, c) in e.contacts.iter().enumerate() {
                let y = 90. + i as f32 * 53.;
                let label = format!("BOX {}  {:?}", c.solid, c.axis);
                ui.panel(1004., y, 248., 46., AMBER);
                ui.text(1018., y + 7., 2., &label, AMBER);
                ui.text(
                    1018.,
                    y + 26.,
                    2.,
                    &format!("{} > {}", c.requested, c.moved),
                    TEXT,
                );
                if let Some((x, y)) =
                    lens.project(metres(c.at, stage.origin) + Y * (2.3 + i as f32 * 0.56))
                {
                    ui.diamond(x * 1280., y * 720., 6., AMBER);
                }
            }
        }
    } else if room.complete(state) {
        ui.panel(459., 72., 362., 57., MINT);
        ui.text(482., 90., 3., "ALL LIGHTS KINDLED", TEXT);
    }
    if let Some(full) = style.recording {
        ui.panel(28., 642., 575., 47., AMBER);
        ui.text(
            45.,
            659.,
            2.,
            if full {
                "TAPE FULL    ESC SAVE AND EXIT     R RESET"
            } else if style.paused {
                "REC PAUSED   TAB START   N STEP   ESC SAVE"
            } else {
                "RECORDING   TAB PAUSE   R RESET   ESC SAVE"
            },
            TEXT,
        );
    } else if style.route {
        ui.panel(28., 642., 323., 47., AMBER);
        ui.text(
            45.,
            655.,
            2.,
            if style.paused {
                "REPLAY / PAUSED"
            } else {
                "ROUTE REPLAY"
            },
            TEXT,
        );
        ui.rect(45., 678., 275., 3., PALE, 0.4);
        ui.rect(
            45.,
            678.,
            275. * (state.tick as f32 / room.inputs().len() as f32).min(1.),
            3.,
            AMBER,
            1.,
        );
    } else if style.help {
        ui.panel(28., 591., 490., 99., MINT);
        for (i, line) in [
            "WASD MOVE     SPACE JUMP     R RESET",
            "C CAMERA      Q E TURN       P REPLAY",
            "F1 COLOUR     F2 DEPTH       F3 CONTACT",
            "TAB PAUSE     N STEP         H HUD",
        ]
        .iter()
        .enumerate()
        {
            ui.text(
                44.,
                604. + i as f32 * 21.,
                2.,
                line,
                if i == 0 { TEXT } else { PALE },
            );
        }
    } else {
        ui.panel(28., 647., 516., 42., MINT);
        ui.text(
            45.,
            661.,
            2.,
            if style.paused {
                "PAUSED   TAB RESUME     N STEP   ESC EXIT"
            } else if style.view == View::Free {
                "WASD FLY   Q E LIFT   DRAG LOOK   C CAMERA"
            } else {
                "WASD MOVE   SPACE JUMP   C VIEW   H HELP"
            },
            TEXT,
        );
    }
    ui
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn letters_and_numbers_are_complete() {
        for c in ('A'..='Z').chain('0'..='9') {
            assert!(!outline(c).is_empty());
            for stroke in outline(c).split_whitespace() {
                assert!(stroke.len().is_multiple_of(2));
                for pair in stroke.as_bytes().as_chunks::<2>().0 {
                    assert!(grid(pair[0]) <= 8. && grid(pair[1]) <= 12.);
                }
            }
        }
    }
}
