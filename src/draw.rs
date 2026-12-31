//! Colours, the painter and the small controls.
use super::*;

// ---------- drawing ----------
//
// GDI+ draws the controls and GDI draws the labels into the same DIB.

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// COLORREF (0x00BBGGRR) + alpha -> GDI+ ARGB.
pub(crate) const fn argb(c: u32, a: u8) -> u32 {
    (a as u32) << 24 | (c & 255) << 16 | (c >> 8 & 255) << 8 | (c >> 16 & 255)
}

pub(crate) fn lerp(a: u32, b: u32, t: f32) -> u32 {
    let m = |sh: u32| (((a >> sh & 255) as f32) * (1.0 - t) + ((b >> sh & 255) as f32) * t) as u32;
    m(0) | m(8) << 8 | m(16) << 16
}

pub(crate) type Box4 = [f32; 4]; // left, top, right, bottom in logical px

pub(crate) struct Ui {
    pub(crate) dc: HDC,
    pub(crate) g: *mut GpGraphics,
    pub(crate) s: f32,
}
impl Ui {
    /// The mark follows the accent while its silhouette remains fixed.
    /// Draw the original wordmark as a winding path so counters remain open at any DPI.
    pub(crate) unsafe fn brand_mark(&self) {
        use windows_sys::Win32::{
            Graphics::GdiPlus::{FillModeWinding, GdipCreatePath2},
            System::LibraryLoader::GetModuleHandleW,
        };
        let size = self.px(34.);
        if !paint::emblem::draw(self.dc, self.px(25.), self.px(42.) - size / 2, size) {
            let icon = LoadImageW(
                GetModuleHandleW(null()),
                1usize as _,
                IMAGE_ICON,
                size,
                size,
                LR_SHARED,
            );
            if !icon.is_null() {
                DrawIconEx(
                    self.dc,
                    self.px(25.),
                    self.px(42.) - size / 2,
                    icon as _,
                    size,
                    size,
                    0,
                    null_mut(),
                    DI_NORMAL,
                );
            }
        }
        let source = include!("wordmark.in");
        let positions = source.map(|(x, y, _): (f32, f32, u8)| PointF {
            X: (71. + x * 1.34) * self.s,
            Y: (30. + y * 1.34) * self.s,
        });
        let kinds = source.map(|(_, _, k)| k);
        let mut path = null_mut::<GpPath>();
        if GdipCreatePath2(
            positions.as_ptr(),
            kinds.as_ptr(),
            kinds.len() as i32,
            FillModeWinding,
            &mut path,
        ) == 0
        {
            let mut brush = null_mut::<GpSolidFill>();
            if GdipCreateSolidFill(argb(TEXT, 255), &mut brush) == 0 {
                GdipFillPath(self.g, brush as *mut GpBrush, path);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
            GdipDeletePath(path);
        }
    }
    pub(crate) fn px(&self, v: f32) -> i32 {
        (v * self.s).round() as i32
    }
    pub(crate) unsafe fn shape(&self, b: Box4, rad: f32, color: u32) {
        let (s, mut path) = (self.s, null_mut::<GpPath>());
        let (x, y, w, h) = (b[0] * s, b[1] * s, (b[2] - b[0]) * s, (b[3] - b[1]) * s);
        let d = (rad * 2.0 * s).min(h).min(w).max(0.01);
        GdipCreatePath(FillModeAlternate, &mut path);
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        let mut br = null_mut::<GpSolidFill>();
        GdipCreateSolidFill(color, &mut br);
        GdipFillPath(self.g, br as *mut GpBrush, path);
        GdipDeleteBrush(br as *mut GpBrush);
        GdipDeletePath(path);
    }
    pub(crate) unsafe fn polyline(&self, pts: &[(f32, f32)], width: f32, color: u32) {
        let p = self.points(pts);
        let mut pen = null_mut::<GpPen>();
        GdipCreatePen1(color, width * self.s, UnitPixel, &mut pen);
        GdipDrawLines(self.g, pen, p.as_ptr(), p.len() as i32);
        GdipDeletePen(pen);
    }
    pub(crate) fn points(&self, pts: &[(f32, f32)]) -> Vec<PointF> {
        pts.iter()
            .map(|&(x, y)| PointF {
                X: x * self.s,
                Y: y * self.s,
            })
            .collect()
    }
    pub(crate) unsafe fn font(&self, size: f32, weight: i32, face: &str) -> HFONT {
        let face = if weight >= 600 {
            "Segoe UI Semibold"
        } else {
            face
        };
        CreateFontW(
            -self.px(size),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide(face).as_ptr(),
        )
    }
    pub(crate) unsafe fn text_in(
        &self,
        s: &str,
        b: Box4,
        size: f32,
        weight: i32,
        color: u32,
        flags: u32,
        face: &str,
    ) {
        if !s.is_empty() {
            self.fallback(s, b, size * 1.09, weight, color, flags, face);
        }
    }
    pub(crate) unsafe fn fallback(
        &self,
        s: &str,
        b: Box4,
        size: f32,
        weight: i32,
        color: u32,
        flags: u32,
        face: &str,
    ) {
        let f = self.font(size, weight, face);
        let of = SelectObject(self.dc, f);
        SetTextColor(self.dc, color);
        SetBkMode(self.dc, TRANSPARENT as i32);
        let mut r = RECT {
            left: self.px(b[0]),
            top: self.px(b[1]),
            right: self.px(b[2]),
            bottom: self.px(b[3]),
        };
        DrawTextW(self.dc, wide(s).as_ptr(), -1, &mut r, flags | DT_NOPREFIX);
        SelectObject(self.dc, of);
        DeleteObject(f);
    }
    pub(crate) unsafe fn text(
        &self,
        s: &str,
        b: Box4,
        size: f32,
        weight: i32,
        color: u32,
        flags: u32,
    ) {
        self.text_in(s, b, size, weight, color, flags, "Segoe UI");
    }
}

/// A button: `kind` 0 = primary (accent), 1 = secondary (outlined), 2 = danger (red), 3 = disabled.
pub(crate) unsafe fn button(ui: &Ui, b: Box4, label: &str, kind: u8, hot: bool) {
    let (fill, line, fg, wt) = match kind {
        0 => (
            cursor::accent(),
            cursor::accent(),
            motion::contrast(cursor::accent()),
            600,
        ),
        1 => (rgb(34, 36, 44), rgb(55, 57, 67), TEXT, 600),
        2 => (BAD, BAD, rgb(255, 255, 255), 700),
        _ => (rgb(52, 52, 52), rgb(52, 52, 52), lerp(DIM, BG, 0.3), 600),
    };
    let focus = if hot && kind != 3 {
        HOVER.get().map(motion::warmth).unwrap_or(0.)
    } else {
        0.
    };
    if kind == 1 || kind == 3 {
        ui.shape(
            b,
            19.,
            argb(
                TEXT,
                if kind == 3 {
                    14
                } else {
                    25 + (focus * 21.) as u8
                },
            ),
        );
    } else {
        ui.gel(b, 19., lerp(fill, line, 0.15), focus);
    }
    ui.text(
        label,
        b,
        13.,
        wt,
        fg,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
}

/// Draw 42 by 24 switches, including the moving contrast thumb.
pub(crate) unsafe fn switch(ui: &Ui, b: Box4, on: bool, dim: bool, i: usize) {
    let q = motion::switch_pos(i, on);
    let accent = cursor::accent();
    let alpha = if dim { 100 } else { 255 };
    ui.shape(b, 12., argb(TEXT, 31));
    ui.shape(b, 12., argb(accent, (q * alpha as f32) as u8));
    let x = b[0] + 3.5 + 18. * q;
    ui.shape(
        [x, b[1] + 3.5, x + 17., b[3] - 3.5],
        8.5,
        argb(lerp(TEXT, motion::contrast(accent), q), alpha),
    );
}
