use std::io::{self, Cursor, Read, Seek, SeekFrom};
use taktvale_action::{
    camp::{self, Camp, History, Plan, store::session},
    frontier::{self, Button, Commands, Journal, Mission, campaign::outline, crew::Recording},
};
use taktvale_expedition::{
    self as trip, book, game, identity, plan,
    ranges::{self, Index, Input, MAX_PAGE, Span},
};

const EMBERFORD: &[u8] =
    include_bytes!("../../../action/tests/frame_schema/published/emberford.json");
const ALDER: &[u8] =
    include_bytes!("../../../action/tests/frame_schema/published/hearthstead.json");

fn index(bytes: &[u8]) -> Index<'_> {
    Index::open(bytes, &identity(bytes)).unwrap()
}

fn build(product: &[u8]) -> Vec<u8> {
    ranges::build(product, &identity(product)).unwrap()
}

// A read outside the selected span fails even when the complete file is sound.
struct Only<'a> {
    source: Cursor<&'a [u8]>,
    offset: usize,
    limit: usize,
    interrupted: bool,
    bytes: usize,
}

impl<'a> Only<'a> {
    fn new(bytes: &'a [u8], span: Span) -> Self {
        Self {
            source: Cursor::new(bytes),
            offset: span.offset(),
            limit: span.size(),
            interrupted: false,
            bytes: 0,
        }
    }
}

impl Seek for Only<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.source.seek(pos)
    }
}

impl Read for Only<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        assert_eq!(self.source.position() as usize, self.offset + self.bytes);
        if !self.interrupted {
            self.interrupted = true;
            return Err(io::ErrorKind::Interrupted.into());
        }
        if self.bytes == self.limit {
            return Ok(0);
        }
        let n = 11.min(buf.len()).min(self.limit - self.bytes);
        let got = self.source.read(&mut buf[..n])?;
        self.bytes += got;
        Ok(got)
    }
}

fn replay_pages(product: &[u8], directory: &[u8], mut apply: impl FnMut(u32, Input)) {
    // Start both buffers at an odd address. No native alignment may be assumed.
    let p = [&[0u8][..], product].concat();
    let d = [&[0u8][..], directory].concat();
    let product = &p[1..];
    let checked = index(&d[1..]);
    assert_eq!(checked.product_id(), blake3::hash(product));
    assert_eq!(checked.product_len(), product.len());
    assert!(checked.book().is_err());
    let mut next = 0;
    let mut scratch = [0xa5; MAX_PAGE + 1];
    while next < checked.count() {
        let page = checked.page(next).unwrap();
        let span = page.span();
        assert_eq!(page.first(), next);
        let view = page.view(product).unwrap();
        let raw = span.view(product).unwrap();
        assert_eq!(raw.as_ptr(), product[span.offset()..].as_ptr());
        assert_eq!(raw.len(), span.size());
        let read = {
            let mut file = Only::new(product, span);
            let verified = page.read(&mut file, &mut scratch[1..]).unwrap();
            assert_eq!(file.bytes, span.size());
            verified
        };
        assert!(read.get(next.wrapping_sub(1)).is_err());
        for at in next..next + page.count() {
            assert_eq!(checked.page(at).unwrap().span().offset(), span.offset());
            let input = read.get(at).unwrap();
            assert_eq!(view.get(at).unwrap(), input);
            apply(at, input);
        }
        next += page.count();
        assert!(read.get(next).is_err());
    }
    assert_eq!(next, checked.count());
    assert!(checked.page(next).is_err());
    assert!(checked.page(u32::MAX).is_err());
    assert_eq!(scratch[0], 0xa5);
}

