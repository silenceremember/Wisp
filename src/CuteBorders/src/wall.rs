//! Request a reload from WinRust's own desktop surface. Never modify Windows' wallpaper selection.
pub fn refresh()->bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let w=|s:&str|s.encode_utf16().chain([0]).collect::<Vec<_>>();
    unsafe{
        let h=FindWindowW(w("Progman").as_ptr(),w("rs-desktop").as_ptr());
        if !h.is_null() {
            let size=GetSystemMetrics(SM_CXSCREEN) | GetSystemMetrics(SM_CYSCREEN)<<16;
            return PostMessageW(h,WM_DISPLAYCHANGE,32,size as isize)!=0;
        }
        false
    }
}


