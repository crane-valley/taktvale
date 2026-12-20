use super::{Battle, LinkState, models::TINT, units};
use crate::{gpu::Mode, hud::Hud, math::*};
use taktvale_action::hunt::{ADVERSARY, Pattern};

const PAPER: u32 = 0xfff9e6;
const MINT: u32 = 0x92ffd8;
const INK: u32 = 0x102333;
const FIRE: u32 = 0xff6945;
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
        ui.panel(380., 21., 520., 65., ORANGE);
        ui.diamond(405., 44., 8., ORANGE);
        ui.text(426., 35., 2.5, "BELLBACK", PAPER);
        let label = format!("{} / {}", boss.hp, h.script().boss.health);
        ui.text(866. - label.len() as f32 * 12., 38., 2., &label, ORANGE);
        bar(&mut ui, [403., 65.], [462., 9.], hp, FIRE);
        for i in 1..4 {
            ui.rect(402. + 115.5 * i as f32, 65., 2., 9., INK, 0.65)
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
            ui.panel(496., 94., 288., 39., col);
            centred(&mut ui, 635., 104., 2., name, col);
            let v = if age < start {
                age as f32 / start as f32
            } else if age < end {
                1.
            } else {
                1. - (age - end) as f32 / step.recovery as f32
            };
            bar(&mut ui, [508., 124.], [254., 3.], v, col);
        }
        ui.panel(24., 24., 238., 155., TINT[self.slot]);
        ui.text(41., 36., 2., "REED HOLLOW", PAPER);
        for (i, m) in state.members.iter().enumerate() {
            let y = 71. + i as f32 * 26.;
            let colour = if m.online { TINT[i] } else { PALE };
            ui.diamond(46., y + 5., if i == self.slot { 6. } else { 3.6 }, colour);
            ui.text(61., y - 1., 2., &format!("P{}", i + 1), colour);
            if !m.online {
                ui.text(100., y - 1., 2., "AWAY", PALE)
            } else if m.hp == 0 {
                ui.text(
                    100.,
                    y - 1.,
                    2.,
                    &format!("DOWN {}", m.recover_at.saturating_sub(tick).div_ceil(60)),
                    FIRE,
                );
            } else {
                bar(
                    &mut ui,
                    [101., y + 1.],
                    [121., 8.],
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
        ui.panel(1010., 24., 248., 44., MINT);
        ui.text(1023., 39., 2., view, MINT);
        ui.text(1140., 39., 2., &format!("T {}", tick), PAPER);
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
                let mut y = (v * 720.).max(149.);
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
        ui.panel(24., 613., 329., 83., colour);
        ui.text(
            43.,
            626.,
            2.,
            &format!("P{}     {} HP", self.slot + 1, selected.hp),
            PAPER,
        );
        let a = if tick < selected.dodge_until {
            "EVADE"
        } else if let Some(w) = selected.swing {
            if w.heavy { "HEAVY" } else { "LIGHT" }
        } else {
            "READY"
        };
        ui.text(260., 626., 2., a, colour);
        bar(
            &mut ui,
            [43., 653.],
            [275., 11.],
            selected.hp as f32 / 100.,
            0x89ecac,
        );
        bar(
            &mut ui,
            [43., 674.],
            [275., 6.],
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
            ui.panel(740., 624., 517., 72., MINT);
            let (top, bottom) = if self.tape.is_some() || self.demo {
                (
                    "1-4 WATCH   TAB PAUSE   N STEP   H HELP",
                    "C VIEW   F3 HIT ZONES   R START FRESH",
                )
            } else {
                (
                    "J LIGHT   K HEAVY   SHIFT DODGE   H HELP",
                    "WASD MOVE   SPACE JUMP   F FOCUS",
                )
            };
            ui.text(757., 639., 2., top, PAPER);
            ui.text(757., 666., 2., bottom, PALE);
        }
        ui
    }
}
