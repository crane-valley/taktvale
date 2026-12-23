//! A shared campaign product. The legacy campaign fingerprint and the
//! physical identity of the bytes serve different purposes.
mod index;
pub mod patch;
use crate::{MAX_PRODUCT, Result, identity, mission, record::Reader};
pub use index::Range;
use taktvale_action::frontier::{
    Supplies,
    campaign::{
        Anchor, Book, Chapter, Definition, MAX_CHAPTERS, MAX_MANIFEST, Manifest, Outpost,
        PROVISIONED,
    },
};

pub const FORMAT: &str = "TVBOOK01";
pub const MAX_BOOK: usize =
    index::HEADER + index::ROW * (MAX_CHAPTERS + 1) + MAX_MANIFEST + MAX_PRODUCT * MAX_CHAPTERS;
const _: () = assert!(MAX_CHAPTERS < u8::MAX as usize && MAX_BOOK <= u32::MAX as usize);

pub struct Loaded {
    pub book: Book,
    pub ranges: Vec<Range>,
    /// One-based index into the directory for each chapter.
    pub templates: Vec<usize>,
}

fn string(s: &str, buf: &mut Vec<u8>) -> Result<()> {
    buf.extend(
        u16::try_from(s.len())
            .map_err(|_| "book_string")?
            .to_le_bytes(),
    );
    buf.extend(s.as_bytes());
    Ok(())
}

fn read_string(r: &mut Reader<'_>, limit: usize) -> Result<String> {
    let n = r.word()? as usize;
    if n > limit {
        return Err("book_string");
    }
    std::str::from_utf8(r.take(n)?)
        .map(str::to_owned)
        .map_err(|_| "book_string")
}

fn stock(s: Supplies, buf: &mut Vec<u8>) {
    buf.extend([s.timber, s.stone, s.berries]);
}
fn supplies(r: &mut Reader<'_>) -> Result<Supplies> {
    let [timber, stone, berries] = r.array()?;
    Ok(Supplies {
        timber,
        stone,
        berries,
    })
}

/// Preserve chapter and branch order, including two names for one template.
pub fn cook(book: &Book) -> Result<Vec<u8>> {
    Ok(assemble(book, None)?.bytes)
}

pub struct Recook {
    pub bytes: Vec<u8>,
    /// Output rows copied from the previous product.
    pub reused: Vec<usize>,
}

/// The graph is rebuilt. An identical mission can move to another chapter
/// or offset because its ranges contain no references to the outer table.
pub fn recook(book: &Book, prior: &[u8], expected: &str) -> Result<Recook> {
    let old = open(prior, expected)?;
    assemble(book, Some((prior, &old)))
}

fn assemble(book: &Book, base: Option<(&[u8], &Loaded)>) -> Result<Recook> {
    let mut reused = Vec::new();
    let m = book.definition();
    let list = &m.chapters;
    let mut g = vec![m.version, list.len() as u8];
    let tick = m
        .first_tick
        .parse::<u64>()
        .map_err(|_| "invalid_world_tick")?;
    g.extend(tick.to_le_bytes());
    stock(m.depot, &mut g);
    if let Some(origin) = &m.outpost {
        g.extend(crate::hash_bytes(&origin.tip)?);
        g.extend(origin.storehouse.to_le_bytes());
    }
    string(&m.title, &mut g)?;
    let mut templates = Vec::new();
    let mut rows = vec![Vec::new()];
    for (c, mission) in list.iter().zip(book.templates()) {
        let number = if let Some(i) = templates.iter().position(|&v| v == mission) {
            i + 1
        } else {
            let cached = base.and_then(|(bytes, old)| {
                let i = old.book.templates().iter().position(|m| m == mission)?;
                Some((bytes, &old.ranges[old.templates[i]]))
            });
            if let Some((bytes, row)) = cached {
                reused.push(rows.len());
                rows.push(row.slice(bytes)?.to_vec());
            } else {
                let mut buf = Vec::new();
                mission::write(mission, &mut buf)?;
                rows.push(buf);
            }
            templates.push(mission);
            templates.len()
        };
        string(&c.id, &mut g)?;
        string(&c.title, &mut g)?;
        for n in c.anchor.region {
            g.extend(n.to_le_bytes());
        }
        for n in c.anchor.local {
            g.extend(n.to_le_bytes());
        }
        g.extend(c.travel_ticks.to_le_bytes());
        for s in [c.fare, c.pack, c.bounty] {
            stock(s, &mut g);
        }
        g.extend([number as u8, c.next.len() as u8]);
        for next in &c.next {
            let edge = list
                .iter()
                .position(|v| v.id == *next)
                .ok_or("chapter_edge")?;
            g.push(edge as u8);
        }
    }
    rows[0] = g;
    let bytes = index::pack(&rows)?;
    let loaded = open(&bytes, &identity(&bytes))?;
    if loaded.book.id() != book.id() {
        return Err("campaign_roundtrip");
    }
    Ok(Recook { bytes, reused })
}

