use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle};
use std::{
    collections::VecDeque,
    io,
    marker::PhantomData,
    num::NonZeroIsize,
    os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle},
    panic::resume_unwind,
    path::{Component, Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};
use taktvale_shell::Event;
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, RECT, WAIT_OBJECT_0, WPARAM},
        Graphics::Gdi::{BLACK_BRUSH, GetStockObject, HBRUSH},
        System::{
            LibraryLoader::GetModuleHandleW,
            Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects},
        },
        UI::{
            HiDpi::{
                AdjustWindowRectExForDpi, AreDpiAwarenessContextsEqual,
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
                GetThreadDpiAwarenessContext, SetProcessDpiAwarenessContext,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};

const CLASS: PCWSTR = w!("taktvale");
const STYLE: WINDOW_STYLE = WS_OVERLAPPEDWINDOW;
const OVER: u32 = WM_APP;

#[derive(Clone, Debug)]
pub struct Config {
    pub title: String,
    pub size: [u32; 2],
    pub activate: bool,
    pub assets: PathBuf,
    pub folder: PathBuf,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Window<'w> {
    handle: NonZeroIsize,
    module: Option<NonZeroIsize>,
    _run: PhantomData<&'w ()>,
}
impl HasWindowHandle for Window<'_> {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, HandleError> {
        let mut raw = Win32WindowHandle::new(self.handle);
        raw.hinstance = self.module;
        // SAFETY: `run` destroys the window when `'w` is over.
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(RawWindowHandle::Win32(raw)) })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wake<'w> {
    Event(Event<Window<'w>>),
    Ready,
    Timeout,
}

struct Post {
    queue: Mutex<VecDeque<Event<Window<'static>>>>,
    news: OwnedHandle,
}
impl Post {
    fn new() -> io::Result<Self> {
        // SAFETY: Creates an event, which belongs to the caller.
        let news = unsafe {
            let raw = CreateEventW(None, false, false, None)?;
            OwnedHandle::from_raw_handle(raw.0)
        };
        Ok(Self {
            queue: Mutex::default(),
            news,
        })
    }
    fn queue(&self) -> MutexGuard<'_, VecDeque<Event<Window<'static>>>> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn send(&self, event: Event<Window<'static>>) {
        let mut queue = self.queue();
        match (queue.back_mut(), event) {
            (Some(Event::Resized(last)), Event::Resized(size)) => *last = size,
            _ => queue.push_back(event),
        }
        drop(queue);
        // SAFETY: The event lives as long as this object.
        let _ = unsafe { SetEvent(HANDLE(self.news.as_raw_handle())) };
    }
}

pub struct Shell<'w> {
    post: &'w Post,
    config: &'w Config,
}
impl<'w> Shell<'w> {
    pub fn next_or(&mut self, ready: Option<BorrowedHandle>, wait: Option<Duration>) -> Wake<'w> {
        let until = wait.map(|w| Instant::now() + w);
        let mut all = vec![HANDLE(self.post.news.as_raw_handle())];
        all.extend(ready.map(|r| HANDLE(r.as_raw_handle())));
        loop {
            if let Some(event) = self.post.queue().pop_front() {
                return Wake::Event(event);
            }
            let left = until.map(|u| u.saturating_duration_since(Instant::now()));
            let ms = left.map_or(INFINITE, |l| {
                l.as_micros().div_ceil(1000).min(INFINITE as u128 - 1) as u32
            });
            // SAFETY: Both handles are alive during the call.
            let woken = unsafe { WaitForMultipleObjects(&all, false, ms) };
            if woken.0 == WAIT_OBJECT_0.0 + 1 {
                return Wake::Ready;
            }
            if woken != WAIT_OBJECT_0 {
                return Wake::Timeout;
            }
        }
    }
}
impl<'w> taktvale_shell::Shell for Shell<'w> {
    type Window = Window<'w>;

