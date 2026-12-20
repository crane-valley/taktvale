use crate::model::{Mode, View};
pub const W: u32 = 560;
pub const H: u32 = 360;
const PAPER: u32 = 0xf9efda;
const MUTED: u32 = 0x9eafb4;
const GOLD: u32 = 0xffc566;
const MINT: u32 = 0x71ebcf;
const INK: u32 = 0x101923;
const EDGE: u32 = 0x334451;
const X: i32 = 14;
const Y: i32 = 40;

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
        'N' => [17, 25, 25, 21, 19, 19, 17],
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
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 1, 14],
        '-' => [0, 0, 0, 14, 0, 0, 0],
        '/' => [1, 1, 2, 4, 8, 16, 16],
        '+' => [0, 4, 4, 31, 4, 4, 0],
        '>' => [0, 8, 4, 2, 4, 8, 0],
        '<' => [0, 2, 4, 8, 4, 2, 0],
        ':' => [0, 4, 4, 0, 4, 4, 0],
        '.' => [0, 0, 0, 0, 0, 6, 6],
        '[' => [14, 8, 8, 8, 8, 8, 14],
        ']' => [14, 2, 2, 2, 2, 2, 14],
        _ => [0; 7],
    }
}

pub struct Canvas(pub Vec<u8>);
impl Canvas {
    pub fn new() -> Self {
        Self(vec![255; (W * H * 4) as usize])
    }
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let [_, r, g, b] = c.to_be_bytes();
        let start = x.clamp(0, W as i32) as usize;
        let end = (x + w).clamp(0, W as i32) as usize;
        if start >= end {
            return;
        }
        for j in y.max(0)..(y + h).min(H as i32) {
            let off = j as usize * W as usize;
            for px in self.0[(off + start) * 4..(off + end) * 4]
                .as_chunks_mut::<4>()
                .0
            {
                *px = [r, g, b, 255];
            }
        }
    }
    fn text(&mut self, x: i32, y: i32, s: &str, c: u32, scale: i32) {
        for (k, ch) in s.chars().enumerate() {
            for (j, bits) in glyph(ch).into_iter().enumerate() {
                for i in 0..5 {
                    if bits & (16 >> i) != 0 {
                        self.rect(
                            x + (k as i32 * 6 + i) * scale,
                            y + j as i32 * scale,
                            scale,
                            scale,
                            c,
                        );
                    }
                }
            }
        }
    }
    fn label(&mut self, x: i32, y: i32, s: &str, c: u32) {
        self.text(x, y, s, c, 1)
    }
    fn gem(&mut self, x: i32, y: i32, r: i32, c: u32) {
        for i in -r..=r {
            let w = r - i.abs();
            self.rect(x - w, y + i, w * 2 + 1, 1, c);
        }
    }
    fn glow(&mut self, x: i32, y: i32, r: i32, c: u32) {
        let channels = c.to_be_bytes();
        for j in -r..=r {
            for i in -r..=r {
                let weight = r * r - i * i - j * j;
                if weight <= 0
                    || !(X..X + 384).contains(&(x + i))
                    || !(Y..Y + 288).contains(&(y + j))
                {
                    continue;
                }
                let idx = 4 * ((y + j) as usize * W as usize + (x + i) as usize);
                for k in 0..3 {
                    let light = channels[k + 1] as i32 * weight / (r * r);
                    self.0[idx + k] = self.0[idx + k].saturating_add(light as u8);
                }
            }
        }
    }
    fn hero(&mut self, x: i32, y: i32, b: bool, t: i32) {
        let (dark, mid, light) = if b {
            (0x225674, 0x36c8c3, 0xa5fff2)
        } else {
            (0xb44530, 0xf79638, 0xffdc81)
        };
        self.rect(x - 7, y + 5, 15, 3, 0x10252c);
        let sway = (t / 14) % 2;
        self.rect(x - 5, y + 3, 4, 4, INK);
        self.rect(x + 2, y + 3, 4, 4, INK);
        self.rect(x - 6, y - 3, 13, 8, dark);
        self.rect(x - 4, y, 9, 5, mid);
        self.rect(x - 4, y + 3, 9, 1, dark);
        self.rect(x, y + 3, 2, 2, GOLD);
        let y = y - sway;
        self.rect(x - 6, y - 9, 13, 10, INK);
        self.rect(x - 7, y - 8, 15, 7, INK);
        self.rect(x - 6, y - 8, 13, 7, mid);
        self.rect(x - 4, y - 10, 9, 2, light);
        self.rect(x - 6, y - 8, 3, 2, light);
        if b {
            self.rect(x - 1, y - 13, 3, 4, mid);
            self.rect(x + 1, y - 14, 4, 2, light);
        } else {
            for dx in [-6, 4] {
                self.rect(x + dx, y - 12, 3, 5, mid);
                self.rect(x + dx, y - 12, 2, 2, light);
            }
        }
        self.rect(x - 4, y - 6, 10, 6, 0x21212f);
        self.rect(x - 2, y - 5, 2, 3, PAPER);
        self.rect(x + 3, y - 5, 2, 3, PAPER);
        self.rect(x - 5, y, 11, 2, light);
        self.rect(x - 8, y + 1, 4, 2, mid);
    }
    fn tile(&mut self, x: i32, y: i32, k: i32, tag: u8, open: bool, t: i32) {
        let a = (k * 73 + k * k * 17) % 101;
        self.rect(x, y, 24, 24, 0x233b40);
        self.rect(
            x + 1,
            y + 1,
            23,
            23,
            [0x335356, 0x345559, 0x375858, 0x36565a][(a % 4) as usize],
        );
        self.rect(x + 2, y + 1, 21, 1, 0x426365);
        self.rect(x + 2, y + 23, 20, 1, 0x2c484e);
        for i in 1..=5 {
            self.rect(
                x + 2 + (a * i + 5 * i) % 18,
                y + 4 + (a * 3 + 7 * i) % 17,
                1 + i % 3,
                1,
                if i % 2 == 0 { 0x2a484e } else { 0x466564 },
            );
        }
        if tag == 1 {
            self.rect(x, y, 24, 24, 0x11232f);
            self.rect(x + 1, y + 4, 22, 18, 0x1c2b39);
            self.rect(x + 1, y + 15, 21, 5, 0x324050);
            self.rect(x + 6 + a % 12, y + 15, 2, 5, 0x152b36);
            self.rect(x + 1, y + 1, 22, 14, 0x526170);
            self.rect(x + 1, y + 1, 22, 2, 0x788382);
            self.rect(x + 2, y + 3, 20, 10, 0x48586a);
            self.rect(x + 5, y + 5, 13, 6, 0x536372);
            self.rect(x + 3 + a % 12, y + 10, 5, 1, 0x394958);
            if a % 4 != 0 {
                for i in 1..=6 {
                    let dx = (i * 7 + a) % 19;
                    self.rect(x + dx, y + 1, 5, 3 + (dx + a) % 5, 0x22413e);
                    self.rect(x + dx, y + 1, 4, 2 + (dx + a) % 4, 0x40775b);
                    self.rect(x + dx, y + 1, 3, 1, 0x82ac65);
                }
                self.rect(x + 3 + a % 15, y + 6, 2, 6 + a % 9, 0x2c5344);
                self.rect(x + 2 + a % 15, y + 10, 2, 3, 0x78a15e);
            }
        } else if tag == 2 {
            self.gem(x + 12, y + 13, 11, INK);
            self.gem(x + 12, y + 12, 10, if open { MINT } else { GOLD });
            self.gem(x + 12, y + 12, 8, 0x623930);
            self.gem(x + 12, y + 12, 5, if open { MINT } else { 0xf98939 });
            self.gem(x + 12, y + 12, 2, PAPER);
            self.glow(x + 12, y + 12, 18 + (t / 9) % 4, 0x422000);
        } else if tag == 3 {
            let c = if open { MINT } else { 0x859aa0 };
            self.rect(x + 2, y + 8, 20, 15, INK);
            self.rect(x + 5, y + 4, 14, 18, INK);
            self.rect(x + 7, y + 2, 10, 3, c);
            for dx in [3, 18] {
                self.rect(x + dx, y + 7, 3, 15, c);
                self.rect(x + dx, y + 8, 3, 2, 0x4c6573);
            }
            self.rect(x + 5, y + 4, 14, 3, c);
            self.rect(x + 2, y + 21, 20, 2, c);
            if open {
                self.rect(x + 7, y + 8, 10, 13, 0x348e89);
                self.gem(x + 12, y + 14, 4, PAPER);
                self.glow(x + 12, y + 12, 21, 0x126a54);
            } else {
                self.rect(x + 10, y + 10, 5, 7, GOLD);
                self.rect(x + 11, y + 11, 3, 4, INK);
                self.rect(x + 9, y + 14, 7, 5, GOLD);
            }
        }
    }
    fn arrows(&mut self, x: i32, y: i32, k: u8, c: u32) {
        if k == 0 {
            self.rect(x + 6, y + 3, 4, 1, 0x627784);
        }
        for (i, (dx, dy)) in [(-1, 0), (1, 0), (0, -1), (0, 1)].into_iter().enumerate() {
            if k & (1 << i) == 0 {
                continue;
            }
            let cx = x + if i < 2 { 3 } else { 13 };
            for n in -3i32..=3 {
                self.rect(cx + n * dx, y + 3 + n * dy, 1, 1, c);
                self.rect(
                    cx + (3 - n.abs()) * dx + n * dy,
                    y + 3 + (3 - n.abs()) * dy + n * dx,
                    1,
                    1,
                    c,
                );
            }
        }
    }
    pub fn draw(&mut self, v: &View, t: i32, busy: bool, sound: bool) {
        self.rect(0, 0, 560, 360, INK);
        self.rect(0, 0, 560, 32, 0x192531);
        self.rect(0, 31, 560, 1, EDGE);
        self.gem(22, 15, 10, GOLD);
        self.gem(22, 15, 7, INK);
        self.gem(22, 15, 4, MINT);
        self.text(41, 9, "TAKTVALE", PAPER, 2);
        self.rect(149, 8, 1, 15, EDGE);
        self.label(
            162,
            12,
            if v.demo {
                "02 / REPLAY LAB"
            } else {
                "01 / MOSS VAULT"
            },
            MUTED,
        );
        self.label(339, 12, &format!("TICK {:06}", v.state.tick), PAPER);
        let (status, c) = if v.failed {
            ("OFFLINE", 0xff8065)
        } else if busy {
            ("BUSY", GOLD)
        } else if v.pending > 0 {
            ("EDIT", GOLD)
        } else if v.state.done {
            ("CLEARED", MINT)
        } else {
            match v.mode {
                Mode::Playing => ("PLAYING", MINT),
                Mode::Paused => ("PAUSED", GOLD),
                Mode::Replay => ("REPLAY", MINT),
            }
        };
        self.gem(444, 15, 3, c);
        self.label(454, 12, status, c);
        self.label(
            512,
            12,
            if sound { "SND +" } else { "SND -" },
            if sound { MINT } else { MUTED },
        );
        self.rect(X - 2, Y - 2, 388, 292, 0x50616b);
        self.rect(X - 1, Y - 1, 386, 290, 0x08131e);
        for (i, &cell) in v.map.iter().enumerate() {
            let x = X + i as i32 % 16 * 24;
            let y = Y + i as i32 / 16 * 24;
            self.tile(x, y, i as i32, cell, v.state.latch, t);
            if cell != 1 && i >= 16 && v.map[i - 16] == 1 {
                self.rect(x, y, 24, 3, 0x203a41);
                self.rect(x + 1, y + 3, 23, 2, 0x2b484e);
            }
        }
        if !v.demo {
            for (i, &cell) in v.map.iter().enumerate() {
                if cell != 0 {
                    continue;
                }
                let x = X + i as i32 % 16 * 24;
                let y = Y + i as i32 / 16 * 24;
                let seed = (i * 739 + 53) % 97;
                if v.map[i - 1] == 1 {
                    self.rect(x, y + 4, 3, 20, 0x29464b);
                }
                if v.map[i - 16] == 1 && seed % 3 != 0 {
                    for j in 0..4 {
                        let u = x + 2 + (j * 11 + seed as i32) % 19;
                        let len = 3 + (seed as i32 + 3 * j) % 12;
                        self.rect(u, y - 8, 1, len + 7, 0x1b3830);
                        for k in 0..len / 4 + 1 {
                            let side = if k % 2 == 0 { -2 } else { 1 };
                            self.rect(u + side, y - 3 + k * 4, 2, 3, 0x397855);
                            self.rect(u + side, y - 3 + k * 4, 2, 1, 0x7fa75b);
                        }
                    }
                }
                if v.map[i + 16] == 1 && seed % 2 == 1 {
                    for j in 0..9 {
                        let u = x + 1 + (j * 7 + seed as i32) % 21;
                        let h = 2 + (j * seed as i32) % 6;
                        self.rect(u - 1, y + 24 - h, 3, h, 0x204b41);
                        self.rect(u, y + 23 - h, 1, h, 0x59885a);
                        self.rect(u + 1, y + 22 - h, 1, 2, 0x9eb85f);
                    }
                    if seed % 3 == 1 {
                        self.rect(x + 10, y + 17, 2, 5, PAPER);
                        self.rect(x + 7, y + 16, 8, 3, 0xc55336);
                        self.rect(x + 9, y + 15, 4, 2, 0xff9975);
                        self.rect(x + 12, y + 16, 2, 1, PAPER);
                    }
                }
            }
            for j in 0..288 {
                for i in 0..384 {
                    let d = i32::min(i, 383 - i).min(i32::min(j, 287 - j));
                    let a = (24 - d).max(0) as u16;
                    let off = 4 * ((Y + j) * W as i32 + X + i) as usize;
                    for c in &mut self.0[off..off + 3] {
                        *c = (*c as u16 * (64 - a) / 64) as u8;
                    }
                }
            }
        }
        if !v.demo {
            for (cx, cy) in [(0, 3), (5, 4), (10, 4), (8, 7), (15, 7), (5, 9)] {
                let x = X + cx * 24 + 12;
                let y = Y + cy * 24 + 11;
                self.glow(x, y, 25 + (t / 9 + cx) % 6, 0x492002);
                self.rect(x - 2, y + 2, 5, 7, 0x502720);
                self.rect(x - 3, y + 2, 7, 2, 0xb66335);
                self.gem(x, y - 1, 4, 0xea5d25);
                self.gem(x + (t / 6 + cy) % 2, y - 2, 3, GOLD);
                self.rect(x, y - 2, 2, 3, 0xfff0a5);
            }
        }
        for i in 0..30 {
            let x = X + 6 + (i * 73 + 7) % 370;
            let y = Y + 6 + (i * 41 + 270 - (t / 7) % 270) % 270;
            if (t / 12 + i) % 5 < 2 {
                self.rect(x, y, 2, 1, 0xb7cc83);
            }
        }
        let at = |(x, y): (i32, i32)| (X + 6 + x * 3 / 512, Y + 6 + y * 3 / 512);
        if let Some(old) = v.previous.last() {
            for p in [old.state.a, old.state.b] {
                let (x, y) = at(p);
                self.gem(x, y, 8, 0xc08a55);
                self.gem(x, y, 7, 0x3b464e);
            }
        }
        for (p, b) in [(v.state.a, false), (v.state.b, true)] {
            let (x, y) = at(p);
            self.glow(x, y, 19, if b { 0x093033 } else { 0x392007 });
            self.hero(x, y, b, t);
        }
        self.rect(408, 40, 140, 288, 0x1a2834);
        self.rect(408, 40, 140, 2, EDGE);
        self.label(418, 51, "OBJECTIVE", MUTED);
        self.gem(424, 71, 5, if v.state.latch { MINT } else { GOLD });
        self.label(
            438,
            68,
            if v.state.done {
                "VAULT CLEARED"
            } else if v.state.latch {
                "REACH THE GATE"
            } else {
                "LIGHT THE SEAL"
            },
            PAPER,
        );
        self.label(418, 88, "A  WASD", GOLD);
        self.label(476, 88, "B  ARROWS", MINT);
        self.rect(416, 104, 124, 1, EDGE);
        self.label(418, 114, "HISTORY", PAPER);
        self.label(
            489,
            114,
            &format!("{:02}/12", v.pending),
            if v.pending > 0 { GOLD } else { MUTED },
        );
        self.label(418, 131, "TICK", MUTED);
        self.label(466, 131, "A", GOLD);
        self.label(492, 131, "B", MINT);
        self.label(516, 131, "HEX", MUTED);
        for i in 0..12 {
            let y = 145 + i as i32 * 12;
            let editable = i + v.pending >= v.rows.len() && i < v.rows.len();
            let chosen = editable && i + v.pending == v.rows.len() + v.selected;
            self.rect(
                413,
                y - 2,
                130,
                11,
                if chosen {
                    0x544230
                } else if i % 2 == 0 {
                    0x15212d
                } else {
                    0x1b2a37
                },
            );
            if let Some(r) = v.rows.get(i) {
                if editable {
                    self.rect(413, y - 2, 2, 11, GOLD);
                }
                self.label(
                    418,
                    y,
                    &format!("{:06}", r.state.tick - 1),
                    if chosen { GOLD } else { MUTED },
                );
                self.arrows(460, y, r.key & 15, GOLD);
                self.arrows(486, y, r.key >> 4, MINT);
                self.label(519, y, &format!("{:02X}", r.key), PAPER);
                if r.events != [0, 0] {
                    self.gem(510, y + 3, 2, if r.events[1] == 1 { MINT } else { GOLD });
                }
                if v.changed(i) {
                    self.rect(539, y - 1, 3, 9, 0xff8662);
                }
            } else {
                self.label(418, y, "------", 0x405260);
            }
        }
        let (a, b) = if v.failed {
            ("Y RETRY", "U DISCARD")
        } else if v.pending > 0 {
            ("[ ] SELECT   X SET", "ENTER  CONFIRM")
        } else if v.state.done {
            ("R  WATCH REPLAY", "BACKSPACE  RESET")
        } else {
            ("SPACE  PLAY / PAUSE", "N STEP    R REPLAY")
        };
        self.label(418, 300, a, PAPER);
        self.label(418, 315, b, GOLD);
        self.label(14, 342, "F  REPLAY LAB", MINT);
        self.label(130, 342, "BACKSPACE  RESET", MUTED);
        self.label(267, 342, "M  AUDIO", MUTED);
        self.label(
            360,
            342,
            if v.pending > 0 {
                "HOLD DIRECTIONS + X TO EDIT"
            } else {
                "ESC  QUIT"
            },
            if v.pending > 0 { GOLD } else { MUTED },
        );
    }
}
