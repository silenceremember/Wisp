//! Window surfaces and transitions.
use super::*;

/// Pixels per logical px: the screen's DPI, shrunk so the whole window fits the work area (small screens, big DPI).
pub(crate) fn initial_scale() -> f32 {
    unsafe {
        let dc = GetDC(null_mut());
        let mut s = GetDeviceCaps(dc, LOGPIXELSX as i32) as f32 / 96.0 * 0.82;
        ReleaseDC(null_mut(), dc);
        let mut wa: RECT = zeroed();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut _ as *mut _, 0) != 0 {
            let frame = GetSystemMetrics(SM_CYCAPTION) + 2 * GetSystemMetrics(SM_CYFIXEDFRAME) + 8;
            s = s.min(
                ((wa.bottom - wa.top - frame) as f32 / WIN_H)
                    .min((wa.right - wa.left - 8) as f32 / WIN_W)
                    .max(0.5),
            );
        }
        s
    }
}

#[path = "emblem.rs"]
pub(super) mod emblem;
pub(crate) struct Surface {
    bits: *mut u8,
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    w: i32,
    h: i32,
}
impl Surface {
    pub(crate) unsafe fn new(parent: HDC, w: i32, h: i32) -> Self {
        let dc = CreateCompatibleDC(parent);
        // A CPU-backed DIB keeps GDI+, the text layer and transitions on the same device.
        let mut bi: BITMAPINFO = zeroed();
        bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        let mut bmp = CreateDIBSection(parent, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bmp.is_null() {
            bmp = CreateCompatibleBitmap(parent, w, h);
        }
        let old = SelectObject(dc, bmp);
        Self {
            bits: bits.cast(),
            dc,
            bmp,
            old,
            w,
            h,
        }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}
thread_local! {
    static BUFFER:std::cell::RefCell<Option<Surface>>=const{std::cell::RefCell::new(None)};
    static CLEAR:std::cell::RefCell<Option<Surface>>=const{std::cell::RefCell::new(None)};
    static PAST:std::cell::RefCell<Option<Surface>>=const{std::cell::RefCell::new(None)};
}
pub(super) fn snapshot() {
    CLEAR.take();
    PAST.with_borrow_mut(|last| *last = BUFFER.take());
}
pub(super) fn release() {
    STATIC.take();
    BUFFER.take();
    PAST.take();
    CLEAR.take();
}
fn eased(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
unsafe fn blend(dst: HDC, src: HDC, w: i32, h: i32, top: i32, dx: i32, alpha: f32) {
    if alpha <= 0. {
        return;
    }
    GdiAlphaBlend(
        dst,
        dx.max(0),
        top,
        w - dx.abs(),
        h - top,
        src,
        (-dx).max(0),
        top,
        w - dx.abs(),
        h - top,
        BLENDFUNCTION {
            BlendOp: 0,
            BlendFlags: 0,
            SourceConstantAlpha: (alpha * 255.).round() as u8,
            AlphaFormat: 0,
        },
    );
}
pub(super) unsafe fn print(dc: HDC) -> bool {
    BUFFER.with_borrow(|slot| {
        slot.as_ref()
            .is_some_and(|buf| BitBlt(dc, 0, 0, buf.w, buf.h, buf.dc, 0, 0, SRCCOPY) != 0)
    })
}
thread_local! {static STATIC:std::cell::RefCell<Option<Surface>>=const{std::cell::RefCell::new(None)};}
unsafe fn controls(dc: HDC, s: f32) {
    let mut g = null_mut();
    GdipCreateFromHDC(dc, &mut g);
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let ui = Ui { dc, g, s };
    ui.brand_mark();
    motion::header(&ui, HOVER.get());
    preview::board(&ui, HOVER.get());
    GdipDeleteGraphics(g);
}
pub(crate) unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut rc: RECT = zeroed();
    GetClientRect(hwnd, &mut rc);
    let (cw, ch) = (rc.right, rc.bottom);
    if cw <= 0 || ch <= 0 {
        EndPaint(hwnd, &ps);
        return;
    }
    let mem = BUFFER.with_borrow_mut(|slot| {
        if slot.as_ref().is_none_or(|l| l.w != cw || l.h != ch) {
            *slot = Some(Surface::new(hdc, cw, ch));
        }
        slot.as_ref().unwrap().dc
    });
    let s = scale();
    motion::frame();
    let ui = Ui {
        dc: mem,
        g: null_mut(),
        s,
    };
    if motion::changing() {
        STATIC.take();
        glass::backdrop(&ui);
        controls(mem, s);
    } else {
        STATIC.with_borrow_mut(|slot| {
            let layer = slot.get_or_insert_with(|| {
                let layer = Surface::new(hdc, cw, ch);
                glass::backdrop(&Ui {
                    dc: layer.dc,
                    g: null_mut(),
                    s,
                });
                controls(layer.dc, s);
                layer
            });
            BitBlt(mem, 0, 0, cw, ch, layer.dc, 0, 0, SRCCOPY);
        });
    }
    preview::animated(&ui);
    if let Some((right, p)) = motion::fade() {
        PAST.with_borrow(|slot| {
            if let Some(old) = slot.as_ref().filter(|l| l.w == cw && l.h == ch) {
                let top = ui.px(74.);
                if right == 0 {
                    // A background change must leave the cursor grid in place.
                    blend(mem, old.dc, cw, ch, top, 0, 1. - p);
                } else {
                    // Fade through the bare glass rather than superimposing two sets of type.
                    CLEAR.with_borrow_mut(|slot| {
                        let base = slot.get_or_insert_with(|| {
                            let surface = Surface::new(hdc, cw, ch);
                            let layer = Ui {
                                dc: surface.dc,
                                g: null_mut(),
                                s,
                            };
                            glass::backdrop(&layer);
                            surface
                        });
                        let incoming = eased((p - 0.22) / 0.78);
                        let outgoing = eased(p / 0.42);
                        let step = right * ui.px(15. * (1. - incoming));
                        if step != 0 {
                            BitBlt(
                                mem,
                                step.max(0),
                                top,
                                cw - step.abs(),
                                ch - top,
                                mem,
                                (-step).max(0),
                                top,
                                SRCCOPY,
                            );
                        }
                        blend(mem, base.dc, cw, ch, top, 0, 1. - incoming);
                        blend(
                            mem,
                            old.dc,
                            cw,
                            ch,
                            top,
                            -right * ui.px(12. * outgoing),
                            1. - outgoing,
                        );
                    });
                }
            }
        });
    } else {
        PAST.with_borrow_mut(|p| *p = None);
        CLEAR.take();
    }
    BitBlt(hdc, 0, 0, cw, ch, mem, 0, 0, SRCCOPY);
    EndPaint(hwnd, &ps);
}
