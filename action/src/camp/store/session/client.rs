use super::{
    wire::{HEADER, Header, RequestFrame},
    *,
};
use std::{
    io::{Read, Write},
    time::Instant,
};

/// A synchronous, single-flight connection. Display clients keep it on a worker.
pub struct Client {
    connection: Option<TcpStream>,
    role: Role,
    clock: Clock,
    replica: Replica,
    pub joined: Update,
}

fn read(stream: &mut TcpStream, mut buf: &mut [u8], until: Instant) -> io::Result<()> {
    while !buf.is_empty() {
        let remaining = until.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        stream.set_read_timeout(Some(remaining))?;
        let n = stream.read(buf)?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        buf = &mut buf[n..];
    }
    Ok(())
}

fn exchange(stream: &mut TcpStream, req: RequestFrame) -> io::Result<(Header, Vec<u8>)> {
    stream.write_all(&req.encode()?)?;
    let deadline = Instant::now() + TIMEOUT;
    let mut buf = [0; HEADER];
    read(stream, &mut buf, deadline)?;
    let header = Header::read(&buf)?;
    let mut data = vec![0; header.bytes];
    read(stream, &mut data, deadline)?;
    Ok((header, data))
}

impl Client {
    pub fn join(addr: SocketAddrV4, role: Role) -> io::Result<Self> {
        Self::connect(addr, role, None)
    }
    pub fn resume(addr: SocketAddrV4, role: Role, previous: Replica) -> io::Result<Self> {
        Self::connect(addr, role, Some(previous))
    }
    fn connect(addr: SocketAddrV4, role: Role, replica: Option<Replica>) -> io::Result<Self> {
        check_address(addr)?;
        let mut stream = TcpStream::connect_timeout(&SocketAddr::V4(addr), TIMEOUT)?;
        stream.set_nodelay(true)?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        let (h, payload) = exchange(
            &mut stream,
            RequestFrame {
                role,
                from: replica.as_ref().map(|r| r.position),
                input: None,
            },
        )?;
        match h.outcome {
            Outcome::Occupied => {
                return Err(io::Error::new(
                    io::ErrorKind::AddrInUse,
                    "Settlement seat is already occupied",
                ));
            }
            Outcome::Synced => {}
            _ => return Err(invalid("Settlement join denied")),
        }
        if replica.is_some() && h.delivery == Delivery::Snapshot {
            return Err(invalid(
                "Cannot prove continuity. Join again to accept a full settlement",
            ));
        }
        let (next, joined) = Replica::accept(replica.as_ref(), h, &payload)?;
        Ok(Self {
            connection: Some(stream),
            role,
            clock: h.clock,
            replica: next
                .or(replica)
                .ok_or_else(|| invalid("Missing initial settlement"))?,
            joined,
        })
    }
    pub fn role(&self) -> Role {
        self.role
    }
    pub fn clock(&self) -> Clock {
        self.clock
    }
    pub fn replica(&self) -> &Replica {
        &self.replica
    }
    pub fn into_replica(self) -> Replica {
        self.replica
    }
    pub fn sync(&mut self) -> io::Result<Update> {
        self.request(None)
    }
    pub fn submit(&mut self, input: Input) -> io::Result<Update> {
        if !input.valid() {
            return Err(invalid("Invalid settlement input"));
        }
        self.request(Some(input))
    }
    fn request(&mut self, input: Option<Input>) -> io::Result<Update> {
        // A partial I/O failure leaves the next message boundary unknown.
        let mut stream = self
            .connection
            .take()
            .ok_or_else(|| invalid("Reconnect to the settlement"))?;
        let (header, data) = exchange(
            &mut stream,
            RequestFrame {
                role: self.role,
                from: Some(self.replica.position),
                input,
            },
        )?;
        if self.clock != header.clock || (input.is_none() != (header.outcome == Outcome::Synced)) {
            return Err(invalid("Unexpected settlement response"));
        }
        let (next, result) = Replica::accept(Some(&self.replica), header, &data)?;
        if result.outcome == Outcome::Applied
            && !result.inputs.iter().any(|(op, _)| Some(*op) == input)
        {
            return Err(invalid("Missing committed operation"));
        }
        if let Some(next) = next {
            self.replica = next;
        }
        self.connection = Some(stream);
        Ok(result)
    }
}
