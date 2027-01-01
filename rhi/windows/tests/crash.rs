#![cfg(all(windows, target_arch = "x86_64", feature = "crash"))]
use std::{
    arch::asm,
    env,
    ffi::c_void,
    fs,
    hint::black_box,
    panic::resume_unwind,
    path::{Path, PathBuf},
    process::{self, Command},
    sync::Barrier,
    thread,
};
use taktvale_windows::crash;
use windows::Win32::System::{
    Diagnostics::Debug::{
        EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS, SetUnhandledExceptionFilter,
    },
    Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery},
    Threading::{GetCurrentProcess, TerminateProcess},
};

const WAY: &str = "TAKTVALE_CRASH_WAY";
const FOLDER: &str = "TAKTVALE_CRASH_FOLDER";
const FAILED: i32 = 101;
const FILTERED: i32 = 7;

#[inline(never)]
fn stumble() {
    panic!("no bell rings")
}

#[inline(never)]
fn read_null() {
    // SAFETY: The read faults, and a filter ends the process.
    unsafe { asm!("mov {0}, [{0}]", inout(reg) 0_usize => _) }
}

#[inline(never)]
fn fall(depth: usize) -> usize {
    if depth == 0 {
        return 0;
    }
    let room = black_box([depth; 64]);
    fall(depth - 1) + room[0]
}

unsafe extern "system" fn earlier(_: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Only ends this process.
    let _ = unsafe { TerminateProcess(GetCurrentProcess(), FILTERED as u32) };
    EXCEPTION_CONTINUE_SEARCH
}

#[test]
fn a_child_ends_the_way_its_parent_asks() {
    let (Ok(way), Some(folder)) = (env::var(WAY), env::var_os(FOLDER)) else {
        return;
    };
    let folder = PathBuf::from(folder);
    if way == "denied" {
        crash::keep(&folder, "Bellback 1.1").unwrap_err();
        crash::keep(&folder.join("own"), "Bellback 1.2").unwrap();
        return;
    }
    // SAFETY: The filter has the right type and stays as long as the process.
    unsafe { SetUnhandledExceptionFilter(Some(earlier)) };
    crash::keep(&folder, "Bellback 1.2").unwrap();
    crash::keep(&folder.join("second"), "Bellback 1.3").unwrap_err();
    match way.as_str() {
        "panic" => {
            let game = thread::Builder::new().name("game".into()).spawn(stumble);
            resume_unwind(game.unwrap().join().unwrap_err())
        }
        #[cfg(feature = "window")]
        "window" => {
            use taktvale_windows::window::{Config, Size, run};
            let config = Config {
                title: "taktvale crash test".into(),
                size: Size::Pixels([320, 200]),
                full: false,
                activate: false,
                assets: folder.clone(),
                folder,
            };
            run(&config, |_| stumble()).unwrap()
        }
        "null" => read_null(),
        "together" => {
            let gate = Barrier::new(4);
            thread::scope(|s| {
                for _ in 0..4 {
                    s.spawn(|| {
                        gate.wait();
                        read_null()
                    });
                }
            })
        }
        "overflow" => drop(thread::spawn(|| fall(usize::MAX)).join()),
        _ => unreachable!("{way}"),
    }
}

fn fresh(name: &str) -> PathBuf {
    env::temp_dir().join(format!("taktvale-crash-{name}-{}", process::id()))
}

fn names(folder: &Path) -> Vec<String> {
    let all = fs::read_dir(folder).unwrap();
    let mut names: Vec<_> = all
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn end(way: &str, folder: &Path, code: i32) -> String {
    let child = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "a_child_ends_the_way_its_parent_asks",
            "--nocapture",
        ])
        .env(WAY, way)
        .env(FOLDER, folder)
        .output()
        .unwrap();
    let heard = String::from_utf8_lossy(&child.stderr).into_owned();
    assert_eq!(child.status.code(), Some(code), "{heard}");
    heard
}

fn only_report(way: &str, code: i32) -> (String, String) {
    let folder = fresh(way);
    let heard = end(way, &folder, code);
    let names = names(&folder);
    assert_eq!(names.len(), 1, "{names:?}");
    let text = fs::read_to_string(folder.join(&names[0])).unwrap();
    fs::remove_dir_all(folder).unwrap();
    assert!(text.starts_with("Bellback 1.2\nWindows 10.0."), "{text}");
    (text, heard)
}

