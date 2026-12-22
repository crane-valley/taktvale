use std::fmt::{Result, Write};
use taktvale_action::{
    crossing::{
        ownership::Handoff,
        survey::{Fix, Map, Survey},
    },
    space3::{Point, Solid},
};

type Pixel = (f64, f64);

struct Projection {
    min: Point,
    corner: Pixel,
    scale: f64,
    width: f64,
    height: f64,
}

impl Projection {
    fn fit(m: &Map) -> Self {
        let min = m.floor.min;
        let span = [0, 2].map(|i| (m.floor.max[i] - min[i]) as f64);
        let scale = (774. / span[0]).min(554. / span[1]);
        let [width, height] = span.map(|n| n * scale);
        Self {
            min,
            corner: (476. - width / 2., 508. - height / 2.),
            scale,
            width,
            height,
        }
    }

    fn project(&self, at: Point) -> Pixel {
        // Subtract in world units before scaling small offsets in distant tiles.
        let [dx, dz] = [0, 2].map(|i| (at[i] - self.min[i]) as f64 * self.scale);
        (self.corner.0 + dx, self.corner.1 + dz)
    }

    fn distance(&self, n: i64) -> f64 {
        n as f64 * self.scale
    }

    fn grid(&self, svg: &mut String, m: &Map) -> Result {
        let (x, y) = self.corner;
        let (w, h) = (self.width, self.height);
        let unit = self.distance(m.units_per_metre);
        let tile = self.distance(m.tile_size);
        write!(
            svg,
            r##"<defs>
<clipPath id="floor"><rect x="{x:.3}" y="{y:.3}" width="{w:.3}" height="{h:.3}"/></clipPath>
<pattern id="logs" width="7" height="7" patternUnits="userSpaceOnUse" patternTransform="rotate(42)"><path fill="#95633c" d="M0 0H7V7H0Z"/><path stroke="#c28a56" stroke-width="2" d="M0 0V7"/></pattern>
</defs>
<rect x="46" y="192" width="860" height="634" rx="8" fill="#e4e8d9"/>
<rect x="{x:.3}" y="{y:.3}" width="{w:.3}" height="{h:.3}" fill="#faf8ed" stroke="#829787" stroke-width="1.5"/>
"##
        )?;
        for (axis, span) in [(0, h), (2, w)] {
            let tiles = (m.floor.max[axis] - self.min[axis]) / m.tile_size;
            for n in 0..=tiles {
                let step = n as f64 * tile;
                let label = n * m.tile_size / m.units_per_metre;
                if axis == 0 {
                    write!(
                        svg,
                        r#"<text class="axis" x="{:.2}" y="{:.2}" text-anchor="middle">{label}</text>"#,
                        x + step,
                        y - 12.
                    )?;
                } else {
                    write!(
                        svg,
                        r#"<text class="axis" x="{:.2}" y="{:.2}" text-anchor="end">{label}</text>"#,
                        x - 12.,
                        y + step + 5.
                    )?;
                }
                if n > 0 && n < tiles {
                    let (a, b, dir) = if axis == 0 {
                        (x + step, y, 'v')
                    } else {
                        (x, y + step, 'h')
                    };
                    write!(
                        svg,
                        r#"<path class="line" stroke-dasharray="6 5" d="M{a:.2} {b:.2}{dir}{span:.2}"/>"#
                    )?;
                }
            }
        }
        let cols = (m.floor.max[0] - self.min[0]) / m.units_per_metre;
        let rows = (m.floor.max[2] - self.min[2]) / m.units_per_metre;
        svg.push_str(r##"<path stroke="#6e8579" stroke-opacity=".35" stroke-width="1.7" d=""##);
        for i in 1..cols {
            for j in 1..rows {
                write!(
                    svg,
                    "M{:.2} {:.2}h1.7 ",
                    x + unit * i as f64 - 0.85,
                    y + unit * j as f64
                )?;
            }
        }
        svg.push_str(r#""/><g clip-path="url(#floor)">"#);
        Ok(())
    }

    fn boundaries(&self, svg: &mut String, m: &Map, report: &Handoff) -> Result {
        let width = i64::from(report.cell_metres) * m.units_per_metre;
        let anchor = report.anchor.world();
        let origin = [anchor[0] + self.min[0], anchor[2] + self.min[2]];
        let (x, y) = self.corner;
        let edge = self.distance(width);
        svg.push_str(r##"<g id="owner-grid">"##);
        let mut marked = Vec::new();
        for (&from, &to) in report.before.residents.iter().zip(&report.after.residents) {
            if from.cell == to.cell || marked.contains(&to.cell) {
                continue;
            }
            marked.push(to.cell);
            let dx = x + self.distance(to.cell[0] * width - origin[0]);
            let dy = y + self.distance(to.cell[1] * width - origin[1]);
            write!(
                svg,
                r##"<rect x="{dx:.2}" y="{dy:.2}" width="{edge:.2}" height="{edge:.2}" fill="#57b395" fill-opacity=".26"/>"##
            )?;
        }
        for (along, axis) in [0, 2].into_iter().enumerate() {
            let offset = origin[along];
            let limit = anchor[axis] + m.floor.max[axis];
            for cell in offset.div_euclid(width) + 1..=(limit - 1).div_euclid(width) {
                let delta = self.distance(cell * width - offset);
                let (a, b, dir, span) = if axis == 0 {
                    (x + delta, y, 'v', self.height)
                } else {
                    (x, y + delta, 'h', self.width)
                };
                let crossed = report
                    .before
                    .residents
                    .iter()
                    .zip(&report.after.residents)
                    .any(|(f, t)| {
                        f.cell[along].min(t.cell[along]) < cell
                            && f.cell[along].max(t.cell[along]) >= cell
                    });
                let (ink, weight, dash) = if crossed {
                    ("#be6226", "3", "none")
                } else {
                    ("#678479", "1", "3 4")
                };
                write!(
                    svg,
                    r##"<path d="M{a:.2} {b:.2}{dir}{span:.2}" stroke="{ink}" stroke-width="{weight}" stroke-dasharray="{dash}"/>"##
                )?;
            }
        }
        svg.push_str("</g>");
        Ok(())
    }

    fn feature(
        &self,
        svg: &mut String,
        solid: Solid,
        fill: &str,
        active: bool,
        reach: i64,
    ) -> Result {
        let (x, y) = self.project(solid.min);
        let (a, b) = self.project(solid.max);
        let (w, h) = (a - x, b - y);
        if reach > 0 {
            let r = self.distance(reach);
            write!(
                svg,
                r##"<rect x="{:.3}" y="{:.3}" width="{:.3}" height="{:.3}" rx="{r:.3}" fill="none" stroke="#618376" stroke-width="1.7" stroke-dasharray="7 5"/>"##,
                x - r,
                y - r,
                w + 2. * r,
                h + 2. * r
            )?;
        }
        let style = if active {
            ""
        } else {
            r#" fill-opacity=".18" stroke-dasharray="4 3""#
        };
        write!(
            svg,
            r##"<rect id="solid-{}" x="{x:.3}" y="{y:.3}" width="{w:.3}" height="{h:.3}" fill="{fill}" stroke="#365448" stroke-width="1.5"{style}/>"##,
            solid.id
        )
    }

    fn trail(
        &self,
        svg: &mut String,
        fixes: &[Fix],
        id: &str,
        color: &str,
        width: usize,
    ) -> Result {
        let mut points = String::new();
        for at in fixes {
            let (x, y) = self.project(at.feet);
            write!(points, "{x:.3},{y:.3} ")?;
        }
        let (x, y) = self.project(fixes[0].feet);
        write!(
            svg,
            r##"<g id="{id}" stroke="{color}">
<polyline points="{points}" fill="none" stroke-width="{width}" stroke-linejoin="round" stroke-linecap="round"/>
<circle cx="{x:.2}" cy="{y:.2}" r="4.5" fill="#faf8ed" stroke-width="2.5"/></g>"##
        )
    }
}

// Keep the exact feet as small points. Offset only the number tags, including
// when all four seats occupy the same point.
fn tag(at: Pixel, occupied: &[Pixel]) -> Pixel {
    let (x, y) = at;
    let mut best = at;
    let mut clearance = -1.;
    for r in [30., 46., 66., 88.] {
        for (dx, dy) in [
            (1., -1.),
            (-1., -1.),
            (1., 1.),
            (-1., 1.),
            (0., -1.),
            (0., 1.),
            (-1., 0.),
            (1., 0.),
        ] {
            let (a, b) = (x + dx * r, y + dy * r);
            if !(66.0..=884.).contains(&a) || !(212.0..=806.).contains(&b) {
                continue;
            }
            let gap = occupied
                .iter()
                .map(|&(u, v)| (u - a) * (u - a) + (v - b) * (v - b))
                .fold(f64::MAX, f64::min);
            if gap >= 34. * 34. {
                return (a, b);
            }
            if gap > clearance {
                clearance = gap;
                best = (a, b);
            }
        }
    }
    best
}

pub(super) fn draw(
    svg: &mut String,
    s: &Survey,
    colors: &[String; 4],
    handoff: Option<&Handoff>,
) -> Result {
    let m = &s.map;
    let state = &s.state;
    let p = Projection::fit(m);
    p.grid(svg, m)?;
    if let Some(report) = handoff {
        p.boundaries(svg, m, report)?;
    }
    let mut occupied = vec![
        p.project(m.goal),
        p.project(state.creature),
        p.project(m.fox[0].feet),
    ];
    let (left, top) = p.corner;
    let tile = p.distance(m.tile_size);
    for i in 0..=(m.floor.max[0] - m.floor.min[0]) / m.tile_size {
        occupied.push((left + i as f64 * tile, top - 17.));
    }
    for i in 0..=(m.floor.max[2] - m.floor.min[2]) / m.tile_size {
        occupied.push((left - 20., top + i as f64 * tile));
    }
    occupied.extend(m.seats.iter().map(|s| p.project(s.track[0].feet)));
    if let Some(rule) = m.survival {
        let (x, y) = p.project(rule.hearth);
        let r = p.distance(rule.radius);
        let reach = p.distance(m.reach);
        let fill = if m.lit == Some(true) { ".28" } else { ".08" };
        write!(
            svg,
            r##"<circle id="heat" cx="{x:.3}" cy="{y:.3}" r="{r:.3}" stroke="#d59234" stroke-width="2" fill="#f2be50" fill-opacity="{fill}"/>
<circle id="tend" cx="{x:.3}" cy="{y:.3}" r="{reach:.3}" stroke="#945a18" stroke-width="1.6" stroke-dasharray="5 5" fill="none"/>"##
        )?;
        occupied.push((x, y));
    }
    if let Some(rule) = m.hauling {
        let (x, y) = p.project(rule.depot);
        let r = p.distance(m.reach);
        occupied.push((x, y));
        write!(
            svg,
            r##"<circle id="drop-range" cx="{x:.3}" cy="{y:.3}" r="{r:.3}" stroke="#126c83" stroke-width="1.8" stroke-dasharray="6 4" fill="none"/>"##
        )?;
    }
    let felled = state.supplies.felled_by.is_some();
    let built = state.supplies.built_by.is_some();
    p.feature(svg, m.tree, "#386851", !felled, m.reach)?;
    let load_range = if m.hauling.is_some() { m.reach } else { 0 };
    p.feature(svg, m.log, "url(#logs)", felled, load_range)?;
    p.feature(svg, m.shelter, "#52938d", built, m.reach)?;
    for solid in [m.tree, m.log, m.shelter] {
        let (a, b) = p.project(solid.min);
        let (x, y) = p.project(solid.max);
        occupied.push(((a + x) / 2., (b + y) / 2.));
    }
    for (i, seat) in m.seats.iter().enumerate() {
        p.trail(
            svg,
            &seat.track,
            &format!("seat-{}", seat.seat),
            &colors[i],
            3,
        )?;
    }
    p.trail(svg, &m.fox, "fox", "#d2631e", 4)?;
    svg.push_str("</g>");
    if let Some(rule) = m.survival {
        let (x, y) = p.project(rule.hearth);
        write!(
            svg,
            r##"<g transform="translate({x:.2} {y:.2})"><circle r="11" fill="#663c25" stroke="#fff8dd" stroke-width="2"/><path d="M0 -8Q9 3 3 6Q-9 10 -5 -4L-3 0Z" fill="#ffbe43"/></g>"##
        )?;
    }
    if let Some(rule) = m.hauling {
        let (x, y) = p.project(rule.depot);
        let mark = "M-12 -11H12V10H-12ZM0 -7V5M-6 -1L0 5L6 -1";
        write!(
            svg,
            r##"<g fill="#126c83" stroke="#fffbe1" stroke-width="2">
<path id="depot" transform="translate({x:.2} {y:.2})" d="{mark}"/>
<path transform="translate(206 162)" d="{mark}"/></g><text class="note" x="227" y="168">Depot</text>"##
        )?;
    }
    let (x, y) = p.project(m.goal);
    write!(
        svg,
        r##"<g id="goal" transform="translate({x:.2} {y:.2})"><circle r="14" fill="none" stroke="#173e31" stroke-width="2.5"/><path stroke="#173e31" stroke-width="2" d="M-19 0H-10M10 0H19M0 -19V-10M0 10V19"/></g>"##
    )?;
    let (x, y) = p.project(state.creature);
    write!(
        svg,
        r##"<path fill="#da6218" stroke="#fff" stroke-width="1.8" transform="translate({x:.2} {y:.2})" d="M0 -10 9 0 0 10 -9 0Z"/>"##
    )?;
    occupied.extend(state.players.map(|at| p.project(at)));
    let warnings = m
        .first_too_late
        .as_ref()
        .map(|d| d.at)
        .into_iter()
        .chain(m.seats.iter().filter_map(|seat| seat.first_exposure));
    for at in warnings {
        let (x, y) = p.project(at.feet);
        occupied.push((x, y));
        write!(
            svg,
            r##"<g transform="translate({x:.2} {y:.2})"><title>First loss at B{}</title><circle r="17" fill="none" stroke="#b33322" stroke-width="3" stroke-dasharray="4 3"/></g>"##,
            at.boundary
        )?;
    }
    let mut tags = String::new();
    for (i, seat) in m.seats.iter().enumerate() {
        let color = &colors[i];
        let (x, y) = p.project(state.players[i]);
        let (a, b) = tag((x, y), &occupied);
        occupied.push((a, b));
        write!(
            svg,
            r##"<path stroke="{color}" stroke-width="1.5" d="M{x:.2} {y:.2}L{a:.2} {b:.2}"/><circle cx="{x:.2}" cy="{y:.2}" r="4" fill="{color}" stroke="white"/>"##
        )?;
        write!(
            tags,
            r##"<g transform="translate({a:.2} {b:.2})"><circle r="13" fill="{color}" stroke="#fff" stroke-width="2"/><text class="small" y="5" text-anchor="middle" style="fill:#fff;font-weight:bold">{}</text></g>"##,
            seat.seat
        )?;
    }
    if let Some(receipt) = handoff {
        for &entity in &receipt.moved {
            let at = if entity == 5 {
                state.creature
            } else {
                state.players[usize::from(entity - 1)]
            };
            let (x, y) = p.project(at);
            write!(
                svg,
                r##"<circle cx="{x:.2}" cy="{y:.2}" r="12" stroke="#fffdf1" stroke-width="5" fill="none"/><circle cx="{x:.2}" cy="{y:.2}" r="12" stroke="#b65323" stroke-width="2.5" fill="none"/>"##
            )?;
        }
    }
    svg.push_str(&tags);
    svg.push_str(r##"<g transform="translate(55 864)">
<path d="M0 -8 8 0 0 8 -8 0Z" fill="#d2631e"/><text class="note" x="17" y="6">Fox</text>
<circle cx="88" r="8" stroke="#173e31" stroke-width="2" fill="none"/><text class="note" x="106" y="6">Goal</text>
<path fill="#386851" d="M177 -7H191V7H177Z"/><text class="note" x="201" y="6">Tree</text>
<path fill="url(#logs)" d="M262 -7H276V7H262Z"/><text class="note" x="286" y="6">Log</text>
<path fill="#52938d" d="M345 -7H359V7H345Z"/><text class="note" x="369" y="6">Shelter</text>
<circle cx="470" r="8" fill="#f2be50" stroke="#d59234"/><text class="note" x="488" y="6">Heat</text>
<path d="M556 0h30" stroke="#618376" stroke-width="2" stroke-dasharray="5 3"/><text class="note" x="598" y="6">Reach</text>
<circle cx="700" r="9" stroke="#b33322" stroke-dasharray="4 3" stroke-width="2" fill="none"/><text class="note" x="719" y="6">Limit hit</text></g>
"##);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use taktvale_action::crossing::{FROSTBANK, Mission};

    #[test]
    fn translated_coordinates_and_small_shapes_remain_distinct() {
        let mut map = Mission::read(FROSTBANK.as_bytes())
            .unwrap()
            .survey(0)
            .unwrap()
            .map;
        let p = Projection::fit(&map);
        let mut target = map.tree.min;
        let expected = p.project(target);
        for (i, delta) in [(0, 1_i64 << 48), (2, -(1_i64 << 48))] {
            map.floor.min[i] += delta;
            map.floor.max[i] += delta;
            target[i] += delta;
        }
        let q = Projection::fit(&map);
        assert_eq!(expected, q.project(target));
        target[0] += 1;
        assert!(q.project(target).0 > expected.0);
        assert_eq!(q.project(target).1, expected.1);
    }

    #[test]
    fn seat_tags_stay_apart_even_for_four_identical_positions() {
        for at in [
            (470., 520.),
            (89., 231.),
            (863., 785.),
            (863., 231.),
            (89., 785.),
        ] {
            let mut occupied = vec![at];
            for _ in 0..4 {
                let (x, y) = tag(at, &occupied);
                assert!((66.0..=884.).contains(&x) && (212.0..=806.).contains(&y));
                assert!(
                    occupied
                        .iter()
                        .all(|&(u, v)| (u - x) * (u - x) + (v - y) * (v - y) >= 34. * 34.)
                );
                occupied.push((x, y));
            }
        }
    }
}
