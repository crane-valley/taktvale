use windows::Win32::{Foundation::RECT, UI::WindowsAndMessaging::USER_DEFAULT_SCREEN_DPI};

pub fn scale(size: [u32; 2], dpi: u32) -> [u32; 2] {
    size.map(|v| v.saturating_mul(dpi) / USER_DEFAULT_SCREEN_DPI)
}

pub fn shrink(size: [u32; 2], frame: [i32; 2], work: RECT) -> [u32; 2] {
    let [w, h] = size.map(u64::from);
    let across = (work.right - work.left - frame[0]).max(1) as u64;
    let down = (work.bottom - work.top - frame[1]).max(1) as u64;
    if w <= across && h <= down {
        return size;
    }
    let fitted = if w * down > h * across {
        [across, h * across / w]
    } else {
        [w * down / h, down]
    };
    fitted.map(|v| v.max(1) as u32)
}

pub fn inside(at: [i32; 2], outer: [i32; 2], work: RECT) -> [i32; 2] {
    [
        at[0].min(work.right - outer[0]).max(work.left),
        at[1].min(work.bottom - outer[1]).max(work.top),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD: [u32; 2] = [1280, 720];
    const FRAME: [i32; 2] = [16, 39];

    fn work(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn a_window_that_fits_keeps_its_size_and_place() {
        for work in [work(0, 0, 1920, 1032), work(-1920, -200, 0, 832)] {
            assert_eq!(shrink(HD, FRAME, work), HD);
            let at = [work.left + 208, work.top + 208];
            assert_eq!(inside(at, [1296, 759], work), at)
        }
    }

    #[test]
    fn a_window_beyond_the_screen_moves_inside_and_keeps_its_aspect() {
        for (work, size) in [
            (work(0, 0, 1920, 1032), HD),
            (work(0, 0, 1366, 728), [1224, 689]),
            (work(0, 0, 1280, 760), [1264, 711]),
            (work(-1024, 40, 0, 768), [1008, 567]),
        ] {
            assert_eq!(shrink(HD, FRAME, work), size);
            let outer = [size[0] as i32 + FRAME[0], size[1] as i32 + FRAME[1]];
            for at in [[-3000, -3000], [3000, 3000]] {
                let [x, y] = inside(at, outer, work);
                assert!(x >= work.left && x + outer[0] <= work.right, "{work:?}");
                assert!(y >= work.top && y + outer[1] <= work.bottom, "{work:?}")
            }
        }
    }

    #[test]
    fn a_window_is_as_large_to_the_eye_on_a_finer_screen() {
        let finer = work(0, 0, 3840, 2064);
        assert_eq!(shrink(scale(HD, 192), [26, 71], finer), [2560, 1440]);
        assert_eq!(shrink(scale(HD, 288), [36, 104], finer), [3484, 1960])
    }
}
