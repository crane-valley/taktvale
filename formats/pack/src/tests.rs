use super::{
    build::{self, Input},
    *,
};
use std::io::{self, Cursor, SeekFrom};

#[cfg(feature = "compression")]
mod paged;

#[cfg(not(feature = "compression"))]
#[test]
fn raw_only_reader_rejects_an_unknown_paged_pack() -> Result<()> {
    let (mut bytes, _) = cook(&[input(1, 1, &[])])?;
    let end = bytes.len() - FOOTER;
    bytes[end..end + 8].copy_from_slice(b"TVPACK02");
    let digest = hash(&bytes[end - ROW..]);
    assert!(Pack::open(Cursor::new(bytes), digest, 9).is_err());
    Ok(())
}

fn input(id: u32, len: usize, dependencies: &[u32]) -> Input {
    Input {
        product: Product {
            id,
            kind: 7,
            version: 1,
            bytes: len as u64,
            digest: hash(&vec![id as u8; len]),
            replaceable: false,
        },
        dependencies: dependencies.to_vec(),
    }
}

fn inputs() -> Vec<Input> {
    let mut leaf = input(1, 3, &[]);
    leaf.product.replaceable = true;
    vec![
        input(5, 17, &[1]),
        input(4, 16, &[2, 1]),
        input(3, 2 * PAGE + 3, &[]),
        input(2, 64, &[1]),
        leaf,
    ]
}

fn source(p: &Product) -> Result<io::Take<io::Repeat>> {
    Ok(io::repeat(p.id as u8).take(p.bytes))
}

fn cook(list: &[Input]) -> Result<(Vec<u8>, Hash)> {
    let mut bytes = Vec::new();
    let pin = build::write(&mut bytes, 9, list, source)?;
    Ok((bytes, pin))
}

#[derive(Default)]
struct Trace {
    file: Cursor<Vec<u8>>,
    reads: Vec<(u64, usize)>,
}
impl Read for Trace {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reads.push((self.file.position(), buf.len()));
        self.file.read(buf)
    }
}
impl Seek for Trace {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.file.seek(pos)
    }
}

#[test]
fn retries_interrupted_eof_and_rejects_additional_bytes() -> Result<()> {
    struct Interrupt<R>(R, bool);
    impl<R: Read> Read for Interrupt<R> {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            if out.len() == 1 && std::mem::take(&mut self.1) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            self.0.read(out)
        }
    }
    let write = |data: &[u8]| {
        build::write(Vec::new(), 1, &[input(1, 3, &[])], |_| {
            Ok(Interrupt(Cursor::new(data), true))
        })
    };
    write(&[1; 3])?;
    assert!(write(&[1; 4]).is_err());
    assert!(write(&[1; 2]).is_err());
    assert!(write(&[2; 3]).is_err());
    Ok(())
}

#[test]
fn size_limit_and_footer_use_one_length_snapshot() -> Result<()> {
    struct Growing(Cursor<Vec<u8>>, bool);
    impl Read for Growing {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            self.0.read(out)
        }
    }
    impl Seek for Growing {
        fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
            if pos == SeekFrom::End(0) && std::mem::take(&mut self.1) {
                return self.0.seek(SeekFrom::End(-1));
            }
            self.0.seek(pos)
        }
    }
    let (base, base_pin) = cook(&inputs())?;
    let (overlay, pin) = cook(&[input(1, 2, &[])])?;
    let mut pack = Pack::open(Growing(Cursor::new(base), false), base_pin, 9)?;
    let budget = overlay.len() as u64 - 1;
    assert!(
        pack.mount_mod(Growing(Cursor::new(overlay), true), pin, budget)
            .is_err()
    );
    assert_eq!(pack.load(&[1], 3)?.iter().next().unwrap().1, &[1; 3]);
    Ok(())
}

#[test]
fn two_runs_cover_four_products_without_touching_the_fifth() -> Result<()> {
    let (bytes, pin) = cook(&inputs())?;
    let data = 2 * PAGE + 320;
    let mut pack = Pack::open(
        Trace {
            file: Cursor::new(bytes),
            ..Trace::default()
        },
        pin,
        9,
    )?;
    assert_eq!(pack.index_bytes(), 32 + 5 * 64 + 4 * 4 + 3 * 32);
    assert_eq!(
        pack.base.reader.reads,
        [
            ((data + pack.index_bytes() - 32) as u64, 32),
            (data as u64, pack.index_bytes() - 32)
        ]
    );
    pack.base.reader.reads.clear();
    let roots = [5, 4, 5];
    let plan = pack.plan(&roots)?;
    assert_eq!(
        plan.products().map(|p| p.id).collect::<Vec<_>>(),
        [1, 2, 4, 5]
    );
    assert_eq!((plan.bytes(), plan.reads()), (209, 2));
    assert!(pack.load(&[0], 256).is_err());
    assert!(pack.load(&[], 256).is_err());
    assert!(pack.load(&roots, 208).is_err());
    assert!(pack.base.reader.reads.is_empty());
    let batch = pack.load(&roots, 209)?;
    for (p, bytes) in batch.iter() {
        assert_eq!(bytes, vec![p.id as u8; p.bytes as usize]);
    }
    assert_eq!(
        pack.base.reader.reads,
        [(0, 128), ((data - 128) as u64, 81)]
    );
    pack.verify()
}

