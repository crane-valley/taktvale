//! Stage new files with the current packager's permissions.
use std::{fs::File, io, path::Path};

pub fn copy(source: impl AsRef<Path>, destination: impl AsRef<Path>) -> io::Result<()> {
    let input = File::open(source)?;
    if !input.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a data file",
        ));
    }
    write(input, destination.as_ref(), 0o644)
}

pub fn executable(input: impl io::Read, destination: impl AsRef<Path>) -> io::Result<()> {
    write(input, destination.as_ref(), 0o755)
}

fn write(mut input: impl io::Read, destination: &Path, _mode: u32) -> io::Result<()> {
    let mut options = File::options();
    options.write(true).create_new(true);
    // Mounted sources can report 0777 and warm binaries can come from a
    // different umask. Creation and extraction should honor the same mask.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(_mode);
    }
    io::copy(&mut input, &mut options.open(destination)?)?;
    Ok(())
}
