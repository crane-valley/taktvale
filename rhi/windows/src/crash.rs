//! Text reports of panics and crashes on the PC of a player, for x86-64.
use std::{
    ffi::{OsStr, c_void},
    fmt,
    fs::{self, File},
    io::{self, Write},
    os::windows::{ffi::OsStrExt, io::FromRawHandle},
    panic::{self, PanicHookInfo},
    path::{Path, absolute},
    ptr::null_mut,
    sync::{
        OnceLock,
        atomic::{AtomicU32, Ordering},
    },
    thread,
    time::Duration,
};
use windows::{
    Wdk::System::SystemServices::RtlGetVersion,
    Win32::{
        Foundation::{
            ERROR_FILE_EXISTS, EXCEPTION_ACCESS_VIOLATION, GENERIC_WRITE, MAX_PATH, SYSTEMTIME,
        },
        Storage::FileSystem::{
            CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_DELETE_ON_CLOSE,
            FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ,
        },
        System::{
            Diagnostics::Debug::{
                CONTEXT, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH,
                EXCEPTION_POINTERS, LPTOP_LEVEL_EXCEPTION_FILTER, RtlCaptureStackBackTrace,
                RtlLookupFunctionEntry, RtlVirtualUnwind, SetUnhandledExceptionFilter,
                UNW_FLAG_NHANDLER,
            },
            Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery},
            ProcessStatus::K32GetMappedFileNameW,
            SystemInformation::{GetSystemTime, OSVERSIONINFOW},
            Threading::{GetCurrentProcess, GetCurrentThreadId, SetThreadStackGuarantee},
        },
    },
    core::PCWSTR,
};

const NAME: &str = "crash-00000000-000000-000.txt";
const KEPT: usize = 8;
const FRAMES: usize = 64;
const RESERVE: u32 = 64 << 10;

static REPORTS: OnceLock<Reports> = OnceLock::new();
static EARLIER: OnceLock<LPTOP_LEVEL_EXCEPTION_FILTER> = OnceLock::new();
static WRITER: AtomicU32 = AtomicU32::new(0);

/// From now on every panic, and the exception that ends the game, leaves a
/// text file in `folder`, which is created if needed. This call and each panic
/// delete all but the newest eight. Files with other names are left alone.
///
/// A report starts with `about`, such as the version of the game. Then it has
/// the build of Windows, the time in UTC and what happened: thread, place and
/// text of a panic, or code and address of an exception and what an access
/// violation read or wrote. The stack follows with the file name of the module
/// and the address in it for each frame, as `locate-symbol` takes it. The text
/// of a panic stays as it is, so keep the names of folders out of it.
///
/// Call it once and early, but after the game has set a panic hook or an
/// exception filter of its own. Those run after the report. One that is set
/// later replaces this one unless it calls the one before it.
///
/// A stack overflow is reported on the thread that calls this and on threads
/// that Rust started. An abort leaves no report of its own.
///
/// An error sets nothing up. It means that no file can be made in the folder,
/// that its path is too long or that this is a second call.
pub fn keep(folder: &Path, about: &str) -> io::Result<()> {
    if REPORTS.get().is_some() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let folder = absolute(folder)?;
    let full: Vec<u16> = folder.join(NAME).as_os_str().encode_wide().collect();
    let mut path = [0; MAX_PATH as usize];
    if full.len() >= path.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the folder of the reports has a path that is too long",
        ));
    }
    path[..full.len()].copy_from_slice(&full);
    fs::create_dir_all(&folder)?;
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: Fills the structure, which has its size.
    let _ = unsafe { RtlGetVersion(&mut version) };
    let head = format!(
        "{about}\nWindows {}.{}.{}\n",
        version.dwMajorVersion, version.dwMinorVersion, version.dwBuildNumber
    );
    let name = full.len() - NAME.len();
    let reports = Reports { head, path, name };
    drop(reports.begin(FILE_FLAG_DELETE_ON_CLOSE)?);
    trim(&folder)?;
    REPORTS
        .set(reports)
        .map_err(|_| io::ErrorKind::AlreadyExists)?;

    let earlier = panic::take_hook();
    panic::set_hook(Box::new(move |why| {
        if let Some(reports) = REPORTS.get()
            && enter()
        {
            let _ = reports.panicked(why);
            WRITER.store(0, Ordering::Release);
            let _ = trim(&folder);
        }
        earlier(why)
    }));
    let mut reserve = RESERVE;
    // SAFETY: The filter has the right type and stays as long as the process.
    unsafe {
        let _ = SetThreadStackGuarantee(&mut reserve);
        let _ = EARLIER.set(SetUnhandledExceptionFilter(Some(crashed)));
    }
    Ok(())
}

