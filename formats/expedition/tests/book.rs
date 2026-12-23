use serde_json::{Value, json};
use taktvale_action::frontier::campaign::{Book, Manifest, Progress, sample};
use taktvale_expedition::{
    book::{self, patch},
    identity,
};
const TIDE: &[u8] = include_bytes!("../../../viewer/bellback/examples/low-tide/campaign.json");

fn beacon() -> Book {
    Manifest::read(sample::MANIFEST)
        .unwrap()
        .bind(sample::templates().unwrap())
        .unwrap()
}

fn edited(change: impl FnOnce(&mut Value)) -> Book {
    let mut p = beacon().project();
    change(&mut p);
    Book::read_project(&serde_json::to_vec(&p).unwrap()).unwrap()
}

fn load(buf: &[u8]) -> book::Loaded {
    book::open(buf, &identity(buf)).unwrap()
}
fn rejected(buf: &[u8], code: &str) {
    assert_eq!(book::open(buf, &identity(buf)).err(), Some(code));
}

#[test]
fn both_representations_exchange_progress_and_replay_every_leg() {
    for (original, routes) in [
        (beacon(), &["spark,ford,crown", "spark,quarry,crown"][..]),
        (
            Book::read_project(TIDE).unwrap(),
            &[
                "wharf,cedars,lighthouse",
                "wharf,cedars,basin,lighthouse",
                "wharf,slate,basin,lighthouse",
            ][..],
        ),
    ] {
        let bytes = book::cook(&original).unwrap();
        let cooked = load(&bytes).book;
        assert_eq!(cooked.project(), original.project());
        assert_eq!(book::cook(&cooked).unwrap(), bytes);
        for route in routes {
            let a = Progress::new(&original).rehearse(route).unwrap();
            let b = Progress::new(&cooked).rehearse(route).unwrap();
            assert_eq!(a.report["ok"], true);
            assert_eq!(a.report, b.report);
            assert_eq!(a.progress.encode(), b.progress.encode());
            assert_eq!(a.legs.len(), route.split(',').count());
            for (old, new) in a.legs.iter().zip(&b.legs) {
                assert_eq!(json!([old.start, old.save]), json!([new.start, new.save]));
            }
            let (start, rest) = route.split_once(',').unwrap();
            for (one, two) in [(&original, &cooked), (&cooked, &original)] {
                let first = Progress::new(one)
                    .rehearse(start)
                    .unwrap()
                    .progress
                    .encode();
                let resumed = Progress::read(two, &first).unwrap().rehearse(rest).unwrap();
                assert_eq!(resumed.report, a.report);
                assert_eq!(resumed.progress.encode(), a.progress.encode());
            }
        }
    }
}

#[test]
fn one_template_can_have_multiple_chapters_and_ordered_edges() {
    let old = edited(|p| {
        p["campaign"]["title"] = json!("港".repeat(80));
        p["campaign"]["chapters"][0]["next"] = json!(["quarry", "ford"]);
        p["missions"][1]["mission"] = p["missions"][0]["mission"].clone();
    });
    let buf = book::cook(&old).unwrap();
    let loaded = load(&buf);
    assert_eq!(loaded.ranges.len(), 4);
    assert_eq!(loaded.templates, [1, 1, 2, 3]);
    assert_eq!(loaded.book.project(), old.project());
    let mut project = old.project();
    project["missions"].as_array_mut().unwrap().reverse();
    let other = Book::read_project(&serde_json::to_vec(&project).unwrap()).unwrap();
    assert_eq!(book::cook(&other).unwrap(), buf);
}

