//! Wisp colours are COLORREF. Keep the first eight fields of appearance.ini in place.
//! 6 and 7 are command IDs for spin direction and the shared accent, not swatches.
pub type Channels = [u32; 10];
pub const BASE: Channels = [
    0, 0xf7a6cb, 0xf7a6cb, 0xf7a6cb, 0x443231, 0xf7a6cb, 0xf7a6cb, 1, 0x443231, 1,
];

pub fn parse(text: &str) -> Option<Channels> {
    let mut a = BASE;
    let mut len = 0;
    for (i, v) in text.split_whitespace().enumerate() {
        *a.get_mut(i)? = v.parse().ok()?;
        len += 1;
    }
    if !matches!(len, 8 | 10)
        || a[0] >= if len == 8 { 64 } else { 128 }
        || a[7] > 1
        || a[9] > 1
        || a[1..=8].iter().any(|&c| c > 0xffffff)
    {
        return None;
    }
    // Only the unedited 0.14 factory tuple used a fixed fill by default.
    if len == 8 && a[0] == 8 && a[1..] == BASE[1..] {
        a[0] = 0;
    }
    Some(a)
}

// Original Wisp AppTheme palettes, in RGB. Each row uses the authored order
// fill, outline, moving sector, track. The two halves are separate even in Mocha.
const fn swap(c: u32) -> u32 {
    c.swap_bytes() >> 8
}
pub fn theme(accent: u32) -> [u32; 4] {
    let rgb = swap(accent);
    match rgb {
        0xa5bcda => [0xffffff, 0x000000, 0xf8fafc, 0x303e50],
        0x1e66f5 => [0xeff1f5, 0x4c4f69, 0xeff1f5, 0x7287fd],
        0x8caaee => [0xc6d0f5, 0x232634, 0xbabbf1, 0x303446],
        0x8aadf4 => [0xcad3f5, 0x181926, 0xb7bdf8, 0x24273a],
        0xcba6f7 => [0x313244, 0xcba6f7, 0xcba6f7, 0x313244],
        c => {
            // Outside the five palettes, tint the neutral role with the accent.
            // Pick the lighter or darker base by actual relative luminance.
            let linear = |v: u32| {
                let f = (v & 255) as f32 / 255.;
                if f < 0.04045 {
                    f / 12.92
                } else {
                    ((f + 0.055) / 1.055).powf(2.4)
                }
            };
            let luma = |v: u32| {
                0.2126 * linear(v >> 16) + 0.7152 * linear(v >> 8) + 0.0722 * linear(v) + 0.05
            };
            let tint = |base: u32| {
                let ch = |shift: u32| (7 * ((base >> shift) & 255) + ((c >> shift) & 255) + 4) / 8;
                ch(16) << 16 | ch(8) << 8 | ch(0)
            };
            let (dark, light) = (tint(0x1b2130), tint(0xf4f6fb));
            let y = luma(c);
            let companion = if y * y >= luma(dark) * luma(light) {
                dark
            } else {
                light
            };
            [companion, c, c, companion]
        }
    }
    .map(swap)
}

pub fn slot(i: usize) -> (u32, usize) {
    match i {
        0..=5 => (1 << i, i + 1),
        8 => (64, 8),
        _ => unreachable!("not a swatch"),
    }
}
pub fn resolve(a: &Channels, i: usize, global: u32) -> (u32, bool) {
    let (bit, pos) = slot(i);
    if a[0] & bit != 0 {
        return (a[pos], false);
    }
    let c = match i {
        0..=2 => global,
        8 => theme(global)[3],
        _ => theme(global)[i - 3],
    };
    (c, true)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_wisp_palettes() {
        assert_eq!(theme(0xf7a6cb), [0x443231, 0xf7a6cb, 0xf7a6cb, 0x443231]);
        assert_eq!(theme(0xdabca5), [0xffffff, 0, 0xfcfaf8, 0x503e30]);
        assert_eq!(theme(0xf5661e), [0xf5f1ef, 0x694f4c, 0xf5f1ef, 0xfd8772]);
        assert_eq!(theme(0xeeaa8c), [0xf5d0c6, 0x342623, 0xf1bbba, 0x463430]);
        assert_eq!(theme(0xf4ad8a), [0xf5d3ca, 0x261918, 0xf8bdb7, 0x3a2724]);
    }
    #[test]
    fn follow_and_override() {
        let mut a = BASE;
        for c in [0, 0xffffff, 0x443231, 0x87b3fa, 0xd5e294, 0x006600] {
            let [f, o, s, t] = theme(c);
            assert_ne!(f, o);
            assert_ne!(s, t);
            assert_eq!((o, s), (c, c));
            assert_eq!(resolve(&a, 3, c), (f, true));
        }
        a[0] = 72;
        a[4] = 0x123456;
        a[8] = 0;
        assert_eq!(resolve(&a, 3, 0), (0x123456, false));
        assert_eq!(resolve(&a, 8, 0xabcdef), (0, false));
        assert_eq!(resolve(&a, 4, 0xabcdef), (0xabcdef, true));
        assert_eq!(parse(&a.map(|v| v.to_string()).join(" ")), Some(a));
    }
    #[test]
    fn old_profiles() {
        let mut a = BASE;
        a[0] = 8;
        assert_eq!(parse(&a.map(|v| v.to_string())[..8].join(" ")), Some(BASE));
        assert_eq!(parse("8 1 2 3 123 5 6 0").unwrap()[0], 8);
        assert_eq!(parse("8 1 2 3 4 5 6 1 0"), None);
        assert_eq!(parse("0 1 2 3 4 5 6 1 0 2"), None);
        assert_eq!(parse("0 1 2 3 bad 5 6 1"), None);
    }
}
