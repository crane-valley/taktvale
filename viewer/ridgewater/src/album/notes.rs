use super::*;
use std::fmt::Write;

pub(crate) fn markdown(film: &Recording, script: &Script, rows: &[Value]) -> Result<String> {
    let summary = film.summary();
    let mut report = format!(
        "# Ridgewater field notes\n\nTraveler {} · {} × {} · {} views\n\n[Camera](camera.json) · [Observation](route.rwv) · [Manifest](manifest.json)\n\nView history `{}`\n",
        film.slot() + 1,
        script.size[0],
        script.size[1],
        script.cues.len(),
        summary["history_sha256"].as_str().unwrap()
    );
    for (i, (cue, row)) in script.cues.iter().zip(rows).enumerate() {
        let name = image_name(i, cue.tick);
        let who = &row["subject"];
        let kind = who["kind"].as_str().unwrap();
        let motion = who["motion"].as_str().unwrap();
        writeln!(
            report,
            "\n## View {} · tick {}\n\n{} {} · {} · XZ `{}`\n\n![{} at tick {}]({name})",
            i + 1,
            cue.tick,
            kind,
            cue.subject,
            motion,
            who["at"],
            kind,
            cue.tick
        )?;
    }
    Ok(report)
}

// Keep all links and content local. Only insert names from the engine's
// enumerations and numbers from validated observations into the document.
pub(crate) fn folio(film: &Recording, script: &Script, rows: &[Value]) -> Result<String> {
    let mut page = format!(
        r##"<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src 'self' file:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Ridgewater · Field notes</title>
<style>{}</style></head>
<body><header><div class="mast"><b>Taktvale</b><span>Field notes / {:02}</span></div>
<h1>Ridgewater</h1>
<div class="details"><span>Traveler {} &nbsp; / &nbsp; {} confirmed views</span><span>{} × {} &nbsp; / &nbsp; {} photographs</span></div></header>
<main>"##,
        include_str!("field.css").replace("\r\n", "\n"),
        film.slot() + 1,
        film.slot() + 1,
        film.views().len(),
        script.size[0],
        script.size[1],
        rows.len()
    );
    for (i, (cue, row)) in script.cues.iter().zip(rows).enumerate() {
        let name = image_name(i, cue.tick);
        let n = i + 1;
        let kind = row["subject"]["kind"].as_str().context("Subject kind")?;
        let motion = row["subject"]["motion"]
            .as_str()
            .context("Subject motion")?;
        let id = cue.subject;
        let tick = cue.tick;
        let fov = cue.fov_y;
        writeln!(
            page,
            r#"<figure><a href="{name}"><img src="{name}" width="{}" height="{}" alt="{kind}, {motion}, tick {tick}"></a>
<figcaption><span class="no">{n:02}</span><span><strong>{kind} · {motion}</strong><small>Subject {id}</small></span>
<span class="time">Tick {tick}<small>{fov}° vertical</small></span></figcaption></figure>"#,
            script.size[0], script.size[1]
        )?;
    }
    page.push_str(r#"</main><footer>Ridgewater &nbsp;/&nbsp; <a href="camera.json">Camera</a> · <a href="manifest.json">Capture data</a> · <a href="REPORT.md">Notes</a></footer></body></html>
"#);
    Ok(page)
}
