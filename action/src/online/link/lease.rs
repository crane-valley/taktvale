//! One authenticated connection holds the room across individual seat renewals.
use super::{Active, Identity, Inbox, SocketAddr, invalid, transport};
use std::{
    io::{self, Read},
    sync::{Arc, Mutex, Weak, atomic::Ordering},
    thread,
    time::Duration,
};

pub(super) type Session = [u8; 16];

fn heartbeat(stream: &mut impl Read) -> io::Result<()> {
    let mut byte = [0];
    stream.read_exact(&mut byte)?;
    if byte != [1] {
        return Err(invalid("Unexpected room heartbeat"));
    }
    Ok(())
}

pub(super) fn monitor(
    id: &Identity,
    addresses: &[SocketAddr],
    active: &Active,
) -> io::Result<(Session, SocketAddr)> {
    let mut session = [0; 16];
    rustls::crypto::aws_lc_rs::default_provider()
        .secure_random
        .fill(&mut session)
        .map_err(|_| invalid("Cannot assign a room session"))?;
    let mut control = transport::register(id, addresses, 0, &session)?;
    let endpoint = control.sock.socket.peer_addr()?;
    let lost = active.lost.clone();
    let live = Arc::downgrade(&active.errors);
    thread::Builder::new()
        .name("play-room".into())
        .spawn(move || {
            while live.strong_count() > 0 {
                control.sock.wait(transport::HANDSHAKE);
                if transport::ready(&mut control)
                    .and_then(|_| heartbeat(&mut control))
                    .is_err()
                {
                    lost.store(true, Ordering::Release);
                    eprintln!("Lost the room relay. Stopping at the last committed position.");
                    break;
                }
                thread::sleep(Duration::from_secs(2));
            }
        })?;
    Ok((session, endpoint))
}

#[derive(Default)]
pub(super) struct Owner(Mutex<Weak<Session>>);

impl Owner {
    fn assign(&self, session: Session) -> io::Result<Arc<Session>> {
        let mut slot = self.0.lock().map_err(|_| invalid("Room interrupted"))?;
        if slot.strong_count() != 0 {
            return Err(invalid("The room already has a host"));
        }
        let owner = Arc::new(session);
        *slot = Arc::downgrade(&owner);
        Ok(owner)
    }

    pub(super) fn hold(&self, mut peer: Inbox, session: Session) -> io::Result<()> {
        let _owner = self.assign(session)?;
        transport::ready(&mut peer)?;
        loop {
            peer.sock.wait(transport::HANDSHAKE * 2);
            heartbeat(&mut peer)?;
            transport::ready(&mut peer)?;
        }
    }

    pub(super) fn reservation(&self, session: Session) -> io::Result<Weak<Session>> {
        let slot = self.0.lock().map_err(|_| invalid("Room interrupted"))?;
        if slot.upgrade().as_deref() != Some(&session) {
            return Err(invalid("Not the current host"));
        }
        Ok(slot.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_room_outlives_all_waiting_seats_but_expires_with_the_control_channel() {
        let relay = Owner::default();
        let host = relay.assign([1; 16]).unwrap();
        drop(relay.reservation([1; 16]).unwrap());
        assert!(relay.assign([2; 16]).is_err());
        assert!(relay.reservation([2; 16]).is_err());
        let pending = relay.reservation([1; 16]).unwrap();
        drop(host);
        let _next = relay.assign([2; 16]).unwrap();
        assert!(pending.upgrade().is_none());
        assert!(relay.reservation([1; 16]).is_err());
        assert!(relay.reservation([2; 16]).is_ok());
    }
}