#[test]
fn published_inputs_replay_from_individual_pages_and_keep_both_histories() {
    let recording = Recording::read(EMBERFORD).unwrap();
    let product = trip::cook(&recording).unwrap();
    assert_eq!(
        identity(&product),
        "57a5e162db33e439522d3aeaf95294cbd00dfdefb0fd1b9000d4c10aff6c8c45"
    );
    let directory = build(&product);
    assert_eq!(
        identity(&directory),
        "34d754383582c46262cb50dc26c8df090484b7ffdeb7720f51e3eff2051b3cf4"
    );
    assert_eq!(index(&directory).count(), 3518);
    let save = recording.local();
    let mut journal = Journal::new(save.mission.clone()).unwrap();
    replay_pages(&product, &directory, |at, input| {
        let Input::Turn(cmd) = input else { panic!() };
        assert_eq!(cmd, save.at(at).unwrap());
        journal.step(cmd).unwrap();
    });
    assert_eq!(&journal.save(), save);

    let source = Plan::read(ALDER).unwrap();
    let product = plan::cook(&source).unwrap();
    assert_eq!(
        identity(&product),
        "1cd842493c77642742b43d315c14e41565f1699e59297a487aa16a18759df92d"
    );
    let directory = build(&product);
    assert_eq!(
        identity(&directory),
        "fee98a3fdf7a0b498f9b831154be9b7c8ddeae0010cea9c56e6ec18cd20a7ca5"
    );
    assert_eq!(index(&directory).count(), 83);
    let loaded = plan::open(&product, &identity(&product)).unwrap();
    assert_eq!(loaded.plan, source);
    let mut camp = Camp::new(source.map.clone()).unwrap();
    let mut history = History::new(&camp);
    replay_pages(&product, &directory, |at, input| {
        let Input::Operation(op) = input else {
            panic!()
        };
        assert_eq!(op, source.inputs[at as usize]);
        let reply = camp.apply(op);
        history.record(&camp, op, &reply).unwrap();
    });
    assert_eq!(camp.digest(), loaded.state);
    assert_eq!(history.digest(), loaded.trace);
    assert_eq!(
        loaded.state,
        "15b7654a4174e4e32731cca0bdca1297163ed44fede35705f327b4365b2c969d"
    );
}

fn turns(ticks: u32, run: u32) -> Vec<u8> {
    let mut trip = Journal::new(Mission::read(frontier::SAMPLE.as_bytes()).unwrap()).unwrap();
    for t in 0..ticks {
        let mut cmd = Commands::default();
        cmd[0].button = if (t / run).is_multiple_of(2) {
            Button::Jump
        } else {
            Button::Dodge
        };
        trip.step(cmd).unwrap();
    }
    trip::cook(&Recording::capture(trip, None).unwrap()).unwrap()
}

#[test]
fn zero_one_full_and_short_pages_use_logical_positions() {
    for (n, run) in [
        (0, 1),
        (1, 1),
        (31, 1),
        (32, 1),
        (33, 1),
        (64, 2),
        (200, 3),
        (400, 400),
    ] {
        let bytes = turns(n, run);
        let side = build(&bytes);
        let loaded = trip::open(&bytes, &identity(&bytes)).unwrap();
        assert_eq!(index(&side).count(), n);
        replay_pages(&bytes, &side, |at, input| {
            assert_eq!(input, Input::Turn(loaded.recording.local().at(at).unwrap()));
        });
    }
    let mut source = Plan::read(ALDER).unwrap();
    for count in [0, 1, 32, 33, camp::MAX_ACTIONS] {
        source.inputs = vec![camp::Input::Advance(1); count];
        let bytes = plan::cook(&source).unwrap();
        let side = build(&bytes);
        assert_eq!(index(&side).count() as usize, count);
        replay_pages(&bytes, &side, |at, input| {
            assert_eq!(input, Input::Operation(source.inputs[at as usize]));
        });
    }
    source.inputs.push(camp::Input::Advance(1));
    assert!(plan::cook(&source).is_err());
}

#[test]
fn a_world_tick_beyond_u32_keeps_the_same_local_positions() {
    use taktvale_action::{
        frontier::crew::Placement,
        space3::{Position, WorldAnchor, WorldTick},
    };

    let mut journal = Journal::new(Mission::read(frontier::SAMPLE.as_bytes()).unwrap()).unwrap();
    for _ in 0..65 {
        journal.step(journal.game().scripted()).unwrap();
    }
    let original = journal.save();
    let local = trip::cook(&Recording::Local(original.clone())).unwrap();
    let at = Placement {
        anchor: WorldAnchor::new(Position::new([-4_096_000_001, 153, 8_192_000_007]).unwrap()),
        first_tick: WorldTick(u64::from(u32::MAX) + 1),
    };
    let placed = trip::cook(&Recording::capture(journal, Some(at)).unwrap()).unwrap();
    let local_dir = build(&local);
    let placed_dir = build(&placed);
    assert_ne!(identity(&local_dir), identity(&placed_dir));
    let local_page = index(&local_dir).page(64).unwrap();
    let placed_page = index(&placed_dir).page(64).unwrap();
    assert_eq!(placed_page.span().offset(), local_page.span().offset() + 32);
    assert_eq!(placed_page.span().digest(), local_page.span().digest());
    assert!(placed_page.view(&local).is_err());
    replay_pages(&placed, &placed_dir, |pos, input| {
        assert_eq!(input, Input::Turn(original.at(pos).unwrap()));
    });
}

