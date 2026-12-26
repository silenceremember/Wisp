//! keifufu/cute-borders d4705cfec66dbff7d6358653f82017d99f3a6a94
//! MIT, Copyright 2024 keifufu. Adapted for a managed session 2026-12-26.
#![windows_subsystem="windows"]
use windows_sys::Win32::{Foundation::*,Graphics::{Dwm::*,Gdi::*},UI::{WindowsAndMessaging::*,HiDpi::*,Input::KeyboardAndMouse::*},System::Threading::*};
struct Logger;
impl Logger {fn log(s:&str){eprintln!("{s}");}}
const COLOR_INVALID:u32=DWMWA_COLOR_DEFAULT;
const DWMWA_COLOR_DEFAULT:u32=0xffffffff;
const DWMWA_COLOR_NONE:u32=0xfffffffe;
pub fn hex_to_colorref(hex: &str) -> u32 {
  if hex == "default" {
    return DWMWA_COLOR_DEFAULT;
  }

  if hex == "transparent" {
    return DWMWA_COLOR_NONE;
  }

  if hex == "accent" {
    let mut colorization: u32 = 0;
    let mut opaqueblend: i32 = 0;
    let result = unsafe { DwmGetColorizationColor(&mut colorization, &mut opaqueblend) };
    if result >= 0 {
      let red = (colorization & 0x00FF0000) >> 16;
      let green = (colorization & 0x0000FF00) >> 8;
      let blue = (colorization & 0x000000FF) >> 0;
      let bbggrr = (blue << 16) | (green << 8) | red;
      return bbggrr;
    } else {
      Logger::log(&format!(
        "[ERROR] Failed to retrieve accent color: 0x{:08X})",
        result
      ));
      // Not returning COLOR_INVALID here since the config is not invalid,
      // instead returning DWMWA_COLOR_DEFAULT to let the system handle it.
      return DWMWA_COLOR_DEFAULT;
    }
  }

  if !hex.is_ascii() || hex.len() != 7 || !hex.starts_with('#') {
    Logger::log(&format!("[ERROR] Invalid hex: {}", hex));
    return COLOR_INVALID;
  }

  let r = u8::from_str_radix(&hex[1..3], 16);
  let g = u8::from_str_radix(&hex[3..5], 16);
  let b = u8::from_str_radix(&hex[5..7], 16);

  match (r, g, b) {
    (Ok(r), Ok(g), Ok(b)) => (b as u32) << 16 | (g as u32) << 8 | r as u32,
    _ => {
      Logger::log(&format!("[ERROR] Invalid hex: {}", hex));
      COLOR_INVALID
    }
  }
}

#[allow(dead_code)] mod layout;
mod tiles;
mod borders;
mod tint;
mod shadows;

