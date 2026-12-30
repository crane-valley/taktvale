//! Measure and rasterize text with the same font, DC settings and side padding.
use super::Language;
use windows::{
    Win32::{
        Foundation::{COLORREF, SIZE},
        Graphics::Gdi::*,
    },
    core::{PCWSTR, w},
};

#[derive(Clone, Debug)]
pub struct Mask {
    pub width: u16,
    pub height: u16,
    pub runs: Vec<Run>,
}

impl Mask {
    /// Pixel (x, y, width) and normalized coverage for each horizontal run.
    /// Pass the iterator directly to `taktvale_view::overlay::mask`.
    pub fn spans(&self) -> impl ExactSizeIterator<Item = (u16, u16, u16, f32)> + '_ {
        self.runs
            .iter()
            .map(|r| (r.x, r.y, r.width, f32::from(r.coverage) / 8.))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Run {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub coverage: u8,
}

fn face(language: Language) -> PCWSTR {
    match language {
        Language::Japanese => w!("Yu Gothic UI"),
        Language::Simplified => w!("Microsoft YaHei UI"),
        Language::Traditional => w!("Microsoft JhengHei UI"),
        Language::Korean => w!("Malgun Gothic"),
        _ => w!("Segoe UI"),
    }
}

struct Surface {
    dc: HDC,
    font: HFONT,
    bitmap: HBITMAP,
}
impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: All objects are owned here. Releasing the private DC
        // deselects both objects, including on an early return.
        unsafe {
            let _ = DeleteDC(self.dc);
            if !self.font.is_invalid() {
                let _ = DeleteObject(self.font);
            }
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap);
            }
        }
    }
}

/// A private measurement DC for one font. Reuse it for all width probes in
/// a paragraph. This allocates no bitmaps and uses the same padding as label.
pub struct Metrics(Surface);

impl Metrics {
    pub fn new(language: Language, height: u16) -> Option<Self> {
        if !(10..=96).contains(&height) {
            return None;
        }
        // SAFETY: The private DC and selected font are owned by Surface.
        // The face name is a static wide string.
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let mut surface = Surface {
                dc,
                font: HFONT::default(),
                bitmap: HBITMAP::default(),
            };
            surface.font = CreateFontW(
                -i32::from(height),
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET.0.into(),
                OUT_TT_PRECIS.0.into(),
                CLIP_DEFAULT_PRECIS.0.into(),
                ANTIALIASED_QUALITY.0.into(),
                DEFAULT_PITCH.0.into(),
                face(language),
            );
            if surface.font.is_invalid() || SelectObject(dc, surface.font).is_invalid() {
                return None;
            }
            Some(Self(surface))
        }
    }

    /// Padded width and line height in pixels. Probes can be wider than
    /// the raster limit so the caller can keep searching for a shorter line.
    pub fn measure(&self, text: &str) -> Option<[u32; 2]> {
        let units = encode(text, 65_536)?;
        let size = self.extent(&units)?;
        Some([size.cx as u32 + 4, size.cy as u32])
    }

    fn extent(&self, units: &[u16]) -> Option<SIZE> {
        let dc = self.0.dc;
        let mut glyphs = vec![0; units.len()];
        let mut size = SIZE::default();
        // SAFETY: The input and matching output slices outlive the calls.
        // encode bounds the count, and the DC still holds the selected font.
        unsafe {
            if GetGlyphIndicesW(
                dc,
                PCWSTR(units.as_ptr()),
                units.len() as i32,
                glyphs.as_mut_ptr(),
                GGI_MARK_NONEXISTING_GLYPHS,
            ) != units.len() as u32
                || glyphs.contains(&u16::MAX)
            {
                return None;
            }
            if !GetTextExtentPoint32W(dc, units, &mut size).as_bool()
                || size.cx < 1
                || !(1..=192).contains(&size.cy)
            {
                return None;
            }
        }
        Some(size)
    }
}

fn encode(text: &str, max: usize) -> Option<Vec<u16>> {
    if text.is_empty()
        || text.len() > max
        || text.chars().any(|c| c.is_control() || c.len_utf16() != 1)
    {
        return None;
    }
    Some(text.encode_utf16().collect())
}

