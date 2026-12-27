use std::{collections::BTreeMap, ffi::OsString, fs, io::Write, path::Path};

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
