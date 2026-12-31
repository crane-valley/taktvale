use super::{
    Language,
    pad::{Family, Input, Seat, Source, State},
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        Globalization::{GetUserDefaultLocaleName, GetUserPreferredUILanguages, MUI_LANGUAGE_NAME},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::{
                self as raw,
                XboxController::{XINPUT_STATE, XInputGetState},
            },
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, PWSTR, w},
};

fn display_languages() -> String {
    let mut buf = [0_u16; 1024];
    let (mut count, mut len) = (0, buf.len() as u32);
    let names = PWSTR(buf.as_mut_ptr());
    // SAFETY: The outputs outlive the call and the length is the capacity in UTF-16 units.
    let found =
        unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, names, &mut len) };
    match found {
        Ok(()) => String::from_utf16_lossy(&buf[..len as usize]),
        Err(_) => String::new(),
    }
}

pub fn system_language(steam: Option<&str>) -> Language {
    let mut buf = [0; 85];
    // SAFETY: The binding passes the actual slice capacity in UTF-16 units.
    let len = unsafe { GetUserDefaultLocaleName(&mut buf) }.max(0) as usize;
    let format = String::from_utf16_lossy(&buf[..len.saturating_sub(1)]);
    let names = display_languages();
    Language::preferred(None, steam, names.split('\0').chain([format.as_str()]))
}

/// Create one and sample it on the same thread, which needs no message loop.
/// An existing gamepad registration is left alone. XInput remains available.
pub struct Controllers {
    window: Option<Receiver>,
    seat: Seat,
    sources: Vec<Source>,
    slots: [bool; 4],
    probe: usize,
    scan: Option<Instant>,
}

impl Controllers {
    pub fn open() -> Self {
        Self {
            window: Receiver::open(),
            seat: Seat::default(),
            sources: Vec::new(),
            slots: [false; 4],
            probe: 0,
            scan: None,
        }
    }

    pub fn raw_available(&self) -> bool {
        self.window.is_some()
    }

    /// Discard transitions on focus loss, including ones queued before
    /// the application received a matching focus notification.
    pub fn reset(&mut self) {
        self.seat.reset();
        self.scan = None;
        if let Some(window) = &self.window {
            window.pump();
            REPORTS.with(|cell| cell.borrow_mut().reset());
        }
    }

    pub fn sample(&mut self, now: Instant, input: Input) -> (Option<Family>, State) {
        self.sources.clear();
        if input != Input::DualSense {
            self.xinput(now);
        }
        if let Some(window) = &self.window {
            window.pump();
            REPORTS.with(|cell| cell.borrow_mut().take(now, &mut self.sources));
        }
        self.seat.sample(input, now, &self.sources)
    }

    fn xinput(&mut self, now: Instant) {
        let all = self.scan.is_none();
        let due = self.scan.is_none_or(|next| next <= now);
        if due {
            self.scan = Some(now + Duration::from_millis(200));
            self.probe = (self.probe + 1) % self.slots.len();
        }
        for (id, connected) in self.slots.iter_mut().enumerate() {
            if !(*connected || all || due && id == self.probe) {
                continue;
            }
            let state = xinput(id as u32);
            *connected = state.is_some();
            self.sources.extend(state.map(|state| Source {
                family: Family::Xbox,
                id,
                state,
            }));
        }
    }
}

fn xinput(index: u32) -> Option<State> {
    let mut sample = XINPUT_STATE::default();
    // SAFETY: The caller uses one of four slots and an initialized output.
    if unsafe { XInputGetState(index, &mut sample) } != 0 {
        return None;
    }
    let p = sample.Gamepad;
    Some(State::xinput(
        p.wButtons.0,
        [p.bLeftTrigger, p.bRightTrigger],
        [p.sThumbLX, p.sThumbLY, p.sThumbRX, p.sThumbRY],
    ))
}