#[test]
fn interrupted_reads_retry_but_short_damaged_or_resized_sources_fail_closed() {
    let mut product = plan::cook(&Plan::read(ALDER).unwrap()).unwrap();
    let directory = build(&product);
    let index = index(&directory);
    let page = index.page(70).unwrap();
    let span = page.span();
    assert_eq!((page.first(), page.count(), span.size()), (64, 19, 456));
    let mut scratch = [0; MAX_PAGE];
    let mut file = Only::new(&product, span);
    assert!(
        page.read(&mut file, &mut scratch[..span.size() - 1])
            .is_err()
    );
    assert_eq!(file.bytes, 0);
    file.limit -= 1;
    assert!(page.read(&mut file, &mut scratch).is_err());
    assert_eq!(file.bytes, span.size() - 1);

    let first = page.view(&product).unwrap().get(70).unwrap();
    let expected = identity(&product);
    product[0] ^= 1;
    assert_eq!(page.view(&product).unwrap().get(70).unwrap(), first);
    assert!(plan::open(&product, &expected).is_err());
    assert!(ranges::build(&product, &expected).is_err());
    assert!(ranges::build(&product, &identity(&product)).is_err());
    product[0] ^= 1;
    product[span.offset()] ^= 1;
    assert!(page.view(&product).is_err());
    assert!(page.read(&mut Cursor::new(&product), &mut scratch).is_err());
    product[span.offset()] ^= 1;
    assert_eq!(
        page.read(&mut Cursor::new(&product), &mut scratch)
            .unwrap()
            .get(70)
            .unwrap(),
        first
    );

    product.push(0);
    assert!(page.view(&product).is_err());
    assert!(page.read(&mut Cursor::new(&product), &mut scratch).is_err());
    product.truncate(product.len() - 2);
    assert!(index.page(0).unwrap().view(&product).is_err());
    assert!(
        index
            .page(0)
            .unwrap()
            .read(&mut Cursor::new(product), &mut scratch)
            .is_err()
    );
}

#[test]
fn common_and_opaque_client_ranges_are_independent_and_pinned() {
    let source = outline::compose(outline::REEDGLASS).unwrap();
    let scene = include_bytes!("../../../viewer/bellback/examples/trail.json");
    let mut product = game::cook(&source, scene).unwrap();
    let common = book::cook(&source).unwrap();
    let book_id = identity(&common);
    let expected = identity(&product);
    let directory = build(&product);
    let index = index(&directory);
    assert_eq!(index.count(), 0);
    assert!(index.page(0).is_err());
    assert!(index.scene(&identity(scene)).is_err());
    let shared = index.book().unwrap();
    let client = index.scene(&book_id).unwrap();
    for (span, data) in [(shared, common.as_slice()), (client, scene.as_slice())] {
        let mut scratch = vec![0; span.size()];
        let mut file = Only::new(&product, span);
        assert_eq!(span.read(&mut file, &mut scratch).unwrap(), data);
        assert_eq!(span.view(&product).unwrap(), data);
        assert_eq!(file.bytes, data.len());
    }
    product[shared.offset()] ^= 1;
    assert!(shared.view(&product).is_err());
    assert_eq!(client.view(&product).unwrap(), scene);
    assert!(game::open(&product, &expected).is_err());
    product[shared.offset()] ^= 1;
    product[client.offset()] ^= 1;
    assert!(client.view(&product).is_err());
    let bytes = shared.view(&product).unwrap();
    assert_eq!(book::open(bytes, &book_id).unwrap().book.id(), source.id());
    assert!(game::open(&product, &expected).is_err());
    assert!(ranges::build(&product, &identity(&product)).is_err());
    for byte in [8, 16, 20, 24, 28, 64 + 4, 64 + 16, 112 + 16, 160 + 16] {
        let mut changed = directory.clone();
        changed[byte] ^= 1;
        assert!(Index::open(&changed, &identity(&changed)).is_err());
    }
}

fn set(b: &mut [u8], offset: usize, n: u32) {
    b[offset..offset + 4].copy_from_slice(&n.to_le_bytes());
}

