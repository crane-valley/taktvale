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
use taktvale_shell::{Button, Event, Key, Pointer};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{BLACK_BRUSH, GetStockObject, HBRUSH},
        System::{
            LibraryLoader::GetModuleHandleW,
            SystemServices::{MK_LBUTTON, MK_MBUTTON, MK_RBUTTON, MK_XBUTTON1, MK_XBUTTON2},
            Threading::{
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateEventW, CreateWaitableTimerExW,
                INFINITE, SetEvent, SetWaitableTimer, TIMER_ALL_ACCESS, WaitForMultipleObjects,
            },
        },
        UI::{
            HiDpi::{
                AdjustWindowRectExForDpi, AreDpiAwarenessContextsEqual,
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
                GetThreadDpiAwarenessContext, SetProcessDpiAwarenessContext,
            },
            Input::{
                Ime::{HIMC, ImmAssociateContext},
                KeyboardAndMouse::{
                    GetActiveWindow, GetKeyboardLayout, MAPVK_VK_TO_CHAR, MAPVK_VSC_TO_VK_EX,
                    MapVirtualKeyExW, ReleaseCapture, SetCapture, VK_DIVIDE, VK_NUMPAD0, VK_SPACE,
                },
            },
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};

mod full;
mod key;

const CLASS: PCWSTR = w!("taktvale");
const STYLE: WINDOW_STYLE = WS_OVERLAPPEDWINDOW;
const OVER: u32 = WM_APP;
const FULL: u32 = WM_APP + 1;
const BUTTONS: u32 = MK_LBUTTON.0 | MK_RBUTTON.0 | MK_MBUTTON.0 | MK_XBUTTON1.0 | MK_XBUTTON2.0;

#[derive(Clone, Debug)]
pub struct Config {
    pub title: String,
    pub size: [u32; 2],
    pub full: bool,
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
impl Window<'_> {
    /// Covers the monitor without a frame, or goes back to the size and place
    /// from before. The new size comes as an event.
    pub fn set_full(&self, full: bool) {
        // SAFETY: Only posts a message with plain values.
        let _ = unsafe { PostMessageW(hwnd(self.handle), FULL, WPARAM(full.into()), LPARAM(0)) };
    }
    /// What the player's keyboard layout has on this place, in upper case: `A`
    /// for `Key::Q` on AZERTY. Letters stay Latin on a layout such as Russian.
    /// `None` without a visible character and on the numeric keypad.
    pub fn printed(&self, key: Key) -> Option<char> {
        let code = u32::from(key::code(key)?);
        let extended = if code > 0xff { 0xe000 } else { 0 };
        // SAFETY: All calls take and return plain values.
        let (letter, sign) = unsafe {
            let thread = GetWindowThreadProcessId(hwnd(self.handle), None);
            let layout = GetKeyboardLayout(thread);
            let letter = MapVirtualKeyExW(extended | code & 0xff, MAPVK_VSC_TO_VK_EX, layout);
            (letter, MapVirtualKeyExW(letter, MAPVK_VK_TO_CHAR, layout))
        };
        if (VK_NUMPAD0.0..=VK_DIVIDE.0).contains(&(letter as u16)) {
            return None;
        }
        // The high word only marks a dead key.
        let sign = char::from_u32(sign & 0xffff)?;
        let mut upper = sign.to_uppercase();
        let single = upper.next().filter(|_| upper.next().is_none());
        Some(single.unwrap_or(sign)).filter(|c| !c.is_control() && !c.is_whitespace())
    }
}
impl HasWindowHandle for Window<'_> {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, HandleError> {
        let mut raw = Win32WindowHandle::new(self.handle);
        raw.hinstance = self.module;
        // SAFETY: `run` destroys the window when `'w` is over.
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(RawWindowHandle::Win32(raw)) })
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Wake<'w> {
    Event(Event<Window<'w>>),
    Ready,
    Timeout,
}

