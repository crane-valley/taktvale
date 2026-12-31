mod history;
pub use history::{Contents, contents};
use std::{cell::RefCell, fs, io, path::PathBuf, thread};

struct Hook {
    name: String,
    stage: String,
    signal: Option<PathBuf>,
}
thread_local! {static HOOK:RefCell<Option<Hook>>=const{RefCell::new(None)};}
pub fn install(name: &str, stage: &str, signal: Option<PathBuf>) {
    HOOK.set(Some(Hook {
        name: name.to_owned(),
        stage: stage.to_owned(),
        signal,
    }));
}
pub fn point(name: &str, stage: &str) -> io::Result<()> {
    let Some(h) = HOOK.with_borrow_mut(|slot| slot.take_if(|h| h.name == name && h.stage == stage))
    else {
        return Ok(());
    };
    if let Some(p) = h.signal {
        fs::write(p, b"paused")?;
        loop {
            thread::park();
        }
    }
    Err(io::ErrorKind::StorageFull.into())
}

pub fn partial(name: &str, half: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    half()?;
    point(name, "partial")
}