#[test]
fn reject_rehashed_bad_directories_before_any_payload_access() {
    let product = plan::cook(&Plan::read(ALDER).unwrap()).unwrap();
    let directory = build(&product);
    let reject = |d: &[u8]| assert!(Index::open(d, &identity(d)).is_err());
    assert!(Index::open(&directory, &identity(&product)).is_err());
    assert!(Index::open(&directory, &identity(&directory).to_uppercase()).is_err());
    assert!(Index::open(&directory, "no").is_err());
    for end in 0..directory.len() {
        reject(&directory[..end]);
    }
    reject(&[directory.as_slice(), &[0]].concat());
    reject(&vec![0; ranges::MAX_INDEX + 1]);
    for offset in [
        0, 8, 16, 20, 24, 28, 64, 68, 72, 76, 112, 116, 120, 124, 160, 164, 168, 172, 208, 212,
        216, 220,
    ] {
        let mut bad = directory.clone();
        set(&mut bad, offset, u32::MAX);
        reject(&bad);
    }
    for at in [112, 160] {
        for delta in [-1, 1] {
            let mut bad = directory.clone();
            let n = u32::from_le_bytes(bad[at..at + 4].try_into().unwrap());
            set(&mut bad, at, n.checked_add_signed(delta).unwrap());
            reject(&bad);
        }
    }
    // No gaps, total bytes and counts still correct. The table origin or record
    // boundaries are off by one, or the middle page is short.
    for shift in [1, 24] {
        let mut bad = directory.clone();
        set(&mut bad, 116, 768 - shift);
        set(&mut bad, 160, 1408 - shift);
        set(&mut bad, 164, 768 + shift);
        reject(&bad);
    }
    let mut wrong = directory.clone();
    set(&mut wrong, 68, 641);
    set(&mut wrong, 112, 641);
    set(&mut wrong, 116, 767);
    reject(&wrong);
    let mut trailing = directory.clone();
    trailing.extend([0; 48]);
    set(&mut trailing, 28, 5);
    reject(&trailing);
}

#[test]
fn reject_rehashed_bad_records_and_lying_runs() {
    for (mut product, mode) in [
        (plan::cook(&Plan::read(ALDER).unwrap()).unwrap(), 0),
        (turns(65, 1), 1),
        (turns(200, 3), 2),
        (turns(200, 3), 3),
        (turns(200, 3), 4),
    ] {
        let mut dir = build(&product);
        let span = index(&dir).page(0).unwrap().span();
        let page = &mut product[span.offset()..][..span.size()];
        match mode {
            0 => page[session::INPUT_BYTES - 1] = 0xff,
            1 => page[..3].fill(0xff),
            2 => page[3..5].fill(0),
            3 => page[3] += 1,
            _ => page.copy_within(..3, 5),
        }
        dir[128..160].copy_from_slice(blake3::hash(page).as_bytes());
        dir[32..64].copy_from_slice(blake3::hash(&product).as_bytes());
        let page = index(&dir).page(0).unwrap();
        assert!(page.view(&product).and_then(|v| v.get(0)).is_err());
        assert!(ranges::build(&product, &identity(&product)).is_err());
    }
}

#[test]
fn complete_plan_reader_bounds_every_section_and_rechecks_play() {
    let mut source = Plan::read(ALDER).unwrap();
    let product = plan::cook(&source).unwrap();
    let reject = |bytes: &[u8]| assert!(plan::open(bytes, &identity(bytes)).is_err());
    assert!(plan::open(&product, &identity(ALDER)).is_err());
    for end in [0, 7, 76, 126, 127, 128, 639, 640, product.len() - 1] {
        reject(&product[..end]);
    }
    reject(&[product.as_slice(), &[0]].concat());
    reject(&vec![0; plan::MAX_PLAN + 1]);
    for at in [0, 8, 12, 44, 76, 78, 125, 126, 127, 136, 137, 138, 139, 640] {
        let mut bad = product.clone();
        bad[at] = 0xff;
        reject(&bad);
    }
    let mut swapped = product.clone();
    swapped[640..664].copy_from_slice(&session::encode_input(camp::Input::Advance(1)).unwrap());
    reject(&swapped);
    source.inputs[0] = camp::Input::Advance(0);
    assert!(plan::cook(&source).is_err());
    source.inputs.clear();
    source.map.sources[0].period = 0;
    assert!(plan::cook(&source).is_err());
}