    fn next(&mut self, wait: Option<Duration>) -> Option<Event<Window<'w>>> {
        match self.next_or(None, wait) {
            Wake::Event(event) => Some(event),
            _ => None,
        }
    }
    fn read(&self, name: &str) -> io::Result<Vec<u8>> {
        let name = Path::new(name);
        let inside = |c| matches!(c, Component::Normal(_));
        if !name.components().all(inside) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a path inside of the assets",
            ));
        }
        std::fs::read(self.config.assets.join(name))
    }
    fn folder(&self) -> &Path {
        &self.config.folder
    }
}

pub fn run<T: Send>(
    config: &Config,
    game: impl for<'w> FnOnce(&mut Shell<'w>) -> T + Send,
) -> io::Result<T> {
    aware()?;
    let post = Post::new()?;
    let window = open(config, &post)?;
    thread::scope(|s| {
        let game = s.spawn(|| {
            let _over = Over(window.handle);
            game(&mut Shell {
                post: &post,
                config,
            })
        });
        post.send(Event::Shown(window));
        let show = if config.activate {
            SW_SHOWNORMAL
        } else {
            SW_SHOWNOACTIVATE
        };
        let mut message = MSG::default();
        // SAFETY: The window belongs to this thread. `OVER` ends the loop.
        unsafe {
            let _ = ShowWindow(hwnd(window.handle), show);
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        Ok(game.join().unwrap_or_else(|panic| resume_unwind(panic)))
    })
}

struct Over(NonZeroIsize);
impl Drop for Over {
    fn drop(&mut self) {
        // SAFETY: Only this message destroys the window.
        let _ = unsafe { PostMessageW(hwnd(self.0), OVER, WPARAM(0), LPARAM(0)) };
    }
}

fn hwnd(handle: NonZeroIsize) -> HWND {
    HWND(handle.get() as *mut _)
}

fn aware() -> io::Result<()> {
    let wanted = DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2;
    // SAFETY: Both calls take and return plain values.
    unsafe {
        let set = SetProcessDpiAwarenessContext(wanted);
        if set.is_ok()
            || AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(), wanted).as_bool()
        {
            return Ok(());
        }
        Ok(set?)
    }
}

fn open(config: &Config, post: &Post) -> io::Result<Window<'static>> {
    let title: Vec<u16> = config.title.encode_utf16().chain([0]).collect();
    // SAFETY: Every pointer outlives its call. `post` outlives the window, which
    // `run` destroys before it returns.
    unsafe {
        let module = GetModuleHandleW(None)?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(hear),
            hInstance: module.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&class);
        let raw = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            PCWSTR(title.as_ptr()),
            STYLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            None,
            None,
            module,
            None,
        )?;
        let [w, h] = config.size.map(|v| v as i32);
        let mut outer = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        AdjustWindowRectExForDpi(
            &mut outer,
            STYLE,
            false,
            WINDOW_EX_STYLE(0),
            GetDpiForWindow(raw),
        )?;
        let (w, h) = (outer.right - outer.left, outer.bottom - outer.top);
        SetWindowPos(
            raw,
            None,
            0,
            0,
            w,
            h,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        )?;
        SetWindowLongPtrW(raw, GWLP_USERDATA, (&raw const *post) as isize);
        let handle = NonZeroIsize::new(raw.0 as isize).ok_or_else(io::Error::last_os_error)?;
        Ok(Window {
            handle,
            module: NonZeroIsize::new(module.0 as isize),
            _run: PhantomData,
        })
    }
}