struct Device {
    id: usize,
    last: Option<Instant>,
    state: State,
    pending: VecDeque<State>,
    lost: bool,
    waits: u32,
}

#[derive(Default)]
struct Reports(Vec<Device>);

impl Reports {
    fn knows(&self, id: usize) -> bool {
        self.0.iter().any(|d| d.id == id)
    }

    fn reset(&mut self) {
        self.0.retain(|d| d.last.is_some() || !d.lost);
        for d in &mut self.0 {
            d.pending.clear();
            // Foreground reports can stop during a short focus change. The old
            // neutral sample cannot tell us whether a button is now held.
            d.waits = u32::MAX;
            d.state = State::default();
            d.last = None;
            d.lost = false;
        }
    }

    fn push(&mut self, id: usize, state: State, now: Instant) {
        let at = self.0.iter().position(|d| d.id == id);
        let at = at.unwrap_or_else(|| {
            self.0.push(Device {
                id,
                last: None,
                state: State::default(),
                pending: VecDeque::new(),
                lost: false,
                waits: 0,
            });
            self.0.len() - 1
        });
        let d = &mut self.0[at];
        let first = d.last.replace(now).is_none();
        let waits = d.waits & state.moved();
        let rested = std::mem::replace(&mut d.waits, waits) != waits;
        let state = state.without(waits);
        if !d.lost && (first || rested || state.buttons() != d.state.buttons()) {
            if d.pending.len() == 32 {
                // Re-arm from the latest sample only. A stale neutral transition
                // must not make the next held button look like a new press.
                d.pending.clear();
                d.lost = true;
            } else {
                d.pending.push_back(state);
            }
        }
        d.state = state;
    }

    fn remove(&mut self, id: usize) {
        if let Some(d) = self.0.iter_mut().find(|d| d.id == id) {
            d.pending.clear();
            d.lost = true;
            d.last = None;
            d.waits = 0;
        }
    }

    fn take(&mut self, now: Instant, out: &mut Vec<Source>) {
        self.0.retain_mut(|d| {
            let lost = std::mem::take(&mut d.lost);
            if lost && d.last.is_none() {
                return false;
            }
            let last = *d.last.get_or_insert(now);
            if now.saturating_duration_since(last) > Duration::from_millis(500) {
                return false;
            }
            if !lost {
                out.push(Source {
                    family: Family::DualSense,
                    id: d.id,
                    state: d.pending.pop_front().unwrap_or(d.state),
                });
            }
            true
        });
    }
}

thread_local! {static REPORTS:RefCell<Reports>=RefCell::default();}

const CLASS: PCWSTR = w!("Taktvale.Player.Gamepad");
const DEVICE_SIZE: u32 = size_of::<raw::RAWINPUTDEVICE>() as u32;
const PAD: (u16, u16) = (1, 5);

// Never replace another registration, including a page-wide subscription.
fn registration() -> Option<Option<HWND>> {
    let mut entries = [raw::RAWINPUTDEVICE::default(); 32];
    let mut count = entries.len() as u32;
    // SAFETY: The count is the capacity of an aligned array of the specified records.
    let n = unsafe {
        raw::GetRegisteredRawInputDevices(Some(entries.as_mut_ptr()), &mut count, DEVICE_SIZE)
    };
    Some(
        entries
            .get(..n as usize)?
            .iter()
            .find(|e| e.usUsagePage == PAD.0 && matches!(e.usUsage, 0 | 5))
            .map(|e| e.hwndTarget),
    )
}

struct Receiver {
    hwnd: HWND,
    instance: HINSTANCE,
}

