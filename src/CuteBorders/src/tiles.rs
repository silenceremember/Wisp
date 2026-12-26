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
    Some((m as isize,rect(mi.rcMonitor),rect(mi.rcWork),GAP))
}
// This process is per-monitor DPI aware. Work area, DWM bounds and gaps are all physical pixels.
const GAP:i32=12;
fn native(rect:Rect,screen:Rect,zoomed:bool,iconic:bool)->bool{
    iconic||zoomed||(rect[0]<=screen[0]&&rect[1]<=screen[1]&&rect[2]>=screen[2]&&rect[3]>=screen[3])
}
unsafe fn candidate(h:HWND)->bool{
    if IsIconic(h)!=0||IsZoomed(h)!=0||IsWindowVisible(h)==0||IsHungAppWindow(h)!=0||!GetWindow(h,GW_OWNER).is_null(){return false;}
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
    if native(f,screen,IsZoomed(h)!=0,IsIconic(h)!=0){return false;}
    style&WS_CAPTION==WS_CAPTION && size(f).iter().all(|&x|x>0)
}
unsafe extern "system" fn enumerate(h:HWND,p:isize)->i32{
    if candidate(h){(*(p as *mut Vec<HWND>)).push(h);}
    1
}
fn margin(f:Rect,o:Rect)->Rect{
    std::array::from_fn(|i|if i<2{(o[i]-f[i]).clamp(-24,0)}else{(o[i]-f[i]).clamp(0,24)})
}
unsafe fn put(h:HWND,r:Rect,edge:Rect){
    if IsZoomed(h)!=0||IsIconic(h)!=0{return;}
    let rounded=DWMWCP_ROUND;
    let mut existing=0i32;
    DwmGetWindowAttribute(h,DWMWA_WINDOW_CORNER_PREFERENCE as u32,(&mut existing as *mut i32).cast(),4);
    if existing!=rounded{DwmSetWindowAttribute(h,DWMWA_WINDOW_CORNER_PREFERENCE as u32,(&rounded as *const i32).cast(),4);}
    let mut a=r;
    for i in 0..4{a[i]+=edge[i];}
    let [w,t]=size(a);
    if w>60&&t>45{SetWindowPos(h,null_mut(),a[0],a[1],w,t,SWP_NOACTIVATE|SWP_NOZORDER|SWP_ASYNCWINDOWPOS|SWP_NOOWNERZORDER);}
}
#[derive(Default)]
struct Group{ratio:i32,shares:layout::Shares,cuts:Vec<layout::Cut>}
struct Transition{edge:Rect,pid:u32,from:Rect,to:Rect,start:std::time::Instant}
fn tween(a:Rect,b:Rect,t:f32)->Rect{
    let u=t.clamp(0.,1.);
    let k=1.-(1.-u).powi(3)*(1.+2.1*u);
    std::array::from_fn(|i|a[i]+((b[i]-a[i]) as f32*k).round() as i32)
}
#[derive(Default)]
pub struct Tiles{
    transitions:HashMap<HWND,Transition>,
    order:Vec<(HWND,u32)>, groups:HashMap<isize,Group>, last:HashMap<HWND,Rect>, mins:HashMap<HWND,[i32;2]>,
    pub master:bool,pub drag:Option<(HWND,Rect)>,
}
impl Tiles{
    pub fn count(&self)->usize{self.last.len()}
    pub fn moving(&self)->bool{!self.transitions.is_empty()}
    pub unsafe fn advance(&mut self){
        let now=std::time::Instant::now();
        self.transitions.retain(|&h,t|{
            if IsWindow(h)==0||IsIconic(h)!=0||IsZoomed(h)!=0||!candidate(h)||pid(h)!=t.pid{return false;}
            let u=(now-t.start).as_secs_f32()/0.205;
            let r=tween(t.from,t.to,u);
            put(h,r,t.edge);
            u<1.
        });
    }
    unsafe fn slide(&mut self,h:HWND,r:Rect){
        if self.transitions.get(&h).is_some_and(|t|t.to==r){return;}
        let Some((f,raw))=frame(h) else{return;};
        let edge=margin(f,raw);
        if (0..4).all(|i|(f[i]-r[i]).abs()<=2){self.transitions.remove(&h);if r!=f{put(h,r,edge);}return;}
        if self.mins.get(&h).is_some_and(|m|(m[0]>size(r)[0]||m[1]>size(r)[1])&&f[0]==r[0]&&f[1]==r[1]){return;}
        self.transitions.insert(h,Transition{edge,pid:pid(h),from:f,to:r,start:std::time::Instant::now()});
    }