unsafe extern "system" fn crashed(info: *const EXCEPTION_POINTERS) -> i32 {
    let first = enter();
    if first && let Some(reports) = REPORTS.get() {
        // SAFETY: The system passes the records of this thread, which it stopped.
        let _ = unsafe { reports.crashed(&*info) };
    }
    let answer = match EARLIER.get() {
        // SAFETY: The filter from before gets what the system would have passed to it.
        Some(Some(earlier)) => unsafe { earlier(info) },
        _ => EXCEPTION_CONTINUE_SEARCH,
    };
    // Otherwise the process ends now, and no other thread may begin a report.
    if first && answer == EXCEPTION_CONTINUE_EXECUTION {
        WRITER.store(0, Ordering::Release)
    }
    answer
}

fn enter() -> bool {
    // SAFETY: Only gives a number.
    let me = unsafe { GetCurrentThreadId() };
    for _ in 0..1000 {
        match WRITER.compare_exchange(0, me, Ordering::Acquire, Ordering::Relaxed) {
            Ok(_) => return true,
            Err(writer) if writer == me => return false,
            Err(_) => thread::sleep(Duration::from_millis(10)),
        }
    }
    false
}

fn trim(folder: &Path) -> io::Result<()> {
    let names = fs::read_dir(folder)?.flatten();
    let names = names.filter_map(|e| e.file_name().into_string().ok());
    let mut names: Vec<_> = names.filter(|n| own(n)).collect();
    names.sort();
    for old in names.iter().rev().skip(KEPT) {
        let _ = fs::remove_file(folder.join(old));
    }
    Ok(())
}

fn own(name: &str) -> bool {
    let fits = |(c, shape): (u8, u8)| c == shape || shape == b'0' && c.is_ascii_digit();
    name.len() == NAME.len() && name.bytes().zip(NAME.bytes()).all(fits)
}

fn short(file: &str) -> &str {
    let path = Path::new(file);
    let name = path.file_name().and_then(OsStr::to_str);
    name.filter(|_| path.is_absolute()).unwrap_or(file)
}

struct Reports {
    head: String,
    path: [u16; MAX_PATH as usize],
    name: usize,
}
impl Reports {
    fn begin(&self, flags: FILE_FLAGS_AND_ATTRIBUTES) -> io::Result<File> {
        let mut path = self.path;
        loop {
            // SAFETY: Only gives a plain value.
            let now = unsafe { GetSystemTime() };
            let SYSTEMTIME {
                wYear: year,
                wMonth: month,
                wDay: day,
                wHour: hour,
                wMinute: minute,
                wSecond: second,
                wMilliseconds: ms,
                ..
            } = now;
            let mut name = [0_u8; NAME.len()];
            write!(
                &mut name[..],
                "crash-{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}-{ms:03}.txt"
            )?;
            for (to, from) in path[self.name..].iter_mut().zip(name) {
                *to = from.into()
            }
            // SAFETY: The path ends with a zero and outlives the call. The new
            // handle belongs to the file.
            let file = unsafe {
                CreateFileW(
                    PCWSTR(path.as_ptr()),
                    GENERIC_WRITE.0,
                    FILE_SHARE_READ,
                    None,
                    CREATE_NEW,
                    flags,
                    None,
                )
                .map(|f| File::from_raw_handle(f.0))
            };
            match file {
                Err(e) if e.code() == ERROR_FILE_EXISTS.to_hresult() => {
                    thread::sleep(Duration::from_millis(1))
                }
                file => {
                    let mut file = file?;
                    file.write_all(self.head.as_bytes())?;
                    writeln!(
                        file,
                        "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC"
                    )?;
                    return Ok(file);
                }
            }
        }
    }
    fn panicked(&self, why: &PanicHookInfo<'_>) -> io::Result<()> {
        let mut file = self.begin(FILE_ATTRIBUTE_NORMAL)?;
        let thread = thread::current();
        write!(file, "panic in thread {}", thread.name().unwrap_or("?"))?;
        if let Some(at) = why.location() {
            write!(
                file,
                " at {}:{}:{}",
                short(at.file()),
                at.line(),
                at.column()
            )?;
        }
        writeln!(file, "\n{}\nstack", why.payload_as_str().unwrap_or("?"))?;
        let mut stack = [null_mut(); FRAMES];
        // SAFETY: Fills at most the whole slice.
        let count = unsafe { RtlCaptureStackBackTrace(0, &mut stack, None) };
        for address in &stack[..usize::from(count)] {
            writeln!(file, "{}", Place(*address as usize - 1))?;
        }
        Ok(())
    }
    /// # Safety
    /// These are the records of an exception that stopped the calling thread.
    unsafe fn crashed(&self, info: &EXCEPTION_POINTERS) -> io::Result<()> {
        // SAFETY: Both records live as long as the exception.
        let (record, context) = unsafe { (&*info.ExceptionRecord, &*info.ContextRecord) };
        let mut file = self.begin(FILE_ATTRIBUTE_NORMAL)?;
        let (code, address) = (record.ExceptionCode, record.ExceptionAddress as usize);
        writeln!(file, "exception {:08x} at {}", code.0, Place(address))?;
        if code == EXCEPTION_ACCESS_VIOLATION {
            let [kind, address, ..] = record.ExceptionInformation;
            let did = match kind {
                0 => "read",
                1 => "wrote",
                _ => "ran",
            };
            writeln!(file, "{did} {address:x}")?;
        }
        writeln!(file, "stack")?;
        // SAFETY: The thread stands still where these registers are from.
        unsafe { walk(&mut file, context) }
    }
}