fn graph(bytes: &[u8], count: usize) -> Result<(Manifest, Vec<usize>)> {
    let mut r = Reader(bytes);
    let version = r.byte()?;
    let n = r.byte()? as usize;
    if !(1..=MAX_CHAPTERS).contains(&n) {
        return Err("campaign_limit");
    }
    let first_tick = u64::from_le_bytes(r.array()?).to_string();
    let depot = supplies(&mut r)?;
    let outpost = if version == PROVISIONED {
        use std::fmt::Write;
        let mut tip = String::with_capacity(64);
        for byte in r.array::<32>()? {
            write!(tip, "{byte:02x}").unwrap();
        }
        Some(Outpost {
            tip,
            storehouse: r.number()?,
        })
    } else {
        None
    };
    let title = read_string(&mut r, 320)?;
    let mut chapters = Vec::with_capacity(n);
    let mut edges = Vec::with_capacity(n);
    let mut refs = Vec::with_capacity(n);
    let mut used = 0;
    for _ in 0..n {
        chapters.push(Chapter {
            id: read_string(&mut r, 24)?,
            title: read_string(&mut r, 320)?,
            anchor: Anchor {
                region: [r.signed()?, r.signed()?, r.signed()?],
                local: [r.number()?, r.number()?, r.number()?],
            },
            travel_ticks: r.number()?,
            fare: supplies(&mut r)?,
            pack: supplies(&mut r)?,
            bounty: supplies(&mut r)?,
            next: Vec::new(),
        });
        let row = r.byte()? as usize;
        if row == 0 || row > count || row > used + 1 {
            return Err("template_reference");
        }
        refs.push(row);
        used = used.max(row);
        let len = r.byte()? as usize;
        if len >= n {
            return Err("chapter_edge");
        }
        edges.push(r.take(len)?);
    }
    if !r.0.is_empty() || used != count {
        return Err("book_graph");
    }
    for (i, choices) in edges.into_iter().enumerate() {
        for &target in choices {
            let next = chapters
                .get(target as usize)
                .ok_or("chapter_edge")?
                .id
                .clone();
            chapters[i].next.push(next);
        }
    }
    let m = Manifest::checked(Definition {
        version,
        first_tick,
        depot,
        outpost,
        title,
        chapters,
    })?;
    Ok((m, refs))
}

pub fn open(bytes: &[u8], expected: &str) -> Result<Loaded> {
    let ranges = index::verify(bytes, expected)?;
    let (m, templates) = graph(ranges[0].slice(bytes)?, ranges.len() - 1)?;
    let mut unique = Vec::new();
    for row in &ranges[1..] {
        let mut r = Reader(row.slice(bytes)?);
        let mission = mission::read(&mut r)?;
        if !r.0.is_empty() || unique.contains(&mission) {
            return Err("book_template");
        }
        unique.push(mission);
    }
    let book = m.bind(templates.iter().map(|&i| unique[i - 1].clone()).collect())?;
    Ok(Loaded {
        book,
        ranges,
        templates,
    })
}
