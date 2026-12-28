use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::io::{Error, Result};
use windows::{
    Win32::{
        Foundation::{FILETIME, HWND, RECT},
        Graphics::{
            Direct3D::D3D_FEATURE_LEVEL_11_0, Direct3D12::*, Dwm::DwmFlush, Dxgi::*, Gdi::*,
        },
        Storage::Xps::{PRINT_WINDOW_FLAGS, PW_CLIENTONLY, PrintWindow},
        System::Threading::{GetCurrentProcess, GetProcessTimes, GetSystemTimes},
        UI::{
            HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow},
            WindowsAndMessaging::*,
        },
    },
    core::Interface,
};

fn hwnd(window: &impl HasWindowHandle) -> Result<HWND> {
    match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(w)) => Ok(HWND(w.hwnd.get() as *mut _)),
        _ => Err(Error::other("no Win32 window")),
    }
}

pub fn client(window: &impl HasWindowHandle) -> Result<[u32; 2]> {
    let mut r = RECT::default();
    // SAFETY: The call writes `r`.
    unsafe { GetClientRect(hwnd(window)?, &mut r) }?;
    Ok([r.right as u32, r.bottom as u32])
}

pub fn resize(window: &impl HasWindowHandle, size: [u32; 2]) -> Result<()> {
    let window = hwnd(window)?;
    let mut r = RECT {
        left: 0,
        top: 0,
        right: size[0] as i32,
        bottom: size[1] as i32,
    };
    let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
    // SAFETY: Plain values, but for `r`, which the call writes.
    unsafe {
        let style = |which| GetWindowLongPtrW(window, which) as u32;
        let (style, more) = (
            WINDOW_STYLE(style(GWL_STYLE)),
            WINDOW_EX_STYLE(style(GWL_EXSTYLE)),
        );
        AdjustWindowRectExForDpi(&mut r, style, false, more, GetDpiForWindow(window))?;
        SetWindowPos(
            window,
            None,
            0,
            0,
            r.right - r.left,
            r.bottom - r.top,
            flags,
        )?
    }
    Ok(())
}

fn show(window: &impl HasWindowHandle, how: SHOW_WINDOW_CMD) -> Result<()> {
    // SAFETY: Plain values.
    let _ = unsafe { ShowWindow(hwnd(window)?, how) };
    Ok(())
}
pub fn minimise(window: &impl HasWindowHandle) -> Result<()> {
    show(window, SW_SHOWMINNOACTIVE)
}
pub fn restore(window: &impl HasWindowHandle) -> Result<()> {
    show(window, SW_SHOWNOACTIVATE)
}
/// Windows has no way to maximise without the focus, so the window is barred
/// from it meanwhile.
pub fn maximise(window: &impl HasWindowHandle) -> Result<()> {
    let raw = hwnd(window)?;
    // SAFETY: Plain values.
    unsafe {
        let before = GetWindowLongPtrW(raw, GWL_EXSTYLE);
        SetWindowLongPtrW(raw, GWL_EXSTYLE, before | WS_EX_NOACTIVATE.0 as isize);
        show(window, SW_MAXIMIZE)?;
        SetWindowLongPtrW(raw, GWL_EXSTYLE, before);
    }
    Ok(())
}
pub fn has_focus(window: &impl HasWindowHandle) -> Result<bool> {
    // SAFETY: Returns a value.
    Ok(unsafe { GetForegroundWindow() } == hwnd(window)?)
}

pub fn picture(window: &impl HasWindowHandle) -> Result<([u32; 2], Vec<u8>)> {
    let size = client(window)?;
    let window = hwnd(window)?;
    let mut bytes = vec![0; size[0] as usize * size[1] as usize * 4];
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size[0] as i32,
            biHeight: -(size[1] as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: Every object is given back. The rows of the bitmap are copied out
    // while it is alive, and it holds as many bytes as `bytes`.
    unsafe {
        for _ in 0..3 {
            DwmFlush()?
        }
        let dc = CreateCompatibleDC(None);
        let mut rows = std::ptr::null_mut();
        let made = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut rows, None, 0);
        let drawn = made.map(|bitmap| {
            let before = SelectObject(dc, bitmap);
            let whole = PRINT_WINDOW_FLAGS(PW_CLIENTONLY.0 | PW_RENDERFULLCONTENT);
            let drawn = PrintWindow(window, dc, whole);
            let _ = GdiFlush();
            std::ptr::copy_nonoverlapping(rows.cast(), bytes.as_mut_ptr(), bytes.len());
            SelectObject(dc, before);
            let _ = DeleteObject(bitmap);
            drawn
        });
        let _ = DeleteDC(dc);
        if !drawn?.as_bool() {
            return Err(Error::other("the window does not print"));
        }
    }
    Ok((size, bytes))
}

/// Removes the Direct3D 12 device that this process has open. Direct3D keeps one
/// for each adapter, so opening it again gives the same one.
pub fn remove_d3d12_device() -> Result<()> {
    // SAFETY: Every interface is alive during its calls.
    unsafe {
        let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
        let adapter: IDXGIAdapter4 =
            factory.EnumAdapterByGpuPreference(0, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE)?;
        let mut device = None::<ID3D12Device>;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device)?;
        let device = device.ok_or_else(|| Error::other("no device"))?;
        device.cast::<ID3D12Device5>()?.RemoveDevice()
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub struct Spent {
    all: u64,
    busy: u64,
    own: u64,
}
impl Spent {
    pub fn now() -> Result<Self> {
        let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
        let [mut from, mut to, mut own_kernel, mut own_user] = [FILETIME::default(); 4];
        // SAFETY: The calls write their arguments.
        unsafe {
            GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user))?;
            let this = GetCurrentProcess();
            GetProcessTimes(this, &mut from, &mut to, &mut own_kernel, &mut own_user)?
        }
        let ticks = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
        let all = ticks(kernel) + ticks(user);
        Ok(Self {
            all,
            busy: all - ticks(idle),
            own: ticks(own_kernel) + ticks(own_user),
        })
    }
    pub fn since(&self, before: &Self) -> [f32; 2] {
        let all = (self.all - before.all).max(1) as f32;
        let own = (self.own - before.own) as f32;
        let busy = (self.busy - before.busy) as f32;
        [own / all, (busy - own).max(0.) / all]
    }
}
