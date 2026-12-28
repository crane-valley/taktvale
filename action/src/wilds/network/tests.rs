use super::*;
use crate::{
    party::{TURN_BUDGET, address, read_before, read_slice_before},
    wilds::{
        Plan, SAMPLE,
        feed::{MAX_PACKET, Replica},
        sleep::{self, Operation},
    },
};
use std::{
    env, fs,
    io::{self, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    thread,
    time::Instant,
};

struct Scratch(PathBuf);
impl Scratch {
    fn open() -> io::Result<Self> {
        static ID: AtomicU32 = AtomicU32::new(0);
        let root = env::temp_dir().join(format!(
            "wild observers test {} {}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root)?;
        Ok(Self(root))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn model() -> Plan {
    Plan::read(SAMPLE.as_bytes()).unwrap()
}

fn first_frame(stream: &mut TcpStream, replica: &mut Replica) -> io::Result<[u8; ACK]> {
    let deadline = Instant::now() + TURN_BUDGET;
    let len = u16::from_le_bytes(read_before(stream, deadline)?);
    assert!(usize::from(len) <= MAX_PACKET);
    let mut data = vec![0; len as usize];
    read_slice_before(stream, deadline, &mut data)?;
    let frame = replica.apply(&data).map_err(invalid)?;
    assert!(frame.full);
    let current = replica.view().unwrap();
    Ok(receipt(current.tick(), Some(frame.checksum)))
}

#[test]
fn abandoning_a_stream_or_not_confirming_its_views_cannot_advance_the_world() -> io::Result<()> {
    let tmp = Scratch::open()?;
    let path = &tmp.0.join("valley");
    let original = sleep::run(model(), path, Operation::Save(0))?;
    let tip = original["tip"].as_str().unwrap();
    for failure in [
        "lost",
        "checksum",
        "late tick",
        "request on full",
        "request twice",
    ] {
        let (tx, rx) = mpsc::channel();
        thread::scope(|scope| -> io::Result<()> {
            let host = scope.spawn(move || {
                broadcast(
                    model(),
                    Broadcast {
                        tip,
                        stop: 12,
                        directory: path,
                        port: 0,
                        slots: &[0],
                    },
                    |port, _| {
                        tx.send(port).unwrap();
                        Ok(())
                    },
                )
            });
            let port = rx.recv_timeout(TURN_BUDGET).unwrap();
            let mut stream = TcpStream::connect(address(port))?;
            connect(&stream)?;
            let mut replica = Replica::from_plan(model(), 0).unwrap();
            stream.write_all(&hello(0, replica.source(), tip))?;
            let _ = read_before::<START>(&mut stream, Instant::now() + TURN_BUDGET)?;
            let mut ack = first_frame(&mut stream, &mut replica)?;
            match failure {
                "lost" => stream.write_all(&ack)?,
                "checksum" => {
                    ack[12] ^= 1;
                    stream.write_all(&ack)?;
                }
                "late tick" => {
                    ack[1] = 6;
                    stream.write_all(&ack)?;
                }
                "request on full" => stream.write_all(&receipt(0, None))?,
                "request twice" => {
                    stream.write_all(&ack)?;
                    let end = Instant::now() + TURN_BUDGET;
                    let len = u16::from_le_bytes(read_before(&mut stream, end)?);
                    let mut frame = vec![0; len as usize];
                    read_slice_before(&mut stream, end, &mut frame)?;
                    assert!(!replica.apply(&frame).map_err(invalid)?.full);
                    stream.write_all(&receipt(6, None))?;
                    let mut empty = Replica::from_plan(model(), 0).unwrap();
                    first_frame(&mut stream, &mut empty)?;
                    stream.write_all(&receipt(6, None))?;
                }
                _ => unreachable!(),
            }
            drop(stream);
            assert!(host.join().unwrap().is_err());
            Ok(())
        })?;
        let inspected = sleep::run(model(), path, Operation::Check)?;
        assert_eq!(inspected["tip"], original["tip"]);
        assert_eq!(inspected["state"], original["state"]);
    }
    Ok(())
}

#[test]
fn reject_an_unbounded_or_short_frame_before_confirming_a_view() -> io::Result<()> {
    let tip = "a".repeat(64);
    for size in [0, 1, MAX_PACKET + 1] {
        let listener = TcpListener::bind(address(0))?;
        let port = listener.local_addr()?.port();
        thread::scope(|s| -> io::Result<()> {
            let guest = s.spawn(|| {
                follow(
                    model(),
                    Follow {
                        tip: &tip,
                        port,
                        slot: 0,
                        track: None,
                        forget_after: None,
                    },
                )
            });
            let (mut stream, _) = listener.accept()?;
            let _ = read_before::<HELLO>(&mut stream, Instant::now() + TURN_BUDGET)?;
            stream.write_all(b"RWL1")?;
            stream.write_all(&0u32.to_le_bytes())?;
            stream.write_all(&6u32.to_le_bytes())?;
            stream.write_all(&(size as u16).to_le_bytes())?;
            drop(stream);
            assert!(guest.join().unwrap().is_err());
            Ok(())
        })?;
    }
    Ok(())
}
