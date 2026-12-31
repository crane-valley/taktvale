use super::STYLE;
use std::sync::{Mutex, MutexGuard, PoisonError};
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{
        GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
    },
    UI::WindowsAndMessaging::*,
};

#[derive(Default)]
pub struct Full(Mutex<Option<WINDOWPLACEMENT>>);
impl Full {
    // `SetWindowPos` and the like call `hear`, which asks `on`. Nothing may hold this meanwhile.
    fn before(&self) -> MutexGuard<'_, Option<WINDOWPLACEMENT>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn on(&self) -> bool {
        self.before().is_some()
    }
    pub fn set(&self, window: HWND, full: bool) {
        if full == self.on() {
            return;
        }
        // SAFETY: Every pointer outlives its call. The style leaves the class and its data alone.
        unsafe {
            let style = GetWindowLongPtrW(window, GWL_STYLE) as u32;
            let style = style & !(STYLE | WS_POPUP | WS_MAXIMIZE).0;
            let with = |more: WINDOW_STYLE| {
                SetWindowLongPtrW(window, GWL_STYLE, (style | more.0) as isize);
            };
            if full {
                let mut now = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                if GetWindowPlacement(window, &mut now).is_err() {
                    return;
                }
                if now.showCmd == SW_SHOWMAXIMIZED.0 as u32 {
                    now.flags |= WPF_RESTORETOMAXIMIZED
                }
                *self.before() = Some(now);
                with(WS_POPUP)
            } else {
                let mut to = self.before().take().unwrap_or_default();
                let show = if !IsWindowVisible(window).as_bool() {
                    SW_HIDE
                } else if IsIconic(window).as_bool() {
                    SW_SHOWMINNOACTIVE
                } else if to.flags.contains(WPF_RESTORETOMAXIMIZED) {
                    SW_SHOWMAXIMIZED
                } else {
                    SW_SHOWNOACTIVATE
                };
                to.showCmd = show.0 as u32;
                with(STYLE);
                // On the way to a monitor with another scale the size changes once more.
                for _ in 0..2 {
                    let _ = SetWindowPlacement(window, &to);
                }
            }
        }
        settle(window)
    }
}

pub fn settle(window: HWND) {
    let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    // SAFETY: Takes plain values.
    let _ = unsafe { SetWindowPos(window, None, 0, 0, 0, 0, keep | SWP_FRAMECHANGED) };
}

pub fn screen(monitor: HMONITOR) -> Option<MONITORINFO> {
    let mut screen = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: The structure outlives the call.
    let known = unsafe { GetMonitorInfoW(monitor, &mut screen) };
    known.as_bool().then_some(screen)
}

pub fn cover(window: HWND, to: &mut WINDOWPOS) {
    let mut there = RECT::default();
    // SAFETY: Every pointer outlives its call.
    let nearest = unsafe {
        if IsIconic(window).as_bool() || GetWindowRect(window, &mut there).is_err() {
            return;
        }
        let mut size = [there.right - there.left, there.bottom - there.top];
        if !to.flags.contains(SWP_NOMOVE) {
            (there.left, there.top) = (to.x, to.y)
        }
        if !to.flags.contains(SWP_NOSIZE) {
            size = [to.cx, to.cy]
        }
        there.right = there.left + size[0];
        there.bottom = there.top + size[1];
        MonitorFromRect(&there, MONITOR_DEFAULTTONEAREST)
    };
    let Some(screen) = screen(nearest) else {
        return;
    };
    let all = screen.rcMonitor;
    (to.x, to.y) = (all.left, all.top);
    (to.cx, to.cy) = (all.right - all.left, all.bottom - all.top);
    to.flags &= !(SWP_NOMOVE | SWP_NOSIZE)
}