#[test]
fn same_inputs_same_order_and_local_patch() -> Result<()> {
    let (before, pin) = cook(&inputs())?;
    let mut list = inputs();
    list.reverse();
    list[3].dependencies.reverse();
    assert_eq!(cook(&list)?, (before.clone(), pin));
    list[0] = input(1, 5, &[]);
    list[0].product.replaceable = true;
    let (after, changed) = cook(&list)?;
    assert_ne!(changed, pin);
    assert_eq!(before.len(), after.len());
    assert_eq!(&before[64..2 * PAGE + 320], &after[64..2 * PAGE + 320]);
    assert_eq!(&before[2 * PAGE + 384..], &after[2 * PAGE + 384..]);
    assert!(Pack::open(Cursor::new(after), pin, 9).is_err());
    Ok(())
}

#[test]
fn pages_are_verified_independently_and_again_on_each_read() -> Result<()> {
    let (bytes, pin) = cook(&inputs())?;
    let mut pack = Pack::open(Cursor::new(bytes), pin, 9)?;
    let start = PAGE as u64 - 2;
    let span = pack.window(3, start, 3, 2 * PAGE)?;
    assert_eq!(span.bytes(), &[3, 3, 3]);
    assert_eq!(span.read_bytes(), 2 * PAGE);
    let last = pack.window(3, (2 * PAGE + 2) as u64, 1, 3)?;
    assert_eq!(last.bytes(), &[3]);
    assert_eq!(last.read_bytes(), 3);
    assert!(pack.window(3, start, 3, 2 * PAGE - 1).is_err());
    assert!(pack.window(3, u64::MAX, 1, PAGE).is_err());
    assert!(pack.window(3, 0, 0, PAGE).is_err());
    assert!(pack.window(3, (2 * PAGE + 3) as u64, 1, PAGE).is_err());
    pack.base.reader.get_mut()[128] ^= 127;
    assert!(pack.window(3, 3, 1, PAGE).is_err());
    assert!(pack.window(3, PAGE as u64, 1, PAGE).is_ok());
    assert!(pack.load(&[4], 512).is_ok());
    assert!(pack.load(&[4, 3], 3 * PAGE).is_err());
    assert!(pack.verify().is_err());
    pack.base.reader.get_mut()[0] ^= 1;
    assert!(pack.window(1, 1, 2, 3).is_err());
    assert!(pack.load(&[4], 512).is_err());
    Ok(())
}

#[test]
fn worker_has_backpressure_and_recovers_after_a_failed_read() -> Result<()> {
    let (bytes, pin) = cook(&inputs())?;
    let mut worker = Pack::open(Cursor::new(bytes), pin, 9)?.worker(256)?;
    assert!(worker.wait().is_err());
    assert!(worker.poll()?.is_none());
    assert!(!worker.is_pending());
    worker.request(&[3])?;
    assert!(worker.is_pending());
    assert!(worker.request(&[2]).is_err());
    assert!(worker.wait().is_err());
    worker.request(&[4])?;
    let batch = match worker.poll()? {
        Some(batch) => batch,
        None => worker.wait()?,
    };
    assert_eq!(batch.iter().len(), 3);
    assert!(worker.poll()?.is_none());
    assert!(!worker.is_pending());
    worker.request(&[1])?;
    drop(worker);
    assert_eq!(batch.iter().next().unwrap().1, &[1, 1, 1]);
    Ok(())
}

#[test]
fn invalid_graphs_are_rejected_before_opening_any_payload() {
    let bad = |list: &[Input]| {
        let mut output = Vec::new();
        let result = build::write(&mut output, 9, list, |_| -> Result<io::Empty> {
            panic!("opened data")
        });
        assert!(result.is_err());
        assert!(output.is_empty());
    };
    bad(&[]);
    bad(&[input(0, 1, &[])]);
    bad(&[input(1, 0, &[])]);
    bad(&[input(1, 1, &[1])]);
    bad(&[input(1, 1, &[2]), input(2, 1, &[1])]);
    bad(&[input(1, 1, &[2])]);
    bad(&[input(1, 1, &[]), input(1, 1, &[])]);
    bad(&[input(1, 1, &[]), input(2, 1, &[1, 1])]);
    let mut too_large = input(1, 1, &[]);
    too_large.product.bytes = MAX_DATA;
    bad(&[too_large, input(2, 1, &[])]);
    let mut graph = inputs();
    graph[0].product.replaceable = true;
    bad(&graph);
    bad(&(1..=MAX_PRODUCTS + 1)
        .map(|i| input(i as u32, 1, &[]))
        .collect::<Vec<_>>());
}