    pub fn toggle(&mut self){
        self.master=!self.master;
        self.groups.clear(); self.mins.clear();
    }
    pub unsafe fn begin(&mut self,h:HWND){
        self.transitions.remove(&h);if let Some(&r)=self.last.get(&h){self.drag=Some((h,r));}
    }
    pub unsafe fn end(&mut self){
        let Some((h,was))=self.drag.take() else{return;};
        let Some((now,_))=frame(h) else{return;};
        let Some((m,_,_,_))=monitor(h) else{return;};
        let g=self.groups.entry(m).or_default();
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
        if key==4 && IsZoomed(h)!=0 && self.order.iter().any(|&(w,id)|w==h&&pid(h)==id){
            PostMessageW(h,WM_SYSCOMMAND,SC_RESTORE as usize,0);
            return;
        }
        if !candidate(h){return;}
        if key==2 || key==4{
            self.transitions.remove(&h);
            let command=if key==2{SC_MAXIMIZE}else{SC_MINIMIZE};
            PostMessageW(h,WM_SYSCOMMAND,command as usize,0);
            return;
        }
        let Some((m,_,_,_))=monitor(h) else{return;};
        let pairs:Vec<_>=self.order.iter().enumerate().filter_map(|(i,&(w,_))|{
            if monitor(w)?.0!=m{return None;} Some((i,*self.last.get(&w)?))
        }).collect();
        let Some(ix)=pairs.iter().position(|p|self.order[p.0].0==h) else{return;};
        let dir=match key{1=>Dir::Left,3=>Dir::Right,6=>Dir::Up,8=>Dir::Down,5=>Dir::Left,_=>Dir::Right};
        if let Some(j)=layout::neighbor(&pairs.iter().map(|p|p.1).collect::<Vec<_>>(),ix,dir){
            if key>4{self.order.swap(pairs[ix].0,pairs[j].0);}else{SetForegroundWindow(self.order[pairs[j].0].0);}
        }
    }
    pub unsafe fn sync(&mut self,settle:bool)->bool{
        if self.drag.is_some(){return false;}
        let mut open=Vec::<HWND>::new();
        EnumWindows(Some(enumerate),(&mut open as *mut Vec<HWND>) as isize);
        // Preserve each slot while Windows animates or hides its owner, but never tile those handles.
        self.order.retain(|&(h,id)|IsWindow(h)!=0 && pid(h)==id);
        self.mins.retain(|h,_|open.contains(h));
        let membership_changed=open.len()!=self.last.len()||open.iter().any(|h|!self.last.contains_key(h));
        self.last.retain(|h,_|open.contains(h));
        self.transitions.retain(|h,_|open.contains(h));
        let mut by_screen:HashMap<isize,Vec<HWND>>=HashMap::new();
        let mut retry=false;
        for &h in &open {
            if !self.order.iter().any(|w|w.0==h){self.order.push((h,pid(h)));}
        }
        for &(h,_) in &self.order{
            if !open.contains(&h){continue;}
            let Some((m,_,_,_))=monitor(h) else{continue;};
            by_screen.entry(m).or_default().push(h);
        }
        for(m,wins) in by_screen {
            let Some((_,_,work,gap))=monitor(wins[0]) else{continue;};
            let g=self.groups.entry(m).or_default();
            if settle && !membership_changed && self.transitions.is_empty(){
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
            let rects=layout::tile(if self.master{Mode::Master}else{Mode::Dwindle},work,&mins,gap,if g.ratio==0{50}else{g.ratio},&g.shares,&mut g.cuts);
            for (&h,r) in wins.iter().zip(rects){
                if size(r)[0]<110 || size(r)[1]<70 {continue;}
                if self.last.insert(h,r)!=Some(r){retry=true;}
                self.slide(h,r);
            }
        }
        retry
    }
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn easing_finishes_exactly(){
        let a=[-1820,44,-995,764];let b=[-1340,14,-12,985];
        assert_eq!(tween(a,b,0.),a);assert_eq!(tween(a,b,1.01),b);
        for i in 0..100{
            let c=tween(a,b,i as f32/100.);
            for k in 0..4{assert!((a[k].min(b[k])..=a[k].max(b[k])).contains(&c[k]));}
        }
    }
    #[test]fn native_states_are_excluded(){
        let m=[-1920,0,0,1080];
        let w=[-1920,0,0,1026];
        assert!(native(m,m,false,false));
        assert!(native(w,m,true,false));
        assert!(native(w,m,false,true));
        assert!(!native(w,m,false,false));
    }
    #[test]fn gaps_are_counted_once(){
        for scale in [1.,1.25,1.5,2.]{
            for mode in [Mode::Master,Mode::Dwindle]{
                let edge=1080-(54.0_f32*scale).round()as i32;
                for count in 1..6{
                    let r=layout::tile(mode,[-1920,0,0,edge],&vec![[0,0];count],GAP,50,&[0;16],&mut vec![]);
                    assert_eq!(r.iter().map(|b|b[3]).max(),Some(edge-12));
                    assert_eq!(r.iter().map(|b|b[0]).min(),Some(-1908));
                    assert_eq!(r.iter().map(|b|b[1]).min(),Some(12));
                    assert_eq!(r.iter().map(|b|b[2]).max(),Some(-12));
                    if count>1{assert_eq!(r[1][0]-r[0][2],12);}
                }
            }
        }
    }
}