// The binding leaves out the alignment that the system expects of a CONTEXT.
#[repr(C, align(16))]
struct Registers(CONTEXT);

/// # Safety
/// The registers belong to the calling thread, in a function that has not returned.
unsafe fn walk(file: &mut File, from: &CONTEXT) -> io::Result<()> {
    let mut registers = Registers(*from);
    let at = &mut registers.0;
    for n in 0..FRAMES {
        let pc = at.Rip;
        if pc == 0 && n > 0 {
            break;
        }
        // A return address is behind the call, which can be the next line already.
        writeln!(file, "{}", Place(pc as usize - usize::from(n > 0)))?;
        let (mut base, mut data, mut frame) = (0, null_mut(), 0);
        // SAFETY: The tables belong to loaded code, and the stack above is alive. A
        // broken stack can fault here, which leaves the report as it is.
        unsafe {
            let entry = RtlLookupFunctionEntry(pc, &mut base, None);
            if !entry.is_null() {
                let kind = UNW_FLAG_NHANDLER;
                RtlVirtualUnwind(kind, base, pc, entry, at, &mut data, &mut frame, None);
            } else if n == 0 {
                at.Rip = (at.Rsp as *const u64).read_unaligned();
                at.Rsp += 8;
            } else {
                break;
            }
        }
    }
    Ok(())
}

struct Place(usize);
impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let address = self.0 as *const c_void;
        let mut region = MEMORY_BASIC_INFORMATION::default();
        // The name of the volume here is longer than the letter of a drive.
        let mut path = [0; 2 * MAX_PATH as usize];
        // SAFETY: Both calls only ask about the address and fill the buffers.
        let length = unsafe {
            VirtualQuery(Some(address), &mut region, size_of_val(&region));
            K32GetMappedFileNameW(GetCurrentProcess(), address, &mut path)
        };
        if length == 0 {
            write!(f, "?")?;
        }
        let mut parts = path[..length as usize].rsplit(|c| *c == u16::from(b'\\'));
        let name = parts.next().unwrap_or_default();
        for c in char::decode_utf16(name.iter().copied()) {
            write!(f, "{}", c.unwrap_or('?'))?;
        }
        write!(f, " {:x}", self.0 - region.AllocationBase as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_of_a_panic_names_no_folder_of_the_builder() {
        let path = r"C:\Users\ann\engine\rhi\windows\src\window.rs";
        assert_eq!(short(path), "window.rs");
        assert_eq!(short(r"src\main.rs"), r"src\main.rs")
    }
}