#[test]
fn rejected_even_with_a_matching_index_pin() -> Result<()> {
    let (bytes, pin) = cook(&inputs())?;
    let data = 2 * PAGE + 320;
    let footer = bytes.len() - FOOTER;
    assert!(Pack::open(Cursor::new(&bytes), pin, 8).is_err());
    for n in [0, 1, 32, data, bytes.len() - 1] {
        assert!(Pack::open(Cursor::new(&bytes[..n]), pin, 9).is_err());
    }
    let links = data + 5 * ROW;
    for (at, value) in [
        (footer, 0),
        (footer + 12, u32::MAX),
        (footer + 16, u32::MAX),
        (footer + 20, u32::MAX),
        (footer + 24, 1),
        (data, 0),
        (data + 4, 0),
        (data + 8, 0),
        (data + 12, 2 << 16),
        (data + 16, 8),
        (data + 24, 0),
        (data + 28, u32::MAX),
        (data + ROW, 1),
        (data + ROW + 16, 0),
        (data + ROW + 12, 65),
        (data + ROW + 12, 1 << 16 | 1),
        (links, 1),
        (links + 8, 0),
        (links + 12, u32::MAX),
    ] {
        let mut altered = bytes.clone();
        altered[at..at + 4].copy_from_slice(&value.to_le_bytes());
        let bad_pin = hash(&altered[data..]);
        assert!(
            Pack::open(Cursor::new(altered), bad_pin, 9).is_err(),
            "at {at}"
        );
    }
    let mut altered = bytes.clone();
    altered[links + 16] ^= 1;
    let pin = hash(&altered[data..]);
    let mut pack = Pack::open(Cursor::new(altered), pin, 9)?;
    assert!(pack.window(3, 0, 1, PAGE).is_err());
    assert!(pack.verify().is_err());
    Ok(())
}

#[test]
fn full_check_detects_modified_padding_directory_length_and_payload() -> Result<()> {
    let (bytes, pin) = cook(&inputs())?;
    for i in [0, 3, 63, 128, bytes.len() - FOOTER - 1, bytes.len() - 1] {
        let mut pack = Pack::open(Cursor::new(bytes.clone()), pin, 9)?;
        pack.base.reader.get_mut()[i] ^= 1;
        assert!(pack.verify().is_err(), "at {i}");
    }
    let mut pack = Pack::open(Cursor::new(bytes), pin, 9)?;
    pack.base.reader.get_mut().push(0);
    assert!(pack.verify().is_err());
    pack.base.reader.get_mut().truncate(65);
    assert!(pack.load(&[2], 256).is_err());
    Ok(())
}

#[test]
fn explicit_leaf_overlay_is_atomic_and_keeps_base_dependencies() -> Result<()> {
    let (base, pin) = cook(&inputs())?;
    let mut pack = Pack::open(Cursor::new(base), pin, 9)?;
    let (overlay, mod_pin) = cook(&[input(1, 7, &[])])?;
    let limit = overlay.len() as u64;
    assert!(
        pack.mount_mod(Cursor::new(overlay.clone()), mod_pin, limit - 1)
            .is_err()
    );
    pack.mount_mod(Cursor::new(overlay.clone()), mod_pin, limit)?;
    assert_eq!(
        pack.plan(&[4])?
            .products()
            .map(|p| p.id)
            .collect::<Vec<_>>(),
        [1, 2, 4]
    );
    let mut delegated = input(1, 1, &[]);
    delegated.product.replaceable = true;
    let mut wrong = input(1, 2, &[]);
    wrong.product.kind = 5;
    let mut version = input(1, 2, &[]);
    version.product.version = 2;
    for list in [
        vec![input(3, 2, &[])],
        vec![input(6, 2, &[])],
        vec![wrong],
        vec![version],
        vec![delegated],
        vec![input(1, 2, &[2]), input(2, 1, &[])],
    ] {
        let (data, digest) = cook(&list)?;
        assert!(pack.mount_mod(Cursor::new(data), digest, 1024).is_err());
    }
    let mut corrupt = overlay;
    corrupt[0] = 8;
    assert!(pack.mount_mod(Cursor::new(corrupt), mod_pin, 1024).is_err());
    assert_eq!(pack.load(&[4], 512)?.iter().next().unwrap().1, &[1; 7]);
    assert_eq!(pack.window(1, 4, 2, 7)?.bytes(), &[1; 2]);
    pack.overlay.as_mut().unwrap().reader.get_mut()[1] ^= 1;
    assert!(pack.load(&[4], 512).is_err());
    pack.unmount_mod();
    assert_eq!(pack.load(&[4], 512)?.iter().next().unwrap().1, &[1; 3]);
    Ok(())
}
