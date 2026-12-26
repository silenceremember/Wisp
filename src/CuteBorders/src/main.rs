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
mod native;
mod zone;
mod tiles;
mod borders;
mod tint;
mod shadows;

mod wall;
const DEFAULT:&str=include_str!("data/config.yaml");
unsafe extern "system" fn collect(h:HWND, lp:LPARAM)->i32{
    if IsWindowVisible(h)!=0 && GetWindowLongW(h,GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW==0
       && native::framed(GetWindowLongW(h,GWL_STYLE) as u32) {
        (*(lp as *mut Vec<HWND>)).push(h);
    }
    1
}
use std::{cell::{Cell,RefCell},collections::HashSet,path::Path};

/// One service, two independent owners. Only a missing marker denotes a legacy
/// installation. Partial or invalid contents must never enable a feature.
#[derive(Default,Copy,Clone,PartialEq,Eq,Debug)]
struct Components{borders:bool,tiling:bool}
impl Components{
    const LEGACY:Self=Self{borders:true,tiling:true};
    fn decode(bytes:&[u8])->Option<Self>{
        let [c @ b'0'..=b'3']=bytes else{return None;};
        Some(Self{borders:*c&1!=0,tiling:*c&2!=0})
    }
    fn read(path:&Path,previous:Self)->Self{
        match std::fs::read(path){
            Ok(bytes)=>Self::decode(&bytes).unwrap_or(previous),
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Self::LEGACY,
            Err(_)=>previous,
        }
    }
}
#[derive(Copy,Clone)]
enum Action{Destroy,Grab(bool),Minimize(bool)}
thread_local!{
    static TILING:Cell<bool>=const{Cell::new(false)};
    static ACTIONS:RefCell<Vec<(HWND,Action)>>=const{RefCell::new(vec![])};
}
use windows_sys::Win32::UI::Accessibility::*;
thread_local! {static DIRTY:RefCell<HashSet<HWND>>=RefCell::new(HashSet::new());}
unsafe extern "system" fn changed(_:HWINEVENTHOOK,ev:u32,h:HWND,obj:i32,child:i32,_:u32,_:u32){
    if h.is_null() || obj!=0 || child!=0 || (ev!=EVENT_SYSTEM_FOREGROUND && ev!=EVENT_OBJECT_DESTROY && GetAncestor(h,GA_ROOT)!=h){return;}

    if TILING.get(){
        let action=match ev{
            EVENT_OBJECT_DESTROY=>Some(Action::Destroy),
            EVENT_SYSTEM_MOVESIZESTART|EVENT_SYSTEM_MOVESIZEEND=>Some(Action::Grab(ev==EVENT_SYSTEM_MOVESIZESTART)),
            EVENT_SYSTEM_MINIMIZESTART|EVENT_SYSTEM_MINIMIZEEND=>Some(Action::Minimize(ev==EVENT_SYSTEM_MINIMIZESTART)),
            _=>None,
        };
        if let Some(action)=action{ACTIONS.with_borrow_mut(|v|v.push((h,action)));}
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


unsafe fn release_keys(keys:&mut [&str;8],mode_key:&mut bool){
    for (i,key) in keys.iter_mut().enumerate(){
        if *key!="busy"{UnregisterHotKey(std::ptr::null_mut(),i as i32+1);*key="busy";}
    }
    if *mode_key{UnregisterHotKey(std::ptr::null_mut(),9);*mode_key=false;}
}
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
    for (key,name) in [
        (r"Software\Microsoft\Windows\DWM","AccentColor"),
        (r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent","AccentColorMenu"),
    ]{
        let mut c=0u32;let mut len=4u32;
        if unsafe{RegGetValueW(HKEY_CURRENT_USER,w(key).as_ptr(),w(name).as_ptr(),RRF_RT_REG_DWORD,std::ptr::null_mut(),(&mut c as *mut u32).cast(),&mut len)}==0{
            return c&0xffffff;
        }
    }
    hex_to_colorref("accent")
}
fn main(){
    use std::time::{Duration,Instant};
    let Some(pid)=std::env::args().nth(1).and_then(|v|v.parse::<u32>().ok()) else{return;};
    let root=std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("WinRustSmooth");
    let path=root.join("cute-borders.yaml");
    let Ok(exe)=std::env::current_exe() else{return;};
    let marker=exe.with_file_name("layout-components");
    let mut enabled=Components::read(&marker,Components::default());
    if enabled==Components::default(){return;}
    TILING.set(enabled.tiling);
    let mut colors=(DWMWA_COLOR_DEFAULT,DWMWA_COLOR_NONE);
    unsafe{
        let parent=OpenProcess(0x00100000,0,pid);
        if parent.is_null(){std::process::exit(2);}
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let event_name:Vec<u16>="Local\\WinRustSmooth.AppearanceChanged\0".encode_utf16().collect();
        let changed_event=CreateEventW(std::ptr::null(),0,0,event_name.as_ptr());
        let stop_event=CreateEventW(std::ptr::null(),0,0,windows_sys::core::w!("Local\\WinRustSmooth.LayoutStop"));
        let mut handles=vec![parent];
        if !stop_event.is_null(){handles.push(stop_event);}
        if !changed_event.is_null(){handles.push(changed_event);}
        let count=handles.len() as u32;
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
        let mut next=enabled.tiling.then_some(check);
        let mut native_check=None;
        let mut settle=None;
        let mut borders=borders::Borders::default();
        let mut look:Option<borders::Look>=None;
        let pacer=pacer();
        let mut waiting=None;
        let mut last_drag=None;
        let mut pending_grab:Option<(HWND,u32)>=None;
        let mut tint=tint::Tint::default();
        let mut shadows=shadows::Shadows::default();
        let notified=wall::refresh();

        let mut prev=RECT::default();
        let mut monitors=Vec::new();
        let mut report=String::new();
        loop {
            let now=Instant::now();
            if now>=check{
                let requested=Components::read(&marker,enabled);
                if requested==Components::default(){break;}
                if requested!=enabled{
                    if enabled.tiling && !requested.tiling{
                        release_keys(&mut keys,&mut mode_key);
                        state=tiles::Tiles::default();
                        pending_grab=None;
                        next=None;settle=None;native_check=None;
                        ACTIONS.with_borrow_mut(Vec::clear);
                        if let Some(style)=look{borders.drag(None,active,style);}
                    }else if requested.tiling{next=Some(now);}
                    if enabled.borders && !requested.borders{
                        borders.reset();
                        shadows=shadows::Shadows::default();
                        look=None;
                        last_system=None;
                    }
                    tint=tint::Tint::default();
                    last_drag=None;
                    enabled=requested;
                    TILING.set(enabled.tiling);
                }
                if enabled.tiling{
                    // Monitor work area changes can be confined to a non-primary screen.
                    let changed=work_areas();
                    if monitors!=changed{monitors=changed;next=Some(now);}
                    // During live upgrades the outgoing instance still owns this key for a moment.
                    if !mode_key { mode_key=RegisterHotKey(std::ptr::null_mut(),9,MOD_CONTROL|MOD_ALT|MOD_NOREPEAT,VK_SPACE.into())!=0; }
                    state.scale=zone::Scale::parse(&std::fs::read_to_string(root.join("layout.zone")).unwrap_or_default());
                    if let Ok(mode)=std::fs::read_to_string(root.join("layout.mode")){
                        if matches!(mode.trim(),"Dwindle"|"Master")&&state.master!=(mode.trim()=="Master"){state.toggle();next=Some(now);}
                    }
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
                }
                if enabled.borders{
                    if look.is_none(){
                        let old=std::fs::read_to_string(&path).unwrap_or_default();
                        if old.is_empty() || old.replace("\r","").trim()=="active_border_color: \"#81e1cb\"\ninactive_border_color: \"#38465c\"" {
                            let _=std::fs::write(&path,DEFAULT);
                        }
                    }
                    let stamp=path.metadata().ok().and_then(|m|m.modified().ok());
                    let theme=root.join("appearance.ini");
                    let stamp2=theme.metadata().ok().and_then(|m|m.modified().ok());
                    let sys=std::fs::read_to_string(root.join("accent.color")).ok()
                        .and_then(|v|v.trim().parse::<u32>().ok()).filter(|&v|v<=0xffffff)
                        .unwrap_or_else(system_accent);
                    if stamp!=last||stamp2!=last_theme||last_system!=Some(sys){
                        colors=load(&path);
                        if let Ok(cfg)=std::fs::read_to_string(&theme){
                            let v:Vec<_>=cfg.split_whitespace().filter_map(|x|x.parse::<u32>().ok()).collect();
                            if matches!(v.len(),8|10){
                                colors.0=if v[0]&2!=0{v[2]&0xffffff}else{sys};
                            }
                        }else if colors.0==hex_to_colorref("accent"){colors.0=sys;}
                        last=stamp;last_theme=stamp2;last_system=Some(sys);

                    }
                    let current_look=borders::Look::read(&root,colors);
                    look=Some(current_look);
                    borders.refresh(active,current_look);
                    shadows.set_dark(current_look.dark);
                    shadows.refresh(current_look.shadow);
                    if enabled.tiling{state.set_motion(current_look.motion);}
                }else{
                    state.set_motion(borders::motion_preferences(&root).0);
                }
                let mode=if !enabled.tiling{"Off"}else if state.master{"Master"}else{"Dwindle"};
                let visual=if enabled.borders{"Native DWM border"}else{"Borders off"};
                let status=format!("Wisp 0.17.1\n{mode} · {} px\nWallpaper reload {notified}\nWork area {} {} {} {}\nDrop zone {:?}\nTiled windows {}\nAccent {:06x} / {:08x}\n{visual}\nCtrl+Alt+Space {mode_key}\nHotkeys {:?}",
                    if enabled.tiling{12}else{0},prev.left,prev.top,prev.right,prev.bottom,state.scale,state.count(),colors.0,colors.1,keys);
                if report!=status{let _=std::fs::write(root.join("layout-status.txt"),&status);report=status;}
                check=now+Duration::from_millis(950);
            }
            if enabled.tiling && (next.is_some_and(|t|now>=t) || settle.is_some_and(|t|now>=t)
                || native_check.is_some_and(|t|now>=t)) {
                let finishing=settle.is_some_and(|t|now>=t);
                if native_check.is_some_and(|t|now>=t){native_check=None;}
                if finishing{settle=None;}
                next=None;
                if state.sync(finishing){settle=Some(now+Duration::from_millis(380));}
            }
            if waiting.is_none_or(|due|now>=due){
                waiting=None;
                let moving=enabled.tiling && state.moving();
                if moving && state.advance(){next=Some(Instant::now());}
                let zone=if enabled.tiling{state.preview()}else{None};
                let effect=look.map(|v|v.hover).unwrap_or_else(||if zone.is_some(){system_accent()}else{0});
                tint.update(zone,effect,state.motion(),look.is_none_or(|s|s.dark));
                if let Some(style)=look{
                    if state.drag.is_some()||last_drag.is_some(){
                        last_drag=zone.filter(|z|z.hot.is_some()&&style.tint).and(state.drag.map(|d|d.0));
                        borders.drag(last_drag,active,style);
                    }
                    if moving && style.shadow>0{shadows.follow(style.shadow);}
                    if borders.moving(){borders.advance(style);}
                }
                if state.moving()||borders.moving()||state.drag.is_some()||tint.moving(){
                    // A lost frame notification cannot leave a transition half finished.
                    let requested=pacer.as_ref().is_some_and(|p|p.try_send(()).is_ok());
                    waiting=Some(Instant::now()+Duration::from_millis(if requested{55}else{8}));
                }
            }
            let until=next.into_iter().chain(native_check).chain(settle).chain(waiting).chain([check]).min().unwrap();
            let delay=until.saturating_duration_since(Instant::now()).as_millis() as u32;
            let ret=MsgWaitForMultipleObjectsEx(count,handles.as_ptr(),delay+1,QS_ALLINPUT,MWMO_INPUTAVAILABLE);
            if ret==WAIT_OBJECT_0 || ret==WAIT_FAILED{break;}
            if !stop_event.is_null() && ret==WAIT_OBJECT_0+1{break;}
            if ret<WAIT_OBJECT_0+count{check=Instant::now();}
            let mut msg=std::mem::zeroed();
            while PeekMessageW(&mut msg,std::ptr::null_mut(),0,0,PM_REMOVE)!=0{
                if msg.message==FRAME{waiting=None;continue;}
                if msg.message==WM_HOTKEY && enabled.tiling && (1..=9).contains(&msg.wParam){if msg.wParam==9{state.toggle();let _=std::fs::write(root.join("layout.mode"),if state.master{"Master"}else{"Dwindle"});}else{state.key(msg.wParam);if matches!(msg.wParam,2|4){native_check=Some(Instant::now()+tiles::NATIVE_SETTLE);}}next=Some(Instant::now());}
                else{TranslateMessage(&msg);DispatchMessageW(&msg);}
            }

            for (h,action) in ACTIONS.with(|v|v.take()){
                match action{
                    Action::Destroy=>{if pending_grab.is_some_and(|(w,_)|w==h){pending_grab=None;}if state.manages(h)||state.drag.is_some_and(|(w,_)|w==h){state.forget(h);next=Some(Instant::now());}}
                    Action::Grab(true)=>{
                        // Windows may emit MOVE before restoring a maximised title bar.
                        let mut owner=0;
                        GetWindowThreadProcessId(h,&mut owner);
                        pending_grab=(IsZoomed(h)!=0 && owner!=0).then_some((h,owner));
                        state.begin(h);waiting=None;
                    },
                    Action::Grab(false) if state.drag.is_some_and(|(win,_)|win==h)=>{
                        pending_grab=None;
                        if let Some(master)=state.end(){
                            let _=std::fs::write(root.join("layout.mode"),if master{"Master"}else{"Dwindle"});
                        }
                        waiting=None;
                        next=Some(Instant::now());
                    }
                    Action::Grab(false)=>{pending_grab=None;},
                    Action::Minimize(entering)=>{
                        // Native minimize and restore events can precede the new IsIconic state.
                        // Reflow neighbours immediately, then verify once after the compositor settles.
                        let at=Instant::now();
                        state.minimize(h,entering,at);
                        next=Some(at);
                        native_check=Some(at+tiles::NATIVE_SETTLE);
                    }
                }
            }
            if let Some((h,owner))=pending_grab{
                let mut id=0;
                GetWindowThreadProcessId(h,&mut id);
                if owner!=id || IsIconic(h)!=0{pending_grab=None;}
                else if native::normal(h){
                    state.begin(h);
                    if state.drag.is_some(){waiting=None;pending_grab=None;}
                }
            }
            let current=GetForegroundWindow();
            let mut dirty=DIRTY.with(|v|v.take());
            if current!=active{dirty.insert(active);dirty.insert(current);active=current;}
            if enabled.tiling && next.is_none() && dirty.iter().any(|&h|state.manages(h)&&!state.animating(h)){
                next=Some(Instant::now()+Duration::from_millis(16));
            }
            if let Some(style)=look{
                for h in dirty{
                    borders.retarget(h,active,style);
                    if style.shadow>0{shadows.sync(h,style.shadow);}
                }
            }
        }
        for h in hooks{UnhookWinEvent(h);}
        release_keys(&mut keys,&mut mode_key);
        drop(tint);
        drop(shadows);
        borders.reset();
        if !stop_event.is_null(){CloseHandle(stop_event);}
        if !changed_event.is_null(){CloseHandle(changed_event);}
        CloseHandle(parent);
    }
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn independent_components(){
        for (code,borders,tiling) in [(b'0',false,false),(b'1',true,false),(b'2',false,true),(b'3',true,true)]{
            assert_eq!(Components::decode(&[code]),Some(Components{borders,tiling}));
        }
        assert_eq!(Components::decode(b"3"),Some(Components::LEGACY));
        for data in [b"".as_slice(),b"4",b"12",b"-1",b"3\n"]{
            assert_eq!(Components::decode(data),None);
        }
        let absent=std::env::temp_dir().join(format!("WinRustSmooth-test-{}-missing",std::process::id()));
        assert_eq!(Components::read(&absent,Components::default()),Components::LEGACY);
    }
    #[test]fn palette_defaults(){assert_eq!(palette(DEFAULT).unwrap().1,DWMWA_COLOR_NONE);}
    #[test]fn bgr(){assert_eq!(hex_to_colorref("#112233"),0x332211);}
}
