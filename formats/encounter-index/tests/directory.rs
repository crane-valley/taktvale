//! Build a structural fixture without a cooker, physics or game data.
use std::io::Cursor;
use taktvale_encounter_index::{ENTRY, INDEX_BYTES, PREFIX, TABLES, identity, read_index, tables};

fn fixture() -> Vec<u8> {
    let mut bytes = vec![0; INDEX_BYTES];
    bytes[..8].copy_from_slice(b"TVENCT01");
    bytes[12..14].copy_from_slice(&7u16.to_le_bytes());
    for (i, (stride, count)) in [
        (16u16, 1u32),
        (16, 1),
        (24, 0),
        (16, 2),
        (8, 2),
        (12, 0),
        (12, 0),
    ]
    .into_iter()
    .enumerate()
    {
        let start = bytes.len();
        let length = u32::from(stride) * count;
        bytes.resize(start + length as usize, i as u8);
        let digest = blake3::hash(&bytes[start..]);
        let at = PREFIX + ENTRY * i;
        let entry = &mut bytes[at..at + ENTRY];
        entry[..2].copy_from_slice(&(i as u16 + 1).to_le_bytes());
        entry[2..4].copy_from_slice(&stride.to_le_bytes());
        entry[4..8].copy_from_slice(&count.to_le_bytes());
        entry[8..12].copy_from_slice(&(start as u32).to_le_bytes());
        entry[12..16].copy_from_slice(&length.to_le_bytes());
        entry[16..].copy_from_slice(digest.as_bytes());
    }
    let length = bytes.len() as u32;
    bytes[8..12].copy_from_slice(&length.to_le_bytes());
    bytes
}

#[test]
fn bounded_reads_match_the_borrowed_payloads() {
    let bytes = fixture();
    let id = identity(&bytes).unwrap();
    let mut file = Cursor::new(&bytes);
    let (index, header) = read_index(&mut file, id).unwrap();
    assert_eq!(header, bytes[..INDEX_BYTES]);
    let payloads = tables(&bytes, id).unwrap();
    assert_eq!(index.ranges().len(), TABLES);
    for (range, payload) in index.ranges().iter().zip(payloads) {
        let mut dst = vec![0; range.len()];
        range.fetch(&mut file, &mut dst).unwrap();
        assert_eq!(dst, payload);
        dst.push(0);
        let before = file.position();
        assert_eq!(range.fetch(&mut file, &mut dst), Err("range_size"));
        assert_eq!(file.position(), before);
    }
}

#[test]
fn reject_stale_truncated_overlapping_and_substituted_inputs() {
    let mut bytes = fixture();
    let id = identity(&bytes).unwrap();
    for len in 0..bytes.len() {
        assert!(read_index(&mut Cursor::new(&bytes[..len]), id).is_err());
        assert!(tables(&bytes[..len], id).is_err());
    }
    let offset = PREFIX + ENTRY + 8;
    bytes[offset] -= 1;
    assert_eq!(tables(&bytes, id), Err("index_digest"));
    assert_eq!(
        tables(&bytes, identity(&bytes).unwrap()),
        Err("index_layout")
    );
    bytes[offset] += 1;
    bytes[INDEX_BYTES] ^= 1;
    let mut file = Cursor::new(&bytes);
    let (index, _) = read_index(&mut file, id).unwrap();
    assert_eq!(
        index.ranges()[0].fetch(&mut file, &mut [0; 16]),
        Err("range_digest")
    );
    assert_eq!(tables(&bytes, id), Err("range_digest"));
}