/// Rasterize a bounded, left-to-right BMP string at a height of 10 to 96 pixels.
/// An empty string, unsupported input, unavailable glyphs or a GDI failure
/// returns `None`. Spaces can produce a valid mask with no ink.
pub fn label(language: Language, text: &str, height: u16) -> Option<Mask> {
    let units = encode(text, 1024)?;
    let metrics = Metrics::new(language, height)?;
    let size = metrics.extent(&units)?;
    if size.cx > 4092 {
        return None;
    }
    let mut surface = metrics.0;
    let dc = surface.dc;
    // SAFETY: The DC, font and bitmap stay alive through rasterization.
    // The text and dimensions meet the bounds above.
    unsafe {
        let width = size.cx + 4;
        let height = size.cy;
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut address = std::ptr::null_mut();
        surface.bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut address, None, 0).ok()?;
        if address.is_null() {
            return None;
        }
        let previous = SelectObject(dc, surface.bitmap);
        if previous.is_invalid()
            || !PatBlt(dc, 0, 0, width, height, BLACKNESS).as_bool()
            || SetBkColor(dc, COLORREF(0)).0 == u32::MAX
            || SetTextColor(dc, COLORREF(0xffffff)).0 == u32::MAX
            || !TextOutW(dc, 2, 0, &units).as_bool()
            || !GdiFlush().as_bool()
            || SelectObject(dc, previous).is_invalid()
        {
            return None;
        }

        // GetDIBits requires a deselected bitmap. One aligned word per pixel
        // covers each top-down 32-bit row, including the cleared overhang.
        let mut pixels = vec![0u32; (width * height) as usize];
        if GetDIBits(
            dc,
            surface.bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        ) != height
        {
            return None;
        }
        let mut runs: Vec<Run> = Vec::new();
        for (y, line) in pixels.chunks_exact(width as usize).enumerate() {
            for (x, pixel) in line.iter().enumerate() {
                let green = (pixel >> 8) & 0xff;
                let coverage = ((green + 16) / 32).min(8) as u8;
                if coverage == 0 {
                    continue;
                }
                if let Some(last) = runs.last_mut()
                    && last.y as usize == y
                    && (last.x + last.width) as usize == x
                    && last.coverage == coverage
                {
                    last.width += 1;
                } else {
                    runs.push(Run {
                        x: x as u16,
                        y: y as u16,
                        width: 1,
                        coverage,
                    });
                }
            }
        }
        Some(Mask {
            width: width as u16,
            height: height as u16,
            runs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_measurements_match_bounded_raster_masks() {
        for height in [10, 23, 64, 96] {
            let font = Metrics::new(Language::English, height).unwrap();
            for s in [
                "Table",
                "MOVING",
                "Road 123",
                "Café",
                "e\u{301}",
                "Привет",
                "   ",
            ] {
                let mask = label(Language::English, s, height).unwrap();
                assert_eq!(
                    font.measure(s),
                    Some([mask.width.into(), mask.height.into()])
                );
            }
            let long = "W".repeat(2000);
            assert!(font.measure(&long).unwrap()[0] > 4096);
            assert!(label(Language::English, &long, height).is_none());
            for bad in ["", "abc\n", "😀", &"W".repeat(65_537)] {
                assert!(font.measure(bad).is_none());
            }
        }
        assert!(Metrics::new(Language::English, 97).is_none());
    }

    #[test]
    fn spaces_and_side_padding_stay_clear_after_drawing_ink() {
        for height in [10, 23, 96] {
            let ink = label(Language::English, "H", height).unwrap();
            assert!(!ink.runs.is_empty());
            assert!(
                ink.runs
                    .iter()
                    .all(|r| r.x > 0 && r.x + r.width < ink.width)
            );
            let blank = label(Language::English, "    ", height).unwrap();
            assert!(blank.runs.is_empty());
        }
    }

    #[test]
    fn labels_have_bounded_runs_and_reject_invalid_lines() {
        let l = Language::English;
        let m = label(l, "Settings", 23).unwrap();
        assert!(!m.runs.is_empty() && m.width > 23 && m.height >= 23);
        assert_eq!(m.spans().len(), m.runs.len());
        for (span, run) in m.spans().zip(&m.runs) {
            let (x, y, width, opacity) = span;
            assert_eq!((x, y, width), (run.x, run.y, run.width));
            assert_eq!(opacity * 8., f32::from(run.coverage));
        }
        for r in m.runs {
            assert!(r.x + r.width <= m.width && r.y < m.height && (1..=8).contains(&r.coverage));
        }
        for t in ["", "\n", "\0", "\u{1f642}", &"X".repeat(1025)] {
            assert!(label(l, t, 20).is_none());
        }
        assert!(label(l, "large", u16::MAX).is_none());
    }
}
