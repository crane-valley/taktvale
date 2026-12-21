use super::{Battle, LinkState, models::TINT, units};
use crate::{gpu::Mode, hud::Hud, math::*};
use taktvale_action::hunt::{ADVERSARY, Pattern};

const PAPER: u32 = 0xfff9e6;
const MINT: u32 = 0x92ffd8;
const INK: u32 = 0x08151f;
const FIRE: u32 = 0xf97047;
const ORANGE: u32 = 0xffc05c;
const PALE: u32 = 0xafcbd0;

fn centred(h: &mut Hud, x: f32, y: f32, s: f32, line: &str, c: u32) {
    h.text(x - line.len() as f32 * 3. * s, y, s, line, c)
}
fn bar(h: &mut Hud, p: [f32; 2], dimensions: [f32; 2], v: f32, c: u32) {
    let [x, y] = p;
    let [w, size] = dimensions;
    h.rect(x - 1., y - 1., w + 2., size + 2., INK, 0.93);
    h.rect(x, y, w, size, 0x738481, 0.47);
    h.rect(x, y, w * v.clamp(0., 1.), size, c, 1.);
}

impl Battle {
    pub(super) fn overlay(&self, lens: Lens, mode: Mode) -> Hud {
        let mut ui = Hud::default();
        let h = self.timeline.hunt();
        let state = h.state();
        let tick = self.display_tick();
        let boss = state.boss;
        let hp = boss.hp as f32 / h.script().boss.health as f32;
        let selected = state.members[self.slot];
        if self.hud == 2 {
            return ui;
        }
        ui.veil([386., 16., 85., 49.], 0., 0.894);
        ui.veil([471., 16., 338., 49.], 0.894, 0.894);
        ui.veil([809., 16., 85., 49.], 0.894, 0.);
        ui.sigil(457., 49., 10., ORANGE);
        ui.sigil(823., 49., 10., ORANGE);
        ui.text(480., 25., 2.23, "BELLBACK", PAPER);
        let label = format!("{} / {}", boss.hp, h.script().boss.health);
        ui.text(
            800. - label.len() as f32 * 10.35,
            28.,
            1.725,
            &label,
            ORANGE,
        );
        bar(&mut ui, [470., 46.], [340., 6.], hp, FIRE);
        for i in 1..4 {
            ui.rect(469. + 85. * i as f32, 46., 1.5, 6., INK, 0.94);
        }
        if let Some(c) = boss.cast
            && boss.hp != 0
        {
            let step = h.pattern(c.index);
            let age = tick.saturating_sub(c.start);
            let start = u32::from(step.windup);
            let end = start + u32::from(step.active);
            let name = if age >= end {
                "CROWN EXPOSED"
            } else {
                match step.kind {
                    Pattern::Sweep => "HORN SWEEP",
                    Pattern::Crash => "FALLING BELL",
                    Pattern::Ripple => "GROUND WAVE",
                }
            };
            let col = if age < start {
                ORANGE
            } else if age < end {
                FIRE
            } else {
                MINT
            };
            ui.veil([520., 65., 57., 24.], 0., 0.925);
            ui.veil([577., 65., 126., 24.], 0.925, 0.925);
            ui.veil([703., 65., 57., 24.], 0.925, 0.);
            centred(&mut ui, 640., 69., 1.75, name, col);
            let v = if age < start {
                age as f32 / start as f32
            } else if age < end {
                1.
            } else {
                1. - (age - end) as f32 / step.recovery as f32
            };
            bar(&mut ui, [556., 86.], [168., 2.], v, col);
        }
        ui.veil([0., 21., 170., 120.], 0.97, 0.76);
        ui.veil([170., 21., 94., 120.], 0.76, 0.);
        ui.sigil(32., 39., 7., ORANGE);
        ui.text(51., 33., 1.856, "REED HOLLOW", PAPER);
        ui.rect(25., 54., 154., 1., ORANGE, 0.53);
        for (i, m) in state.members.iter().enumerate() {
            let y = 64. + i as f32 * 18.7;
            let colour = if m.online { TINT[i] } else { PALE };
            if i == self.slot {
                ui.diamond(31., y + 4.8, 4.32, colour)
            }
            ui.text(44., y, 1.62, &format!("P{}", i + 1), colour);
            if !m.online {
                ui.text(77., y, 1.6, "AWAY", PALE)
            } else if m.hp == 0 {
                ui.text(
                    77.,
                    y,
                    1.6,
                    &format!("DOWN {}", m.recover_at.saturating_sub(tick).div_ceil(60)),
                    FIRE,
                )
            } else {
                bar(
                    &mut ui,
                    [76., y + 3.],
                    [112., 4.5],
                    m.hp as f32 / 100.,
                    colour,
                );
            }
            if i != self.slot
                && let Some((x, v)) = lens.project(units(m.body.feet().world()) + Y * 2.16)
                && (0.02..0.98).contains(&x)
                && (0.23..0.81).contains(&v)
            {
                ui.diamond(x * 1280., v * 720., 6., INK);
                ui.diamond(x * 1280., v * 720., 4., colour);
            }
        }
        let label = match self.network_state {
            LinkState::Waiting => "WAITING",
            LinkState::Host => "HOST",
            LinkState::Guest => "GUEST",
            LinkState::Ended => "CLOSED",
            LinkState::Finished => "SYNCED",
            LinkState::Local if self.tape.is_some() => "RECORD",
            LinkState::Local if self.demo => "REPLAY",
            LinkState::Local => "LOCAL",
        };
        let view = match mode {
            Mode::Contact => "HIT ZONES",
            Mode::Depth => "DEPTH",
            Mode::Colour if self.paused => "PAUSED",
            _ => label,
        };
        ui.veil([978., 21., 78., 37.], 0., 0.83);
        ui.veil([1056., 21., 224., 37.], 0.83, 0.935);
        ui.text(1052., 34., 1.699, view, MINT);
        ui.rect(1154., 30., 1., 18., MINT, 0.57);
        ui.text(1173., 34., 1.699, &format!("T {}", tick), PAPER);
        if self.network_state == LinkState::Waiting {
            ui.panel(404., 284., 472., 70., ORANGE);
            centred(&mut ui, 637., 298., 2.5, "WAITING FOR PARTY", PAPER);
            centred(&mut ui, 637., 328., 2., "START THE OTHER CLIENTS", ORANGE);
        }
        let mut labels = Vec::<(f32, f32)>::new();
        for hit in self.effects.iter().rev() {
            let age = (tick - hit.tick) as f32;
            let lift = if hit.target == ADVERSARY { 0.69 } else { 0.32 };
            if let Some((x, v)) = lens.project(hit.at + Y * (lift + age * 0.042)) {
                if !(0.025..0.975).contains(&x) || !(0.03..0.83).contains(&v) {
                    continue;
                }
                let mut y = (v * 720.).max(110.);
                let jitter = ((hit.tick * 17 + hit.damage as u32) % 29) as f32 - 14.;
                let x = x * 1280. + jitter;
                while labels
                    .iter()
                    .any(|&(sx, sy)| (x - sx).abs() < 58. && (y - sy).abs() < 27.)
                {
                    y += 28.;
                }
                if y >= 590. {
                    continue;
                }
                labels.push((x, y));
                let damage = hit.damage.to_string();
                centred(&mut ui, x + 2., y + 2., 3., &damage, INK);
                centred(&mut ui, x, y, 3., &damage, hit.colour);
            }
        }
        let colour = TINT[self.slot];
        ui.veil([0., 625., 292., 69.], 0.98, 0.84);
        ui.veil([292., 625., 109., 69.], 0.84, 0.);
        ui.sigil(43., 659., 16., colour);
        ui.text(
            77.,
            637.,
            1.93,
            &format!("P{}   {} HP", self.slot + 1, selected.hp),
            PAPER,
        );
        let a = if tick < selected.dodge_until {
            "EVADE"
        } else if let Some(w) = selected.swing {
            if w.heavy { "HEAVY" } else { "LIGHT" }
        } else {
            "READY"
        };
        ui.text(241., 638., 1.705, a, colour);
        bar(
            &mut ui,
            [77., 659.],
            [218., 8.],
            selected.hp as f32 / 100.,
            0x89ecac,
        );
        bar(
            &mut ui,
            [77., 674.],
            [197., 4.],
            selected.stamina as f32 / 100.,
            ORANGE,
        );
        if boss.hp == 0 || self.timeline.complete() {
            ui.panel(407., 238., 466., 102., ORANGE);
            let msg = if boss.hp == 0 {
                "BELLBACK FELLED"
            } else {
                "TIME UP"
            };
            centred(&mut ui, 635., 255., 4., msg, ORANGE);
            centred(
                &mut ui,
                635.,
                303.,
                2.,
                &format!("ROUND {}    REWARDS {}", state.round, selected.rewards),
                PAPER,
            );
        }
        if self.hud == 1 {
            ui.panel(705., 548., 552., 148., MINT);
            for (i, row) in [
                "WASD MOVE    SPACE JUMP   SHIFT DODGE",
                "J LIGHT      K HEAVY      H HUD",
                "C CAMERA     F FOCUS      Q E TURN",
                "F1 COLOUR    F2 DEPTH     F3 HIT ZONES",
                if self.net.is_none() {
                    "P DEMO       R RESET      TAB PAUSE"
                } else {
                    "ONLINE       ESC LEAVE"
                },
                if self.net.is_none() {
                    "N STEP       1-4 WATCH    ESC EXIT"
                } else {
                    "KEEP THE HOST WINDOW OPEN"
                },
            ]
            .into_iter()
            .enumerate()
            {
                ui.text(723., 562. + i as f32 * 21., 2., row, PAPER);
            }
        } else {
            if self.tape.is_some() || self.demo {
                ui.veil([754., 651., 95., 43.], 0., 0.82);
                ui.veil([849., 651., 431., 43.], 0.82, 0.96);
                ui.prompt(
                    1248.,
                    661.,
                    &[
                        ("1-4", "WATCH"),
                        ("TAB", if self.paused { "PLAY" } else { "PAUSE" }),
                        ("N", "STEP"),
                        ("H", "HELP"),
                    ],
                );
            } else {
                ui.veil([749., 651., 87., 43.], 0., 0.82);
                ui.veil([836., 651., 444., 43.], 0.82, 0.96);
                ui.prompt(
                    1248.,
                    661.,
                    &[
                        ("J", "LIGHT"),
                        ("K", "HEAVY"),
                        ("SHIFT", "DODGE"),
                        ("H", "HELP"),
                    ],
                );
            }
        }
        ui
    }
}