struct Post {
    queue: Mutex<VecDeque<Event<Window<'static>>>>,
    news: OwnedHandle,
    full: full::Full,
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
            full: Default::default(),
        })
    }
    fn queue(&self) -> MutexGuard<'_, VecDeque<Event<Window<'static>>>> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn send(&self, event: Event<Window<'static>>) {
        let mut queue = self.queue();
        match (queue.back_mut(), event) {
            (Some(Event::Resized(last)), Event::Resized(size)) => *last = size,
            (Some(Event::Pointer(Pointer::Moved(last))), Event::Pointer(Pointer::Moved(at))) => {
                *last = at
            }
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
    timer: Option<OwnedHandle>,
}
impl<'w> Shell<'w> {
    fn new(post: &'w Post, config: &'w Config) -> Self {
        let (kind, access) = (CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0);
        // SAFETY: Creates a timer, which belongs to the caller.
        let timer = unsafe {
            let raw = CreateWaitableTimerExW(None, None, kind, access);
            raw.map(|t| OwnedHandle::from_raw_handle(t.0)).ok()
        };
        Self {
            post,
            config,
            timer,
        }
    }
    fn alarm(&self, left: Duration) -> Option<HANDLE> {
        let timer = HANDLE(self.timer.as_ref()?.as_raw_handle());
        // Below zero counts from now, zero and above is a date.
        let due = -i64::try_from(left.as_nanos().div_ceil(100)).ok()?;
        // SAFETY: The timer lives as long as this object. The time outlives the call.
        let set = || unsafe { SetWaitableTimer(timer, &due, 0, None, None, false) };
        (due < 0 && set().is_ok()).then_some(timer)
    }
    pub fn next_or(&mut self, ready: Option<BorrowedHandle>, wait: Option<Duration>) -> Wake<'w> {
        let until = wait.map(|w| Instant::now() + w);
        let mut all = vec![HANDLE(self.post.news.as_raw_handle())];
        all.extend(ready.map(|r| HANDLE(r.as_raw_handle())));
        let others = all.len();
        loop {
            if let Some(event) = self.post.queue().pop_front() {
                return Wake::Event(event);
            }
            let left = until.map(|u| u.saturating_duration_since(Instant::now()));
            all.truncate(others);
            all.extend(left.and_then(|l| self.alarm(l)));
            let ms = left.filter(|_| all.len() == others).map_or(INFINITE, |l| {
                l.as_micros().div_ceil(1000).min(INFINITE as u128 - 1) as u32
            });
            // SAFETY: All handles are alive during the call.
            let woken = unsafe { WaitForMultipleObjects(&all, false, ms) };
            match woken.0 as usize {
                1 if ready.is_some() => return Wake::Ready,
                n if n < all.len() => {}
                _ => return Wake::Timeout,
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
            game(&mut Shell::new(&post, config))
        });
        let show = if config.activate {
            SW_SHOWNORMAL
        } else {
            SW_SHOWNOACTIVATE
        };
        // SAFETY: The window belongs to this thread.
        let _ = unsafe { ShowWindow(hwnd(window.handle), show) };
        pump();
        Ok(game.join().unwrap_or_else(|panic| resume_unwind(panic)))
    })
}

