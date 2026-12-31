use super::{
    wire::{Commit, Frame, GREETING, Greeting, Message},
    *,
};
use crate::{
    binary::{WriteResult, Writer},
    journal::{
        Journal, Position, hex,
        tests::{Sum, run, sum},
    },
    socket::address,
};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::TcpStream,
};

const TERMS: Terms = Terms {
    seats: 0b111,
    settings: 9,
};

impl<const N: u64> Hosted for Sum<N> {
    fn show(&self, _: u64, _: &mut dyn FnMut(&dyn Scene)) {}
}

fn host(events: usize) -> Session<Sum> {
    let mut journal = sum();
    journal.append(&run(0..events)).unwrap();
    Session::listen(journal, 0, TERMS).unwrap()
}

fn serve<W: Hosted<Event = [u8; 5]>>(host: &mut Session<W>) {
    host.poll().unwrap();
    while let Some(taken) = host.take(|_, _| true) {
        if let Request::Submit { body, .. } = &taken.request {
            host.commit(&[body[..].try_into().unwrap()]).unwrap();
        }
        host.answer(&taken, taken.seat);
    }
}

fn join<W: World>(
    host: &mut Session<Sum>,
    seat: u8,
    known: &mut Option<Journal<W>>,
) -> io::Result<Guest<W>> {
    let port = host.port().unwrap();
    Guest::join(port, seat, known, || {
        serve(host);
        false
    })
}

fn refused(result: io::Result<Guest<Sum>>) -> Option<Refusal> {
    Refusal::of(&result.err()?)
}

fn settle(host: &mut Session<Sum>, guests: &mut [&mut Guest<Sum>]) -> Vec<Vec<(u32, u8)>> {
    let mut answers = vec![vec![]; guests.len()];
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        serve(host);
        for (guest, answers) in guests.iter_mut().zip(&mut answers) {
            answers.extend(guest.poll().unwrap().answers);
        }
        let at = host.journal().position();
        if host.take(|_, _| true).is_none() && guests.iter().all(|g| g.journal().position() == at) {
            thread::sleep(Duration::from_millis(5));
            serve(host);
            for (guest, answers) in guests.iter_mut().zip(&mut answers) {
                answers.extend(guest.poll().unwrap().answers);
            }
            if host.journal().position() == at {
                return answers;
            }
        }
        assert!(Instant::now() < deadline);
    }
}

fn finish(host: Session<Sum>, guests: &mut [&mut Guest<Sum>]) -> (Journal<Sum>, Traffic) {
    let ending = thread::spawn(|| host.finish().unwrap());
    while !ending.is_finished() {
        for guest in &mut *guests {
            guest.poll().unwrap();
        }
        thread::sleep(Duration::from_millis(1));
    }
    ending.join().unwrap()
}

struct Raw(TcpStream);

impl Raw {
    fn new(host: &mut Session<Sum>, seat: u8) -> Self {
        let greeting = Greeting {
            identity: identity::<Sum>(),
            seat,
            known: None,
        };
        Self::open(host, &greeting.encode().unwrap())
    }

    fn open(host: &mut Session<Sum>, bytes: &[u8]) -> Self {
        let mut stream = TcpStream::connect(address(host.port().unwrap())).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        stream.write_all(bytes).unwrap();
        Self(stream)
    }

    fn send(&mut self, message: &Message<'_>) {
        let mut bytes = vec![];
        message.write(&mut bytes);
        self.0.write_all(&bytes).unwrap();
    }

    fn kept(&mut self, host: &mut Session<Sum>) -> bool {
        for _ in 0..3 {
            serve(host);
            let mut bytes = [0; 4096];
            match self.0.read(&mut bytes) {
                Ok(0) => return false,
                Ok(_) => {}
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(_) => return false,
            }
        }
        true
    }
}

#[test]
fn guests_follow_the_host_from_nothing_to_the_end() {
    let mut host = host(5);
    let mut one = join(&mut host, 1, &mut None).unwrap();
    let mut two = join(&mut host, 2, &mut None).unwrap();
    let mut watcher = join(&mut host, 0, &mut None).unwrap();
    assert_eq!((one.settings(), host.ready()), (9, 0b11));
    assert!(watcher.submit(5, &[1; 5]).is_err());

    host.show_seats(0b11);
    let first = one.submit(5, &[1; 5]).unwrap();
    let second = one.submit(5, &[2; 5]).unwrap();
    let third = one.sync().unwrap();
    two.submit(5, &[3; 5]).unwrap();
    let answers = settle(&mut host, &mut [&mut one, &mut two, &mut watcher]);
    assert_eq!(answers[0], [(first, 1), (second, 1), (third, 0)]);
    assert_eq!((answers[1].len(), answers[2].len()), (1, 0));
    assert_eq!(host.journal().position().at, 8);
    assert_eq!((one.seats(), watcher.seats()), (0b11, 0b11));

    let (journal, traffic) = finish(host, &mut [&mut one, &mut two, &mut watcher]);
    assert_eq!((traffic.receipts, traffic.lost), (3, 0));
    for guest in [&one, &two, &watcher] {
        assert!(guest.ended());
        assert_eq!(guest.journal().stamp(), journal.stamp());
    }
    assert!(one.submit(8, &[1; 5]).is_err());
}

