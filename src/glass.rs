//! A stationary gradient rendered at the exact client resolution.
use super::*;
use std::cell::RefCell;
struct Backdrop {
    key: [u32; 5],
    image: paint::Surface,
}
thread_local! {static CACHE:RefCell<Option<Backdrop>>=const{RefCell::new(None)};}

// Blend in floating point. Dither just the last fraction of a colour level
// so nearby dark shades do not turn into visible steps.
unsafe fn prepare(ui: &Ui, key: [u32; 5], w: i32, h: i32) -> Backdrop {
    let image = paint::Surface::new(ui.dc, w, h);
    let mut pixels = Vec::with_capacity(w as usize * h as usize);
    let mut seed = 2231u32;
    let channels = |c: u32| [c & 255, c >> 8 & 255, c >> 16 & 255].map(|n| n as f32);
    let [tint, fill, line, spin, track] = key.map(channels);
    let left = channels(rgb(30, 34, 50));
    let right = channels(rgb(44, 34, 47));
    for y in 0..h {
        let v = y as f32 / h as f32;
        for x in 0..w {
            let u = x as f32 / w as f32;
            let t = u * u * (3. - 2. * u);
            let bloom = |cx: f32, cy: f32| {
                let k = (1. - (u - cx).powi(2) * 2.1 - (v - cy).powi(2) * 1.55).max(0.);
                k * k
            };
            let a = bloom(0.04, 0.02) * 0.092;
            let b = bloom(0.97, 0.11) * 0.082;
            let c = bloom(0.54, 0.94) * 0.055;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = (seed >> 16) as f32 / 65536.;
            let shade = |i: usize| {
                let base = (left[i] + (right[i] - left[i]) * t) * (1. - 0.22 * v);
                (base * (1. - a - b - c)
                    + a * tint[i]
                    + b * (0.65 * line[i] + 0.35 * spin[i])
                    + c * (fill[i] + track[i]) * 0.5
                    + noise) as u8
            };
            pixels.push(argb(rgb(shade(0), shade(1), shade(2)), 255));
        }
    }
    let mut bi: BITMAPINFO = zeroed();
    bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    SetDIBitsToDevice(
        image.dc,
        0,
        0,
        w as u32,
        h as u32,
        0,
        0,
        0,
        h as u32,
        pixels.as_ptr().cast(),
        &bi,
        DIB_RGB_COLORS,
    );
    Backdrop { key, image }
}
pub unsafe fn backdrop(ui: &Ui) {
    let [fill, outline, spin, track] = cursor::options().colors;
    let key = [cursor::accent(), fill, outline, spin, track];
    let (w, h) = (ui.px(width()), ui.px(height()));
    CACHE.with_borrow_mut(|cache| {
        if cache.as_ref().is_none_or(|v| v.key != key) {
            *cache = Some(prepare(ui, key, w, h));
        }
        BitBlt(
            ui.dc,
            0,
            0,
            w,
            h,
            cache.as_ref().unwrap().image.dc,
            0,
            0,
            SRCCOPY,
        );
    });
}
impl Ui {
    pub unsafe fn gel(&self, b: Box4, r: f32, c: u32, hover: f32) {
        self.shape(b, r, argb(lerp(c, TEXT, hover * 0.12), 255));
    }
}
