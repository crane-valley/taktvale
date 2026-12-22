use super::*;

fn noise(input: &mut [u8]) {
    let mut state = 0x1234_5678_u32;
    for value in input {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        *value = state as u8;
    }
}

#[test]
fn accelerated_and_portable_filters_agree_at_tile_and_block_edges() {
    let mut input = vec![0; BLOCK + 1];
    noise(&mut input);
    let mut expected = vec![0; BLOCK];
    let mut filtered = vec![0; BLOCK + 2];
    let mut decoded = vec![0; BLOCK + 2];
    for stride in [4, STRIDE] {
        let tile = 16 * stride;
        for n in (0..=tile * 2 + 1).chain(BLOCK - 2 * stride..=BLOCK) {
            let src = &input[1..1 + n];
            filtered[n + 1] = 0xd3;
            decoded[n + 1] = 0x99;
            filter::scalar::<false>(src, &mut expected[..n], stride, 0);
            filter::transform::<false>(src, &mut filtered[1..1 + n], stride);
            assert_eq!(&filtered[1..1 + n], &expected[..n], "filter {stride} {n}");
            filter::transform::<true>(&expected[..n], &mut decoded[1..1 + n], stride);
            assert_eq!(&decoded[1..1 + n], src, "restore {stride} {n}");
            assert_eq!(
                (filtered[0], filtered[n + 1], decoded[0], decoded[n + 1]),
                (0, 0xd3, 0, 0x99)
            );
            decoded[1..1 + n].fill(0);
            filter::scalar::<true>(&expected[..n], &mut decoded[1..1 + n], stride, 0);
            assert_eq!(&decoded[1..1 + n], src);
        }
    }
}

fn expand(decoder: &mut Decoder, packed: &[u8], n: usize) -> Result<Vec<u8>> {
    let mut bytes = vec![0xa5; n];
    bytes[..packed.len()].copy_from_slice(packed);
    let p = bytes.as_ptr();
    decoder.expand(&mut bytes, packed.len())?;
    assert_eq!(p, bytes.as_ptr());
    Ok(bytes)
}

#[test]
fn fixed_single_segment_frame_decodes_without_the_encoder() -> Result<()> {
    // One final RLE block of 120 one-byte deltas. The encoded frame
    // is fixed independently of compressor versions and heuristics.
    let mut packed = [
        b'P', b'Z', b'T', b'1', 0, 0, 1, 0, 120, 0, 0, 0, 20, 0, 0, 0, 34, 0, 0, 0, 7, 0, 119, 0,
        0x28, 0xb5, 0x2f, 0xfd, 0x20, 120, 0xc3, 0x03, 0, 1,
    ];
    let mut decoder = Decoder::new()?;
    for (code, stride) in [(7, 36), (5, 4)] {
        packed[20] = code;
        let expected: Vec<u8> = (0..120).map(|i| 1 + i / stride).collect();
        assert_eq!(expand(&mut decoder, &packed, 120)?, expected);
    }
    for end in 25..packed.len() {
        let mut short = packed[..end].to_vec();
        offset(&mut short, 1, end);
        assert!(expand(&mut decoder, &short, 120).is_err());
    }
    for (at, byte) in [(28, 0x21), (28, 0x00), (29, 119), (30, 0xc7)] {
        let mut malformed = packed;
        malformed[at] = byte;
        assert!(expand(&mut decoder, &malformed, 120).is_err());
    }
    Ok(())
}

