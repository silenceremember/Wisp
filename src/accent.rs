//! Read the current Windows accent for cursor previews.
use crate::reg;
use windows_sys::Win32::System::Registry::REG_BINARY;

const DWM: &str = r"HKCU\Software\Microsoft\Windows\DWM";
const MENU: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Accent";

pub fn windows_colour() -> Option<u32> {
    reg::get_dword(DWM, "AccentColor").map(|c| c & 0xffffff)
}

pub fn palette(accent: u32) -> [u32; 7] {
    let data = reg::read(MENU, "AccentPalette", REG_BINARY);
    tones(data.as_deref(), accent)
}

fn tones(palette: Option<&[u8]>, accent: u32) -> [u32; 7] {
    if let Some(bytes) = palette.filter(|v| v.len() == 32) {
        return std::array::from_fn(|i| {
            let j = i * 4;
            u32::from_le_bytes([bytes[j], bytes[j + 1], bytes[j + 2], 0])
        });
    }
    // Build the preview swatches locally if Explorer has no saved palette.
    let [r, g, b, _] = accent.to_le_bytes();
    [67, 43, 21, 0, -14, -29, -47].map(|tone| {
        let [r, g, b] = [r, g, b].map(|v| {
            let v = i32::from(v);
            let d = if tone < 0 { v * tone } else { (255 - v) * tone };
            (v as f32 + d as f32 / 100.).round() as u8
        });
        u32::from_le_bytes([r, g, b, 0])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_windows_swatches_in_display_order() {
        let bytes: [u8; 32] = std::array::from_fn(|i| i as u8);
        let palette = tones(Some(&bytes), 0);
        assert_eq!(palette[0], 0x020100);
        assert_eq!(palette[6], 0x1a1918);
    }
    #[test]
    fn fallback_centres_on_the_accent() {
        for c in [0, 0xf7a6cb, 0x0000ff, 0xff0000, 0xffffff] {
            let r = tones(None, c);
            assert_eq!(r, tones(Some(&[0; 12]), c));
            assert_eq!(r[3], c);
            for k in 0..3 {
                for p in r.windows(2) {
                    assert!(p[0].to_le_bytes()[k] >= p[1].to_le_bytes()[k]);
                }
            }
        }
    }
}
