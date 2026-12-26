//! Event-driven monitor-local Dwindle. Geometry and split resizing come from WinRust's tiler.
use super::*;
use layout::{Rect,Mode,Dir};
use std::collections::HashMap;
use std::ptr::null_mut;
fn rect(r:RECT)->Rect{[r.left,r.top,r.right,r.bottom]}
fn size(r:Rect)->[i32;2]{[r[2]-r[0],r[3]-r[1]]}
fn inside(r:Rect,x:i32,y:i32)->bool{x>=r[0]&&x<r[2]&&y>=r[1]&&y<r[3]}
unsafe fn pid(h:HWND)->u32{let mut p=0;GetWindowThreadProcessId(h,&mut p);p}
unsafe fn frame(h:HWND)->Option<(Rect,Rect)>{
    let(mut raw,mut f)=(RECT::default(),RECT::default());
    if GetWindowRect(h,&mut raw)==0{return None;}
    if DwmGetWindowAttribute(h,DWMWA_EXTENDED_FRAME_BOUNDS as u32,(&mut f as *mut RECT).cast(),16)!=0{f=raw;}
    Some((rect(f),rect(raw)))
}
unsafe fn monitor(h:HWND)->Option<(isize,Rect,Rect,i32)>{
    let m=MonitorFromWindow(h,MONITOR_DEFAULTTONEAREST);
    let mut mi=MONITORINFO::default();mi.cbSize=std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(m,&mut mi)==0{return None;}
    let(mut x,mut y)=(96,96);
    GetDpiForMonitor(m,MDT_EFFECTIVE_DPI,&mut x,&mut y);
    Some((m as isize,rect(mi.rcMonitor),rect(mi.rcWork),((x*12+48)/96) as i32))
}
fn area(screen:Rect,work:Rect,g:i32)->Rect{
    // Smooth already reserves an outer margin on all four edges, plus its bar.
    let reserved=if work[0]-screen[0]==g && screen[2]-work[2]==g && work[1]-screen[1]>=g && screen[3]-work[3]>=g{g}else{0};
    [work[0]-reserved,work[1]-reserved,work[2]+reserved,work[3]+reserved]
}
unsafe fn candidate(h:HWND)->bool{
    if IsIconic(h)!=0||IsWindowVisible(h)==0||IsHungAppWindow(h)!=0||!GetWindow(h,GW_OWNER).is_null(){return false;}
    let style=GetWindowLongW(h,GWL_STYLE) as u32;
    let ext=GetWindowLongW(h,GWL_EXSTYLE) as u32;
    if style&WS_CHILD!=0 || style&WS_THICKFRAME==0 || style&WS_MAXIMIZEBOX==0 ||
       ext&(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE|WS_EX_TOPMOST)!=0 || GetWindowTextLengthW(h)==0{return false;}
    let mut name=[0u16;80];
    let n=GetClassNameW(h,name.as_mut_ptr(),80);
    let class=String::from_utf16_lossy(&name[..n.max(0) as usize]);
    if class.starts_with("SmoothShell")||matches!(class.as_str(),"Progman"|"WorkerW"|"#32770"|"Shell_TrayWnd"|"Windows.UI.Core.CoreWindow"|"WinRust"|"rs_launcher"){return false;}
    let mut off=0u32;
    DwmGetWindowAttribute(h,DWMWA_CLOAKED as u32,(&mut off as *mut u32).cast(),4);
    if off!=0{return false;}
    let Some((_,screen,_,_))=monitor(h) else{return false;};
    let Some((f,_))=frame(h) else{return false;};
    let covers=f[0]<=screen[0]&&f[1]<=screen[1]&&f[2]>=screen[2]&&f[3]>=screen[3];
    if covers && (IsZoomed(h)==0 || style&WS_CAPTION!=WS_CAPTION){return false;}
    style&WS_CAPTION==WS_CAPTION && size(f).iter().all(|&x|x>0)
}
unsafe extern "system" fn enumerate(h:HWND,p:isize)->i32{
    if candidate(h){(*(p as *mut Vec<HWND>)).push(h);}
    1
}
unsafe fn put(h:HWND,r:Rect){
    let Some((f,o))=frame(h) else{return;};
    let rounded=DWMWCP_ROUND;
    let mut existing=0i32;
    DwmGetWindowAttribute(h,DWMWA_WINDOW_CORNER_PREFERENCE as u32,(&mut existing as *mut i32).cast(),4);
    if existing!=rounded{DwmSetWindowAttribute(h,DWMWA_WINDOW_CORNER_PREFERENCE as u32,(&rounded as *const i32).cast(),4);}
    if (0..4).all(|i|(f[i]-r[i]).abs()<=1){return;}
    let mut a=r;
    for i in 0..4{a[i]+=if i<2{(o[i]-f[i]).clamp(-42,0)}else{(o[i]-f[i]).clamp(0,42)};}
    let [w,t]=size(a);
    if w>60&&t>45{SetWindowPos(h,null_mut(),a[0],a[1],w,t,SWP_NOACTIVATE|SWP_NOZORDER|SWP_ASYNCWINDOWPOS|SWP_NOOWNERZORDER);}
}
#[derive(Default)]
struct Group{ratio:i32,shares:layout::Shares,cuts:Vec<layout::Cut>,focus:Option<HWND>}
#[derive(Default)]
pub struct Tiles{
    order:Vec<(HWND,u32)>, groups:HashMap<isize,Group>, last:HashMap<HWND,Rect>, mins:HashMap<HWND,[i32;2]>,
    pub master:bool,foreground:HWND,pub drag:Option<(HWND,Rect)>, waiting:HashSet<HWND>, ready:bool,
}
impl Tiles{
    pub fn count(&self)->usize{self.order.len()}
    pub unsafe fn highlight(&self,g:&mut glass::Glass,tint:u32){
        let h=GetForegroundWindow();
        if !self.order.iter().any(|&(w,_)|w==h)||!candidate(h)||IsZoomed(h)!=0||tint==DWMWA_COLOR_NONE{g.hide();return;}
        let Some((mut r,_))=frame(h)else{g.hide();return;};
        let mut landing=false;
        if self.drag.is_some(){
            let mut p=POINT::default();GetCursorPos(&mut p);
            if let Some(dest)=self.last.iter().find(|&(&w,&rect)|h!=w&&inside(rect,p.x,p.y)){
                r=*dest.1;landing=true;
            }
        }
        g.update(h,r,GetDpiForWindow(h).max(96),if tint==DWMWA_COLOR_DEFAULT{0xf7c9b4}else{tint},landing);
    }
    pub fn toggle(&mut self){
        self.master=!self.master;
        self.groups.clear(); self.mins.clear();
    }
    pub unsafe fn begin(&mut self,h:HWND){
        if let Some(&r)=self.last.get(&h){self.drag=Some((h,r));}
    }
    pub unsafe fn end(&mut self){
        let Some((h,was))=self.drag.take() else{return;};
        let Some((now,_))=frame(h) else{return;};
        let Some((m,_,_,_))=monitor(h) else{return;};
        let g=self.groups.entry(m).or_default();
        g.focus=None;
        if size(was)!=size(now){
            for (node,pct) in layout::resized(&g.cuts,was,now){
                if node==0{g.ratio=pct;}else if node<16{g.shares[node]=pct as u8;}
            }
        }else{
            let mut pt=POINT::default();GetCursorPos(&mut pt);
            let to=self.order.iter().position(|&(other,_)|other!=h&&self.last.get(&other).is_some_and(|r|inside(*r,pt.x,pt.y)));
            if let (Some(i),Some(j))=(self.order.iter().position(|w|w.0==h),to){self.order.swap(i,j);}
        }
    }
    pub unsafe fn key(&mut self,key:usize){
        let h=GetForegroundWindow();
        if !candidate(h){return;}
        let Some((m,_,_,_))=monitor(h) else{return;};
        let g=self.groups.entry(m).or_default();
        if key==2{g.focus=if g.focus==Some(h){None}else{Some(h)};return;}
        if key==4{if g.focus.take().is_none(){ShowWindowAsync(h,SW_MINIMIZE);}return;}
        let pairs:Vec<_>=self.order.iter().enumerate().filter_map(|(i,&(w,_))|{
            if monitor(w)?.0!=m{return None;} Some((i,*self.last.get(&w)?))
        }).collect();
        let Some(ix)=pairs.iter().position(|p|self.order[p.0].0==h) else{return;};
        let dir=match key{1=>Dir::Left,3=>Dir::Right,6=>Dir::Up,8=>Dir::Down,5=>Dir::Left,_=>Dir::Right};
        if let Some(j)=layout::neighbor(&pairs.iter().map(|p|p.1).collect::<Vec<_>>(),ix,dir){
            g.focus=None;
            if key>4{self.order.swap(pairs[ix].0,pairs[j].0);}else{SetForegroundWindow(self.order[pairs[j].0].0);}
        }
    }
    pub unsafe fn sync(&mut self,settle:bool)->bool{
        if self.drag.is_some(){return false;}
        let mut open=Vec::<HWND>::new();
        EnumWindows(Some(enumerate),(&mut open as *mut Vec<HWND>) as isize);
        let fg=GetForegroundWindow();
        let changed=self.foreground!=fg;self.foreground=fg;
        self.order.retain(|&(h,id)|open.contains(&h)&&pid(h)==id);
        self.waiting.retain(|h|open.contains(h));
        self.mins.retain(|h,_|open.contains(h));
        self.last.retain(|h,_|open.contains(h));
        let mut by_screen:HashMap<isize,Vec<HWND>>=HashMap::new();
        let mut retry=false;
        for h in open{
            let Some((m,_,_,_))=monitor(h) else{continue;};
            let g=self.groups.entry(m).or_default();
            let known=self.order.iter().any(|w|w.0==h);
            if !known{self.order.push((h,pid(h)));g.focus=None;}
            if IsZoomed(h)!=0{
                if self.waiting.insert(h){
                    if known&&self.ready {g.focus=if g.focus==Some(h){None}else{Some(h)};}
                    ShowWindowAsync(h,SW_RESTORE);
                    retry=true;
                }
                continue;
            }
            self.waiting.remove(&h);
        }
        for &(h,_) in &self.order{
            let Some((m,_,_,_))=monitor(h) else{continue;};
            if !self.waiting.contains(&h){by_screen.entry(m).or_default().push(h);}
        }
        self.ready=true;
        for(m,wins) in by_screen {
            let Some((_,screen,work,gap))=monitor(wins[0]) else{continue;};
            let g=self.groups.entry(m).or_default();
            if g.focus.is_some_and(|h|self.waiting.contains(&h)){continue;}
            if g.focus.is_some_and(|x| !wins.contains(&x)||(changed&&fg!=x&&wins.contains(&fg))) {g.focus=None;}
            if let Some(h)=g.focus {put(h,work);continue;}
            if settle && !self.waiting.iter().any(|&w|monitor(w).is_some_and(|b|b.0==m)) {
                for &h in &wins {
                    if let (Some(&r),Some((f,_)))=(self.last.get(&h),frame(h)){
                        let (a,b)=(size(f),size(r));
                        let min=self.mins.entry(h).or_insert([0,0]);
                        for i in 0..2{if a[i]>b[i]+3 && a[i]<size(work)[i]-2 {min[i]=a[i];}}
                    }
                }
            }
            let mins=wins.iter().map(|h|self.mins.get(h).copied().unwrap_or([0,0])).collect::<Vec<_>>();
            g.cuts.clear();
            let rects=layout::tile(if self.master{Mode::Master}else{Mode::Dwindle},area(screen,work,gap),&mins,gap,if g.ratio==0{50}else{g.ratio},&g.shares,&mut g.cuts);
            for (&h,r) in wins.iter().zip(rects){
                if size(r)[0]<110 || size(r)[1]<70 {continue;}
                if self.last.insert(h,r)!=Some(r){retry=true;}
                put(h,r);
            }
        }
        retry
    }
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn gaps_are_counted_once(){
        for g in [12,15,18,24]{
            let m=[-1920,0,0,1080];
            let a=area(m,[-1920+g,g,-g,1080-64-g],g);
            let r=layout::tile(Mode::Dwindle,a,&[[0,0];3],g,50,&[0;16],&mut vec![]);
            assert_eq!(r[0],[-1920+g,g,-960-g/2-(g%2),1080-64-g]);
            assert_eq!(r[1][0]-r[0][2],g);assert_eq!(r[2][1]-r[1][3],g);
        }
    }
}
