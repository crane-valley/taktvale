use super::*;
use crate::codec::RECORD;

fn paged(inputs: &[Input]) -> Result<(Vec<u8>, Hash)> {
    let mut bytes = Vec::new();
    let pin = build::try_write_paged(&mut bytes, 9, inputs, source)?.unwrap();
    assert!(bytes.len() < build::Layout::measure(inputs)?.bytes() as usize);
    Ok((bytes, pin))
}

#[test]
fn reads_only_intersecting_frames_and_charges_decoded_bytes() -> Result<()> {
    let (data, pin) = paged(&inputs())?;
    let mut pack = Pack::open(
        Trace {
            file: Cursor::new(data),
            ..Trace::default()
        },
        pin,
        9,
    )?;
    assert!(pack.is_paged());
    let frames = &pack.base.index.entries[pack.base.slot(3)?].frames;
    let middle = (frames[1].offset, frames[1].len);
    let last = (frames[2].offset, frames[2].len);
    assert!(middle.1 < PAGE);
    assert_eq!(last.1, 3);
    pack.base.reader.reads.clear();
    assert!(pack.window(3, PAGE as u64, 1, PAGE - 1).is_err());
    assert!(pack.load(&[3], PAGE * 2).is_err());
    assert!(pack.base.reader.reads.is_empty());
    let span = pack.window(3, (PAGE * 2 - 1) as u64, 2, PAGE + 3)?;
    assert_eq!(span.bytes(), [3, 3]);
    assert_eq!(span.read_bytes(), PAGE + 3);
    assert_eq!(span.stored_bytes(), middle.1 + last.1);
    assert_eq!(pack.base.reader.reads, [middle, last]);
    pack.base.reader.reads.clear();
    let batch = pack.load(&[4, 3, 4], 3 * PAGE)?;
    assert_eq!(batch.plan().reads(), pack.base.reader.reads.len());
    assert_eq!(
        batch.plan().stored_bytes(),
        pack.base.reader.reads.iter().map(|r| r.1).sum::<usize>()
    );
    assert_eq!(batch.plan().bytes(), 3 + 64 + 2 * PAGE + 3 + 16);
    assert!(batch.plan().stored_bytes() < batch.plan().bytes());
    let (raw, raw_pin) = cook(&inputs())?;
    let mut reference = Pack::open(Cursor::new(raw), raw_pin, 9)?;
    assert!(batch.iter().eq(reference.load(&[4, 3], 3 * PAGE)?.iter()));
    pack.verify()?;
    pack.base.reader.file.get_mut()[middle.0 as usize] ^= 1;
    pack.window(3, 0, 1, PAGE)?;
    assert!(pack.window(3, PAGE as u64, 1, PAGE).is_err());
    assert!(pack.load(&[3], 3 * PAGE).is_err());
    assert!(pack.verify().is_err());
    Ok(())
}

#[test]
fn incompressible_pages_and_small_packs_fall_back() -> Result<()> {
    assert!(build::try_write_paged(Vec::new(), 9, &[input(1, 0, &[])], source).is_err());
    let one = input(1, 1, &[]);
    assert!(build::try_write_paged(Vec::new(), 9, &[one], source)?.is_none());
    let mut noise = vec![0; PAGE];
    blake3::Hasher::new()
        .update(b"raw page")
        .finalize_xof()
        .fill(&mut noise);
    let mut item = input(1, PAGE, &[]);
    item.product.digest = hash(&noise);
    let mut bytes = Vec::new();
    assert!(build::try_write_paged(&mut bytes, 9, &[item], |_| Ok(noise.as_slice()))?.is_none());
    assert_eq!(&bytes[..PAGE], &noise);
    assert!(
        build::try_write_paged(Vec::new(), 9, &[input(1, PAGE, &[])], |_| Ok(
            noise.as_slice()
        ))
        .is_err()
    );
    Ok(())
}

#[test]
fn a_local_edit_leaves_every_other_frame_identical() -> Result<()> {
    let mut plain = vec![1; 3 * PAGE];
    let encode = |data: &[u8]| -> Result<_> {
        let mut item = input(1, data.len(), &[]);
        item.product.digest = hash(data);
        let mut bytes = Vec::new();
        let pin = build::try_write_paged(&mut bytes, 9, &[item], |_| Ok(data))?.unwrap();
        let mut pack = Pack::open(Cursor::new(&bytes), pin, 9)?;
        pack.verify()?;
        let frames = pack.base.index.entries[0]
            .frames
            .iter()
            .map(|frame| {
                let start = frame.offset as usize;
                bytes[start..start + frame.len].to_vec()
            })
            .collect::<Vec<_>>();
        Ok((pin, frames))
    };
    let (first, a) = encode(&plain)?;
    assert_eq!(encode(&plain)?, (first, a.clone()));
    plain[PAGE + 111] ^= 1;
    let (second, b) = encode(&plain)?;
    assert_ne!(first, second);
    assert_eq!(a[0], b[0]);
    assert_ne!(a[1], b[1]);
    assert_eq!(a[2], b[2]);
    Ok(())
}

