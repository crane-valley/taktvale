//! Portable, script-free review pages for verified captures.
use crate::{digest, experiment::Subject, id};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::{
    ffi::{OsStr, OsString},
    fmt::Write as _,
    fs::File,
    io::Write as _,
    path::Path,
};

const MAX_FRAMES: usize = 120;
const MAX_PIXELS: u64 = 1280 * 720 * MAX_FRAMES as u64;
const DETAIL: u32 = 49;

#[derive(Clone, Copy, serde::Serialize)]
pub(super) struct Labels<'a>([&'a str; 2]);

impl<'a> Labels<'a> {
    pub(super) fn parse(args: &'a [OsString]) -> Result<Self> {
        fn label(input: &OsStr) -> Result<&str> {
            let text = input.to_str().context("Expected a UTF-8 label")?;
            ensure!(
                text.trim() == text
                    && (1..=24).contains(&text.chars().count())
                    && text
                        .chars()
                        .all(|c| c.is_alphanumeric() || " -+()._/".contains(c)),
                "Use 1 to 24 letters, digits, internal spaces or -+()._/ for each label"
            );
            Ok(text)
        }
        match args {
            [] => Ok(Self(["Base", "Other"])),
            [a, b] => Ok(Self([label(a)?, label(b)?])),
            _ => anyhow::bail!("Provide both comparison labels or omit them"),
        }
    }
}

pub(super) fn check_size([w, h]: [u32; 2], count: usize) -> Result<()> {
    ensure!(
        (1..=MAX_FRAMES).contains(&count)
            && u64::from(w) * u64::from(h) <= MAX_PIXELS / count as u64,
        "A gallery accepts up to {MAX_FRAMES} frames and {MAX_PIXELS} pixels per side. Capture a shorter clip or use an image comparison."
    );
    Ok(())
}

#[derive(Deserialize)]
struct Point {
    x: u32,
    y: u32,
    max_delta: u8,
    base_rgb: [u8; 3],
    other_rgb: [u8; 3],
}

#[derive(Deserialize)]
struct Codes {
    mae: f64,
    p99: u8,
}

#[derive(Deserialize)]
struct Summary {
    absolute_rgb: Codes,
    differing_pixel_fraction: f64,
    pixels_over_24: u64,
}

#[derive(Deserialize)]
struct Row<'a> {
    camera: &'a str,
    tick: u32,
    metrics: Summary,
    peak_pixel: Option<Point>,
}

pub(super) fn manifest(count: usize, worst: usize, labels: Labels<'_>) -> Value {
    let pages: Vec<_> = (0..count)
        .map(|i| {
            serde_json::json!({
                "index":i,"html":page(i,worst),
                "base":format!("a-{i:04}.png"),"other":format!("b-{i:04}.png"),
                "difference":format!("delta-{i:04}.png")
            })
        })
        .collect();
    serde_json::json!({"entry":"index.html","initial_frame":worst,"frames":count,
        "index_base":0,"labels":labels,"pages":pages})
}

fn page(i: usize, worst: usize) -> String {
    if i == worst {
        "index.html".into()
    } else {
        format!("view-{i:04}.html")
    }
}

