use super::*;
impl Ui<'_> {
    pub(super) fn timeline(&mut self) {
        let t = &self.ed.s.track;
        let p = self.ed.p();
        let y = self.size.line;
        let width = self.size.side;
        let h = self.size.h - y - BAR;
        self.g.rect(Rect(0., y, width, h), SURFACE);
        self.g.rect(Rect(0., y, width, 1.), LINE);
        let top = y + 23.;
        icon(&mut self.g, [25., top], 16., MINT, Icon::Track);
        self.g.text([44., top], "Timeline", Bold, 14.3, LIGHT);
        self.g.rect(Rect(128., top - 8., 1., 16.), LINE);
        self.g.text([145., top], "TICK", Bold, 11., DIM);
        self.g
            .text([181., top], &format!("{:04}", p.tick), Mono, 14., MINT);
        self.g
            .text([220., top], &format!("/ {:04}", t.last()), Mono, 13., MID);
        icon(&mut self.g, [305., top], 14., DIM, Icon::Clock);
        self.g.text(
            [321., top],
            &format!("{:.2} s", p.tick as f32 / 60.),
            Mono,
            12.5,
            MID,
        );
        let n = t.pickups.len();
        let live = t.pickups.iter().filter(|(_, tick)| *tick <= p.tick).count();
        self.g.text(
            [width - 413., top],
            &format!("Collected    {live}/{}", p.beacons.len()),
            Text,
            13.,
            MID,
        );
        let score = format!("Route    {n}/{} cranes", p.beacons.len());
        let m = if t.complete { MINT } else { GOLD };
        icon(&mut self.g, [width - 292., top], 14., m, Icon::Diamond);
        self.g.text([width - 277., top], &score, Bold, 12.9, LIGHT);
        let summary = match t.returns.len() {
            0 => "No returns".into(),
            1 => "1 return".into(),
            count => format!("{count} returns"),
        };
        self.g.text(
            [width - 106., top],
            &summary,
            Text,
            13.,
            if t.returns.is_empty() { MID } else { GOLD },
        );
        self.g.rect(Rect(0., y + 45., width, 1.), LINE);
        let left = 118.;
        let span = width - left - 35.;
        let x = |tick: u32| left + span * tick as f32 / t.last().max(1) as f32;
        let chart = Rect(left, y + 47., span, h - 51.);
        self.area(chart, C::Seek);
        self.g.rect(Rect(left - 12., y + 46., 1., h - 46.), LINE);
        let leg_y = y + 80.;
        self.g.text([18., leg_y + 13.], "Input", Bold, 12.9, MID);
        self.g.text([18., leg_y + 49.], "Events", Bold, 12.9, MID);
        let step = [1u32, 2, 5, 10, 15, 20, 30, 60, 90, 120, 180, 240, 300, 600]
            .into_iter()
            .find(|&v| x(v) - left >= 74.)
            .unwrap_or(600);
        for tick in (0..=t.last()).step_by(step as usize) {
            let xx = x(tick);
            self.g
                .text([xx, y + 61.], &tick.to_string(), Mono, 11.7, DIM);
            self.g.rect(Rect(xx, y + 70., 1., (h - 79.).max(1.)), LINE);
            for j in 1..5 {
                let p = xx + ((x(step) - left) / 5.) * j as f32;
                if p < left + span {
                    self.g.rect(Rect(p, y + 71., 1., 4.), LINE);
                }
            }
        }
        let mut start = 0;
        for (i, leg) in p.route.iter().enumerate() {
            let end = start + u32::from(leg.ticks);
            let pos = x(start);
            let length = x(end.min(t.last())) - pos;
            let r = Rect(pos, leg_y, (length - 2.).max(1.), 26.);
            let selected = self.ed.selected == Selection::Leg(i);
            let hovering = length > 4. && self.area(r, C::Select(Selection::Leg(i)));
            let (bg, fg, name) = if leg.jump {
                (0x503d2d, GOLD, "Jump")
            } else if leg.x == 0 && leg.z == 0 {
                (0x2c3034, MID, "Wait")
            } else {
                (
                    0x253d53,
                    BLUE,
                    match (leg.x, leg.z) {
                        (0, -1) => "Forward",
                        (0, 1) => "Back",
                        (1, 0) => "Right",
                        (-1, 0) => "Left",
                        _ => "Move",
                    },
                )
            };
            self.g
                .round(r, 3., if hovering || selected { 0x335f58 } else { bg });
            self.g.rect(
                Rect(pos, leg_y + 2., length.clamp(1., 2.), 22.),
                if selected { MINT } else { fg },
            );
            if r.2 > 40. {
                self.g
                    .fit([pos + 11., leg_y + 13.], name, Bold, 12., fg, r.2 - 15.);
            }
            start = end;
        }
        let events = leg_y + 48.;
        self.g.rect(Rect(left, events - 0.5, span, 1.), 0x3e484e);
        for &(id, tick) in &t.pickups {
            let point = x(tick);
            self.g.circle([point, events], 9., SURFACE);
            icon(&mut self.g, [point, events], 15., MINT, Icon::Diamond);
            if point + 52. < width {
                self.g
                    .text([point + 13., events], &format!("{id:02}"), Mono, 11., MINT);
            }
        }
        for &tick in &t.returns {
            self.g.circle([x(tick), events], 5., RED);
        }
        let xx = x(p.tick);
        self.g.rect(Rect(xx - 0.75, y + 64., 1.5, h - 69.), MINT);
        self.g.round(Rect(xx - 5.5, y + 48., 11., 14.), 2., MINT);
        self.g.tri(
            [[xx - 5., y + 61.], [xx + 5., y + 61.], [xx, y + 67.]],
            MINT,
        );
    }
    pub(super) fn footer(&mut self) {
        let w = self.size.w;
        let y = self.size.h - BAR;
        self.g.rect(Rect(0., y, w, BAR), BASE);
        self.g.rect(Rect(0., y, w, 1.), LINE);
        let y = y + BAR * 0.5;
        let error = self.ed.status.starts_with("Error");
        self.g.circle([18., y], 3.5, if error { RED } else { MINT });
        self.g.fit(
            [31., y],
            &self.ed.status,
            Text,
            12.6,
            if error { RED } else { MID },
            w - 520.,
        );
        self.g
            .right([w - 276., y], "Space   Play / pause", Text, 12., DIM);
        self.g
            .right([w - 146., y], "60 Hz     1280 x 720", Mono, 11.5, MID);
        let saved = self.ed.p().id() == self.ed.saved;
        icon(
            &mut self.g,
            [w - 119., y],
            12.,
            if saved { MINT } else { GOLD },
            if saved { Icon::Check } else { Icon::Save },
        );
        self.g.text(
            [w - 105., y],
            if saved { "Saved" } else { "Unsaved" },
            Bold,
            12.3,
            if saved { MINT } else { GOLD },
        );
    }
}
