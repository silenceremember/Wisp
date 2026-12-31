//! All 17 Windows roles, including the two animated cursors.
use super::*;

const KEY: &str = r"HKCU\Control Panel\Cursors";
const TITLE: &str = "Wisp Mocha";
include!("files.rs");
const NAMES: &[&str] = &[
    "Arrow",
    "Help",
    "AppStarting",
    "Wait",
    "Crosshair",
    "IBeam",
    "NWPen",
    "No",
    "SizeNS",
    "SizeWE",
    "SizeNWSE",
    "SizeNESW",
    "SizeAll",
    "UpArrow",
    "Hand",
    "Pin",
    "Person",
];
pub fn current() -> bool {
    NAMES.iter().zip(FILES).all(|(k, f)| {
        reg::get_text(KEY, k).as_deref() == Some(bin().join(f).to_string_lossy().as_ref())
    })
}
fn reload() -> Result<(), String> {
    if unsafe { SystemParametersInfoW(SPI_SETCURSORS, 0, null_mut(), SPIF_SENDCHANGE) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(())
}
pub fn activate() -> Result<(), String> {
    let paths = FILES
        .iter()
        .map(|f| bin().join(f).display().to_string())
        .collect::<Vec<_>>();
    for file in &paths {
        unsafe {
            let h = LoadCursorFromFileW(wide(file).as_ptr());
            if h.is_null() {
                return Err(format!("Invalid cursor {file}"));
            }
            DestroyCursor(h);
        }
    }
    if !reg::set_text(
        r"HKCU\Control Panel\Cursors\Schemes",
        TITLE,
        &paths.join(","),
    ) {
        return Err("Cursor scheme".into());
    }
    for (k, path) in NAMES.iter().zip(&paths) {
        if !reg::set_text(KEY, k, path) {
            return Err(format!("Cannot set {k}"));
        }
    }
    if !(reg::set_text(KEY, "", TITLE) && reg::set_dword(KEY, "Scheme Source", 1) && current()) {
        return Err("Cannot apply Wisp".into());
    }
    reload()?;
    // SPI can synchronously wake a third-party theme manager. Check the final state.
    std::thread::sleep(std::time::Duration::from_millis(140));
    if !current() {
        return Err("Windows selected a different cursor scheme".into());
    }
    Ok(())
}
pub fn detach() -> Result<(), String> {
    let mut changed = false;
    for (k, f) in NAMES.iter().zip(FILES) {
        if reg::get_text(KEY, k).as_deref() == Some(bin().join(f).to_string_lossy().as_ref()) {
            if !reg::set_text(KEY, k, "") {
                return Err(format!("Cannot reset {k}"));
            }
            changed = true;
        }
    }
    let schemes = r"HKCU\Control Panel\Cursors\Schemes";
    if reg::get_text(schemes, TITLE)
        .is_some_and(|v| v.starts_with(&bin().join(FILES[0]).display().to_string()))
    {
        reg::delete_value(schemes, TITLE);
    }
    if changed {
        if reg::get_text(KEY, "").as_deref() == Some(TITLE) {
            reg::set_text(KEY, "", "");
            reg::set_dword(KEY, "Scheme Source", 0);
        }
        reload()?;
    }
    Ok(())
}
// The static files keep their Mocha masks. ANI stores the original four Wisp roles.
use crate::pointer::{BASE, Channels};
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub colors: [u32; 4],
    pub reverse: bool,
    pub transparent: bool,
}
static CHOICE: Mutex<Channels> = Mutex::new(BASE);
static SYSTEM: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0xf7a6cb);
const FOLLOW: u32 = 0x1000000;
use std::sync::atomic::AtomicU32;
static SHARED: AtomicU32 = AtomicU32::new(FOLLOW);
static TONES: Mutex<[u32; 7]> = Mutex::new([0; 7]);
pub fn system() -> u32 {
    SYSTEM.load(Relaxed)
}
pub fn sample() {
    use crate::accent::{ramp, windows_palette};
    if let Some(c) =
        reg::get_dword(r"HKCU\Software\Microsoft\Windows\DWM", "AccentColor").map(|v| v & 0xffffff)
    {
        SYSTEM.store(c, Relaxed);
    }
    let tones = windows_palette().unwrap_or_else(|| ramp(system(), None));
    *TONES.lock().unwrap() = std::array::from_fn(|i| {
        u32::from_le_bytes([tones[i * 4], tones[i * 4 + 1], tones[i * 4 + 2], 0])
    });
}
pub fn tones() -> [u32; 7] {
    *TONES.lock().unwrap()
}
pub fn linked() -> bool {
    SHARED.load(Relaxed) == FOLLOW
}
pub fn shared() -> u32 {
    match SHARED.load(Relaxed) {
        FOLLOW => system(),
        c => c,
    }
}
pub fn follow() {
    SHARED.store(FOLLOW, Relaxed);
}
pub fn choose(c: u32) {
    SHARED.store(c & 0xffffff, Relaxed);
}
pub fn apply_windows() -> Result<(), String> {
    if !linked() {
        crate::accent::apply(shared())?;
        sample();
        follow();
    }
    Ok(())
}
pub fn manual(i: usize) -> bool {
    CHOICE.lock().unwrap()[0] & pointer::slot(i).0 != 0
}
pub fn inherit(i: usize) {
    CHOICE.lock().unwrap()[0] &= !pointer::slot(i).0;
}
pub fn color(i: usize) -> u32 {
    pointer::resolve(&CHOICE.lock().unwrap(), i, shared()).0
}
pub fn accent() -> u32 {
    shared()
}
pub fn options() -> Theme {
    let a = *CHOICE.lock().unwrap();
    let c = shared();
    Theme {
        colors: [3, 4, 5, 8].map(|i| pointer::resolve(&a, i, c).0),
        reverse: a[7] != 0,
        transparent: a[9] != 0,
    }
}
pub fn init() {
    sample();
    let master = fs::read_to_string(home().join("accent.color"))
        .ok()
        .map(|s| {
            s.trim()
                .parse::<u32>()
                .ok()
                .filter(|c| *c <= 0xffffff)
                .unwrap_or(FOLLOW)
        })
        .unwrap_or(0xf7a6cb);
    SHARED.store(master, Relaxed);
    let Ok(s) = fs::read_to_string(home().join("appearance.ini")) else {
        return;
    };
    if let Some(t) = pointer::parse(&s) {
        *CHOICE.lock().unwrap() = t;
    }
}
pub fn persist() -> Result<(), String> {
    let t = *CHOICE.lock().unwrap();
    fs::create_dir_all(home()).map_err(|e| e.to_string())?;
    let path = home().join("appearance.ini");
    let tmp = path.with_extension(format!("{}.new", std::process::id()));
    fs::write(&tmp, t.map(|x| x.to_string()).join(" "))
        .and_then(|_| fs::rename(tmp, path))
        .map_err(|e| e.to_string())?;
    let master = SHARED.load(Relaxed);
    {
        let path = home().join("accent.color");
        let tmp = path.with_extension(format!("{}.new", std::process::id()));
        let data = if master == FOLLOW {
            String::new()
        } else {
            master.to_string()
        };
        fs::write(&tmp, data)
            .and_then(|_| fs::rename(tmp, path))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
pub fn reset() {
    *CHOICE.lock().unwrap() = BASE;
    choose(0xf7a6cb);
}
pub fn installed() -> bool {
    reg::get_text(r"HKCU\Control Panel\Cursors\Schemes", TITLE)
        .is_some_and(|s| s.starts_with(&bin().join(FILES[0]).display().to_string()))
}
#[repr(C)]
struct Choose {
    size: u32,
    owner: HWND,
    instance: HWND,
    color: u32,
    custom: *mut u32,
    flags: u32,
    data: isize,
    hook: usize,
    template: *const u16,
}
#[link(name = "comdlg32")]
unsafe extern "system" {
    fn ChooseColorW(p: *mut Choose) -> i32;
}
pub unsafe fn adjust(h: HWND, i: usize) -> bool {
    let mut t = *CHOICE.lock().unwrap();
    if i == 6 {
        t[7] ^= 1;
    } else if i == 9 {
        t[9] ^= 1;
    } else {
        let mut pal = [
            0xf7a6cb, 0x443231, 0xfab489, 0xd5e294, 0xb3a6f3, 0x87b4fa, 0xf4c7f5, 0xa1e2a6,
            0xfebe89, 0xffccba, 0xe0d4f5, 0xf4c7f5, 0xf4f4fa, 0x252518, 0x342e27, 0x878787,
        ];
        pal[12..].copy_from_slice(&options().colors);
        let mut d = Choose {
            size: size_of::<Choose>() as u32,
            owner: h,
            color: if i == 7 { shared() } else { color(i) },
            custom: pal.as_mut_ptr(),
            flags: 3,
            ..zeroed()
        };
        if ChooseColorW(&mut d) == 0 {
            return false;
        }
        if i == 7 {
            choose(d.color);
            return true;
        }
        let (flag, slot) = pointer::slot(i);
        t[0] |= flag;
        t[slot] = d.color & 0xffffff;
        if i == 8 {
            t[9] = 0;
        }
    }
    *CHOICE.lock().unwrap() = t;
    true
}
pub fn render(raw: &[u8]) -> Vec<u8> {
    render_with(raw, options())
}
pub fn render_with(raw: &[u8], t: Theme) -> Vec<u8> {
    let mut data = raw.to_vec();
    let ani = raw.starts_with(b"RIFF");
    // Both authored 60-frame ANIs use uniform delays and sequential icon chunks.
    let (first, stride, n) = if ani {
        (76, 4294, 60)
    } else {
        (0, raw.len(), 1)
    };
    if ani
        && (raw.len() != 68 + stride * n
            || !raw[68..]
                .chunks_exact(stride)
                .all(|v| v.starts_with(b"icon")))
    {
        return data;
    }
    let Some(&bits) = data.get(first + 36) else {
        return data;
    };
    if !matches!(bits, 24 | 32) || (ani && bits != 32) {
        return data;
    }
    let step = usize::from(bits / 8);
    if data.len() < first + (n - 1) * stride + 62 + 1024 * step + 128 {
        return data;
    }
    for k in 0..n {
        for i in 0..1024 {
            let j = first + stride * k + 62 + i * step;
            if step == 4 && data[j + 3] == 0 {
                continue;
            }
            let src = u32::from_be_bytes([0, data[j], data[j + 1], data[j + 2]]);
            let slot = match (ani, src) {
                (true, 0xffffff) | (false, 0x443231) => 0,
                (true, 0x000000) | (false, 0xf7a6cb) => 1,
                (true, 0xfcfaf8) => 2,
                (true, 0x503e30) if t.transparent => {
                    data[j..j + 4].fill(0);
                    data[first + stride * k + 62 + 4096 + i / 8] |= 128 >> (i % 8);
                    continue;
                }
                (true, 0x503e30) => 3,
                _ => continue,
            };
            data[j..j + 3].copy_from_slice(&t.colors[slot].to_be_bytes()[1..]);
        }
    }
    if ani && t.reverse {
        // Keep frame zero and the loop seam in place.
        for k in 1..n / 2 {
            let (left, right) = data.split_at_mut(68 + (n - k) * stride);
            left[68 + k * stride..68 + (k + 1) * stride].swap_with_slice(&mut right[..stride]);
        }
    }
    data
}
