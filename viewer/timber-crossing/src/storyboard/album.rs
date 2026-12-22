//! A small overview for chat and a script-free gallery for the full frames.
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::fmt::Write;

const W: usize = 640;
const H: usize = 360;
const GAP: usize = 6;
pub struct Proof {
    pub size: [u32; 2],
    pub pixels: Vec<u8>,
    cols: usize,
    count: usize,
}

impl Proof {
    pub fn new(count: usize) -> Result<Self> {
        ensure!((1..=12).contains(&count), "Expected 1 to 12 pictures");
        let cols = match count {
            1 => 1,
            2 | 4 | 8 => 2,
            _ => 3,
        };
        let width = (W + GAP) * cols + GAP;
        let height = (H + GAP) * count.div_ceil(cols) + GAP;
        let pixels = [18, 31, 32, 255].repeat(width * height);
        Ok(Self {
            size: [width as u32, height as u32],
            pixels,
            cols,
            count,
        })
    }

    pub fn add(&mut self, i: usize, src: &[u8]) -> Result<[usize; 4]> {
        ensure!(
            i < self.count && src.len() == 4 * 2 * W * 2 * H,
            "Unexpected contact sheet tile"
        );
        let row = i / self.cols;
        let count = (self.count - row * self.cols).min(self.cols);
        let x0 = GAP + (i % self.cols) * (W + GAP) + (self.cols - count) * (W + GAP) / 2;
        let y0 = GAP + row * (H + GAP);
        let pitch = 2 * W * 4;
        for y in 0..H {
            let first = ((y + y0) * self.size[0] as usize + x0) * 4;
            let scan = &mut self.pixels[first..first + 4 * W];
            for (x, out) in scan.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let a = y * 2 * pitch + x * 8;
                for (n, c) in out[..3].iter_mut().enumerate() {
                    let p = a + n;
                    let sum = u16::from(src[p])
                        + u16::from(src[p + 4])
                        + u16::from(src[p + pitch])
                        + u16::from(src[p + pitch + 4]);
                    *c = ((sum + 2) / 4) as u8;
                }
            }
        }
        Ok([x0, y0, W, H])
    }
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn counters(state: &Value) -> Result<String> {
    let mut parts = String::new();
    if let Some(n) = state["supplies"]["timber"].as_u64() {
        write!(parts, "<span>Timber {n}</span>")?;
    }
    for (label, values) in [
        ("Carried", &state["hauling"]["carried"]),
        ("Warmth", &state["fire"]["warmth"]),
    ] {
        if let Some(seats) = values.as_array() {
            let mut line = Vec::new();
            for v in seats {
                line.push(v.as_u64().context("Expected a seat counter")?.to_string());
            }
            write!(parts, "<span>{label} {}</span>", line.join(" / "))?;
        }
    }
    Ok(parts)
}

