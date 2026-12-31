#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]
use std::{
    cell::Cell,
    env, fs,
    mem::{size_of, zeroed},
    path::PathBuf,
    ptr::{null, null_mut},
    sync::{Mutex, atomic::Ordering::Relaxed},
};
mod accent;
mod cursor;
mod draw;
mod glass;
mod motion;
mod pack;
mod paint;
mod pearl;
mod pointer;
mod preview;
mod reg;
use draw::*;
thread_local! {static SCALE:Cell<f32>=const{Cell::new(1.)};}
fn scale() -> f32 {
    SCALE.get()
}
fn width() -> f32 {
    WIN_W
}
fn height() -> f32 {
    WIN_H
}
const WIN_W: f32 = 980.;
const WIN_H: f32 = 664.;
const BAD: u32 = rgb(242, 104, 114);
thread_local! {static HOVER:Cell<Option<usize>>=const{Cell::new(None)};}
const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}
fn home() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").unwrap())
        .join(r"Microsoft\Windows\Cursors\Wisp Mocha")
}
fn bin() -> PathBuf {
    home()
}
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{
        Dwm::DwmSetWindowAttribute,
        Gdi::*,
        GdiPlus::{
            FillModeAlternate, GdipAddPathArc, GdipClosePathFigure, GdipCreateFromHDC,
            GdipCreatePath, GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush,
            GdipDeleteGraphics, GdipDeletePath, GdipDeletePen, GdipDrawLines, GdipFillPath,
            GdipSetSmoothingMode, GdiplusStartup, GdiplusStartupInput, GpBrush, GpGraphics, GpPath,
            GpPen, GpSolidFill, PointF, SmoothingModeAntiAlias, UnitPixel,
        },
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const BG: u32 = rgb(32, 32, 32); // the dialogs, charcoal

const TEXT: u32 = rgb(240, 240, 240);
const DIM: u32 = rgb(201, 198, 219);

fn install() -> Result<(), String> {
    let dir = home();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for name in cursor::FILES {
        let data = cursor::render(pack::bytes(name));
        let path = dir.join(name);
        if fs::read(&path).ok().as_ref() == Some(&data) {
            continue;
        }
        let temp = path.with_extension(format!("{}.new", std::process::id()));
        fs::write(&temp, data)
            .and_then(|_| fs::rename(&temp, &path))
            .map_err(|e| e.to_string())?;
    }
    cursor::activate()?;
    cursor::persist()
}
fn remove() -> Result<(), String> {
    cursor::detach()?;
    if cursor::installed() {
        return Err("Scheme is still in use".into());
    }
    for name in cursor::FILES
        .iter()
        .copied()
        .chain(["appearance.ini", "accent.color"])
    {
        let p = home().join(name);
        if p.is_file() {
            fs::remove_file(p).map_err(|e| e.to_string())?;
        }
    }
    let _ = fs::remove_dir(home());
    cursor::reset();
    Ok(())
}
fn hit(x: f32, y: f32) -> Option<usize> {
    let inside = |b: Box4| x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3];
    for (id, b) in preview::tabs_at() {
        if inside(b) {
            return Some(id);
        }
    }
    if inside([width() - 112., 22., width() - 72., 62.]) {
        return Some(motion::MIN);
    }
    if inside([width() - 63., 22., width() - 23., 62.]) {
        return Some(motion::CLOSE);
    }
    preview::hit(inside)
}
unsafe fn click(hwnd: HWND, id: usize) {
    use motion::*;
    preview::NOTICE.set(None);
    let old = cursor::options().transparent;
    let result = match id {
        MIN => {
            ShowWindow(hwnd, SW_MINIMIZE);
            return;
        }
        CLOSE => {
            DestroyWindow(hwnd);
            return;
        }
        THEME | preview::WISP => {
            preview::select(hwnd, id);
            return;
        }
        preview::DARK | preview::LIGHT => {
            preview::backdrop(id == preview::LIGHT);
            Ok("")
        }
        preview::RESET_ID => {
            cursor::reset();
            Ok("")
        }
        preview::REMOVE_ID => {
            if MessageBoxW(
                hwnd,
                wide("Remove the Wisp scheme and its files?").as_ptr(),
                wide("Wisp").as_ptr(),
                MB_OKCANCEL | MB_DEFBUTTON2,
            ) != IDOK
            {
                return;
            }
            remove().map(|_| "Scheme removed")
        }
        DONE => install().map(|_| "Wisp applied"),
        SYSTEM => {
            cursor::follow();
            Ok("")
        }
        preview::PRESET..preview::CUSTOM => {
            cursor::choose(preview::COLOURS[id - preview::PRESET]);
            Ok("")
        }
        preview::CUSTOM => {
            cursor::adjust(hwnd, 7);
            Ok("")
        }
        preview::APPLY => cursor::apply_windows().map(|_| "Windows accent updated"),
        SWATCH..=REVERSE | TRANSPARENT => {
            let channel = match id {
                REVERSE => 6,
                TRANSPARENT => 9,
                _ => preview::POINTERS[id - SWATCH],
            };
            cursor::adjust(hwnd, channel);
            Ok("")
        }
        n if (TINT..LINK).contains(&n) => {
            cursor::adjust(hwnd, preview::CHANNELS[n - TINT]);
            Ok("")
        }
        n if (LINK..LINK + preview::CHANNELS.len()).contains(&n) => {
            cursor::inherit(preview::CHANNELS[n - LINK]);
            Ok("")
        }
        _ => return,
    };
    match result {
        Ok(s) if !s.is_empty() => preview::NOTICE.set(Some(s.to_owned())),
        Err(s) => {
            MessageBoxW(hwnd, wide(&s).as_ptr(), wide("Wisp").as_ptr(), MB_ICONERROR);
        }
        _ => (),
    }
    transparency(old);
    kick(hwnd);
    InvalidateRect(hwnd, null(), 0);
}
unsafe extern "system" fn wnd(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    let coord = || {
        let s = scale();
        ((lp as i16) as f32 / s, ((lp >> 16) as i16) as f32 / s)
    };
    match msg {
        WM_CREATE => motion::start(h),
        WM_SYSCOMMAND if matches!((wp as u32) & 0xfff0, SC_MAXIMIZE | SC_SIZE) => return 0,
        WM_NCLBUTTONDBLCLK => return 0,
        WM_NCCALCSIZE | WM_NCPAINT => return 0,
        WM_NCACTIVATE => return DefWindowProcW(h, msg, wp, -1),
        WM_PAINT => paint::paint(h),
        WM_PRINTCLIENT if wp != 0 && paint::print(wp as HDC) => return 0,
        WM_ERASEBKGND => return 1,
        WM_NCHITTEST => {
            let mut pt = POINT {
                x: lp as i16 as i32,
                y: (lp >> 16) as i16 as i32,
            };
            ScreenToClient(h, &mut pt);
            let s = scale();
            let (x, y) = (pt.x as f32 / s, pt.y as f32 / s);
            return if y < 75. && hit(x, y).is_none() {
                HTCAPTION as isize
            } else {
                HTCLIENT as isize
            };
        }
        WM_MOUSEMOVE => {
            let (x, y) = coord();
            let over = hit(x, y);
            if HOVER.replace(over) != over {
                let mut tr = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tr);
                motion::enter(h);
                InvalidateRect(h, null(), 0);
            }
        }
        0x02a3 => {
            HOVER.set(None);
            motion::enter(h);
            InvalidateRect(h, null(), 0);
        }
        WM_LBUTTONDOWN => {
            let (x, y) = coord();
            if let Some(id) = hit(x, y) {
                click(h, id);
            }
        }
        WM_KEYDOWN if wp == VK_ESCAPE as usize => {
            DestroyWindow(h);
        }
        WM_KEYDOWN if wp == VK_TAB as usize => {
            preview::select(
                h,
                if preview::ACTIVE.get() {
                    motion::THEME
                } else {
                    preview::WISP
                },
            );
        }
        WM_KEYDOWN if wp == VK_RETURN as usize && lp & (1 << 30) == 0 => click(h, motion::DONE),
        WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => {
            cursor::sample();
            motion::start(h);
            InvalidateRect(h, null(), 0);
        }
        WM_DESTROY => {
            paint::release();
            paint::emblem::release();
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    0
}
fn main() {
    unsafe {
        if env::args().any(|a| a == "--verify") {
            std::process::exit(if preview::check() { 0 } else { 1 })
        }
        cursor::init();
        let mut token = 0;
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..zeroed()
        };
        if GdiplusStartup(&mut token, &input, null_mut()) != 0 {
            return;
        }
        let class = wide("WispCursorEditor");
        let inst = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            style: 0,
            hInstance: inst,
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hIcon: LoadIconW(inst, 1usize as _),
            lpfnWndProc: Some(wnd),
            ..zeroed()
        };
        RegisterClassW(&wc);
        let s = paint::initial_scale();
        SCALE.set(s);
        let (w, ht) = ((WIN_W * s).round() as i32, (WIN_H * s).round() as i32);
        let mut r: RECT = zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut r as *mut RECT).cast(), 0);
        let h = CreateWindowExW(
            WS_EX_APPWINDOW,
            class.as_ptr(),
            wide("Wisp").as_ptr(),
            WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU,
            (r.left + r.right - w) / 2,
            (r.top + r.bottom - ht) / 2,
            w,
            ht,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        if h.is_null() {
            return;
        }
        DwmSetWindowAttribute(h, 33, (&2u32 as *const u32).cast(), 4);
        DwmSetWindowAttribute(h, 34, (&0xfffffffeu32 as *const u32).cast(), 4);
        ShowWindow(h, SW_SHOW);
        UpdateWindow(h);
        let mut m = zeroed();
        loop {
            if PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if m.message == WM_QUIT {
                    break;
                }
                TranslateMessage(&m);
                DispatchMessageW(&m);
            } else if motion::enabled() && IsIconic(h) == 0 && IsWindowVisible(h) != 0 {
                // Wait for the next composition instead of imposing a timer interval.
                windows_sys::Win32::Graphics::Dwm::DwmFlush();
                InvalidateRect(h, null(), 0);
                UpdateWindow(h);
            } else {
                WaitMessage();
            }
        }
    }
}
