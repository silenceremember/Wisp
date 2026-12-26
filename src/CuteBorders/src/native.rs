//! Native shell state is shared by tiling, the DWM rim and the shadow.
//! DWM coordinates and the per-monitor work area are physical pixels.
use super::*;

pub(super) fn framed(style:u32)->bool{
    style&WS_CHILD==0 && (style&WS_CAPTION==WS_CAPTION ||
        style&(WS_THICKFRAME|WS_MAXIMIZEBOX)==(WS_THICKFRAME|WS_MAXIMIZEBOX))
}

fn ordinary(style:u32,show:u32,zoomed:bool,iconic:bool)->bool{
    style&(WS_CHILD|WS_MAXIMIZE|WS_MINIMIZE)==0 && !zoomed && !iconic &&
        show!=SW_SHOWMAXIMIZED as u32 && show!=SW_SHOWMINIMIZED as u32 &&
        show!=SW_SHOWMINNOACTIVE as u32 && show!=SW_MINIMIZE as u32
}

// A title-bar double click can change the placement before the visible
// DWM rectangle has caught up. Recheck right before submitting a batch.
pub(super) unsafe fn normal(h:HWND)->bool{
    if h.is_null() || IsWindowVisible(h)==0{return false;}
    let mut p=WINDOWPLACEMENT::default();
    p.length=std::mem::size_of::<WINDOWPLACEMENT>() as u32;
    GetWindowPlacement(h,&mut p)!=0 &&
        ordinary(GetWindowLongW(h,GWL_STYLE) as u32,p.showCmd,IsZoomed(h)!=0,IsIconic(h)!=0)
}

fn covers(b:RECT,screen:RECT)->bool{
    b.left<=screen.left.saturating_add(2) && b.top<=screen.top.saturating_add(2) &&
    b.right>=screen.right.saturating_sub(2) && b.bottom>=screen.bottom.saturating_sub(2)
}

fn fills(b:RECT,screen:RECT,work:RECT)->bool{
    // Some custom title bars maximise to the taskbar-safe area without
    // WS_MAXIMIZE. Compare all four visible edges, never the resize handles.
    covers(b,screen) || (b.left.abs_diff(work.left)<=2 && b.top.abs_diff(work.top)<=2 &&
        b.right.abs_diff(work.right)<=2 && b.bottom.abs_diff(work.bottom)<=2)
}

pub(super) unsafe fn restored(h:HWND)->Option<(HMONITOR,RECT)>{
    if !normal(h){return None;}
    let mut cloaked=0u32;
    DwmGetWindowAttribute(h,DWMWA_CLOAKED as u32,(&mut cloaked as *mut u32).cast(),4);
    if cloaked!=0{return None;}
    let monitor=MonitorFromWindow(h,MONITOR_DEFAULTTONULL);
    let mut info=MONITORINFO::default();
    info.cbSize=std::mem::size_of::<MONITORINFO>() as u32;
    if monitor.is_null() || GetMonitorInfoW(monitor,&mut info)==0{return None;}
    let mut bounds=RECT::default();
    if DwmGetWindowAttribute(h,DWMWA_EXTENDED_FRAME_BOUNDS as u32,(&mut bounds as *mut RECT).cast(),16)<0 ||
       bounds.left>=bounds.right || bounds.top>=bounds.bottom || fills(bounds,info.rcMonitor,info.rcWork){
        return None;
    }
    Some((monitor,bounds))
}

fn arrow(style:u32,up:bool,zoomed:bool)->Option<u32>{
    if !framed(style) || style&WS_CAPTION!=WS_CAPTION || style&WS_MINIMIZE!=0{return None;}
    if zoomed || style&WS_MAXIMIZE!=0{return (!up).then_some(SC_RESTORE);}
    if up{(style&WS_MAXIMIZEBOX!=0).then_some(SC_MAXIMIZE)}
    else{(style&WS_MINIMIZEBOX!=0).then_some(SC_MINIMIZE)}
}

/// Explorer may be absent. Send one normal system command, never a synthetic
/// resize. A maximised window no longer belongs to the active tile list.
pub(super) unsafe fn command(h:HWND,up:bool)->Option<u32>{
    if h.is_null() || IsWindowVisible(h)==0 || IsIconic(h)!=0 || IsHungAppWindow(h)!=0 ||
        GetWindowLongW(h,GWL_EXSTYLE) as u32 & (WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW)!=0{return None;}
    let cmd=arrow(GetWindowLongW(h,GWL_STYLE) as u32,up,IsZoomed(h)!=0)?;
    if cmd!=SC_RESTORE{restored(h)?;}
    Some(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn r(left:i32,top:i32,right:i32,bottom:i32)->RECT{RECT{left,top,right,bottom}}
    #[test]fn any_native_state_signal_stops_a_pending_tile(){
        assert!(ordinary(WS_OVERLAPPEDWINDOW,SW_NORMAL as u32,false,false));
        for state in [WS_MAXIMIZE,WS_MINIMIZE,WS_CHILD]{
            assert!(!ordinary(WS_OVERLAPPEDWINDOW|state,SW_NORMAL as u32,false,false));
        }
        for show in [SW_SHOWMAXIMIZED,SW_SHOWMINIMIZED,SW_MINIMIZE,SW_SHOWMINNOACTIVE]{
            assert!(!ordinary(WS_OVERLAPPEDWINDOW,show as u32,false,false));
        }
        assert!(!ordinary(WS_OVERLAPPEDWINDOW,SW_NORMAL as u32,true,false));
        assert!(!ordinary(WS_OVERLAPPEDWINDOW,SW_NORMAL as u32,false,true));
    }
    #[test]fn client_drawn_maximise_and_fullscreen_leave_twelve_pixel_tiles_alone(){
        let monitor=r(-1920,-200,0,880);
        let work=r(-1920,-200,0,826);
        for b in [monitor,work,r(-1919,-200,0,825),r(-1921,-201,1,881)]{
            assert!(fills(b,monitor,work));
        }
        for b in [r(-1908,-188,-12,814),r(-1920,-200,-960,826),r(-1920,-188,0,826)]{
            assert!(!fills(b,monitor,work));
        }
        let span=r(i32::MIN,-100,i32::MAX,600);
        assert!(covers(span,span));
    }
    #[test]fn arrows_do_not_depend_on_a_previous_tile(){
        assert_eq!(arrow(WS_OVERLAPPEDWINDOW,true,false),Some(SC_MAXIMIZE));
        assert_eq!(arrow(WS_OVERLAPPEDWINDOW,true,true),None);
        assert_eq!(arrow(WS_OVERLAPPEDWINDOW,false,true),Some(SC_RESTORE));
        assert_eq!(arrow(WS_OVERLAPPEDWINDOW,false,false),Some(SC_MINIMIZE));
        assert_eq!(arrow(WS_POPUP,false,true),None);
        assert_eq!(arrow(WS_CAPTION,true,false),None);
    }
}
