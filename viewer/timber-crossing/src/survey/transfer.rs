//! A receipt for one input. Map geometry comes from the accepted route after that input.
use super::{chart, with_map};
use crate::{Source, input, scene::Title};
use anyhow::{Result, ensure};
use serde_json::Value;
use std::{fmt::Write, path::Path};
use taktvale_action::crossing::{
    ownership::{Handoff, MAX_CONFIG, PLACEMENT, Trial},
    survey::Survey,
};

pub(crate) fn handoff(
    source: Source,
    tick: u32,
    title: Title,
    placement: Option<&Path>,
    dest: Option<&Path>,
) -> Result<Value> {
    let config = placement.map(|p| input(p, MAX_CONFIG)).transpose()?;
    let cfg = config.as_deref().unwrap_or(PLACEMENT);
    let map = dest
        .map(|_| match &source {
            Source::Plan(p) => p.survey(tick + 1),
            Source::Recording(t) => t.survey(tick + 1),
        })
        .transpose()?;
    let trial = match source {
        Source::Plan(p) => Trial::from_guide(*p, cfg)?,
        Source::Recording(t) => Trial::from_take(*t, cfg)?,
    };
    let report = trial.handoff(tick)?;
    let drawing = map
        .as_ref()
        .map(|survey| sheet(survey, title, &report))
        .transpose()?;
    with_map(serde_json::to_value(report)?, dest, drawing)
}