unsafe extern "system" fn hear(window: HWND, message: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    // SAFETY: Runs on the thread of the window. The pointer is null until `open`
    // stores the address of the post, which outlives the window.
    unsafe {
        let post = (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Post).as_ref();
        let send = |event| {
            if let Some(post) = post {
                post.send(event)
            }
        };
        match message {
            WM_SIZE => {
                let size = [b.0 & 0xffff, b.0 >> 16 & 0xffff].map(|v| v as u32);
                let gone = a.0 == SIZE_MINIMIZED as usize;
                send(Event::Resized(if gone { [0; 2] } else { size }))
            }
            WM_ACTIVATE => send(Event::Active(a.0 & 0xffff != WA_INACTIVE as usize)),
            WM_CLOSE => send(Event::Stop),
            WM_ENDSESSION if a.0 != 0 => send(Event::Stop),
            WM_DPICHANGED => {
                let r = &*(b.0 as *const RECT);
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                let _ = SetWindowPos(window, None, r.left, r.top, w, h, flags);
            }
            OVER => {
                let _ = DestroyWindow(window);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(window, message, a, b),
        }
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use taktvale_shell::Shell as _;

    fn config() -> Config {
        Config {
            title: "taktvale window test".into(),
            size: [320, 200],
            activate: false,
            assets: Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            folder: std::env::temp_dir(),
        }
    }
    fn post(shell: &Shell, message: u32, a: usize, b: isize) {
        let Some(Event::Shown(w)) = shell.post.queue().front().copied() else {
            panic!("no window")
        };
        // SAFETY: Only posts a message to the window of this test.
        unsafe { PostMessageW(hwnd(w.handle), message, WPARAM(a), LPARAM(b)) }.unwrap()
    }

    #[test]
    fn a_game_hears_of_its_window_and_ends_it() {
        let second = Some(Duration::from_secs(5));
        let done = run(&config(), |shell| {
            while shell.post.queue().is_empty() {
                thread::yield_now()
            }
            post(shell, WM_CLOSE, 0, 0);
            let mut heard = vec![];
            while heard.last() != Some(&"stop") {
                heard.push(match shell.next(second).expect("an event") {
                    Event::Shown(w) => {
                        let mut r = RECT::default();
                        // SAFETY: The window lives until this closure returns.
                        unsafe { GetClientRect(hwnd(w.handle), &mut r) }.unwrap();
                        assert_eq!([r.right, r.bottom], [320, 200]);
                        "shown"
                    }
                    Event::Stop => "stop",
                    Event::Resized(size) => {
                        assert_eq!(size, [320, 200]);
                        "size"
                    }
                    Event::Active(_) => "active",
                    Event::Gone => "gone",
                })
            }
            assert_eq!(shell.next(Some(Duration::from_millis(1))), None);
            heard
        });
        let heard = done.unwrap();
        assert_eq!(heard.first(), Some(&"shown"));
        assert!(!heard.contains(&"gone"), "{heard:?}")
    }

    #[test]
    fn only_the_last_size_waits_for_the_game() {
        let post = Post::new().unwrap();
        for n in 1..5 {
            post.send(Event::Resized([n; 2]))
        }
        post.send(Event::Active(true));
        post.send(Event::Resized([9; 2]));
        let all: Vec<_> = post.queue().drain(..).collect();
        let expected = [
            Event::Resized([4; 2]),
            Event::Active(true),
            Event::Resized([9; 2]),
        ];
        assert_eq!(all, expected)
    }

    #[test]
    fn a_handle_ends_a_wait_but_an_event_comes_first() {
        let (post, ready) = (Post::new().unwrap(), Post::new().unwrap());
        let config = config();
        let mut shell = Shell {
            post: &post,
            config: &config,
        };
        let hour = Some(Duration::from_secs(3600));
        use std::os::windows::io::AsHandle;
        ready.send(Event::Stop);
        post.send(Event::Active(true));
        let mut next = |wait| shell.next_or(Some(ready.news.as_handle()), wait);
        assert_eq!(next(hour), Wake::Event(Event::Active(true)));
        assert_eq!(next(hour), Wake::Ready);
        assert_eq!(next(Some(Duration::from_millis(2))), Wake::Timeout)
    }

    #[test]
    fn a_game_reads_only_its_own_files() {
        let post = Post::new().unwrap();
        let config = config();
        let shell = Shell {
            post: &post,
            config: &config,
        };
        assert!(shell.read("lib.rs").unwrap().starts_with(b"//!"));
        for outside in ["../Cargo.toml", "/lib.rs", "C:/lib.rs"] {
            let kind = shell.read(outside).unwrap_err().kind();
            assert_eq!(kind, io::ErrorKind::InvalidInput, "{outside}")
        }
    }
}
