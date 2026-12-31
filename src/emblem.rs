//! Cache the transparent artwork by accent and physical size. GDI composites
//! it with the current glass when the window is painted.
use super::*;
use crate::pearl;

thread_local! {
    static MARK:std::cell::RefCell<Option<(u32,Surface)>>=const{std::cell::RefCell::new(None)};
}

pub(crate) fn release() {
    MARK.take();
}

pub(crate) unsafe fn draw(dc: HDC, x: i32, y: i32, n: i32) -> bool {
    if !(1..=512).contains(&n) {
        return false;
    }
    let accent = cursor::accent();
    MARK.with_borrow_mut(|slot| {
        if slot
            .as_ref()
            .is_none_or(|(color, layer)| *color != accent || layer.w != n)
        {
            let layer = Surface::new(dc, n, n);
            if layer.bits.is_null() || layer.dc.is_null() {
                return false;
            }
            let pixels = pearl::shade(n as usize, accent);
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), layer.bits, pixels.len());
            *slot = Some((accent, layer));
        }
        let layer = &slot.as_ref().unwrap().1;
        GdiAlphaBlend(
            dc,
            x,
            y,
            n,
            n,
            layer.dc,
            0,
            0,
            n,
            n,
            BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            },
        ) != 0
    })
}