mod wall;
const DEFAULT:&str=include_str!("data/config.yaml");
unsafe extern "system" fn collect(h:HWND, lp:LPARAM)->i32{
    if IsWindowVisible(h)!=0 && GetWindowLongW(h,GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW==0
       && GetWindowLongW(h,GWL_STYLE) as u32 & WS_CAPTION != 0 {
        (*(lp as *mut Vec<HWND>)).push(h);
    }
    1
}
use std::{cell::RefCell,collections::HashSet};
use windows_sys::Win32::UI::Accessibility::*;
thread_local! {static DIRTY:RefCell<HashSet<HWND>>=RefCell::new(HashSet::new());}
unsafe extern "system" fn changed(_:HWINEVENTHOOK,ev:u32,h:HWND,obj:i32,child:i32,_:u32,_:u32){
    if h.is_null() || obj!=0 || child!=0 || (ev!=EVENT_SYSTEM_FOREGROUND && ev!=EVENT_OBJECT_DESTROY && GetAncestor(h,GA_ROOT)!=h){return;}

    if ev==EVENT_SYSTEM_MOVESIZESTART || ev==EVENT_SYSTEM_MOVESIZEEND {
        DRAG.with_borrow_mut(|v|v.push((h,ev==EVENT_SYSTEM_MOVESIZESTART)));
    }
    // A background window can be restored before receiving foreground activation.
    // A fullscreen transition can remove WS_THICKFRAME before we receive the last location event.
    if ev==EVENT_OBJECT_LOCATIONCHANGE && GetWindowLongW(h,GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW!=0{return;}
    DIRTY.with_borrow_mut(|v|{v.insert(h);});
}
// Track all displays, including changes to a secondary bar that do not affect SPI_GETWORKAREA.
unsafe extern "system" fn monitor_rect(m:HMONITOR,_:HDC,_:*mut RECT,data:LPARAM)->i32{
    let mut info=MONITORINFO::default();
    info.cbSize=std::mem::size_of::<MONITORINFO>()as u32;
    if GetMonitorInfoW(m,&mut info)!=0{
        let r=info.rcWork;
        (*(data as *mut Vec<(isize,[i32;4])>)).push((m as isize,[r.left,r.top,r.right,r.bottom]));
    }
    1
}
unsafe fn work_areas()->Vec<(isize,[i32;4])>{
    let mut work=Vec::<(isize,[i32;4])>::new();
    EnumDisplayMonitors(std::ptr::null_mut(),std::ptr::null(),Some(monitor_rect),(&mut work as *mut Vec<_>) as isize);
    work.sort_unstable();
    work
}

// One outstanding compositor wait. Input and hotkeys stay responsive while the display sleeps.
const FRAME:u32=WM_APP+31;
unsafe fn pacer()->Option<std::sync::mpsc::SyncSender<()>>{
    let id=GetCurrentThreadId();
    let mut msg=MSG::default();
    PeekMessageW(&mut msg,std::ptr::null_mut(),0,0,PM_NOREMOVE);
    let (tx,rx)=std::sync::mpsc::sync_channel::<()>(1);
    std::thread::Builder::new().name("composition".into()).spawn(move||{
        while rx.recv().is_ok(){
            let start=std::time::Instant::now();
            if DwmFlush()<0||start.elapsed()<std::time::Duration::from_millis(1){
                std::thread::sleep(std::time::Duration::from_millis(8));
            }
            if PostThreadMessageW(id,FRAME,0,0)==0{break;}
        }
    }).ok()?;
    Some(tx)
}

#[derive(serde::Deserialize)]
struct Config {active_border_color:String,inactive_border_color:String}
fn palette(yaml:&str)->Option<(u32,u32)>{
    let s:Config=serde_yaml::from_str(yaml).ok()?;
    Some((hex_to_colorref(&s.active_border_color),hex_to_colorref(&s.inactive_border_color)))
}


thread_local!{static DRAG:RefCell<Vec<(HWND,bool)>>=const{RefCell::new(vec![])};}
fn load(path:&std::path::Path)->(u32,u32){
    let old=std::fs::read_to_string(path).unwrap_or_default();
    if let Some(p)=palette(&old){
        return p;
    }
    palette(DEFAULT).unwrap()
}
fn system_accent()->u32{
    use windows_sys::Win32::System::Registry::*;
    let w=|s:&str|s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut c=0u32;let mut len=4u32;
    if unsafe{RegGetValueW(HKEY_CURRENT_USER,w(r"Software\Microsoft\Windows\DWM").as_ptr(),w("AccentColor").as_ptr(),RRF_RT_REG_DWORD,std::ptr::null_mut(),(&mut c as *mut u32).cast(),&mut len)}==0{
        c&0xffffff
    }else{hex_to_colorref("accent")}
}
fn main(){
    use std::time::{Duration,Instant};
    let Some(pid)=std::env::args().nth(1).and_then(|v|v.parse::<u32>().ok()) else{return;};
    let root=std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("WinRustSmooth");
    let path=root.join("cute-borders.yaml");
    let old=std::fs::read_to_string(&path).unwrap_or_default();
    if old.is_empty() || old.replace("\r","").trim()=="active_border_color: \"#81e1cb\"\ninactive_border_color: \"#38465c\"" {
        let _=std::fs::write(&path,DEFAULT);
    }
    let mut colors=load(&path);
    unsafe{
        let parent=OpenProcess(0x00100000,0,pid);
        if parent.is_null(){std::process::exit(2);}
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let event_name:Vec<u16>="Local\\WinRustSmooth.AppearanceChanged\0".encode_utf16().collect();
        let changed_event=CreateEventW(std::ptr::null(),0,0,event_name.as_ptr());
        let handles=[parent,changed_event];
        let count=if changed_event.is_null(){1}else{2};
        let mut keys=["busy";8];
        let mut last_system=None;let mut last_theme=None;
        let mut mode_key=false;
        let mut last=None;
        let mut active=GetForegroundWindow();
        let hooks=[EVENT_SYSTEM_FOREGROUND,EVENT_OBJECT_SHOW,EVENT_OBJECT_HIDE,EVENT_OBJECT_DESTROY,EVENT_OBJECT_UNCLOAKED,
            EVENT_OBJECT_CLOAKED,EVENT_SYSTEM_MINIMIZEEND,EVENT_SYSTEM_MINIMIZESTART,EVENT_SYSTEM_MOVESIZESTART,EVENT_SYSTEM_MOVESIZEEND,
            EVENT_OBJECT_LOCATIONCHANGE].map(|e|SetWinEventHook(e,e,std::ptr::null_mut(),Some(changed),0,0,WINEVENT_OUTOFCONTEXT|WINEVENT_SKIPOWNPROCESS));
        if hooks.iter().any(|h|h.is_null()){std::process::exit(3);}
        let mut state=tiles::Tiles::default();
        let mut check=Instant::now();
        let mut next=Some(check);
        let mut settle=None;
        let mut borders=borders::Borders::default();
        let mut look=borders::Look::read(&root,colors);
        let pacer=pacer();
        let mut waiting=None;
        let mut last_drag=None;
        let mut tint=tint::Tint::default();
        let mut shadows=shadows::Shadows::default();
        let mut first=true;
        let notified=wall::refresh();

        let mut prev=RECT::default();
        let mut monitors=Vec::new();
        let mut report=String::new();
        loop {
            let now=Instant::now();
            if now>=check{
                // Monitor work area changes can be confined to a non-primary screen.
                let changed=work_areas();
                if monitors!=changed{monitors=changed;next=Some(now);}
                // During live upgrades the outgoing instance still owns this key for a moment.
                if !mode_key { mode_key=RegisterHotKey(std::ptr::null_mut(),9,MOD_CONTROL|MOD_ALT|MOD_NOREPEAT,VK_SPACE.into())!=0; }
                if let Ok(mode)=std::fs::read_to_string(root.join("layout.mode")){
                    if matches!(mode.trim(),"Dwindle"|"Master")&&state.master!=(mode.trim()=="Master"){state.toggle();next=Some(now);}
                }
                let stamp=path.metadata().ok().and_then(|m|m.modified().ok());
                let theme=root.join("appearance.ini");
                let stamp2=theme.metadata().ok().and_then(|m|m.modified().ok());
                let sys=system_accent();
                if stamp!=last||stamp2!=last_theme||last_system!=Some(sys){
                    colors=load(&path);
                    if let Ok(cfg)=std::fs::read_to_string(&theme){
                        let v:Vec<_>=cfg.split_whitespace().filter_map(|x|x.parse::<u32>().ok()).collect();
                        if v.len()==8{
                            colors.0=if v[0]&2!=0{v[2]&0xffffff}else{sys};
                            if last_system.is_some_and(|prev|prev!=sys)&&v[0]&56!=56 {
                                if let Ok(exe)=std::env::current_exe(){
                                    let manager=if exe.with_file_name("WinRustSmooth.exe").exists(){"WinRustSmooth.exe"}else{"WinRust.exe"};
                                    let _=std::process::Command::new(exe.with_file_name(manager)).arg("--recolor").spawn();
                                }
                            }
                        }
                    }else if colors.0==hex_to_colorref("accent"){colors.0=sys;}
                    last=stamp;last_theme=stamp2;last_system=Some(sys);

                }
                let current_look=borders::Look::read(&root,colors);
                if first||look!=current_look{first=false;look=current_look;borders.refresh(active,look);}
                shadows.set_dark(look.dark);
                shadows.refresh(look.shadow);
                state.set_motion(look.motion);
                for i in 0..8{
                    let key=[VK_LEFT,VK_UP,VK_RIGHT,VK_DOWN][i%4];
                    if keys[i]=="busy"{
                        for (label,mods) in [("Win",MOD_WIN),("Ctrl+Alt",MOD_CONTROL|MOD_ALT)]{
                            if RegisterHotKey(std::ptr::null_mut(),i as i32+1,mods|MOD_NOREPEAT|if i>=4{MOD_SHIFT}else{0},key.into())!=0{keys[i]=label;break;}
                        }
                    }
                }
                let mut work=RECT::default();
                if SystemParametersInfoW(SPI_GETWORKAREA,0,(&mut work as *mut RECT).cast(),0)!=0{
                    if (work.left,work.top,work.right,work.bottom)!=(prev.left,prev.top,prev.right,prev.bottom){prev=work;next=Some(now);}
                }
                let mode=if state.master{"Master"}else{"Dwindle"};
                let status=format!("WinRustSmooth 0.11.1\n{mode} · 12 px\nWallpaper reload {notified}\nWork area {} {} {} {}\nTiled windows {}\nAccent {:06x} / {:08x}\nNative DWM border\nCtrl+Alt+Space {mode_key}\nHotkeys {:?}",prev.left,prev.top,prev.right,prev.bottom,state.count(),colors.0,colors.1,keys);
                if report!=status{let _=std::fs::write(root.join("layout-status.txt"),&status);report=status;}
                check=now+Duration::from_millis(950);
            }
            if next.is_some_and(|t|now>=t) || settle.is_some_and(|t|now>=t) {
                let finishing=settle.is_some_and(|t|now>=t);
                if finishing{settle=None;}
                next=None;
                if state.sync(finishing){settle=Some(now+Duration::from_millis(380));}
            }
            if waiting.is_none_or(|due|now>=due){
                waiting=None;
                if state.drag.is_some()||last_drag.is_some(){
                    last_drag=state.swap_target();
                    borders.drag(last_drag,active,look);
                }
                if last_drag.is_some()||tint.moving(){
                    tint.update(last_drag,look.hover,look.motion,look.tint);
                }
                if state.moving(){state.advance();shadows.follow(look.shadow);}
                if borders.moving(){borders.advance(look);}
                if state.moving()||borders.moving()||state.drag.is_some()||tint.moving(){
                    // A lost frame notification cannot leave a transition half finished.
                    let requested=pacer.as_ref().is_some_and(|p|p.try_send(()).is_ok());
                    waiting=Some(Instant::now()+Duration::from_millis(if requested{55}else{8}));
                }
            }
            let until=next.into_iter().chain(settle).chain(waiting).chain([check]).min().unwrap();
            let delay=until.saturating_duration_since(Instant::now()).as_millis() as u32;
            let ret=MsgWaitForMultipleObjectsEx(count,handles.as_ptr(),delay+1,QS_ALLINPUT,MWMO_INPUTAVAILABLE);
            if ret==WAIT_OBJECT_0 || ret==WAIT_FAILED{break;}
            if count==2 && ret==WAIT_OBJECT_0+1{check=Instant::now();}
            let mut msg=std::mem::zeroed();
            while PeekMessageW(&mut msg,std::ptr::null_mut(),0,0,PM_REMOVE)!=0{
                if msg.message==FRAME{waiting=None;continue;}
                if msg.message==WM_HOTKEY{if msg.wParam==9{state.toggle();let _=std::fs::write(root.join("layout.mode"),if state.master{"Master"}else{"Dwindle"});}else{state.key(msg.wParam);}next=Some(Instant::now());}
                else{TranslateMessage(&msg);DispatchMessageW(&msg);}
            }

            for (h,start) in DRAG.with(|v|v.take()){if start{state.begin(h);}else if state.drag.is_some_and(|(win,_)|win==h){state.end();next=Some(Instant::now());}}
            let current=GetForegroundWindow();
            let mut dirty=DIRTY.with(|v|v.take());
            if current!=active{dirty.insert(active);dirty.insert(current);active=current;}
            if !dirty.is_empty()&&next.is_none(){next=Some(Instant::now()+Duration::from_millis(24));}
            for h in dirty{borders.retarget(h,active,look);shadows.sync(h,look.shadow);}
        }
        for h in hooks{UnhookWinEvent(h);}
        state.restore_corners(&[]);
        borders.reset();
        if !changed_event.is_null(){CloseHandle(changed_event);}
        CloseHandle(parent);
    }
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn palette_defaults(){assert_eq!(palette(DEFAULT).unwrap().1,DWMWA_COLOR_NONE);}
    #[test]fn bgr(){assert_eq!(hex_to_colorref("#112233"),0x332211);}
}