#[test]
fn mixed_overlays_obey_both_limits_and_keep_the_last_good_mount() -> Result<()> {
    let mut base = input(1, PAGE, &[]);
    base.product.replaceable = true;
    let base = [base, input(2, 24, &[1])];
    let overlay = [input(1, 2 * PAGE, &[])];
    let max = build::Layout::measure(&overlay)?.bytes();
    for raw_base in [true, false] {
        let (bytes, pin) = if raw_base {
            cook(&base)?
        } else {
            paged(&base)?
        };
        let (extra, mod_pin) = if raw_base {
            paged(&overlay)?
        } else {
            cook(&overlay)?
        };
        let mut pack = Pack::open(Cursor::new(&bytes), pin, 9)?;
        assert!(
            pack.mount_mod(Cursor::new(&extra), mod_pin, max - 1)
                .is_err()
        );
        pack.mount_mod(Cursor::new(&extra), mod_pin, max)?;
        let mut broken = extra.clone();
        broken[0] ^= 1;
        assert!(pack.mount_mod(Cursor::new(&broken), mod_pin, max).is_err());
        assert_eq!(pack.window(1, PAGE as u64, 1, PAGE)?.bytes(), [1]);
        let batch = pack.load(&[2], 2 * PAGE + 24)?;
        assert_eq!(batch.iter().next().unwrap().1.len(), 2 * PAGE);
        pack.verify()?;
        pack.unmount_mod();
        assert!(pack.window(1, PAGE as u64, 1, PAGE).is_err());
    }
    Ok(())
}

#[test]
fn reject_bounded_but_noncanonical_frames() -> Result<()> {
    let (bytes, _) = paged(&[input(1, PAGE, &[])])?;
    let index = bytes.len() - FOOTER - ROW - RECORD;
    let frame = &bytes[..index];
    let mut dictionary = frame.to_vec();
    dictionary[4] |= 1;
    let mut trailing = frame.to_vec();
    trailing.push(0);
    for payload in [dictionary, trailing, [frame, frame].concat()] {
        let mut file = payload.clone();
        file.extend_from_slice(&bytes[index..]);
        let record = payload.len() + ROW;
        file[record..record + 4].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        file[record + 4..record + 36].copy_from_slice(hash(&payload).as_bytes());
        let end = file.len();
        file[end - 8..].copy_from_slice(&(payload.len() as u64).to_le_bytes());
        let mut pack = Pack::open(Cursor::new(&file), hash(&file[payload.len()..]), 9)?;
        assert!(pack.window(1, 0, 1, PAGE).is_err());
    }

    let mut wrong = bytes.clone();
    wrong[index + 24..index + 32].copy_from_slice(&MAX_DATA.to_le_bytes());
    assert!(Pack::open(Cursor::new(&wrong), hash(&wrong[index..]), 9).is_err());
    let (mut mixed, _) = paged(&[input(1, PAGE + 1, &[])])?;
    let index = mixed.len() - FOOTER - ROW - 2 * RECORD;
    mixed[index + ROW + RECORD + 4] ^= 1;
    assert!(Pack::open(Cursor::new(&mixed), hash(&mixed[index..]), 9).is_err());
    mixed[index + ROW + RECORD + 4] ^= 1;
    mixed[index - 1] ^= 1;
    let mut pack = Pack::open(Cursor::new(&mixed), hash(&mixed[index..]), 9)?;
    assert!(pack.window(1, PAGE as u64, 1, PAGE).is_err());
    assert!(pack.window(1, PAGE as u64, 0, PAGE).is_err());
    Ok(())
}

#[test]
fn reject_malformed_records_even_with_a_matching_directory_pin() -> Result<()> {
    let (original, pin) = paged(&[input(1, 2 * PAGE, &[])])?;
    let index = original.len() - FOOTER - ROW - 2 * RECORD;
    let first = index + ROW;
    let size = u32::from_le_bytes(original[first..first + 4].try_into()?) as usize;
    for bad in [0, PAGE as u32 + 1, u32::MAX, size as u32 + 1] {
        let mut data = original.clone();
        data[first..first + 4].copy_from_slice(&bad.to_le_bytes());
        let digest = hash(&data[index..]);
        assert!(Pack::open(Cursor::new(data), digest, 9).is_err());
    }
    for at in [0, 4, 5] {
        let mut bytes = original.clone();
        bytes[at] ^= if at == 4 { 0x20 } else { 1 };
        let stored = hash(&bytes[..size]);
        bytes[first + 4..first + 36].copy_from_slice(stored.as_bytes());
        let digest = hash(&bytes[index..]);
        let mut pack = Pack::open(Cursor::new(bytes), digest, 9)?;
        assert!(pack.window(1, 0, 1, PAGE).is_err());
    }
    for at in [first + 4, first + 36, index + 32] {
        let mut bytes = original.clone();
        bytes[at] ^= 1;
        assert!(Pack::open(Cursor::new(&bytes), pin, 9).is_err());
        let mut pack = Pack::open(Cursor::new(&bytes), hash(&bytes[index..]), 9)?;
        assert!(pack.verify().is_err());
        assert!(pack.load(&[1], PAGE * 2).is_err());
    }
    let mut pack = Pack::open(Cursor::new(original), pin, 9)?;
    pack.base.reader.get_mut().push(0);
    assert!(pack.verify().is_err());
    pack.base.reader.get_mut().truncate(index + 2);
    assert!(pack.verify().is_err());
    Ok(())
}
