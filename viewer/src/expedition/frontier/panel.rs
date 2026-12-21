use super::*;
const INK: u32 = 0x0c1b20;
const PAPER: u32 = 0xfff2d7;
const SAND: u32 = 0xffcb73;
const MINT: u32 = 0x88f4ca;
const WARM: u32 = 0xff9355;

fn tag(e: Effect) -> &'static str {
    match e {
        Effect::Gathered => "SUPPLIES ADDED",
        Effect::Forged => "GEAR READY",
        Effect::Built => "CAMP LIT",
        Effect::Reached => "ON THE TRAIL",
        Effect::Ate => "WARMTH RESTORED",
        Effect::Entered => "INTO THE DEN",
        Effect::Delivered => "SIGNAL LIT",
        Effect::Nothing => "MOVE CLOSER",
        Effect::Regrowing => "REGROWING",
        Effect::Full => "PACK FULL",
        Effect::Shortage => "NEED SUPPLIES",
        Effect::NeedGear => "FORGE GEAR",
        Effect::NeedFire => "BUILD THE HEARTH",
        Effect::NeedParty => "GATHER THE PARTY",
        Effect::NeedSeal => "DEFEAT THE GUARDIAN",
        Effect::AlreadyDone => "READY",
        Effect::NoFood => "NO BERRIES",
        Effect::Warm => "ALREADY WARM",
    }
}
fn meter(ui: &mut Hud, x: f32, y: f32, width: f32, v: f32, tint: u32) {
    ui.rect(x - 1., y - 1., width + 2., 8., INK, 0.91);
    ui.rect(x, y, width, 6., 0xfff3db, 0.19);
    ui.rect(x, y, width * v, 6., tint, 0.97);
}
fn centered(ui: &mut Hud, x: f32, y: f32, s: f32, text: &str, c: u32) {
    ui.text(x - text.len() as f32 * s * 3., y, s, text, c);
}
impl Trip<'_> {
    pub(super) fn panel(&self, lens: Lens) -> Hud {
        let mut ui = Hud::default();
        let g = self.game();
        let camp = g.state().camp;
        let seat = self.slot;
        let traveller = g.state().team[seat];
        let status = if self.done() {
            "FINISHED"
        } else if self.paused {
            "PAUSED"
        } else {
            match self.pilot {
                Pilot::Local => "PLAY",
                Pilot::Demo => "DEMO",
                Pilot::Replay => "REPLAY",
                Pilot::Guide => "GUIDE",
            }
        };
        ui.veil([0., 0., 334., 127.], 0.83, 0.);
        ui.sigil(40., 42., 15., SAND);
        ui.text(68., 23., 2.83, "EMBERFORD", PAPER);
        ui.text(
            68.,
            52.,
            1.69,
            &format!("{status}    T {}", self.at()),
            SAND,
        );
        if let Some(link) = &self.link {
            let role = if !link.joined {
                "WAIT"
            } else if link.hosting {
                "HOST"
            } else {
                "GUEST"
            };
            let label = format!("{role}   {} ONLINE", link.players.count_ones());
            ui.rect(21., 136., 196., 26., INK, 0.76);
            ui.text(29., 143., 1.61, &label, MINT);
        }
        let mut prompt = vec![];
        let tint = models::TINT[seat];
        if self.fighting() {
            let state = g.hunt().state();
            let member = state.members[seat];
            let boss = state.boss;
            let title = if boss.hp == 0 {
                "SEAL RECOVERED"
            } else {
                "BELLBACK"
            };
            ui.veil([326., 0., 622., 102.], 0.04, 0.04);
            ui.rect(418., 16., 444., 71., INK, 0.79);
            ui.diamond(439., 36., 7., WARM);
            ui.text(458., 29., 2.28, title, PAPER);
            ui.text(759., 31., 1.8, &format!("{} HP", boss.hp), SAND);
            meter(
                &mut ui,
                435.,
                63.,
                410.,
                boss.hp as f32 / g.mission().boss.health as f32,
                WARM,
            );
            if let Some(c) = boss.cast
                && boss.hp > 0
            {
                let action = g.hunt().pattern(c.index);
                let age = state.tick.saturating_sub(c.start);
                let mut label = format!("{:?}", action.kind).to_ascii_uppercase();
                if age < u32::from(action.windup) {
                    label.push_str(&format!("   {}", u32::from(action.windup) - age));
                }
                ui.rect(543., 95., 194., 27., INK, 0.78);
                centered(&mut ui, 640., 102., 1.95, &label, SAND);
            }
            ui.text(
                29.,
                85.,
                1.78,
                &format!("P{}    {} HP", seat + 1, member.hp),
                tint,
            );
            meter(&mut ui, 29., 107., 188., member.hp as f32 / 100., MINT);
            meter(&mut ui, 29., 119., 156., member.stamina as f32 / 100., SAND);
            if self.pilot == Pilot::Local {
                prompt.extend([
                    ("J", "CUT"),
                    ("K", "HEAVY"),
                    ("SHIFT", "DODGE"),
                    ("SPACE", "JUMP"),
                ]);
            }
        } else {
            let warmth = traveller.warmth;
            let heat = if g.sheltered(seat) {
                "SHELTER"
            } else if g.mission().land.elevation(traveller.at) < 0 {
                "WADING"
            } else {
                "WARMTH"
            };
            ui.text(
                29.,
                82.,
                1.84,
                &format!("P{}    {heat} {}", seat + 1, warmth),
                tint,
            );
            meter(
                &mut ui,
                29.,
                105.,
                188.,
                warmth as f32 / 100.,
                if warmth < 35 { WARM } else { MINT },
            );
            ui.veil([824., 0., 456., 130.], 0., 0.81);
            let title = if camp.delivered {
                "SIGNAL LIT"
            } else if camp.seal {
                "LIGHT THE SIGNAL"
            } else if !camp.gear {
                "FORGE GEAR"
            } else if !camp.fire {
                "BUILD A HEARTH"
            } else {
                "ENTER THE DEN"
            };
            ui.text(1245. - title.len() as f32 * 14.7, 28., 2.45, title, PAPER);
            let inventory = format!(
                "WOOD {}   STONE {}   BERRIES {}",
                camp.timber, camp.stone, camp.berries
            );
            ui.text(
                1245. - inventory.len() as f32 * 10.5,
                62.,
                1.75,
                &inventory,
                SAND,
            );
            if let Some(index) = g.next_site(seat)
                && !self.done()
            {
                let site = &g.mission().land.sites[index];
                let target = self.chart.cell(site.at);
                let away = target - self.feet(seat);
                let name = site.id.to_ascii_uppercase();
                let item = format!("{name}   {:.0} M", away.length());
                ui.text(1245. - item.len() as f32 * 10.8, 89., 1.8, &item, MINT);
                let waypoint = self.chart.feet(g.next_point(seat).unwrap()) + Y * 2.73;
                let visible = lens
                    .project(waypoint)
                    .is_some_and(|(x, y)| (0.05..=0.95).contains(&x) && (0.06..=0.93).contains(&y));
                if !visible && away.length() > 2. {
                    let right = if (waypoint - self.feet(seat)).dot(lens.right) > 0. {
                        1.
                    } else {
                        -1.
                    };
                    let x = 640. + 599. * right;
                    for t in [-1., 1.] {
                        ui.stroke([x, 345.], [x - right * 14., 345. + t * 11.], 4., SAND);
                    }
                }
            }
            if self.pilot == Pilot::Local {
                prompt.extend([("WASD", "MOVE"), ("E", "USE"), ("Q", "EAT")]);
            }
        }
        if matches!(self.pilot, Pilot::Local | Pilot::Guide) {
            prompt.push((
                "G",
                if self.pilot == Pilot::Local {
                    "GUIDE"
                } else {
                    "TAKE OVER"
                },
            ));
        }
        if self.link.is_none() {
            prompt.push(("P", "PAUSE"));
        }
        prompt.extend([("C", "VIEW"), ("F1", "HIDE")]);
        ui.veil([0., 650., 1280., 70.], 0.69, 0.74);
        ui.prompt(1246., 677., &prompt);
        let feedback = self
            .feedback
            .filter(|(_, t)| self.at().saturating_sub(*t) < 77)
            .map(|a| tag(a.0));
        let message = if self.link.as_ref().is_some_and(|l| !l.joined) {
            Some("SYNCHRONIZING PARTY")
        } else if self.done() {
            Some(match g.state().stage {
                Stage::Won => "SIGNAL LIT   /   EXPEDITION COMPLETE",
                Stage::Frozen => "EXPEDITION LOST   /   FROZEN",
                _ => "END OF RECORD",
            })
        } else if let Some(s) = feedback {
            Some(s)
        } else if self.pilot == Pilot::Local && g.nearby(seat).is_some() && !self.fighting() {
            Some("E   /   INTERACT")
        } else {
            None
        };
        if let Some(s) = message {
            let w = s.len() as f32 * 12. + 42.;
            ui.rect(640. - w / 2., 586., w, 42., INK, 0.78);
            centered(&mut ui, 640., 600., 2., s, PAPER);
        }
        ui
    }
}
