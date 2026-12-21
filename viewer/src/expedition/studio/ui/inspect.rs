use super::super::{editor::Field as F, project::Project};
use super::*;

const PANEL_H: f32 = 336.;
fn item(tab: Tab, i: usize) -> Selection {
    match tab {
        Tab::Shots => Selection::Shot(i),
        Tab::Birds => Selection::Bird(i),
        Tab::Props => Selection::Prop(i),
        Tab::Route => Selection::Leg(i),
    }
}
fn kind(p: &Project, s: Selection) -> (Icon, u32, String, String) {
    match s {
        Selection::Shot(i) => {
            let shot = &p.cameras.shots[i];
            (
                Icon::Camera,
                MINT,
                title(&shot.name),
                if p.camera == shot.name {
                    "Active".to_owned()
                } else {
                    format!("{:.0} deg", shot.fov_y)
                },
            )
        }
        Selection::Bird(i) => {
            let b = &p.beacons[i];
            (
                Icon::Diamond,
                GOLD,
                format!("Folded crane {:02}", b.id),
                format!("#{}", b.id),
            )
        }
        Selection::Prop(i) => {
            let prop = p.props[i];
            (
                if prop.kind == Kind::Stone {
                    Icon::Box
                } else {
                    Icon::Lamp
                },
                prop.kind.colour(),
                format!("{} {:02}", prop.kind.name(), prop.id),
                if prop.kind == Kind::Stone {
                    "Solid".into()
                } else {
                    "Light".into()
                },
            )
        }
        Selection::Leg(i) => {
            let l = &p.route[i];
            let name = if l.jump {
                "Jump"
            } else if l.x == 0 && l.z == 0 {
                "Wait"
            } else {
                "Move"
            };
            (
                if l.jump { Icon::Jump } else { Icon::Track },
                if l.jump { GOLD } else { BLUE },
                format!("{:02}   {name}", i + 1),
                format!("{} ticks", l.ticks),
            )
        }
    }
}
impl Ui<'_> {
    pub(super) fn review(&mut self) {
        let review = self.ed.pending.as_ref().unwrap();
        let x = self.size.side;
        let h = self.size.h - TOP - BAR;
        self.g.rect(Rect(x, TOP, SIDE, h), SURFACE);
        self.g.rect(Rect(x, TOP, 1., h), LINE);
        let y = TOP + 25.;
        let len = review.fields.len();
        self.g
            .text([x + 18., y], "Proposed changes", Bold, 15., LIGHT);
        self.g.right(
            [x + SIDE - 18., y],
            &format!("{} fields", len),
            Mono,
            12.,
            GOLD,
        );
        self.g.text(
            [x + 18., y + 27.],
            "Zero-based paths    /    Scroll for more",
            Text,
            12.,
            MID,
        );
        let top = y + 56.;
        let row = (h - 98.) / REVIEW_ROWS as f32;
        if len > REVIEW_ROWS {
            let step = (h - 98.) / len as f32;
            self.g.round(
                Rect(
                    x + SIDE - 7.,
                    top + step * review.offset as f32,
                    3.,
                    (step * REVIEW_ROWS as f32).max(3.),
                ),
                1.5,
                DIM,
            );
        }
        let label = |v: &serde_json::Value| {
            if v.is_null() {
                "-".into()
            } else if v.is_f64() {
                (v.as_f64().unwrap() as f32).to_string()
            } else if let Some(s) = v.as_str() {
                s.to_string()
            } else {
                v.to_string()
            }
        };
        for (j, change) in review
            .fields
            .iter()
            .skip(review.offset)
            .take(REVIEW_ROWS)
            .enumerate()
        {
            let t = top + j as f32 * row;
            self.g.rect(Rect(x + 15., t, SIDE - 30., 1.), LINE);
            self.g.fit(
                [x + 18., t + row * 0.3],
                &change.path,
                Mono,
                12.5,
                MID,
                SIDE - 37.,
            );
            self.g.fit(
                [x + 18., t + row * 0.68],
                &label(&change.before),
                Mono,
                13.,
                LIGHT,
                132.,
            );
            self.g
                .centre([x + SIDE * 0.5, t + row * 0.68], "->", Mono, 13., DIM);
            self.g.fit(
                [x + SIDE * 0.5 + 21., t + row * 0.68],
                &label(&change.after),
                Mono,
                13.,
                MINT,
                129.,
            );
        }
    }
    pub(super) fn panel(&mut self) {
        let x = self.size.side;
        let h = self.size.h - TOP - BAR;
        self.g.rect(Rect(x, TOP, SIDE, h), SURFACE);
        self.g.rect(Rect(x, TOP, 1., h), LINE);
        let p = self.ed.p();
        let y = TOP + 23.;
        self.g.text([x + 18., y], "Outliner", Bold, 15., LIGHT);
        let n = self.ed.count();
        self.btn(
            Rect(x + SIDE - 47., y - 15., 30., 30.),
            C::Add,
            Icon::Plus,
            true,
        );
        self.btn(
            Rect(x + SIDE - 80., y - 15., 30., 30.),
            C::Duplicate,
            Icon::Copy,
            n > 0,
        );
        self.btn(
            Rect(x + SIDE - 113., y - 15., 30., 30.),
            C::Remove,
            Icon::Delete,
            n > 0,
        );
        let t = self.ed.page;
        let mut l = x + 15.;
        for (tab, text, w) in [
            (Tab::Shots, "Cameras", 87.),
            (Tab::Birds, "Cranes", 76.),
            (Tab::Props, "Props", 72.),
            (Tab::Route, "Route", 79.),
        ] {
            let r = Rect(l, y + 20., w, 34.);
            let high = self.area(r, C::Page(tab));
            if high {
                self.g.round(r.inset(2.), 5., HOVER);
            }
            let active = tab == t;
            self.g
                .centre(r.mid(), text, Bold, 12.75, if active { MINT } else { MID });
            if active {
                self.g
                    .rect(Rect(r.0 + 9., r.1 + r.3 - 2., r.2 - 18., 2.), MINT);
            }
            l += w;
        }
        self.g.rect(Rect(x + 1., y + 54., SIDE - 1., 1.), LINE);
        let start = top(self.ed);
        let base = y + 62.;
        for (j, i) in (start..n).take(ROWS).enumerate() {
            let s = item(t, i);
            let (ic, c, name, info) = kind(p, s);
            let r = Rect(x + 10., base + j as f32 * 30., SIDE - 20., 29.);
            let high = self.area(r, C::Select(s));
            let selected = self.ed.selected == s;
            if high || selected {
                self.g.round(r, 4., if selected { TEAL } else { HOVER });
            }
            let y = r.mid()[1];
            icon(
                &mut self.g,
                [x + 28., y],
                14.,
                if selected { c } else { MID },
                ic,
            );
            self.g.fit(
                [x + 47., y],
                &name,
                if selected { Bold } else { Text },
                13.85,
                if selected { LIGHT } else { 0xc9d3da },
                180.,
            );
            self.g.right(
                [x + SIDE - 27., y],
                &info,
                if info == "Active" { Bold } else { Text },
                12.2,
                if selected { MINT } else { DIM },
            );
        }
        if n > ROWS {
            self.g.round(
                Rect(
                    x + SIDE - 7.,
                    base + 240. * start as f32 / n as f32,
                    3.,
                    240. * ROWS as f32 / n as f32,
                ),
                1.5,
                DIM,
            );
        }
        if n == 0 {
            self.g.centre(
                [x + SIDE * 0.5, base + 76.],
                "No props in this scene",
                Text,
                14.,
                MID,
            );
            self.text_button(
                Rect(x + 92., base + 104., 160., 32.),
                C::Add,
                Icon::Plus,
                "Place a lantern",
                MINT,
            );
        }
        let y = TOP + PANEL_H;
        self.g.rect(Rect(x + 1., y, SIDE - 1., 1.), LINE);
        self.g
            .text([x + 18., y + 23.], "Inspector", Bold, 15., LIGHT);
        if n == 0 {
            self.g.text(
                [x + 18., y + 64.],
                "Choose a lamp or a step to edit.",
                Text,
                14.,
                MID,
            );
            return;
        }
        if let Selection::Shot(_) = self.ed.selected {
            self.btn(
                Rect(x + SIDE - 47., y + 8., 30., 30.),
                C::Home,
                Icon::Home,
                true,
            );
        }
        let (ic, c, title, tag) = kind(p, self.ed.selected);
        let row = Rect(x + 17., y + 45., SIDE - 34., 37.);
        self.g.round(row, 5., FIELD);
        icon(&mut self.g, [x + 36., row.mid()[1]], 16., c, ic);
        self.g
            .fit([x + 54., row.mid()[1]], &title, Bold, 14., LIGHT, 168.);
        self.g
            .right([x + SIDE - 28., row.mid()[1]], &tag, Text, 12., MID);
        let y = y + 109.;
        match self.ed.selected {
            Selection::Shot(_) => {
                let shot = p.shot().unwrap();
                self.vector(y, "Eye", &shot.eye.anchor, shot.eye.offset, F::Eye);
                self.vector(
                    y + 82.,
                    "Target",
                    &shot.target.anchor,
                    shot.target.offset,
                    F::Look,
                );
                self.label(y + 165., "Lens");
                self.label(y + 199., "Vertical FOV");
                self.number(
                    Rect(x + 190., y + 184., 137., 29.),
                    F::Fov,
                    shot.fov_y,
                    "deg",
                    MINT,
                );
                self.label(y + 235., "Roll");
                self.number(
                    Rect(x + 190., y + 220., 137., 29.),
                    F::Roll,
                    shot.roll,
                    "deg",
                    PURPLE,
                );
                if self.size.h >= 877. {
                    self.g.text(
                        [x + 18., y + 277.],
                        "Drag a value or click to type.",
                        Text,
                        12.7,
                        DIM,
                    );
                    self.g.text(
                        [x + 18., y + 299.],
                        "Drag the view to orbit. Right drag to pan.",
                        Text,
                        12.7,
                        DIM,
                    );
                }
            }
            Selection::Bird(i) | Selection::Prop(i) => {
                let is_bird = matches!(self.ed.selected, Selection::Bird(_));
                let at = if is_bird {
                    p.beacons[i].at
                } else {
                    p.props[i].at
                };
                let v = metres(at, [0; 3]);
                self.vector(y, "Position", "world", v.array(), F::Position);
                if is_bird {
                    self.label(y + 94., "First pickup");
                    let pick = self
                        .ed
                        .s
                        .track
                        .pickups
                        .iter()
                        .find(|e| e.0 == p.beacons[i].id);
                    let value = pick.map_or("Not reached".into(), |(_, t)| format!("Tick {t}"));
                    self.g.right(
                        [x + SIDE - 18., y + 94.],
                        &value,
                        Bold,
                        14.,
                        if pick.is_some() { MINT } else { GOLD },
                    );
                } else {
                    let kind = p.props[i].kind;
                    self.label(y + 94., "Type");
                    self.text_button(
                        Rect(x + 186., y + 77., 141., 34.),
                        C::Kind,
                        Icon::Down,
                        kind.name(),
                        kind.colour(),
                    );
                    let info = if kind == Kind::Stone {
                        "Collision enabled. Y is the top of the step."
                    } else {
                        "Decorative lamp. Y is the base height."
                    };
                    self.g.text([x + 18., y + 144.], info, Text, 13., MID);
                }
                self.g.text(
                    [x + 18., y + 195.],
                    "Drag the selected marker to move in XZ.",
                    Text,
                    13.,
                    DIM,
                );
                self.g.text(
                    [x + 18., y + 217.],
                    "Positions are in metres.",
                    Text,
                    13.,
                    DIM,
                );
            }
            Selection::Leg(i) => {
                let leg = &p.route[i];
                self.label(y, "Inputs");
                for (j, (label, field, value)) in [
                    ("Ticks", F::Duration, leg.ticks as f32),
                    ("Move X", F::XMove, leg.x as f32),
                    ("Move Z", F::ZMove, leg.z as f32),
                ]
                .into_iter()
                .enumerate()
                {
                    let q = y + 38. + 37. * j as f32;
                    self.label(q, label);
                    self.number(Rect(x + 190., q - 15., 137., 30.), field, value, "", BLUE);
                }
                self.label(y + 154., "Jump at start");
                let r = Rect(x + 273., y + 142., 52., 24.);
                self.area(r, C::Jump);
                self.g.round(r, 12., if leg.jump { TEAL } else { FIELD });
                self.g.circle(
                    [r.0 + if leg.jump { 39. } else { 13. }, r.mid()[1]],
                    8.,
                    if leg.jump { MINT } else { DIM },
                );
                self.g.text(
                    [x + 18., y + 208.],
                    "Use -1, 0 or 1 for each direction.",
                    Text,
                    13.,
                    DIM,
                );
                self.g.text(
                    [x + 18., y + 230.],
                    "Each input lasts 1/60 of a second.",
                    Text,
                    13.,
                    DIM,
                );
            }
        }
    }
    fn label(&mut self, y: f32, name: &str) {
        self.g.text([self.size.side + 18., y], name, Bold, 13., MID);
    }
    fn vector(&mut self, y: f32, label: &str, anchor: &str, v: [f32; 3], field: fn(usize) -> F) {
        let x = self.size.side;
        self.label(y, label);
        let link = anchor != "world";
        let r = Rect(x + 188., y - 13., 139., 26.);
        if link && self.area(r, C::Bind(label == "Eye")) {
            self.g.round(r, 4., HOVER);
        }
        self.g.right(
            [x + SIDE - 38., y],
            anchor,
            Text,
            12.9,
            if link { MINT } else { MID },
        );
        if link {
            icon(&mut self.g, [x + SIDE - 23., y], 11., MINT, Icon::Down);
        }
        for (i, (axis, tint)) in [("X", RED), ("Y", MINT), ("Z", BLUE)]
            .into_iter()
            .enumerate()
        {
            let r = Rect(x + 17. + i as f32 * 105., y + 19., 100., 30.);
            self.number(r, field(i), v[i], axis, tint);
        }
    }
    fn number(&mut self, r: Rect, f: F, value: f32, name: &str, col: u32) {
        let high = self.area(r, C::Value(f));
        let active = self.edit.filter(|(k, _)| *k == f);
        self.g.round(
            r,
            4.,
            if active.is_some() {
                MINT
            } else if high {
                0x51636a
            } else {
                LINE
            },
        );
        self.g
            .round(r.inset(1.), 3., if high { HOVER } else { BASE });
        let y = r.mid()[1];
        self.g.text([r.0 + 9., y], name, Bold, 12., col);
        let mut data = if let Some((_, s)) = active {
            format!("{s}|")
        } else if matches!(f, F::XMove | F::ZMove | F::Duration) {
            format!("{value:.0}")
        } else {
            format!("{value:.2}")
        };
        while self.g.fonts.width(&data, Mono, 13.) > r.2 - 32. && !data.is_empty() {
            data.remove(0);
        }
        self.g.right([r.0 + r.2 - 9., y], &data, Mono, 13., LIGHT);
    }
}
fn top(ed: &Editor) -> usize {
    ed.offset.min(ed.count().saturating_sub(ROWS))
}