impl Receiver {
    fn open() -> Option<Self> {
        if registration()?.is_some() {
            return None;
        }
        // SAFETY: The class name, module and procedure are valid throughout
        // this UI-thread window's lifetime. No Rust object pointer is stored.
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None).ok()?.0);
            if RegisterClassW(&WNDCLASSW {
                lpszClassName: CLASS,
                hInstance: instance,
                lpfnWndProc: Some(procedure),
                ..Default::default()
            }) == 0
            {
                return None;
            }
            let Ok(hwnd) = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                CLASS,
                PCWSTR::null(),
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                instance,
                None,
            ) else {
                let _ = UnregisterClassW(CLASS, instance);
                return None;
            };
            let receiver = Self { hwnd, instance };
            let device = raw::RAWINPUTDEVICE {
                usUsagePage: PAD.0,
                usUsage: PAD.1,
                dwFlags: raw::RIDEV_DEVNOTIFY,
                hwndTarget: hwnd,
            };
            raw::RegisterRawInputDevices(&[device], DEVICE_SIZE).ok()?;
            Some(receiver)
        }
    }

    fn pump(&self) {
        let mut message = MSG::default();
        // SAFETY: The window belongs to this thread. The message outlives the calls.
        unsafe {
            while PeekMessageW(&mut message, self.hwnd, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    PostQuitMessage(message.wParam.0 as i32);
                    break;
                }
                DispatchMessageW(&message);
            }
        }
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        // SAFETY: HWND confines this owner to its creating thread. Only
        // unregister the gamepad if the registration still belongs to us.
        unsafe {
            if registration() == Some(Some(self.hwnd)) {
                let device = raw::RAWINPUTDEVICE {
                    usUsagePage: PAD.0,
                    usUsage: PAD.1,
                    dwFlags: raw::RIDEV_REMOVE,
                    hwndTarget: HWND::default(),
                };
                let _ = raw::RegisterRawInputDevices(&[device], DEVICE_SIZE);
            }
            let _ = DestroyWindow(self.hwnd);
            let _ = UnregisterClassW(CLASS, self.instance);
        }
        REPORTS.with(|cell| *cell.borrow_mut() = Reports::default());
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_INPUT if w.0 & 0xff == 0 => on_input(raw::HRAWINPUT(l.0 as _)),
        WM_INPUT_DEVICE_CHANGE if w.0 == GIDC_REMOVAL as usize => {
            let _ = REPORTS.try_with(|cell| {
                if let Ok(mut r) = cell.try_borrow_mut() {
                    r.remove(l.0 as usize)
                }
            });
        }
        _ => {}
    }
    // SAFETY: Forward the original message, including foreground raw
    // input for which Windows requires default processing to release it.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

fn supported(device: HANDLE) -> bool {
    let mut len = size_of::<raw::RID_DEVICE_INFO>() as u32;
    let mut info = raw::RID_DEVICE_INFO {
        cbSize: len,
        ..Default::default()
    };
    // SAFETY: cbSize and the writable buffer refer to the same info record.
    let n = unsafe {
        raw::GetRawInputDeviceInfoW(
            device,
            raw::RIDI_DEVICEINFO,
            Some((&raw mut info).cast()),
            &mut len,
        )
    };
    if n != info.cbSize || info.dwType != raw::RIM_TYPEHID {
        return false;
    }
    // SAFETY: The verified type selects the HID member.
    let hid = unsafe { info.Anonymous.hid };
    (hid.usUsagePage, hid.usUsage) == PAD
        && hid.dwVendorId == 0x054c
        && matches!(hid.dwProductId, 0x0ce6 | 0x0df2)
}