#[test]
fn mixed_blocks_reuse_the_output_and_worker_scratch() -> Result<()> {
    let mut encoder = Encoder::new()?;
    let mut decoder = Decoder::new()?;
    let scratch = decoder.scratch.as_ptr();
    let mut raw = vec![0; 3 * BLOCK];
    noise(&mut raw[BLOCK..2 * BLOCK]);
    let packed = encoder.encode(&raw, [(2048, 30720)])?.unwrap().to_owned();
    let stored = encoder.page.as_ptr();
    assert_eq!(&packed[..4], b"PZT1");
    assert_eq!(number(&packed, 12), 28);
    let codes = [12, 16, 20].map(|at| packed[number(&packed, at)]);
    assert_eq!(codes, [VERTEX, RAW, INDEX]);
    assert_eq!(expand(&mut decoder, &packed, raw.len())?, raw);
    assert_eq!(encoder.encode(&raw, [(2048, 30720)])?.unwrap(), packed);
    assert_eq!(stored, encoder.page.as_ptr());

    let raw: Vec<_> = (0..3 * BLOCK + 12).map(|n| n as u8).collect();
    let packed = encoder
        .encode(&raw, [(1024, 15360), (1024, 15363)])?
        .unwrap()
        .to_owned();
    assert_eq!(expand(&mut decoder, &packed, raw.len())?, raw);
    assert_eq!(decoder.scratch.as_ptr(), scratch);
    Ok(())
}

#[test]
fn use_raw_when_the_prefix_would_overlap_or_the_page_grows() -> Result<()> {
    let mut encoder = Encoder::new()?;
    let mut raw = vec![0; 3 * BLOCK];
    noise(&mut raw[..BLOCK]);
    assert!(encoder.encode(&raw, [(2048, 30720)])?.is_none());
    let mut tiny = [0; 120];
    noise(&mut tiny);
    assert!(encoder.encode(&tiny, [(3, 3)])?.is_none());
    for layout in [
        vec![],
        vec![(4, 3)],
        vec![(3, 4)],
        vec![(3, u32::MAX)],
        vec![(u32::MAX, 3)],
    ] {
        assert!(encoder.encode(&tiny, layout).is_err());
    }
    assert!(encoder.encode(&[0; 17 * 120], [(3, 3); 17]).is_err());
    Ok(())
}

#[test]
fn invalid_directories_and_frames_do_not_poison_reuse() -> Result<()> {
    let mut decoder = Decoder::new()?;
    let mut encoder = Encoder::new()?;
    let raw = vec![0; 3 * BLOCK];
    let packed = encoder.encode(&raw, [(2048, 30720)])?.unwrap().to_owned();
    let mut bad = Vec::new();
    for pos in [0, 4, 8, 12, 16, 20, 24] {
        for value in [0, 1, 27, 29, BLOCK + 1, u32::MAX as usize] {
            let mut data = packed.clone();
            data[pos..pos + 4].copy_from_slice(&(value as u32).to_le_bytes());
            bad.push(data);
        }
    }
    let at = number(&packed, 12);
    for (i, byte) in [(0, 1), (0, 0), (1, 1), (2, 12), (4, 0), (8, 0)] {
        let mut data = packed.clone();
        data[at + i] = byte;
        bad.push(data);
    }
    bad.push(packed[..packed.len() - 1].to_vec());
    let mut trailing = packed.clone();
    trailing.push(0);
    let size = trailing.len();
    offset(&mut trailing, 3, size);
    bad.push(trailing);
    let last = number(&packed, 20) + 4;
    let mut chained = packed.clone();
    chained.extend_from_slice(&packed[last..]);
    let size = chained.len();
    offset(&mut chained, 3, size);
    bad.push(chained);
    // Add a deliberately wrong content checksum to a complete frame.
    let mut corrupt = packed.clone();
    corrupt[last + 4] |= 0x04;
    corrupt.extend_from_slice(&[0; 4]);
    let size = corrupt.len();
    offset(&mut corrupt, 3, size);
    assert_eq!(
        zstd_safe::find_frame_compressed_size(&corrupt[last..]),
        Ok(size - last)
    );
    assert!(
        expand(&mut decoder, &corrupt, raw.len())
            .unwrap_err()
            .to_string()
            .contains("Zstandard error")
    );
    for bytes in bad {
        assert!(expand(&mut decoder, &bytes, raw.len()).is_err());
    }
    for size in [0, 1, 12, 15, 16, 20, 24, 27] {
        assert!(expand(&mut decoder, &packed[..size], raw.len()).is_err());
    }
    let mut wrong = vec![0; 120];
    assert!(decoder.expand(&mut wrong, usize::MAX).is_err());
    assert!(decoder.expand(&mut wrong, 120).is_err());
    assert_eq!(expand(&mut decoder, &packed, raw.len())?, raw);
    Ok(())
}
