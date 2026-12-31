//! Window transitions use elapsed time.
use super::*;
use std::time::Instant;
pub const MIN: usize = 21;
pub const CLOSE: usize = 22;
pub const SWATCH: usize = 23;
pub const REVERSE: usize = 27;
pub const TRANSPARENT: usize = 49;
pub const ALPHA_SLIDE: usize = 32;
pub const EFFECT: usize = ALPHA_SLIDE + 1;
const SLIDE_COUNT: usize = EFFECT;
thread_local! {
    static TICK:Cell<Option<Instant>>=const{Cell::new(None)};
    static SLIDES:Cell<[Option<(f32, bool, Instant)>;SLIDE_COUNT]>=const{Cell::new([None;SLIDE_COUNT])};
    static TAB:Cell<Option<(Box4,Box4,Instant)>>=const{Cell::new(None)};
    static SIDES:Cell<Option<(i32,Instant)>>=const{Cell::new(None)};
    static FROM:Cell<Option<usize>>=const{Cell::new(None)};
    static ENTER:Cell<Option<Instant>>=const{Cell::new(None)};
    static HOLD:Cell<Option<usize>>=const{Cell::new(None)};
    static ANIMATE:Cell<bool>=const{Cell::new(true)};
    static CLOCK:Cell<Option<Instant>>=const{Cell::new(None)};
}
pub unsafe fn start(h: HWND) {
    let mut on = 1i32;
    SystemParametersInfoW(
        SPI_GETCLIENTAREAANIMATION,
        0,
        (&mut on as *mut i32).cast(),
        0,
    );
    ANIMATE.set(on != 0);
    kick(h);
}
pub unsafe fn kick(_h: HWND) {
    TICK.set(Some(Instant::now()));
}
pub fn changing() -> bool {
    if TICK
        .get()
        .is_some_and(|t| enabled() && t.elapsed().as_millis() <= 390)
    {
        true
    } else {
        TICK.take().is_some()
    }
}
pub unsafe fn enter(h: HWND) {
    FROM.set(HOLD.replace(HOVER.get()));
    ENTER.set(Some(Instant::now()));
    kick(h);
}
fn slide(i: usize, old: bool) {
    frame();
    let mut slides = SLIDES.get();
    slides[i] = Some((switch_pos(i, old), !old, Instant::now()));
    SLIDES.set(slides);
}
pub fn transparency(old: bool) {
    if enabled() && old != cursor::options().transparent {
        slide(ALPHA_SLIDE, old);
    }
}
pub fn enabled() -> bool {
    ANIMATE.get()
}
pub fn frame() {
    CLOCK.set(Some(Instant::now()));
}
fn age(t: Instant) -> f32 {
    CLOCK
        .get()
        .unwrap_or_else(Instant::now)
        .saturating_duration_since(t)
        .as_secs_f32()
}
fn ease(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}
// A critically damped response with an exact end. Retarget at the
// currently drawn position on quick consecutive clicks.
fn settle(t: f32) -> f32 {
    let q = t.clamp(0., 1.) * 7.4;
    (1. - (1. + q) * (-q).exp()) / (1. - 8.4 * (-7.4f32).exp())
}
fn smooth(t: f32) -> f32 {
    let p = t.clamp(0., 1.);
    p * p * (3. - 2. * p)
}
pub fn switch_pos(i: usize, on: bool) -> f32 {
    let end = if on { 1. } else { 0. };
    if !enabled() || i >= SLIDE_COUNT {
        return end;
    }
    match SLIDES.get()[i] {
        Some((a, target, t)) if target == on => a + (end - a) * settle(age(t) / 0.29),
        _ => end,
    }
}
pub fn warmth(id: usize) -> f32 {
    let p = ENTER
        .get()
        .filter(|_| enabled())
        .map(|t| ease(age(t) / 0.185))
        .unwrap_or(1.);
    if HOVER.get() == Some(id) {
        p
    } else if FROM.get() == Some(id) {
        1. - p
    } else {
        0.
    }
}
pub fn indicator(b: Box4) -> Box4 {
    let Some((a, d, t)) = TAB.get() else { return b };
    if b != d || !enabled() {
        return b;
    }
    let q = age(t) / 0.375;
    let f = |early: bool| {
        if early {
            settle(q / 0.87)
        } else {
            settle((q - 0.065) / 0.935)
        }
    };
    let right = d[0] > a[0];
    [
        a[0] + (b[0] - a[0]) * f(!right),
        b[1],
        a[2] + (b[2] - a[2]) * f(right),
        b[3],
    ]
}
pub fn route(from: usize, to: usize) {
    if !enabled() || from == to {
        return;
    }
    frame();
    let b = |id| {
        preview::tabs_at()
            .iter()
            .find(|v| v.0 == id)
            .map(|v| v.1)
            .unwrap_or(preview::TABS[0].1)
    };
    let a = indicator(b(from));
    let t = Instant::now();
    TAB.set(Some((a, b(to), t)));
    SIDES.set(Some((if b(to)[0] > a[0] { 1 } else { -1 }, t)));
    paint::snapshot();
}
pub fn background() {
    if enabled() {
        SIDES.set(Some((0, Instant::now())));
        paint::snapshot();
    }
}
pub fn fade() -> Option<(i32, f32)> {
    let (right, t) = SIDES.get()?;
    let p = if right == 0 {
        smooth(age(t) / 0.23)
    } else {
        (age(t) / 0.305).min(1.)
    };
    if p >= 1. || !enabled() {
        SIDES.set(None);
        None
    } else {
        Some((right, p))
    }
}
pub fn swatch(i: usize) -> Box4 {
    let y = [150., 198., 280., 328.][i];
    [191., y, 315., y + 39.]
}
pub const ALPHA_BOX: Box4 = [45., 371., 319., 411.];
pub const DIR: Box4 = [191., 416., 315., 455.];
pub fn colour_row(i: usize) -> (Box4, Box4, Box4) {
    let y = 98. + 116. * i as f32;
    (
        [372., y, 946., y + 105.],
        [615., y + 31.5, 728., y + 73.5],
        [737., y + 31.5, 931., y + 73.5],
    )
}
pub unsafe fn header(u: &Ui, hover: Option<usize>) {
    let white = rgb(245, 243, 255);
    preview::tabs(u, hover);
    for (id, x) in [(MIN, width() - 112.), (CLOSE, width() - 63.)] {
        let hot = hover == Some(id);
        u.shape(
            [x, 22., x + 40., 62.],
            20.,
            argb(
                if hot && id == CLOSE {
                    rgb(236, 119, 161)
                } else {
                    white
                },
                (53. * warmth(id)) as u8,
            ),
        );
        if id == MIN {
            u.shape([x + 14., 41.4, x + 26., 42.6], 1., argb(white, 240));
        } else {
            for k in [-1., 1.] {
                u.polyline(
                    &[(x + 14., 42. - 6. * k), (x + 26., 42. + 6. * k)],
                    1.25,
                    argb(white, 230),
                );
            }
        }
    }
}
pub const THEME: usize = 28;
pub const DONE: usize = 29;
pub const SYSTEM: usize = 30;
pub const TINT: usize = 31;
pub const LINK: usize = TINT + preview::CHANNELS.len();
pub fn contrast(c: u32) -> u32 {
    if (c & 255) * 299 + ((c >> 8) & 255) * 587 + ((c >> 16) & 255) * 114 > 138000 {
        rgb(20, 20, 30)
    } else {
        rgb(255, 255, 255)
    }
}