#[test]
fn a_known_world_gets_only_what_it_misses() {
    let mut host = host(10_000);
    let mut away = join(&mut host, 1, &mut None).unwrap();
    assert_eq!(away.traffic().catchup, 10_000);
    settle(&mut host, &mut [&mut away]);
    let mut known = away.into_journal();
    host.commit(&run(0..7)).unwrap();

    let back = join(&mut host, 1, &mut known).unwrap();
    assert_eq!(back.traffic().catchup, 7);
    assert_eq!(back.journal().position(), host.journal().position());

    let mut other = sum::<31>();
    other.append(&run(1..4)).unwrap();
    let mut known = Some(other);
    assert_eq!(
        refused(join(&mut host, 2, &mut known)),
        Some(Refusal::History)
    );
    assert_eq!(known.unwrap().position().at, 3);
}

#[test]
fn a_host_says_why_it_refuses() {
    let mut host = host(0);
    let other = join::<Sum<7>>(&mut host, 1, &mut None).err().unwrap();
    assert_eq!(Refusal::of(&other), Some(Refusal::Build));
    let seated = join::<Sum>(&mut host, 1, &mut None).unwrap();
    assert_eq!(refused(join(&mut host, 1, &mut None)), Some(Refusal::Taken));
    for seat in [4, 5, 6, 255] {
        assert_eq!(
            refused(join(&mut host, seat, &mut None)),
            Some(Refusal::Seat)
        );
    }
    let watchers: Vec<_> = (0..4)
        .map(|_| join::<Sum>(&mut host, 0, &mut None).unwrap())
        .collect();
    assert_eq!(refused(join(&mut host, 0, &mut None)), Some(Refusal::Full));
    join::<Sum>(&mut host, 2, &mut None).unwrap();
    drop((seated, watchers));
    join::<Sum>(&mut host, 1, &mut None).unwrap();
}

#[test]
fn a_long_history_and_a_deaf_guest_hold_up_nobody() {
    let mut host = host(120_000);
    let mut deaf = Raw::new(&mut host, 3);
    let mut player = join(&mut host, 1, &mut None).unwrap();
    let mut slow = None;
    let port = host.port().unwrap();
    let joining = thread::spawn(move || Guest::<Sum>::join(port, 2, &mut slow, || false));
    let mut turns = 0;
    while !joining.is_finished() || turns < 50 {
        let number = player.submit(0, &[7; 5]).unwrap();
        let start = Instant::now();
        loop {
            serve(&mut host);
            if player.poll().unwrap().answers.contains(&(number, 1)) {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(2));
        }
        turns += 1;
    }
    let mut late = joining.join().unwrap().unwrap();
    settle(&mut host, &mut [&mut player, &mut late]);
    assert_eq!(late.journal().stamp(), host.journal().stamp());
    assert!(deaf.kept(&mut host));
}

#[test]
fn a_guest_that_breaks_the_protocol_is_dropped() {
    let unready: [&[Message]; 3] = [
        &[Message::Submit {
            at: 0,
            body: &[1; 5],
        }],
        &[Message::Receipt([0; 32])],
        &[Message::Ready, Message::Ready],
    ];
    for messages in unready {
        let mut host = host(3);
        let mut peer = Raw::new(&mut host, 1);
        assert!(peer.kept(&mut host));
        for message in messages {
            peer.send(message);
        }
        assert!(!peer.kept(&mut host));
        assert_eq!((host.ready(), host.traffic().lost), (0, 1));
    }

    let mut host = host(3);
    let mut early = Raw::new(&mut host, 1);
    early.send(&Message::Ready);
    assert!(!early.kept(&mut host));
    let mut noise = Raw::open(&mut host, &[0xff; GREETING]);
    assert!(!noise.kept(&mut host));
    assert_eq!(host.traffic().rejected, 1);

    let mut busy = Raw::new(&mut host, 1);
    assert!(busy.kept(&mut host));
    busy.0.write_all(&[2; 500]).unwrap();
    for _ in 0..4 {
        host.poll().unwrap();
    }
    assert!(busy.kept(&mut host));
    assert!(host.traffic().received < 2048);

    let mut full = Raw::new(&mut host, 2);
    assert!(full.kept(&mut host));
    for _ in 0..16 {
        full.send(&Message::Sync);
    }
    let start = Instant::now();
    while host.traffic().received < 2048 && start.elapsed() < Duration::from_millis(50) {
        host.poll().unwrap();
    }
    let lost = host.traffic().lost;
    drop(full);
    while host.traffic().lost == lost {
        assert!(start.elapsed() < Duration::from_secs(5));
        host.poll().unwrap();
    }
}