pub fn html(board: &Value) -> Result<String> {
    let scene = escaped(board["scene"]["title"].as_str().context("Scene title")?);
    let state = match board["outcome"].as_str() {
        Some("complete") => "Complete",
        Some("partial") => "Partial take",
        Some("assignment_failed") => "Assignment stopped",
        _ => "Missed goals",
    };
    let frames = board["shots"].as_array().context("Shot list")?;
    let mut cards = String::new();
    for (i, frame) in frames.iter().enumerate() {
        let n = i + 1;
        let title = escaped(frame["title"].as_str().context("Shot title")?);
        let tick = frame["tick"].as_u64().context("Shot boundary")?;
        let mut note = String::new();
        let readings = counters(&frame["state"])?;
        if let Some(event) = frame["on"].as_str() {
            let m = &board["events"][event];
            if let Some(seat) = m["seat"].as_u64() {
                write!(note, "<span>Seat {seat}</span>")?;
            }
            if let Some(at) = m["boundary"].as_u64()
                && at != tick
            {
                write!(note, "<span>Event at {at}</span>")?;
            }
            if let Some(reason) = m["reason"].as_str() {
                write!(note, "<em>{}</em>", escaped(&reason.replace('_', " ")))?;
            }
        }
        write!(
            cards,
            r#"<figure><a href="frame-{n:02}.png"><img src="frame-{n:02}.png" alt="{title}" width="1280" height="720"></a>
<figcaption><b>{n:02}</b><strong>{title}</strong>{note}<span class="tick">Boundary {tick}</span></figcaption><div class="state">{readings}</div></figure>"#
        )?;
    }
    let count = frames.len();
    let mut problem = String::new();
    if let Some(name) = board["problem"]["name"].as_str() {
        let p = &board["problem"];
        let stage = p["stage"].as_u64().context("Stage number")?;
        let at = p["boundary"].as_u64().context("Stage boundary")?;
        let code = escaped(&p["code"].as_str().context("Stage issue")?.replace('_', " "));
        write!(
            problem,
            "<aside>Stage {stage} &middot; {} &middot; {code} at boundary {at}",
            escaped(name)
        )?;
        if let (Some(id), Some(x), Some(z)) = (
            p["seat"].as_u64(),
            p["feet"][0].as_i64(),
            p["feet"][2].as_i64(),
        ) {
            write!(problem, " &middot; Seat {id} &middot; X {x} &middot; Z {z}")?;
        }
        problem.push_str("</aside>");
    }
    let through = board["through"].as_u64().context("Recorded turns")?;
    let end = board["end"].as_u64().context("Mission length")?;
    Ok(format!(
        r#"<!doctype html>
<html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src 'self' file:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<title>{scene} / Taktvale</title><style>{}</style>
<header><div><small>TAKTVALE &nbsp; / &nbsp; STORYBOARD</small><h1>{scene}</h1></div>
<nav><a href="overview.png">Contact sheet</a><a href="board.json">Frame data</a></nav></header>
<section><strong>{state}</strong><span>{through} / {end} turns</span><span>{count} frames</span></section>
{problem}<main>{cards}</main></html>"#,
        include_str!("gallery.css")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fixed_filenames_and_escaped_labels() -> Result<()> {
        let page = html(&json!({"scene":{"title":"Paper"},"through":50,"end":100,
            "outcome":"partial","shots":[{"title":"<img src='x'> & \"me\"","tick":14,"image":"bad.png","on":"rejected"}],
            "events":{"rejected":{"seat":1,"reason":"too_far"}}}))?;
        assert!(
            !page.contains("<img src='x'")
                && !page.contains("bad.png")
                && !page.contains("<script")
        );
        for part in [
            "&lt;img",
            "&amp;",
            "&quot;me&quot;",
            "Partial take",
            "Seat 1",
            "too far",
            "frame-01.png",
            "Boundary 14",
        ] {
            assert!(page.contains(part), "{part}");
        }
        Ok(())
    }

    #[test]
    fn stalled_jobs_keep_their_location_and_rising_risk_visible() -> Result<()> {
        let page = html(&json!({"scene":{"title":"Timber"},"through":180,"end":180,
            "problem":{"stage":2,"boundary":1,"code":"empty_hands","name":"A&B","seat":1,"feet":[5,0,-4]},
            "shots":[{"title":"Camp","tick":137,"on":"exposure","state":{
                "supplies":{"timber":0},"hauling":{"carried":[0,0,4,0]},"fire":{"warmth":[0,1,2,3]}
            }}],"outcome":"assignment_failed"}))?;
        for fragment in [
            "A&amp;B",
            "X 5",
            "Z -4",
            "empty hands at boundary 1",
            "Timber 0",
            "Carried 0 / 0 / 4 / 0",
            "Warmth 0 / 1 / 2 / 3",
        ] {
            assert!(page.contains(fragment), "{fragment}");
        }
        Ok(())
    }

    #[test]
    fn tile_bounds_colour_and_opaque_background() -> Result<()> {
        assert!(Proof::new(0).is_err() && Proof::new(13).is_err());
        let mut src = [255, 70, 0, 0].repeat(4 * W * H);
        src[0] = 3;
        let mut proof = Proof::new(5)?;
        let [x, y, w, h] = proof.add(4, &src)?;
        assert!(proof.add(5, &src).is_err() && proof.add(1, &src[..4]).is_err());
        let at = 4 * (y * proof.size[0] as usize + x);
        assert_eq!(
            &proof.pixels[at - 4..at + 8],
            &[18, 31, 32, 255, 192, 70, 0, 255, 255, 70, 0, 255]
        );
        assert!(x + w < proof.size[0] as usize && y + h < proof.size[1] as usize);
        Ok(())
    }
}