fn sheet(s: &Survey, title: Title, r: &Handoff) -> Result<String> {
    ensure!(
        s.map.boundary == r.after.boundary && s.summary["trace_sha256"] == r.crossing_trace,
        "Transfer and map disagree"
    );
    let label = title.as_str();
    let source = s.map.source.to_ascii_uppercase();
    let tick = r.input;
    let boundary = r.after.boundary;
    let time = &r.after.world_tick;
    let metres = r.cell_metres;
    let moved = r.moved.len();
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1760" height="960" viewBox="0 0 1760 960" role="img" aria-labelledby="title desc">
<title id="title">{label} / Input {tick} / Boundary {boundary}</title>
<desc id="desc">Timber Crossing {source}. {moved} changed cells. Orange rings mark the new positions. The green tint marks receiving cells. World time after this input is {time}.</desc>
<style>
text{{font-family:'DejaVu Sans',Arial,sans-serif;fill:#183c35;font-size:18px}}
.name{{font-family:Georgia,'DejaVu Serif',serif;font-size:42px;fill:#fff7df}}
.kicker{{font-size:14px;letter-spacing:2.5px;font-weight:bold;fill:#c2dacf}}
.mono,.number,.axis,.small{{font-family:'DejaVu Sans Mono',Consolas,monospace}}
.mono{{font-size:18px}}
.number{{font-size:26px;fill:#fff7df}}
.title{{font-size:17px;font-weight:bold;letter-spacing:1.6px}}
.note{{font-size:16px;fill:#50655d}}
.axis{{font-size:14px;fill:#46645a}}
.small{{font-size:15px}}
.line{{fill:none;stroke:#175442;stroke-width:1;stroke-opacity:.24}}
</style>
<path fill="#f7f3e7" d="M0 0H1760V960H0Z"/>
<path fill="#113e37" d="M0 0H1760V122H0Z"/>
<path d="M75 19 53 57H64L44 85H70V99H80V85H106L86 57H97Z" fill="#f3c17f"/>
<path d="M75 39V86M61 68 75 80 89 68M67 52 75 60 83 52" stroke="#113e37" stroke-width="3" fill="none"/>
<text class="kicker" x="134" y="39">TAKTVALE   /   CELL TRANSFERS   /   {source}</text>
<text class="name" x="132" y="91">{label}</text>
<text class="kicker" x="966" y="43">INPUT</text><text class="number" x="966" y="85">{tick:04}</text>
<text class="kicker" x="1120" y="43">BOUNDARY</text><text class="number" x="1120" y="85">{boundary:04}</text>
<text class="kicker" x="1340" y="43">WORLD TICK</text><text class="number" x="1340" y="85">{time}</text>
<path class="line" d="M934 155V878 M46 895H1714"/>
<text class="title" x="46" y="168">FIELD MAP</text>
<text class="axis" x="906" y="168" text-anchor="end">{metres} m CELLS   /   +X EAST   +Z SOUTH</text>
<text class="title" x="966" y="168">RESIDENTS</text>
<text class="axis" x="1714" y="168" text-anchor="end">{moved} OF 5 CHANGED CELLS</text>
<text class="axis" x="976" y="211">ID</text><text class="axis" x="1050" y="211">CELL X, Z</text>
<text class="axis" x="1340" y="211">GEN.</text><text class="axis" x="1440" y="211">LOG</text>
<text class="axis" x="1560" y="211">TIMBER IDS</text>
"##
    );
    let colors = crate::figures::coat_colors().map(|c| format!("#{c:06x}"));
    chart::draw(&mut svg, s, &colors, Some(r))?;
    residents(&mut svg, r, &colors)?;
    stock(&mut svg, r)?;
    let tip = &r.after.tip[..16];
    let trace = &r.crossing_trace[..16];
    write!(
        svg,
        r##"<circle cx="56" cy="928" r="9" fill="none" stroke="#b65323" stroke-width="3"/>
<text class="note" x="78" y="934">Changed cell</text>
<path d="M245 928h32" stroke="#be6226" stroke-width="3"/><text class="note" x="290" y="934">Crossed edge</text>
<path d="M478 919h20v18h-20Z" fill="#57b395" fill-opacity=".45"/><text class="note" x="512" y="934">Receiving cell</text>
<text class="axis" x="966" y="934">TRANSFER   {tip}</text><text class="axis" x="1714" y="934" text-anchor="end">TRACE   {trace}</text></svg>
"##
    )?;
    Ok(svg)
}

fn residents(svg: &mut String, r: &Handoff, colors: &[String; 4]) -> std::fmt::Result {
    for (i, (from, to)) in r
        .before
        .residents
        .iter()
        .zip(&r.after.residents)
        .enumerate()
    {
        let y = 224 + 70 * i;
        let (fill, ink) = if from.cell == to.cell {
            ("#eeeadd", "#46645a")
        } else {
            ("#d6ebda", "#9e461b")
        };
        let color = colors.get(i).map(String::as_str).unwrap_or("#b95513");
        let id = if i == 4 {
            "FOX".into()
        } else {
            to.entity.to_string()
        };
        write!(
            svg,
            r##"<g transform="translate(966 {y})"><rect width="748" height="66" rx="6" fill="{fill}"/>
<circle cx="28" cy="33" r="21" fill="{color}"/><text class="small" x="28" y="38" text-anchor="middle" style="fill:white;font-weight:bold">{id}</text>"##
        )?;
        for (at, who, side) in [(24, from, "-"), (50, to, "+")] {
            let [x, z] = who.cell;
            let generation = who.generation;
            let (log, ids) = who
                .bundle
                .map(|b| {
                    let last = u32::from(b.first) + u32::from(b.count) - 1;
                    (
                        b.log.to_string(),
                        if b.count == 1 {
                            b.first.to_string()
                        } else {
                            format!("{} to {last}", b.first)
                        },
                    )
                })
                .unwrap_or_else(|| ("-".into(), "-".into()));
            write!(
                svg,
                r##"<g transform="translate(0 {at})"><text class="small" x="63" style="fill:{ink};font-weight:bold">{side}</text>
<text class="small" x="84">{x}, {z}</text><text class="small" x="374">{generation}</text>
<text class="small" x="474">{log}</text><text class="small" x="594">{ids}</text></g>"##
            )?;
        }
        svg.push_str("</g>");
    }
    Ok(())
}

fn stock(svg: &mut String, r: &Handoff) -> std::fmt::Result {
    svg.push_str(
        r##"<text class="axis" x="966" y="595">- BEFORE    + AFTER</text>
<text class="title" x="966" y="641">TIMBER BALANCE</text>"##,
    );
    let a = &r.after;
    let t = a.timber;
    for (i, (key, count)) in [
        ("AT LOG", u32::from(t.at_log)),
        ("CARRIED", a.carried),
        ("IN STOCK", t.available.into()),
        ("BUILT", t.building.into()),
        ("FUEL", t.fuel.into()),
        ("HARVEST", t.harvested.into()),
    ]
    .into_iter()
    .enumerate()
    {
        let x = 966 + 126 * i;
        let fill = if i == 5 { "#f3d49c" } else { "#e3e5d6" };
        write!(
            svg,
            r##"<g transform="translate({x} 659)"><rect width="118" height="80" rx="6" fill="{fill}"/>
<text class="axis" x="59" y="26" text-anchor="middle">{key}</text><text class="mono" x="59" y="60" text-anchor="middle" style="font-weight:bold;font-size:23px">{count}</text></g>"##
        )?;
    }
    let index = &r.index;
    write!(
        svg,
        r##"<text class="title" x="966" y="785">RECORDING</text><text class="axis" x="1714" y="785" text-anchor="end">{} INPUTS   /   {} TRANSFERS   /   {} LOADED</text>"##,
        r.end, index.transfers, index.loaded_transfers
    )?;
    for (i, (name, tick)) in [
        ("FIRST", index.first),
        ("FIRST LOADED", index.first_loaded),
        ("PREVIOUS", index.previous),
        ("NEXT", index.next),
    ]
    .into_iter()
    .enumerate()
    {
        let at = tick
            .map(|n| format!("{n:04}"))
            .unwrap_or_else(|| "----".into());
        let x = 966 + 190 * i;
        write!(
            svg,
            r##"<g transform="translate({x} 807)"><path class="line" d="M0 0h178"/><text class="axis" y="25">{name}</text><text class="mono" y="61" style="font-weight:bold;font-size:23px">{at}</text></g>"##
        )?;
    }
    Ok(())
}