fn leads_to(text: &str, function: *const c_void) {
    let exe = env::current_exe().unwrap();
    let image = fs::read(&exe).unwrap();
    let word = |at: usize| u32::from_le_bytes(image[at..at + 4].try_into().unwrap()) as usize;
    let size = word(word(0x3c) + 80);
    let module = format!("{} ", exe.file_name().unwrap().to_str().unwrap());
    let (_, stack) = text.split_once("\nstack\n").unwrap();
    let own = stack.lines().filter_map(|l| l.strip_prefix(&module));
    let own: Vec<_> = own
        .map(|address| usize::from_str_radix(address, 16).unwrap())
        .collect();
    assert!(own.iter().all(|address| *address < size), "{text}");

    let mut region = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: Only asks about the address.
    unsafe { VirtualQuery(Some(function), &mut region, size_of_val(&region)) };
    let start = function as usize - region.AllocationBase as usize;
    let inside = start..start + 0x400;
    assert!(own.iter().any(|a| inside.contains(a)), "{start:x} {text}")
}

#[test]
fn a_panic_that_a_second_thread_resumes_leaves_one_report() {
    let (text, heard) = only_report("panic", FAILED);
    assert!(text.contains("\npanic in thread game at "), "{text}");
    assert!(text.contains("crash.rs:"), "{text}");
    assert!(text.contains("\nno bell rings\nstack\n"), "{text}");
    leads_to(&text, stumble as *const c_void);
    assert!(heard.contains("no bell rings"), "{heard}")
}

#[cfg(feature = "window")]
#[test]
fn a_panic_of_the_game_thread_leaves_one_report() {
    let (text, _) = only_report("window", FAILED);
    assert!(text.contains("\nno bell rings\nstack\n"), "{text}");
    leads_to(&text, stumble as *const c_void)
}

#[test]
fn a_null_read_leaves_its_code_and_stack_and_then_meets_the_earlier_filter() {
    let (text, _) = only_report("null", FILTERED);
    let module = env::current_exe().unwrap();
    let module = module.file_name().unwrap().to_str().unwrap();
    let reason = format!("\nexception c0000005 at {module} ");
    assert!(text.contains(&reason), "{text}");
    assert!(text.contains("\nread 0\nstack\n"), "{text}");
    assert!(!text.contains('\\'), "{text}");
    leads_to(&text, read_null as *const c_void)
}

#[test]
fn threads_that_crash_together_leave_one_whole_report() {
    let (text, _) = only_report("together", FILTERED);
    leads_to(&text, read_null as *const c_void)
}

#[test]
fn a_stack_overflow_still_leaves_a_report() {
    let (text, _) = only_report("overflow", FILTERED);
    assert!(text.contains("\nexception c00000fd at "), "{text}");
    leads_to(&text, fall as *const c_void)
}

#[test]
fn a_folder_that_takes_no_files_is_refused_and_another_one_can_follow() {
    let folder = fresh("denied");
    fs::create_dir_all(folder.join("own")).unwrap();
    let everyone = |rule: &[&str]| {
        let done = Command::new("icacls").arg(&folder).args(rule).output();
        assert!(done.unwrap().status.success())
    };
    everyone(&["/deny", "*S-1-1-0:(WD)"]);
    end("denied", &folder, 0);
    everyone(&["/remove:d", "*S-1-1-0"]);
    assert_eq!(names(&folder), ["own"]);
    assert!(names(&folder.join("own")).is_empty());
    fs::remove_dir_all(folder).unwrap()
}

#[test]
fn only_the_newest_reports_stay_and_other_files_are_left_alone() {
    let folder = fresh("kept");
    fs::create_dir_all(&folder).unwrap();
    let old: Vec<_> = (0..12)
        .map(|n| format!("crash-20200101-000000-{n:03}.txt"))
        .collect();
    let foreign = [
        "crash-20200101-000000-0000.txt",
        "crash-20200101-000000-00x.txt",
        "crash.txt",
        "save.dat",
    ];
    for name in old.iter().map(String::as_str).chain(foreign) {
        fs::write(folder.join(name), name).unwrap()
    }
    end("panic", &folder, FAILED);
    let (others, own): (Vec<_>, Vec<_>) = names(&folder)
        .into_iter()
        .partition(|n| foreign.contains(&n.as_str()));
    assert_eq!(others, foreign);
    assert_eq!(own.len(), 8, "{own:?}");
    assert_eq!(own[..7], old[5..]);
    fs::remove_dir_all(folder).unwrap()
}
