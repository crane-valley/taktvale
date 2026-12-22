//! Script-free route sheet. The same survey produces JSON with or without an SVG.
mod chart;
mod transfer;
use crate::{publish, scene::Title};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fmt::Write, path::Path};
use taktvale_action::crossing::survey::Survey;
pub(super) use transfer::handoff;

pub(super) fn report(survey: Survey, title: Title, path: Option<&Path>) -> Result<Value> {
    let drawing = path.map(|_| sheet(&survey, title)).transpose()?;
    let mut result = survey.into_report()?;
    result["survey"]["title"] = json!(title);
    with_map(result, path, drawing)
}

fn with_map(mut result: Value, path: Option<&Path>, drawing: Option<String>) -> Result<Value> {
    if let (Some(path), Some(svg)) = (path, drawing) {
        let hash = format!("{:x}", Sha256::digest(svg.as_bytes()));
        publish(path, svg.as_bytes())?;
        result["svg"] = json!({"path":path,"bytes":svg.len(),"sha256":hash});
    }
    Ok(result)
}

fn sheet(s: &Survey, title: Title) -> Result<String> {
    let m = &s.map;
    let label = title.as_str();
    let tick = m.boundary;
    let end = m.end;
    let source = m.source.to_ascii_uppercase();
    let (status, ink) = if tick < end {
        ("IN PROGRESS", "#f4d9a2")
    } else if m.unmet.is_empty() {
        ("COMPLETE", "#bfe8cd")
    } else {
        ("UNMET GOALS", "#ffb49a")
    };
    let trace = s.summary["trace_sha256"]
        .as_str()
        .and_then(|v| v.get(..16))
        .context("Missing trace digest")?;
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1440" height="960" viewBox="0 0 1440 960" role="img" aria-labelledby="title desc">
<title id="title">{label} at boundary {tick} of {end}</title>
<desc id="desc">Timber Crossing {source}. {status}. Accepted routes through boundary {tick}. East is right. South is down. Rings show geometric range.</desc>
<style>
text{{font-family:'DejaVu Sans',Arial,sans-serif;fill:#183c35;font-size:18px}}
.name{{font-family:Georgia,'DejaVu Serif',serif;font-size:42px;fill:#fff7df}}
.kicker{{font-size:14px;letter-spacing:2.5px;font-weight:bold;fill:#c2dacf}}
.mono,.number,.axis,.small{{font-family:'DejaVu Sans Mono',Consolas,monospace}}
.mono{{font-size:18px}}
.number{{font-size:27px;fill:#fff7df}}
.title{{font-size:17px;font-weight:bold;letter-spacing:1.6px}}
.body{{font-size:18px}}
.note{{font-size:16px;fill:#50655d}}
.axis{{font-size:14px;fill:#46645a}}
.small{{font-size:15px}}
.line{{fill:none;stroke:#175442;stroke-width:1;stroke-opacity:.24}}
</style>
<path fill="#f7f3e7" d="M0 0H1440V960H0Z"/>
<path fill="#113e37" d="M0 0H1440V122H0Z"/>
<path d="M75 19 53 57H64L44 85H70V99H80V85H106L86 57H97Z" fill="#f3c17f"/>
<path d="M75 39V86M61 68 75 80 89 68M67 52 75 60 83 52" stroke="#113e37" stroke-width="3" fill="none"/>
<text class="kicker" x="134" y="39">TAKTVALE   /   ROUTE SURVEY</text>
<text class="name" x="132" y="91">{label}</text>
<text class="kicker" x="965" y="44">{source}   /   BOUNDARY</text>
<text class="number" x="965" y="86">{tick:04} / {end:04}</text>
<rect x="1202" y="38" width="192" height="48" rx="24" fill="{ink}"/>
<text class="title" x="1298" y="68" text-anchor="middle">{status}</text>
<path class="line" d="M934 155V875 M962 369H1394 M962 567H1394"/>
<text class="title" x="46" y="168">FIELD MAP</text>
<text class="axis" x="906" y="168" text-anchor="end">LOCAL METRES   /   +X EAST   +Z SOUTH</text>
"##
    );
    let colors = crate::figures::coat_colors().map(|c| format!("#{c:06x}"));
    chart::draw(&mut svg, s, &colors, None)?;
    sidebar(&mut svg, s, &colors)?;
    write!(
        svg,
        r##"<path fill="#143f38" d="M0 902H1440V960H0Z"/>
<text class="small" x="46" y="937" style="fill:#f6f0dc">TRACE   {trace}</text>
<text class="small" x="1394" y="937" text-anchor="end" style="fill:#d6ebdc">INPUT TURNS USED   {tick} / {}</text>
</svg>
"##,
        m.available
    )?;
    Ok(svg)
}

fn sidebar(svg: &mut String, s: &Survey, colors: &[String; 4]) -> std::fmt::Result {
    let m = &s.map;
    let state = &s.state;
    let arrival = m.first_arrival_boundary.map_or_else(
        || {
            if m.first_too_late.is_some() {
                "Out of time"
            } else {
                "En route"
            }
            .to_owned()
        },
        |at| format!("Arrived at B{at}"),
    );
    let remaining = m.turns_left;
    let minimum = m.minimum_moves;
    let goals = if m.unmet.is_empty() {
        "All goals met".to_owned()
    } else {
        format!("Open goals    {}", m.unmet.join(", "))
    };
    write!(
        svg,
        r##"<text class="title" x="966" y="169">FOX ROUTE</text>
<text class="mono" x="1394" y="169" text-anchor="end">{arrival}</text>
<text class="body" x="966" y="213">Turns left</text><text class="mono" x="1394" y="213" text-anchor="end">{remaining}</text>
<text class="body" x="966" y="247">Minimum moves</text><text class="mono" x="1394" y="247" text-anchor="end">{minimum}</text>
"##
    )?;
    if let Some(late) = &m.first_too_late {
        write!(
            svg,
            r##"<rect x="961" y="265" width="434" height="39" rx="5" fill="#f6d4c3"/>
<text class="small" x="974" y="290" style="fill:#8a301a">B{}   AT LEAST {} MOVES / {} LEFT</text>
"##,
            late.at.boundary, late.minimum_moves, late.turns_left
        )?;
    } else {
        svg.push_str(r#"<text class="note" x="966" y="289">Lower bound ignores obstacles and search.</text>"#);
    }
    let seat = |who: Option<u8>| who.map_or_else(|| "Open".to_owned(), |i| format!("P{i}"));
    let timber = state.supplies.timber;
    let stock = match state.hauling {
        Some(load) => format!("Log {} / Depot {timber}", load.at_log),
        None => format!("{timber} timber left"),
    };
    let fell = seat(state.supplies.felled_by);
    let built = seat(state.supplies.built_by);
    write!(
        svg,
        r#"<text class="note" x="966" y="337">{goals}</text>
<text class="title" x="966" y="410">CAMP</text>
<text class="mono" x="1394" y="410" text-anchor="end">{stock}</text>
<text class="body" x="966" y="450">Fell (+{})</text><text class="mono" x="1394" y="450" text-anchor="end">{fell}</text>
<text class="body" x="966" y="485">Build (-{})</text><text class="mono" x="1394" y="485" text-anchor="end">{built}</text>
"#,
        m.harvest, m.cost
    )?;
    if let (Some(fire), Some(rule)) = (state.fire, m.survival) {
        let heat = if m.lit == Some(true) {
            format!("Lit until B{}", fire.burn_until)
        } else {
            "Out".to_string()
        };
        write!(
            svg,
            r#"<text class="body" x="966" y="526">Hearth ({:.2} m)</text><text class="mono" x="1394" y="526" text-anchor="end">{heat}</text>"#,
            rule.radius as f64 / m.units_per_metre as f64
        )?;
    } else {
        svg.push_str(r#"<text class="note" x="966" y="526">No hearth in this plan</text>"#);
    }
    svg.push_str(
        r#"<text class="title" x="966" y="607">PARTY</text>
<text class="axis" x="1394" y="607" text-anchor="end">RANGE AT THIS BOUNDARY</text>
<g text-anchor="middle">"#,
    );
    let hauling = state.hauling.is_some();
    let (fell, build, tend, heat, warm_x, cold_x) = if hauling {
        (1022, 1150, 1196, 1237, 1320, 1371)
    } else {
        (1048, 1104, 1160, 1216, 1291, 1369)
    };
    let (pickup, depot, load) = (1063, 1104, 1278);
    let warm_label = if hauling { "Warm" } else { "Warmth" };
    write!(
        svg,
        r#"
<text class="axis" x="{fell}" y="647">Fell</text><text class="axis" x="{build}" y="647">Build</text>
<text class="axis" x="{tend}" y="647">Tend</text><text class="axis" x="{heat}" y="647">Heat</text>
<text class="axis" x="{warm_x}" y="647">{warm_label}</text><text class="axis" x="{cold_x}" y="647">Cold</text>"#
    )?;
    if hauling {
        write!(
            svg,
            r#"
<text class="axis" x="{pickup}" y="647">Pick</text><text class="axis" x="{depot}" y="647">Drop</text>
<text class="axis" x="{load}" y="647">Load</text>"#
        )?;
    }
    for (i, seat) in m.seats.iter().enumerate() {
        let y = 678 + i * 41;
        let color = &colors[i];
        let n = seat.seat;
        write!(
            svg,
            r##"<circle cx="984" cy="{y}" r="14" fill="{color}"/><text class="small" x="984" y="{}" style="fill:#fff;font-weight:bold">{n}</text>"##,
            y + 5
        )?;
        let freight = hauling.then_some([
            (pickup, seat.pickup_in_range),
            (depot, seat.deposit_in_range),
        ]);
        for (x, inside) in [
            (fell, Some(seat.fell_in_range)),
            (build, Some(seat.build_in_range)),
            (tend, seat.tend_in_range),
            (heat, seat.inside_heat_radius),
        ]
        .into_iter()
        .chain(freight.into_iter().flatten())
        {
            match inside {
                Some(value) => {
                    let fill = if value { "#185c4c" } else { "none" };
                    write!(
                        svg,
                        r##"<circle cx="{x}" cy="{y}" r="6" fill="{fill}" stroke="#367464" stroke-width="1.5"/>"##
                    )?;
                }
                None => write!(svg, r#"<text class="axis" x="{x}" y="{}">-</text>"#, y + 5)?,
            }
        }
        let warmth = match (state.fire, m.survival) {
            (Some(f), Some(_)) if hauling => f.warmth[i].to_string(),
            (Some(f), Some(r)) => format!("{}/{}", f.warmth[i], r.warmth_max),
            _ => "-".into(),
        };
        let cold = seat
            .first_exposure
            .map_or_else(|| "-".into(), |at| format!("B{}", at.boundary));
        if let Some(stock) = state.hauling {
            write!(
                svg,
                r#"<text class="small" x="{load}" y="{}">{}</text>"#,
                y + 5,
                stock.carried[i]
            )?;
        }
        write!(
            svg,
            r#"<text class="small" x="{warm_x}" y="{}">{warmth}</text><text class="small" x="{cold_x}" y="{}">{cold}</text>"#,
            y + 5,
            y + 5
        )?;
    }
    svg.push_str(r#"</g><text class="note" x="966" y="850">Filled dots show distance only.</text><text class="note" x="966" y="876">Cold marks the first loss of all warmth.</text>"#);
    Ok(())
}
