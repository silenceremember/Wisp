//! Event-driven monitor-local Dwindle. Geometry and split resizing come from WinRust's tiler.
use super::*;
use layout::{Rect,Mode,Dir};
use std::collections::HashMap;
use std::ptr::null_mut;
use std::time::{Duration,Instant};
use smooth_motion::{Motion,Spring};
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
unsafe fn corner(h:HWND)->Option<i32>{
    let mut c=0i32;
    (DwmGetWindowAttribute(h,DWMWA_WINDOW_CORNER_PREFERENCE as u32,(&mut c as *mut i32).cast(),4)>=0).then_some(c)
}
unsafe fn set_corner(h:HWND,c:i32)->bool{
    DwmSetWindowAttribute(h,DWMWA_WINDOW_CORNER_PREFERENCE as u32,(&c as *const i32).cast(),4)>=0
}

/// Submit one layout frame together, without taking focus or rearranging the Z order.
unsafe fn place(frame:&[(HWND,Rect)]){
    if frame.is_empty(){return;}
    let flags=SWP_NOACTIVATE|SWP_NOZORDER|SWP_ASYNCWINDOWPOS|SWP_NOOWNERZORDER;
    if frame.len()>1 {
        let mut batch=BeginDeferWindowPos(frame.len() as i32);
        for &(h,[x,y,w,t]) in frame{
            if batch.is_null(){break;}
            batch=DeferWindowPos(batch,h,null_mut(),x,y,w,t,flags);
        }
        if !batch.is_null() && EndDeferWindowPos(batch)!=0{return;}
    }
    // A closing window invalidates the batch. Still place the other windows.
    for &(h,[x,y,w,t]) in frame{
        if IsWindow(h)!=0 && IsZoomed(h)==0 && IsIconic(h)==0 {
            SetWindowPos(h,null_mut(),x,y,w,t,flags);
        }
    }
}

#[derive(Default)]
struct Group{ratio:i32,shares:layout::Shares,cuts:Vec<layout::Cut>}
struct Transition{
    edge:Rect,pid:u32,from:Rect,to:Rect,sent:Rect,start:Instant,
    spring:Option<Spring>,velocity:[f32;4],
}
impl Transition{
    fn new(from:Rect,to:Rect,edge:Rect,pid:u32,start:Instant,spring:Option<Spring>,previous:Option<&Self>)->Self{
        // On interruption preserve velocity towards the new slot. A reversed divider must
        // stop immediately rather than throwing a window across the neighbour's gutter.
        let mut velocity=[0.;4];
        if let (Some(s),Some(prev))=(spring,previous.filter(|p|p.pid==pid)){
            let (_,v)=prev.sample(start);
            for i in 0..4{
                let dist=(to[i]-from[i])as f32;
                if dist*v[i]>0.{velocity[i]=v[i].signum()*v[i].abs().min(s.omega*dist.abs());}
            }
        }
        Self{edge,pid,from,to,sent:from,start,spring,velocity}
    }
    fn sample(&self,now:Instant)->(Rect,[f32;4]){
        let Some(s)=self.spring else{return (self.to,[0.;4]);};
        let t=now.saturating_duration_since(self.start).as_secs_f32();
        let mut v=[0.;4];
        let frame=std::array::from_fn(|i|{
            let (a,b)=(self.from[i],self.to[i]);
            if a==b{return b;}
            let (value,speed)=s.sample(a as f32,self.velocity[i],b as f32,t);
            // Smooth's spring can bounce. Stop each real edge on its first arrival.
            let px=(value.round() as i32).clamp(a.min(b),a.max(b));
            if px!=b{v[i]=speed;}
            px
        });
        (frame,v)
    }
}
#[derive(Default)]
pub struct Tiles{
    transitions:HashMap<HWND,Transition>,motion:Motion,pending:Vec<(HWND,Rect)>,
    order:Vec<(HWND,u32)>, groups:HashMap<isize,Group>, last:HashMap<HWND,Rect>, mins:HashMap<HWND,[i32;2]>,
    submitted:HashMap<HWND,Instant>,
    corners:HashMap<HWND,(u32,i32)>,
    pub master:bool,pub drag:Option<(HWND,Rect)>,drag_start:Option<Rect>,
}
impl Tiles{
    pub unsafe fn restore_corners(&mut self,open:&[HWND]){
        self.corners.retain(|&h,&mut (id,before)|{
            if pid(h)!=id{return false;}
            if open.contains(&h){return true;}
            if corner(h)==Some(DWMWCP_ROUND){set_corner(h,before);}
            false
        });
    }
    pub fn count(&self)->usize{self.last.len()}
    pub fn moving(&self)->bool{!self.transitions.is_empty()}
    pub fn set_motion(&mut self,motion:Motion){
        self.motion=motion;
        if motion.reduced{for t in self.transitions.values_mut(){t.spring=None;}}
    }
    pub unsafe fn advance(&mut self){
        let now=Instant::now();
        self.pending.clear();
        self.transitions.retain(|&h,t|{
            if pid(h)!=t.pid||!candidate(h){return false;}
            let (r,_)=t.sample(now);
            if r!=t.sent{
                let raw:Rect=std::array::from_fn(|i|r[i]+t.edge[i]);
                let [w,height]=size(raw);
                if w>60 && height>45 {self.pending.push((h,[raw[0],raw[1],w,height]));}
                t.sent=r;
            }
            if r==t.to{self.submitted.insert(h,now);}
            r!=t.to
        });
        place(&self.pending);
    }
    unsafe fn slide(&mut self,h:HWND,r:Rect,start:Instant){
        if self.transitions.get(&h).is_some_and(|t|t.to==r){return;}
        let Some((f,raw))=frame(h) else{return;};
        let edge=margin(f,raw);
        let prev=self.transitions.remove(&h);
        if f==r{return;}
        if self.submitted.get(&h).is_some_and(|last|start.saturating_duration_since(*last)<Duration::from_millis(74)){
            // SetWindowPos is asynchronous. Give DWM time to publish the final visible bounds.
            return;
        }
        if self.mins.get(&h).is_some_and(|m|(m[0]>size(r)[0]||m[1]>size(r)[1])&&f[0]==r[0]&&f[1]==r[1]){return;}
        let spring=if (0..4).all(|i|(f[i]-r[i]).abs()<=2){None}else{self.motion.follow()};
        self.transitions.insert(h,Transition::new(f,r,edge,pid(h),start,spring,prev.as_ref()));
    }

