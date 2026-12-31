//! User accent settings shared between the installer and Settings.
//! UI colours are COLORREF (0xBBGGRR). DWM colorization uses AARRGGBB.
use crate::reg;
use windows_sys::Win32::{System::Registry::REG_BINARY, UI::WindowsAndMessaging::*};

const DWM: &str = r"HKCU\Software\Microsoft\Windows\DWM";
const MENU: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Accent";
const DESKTOP: &str = r"HKCU\Control Panel\Desktop";
const MASK: u32 = 0x00ff_ffff;

pub fn windows_palette() -> Option<[u8; 32]> {
    reg::read(MENU, "AccentPalette", REG_BINARY)?
        .try_into()
        .ok()
}

/// Generate light to dark tints around the actual selected colour. Preserve
/// the extra, non-ramp entry and alpha bytes supplied by this Windows profile.
pub fn ramp(c: u32, prior: Option<[u8; 32]>) -> [u8; 32] {
    let mut v = prior.unwrap_or([255; 32]);
    let rgb = c.to_le_bytes();
    for (i, tone) in [67, 43, 21, 0, -14, -29, -47].into_iter().enumerate() {
        for k in 0..3 {
            let chan = rgb[k] as i32;
            let d = if tone < 0 {
                chan * tone
            } else {
                (255 - chan) * tone
            };
            v[i * 4 + k] = (chan as f32 + d as f32 / 100.).round().clamp(0., 255.) as u8;
        }
    }
    if prior.is_none() {
        v.copy_within(12..16, 28);
        v[31] = 0;
    }
    v
}
fn argb(c: u32, flags: u32) -> u32 {
    (c.swap_bytes() >> 8) | (flags & !MASK)
}
fn changes(c: u32, r: &[u8; 32], alpha: u32, glow: u32) -> [(&'static str, &'static str, u32); 5] {
    let dark = u32::from_le_bytes([r[16], r[17], r[18], 255]);
    [
        (MENU, "AccentColorMenu", c | !MASK),
        (MENU, "StartColorMenu", dark),
        (DWM, "ColorizationColor", argb(c, alpha)),
        (DWM, "ColorizationAfterglow", argb(c, glow)),
        (DWM, "AccentColor", c | !MASK),
    ]
}
/// Called only by an explicit Apply to Windows action. Never runs on load,
/// preview, setting a Wisp preset, installation or application refresh.
pub fn apply(colorref: u32) -> Result<(), String> {
    if colorref > MASK {
        return Err("Invalid colour".into());
    }
    let previous = windows_palette();
    let palette = ramp(colorref, previous);
    let alpha = reg::get_dword(DWM, "ColorizationColor").unwrap_or(0xc4000000);
    let glow = reg::get_dword(DWM, "ColorizationAfterglow").unwrap_or(alpha);
    let values = changes(colorref, &palette, alpha, glow);
    let write = || -> Result<(), String> {
        if previous != Some(palette) {
            reg::set_value(MENU, "AccentPalette", REG_BINARY, &palette)
                .map_err(|code| format!("AccentPalette   {code}"))?;
        }
        for (key, n, v) in values {
            if reg::get_dword(key, n) != Some(v) && !reg::set_dword(key, n, v) {
                return Err(format!("Windows could not set {n}"));
            }
        }
        if reg::get_dword(DESKTOP, "AutoColorization") == Some(1)
            && !reg::set_dword(DESKTOP, "AutoColorization", 0)
        {
            return Err("Windows automatic accent is still enabled".into());
        }
        if windows_palette() != Some(palette)
            || values
                .iter()
                .any(|(k, n, v)| reg::get_dword(k, n) != Some(*v))
        {
            return Err("Windows did not retain the selected colour".into());
        }
        Ok(())
    };
    let result = write();
    // Send only a change notification. No Explorer restart or forced logoff.
    std::thread::spawn(|| unsafe {
        let area: Vec<u16> = "ImmersiveColorSet\0".encode_utf16().collect();
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            area.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            350,
            std::ptr::null_mut(),
        );
    });
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_display_order_and_opaque_alpha() {
        for c in [0, 0xf7a6cb, 0x0000ff, 0xff0000, 0xffffff] {
            let r = ramp(c, None);
            let vals = changes(c, &r, 0xc4112233, 0x88000000);
            assert_eq!(&r[12..15], &c.to_le_bytes()[..3]);
            assert_eq!(vals[2].2, 0xc4000000 | (c.swap_bytes() >> 8));
            assert_eq!(vals[3].2 >> 24, 0x88);
            assert_eq!(vals[4].2, 0xff000000 | c);
            for k in 0..3 {
                for i in 0..6 {
                    assert!(r[i * 4 + k] >= r[i * 4 + 4 + k]);
                }
            }
        }
    }
    #[test]
    fn preserves_windows_metadata() {
        let src = std::array::from_fn(|i| i as u8);
        let r = ramp(0x112233, Some(src));
        assert_eq!(&r[28..], &src[28..]);
        for k in 0..7 {
            assert_eq!(r[k * 4 + 3], src[k * 4 + 3]);
        }
        assert!(apply(0x1000000).is_err());
    }
}
