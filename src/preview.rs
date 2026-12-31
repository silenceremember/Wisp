//! Render the actual output of the Wisp encoder, with Windows handling masks and alpha.
use super::*;
use std::cell::RefCell;
use std::time::Instant;

pub const WISP: usize = 48;
pub const LIGHT: usize = 45;
pub const DARK: usize = 46;
pub const POINTERS: [usize; 4] = [3, 4, 5, 8];
pub const CHANNELS: [usize; 4] = POINTERS;
const _: () = assert!(
    motion::SWATCH + POINTERS.len() == motion::REVERSE
        && motion::LINK + CHANNELS.len() <= LIGHT
        && motion::TRANSPARENT < 50
);
pub const PRESET: usize = 80;
pub const CUSTOM: usize = 90;
pub const APPLY: usize = 91;
// COLORREF. Keep in the same order as the native Settings swatches.
pub const COLOURS: [u32; 10] = [
    0xf7a6cb, 0xfab489, 0xecc774, 0xd5e294, 0xa1e3a6, 0xafe2f9, 0x87b3fa, 0xa88bf3, 0xe7c2f5,
    0xfebeb4,
];
const FOLLOW_BOX: Box4 = [49., 151., 315., 203.];
const CUSTOM_BOX: Box4 = [49., 359., 315., 400.];
const APPLY_BOX: Box4 = [49., 409., 315., 450.];
fn swatch(i: usize) -> Box4 {
    let x = 49. + 55. * (i % 5) as f32;
    let y = 244. + 54. * (i / 5) as f32;
    [x, y, x + 46., y + 45.]
}
pub const TAB_BAR: Box4 = [367., 18., 613., 66.];
pub const TABS: [(usize, Box4); 2] = [
    (WISP, [371., 22., 490., 62.]),
    (motion::THEME, [491., 22., 609., 62.]),
];
pub fn tabs_at() -> [(usize, Box4); 2] {
    TABS.map(|(id, b)| (id, center(b)))
}
fn center([a, b, c, d]: Box4) -> Box4 {
    let x = (width() - WIN_W) / 2.;
    [a + x, b, c + x, d]
}
fn bottom([a, b, c, d]: Box4) -> Box4 {
    let (x, y) = (width() - WIN_W, height() - WIN_H);
    [a + x, b + y, c + x, d + y]
}
pub fn current_tab() -> usize {
    if ACTIVE.get() { WISP } else { motion::THEME }
}
thread_local! {
    pub static NOTICE:RefCell<Option<String>>=const{RefCell::new(None)};
    pub static ACTIVE:Cell<bool>=const{Cell::new(true)};
    static PALE:Cell<bool>=const{Cell::new(false)};
    static CACHE: RefCell<Option<Set>>=const{RefCell::new(None)};
    static START:Instant=Instant::now();
    static FAILED:Cell<bool>=const{Cell::new(false)};
}
struct Set {
    theme: cursor::Theme,
    roles: Vec<Vec<HCURSOR>>,
    rate: u32,
    centers: Vec<(f32, f32)>,
}
// Use the union of ink across the animation, so the spinner cannot wobble.
// The 32px CUR canvas and click hotspot are never modified.
fn optical_offset(data: &[u8]) -> (f32, f32) {
    let mut bounds = (32, 32, -1, -1);
    let mut add = |frame: &[u8]| {
        if frame.len() < 326 || frame[6] != 32 || frame[7] != 32 {
            return;
        }
        let mask = &frame[frame.len() - 128..];
        for y in 0..32 {
            for x in 0..32 {
                let i = (31 - y) * 4 + x / 8;
                let bit = 128 >> (x % 8);
                let ink = match frame[36] {
                    32 if frame.len() == 4286 => frame[62 + ((31 - y) * 32 + x) * 4 + 3] > 23,
                    1 => mask[i] & bit == 0 || frame[70 + i] & bit != 0,
                    _ => mask[i] & bit == 0,
                };
                if ink {
                    bounds.0 = bounds.0.min(x as i32);
                    bounds.1 = bounds.1.min(y as i32);
                    bounds.2 = bounds.2.max(x as i32);
                    bounds.3 = bounds.3.max(y as i32);
                }
            }
        }
    };
    if data.starts_with(b"RIFF") {
        for part in data[68..].chunks_exact(4294) {
            add(&part[8..]);
        }
    } else {
        add(data);
    }
    if bounds.2 < 0 {
        return (0., 0.);
    }
    (
        (31 - bounds.0 - bounds.2) as f32 * 0.5,
        (31 - bounds.1 - bounds.3) as f32 * 0.5,
    )
}
impl Drop for Set {
    fn drop(&mut self) {
        for &h in self.roles.iter().flatten() {
            if !h.is_null() {
                unsafe {
                    DestroyCursor(h);
                }
            }
        }
    }
}
unsafe fn decode(frame: &[u8]) -> HCURSOR {
    if frame.len() < 62 || frame.get(0..6) != Some(&[0, 0, 2, 0, 1, 0]) {
        return null_mut();
    }
    let ofs = u32::from_le_bytes(frame[18..22].try_into().unwrap()) as usize;
    let len = u32::from_le_bytes(frame[14..18].try_into().unwrap()) as usize;
    let Some(dib) = frame.get(ofs..ofs.saturating_add(len)) else {
        return null_mut();
    };
    // RT_CURSOR prefixes the image with hotspot coordinates. CUR stores them in the directory.
    let mut data = Vec::with_capacity(4 + len);
    data.extend_from_slice(&frame[10..14]);
    data.extend_from_slice(dib);
    CreateIconFromResourceEx(data.as_ptr(), data.len() as u32, 0, 0x30000, 32, 32, 0)
}
impl Set {
    unsafe fn new(theme: cursor::Theme) -> Self {
        let mut roles = Vec::new();
        let mut rate = 1;
        let mut centers = Vec::new();
        for file in cursor::FILES {
            let bytes = cursor::render(pack::bytes(file));
            centers.push(optical_offset(&bytes));
            let frames = if bytes.starts_with(b"RIFF") {
                rate = u32::from_le_bytes(bytes[48..52].try_into().unwrap()).max(1);
                bytes[68..]
                    .chunks_exact(4294)
                    .map(|c| decode(&c[8..]))
                    .collect()
            } else {
                vec![decode(&bytes)]
            };
            roles.push(frames);
        }
        Self {
            theme,
            roles,
            rate,
            centers,
        }
    }
}
pub unsafe fn check() -> bool {
    let set = Set::new(cursor::options());
    set.roles.len() == 17
        && set.roles.iter().enumerate().all(|(i, frames)| {
            frames.len() == (if i == 2 || i == 3 { 60 } else { 1 })
                && frames.iter().all(|h| !h.is_null())
        })
}
unsafe fn stamp(u: &Ui, role: usize, x: f32, y: f32) {
    CACHE.with_borrow_mut(|c| {
        let theme = cursor::options();
        if c.as_ref().is_none_or(|v| v.theme != theme) {
            *c = Some(Set::new(theme));
        }
        let set = c.as_ref().unwrap();
        let frames = &set.roles[role];
        let tick = if motion::enabled() {
            START.with(|s| s.elapsed().as_nanos() * 60 / (1_000_000_000 * set.rate as u128))
                as usize
        } else {
            0
        };
        let h = frames[tick % frames.len()];
        // Never resample the authored cursor pixels, even at a fractional UI scale.
        let size = 32;
        let (dx, dy) = set.centers[role];
        let (x, y) = (u.px(x) + dx.round() as i32, u.px(y) + dy.round() as i32);
        if h.is_null()
            || DrawIconEx(
                u.dc,
                x - size / 2,
                y - size / 2,
                h,
                size,
                size,
                0,
                null_mut(),
                DI_NORMAL,
            ) == 0
        {
            FAILED.set(true);
        }
    })
}
pub unsafe fn face(u: &Ui, x: f32, y: f32) {
    stamp(u, 0, x, y);
}
pub const GRAY: u32 = rgb(201, 201, 213);
pub unsafe fn tabs(u: &Ui, hot: Option<usize>) {
    let active = current_tab();
    u.shape(center(TAB_BAR), 24., argb(TEXT, 18));
    let target = tabs_at().iter().find(|x| x.0 == active).unwrap().1;
    let knob = motion::indicator(target);
    u.shape(knob, 20., argb(cursor::accent(), 255));
    for ((id, b), name) in tabs_at().into_iter().zip(["Cursors", "Colours"]) {
        if hot == Some(id) && active != id {
            u.shape(b, 20., argb(TEXT, (motion::warmth(id) * 24.) as u8));
        }
        u.text(
            name,
            b,
            13.,
            if id == active { 600 } else { 400 },
            if id == active {
                motion::contrast(cursor::accent())
            } else {
                GRAY
            },
            DT_CENTER | DT_SINGLELINE | DT_VCENTER,
        );
    }
}
pub unsafe fn select(hwnd: HWND, id: usize) {
    let old = current_tab();
    motion::route(old, id);
    ACTIVE.set(id == WISP);
    HOVER.set(None);
    motion::kick(hwnd);
    InvalidateRect(hwnd, null(), 0);
}
pub fn hit(inside: impl Fn(Box4) -> bool) -> Option<usize> {
    if inside(bottom(RESET)) {
        return Some(RESET_ID);
    }
    if inside(bottom(REMOVE)) && cursor::installed() {
        return Some(REMOVE_ID);
    }
    if inside(primary_box()) {
        return Some(motion::DONE);
    }
    let inside_left = |b: Box4| inside(left_panel(b));
    if ACTIVE.get() {
        for i in 0..POINTERS.len() {
            if inside_left(motion::swatch(i)) {
                return Some(motion::SWATCH + i);
            }
        }
        if inside_left(motion::ALPHA_BOX) {
            return Some(motion::TRANSPARENT);
        }
        if inside_left(motion::DIR) {
            return Some(motion::REVERSE);
        }
        if inside_left([49., 508., 180., 549.]) {
            return Some(DARK);
        }
        if inside_left([182., 508., 315., 549.]) {
            return Some(LIGHT);
        }
    } else {
        if inside_left(FOLLOW_BOX) {
            return Some(motion::SYSTEM);
        }
        for i in 0..COLOURS.len() {
            if inside_left(swatch(i)) {
                return Some(PRESET + i);
            }
        }
        if inside_left(CUSTOM_BOX) {
            return Some(CUSTOM);
        }
        if !cursor::linked() && inside_left(APPLY_BOX) {
            return Some(APPLY);
        }
        for i in 0..CHANNELS.len() {
            let (_, edit, link) = motion::colour_row(i);
            if inside(edit) {
                return Some(motion::TINT + i);
            }
            if inside(link) {
                return Some(motion::LINK + i);
            }
        }
    }
    None
}
pub fn backdrop(light: bool) {
    if PALE.get() != light {
        motion::background();
        PALE.set(light);
    }
}
fn box_for(i: usize) -> Box4 {
    let w = (width() - 401.) / if i < 15 { 3. } else { 2. };
    let step = (height() - 178.) / 6.;
    let x = 370. + (i % 3) as f32 * w;
    let y = 90. + step * (i / 3) as f32;
    [x + 4., y + 4., x + w - 4., y + step - 4.]
}
fn surface() -> u32 {
    if PALE.get() {
        rgb(232, 234, 241)
    } else {
        rgb(53, 51, 65)
    }
}
pub unsafe fn animated(u: &Ui) {
    if ACTIVE.get() {
        for i in [2, 3] {
            let [l, t, r, b] = box_for(i);
            stamp(u, i, (l + r) * 0.5, (t + b) * 0.5 - 14.5);
        }
    } else {
        for i in [2, 3] {
            let (row, b, _) = motion::colour_row(i);
            stamp(u, i, b[0] - 37., (row[1] + row[3]) * 0.5);
        }
    }
}
fn left_panel([l, t, r, b]: Box4) -> Box4 {
    let y = (height() - WIN_H) * 0.5;
    [l, t + y, r, b + y]
}
pub unsafe fn board(u: &Ui, hot: Option<usize>) {
    let left = DT_LEFT | DT_VCENTER | DT_SINGLELINE;
    let mid = DT_CENTER | DT_VCENTER | DT_SINGLELINE;
    let accent = cursor::accent();
    let wisp = ACTIVE.get();
    u.text(
        if wisp { "Cursors" } else { "Accent colour" },
        left_panel([49., 102., 320., 145.]),
        18.,
        600,
        TEXT,
        left,
    );
    if wisp {
        u.text(
            "Loading indicator",
            left_panel([49., 243., 315., 276.]),
            14.,
            500,
            GRAY,
            left,
        );
        let labels = ["Fill", "Outline", "Spinner colour", "Spinner track"];
        for (i, label) in labels.into_iter().enumerate() {
            let b = left_panel(motion::swatch(i));
            u.text(label, [49., b[1], 187., b[3]], 13.5, 500, TEXT, left);
            let c = cursor::color(POINTERS[i]);
            u.gel(b, 19., c, motion::warmth(motion::SWATCH + i));
            u.text("Edit", b, 13., 600, motion::contrast(c), mid);
        }
        let opt = cursor::options();
        let [_, top, _, bottom] = left_panel(motion::ALPHA_BOX);
        u.shape(
            left_panel(motion::ALPHA_BOX),
            19.,
            argb(TEXT, (motion::warmth(motion::TRANSPARENT) * 20.) as u8),
        );
        u.text(
            "Transparent background",
            [49., top, 266., bottom],
            13.5,
            500,
            TEXT,
            left,
        );
        switch(
            u,
            [273., top + 8., 315., bottom - 8.],
            opt.transparent,
            false,
            motion::ALPHA_SLIDE,
        );
        u.text(
            "Rotation",
            left_panel([49., motion::DIR[1], 187., motion::DIR[3]]),
            13.5,
            500,
            TEXT,
            left,
        );
        button(
            u,
            left_panel(motion::DIR),
            if opt.reverse { "Reverse" } else { "Forward" },
            1,
            hot == Some(motion::REVERSE),
        );
        u.text(
            "Preview background",
            left_panel([49., 457., 315., 496.]),
            14.,
            400,
            GRAY,
            left,
        );
        u.shape(left_panel([45., 504., 319., 553.]), 24., argb(TEXT, 19));
        for (id, b, name) in [
            (DARK, [49., 508., 180., 549.], "Dark"),
            (LIGHT, [182., 508., 315., 549.], "Light"),
        ] {
            if PALE.get() == (id == LIGHT) || hot == Some(id) {
                u.shape(
                    left_panel(b),
                    20.,
                    argb(accent, if PALE.get() == (id == LIGHT) { 53 } else { 21 }),
                );
            }
            u.text(name, left_panel(b), 14., 500, TEXT, mid);
        }
        let labels = [
            "Pointer",
            "Help",
            "Working",
            "Busy",
            "Precision",
            "Text",
            "Handwriting",
            "Unavailable",
            "Vertical resize",
            "Horizontal resize",
            "Diagonal left",
            "Diagonal right",
            "Move",
            "Alternate",
            "Link",
            "Location",
            "Person",
        ];
        for (i, name) in labels.into_iter().enumerate() {
            let b = box_for(i);
            let [x, y, r, d] = b;
            u.shape(b, 16., argb(surface(), 255));
            if i != 2 && i != 3 {
                stamp(u, i, (x + r) * 0.5, (y + d) * 0.5 - 14.5);
            }
            u.text(
                name,
                [x, (y + d) * 0.5 + 2.5, r, (y + d) * 0.5 + 30.],
                12.,
                400,
                if PALE.get() {
                    rgb(39, 41, 51)
                } else {
                    rgb(214, 216, 227)
                },
                mid,
            );
        }
    } else {
        let base = cursor::shared();
        let follow = cursor::linked();
        let focus = motion::warmth(motion::SYSTEM);
        u.shape(
            left_panel(FOLLOW_BOX),
            17.,
            argb(
                if follow { base } else { TEXT },
                (if follow { 59 } else { 20 }) + (focus * 23.) as u8,
            ),
        );
        u.text(
            "Windows accent",
            left_panel([64., 151., 185., 203.]),
            13.5,
            500,
            TEXT,
            left,
        );
        for (j, c) in cursor::tones().into_iter().enumerate() {
            let x = 191. + 16. * j as f32;
            u.shape(left_panel([x, 164., x + 14., 190.]), 6., argb(c, 255));
        }
        u.text(
            "Presets",
            left_panel([49., 207., 315., 240.]),
            14.,
            500,
            GRAY,
            left,
        );
        for (i, c) in COLOURS.into_iter().enumerate() {
            let [x, y, r, b] = left_panel(swatch(i));
            let inset = if base == c && !follow {
                u.shape([x - 1., y - 1., r + 1., b + 1.], 16., argb(TEXT, 243));
                u.shape(
                    [x + 1., y + 1., r - 1., b - 1.],
                    14.,
                    argb(rgb(31, 32, 43), 255),
                );
                4.
            } else {
                0.
            };
            let a = inset - 1.5 * motion::warmth(PRESET + i);
            u.shape([x + a, y + a, r - a, b - a], 15. - a, argb(c, 255));
        }
        button(
            u,
            left_panel(CUSTOM_BOX),
            "Custom colour",
            1,
            hot == Some(CUSTOM),
        );
        if !follow && !COLOURS.contains(&base) {
            u.shape(left_panel([274., 369., 295., 390.]), 7., argb(base, 255));
        }
        if follow {
            button(u, left_panel(APPLY_BOX), "Following Windows", 3, false);
        } else {
            u.gel(left_panel(APPLY_BOX), 20., base, motion::warmth(APPLY));
            u.text(
                "Apply to Windows",
                left_panel(APPLY_BOX),
                13.5,
                600,
                motion::contrast(base),
                mid,
            );
        }
        for j in 0..2 {
            let x = 49. + 137. * j as f32;
            u.shape(
                left_panel([x, 467., x + 129., 550.]),
                18.,
                argb(
                    if j == 0 {
                        rgb(33, 35, 42)
                    } else {
                        rgb(232, 234, 241)
                    },
                    255,
                ),
            );
            face(u, x + 64.5, 508.5 + (height() - WIN_H) / 2.);
        }
        for (i, name) in [
            "Pointer fill",
            "Pointer outline",
            "Loading indicator",
            "Spinner track",
        ]
        .into_iter()
        .enumerate()
        {
            let channel = CHANNELS[i];
            let c = cursor::color(channel);
            let (row, b, link) = motion::colour_row(i);
            u.shape(row, 16., argb(TEXT, 17));
            let (x, y) = (b[0] - 37., (row[1] + row[3]) * 0.5);
            if i < 2 {
                stamp(u, i, x, y);
            }
            u.text(
                name,
                [389., row[1], b[0] - 62., row[3]],
                13.5,
                500,
                TEXT,
                left,
            );
            u.gel(b, 21., c, motion::warmth(motion::TINT + i));
            u.text("Edit", b, 13., 600, motion::contrast(c), mid);
            let linked = !cursor::manual(channel);
            let text = if linked { "From theme" } else { "Use theme" };
            u.shape(
                link,
                21.,
                argb(
                    if linked { accent } else { TEXT },
                    (if linked { 44 } else { 15 }) + (motion::warmth(motion::LINK + i) * 32.) as u8,
                ),
            );
            u.text(text, link, 14., 500, TEXT, mid);
        }
    }
    let note = if FAILED.get() {
        "Preview unavailable"
    } else {
        ""
    };
    NOTICE.with_borrow(|msg| {
        u.text(
            msg.as_deref().unwrap_or(note),
            [44., height() - 70., width() - 580., height() - 2.],
            13.,
            400,
            GRAY,
            left | DT_END_ELLIPSIS,
        )
    });
    let installed = cursor::installed();
    if installed {
        button(
            u,
            bottom(REMOVE),
            "Remove scheme",
            1,
            hot == Some(REMOVE_ID),
        );
    }
    button(u, bottom(RESET), "Reset", 1, hot == Some(RESET_ID));
    let action = if installed { "Apply" } else { "Install" };
    button(u, primary_box(), action, 0, hot == Some(motion::DONE));
}
pub const RESET_ID: usize = 92;
pub const REMOVE_ID: usize = 93;
const REMOVE: Box4 = [414., 610., 584., 649.];
const RESET: Box4 = [596., 610., 740., 649.];
fn primary_box() -> Box4 {
    bottom([752., 610., 957., 649.])
}
