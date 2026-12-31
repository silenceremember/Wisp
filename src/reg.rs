use super::*;
use windows_sys::Win32::System::Registry::*;
fn path(key: &str) -> Vec<u16> {
    wide(key.strip_prefix("HKCU\\").unwrap())
}
pub fn read(key: &str, n: &str, kind: u32) -> Option<Vec<u8>> {
    let (k, n) = (path(key), wide(n));
    let (mut ty, mut size) = (0, 0);
    unsafe {
        if RegGetValueW(
            HKEY_CURRENT_USER,
            k.as_ptr(),
            n.as_ptr(),
            RRF_RT_ANY,
            &mut ty,
            null_mut(),
            &mut size,
        ) != 0
            || ty != kind
            || size > 65536
        {
            return None;
        }
        let mut b = vec![0u8; size as usize];
        if RegGetValueW(
            HKEY_CURRENT_USER,
            k.as_ptr(),
            n.as_ptr(),
            RRF_RT_ANY,
            &mut ty,
            b.as_mut_ptr().cast(),
            &mut size,
        ) != 0
            || ty != kind
        {
            return None;
        }
        b.truncate(size as usize);
        Some(b)
    }
}
pub fn get_text(k: &str, n: &str) -> Option<String> {
    let b = read(k, n, REG_SZ)?;
    String::from_utf16(
        &b.chunks_exact(2)
            .map(|x| u16::from_le_bytes([x[0], x[1]]))
            .take_while(|v| *v != 0)
            .collect::<Vec<_>>(),
    )
    .ok()
}
pub fn get_dword(k: &str, n: &str) -> Option<u32> {
    Some(u32::from_le_bytes(read(k, n, REG_DWORD)?.try_into().ok()?))
}
pub fn set_value(k: &str, n: &str, ty: u32, b: &[u8]) -> Result<(), u32> {
    let mut h = null_mut();
    unsafe {
        let rc = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            path(k).as_ptr(),
            0,
            null(),
            0,
            KEY_SET_VALUE,
            null(),
            &mut h,
            null_mut(),
        );
        if rc != 0 {
            return Err(rc);
        }
        let rc = RegSetValueExW(h, wide(n).as_ptr(), 0, ty, b.as_ptr(), b.len() as u32);
        RegCloseKey(h);
        if rc == 0 { Ok(()) } else { Err(rc) }
    }
}
pub fn set_text(k: &str, n: &str, v: &str) -> bool {
    let b: Vec<u8> = wide(v).into_iter().flat_map(u16::to_le_bytes).collect();
    set_value(k, n, REG_SZ, &b).is_ok()
}
pub fn set_dword(k: &str, n: &str, v: u32) -> bool {
    set_value(k, n, REG_DWORD, &v.to_le_bytes()).is_ok()
}
pub fn delete_value(k: &str, n: &str) -> bool {
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, path(k).as_ptr(), wide(n).as_ptr()) == 0 }
}
