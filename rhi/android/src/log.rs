use crate::ndk;
use std::{
    ffi::{CString, c_int},
    panic,
    process::abort,
    sync::Once,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Info,
    Error,
}

/// The system cuts a longer entry.
const ENTRY: usize = 4000;

fn write(priority: c_int, text: &str) {
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.floor_char_boundary(ENTRY);
        let end = rest[..end].find('\n').unwrap_or(end);
        let entry = CString::new(rest[..end].replace('\0', " ")).unwrap_or_default();
        // SAFETY: Both strings are terminated and outlive the call.
        unsafe { ndk::__android_log_write(priority, c"taktvale".as_ptr(), entry.as_ptr()) };
        rest = &rest[end..];
        rest = rest.strip_prefix('\n').unwrap_or(rest)
    }
}

pub fn log(level: Level, text: &str) {
    let priority = match level {
        Level::Info => ndk::ANDROID_LOG_INFO,
        Level::Error => ndk::ANDROID_LOG_ERROR,
    };
    write(priority, text)
}

/// Ends the program where the panic happens, so that the report of the crash
/// shows that place and not the end of the thread.
pub fn end_at_panic() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        panic::set_hook(Box::new(|why| {
            write(ndk::ANDROID_LOG_FATAL, &why.to_string());
            abort()
        }))
    })
}