    pub fn toggle(&mut self){
        self.master=!self.master;
        self.groups.clear(); self.mins.clear();
    }
    pub unsafe fn begin(&mut self,h:HWND){
        if let Some(&r)=self.last.get(&h){
            self.transitions.remove(&h);
            self.submitted.remove(&h);
            self.drag_start=frame(h).map(|f|f.0);
            self.drag=Some((h,r));
        }
    }
    /// Use exactly the same target for the focus preview and the eventual drop.
    pub unsafe fn swap_target(&self)->Option<HWND>{
        let (h,was)=self.drag?;
        let (now,_)=frame(h)?;
        let start=self.drag_start.unwrap_or(was);
        if now==start || size(now)!=size(start) || !candidate(h){return None;}
        let mut pt=POINT::default();
        if GetCursorPos(&mut pt)==0{return None;}
        self.order.iter().find_map(|&(other,id)|{
            if other==h || !self.last.get(&other).is_some_and(|r|inside(*r,pt.x,pt.y)){return None;}
            (pid(other)==id && candidate(other)).then_some(other)
        })
    }
    pub unsafe fn end(&mut self){
        let target=self.swap_target();
        let Some((h,was))=self.drag.take() else{return;};
        let start=self.drag_start.take().unwrap_or(was);
        if !candidate(h){return;}
        let Some((now,_))=frame(h) else{return;};
        let Some((m,_,_,_))=monitor(h) else{return;};
        if size(start)!=size(now){
            let g=self.groups.entry(m).or_default();
            for (node,pct) in layout::resized(&g.cuts,was,now){
                if node==0{g.ratio=pct;}else if node<16{g.shares[node]=pct as u8;}
            }
        }else if let Some(to)=target{
            if let (Some(i),Some(j))=(self.order.iter().position(|w|w.0==h),self.order.iter().position(|w|w.0==to)){self.order.swap(i,j);}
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
        if let Some((h,_))=self.drag{
            if candidate(h){return false;}
            self.drag=None;self.drag_start=None;
        }
        let mut open=Vec::<HWND>::new();
        EnumWindows(Some(enumerate),(&mut open as *mut Vec<HWND>) as isize);
        self.restore_corners(&open);
        // Preserve each slot while Windows animates or hides its owner, but never tile those handles.
        self.order.retain(|&(h,id)|IsWindow(h)!=0 && pid(h)==id);
        self.mins.retain(|h,_|open.contains(h));
        self.submitted.retain(|h,_|open.contains(h));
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
        let start=Instant::now();
        for(m,wins) in by_screen {
            let Some((_,_,work,gap))=monitor(wins[0]) else{continue;};
            let g=self.groups.entry(m).or_default();
            if settle && !membership_changed{
                for &h in &wins {
                    if self.transitions.contains_key(&h){retry=true;continue;}
                    if let (Some(&r),Some((f,_)))=(self.last.get(&h),frame(h)){
                        if (f[0]-r[0]).abs()>3 || (f[1]-r[1]).abs()>3 {continue;}
                        let (a,b)=(size(f),size(r));
                        let min=self.mins.entry(h).or_insert([0,0]);
                        for i in 0..2{if a[i]>b[i]+3 && a[i]<size(work)[i]-2 {min[i]=a[i];}}
                    }
                }
            }
            let mins=wins.iter().map(|h|self.mins.get(h).map(|m|[m[0].max(110),m[1].max(70)]).unwrap_or([110,70])).collect::<Vec<_>>();
            g.cuts.clear();
            let rects=layout::tile(if self.master{Mode::Master}else{Mode::Dwindle},work,&mins,gap,if g.ratio==0{50}else{g.ratio},&g.shares,&mut g.cuts);
            for (&h,r) in wins.iter().zip(rects){
                if size(r)[0]<110 || size(r)[1]<70 {continue;}
                if self.last.insert(h,r)!=Some(r){
                    self.submitted.remove(&h);
                    if let Some(before)=corner(h){
                        if before!=DWMWCP_ROUND && set_corner(h,DWMWCP_ROUND){
                            self.corners.insert(h,(pid(h),before));
                        }
                    }
                    retry=true;
                }
                self.slide(h,r,start);
            }
        }
        retry
    }
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn smooth_follow_springs_stop_at_the_exact_slot(){
        use smooth_motion::{Speed,Style};
        let a=[-1820,44,-995,764];let b=[-1340,14,-12,985];
        let now=Instant::now();
        for style in [Style::Calm,Style::Springy]{
            for speed in [Speed::Relaxed,Speed::Normal,Speed::Snappy]{
                let spring=Motion{style,speed,reduced:false}.follow();
                let tr=Transition::new(a,b,[0;4],1,now,spring,None);
                let mut last=a;
                assert_eq!(tr.sample(now).0,a);
                for i in 1..150{
                    let c=tr.sample(now+Duration::from_millis(i*6)).0;
                    for k in 0..4{assert!((last[k].min(b[k])..=last[k].max(b[k])).contains(&c[k]));}
                    last=c;
                    if c==b{break;}
                }
                assert_eq!(last,b);
            }
        }
    }
    #[test]fn reduced_motion_lands_without_an_extra_frame(){
        let a=[20,20,400,500];let b=[40,10,800,600];
        let now=Instant::now();
        let tr=Transition::new(a,b,[0;4],1,now,None,None);
        assert_eq!(tr.sample(now),(b,[0.;4]));
    }
    #[test]fn retarget_preserves_heading_but_never_reverses_into_a_neighbour(){
        let a=[12,12,701,701];let b=[400,12,1200,701];
        let now=Instant::now();
        let spring=Motion::default().follow();
        let first=Transition::new(a,b,[0;4],1,now,spring,None);
        let at=now+Duration::from_millis(42);
        let (from,v)=first.sample(at);
        let next=Transition::new(from,[40,12,1390,701],[0;4],1,at,spring,Some(&first));
        assert_eq!(next.sample(at).0,from);
        assert_eq!(next.velocity[0],0.);
        assert_eq!(next.velocity[2],v[2]);
        assert!(next.velocity[2]>0.);
    }
    #[test]fn animated_neighbours_share_a_divider_at_every_frame(){
        let now=Instant::now();
        let spring=Motion::default().follow();
        let left=Transition::new([12,12,620,810],[12,12,977,810],[0;4],1,now,spring,None);
        let right=Transition::new([632,12,1908,810],[989,12,1908,810],[0;4],2,now,spring,None);
        for i in 0..60{
            let at=now+Duration::from_millis(i*7);
            assert_eq!(right.sample(at).0[0]-left.sample(at).0[2],12);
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