#[test]
fn a_guest_notices_that_its_world_differs() {
    struct Skewed(Sum);
    impl World for Skewed {
        const FORMAT: [u8; 8] = Sum::<31>::FORMAT;
        const RULES: Hash = Sum::<31>::RULES;
        const CHECK: u64 = 4;
        type Event = [u8; 5];
        type Effect = ();
        fn start(bytes: &[u8]) -> io::Result<Self> {
            Sum::start(bytes).map(Self)
        }
        fn write(event: [u8; 5], out: &mut Writer<'_>) -> WriteResult<()> {
            Sum::<31>::write(event, out)
        }
        fn read(bytes: &[u8]) -> io::Result<[u8; 5]> {
            Sum::<31>::read(bytes)
        }
        fn apply(&mut self, event: [u8; 5]) -> io::Result<()> {
            self.0.apply(event.map(|b| b + 1)).map(drop)
        }
        fn digest(&self) -> Hash {
            self.0.digest()
        }
    }
    let mut host = host(0);
    let mut known = None;
    let mut guest = join::<Skewed>(&mut host, 1, &mut known).unwrap();
    host.commit(&run(0..4)).unwrap();
    let error = loop {
        serve(&mut host);
        if let Err(e) = guest.poll() {
            break e;
        }
    };
    assert_eq!(error.kind(), ErrorKind::InvalidData);
    assert!(guest.into_journal().is_none());

    assert!(join::<Skewed>(&mut host, 2, &mut known).is_err());
    assert!(known.is_none());
}

#[test]
fn a_failed_commit_ends_the_session_untold() {
    let mut host = host(2);
    let mut guest = join::<Sum>(&mut host, 1, &mut None).unwrap();
    assert!(host.commit(&[[1; 5], [13; 5]]).is_err());
    assert!(host.poll().is_err());
    assert!(host.finish().is_err());
    while guest.poll().is_ok() {
        thread::sleep(Duration::from_millis(1));
    }
    assert!(!guest.ended());
    assert_eq!(guest.journal().position().at, 2);
}

#[test]
fn frames_have_one_form() {
    let position = Position {
        at: 7,
        tip: [3; 32],
    };
    for known in [None, Some(position)] {
        let greeting = Greeting {
            identity: [5; 32],
            seat: 2,
            known,
        };
        let mut bytes = greeting.encode().unwrap();
        assert_eq!(Greeting::decode(&bytes).unwrap().known, known);
        bytes[33] = 2;
        assert!(Greeting::decode(&bytes).is_err());
        bytes[33] = 0;
        assert_eq!(Greeting::decode(&bytes).is_err(), known.is_some());
    }
    let mut bytes = vec![];
    Message::Submit {
        at: 9,
        body: &[1, 2],
    }
    .write(&mut bytes);
    for end in 0..bytes.len() {
        assert!(Message::read(&bytes[..end]).unwrap().is_none());
    }
    assert_eq!(Message::read(&bytes).unwrap().unwrap().1, bytes.len());
    for wrong in [&[0][..], &[6], &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0]] {
        assert!(Message::read(wrong).is_err());
    }
    bytes[9] = 33;
    assert!(Message::read(&bytes).is_err());
    for wrong in [
        &[0, 6][..],
        &[3, 1, 0, 0, 0, 0, 0],
        &[3, 4, 0, 0, 0, 0, 0],
        &[3, 0, 0x20, 0, 0, 0, 0],
        &[3, 0, 0, 1, 0, 1, 0],
        &[2, 0xff, 0xff, 0xff, 0xff],
        &[5],
    ] {
        assert!(Frame::read(wrong).is_err());
    }
}

#[test]
fn changed_bytes_need_a_new_protocol_number() {
    let position = Position {
        at: 0x0102,
        tip: [3; 32],
    };
    let mut bytes = vec![];
    for known in [None, Some(position)] {
        let greeting = Greeting {
            identity: [5; 32],
            seat: 2,
            known,
        };
        bytes.extend(greeting.encode().unwrap());
    }
    let body = &[1, 2, 3][..];
    for message in [
        Message::Submit { at: 0x0304, body },
        Message::Sync,
        Message::Ready,
        Message::Ping,
        Message::Receipt([6; 32]),
    ] {
        message.write(&mut bytes);
    }
    for code in 0..6 {
        let refused = [0, code];
        let (frame, _) = Frame::read(&refused).unwrap().unwrap();
        let Frame::Refused(reason) = frame else {
            panic!("{code}")
        };
        bytes.extend(format!("{reason:?}").bytes());
    }
    for frame in [
        Frame::Welcome(9),
        Frame::Start(body),
        Frame::Commit(Commit {
            last: false,
            seats: 3,
            events: body,
            stamp: None,
        }),
        Frame::Commit(Commit {
            last: true,
            seats: 0,
            events: &[],
            stamp: Some([7; 32]),
        }),
        Frame::Answer {
            number: 0x0506,
            outcome: 4,
        },
    ] {
        frame.write(&mut bytes);
    }
    let world: Journal<Sum> = sum();
    bytes.extend(world.stamp());
    bytes.extend(identity::<Sum>());
    assert_eq!(
        (PROTOCOL, hex(&Sha256::digest(&bytes).into())),
        (
            1,
            String::from("bb58fc9e217f600d8744a40eb5c9751c28fa7857b1be9bfcdd31ea654d70b82f")
        )
    );
}
