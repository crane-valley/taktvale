use crate::{gpu::Mode, math::*, play::Play, world::Stage};
use taktvale_action::room3::Room;

const INK: u32 = 0x102330;
const TEXT: u32 = 0xfff5df;
const AMBER: u32 = 0xffc35c;
const MINT: u32 = 0x93ffde;
const PALE: u32 = 0xceebe4;

fn glyph(c: char) -> [u8; 7] {
    match c {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [15, 16, 16, 16, 16, 16, 15],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [15, 16, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 2, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 21, 21, 19, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 21, 10],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 16, 30, 1, 1, 30],
        '6' => [14, 16, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 2, 4, 4, 4],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 1, 14],
        '/' => [1, 1, 2, 4, 8, 16, 16],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '+' => [0, 4, 4, 31, 4, 4, 0],
        '.' => [0, 0, 0, 0, 0, 6, 6],
        '>' => [16, 8, 4, 2, 4, 8, 16],
        _ => [0; 7],
    }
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
        self.rect(x, y, w - 12., h, INK, 0.87);
        self.tri(
            [[x + w - 12., y], [x + w, y], [x + w - 12., y + h]],
            INK,
            0.87,
        );
        self.rect(x, y, 3., h, accent, 1.);
    }
    pub fn diamond(&mut self, x: f32, y: f32, r: f32, c: u32) {
        self.tri([[x - r, y], [x, y - r * 1.32], [x + r, y]], c, 1.);
        self.tri([[x - r, y], [x, y + r * 1.32], [x + r, y]], c, 0.76);
    }
    pub fn text(&mut self, x: f32, y: f32, s: f32, message: &str, c: u32) {
        for (k, ch) in message.chars().enumerate() {
            let x = x + k as f32 * s * 6.;
            for (j, bits) in glyph(ch).into_iter().enumerate() {
                let mut run = None;
                for i in 0..=5 {
                    if i < 5 && bits & (16 >> i) != 0 {
                        run.get_or_insert(i);
                    } else if let Some(start) = run.take() {
                        self.rect(
                            x + start as f32 * s,
                            y + j as f32 * s,
                            (i - start) as f32 * s,
                            s,
                            c,
                            1.,
                        );
                    }
                }
            }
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
    } else {
        "CUSTOM ROOM"
    };
    let state = play.state();
    ui.panel(28., 26., 294., 78., AMBER);
    ui.diamond(60., 65., 17., AMBER);
    ui.diamond(60., 65., 12., INK);
    ui.diamond(60., 65., 6.5, MINT);
    ui.text(96., 40., 3., title, TEXT);
    ui.text(
        96.,
        76.,
        2.,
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
    ui.panel(1004., 26., 248., 44., MINT);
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
