use std::{
    cell::RefCell,
    collections::BTreeMap,
    ffi::OsString,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    thread,
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Contents(BTreeMap<OsString, Vec<u8>>);

pub(crate) fn contents(path: &Path) -> Contents {
    Contents(
        fs::read_dir(path)
            .unwrap()
            .map(|entry| {
                let file = entry.unwrap();
                assert!(file.file_type().unwrap().is_file());
                (file.file_name(), fs::read(file.path()).unwrap())
            })
            .collect(),
    )
}

impl Contents {
    // Copy the complete closed history. Imports reset the origin, and hard
    // links would share locks and in-place damage between fault cases.
    pub(crate) fn restore(&self, path: &Path) {
        fs::create_dir(path).unwrap();
        for (name, bytes) in &self.0 {
            fs::File::create_new(path.join(name))
                .unwrap()
                .write_all(bytes)
                .unwrap();
        }
    }
}

struct Hook {
    name: String,
    stage: String,
    signal: Option<PathBuf>,
}
thread_local! {static HOOK:RefCell<Option<Hook>>=const{RefCell::new(None)};}
pub(crate) fn install(name: &str, stage: &str, signal: Option<PathBuf>) {
    HOOK.set(Some(Hook {
        name: name.to_owned(),
        stage: stage.to_owned(),
        signal,
    }));
}
pub(crate) fn point(name: &str, stage: &str) -> io::Result<()> {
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