fn pump() {
    let mut message = MSG::default();
    // SAFETY: The message outlives every call. `OVER` ends the loop.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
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
        ImmAssociateContext(raw, HIMC::default());
        SetWindowLongPtrW(raw, GWLP_USERDATA, (&raw const *post) as isize);
        let handle = NonZeroIsize::new(raw.0 as isize).ok_or_else(io::Error::last_os_error)?;
        let window = Window {
            handle,
            module: NonZeroIsize::new(module.0 as isize),
            _run: PhantomData,
        };
        post.send(Event::Shown(window));
        post.full.set(raw, config.full);
        Ok(window)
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
        let press = |button, down| {
            if down {
                SetCapture(window);
            } else if a.0 as u32 & BUTTONS == 0 {
                let _ = ReleaseCapture();
            }
            send(Event::Pointer(Pointer::Button { button, down }))
        };
        let full = post.is_some_and(|p| p.full.on());
        let notches = (a.0 >> 16) as i16 as f32 / WHEEL_DELTA as f32;
        match message {
            WM_SIZE => {
                let size = [b.0 & 0xffff, b.0 >> 16 & 0xffff].map(|v| v as u32);
                let gone = a.0 == SIZE_MINIMIZED as usize;
                send(Event::Resized(if gone { [0; 2] } else { size }))
            }
            WM_ACTIVATE => {
                send(Event::Active(a.0 & 0xffff != WA_INACTIVE as usize));
                return DefWindowProcW(window, message, a, b);
            }
            WM_ENTERMENULOOP | WM_ENTERSIZEMOVE => send(Event::Active(false)),
            WM_EXITMENULOOP | WM_EXITSIZEMOVE => send(Event::Active(GetActiveWindow() == window)),
            WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP => {
                if let Some(key) = key::at((b.0 >> 16 & 0x1ff) as u16) {
                    let down = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
                    let again = down && b.0 >> 30 & 1 != 0;
                    send(Event::Key { key, down, again })
                }
                return DefWindowProcW(window, message, a, b);
            }
            WM_SYSCOMMAND if a.0 as u32 & 0xfff0 == SC_KEYMENU && b.0 != VK_SPACE.0 as isize => {}
            WM_MOUSEMOVE => {
                let at = [b.0, b.0 >> 16].map(|v| v as i16 as f32);
                send(Event::Pointer(Pointer::Moved(at)))
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP => press(Button::Left, message == WM_LBUTTONDOWN),
            WM_RBUTTONDOWN | WM_RBUTTONUP => press(Button::Right, message == WM_RBUTTONDOWN),
            WM_MBUTTONDOWN | WM_MBUTTONUP => press(Button::Middle, message == WM_MBUTTONDOWN),
            WM_XBUTTONDOWN | WM_XBUTTONUP => {
                let first = (a.0 >> 16) as u16 == XBUTTON1;
                let button = if first { Button::Back } else { Button::Forward };
                press(button, message == WM_XBUTTONDOWN);
                return LRESULT(1);
            }
            WM_MOUSEWHEEL => send(Event::Pointer(Pointer::Wheel([0.0, notches]))),
            WM_MOUSEHWHEEL => send(Event::Pointer(Pointer::Wheel([notches, 0.0]))),
            WM_CLOSE => send(Event::Stop),
            WM_ENDSESSION if a.0 != 0 => send(Event::Stop),
            WM_WINDOWPOSCHANGING if full => full::cover(window, &mut *(b.0 as *mut WINDOWPOS)),
            WM_DISPLAYCHANGE | WM_DPICHANGED if full => full::settle(window),
            WM_DPICHANGED => {
                let r = &*(b.0 as *const RECT);
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                let _ = SetWindowPos(window, None, r.left, r.top, w, h, flags);
            }
            FULL => {
                if let Some(post) = post {
                    post.full.set(window, a.0 != 0)
                }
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
    use windows::Win32::{
        Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        },
        System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL},
        UI::Input::{Ime::ImmGetContext, KeyboardAndMouse::*},
    };

    const ALT: isize = 1 << 29;
    const AGAIN: isize = 1 << 30;
    const UP: isize = 3 << 30;

    fn config() -> Config {
        Config {
            title: "taktvale window test".into(),
            size: [320, 200],
            full: false,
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
    fn hidden(post: &Post) -> Over {
        let over = Over(open(&config(), post).unwrap().handle);
        let active = WPARAM(WA_ACTIVE as usize);
        // SAFETY: The window belongs to this thread, which is not the one in front.
        unsafe { SendMessageW(hwnd(over.0), WM_ACTIVATE, active, LPARAM(0)) };
        post.queue().clear();
        over
    }
    fn heard(messages: &[(u32, usize, isize)]) -> Vec<Event<Window<'static>>> {
        let post = Post::new().unwrap();
        let over = hidden(&post);
        for &(message, a, b) in messages {
            // SAFETY: Only posts a message to the window of this test.
            unsafe { PostMessageW(hwnd(over.0), message, WPARAM(a), LPARAM(b)) }.unwrap()
        }
        drop(over);
        pump();
        input(&post)
    }
    fn input(post: &Post) -> Vec<Event<Window<'static>>> {
        let mut all: Vec<_> = post.queue().drain(..).collect();
        all.retain(|e| !matches!(e, Event::Active(_)));
        all
    }
    fn press(key: Key) -> Event<Window<'static>> {
        let (down, again) = (true, false);
        Event::Key { key, down, again }
    }
    fn release(key: Key) -> Event<Window<'static>> {
        let (down, again) = (false, false);
        Event::Key { key, down, again }
    }
    fn button(button: Button, down: bool) -> Event<Window<'static>> {
        Event::Pointer(Pointer::Button { button, down })
    }
    fn moved(at: [f32; 2]) -> Event<Window<'static>> {
        Event::Pointer(Pointer::Moved(at))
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
                    _ => "input",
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
    fn only_the_last_place_waits_but_never_behind_another_event() {
        let post = Post::new().unwrap();
        let click = button(Button::Left, true);
        let size = Event::Resized([3; 2]);
        for event in [click, size] {
            post.send(moved([1.0, 2.0]));
            post.send(moved([3.0, 4.0]));
            post.send(event);
        }
        post.send(moved([5.0, 6.0]));
        let all: Vec<_> = post.queue().drain(..).collect();
        let last = moved([3.0, 4.0]);
        assert_eq!(all, [last, click, last, size, moved([5.0, 6.0])])
    }

    #[test]
    fn a_key_is_a_place_and_not_a_letter() {
        let keys = [
            (VK_A, 0x10, Key::Q),
            (VK_PROCESSKEY, 0x1e, Key::A),
            (VK_SHIFT, 0x2a, Key::ShiftLeft),
            (VK_SHIFT, 0x36, Key::ShiftRight),
            (VK_SHIFT, 0x136, Key::ShiftRight),
            (VK_CONTROL, 0x1d, Key::ControlLeft),
            (VK_CONTROL, 0x11d, Key::ControlRight),
            (VK_RETURN, 0x1c, Key::Enter),
            (VK_RETURN, 0x11c, Key::NumpadEnter),
            (VK_LEFT, 0x14b, Key::ArrowLeft),
            (VK_LEFT, 0x4b, Key::Numpad4),
            (VK_UP, 0x148, Key::ArrowUp),
            (VK_UP, 0x48, Key::Numpad8),
            (VK_RIGHT, 0x14d, Key::ArrowRight),
            (VK_RIGHT, 0x4d, Key::Numpad6),
            (VK_DOWN, 0x150, Key::ArrowDown),
            (VK_DOWN, 0x50, Key::Numpad2),
        ];
        let down = keys.map(|(letter, code, _)| (WM_KEYDOWN, letter.0 as usize, code << 16));
        assert_eq!(heard(&down), keys.map(|(.., key)| press(key)));
        let nameless = [(VK_CAPITAL, 0x3a), (VK_NUMLOCK, 0x145), (VK_A, 0)];
        let down = nameless.map(|(letter, code)| (WM_KEYDOWN, letter.0 as usize, code << 16));
        assert_eq!(heard(&down), [])
    }

    #[test]
    fn a_held_key_comes_again() {
        let (letter, place) = (VK_W.0 as usize, 0x11 << 16);
        let all = heard(&[
            (WM_KEYDOWN, letter, place),
            (WM_KEYDOWN, letter, place | AGAIN),
            (WM_KEYUP, letter, place | UP),
        ]);
        let (key, down, again) = (Key::W, true, true);
        let expected = [press(key), Event::Key { key, down, again }, release(key)];
        assert_eq!(all, expected)
    }

    #[test]
    fn f10_and_a_single_alt_open_no_menu_that_takes_the_next_key() {
        let keys = [
            (VK_F10, 0x44 << 16, Key::F10),
            (VK_MENU, 0x38 << 16 | ALT, Key::AltLeft),
            (VK_MENU, 0x138 << 16 | ALT, Key::AltRight),
        ];
        for (letter, place, key) in keys {
            let all = heard(&[
                (WM_SYSKEYDOWN, letter.0 as usize, place),
                (WM_SYSKEYUP, letter.0 as usize, place | UP),
                (WM_KEYDOWN, VK_A.0 as usize, 0x1e << 16),
            ]);
            assert_eq!(all, [press(key), release(key), press(Key::A)])
        }
    }

    #[test]
    fn alt_still_closes_the_window_and_opens_its_menu() {
        let f4 = (WM_SYSKEYDOWN, VK_F4.0 as usize, 0x3e << 16 | ALT);
        let post = Post::new().unwrap();
        let over = hidden(&post);
        // SAFETY: The window belongs to this thread.
        unsafe { SendMessageW(hwnd(over.0), f4.0, WPARAM(f4.1), LPARAM(f4.2)) };
        drop(over);
        pump();
        assert_eq!(input(&post), [press(Key::F4), Event::Stop]);

        let space = (WM_SYSCHAR, VK_SPACE.0 as usize, 0x39 << 16 | ALT);
        let menu_takes_it = (WM_MOUSEMOVE, 0, 0);
        assert_eq!(heard(&[space, menu_takes_it]), [])
    }

    #[test]
    fn a_drag_goes_on_outside_of_the_window_until_the_last_button_is_up() {
        let post = Post::new().unwrap();
        let over = hidden(&post);
        let window = hwnd(over.0);
        let holds = |message, buttons: u32, x: i16, y: i16| {
            let at = (y as u16 as isize) << 16 | x as u16 as isize;
            // SAFETY: The window belongs to this thread.
            unsafe {
                SendMessageW(window, message, WPARAM(buttons as usize), LPARAM(at));
                GetCapture() == window
            }
        };
        let (left, back) = (MK_LBUTTON.0, MK_XBUTTON1.0);
        assert!(holds(WM_LBUTTONDOWN, left, 1, 2));
        assert!(holds(WM_MOUSEMOVE, left, -5, 300));
        assert!(holds(WM_XBUTTONDOWN, 1 << 16 | left | back, -5, 300));
        assert!(holds(WM_LBUTTONUP, back, -5, 300));
        assert!(!holds(WM_XBUTTONUP, 1 << 16, -5, 300));
        let expected = [
            button(Button::Left, true),
            moved([-5.0, 300.0]),
            button(Button::Back, true),
            button(Button::Left, false),
            button(Button::Back, false),
        ];
        assert_eq!(input(&post), expected)
    }

    #[test]
    fn a_game_is_not_active_while_the_menu_or_a_move_takes_the_keys() {
        let post = Post::new().unwrap();
        let over = hidden(&post);
        for message in [
            WM_ENTERMENULOOP,
            WM_EXITMENULOOP,
            WM_ENTERSIZEMOVE,
            WM_EXITSIZEMOVE,
        ] {
            // SAFETY: The window belongs to this thread.
            unsafe { SendMessageW(hwnd(over.0), message, WPARAM(0), LPARAM(0)) };
        }
        let all: Vec<_> = post.queue().drain(..).collect();
        assert_eq!(all, [false, true, false, true].map(Event::Active))
    }

    #[test]
    fn a_menu_that_ends_behind_another_window_leaves_the_game_inactive() {
        let post = Post::new().unwrap();
        let over = Over(open(&config(), &post).unwrap().handle);
        // SAFETY: The window belongs to this thread and was never active.
        unsafe { SendMessageW(hwnd(over.0), WM_EXITMENULOOP, WPARAM(0), LPARAM(0)) };
        assert_eq!(post.queue().pop_back(), Some(Event::Active(false)))
    }

    #[test]
    fn a_wheel_gives_parts_of_a_notch() {
        let turn = |steps: i16| (steps as u16 as usize) << 16;
        let screen = -7 << 16 | 9;
        let all = heard(&[
            (WM_MOUSEWHEEL, turn(60), screen),
            (WM_MOUSEWHEEL, turn(60), screen),
            (WM_MOUSEWHEEL, turn(-120), screen),
            (WM_MOUSEHWHEEL, turn(30), screen),
        ]);
        let expected = [[0.0, 0.5], [0.0, 0.5], [0.0, -1.0], [0.25, 0.0]];
        assert_eq!(all, expected.map(|by| Event::Pointer(Pointer::Wheel(by))))
    }

    #[test]
    fn keys_go_to_the_active_window_and_not_to_an_ime() {
        let post = Post::new().unwrap();
        let over = hidden(&post);
        // SAFETY: Both calls only ask about the window of this thread.
        let (focus, ime) = unsafe { (GetFocus(), ImmGetContext(hwnd(over.0))) };
        assert_eq!(focus, hwnd(over.0));
        assert!(ime.is_invalid())
    }

    fn state(window: Window) -> (WINDOW_STYLE, RECT, RECT) {
        let window = hwnd(window.handle);
        let mut message = MSG::default();
        let (mut outer, mut inner) = (RECT::default(), RECT::default());
        // SAFETY: The window belongs to this thread. Every pointer outlives its call.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
            GetWindowRect(window, &mut outer).unwrap();
            GetClientRect(window, &mut inner).unwrap();
            let style = WINDOW_STYLE(GetWindowLongPtrW(window, GWL_STYLE) as u32);
            assert!(!style.contains(WS_VISIBLE));
            (style, outer, inner)
        }
    }
    fn monitor(window: Window) -> RECT {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: The structure outlives the call.
        unsafe {
            let at = MonitorFromWindow(hwnd(window.handle), MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(at, &mut info).unwrap()
        }
        info.rcMonitor
    }

    #[test]
    fn a_window_covers_its_monitor_and_goes_back() {
        let post = Post::new().unwrap();
        let window = open(&config(), &post).unwrap();
        let _over = Over(window.handle);
        let (before, all) = (state(window), monitor(window));
        let size = [all.right - all.left, all.bottom - all.top].map(|v| v as u32);
        post.queue().clear();
        for _ in 0..2 {
            window.set_full(true);
            let (style, outer, inner) = state(window);
            assert!(style.contains(WS_POPUP) && !style.contains(WS_CAPTION));
            assert_eq!(outer, all);
            assert_eq!([inner.right, inner.bottom].map(|v| v as u32), size)
        }
        assert_eq!(input(&post), [Event::Resized(size)]);

        let flags = SWP_NOZORDER | SWP_NOACTIVATE;
        // SAFETY: The window belongs to this thread.
        unsafe { SetWindowPos(hwnd(window.handle), None, 9, 9, 99, 99, flags) }.unwrap();
        assert_eq!(state(window).1, monitor(window));
        assert_eq!(input(&post), []);

        for _ in 0..2 {
            window.set_full(false);
            assert_eq!(state(window), before)
        }
        assert_eq!(input(&post), [Event::Resized([320, 200])])
    }

    #[test]
    fn a_window_that_opened_full_goes_back_to_its_configured_size() {
        let post = Post::new().unwrap();
        let config = Config {
            full: true,
            ..config()
        };
        let window = open(&config, &post).unwrap();
        let _over = Over(window.handle);
        assert_eq!(post.queue().front(), Some(&Event::Shown(window)));
        assert_eq!(state(window).1, monitor(window));
        window.set_full(false);
        let (style, _, inner) = state(window);
        assert!(style.contains(STYLE) && !style.contains(WS_POPUP));
        assert_eq!([inner.right, inner.bottom], [320, 200])
    }

    #[test]
    fn only_keys_with_a_visible_character_have_a_print() {
        let post = Post::new().unwrap();
        let window = open(&config(), &post).unwrap();
        let _over = Over(window.handle);
        for &key in Key::ALL {
            let print = window.printed(key);
            let name = key.name();
            if name.len() == 1 || name.starts_with("Digit") {
                assert!(print.is_some(), "{name}")
            }
        }
        for key in [
            Key::Tab,
            Key::Enter,
            Key::Space,
            Key::F1,
            Key::ArrowUp,
            Key::ShiftRight,
            Key::Numpad1,
            Key::NumpadAdd,
            Key::NumpadDivide,
        ] {
            assert_eq!(window.printed(key), None, "{}", key.name())
        }
    }

    #[test]
    fn a_wait_ends_close_to_its_deadline_and_never_before() {
        let (post, config) = (Post::new().unwrap(), config());
        let mut shell = Shell::new(&post, &config);
        let wait = Duration::from_millis(5);
        // SAFETY: Only for the thread of this test, which else waits for a core on a busy machine.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) }.unwrap();
        let mut all = [(); 50].map(|()| {
            let start = Instant::now();
            assert_eq!(shell.next(Some(wait)), None);
            start.elapsed()
        });
        all.sort();
        assert!(all[0] >= wait, "{all:?}");
        assert!(all[25] < wait + Duration::from_millis(3), "{all:?}")
    }

    #[test]
    fn a_handle_ends_a_wait_but_an_event_comes_first() {
        let (post, ready) = (Post::new().unwrap(), Post::new().unwrap());
        let config = config();
        let mut shell = Shell::new(&post, &config);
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
        let shell = Shell::new(&post, &config);
        assert_eq!(shell.read("lib.rs").unwrap(), include_bytes!("lib.rs"));
        for outside in ["../Cargo.toml", "/lib.rs", "C:/lib.rs"] {
            let kind = shell.read(outside).unwrap_err().kind();
            assert_eq!(kind, io::ErrorKind::InvalidInput, "{outside}")
        }
    }
}
