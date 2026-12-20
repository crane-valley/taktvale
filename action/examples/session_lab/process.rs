use super::{Reply, Request, Result, Role};
use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, SyncSender},
    time::Duration,
};

const LIMIT: usize = 65_536;
fn read<T: serde::de::DeserializeOwned>(reader: &mut impl BufRead) -> Result<Option<T>> {
    let mut line = Vec::new();
    if reader.take(LIMIT as u64 + 1).read_until(b'\n', &mut line)? == 0 {
        return Ok(None);
    }
    if line.len() > LIMIT || line.last() != Some(&b'\n') {
        return Err("Invalid frame".into());
    }
    Ok(Some(serde_json::from_slice(&line)?))
}
fn send(writer: &mut impl Write, message: &impl serde::Serialize) -> Result<()> {
    let bytes = serde_json::to_vec(message)?;
    if bytes.len() >= LIMIT {
        return Err("Frame too long".into());
    }
    writer.write_all(&bytes)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    Ok(())
}
pub(super) fn serve(mut role: Role) -> Result<()> {
    let mut reader = io::stdin().lock();
    let mut writer = io::stdout().lock();
    while let Some(request) = read(&mut reader)? {
        send(&mut writer, &role.handle(request)?)?;
    }
    Ok(())
}

pub(super) enum Endpoint {
    Local(Role),
    Remote(SyncSender<Request>, Receiver<Reply>, Option<Child>),
}

impl Endpoint {
    pub(super) fn new(players: u8, slot: u8, player_host: bool) -> Result<Self> {
        if player_host && slot == players {
            let mut role = Role::new(players, slot)?;
            let (tx, requests) = mpsc::sync_channel(1);
            let (responses, rx) = mpsc::sync_channel(1);
            std::thread::spawn(move || {
                while let Ok(req) = requests.recv() {
                    let Ok(reply) = role.handle(req) else {
                        break;
                    };
                    if responses.send(reply).is_err() {
                        break;
                    }
                }
            });
            return Ok(Self::Remote(tx, rx, None));
        }
        if player_host && slot == 0 {
            return Ok(Self::Local(Role::new(players, slot)?));
        }
        let mut child = Command::new(env::current_exe()?)
            .args(["worker", &players.to_string(), &slot.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut input = child.stdin.take().ok_or("Missing input")?;
        let mut output = BufReader::new(child.stdout.take().ok_or("Missing output")?);
        let (tx, requests) = mpsc::sync_channel::<Request>(1);
        let (responses, rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            while let Ok(req) = requests.recv() {
                if send(&mut input, &req).is_err() {
                    break;
                }
                let Ok(Some(reply)) = read::<Reply>(&mut output) else {
                    break;
                };
                if responses.send(reply).is_err() {
                    break;
                }
            }
        });
        Ok(Self::Remote(tx, rx, Some(child)))
    }

    pub(super) fn request(&mut self, req: Request) -> Result<Reply> {
        match self {
            Self::Local(role) => role.handle(req),
            Self::Remote(tx, rx, _) => {
                tx.try_send(req).map_err(|_| "Server unavailable")?;
                Ok(rx.recv_timeout(Duration::from_secs(5))?)
            }
        }
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        if let Self::Remote(_, _, Some(child)) = self {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