fn on_input(handle: raw::HRAWINPUT) {
    const HEAD: usize = size_of::<raw::RAWINPUTHEADER>();
    const MAX: usize = 4096;
    #[repr(align(8))]
    struct Buffer([u8; MAX]);
    let mut buffer = Buffer([0; MAX]);
    let mut size = MAX as u32;
    // SAFETY: GetRawInputData validates the message handle. The byte array
    // is DWORD aligned and size bounds the requested copy.
    let n = unsafe {
        raw::GetRawInputData(
            handle,
            raw::RID_INPUT,
            Some(buffer.0.as_mut_ptr().cast()),
            &mut size,
            HEAD as u32,
        )
    } as usize;
    let Some(data) = buffer.0.get(..n).filter(|d| d.len() >= HEAD + 8) else {
        return;
    };
    // SAFETY: The complete fixed header is present. All fields are plain
    // integers or opaque handle values and no reference escapes.
    let header = unsafe { data.as_ptr().cast::<raw::RAWINPUTHEADER>().read_unaligned() };
    if header.dwType != raw::RIM_TYPEHID.0 || header.dwSize as usize != n {
        return;
    }
    let id = header.hDevice.0 as usize;
    let known = REPORTS
        .try_with(|cell| cell.try_borrow().is_ok_and(|r| r.knows(id)))
        .unwrap_or(false);
    if !known && !supported(header.hDevice) {
        return;
    }
    let payload = &data[HEAD..];
    let width = u32::from_ne_bytes(payload[..4].try_into().unwrap()) as usize;
    let count = u32::from_ne_bytes(payload[4..8].try_into().unwrap()) as usize;
    if !matches!(width, 10 | 64 | 78) || count == 0 || count > (payload.len() - 8) / width {
        return;
    }
    let now = Instant::now();
    let _ = REPORTS.try_with(|cell| {
        if let Ok(mut r) = cell.try_borrow_mut() {
            for report in payload[8..].chunks_exact(width).take(count) {
                if let Some(state) = State::dualsense(report) {
                    r.push(id, state, now)
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take(r: &mut Reports, now: Instant) -> Vec<(usize, State)> {
        let mut out = Vec::new();
        r.take(now, &mut out);
        out.iter().map(|s| (s.id, s.state)).collect()
    }

    #[test]
    fn taps_survive_polling_and_removal_cannot_leave_a_held_action() {
        let mut r = Reports::default();
        let now = Instant::now();
        let rest = State::default();
        let tap = State::xinput(0x1000, [0; 2], [0; 4]);
        for (id, button) in [(2, rest), (12, tap), (2, tap), (2, rest)] {
            r.push(id, button, now)
        }
        for state in [rest, tap, rest, rest] {
            assert_eq!(take(&mut r, now), [(2, state), (12, tap)]);
        }
        r.push(2, tap, now);
        r.remove(2);
        assert_eq!(take(&mut r, now), [(12, tap)]);
        r.remove(12);
        assert_eq!(take(&mut r, now), []);
        r.push(3, tap, now);
        assert_eq!(take(&mut r, now + Duration::from_secs(1)), []);
    }

    #[test]
    fn overflow_and_reconnect_do_not_replay_a_stale_neutral_report() {
        let mut r = Reports::default();
        let now = Instant::now();
        let rest = State::default();
        let press = State::xinput(0x1000, [0; 2], [0; 4]);
        for _ in 0..17 {
            r.push(1, rest, now);
            r.push(1, press, now);
        }
        assert_eq!(take(&mut r, now), []);
        assert_eq!(take(&mut r, now), [(1, press)]);
        r.remove(1);
        r.push(2, rest, now);
        r.push(2, press, now);
        assert_eq!(take(&mut r, now), [(2, rest)]);
        assert_eq!(take(&mut r, now), [(2, press)]);
        r.remove(2);
        r.push(2, press, now);
        assert_eq!(take(&mut r, now), []);
        assert_eq!(take(&mut r, now), [(2, press)]);
    }

    #[test]
    fn focus_return_waits_for_a_fresh_neutral_report_without_losing_the_device() {
        let mut r = Reports::default();
        let now = Instant::now();
        let rest = State::default();
        let press = State::xinput(0x1000, [0; 2], [0; 4]);
        let [moving, both] = [0, 0x1000].map(|m| State::xinput(m, [0; 2], [30000, 0, 0, 0]));
        r.push(7, rest, now);
        assert_eq!(take(&mut r, now), [(7, rest)]);
        r.reset();
        assert_eq!(take(&mut r, now), [(7, rest)]);
        for held in [both, moving] {
            r.push(7, held, now);
            assert_eq!(take(&mut r, now), [(7, rest)]);
        }
        r.push(7, rest, now);
        r.push(7, press, now);
        assert_eq!(take(&mut r, now), [(7, rest)]);
        assert_eq!(take(&mut r, now), [(7, press)]);
        r.reset();
        r.push(7, press, now);
        assert_eq!(take(&mut r, now), [(7, rest)]);
        r.reset();
        let later = now + Duration::from_secs(60);
        assert_eq!(take(&mut r, later), [(7, rest)]);
        assert_eq!(take(&mut r, later + Duration::from_secs(1)), []);
    }

    #[test]
    fn a_worn_stick_does_not_hold_back_the_reports_after_a_focus_return() {
        let mut r = Reports::default();
        let now = Instant::now();
        let rest = State::default();
        let press = State::xinput(0x1000, [0; 2], [0; 4]);
        let worn = |mask| State::xinput(mask, [0; 2], [0, 0, 19000, 0]);
        r.push(7, rest, now);
        r.reset();
        for (state, seen) in [
            (worn(0), rest),
            (worn(0x1000), press),
            (worn(0), rest),
            (rest, rest),
            (worn(0x1000), worn(0x1000)),
        ] {
            r.push(7, state, now);
            assert_eq!(take(&mut r, now), [(7, seen)]);
        }
    }

    #[test]
    fn windows_names_the_languages_it_is_shown_in() {
        let names = display_languages();
        assert!(
            names.starts_with(|c: char| c.is_ascii_alphabetic()),
            "{names:?}"
        );
    }

    #[test]
    fn subscription_lives_only_on_the_owning_thread_and_never_replaces_a_gamepad() {
        if registration() != Some(None) {
            return;
        }
        let mut first = Controllers::open();
        assert!(first.raw_available());
        let now = Instant::now();
        let rest = State::default();
        let press = State::xinput(0x1000, [0; 2], [0; 4]);
        let connected = (Some(Family::DualSense), rest);
        let send = |s| REPORTS.with(|cell| cell.borrow_mut().push(42, s, now));
        send(rest);
        assert_eq!(first.sample(now, Input::DualSense), connected);
        send(rest);
        send(press);
        first.reset();
        assert_eq!(first.sample(now, Input::DualSense), connected);
        assert_eq!(first.sample(now, Input::DualSense), connected);
        send(rest);
        send(press);
        assert_eq!(first.sample(now, Input::DualSense), connected);
        assert_eq!(
            first.sample(now, Input::DualSense),
            (Some(Family::DualSense), press)
        );
        let (removal, pad) = (WPARAM(GIDC_REMOVAL as usize), LPARAM(42));
        let window = first.window.as_ref().unwrap().hwnd;
        // SAFETY: Only posts a message to the window of this test.
        unsafe { PostMessageW(window, WM_INPUT_DEVICE_CHANGE, removal, pad) }.unwrap();
        assert_eq!(first.sample(now, Input::DualSense), (None, rest));
        send(rest);
        // SAFETY: The messages go to the window and the thread of this test.
        unsafe {
            PostMessageW(window, WM_INPUT_DEVICE_CHANGE, removal, pad).unwrap();
            PostQuitMessage(7)
        }
        first.reset();
        assert!(!REPORTS.with(|cell| cell.borrow().knows(42)));
        let mut last = MSG::default();
        // SAFETY: The message outlives the call.
        let found = unsafe { PeekMessageW(&mut last, None, 0, 0, PM_REMOVE) };
        assert!(found.as_bool() && last.message == WM_QUIT && last.wParam == WPARAM(7));
        let other = Controllers::open();
        assert!(!other.raw_available());
        drop(first);
        assert_eq!(registration(), Some(None));
        assert!(Controllers::open().raw_available());
    }
}