#[test]
fn changing_one_template_or_only_the_graph_reuses_the_other_rows() {
    let base = book::cook(&beacon()).unwrap();
    for (chapter, updated) in [
        (
            0,
            edited(|p| p["campaign"]["title"] = json!("Cross the long bridge")),
        ),
        (
            2,
            edited(|p| p["missions"][1]["mission"]["chill_ticks"] = json!(41)),
        ),
        (
            0,
            edited(|p| p["missions"][1]["mission"] = p["missions"][0]["mission"].clone()),
        ),
    ] {
        let next = book::cook(&updated).unwrap();
        let (from, to) = (identity(&base), identity(&next));
        assert_ne!(from, to);
        let partial = book::recook(&updated, &base, &from).unwrap();
        assert_eq!(partial.bytes, next);
        assert!(book::recook(&updated, &base, &to).is_err());
        let delta = patch::diff(&base, &from, &next, &to).unwrap();
        let rows = load(&next).ranges;
        assert_eq!(
            partial.reused,
            (1..rows.len())
                .filter(|&i| i != chapter)
                .collect::<Vec<_>>()
        );
        assert_eq!(delta.len(), 72 + rows[0].offset + rows[chapter].size);
        assert_eq!(patch::apply(&base, &from, &delta, &to).unwrap(), next);
        assert!(patch::apply(&base, &from, &delta, &from).is_err());
        assert!(patch::apply(&next, &to, &delta, &to).is_err());
        for len in [0, 71, 72, 73, delta.len() - 1] {
            assert!(patch::apply(&base, &from, &delta[..len], &to).is_err());
        }
        let mut bad = delta.clone();
        bad.push(0);
        assert!(patch::apply(&base, &from, &bad, &to).is_err());
        bad.pop();
        *bad.last_mut().unwrap() ^= 1;
        assert!(patch::apply(&base, &from, &bad, &to).is_err());
    }
}

#[test]
fn reject_substitution_gaps_overlaps_and_noncanonical_rows() {
    let base = book::cook(&beacon()).unwrap();
    let ranges = load(&base).ranges;
    assert_eq!(
        book::open(&base, &"0".repeat(64)).err(),
        Some("book_digest")
    );
    for (index, value, expected) in [
        (0, 0, "book_version"),
        (8, 1, "book_header"),
        (12, 1, "book_header"),
        (16, 0, "book_range"),
        (23, 255, "book_range"),
        (24, base[24] ^ 1, "range_digest"),
        (56, base[56].wrapping_add(1), "book_range"),
        (56, base[56].wrapping_sub(1), "book_range"),
        (ranges[4].offset, 0, "range_digest"),
    ] {
        let mut buf = base.clone();
        buf[index] = value;
        rejected(&buf, expected);
    }
    let mut buf = base.clone();
    buf.push(0);
    rejected(&buf, "book_trailing");
    for len in [0, 7, 8, 15, 16, 18, ranges[0].offset - 1, base.len() - 1] {
        assert!(book::open(&base[..len], &identity(&base[..len])).is_err());
    }
}

#[test]
fn a_valid_digest_does_not_bypass_graph_or_mission_checks() {
    let base = book::cook(&beacon()).unwrap();
    let rows = load(&base).ranges;
    let edit = |row: usize, at: usize, byte: u8| {
        let mut bytes = base.clone();
        let r = &rows[row];
        bytes[r.offset + at] = byte;
        let hash = blake3::hash(&bytes[r.offset..r.offset + r.size]);
        let index = 16 + 40 * row + 8;
        bytes[index..index + 32].copy_from_slice(hash.as_bytes());
        bytes
    };
    rejected(&edit(0, 1, 0), "campaign_limit");
    rejected(&edit(0, 10, 100), "campaign_limit");
    rejected(&edit(0, 15, 255), "book_string");
    let root = &rows[0];
    let first = 15
        + u16::from_le_bytes(base[root.offset + 13..root.offset + 15].try_into().unwrap()) as usize;
    let title = first + 2 + "spark".len();
    let chapter = title
        + 2
        + u16::from_le_bytes(
            base[root.offset + title..root.offset + title + 2]
                .try_into()
                .unwrap(),
        ) as usize;
    rejected(&edit(0, chapter + 24, 1), "chapter_limit");
    rejected(&edit(0, chapter + 37, 2), "template_reference");
    rejected(&edit(0, chapter + 39, 0), "chapter_edge");
    rejected(&edit(0, chapter + 39, 250), "chapter_edge");
    rejected(&edit(4, 5, 0), "mission_limit");
}