fn sparkline(rows: &[Row<'_>], current: usize, worst: usize) -> String {
    let max = rows[worst].metrics.absolute_rgb.mae;
    let mut chart = String::new();
    for (i, row) in rows.iter().enumerate() {
        let mean = row.metrics.absolute_rgb.mae;
        let height = if max > 0. { 100. * mean / max } else { 0. };
        let title = format!(
            "Frame {} · {} · tick {} · MAE {:.5}",
            i + 1,
            row.camera,
            row.tick,
            mean
        );
        write!(chart, r#"<a href="{}" aria-label="{title}" title="{title}" aria-current="{}"><span style="height:{height:.3}%"></span></a>"#,page(i,worst),if i==current{"page"} else {"false"}).unwrap();
    }
    chart
}

fn crop(value: u32, limit: u32) -> (u32, u32) {
    let start = value.saturating_sub(DETAIL / 2).min(limit - DETAIL);
    (start, value - start)
}

fn inspection(i: usize, [w, h]: [u32; 2], point: Option<&Point>) -> String {
    let Some(p) = point else {
        return String::from(
            r#"<div class="match"><span aria-hidden="true">✓</span><strong>Exact match</strong><p>All decoded RGB values agree in this frame.</p></div>"#,
        );
    };
    let (x, dx) = crop(p.x, w);
    let (y, dy) = crop(p.y, h);
    let percent = |n: f64| 100. * n / f64::from(DETAIL);
    let style = format!(
        "--img-w:{:.6}%;--img-x:-{:.6}%;--img-y:-{:.6}%;--x:{:.6}%;--y:{:.6}%",
        percent(w.into()),
        percent(x.into()),
        percent(y.into()),
        percent(f64::from(dx) + 0.5),
        percent(f64::from(dy) + 0.5)
    );
    let mut s = format!(
        r#"<h2>Largest difference <strong>Δ {}</strong></h2><div class="samples" style="{style}">"#,
        p.max_delta
    );
    for (side, [r, g, b]) in [("a", p.base_rgb), ("b", p.other_rgb)] {
        write!(s,r#"<a href="{side}-{i:04}.png" title="Open full image"><div class="crop"><img src="{side}-{i:04}.png" alt="Detail {side}"></div>
<span class="code"><b>{side}</b><i style="background:rgb({r},{g},{b})"></i>{r}, {g}, {b}</span></a>"#).unwrap();
    }
    write!(
        s,
        r#"</div><p class="coord">Pixel ({}, {}) · {} × {} crop</p>"#,
        p.x, p.y, DETAIL, DETAIL
    )
    .unwrap();
    s
}

fn arrow(previous: bool, here: usize, rows: usize, worst: usize) -> String {
    let (step, label, next) = if previous {
        ("←", "Previous frame", here.checked_sub(1))
    } else {
        ("→", "Next frame", (here + 1 < rows).then_some(here + 1))
    };
    match next {
        Some(j) => format!(
            r#"<a href="{}" aria-label="{label}" title="{label}">{step}</a>"#,
            page(j, worst)
        ),
        None => format!(r#"<span aria-disabled="true">{step}</span>"#),
    }
}

pub(super) fn publish(
    dir: &Path,
    report: &Value,
    size: [u32; 2],
    worst: usize,
    subject: Subject,
    Labels([base_label, other_label]): Labels<'_>,
) -> Result<()> {
    let rows: Vec<Row<'_>> = Deserialize::deserialize(&report["frames"])?;
    let [width, height] = size;
    check_size(size, rows.len())?;
    ensure!(
        width >= DETAIL && height >= DETAIL && worst < rows.len(),
        "Invalid image selection"
    );
    for row in &rows {
        ensure!(
            id(row.camera)
                && row
                    .peak_pixel
                    .as_ref()
                    .is_none_or(|p| p.x < width && p.y < height),
            "Invalid gallery frame"
        );
    }
    let (kind, evidence, key) = match subject {
        Subject::Pack => ("Pack", "Pack directories", "directory_sha256"),
        Subject::Renderer => ("Renderer", "Executables", "binary"),
    };
    let short =
        |side: &str| -> Result<&str> { Ok(&digest(&report["provenance"][side][key])?[..12]) };
    let first = short("base")?;
    let second = short("other")?;
    let total = rows.len();
    let mut css = File::create_new(dir.join("gallery.css"))?;
    css.write_all(include_bytes!("gallery.css"))?;
    css.flush()?;
    // Publish the entry point after every page it links to is on disk.
    for i in (0..total).filter(|&i| i != worst).chain([worst]) {
        let row = &rows[i];
        let mut name = row.camera.replace('-', " ");
        name[..1].make_ascii_uppercase();
        let metrics = &row.metrics;
        let (pin, toggle, marker) = match &row.peak_pixel {
            Some(point) => (
                r#"<input type="checkbox" id="pin">"#,
                r#"<label for="pin" title="Locate the largest difference">Locate</label>"#,
                format!(
                    r#"<span class="pin" style="left:{:.6}%;top:{:.6}%"></span>"#,
                    (f64::from(point.x) + 0.5) * 100. / f64::from(width),
                    (f64::from(point.y) + 0.5) * 100. / f64::from(height)
                ),
            ),
            None => ("", "", String::new()),
        };
        let html = format!(
            include_str!("gallery.html"),
            index = i + 1,
            tick = row.tick,
            chart = sparkline(&rows, i, worst),
            previous = arrow(true, i, total, worst),
            next = arrow(false, i, total, worst),
            detail = inspection(i, size, row.peak_pixel.as_ref()),
            mean = metrics.absolute_rgb.mae,
            p99 = metrics.absolute_rgb.p99,
            changed = 100. * metrics.differing_pixel_fraction,
            outliers = metrics.pixels_over_24,
            maximum = worst + 1,
            frame = format_args!("{i:04}"),
            name = name,
            kind = kind,
            evidence = evidence,
            base_label = base_label,
            other_label = other_label,
            pin = pin,
            toggle = toggle,
            marker = marker,
            width = width,
            height = height,
            first = first,
            second = second,
            total = total
        );
        let mut file = File::create_new(dir.join(page(i, worst)))?;
        file.write_all(html.as_bytes())
            .with_context(|| format!("Writing comparison page {i}"))?;
        file.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    #[test]
    fn size_limits_cover_a_4k_album_and_reject_long_clips() {
        for (size, count) in [
            ([1280, 720], 120),
            ([1920, 1080], 53),
            ([2560, 1440], 30),
            ([3840, 2160], 13),
        ] {
            check_size(size, count).unwrap();
            assert!(check_size(size, count + 1).is_err());
        }
        assert!(check_size([1280, 720], 0).is_err());
    }

    #[test]
    fn labels_stay_out_of_markup() {
        assert_eq!(Labels::parse(&[]).unwrap().0, ["Base", "Other"]);
        let pair = ["Flat BC5".into(), "Outline (A/B)".into()];
        assert_eq!(
            Labels::parse(&pair).unwrap().0,
            ["Flat BC5", "Outline (A/B)"]
        );
        assert!(Labels::parse(&pair[..1]).is_err());
        for name in [
            "",
            " ",
            "bad\nline",
            "<img>",
            "bad&value",
            "'",
            "\"",
            "1234567890123456789012345",
        ] {
            assert!(Labels::parse(&["OK".into(), name.into()]).is_err());
        }
    }

    #[test]
    fn marker_stays_on_the_peak_when_the_detail_hits_an_edge() {
        for w in [49, 720, 1280, 3840] {
            for i in 0..w {
                let (origin, delta) = crop(i, w);
                assert_eq!(origin + delta, i);
                assert!(origin + DETAIL <= w && delta < DETAIL);
                if i >= DETAIL / 2 && i < w - DETAIL / 2 {
                    assert_eq!(delta, DETAIL / 2);
                }
            }
        }
    }

    #[test]
    fn the_largest_mean_opens_first_and_neighbors_link_back() -> Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "taktvale-compare-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&dir)?;
        let frame = json!({"camera":"high-pool","tick":12,"metrics":{"absolute_rgb":{"mae":0.0,"p99":0},
            "differing_pixel_fraction":0.0,"pixels_over_24":0},"peak_pixel":null});
        let mut r = json!({
            "frames":[frame,frame,frame],
            "provenance":{"base":{"binary":"a".repeat(64),"directory_sha256":"b".repeat(64),"adapter":"<input>"},
                "other":{"binary":"c".repeat(64),"directory_sha256":"d".repeat(64)}}
        });
        let labels = Labels::parse(&[])?;
        publish(&dir, &r, [1280, 720], 0, Subject::Renderer, labels)?;
        let html = fs::read_to_string(dir.join("index.html"))?;
        assert!(html.contains("Exact match") && html.contains("aaaaaaaaaaaa"));
        assert!(!html.contains("NaN") && !html.contains("<input>") && !html.contains("<script"));
        assert!(!html.contains("for=\"pin\""));
        assert!(publish(&dir, &r, [1280, 720], 0, Subject::Renderer, labels).is_err());

        let sub = dir.join("pair");
        fs::create_dir(&sub)?;
        r["frames"][1]["metrics"]["absolute_rgb"]["mae"] = json!(1.);
        r["frames"][1]["peak_pixel"] =
            json!({"x":1279,"y":0,"max_delta":43,"base_rgb":[43,6,20],"other_rgb":[0,0,0]});
        let links = manifest(3, 1, labels);
        assert_eq!(links["pages"][1]["html"], "index.html");
        assert_eq!(links["pages"][2]["difference"], "delta-0002.png");
        let mut bad = r.clone();
        bad["frames"][2]["camera"] = json!("bad<script>");
        assert!(publish(&sub, &bad, [1280, 720], 1, Subject::Pack, labels).is_err());
        assert!(!sub.join("index.html").exists());
        publish(&sub, &r, [1280, 720], 1, Subject::Pack, labels)?;
        let html = fs::read_to_string(sub.join("index.html"))?;
        for marker in [
            "bbbbbbbbbbbb",
            "dddddddddddd",
            "High pool",
            "view-0000.html",
            "view-0002.html",
            "Pixel (1279, 0)",
            "for=\"pin\"",
            "delta-0001.png",
        ] {
            assert!(html.contains(marker), "{marker}");
        }
        assert!(!html.contains("aaaaaaaaaaaa") && !html.contains("view-0001.html"));
        for i in [0, 2] {
            let sibling = fs::read_to_string(sub.join(page(i, 1)))?;
            assert!(sibling.contains("href=\"index.html\" aria-label="));
        }
        for (folder, worst) in [(&dir, 0), (&sub, 1)] {
            for i in 0..3 {
                fs::remove_file(folder.join(page(i, worst)))?;
            }
            fs::remove_file(folder.join("gallery.css"))?;
        }
        fs::remove_dir(sub)?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}
