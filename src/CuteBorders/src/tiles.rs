//! Event-driven monitor-local Dwindle. Geometry and split resizing come from WinRust's tiler.
use super::*;
use layout::{Rect,Mode,Dir};
use std::collections::HashMap;
use std::ptr::null_mut;
use std::time::{Duration,Instant};
use smooth_motion::{Motion,Spring};
fn rect(r:RECT)->Rect{[r.left,r.top,r.right,r.bottom]}
fn size(r:Rect)->[i32;2]{[r[2].saturating_sub(r[0]),r[3].saturating_sub(r[1])]}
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
// IsIconic and visible bounds may lag the WinEvent. Never animate the actual
// minimize or restore with SetWindowPos: those transitions belong to Windows.
pub const NATIVE_SETTLE:Duration=Duration::from_millis(220);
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
    let class=&name[..n.max(0) as usize];
    if class.iter().copied().take(11).eq("SmoothShell".encode_utf16())
        || ["Progman","WorkerW","#32770","Shell_TrayWnd","Windows.UI.Core.CoreWindow","WinRust","rs_launcher"]
            .iter().any(|s|class.len()==s.len()&&class.iter().copied().eq(s.encode_utf16())){return false;}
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
    std::array::from_fn(|i|if i<2{o[i].saturating_sub(f[i]).clamp(-24,0)}else{o[i].saturating_sub(f[i]).clamp(0,24)})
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
struct Group{ratio:i32,shares:layout::Shares,cuts:Vec<layout::Cut>,members:usize}
impl Group{
    // Use one spring per screen so two sides of a split always move together.
    // The shell's retreat is critically damped when a tile leaves, and its
    // selection spring follows the divider as a tile returns or the user drops it.
    fn reflow(&mut self,members:usize,motion:Motion)->Option<Spring>{
        let old=std::mem::replace(&mut self.members,members);
        if members<old{motion.sink()}else{motion.follow()}
    }
}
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
                let dist=(to[i] as i64-from[i] as i64)as f32;
                if dist*v[i]>0.{velocity[i]=v[i].signum()*v[i].abs().min(s.omega*dist.abs());}
            }
        }
        Self{edge,pid,from,to,sent:from,start,spring,velocity}
    }
    fn sample(&self,now:Instant)->(Rect,[f32;4]){
        let Some(s)=self.spring else{return (self.to,[0.;4]);};
        let t=now.saturating_duration_since(self.start).as_secs_f32();
        // A delayed compositor tick may skip the first crossing completely.
        // Beyond half a spring cycle every edge has already reached its target.
        if s.zeta<1. && t*s.omega*(1.-s.zeta*s.zeta).sqrt()>=std::f32::consts::PI{
            return (self.to,[0.;4]);
        }
        let mut v=[0.;4];
        let frame=std::array::from_fn(|i|{
            let (a,b)=(self.from[i],self.to[i]);
            if a==b{return b;}
            let delta=b as i64-a as i64;
            let (value,speed)=s.sample(0.,self.velocity[i],delta as f32,t);
            // Smooth's spring can bounce. Stop each real edge on its first arrival.
            let px=(a as i64+value.round() as i64).clamp(a.min(b) as i64,a.max(b) as i64) as i32;
            if px!=b{v[i]=speed;}
            px
        });
        (frame,v)
    }
}
#[derive(Clone,Copy)]
struct Grab{owner:u32,monitor:isize,visible:Rect}
impl Grab{
    fn same_slot(self,owner:u32,monitor:isize)->bool{self.owner==owner && self.monitor==monitor}
    fn moved(self,now:Rect)->bool{
        // Ignore a pixel or two of DWM rounding while dragging a settling frame.
        let size_changed=(0..2).any(|i|size(now)[i].abs_diff(size(self.visible)[i])>2);
        let translated=(0..2).any(|i|now[i].abs_diff(self.visible[i])>2);
        translated && !size_changed
    }
    fn split_edges(self,slot:Rect,now:Rect)->Rect{
        // Report only edges moved by the user. The window may have been grabbed
        // halfway through a transition, while the layout already refers to its destination.
        let mut split=slot;
        for i in 0..2{
            let j=i+2;
            if size(now)[i].abs_diff(size(self.visible)[i])<=2{continue;}
            if self.visible[i].abs_diff(now[i])<=2 {split[j]=now[j];}
            else if self.visible[j].abs_diff(now[j])<=2 {split[i]=now[i];}
        }
        split
    }
}

#[derive(Default)]
pub struct Tiles{
    transitions:HashMap<HWND,Transition>,motion:Motion,pending:Vec<(HWND,Rect)>,
    order:Vec<(HWND,u32)>, groups:HashMap<isize,Group>, last:HashMap<HWND,Rect>, mins:HashMap<HWND,[i32;2]>,
    submitted:HashMap<HWND,Instant>,
    minimizing:HashMap<HWND,(u32,Instant)>,
    pub master:bool,pub drag:Option<(HWND,Rect)>,drag_start:Option<Grab>,
    monitors:HashMap<HWND,isize>,
}
impl Tiles{
    pub fn count(&self)->usize{self.last.len()}
    pub fn moving(&self)->bool{!self.transitions.is_empty()}
    pub fn animating(&self,h:HWND)->bool{self.transitions.contains_key(&h)}
    pub unsafe fn minimize(&mut self,h:HWND,entering:bool,at:Instant){
        self.transitions.remove(&h);
        self.submitted.remove(&h);
        if self.drag.is_some_and(|(win,_)|h==win){self.drag=None;self.drag_start=None;}
        if entering && self.last.contains_key(&h){
            self.minimizing.insert(h,(pid(h),at+NATIVE_SETTLE));
        }else{
            self.minimizing.remove(&h);
        }
    }
    pub fn set_motion(&mut self,motion:Motion){
        self.motion=motion;
        if motion.reduced{for t in self.transitions.values_mut(){t.spring=None;}}
    }
    pub unsafe fn advance(&mut self)->bool{
        let now=Instant::now();
        let mut changed=false;
        self.pending.clear();
        self.transitions.retain(|&h,t|{
            if pid(h)!=t.pid||!candidate(h){changed=true;return false;}
            let (r,_)=t.sample(now);
            if r!=t.sent{
                let raw:Rect=std::array::from_fn(|i|r[i].saturating_add(t.edge[i]));
                let [w,height]=size(raw);
                if w>60 && height>45 {self.pending.push((h,[raw[0],raw[1],w,height]));}
                t.sent=r;
            }
            if r==t.to{self.submitted.insert(h,now);}
            r!=t.to
        });
        place(&self.pending);
        changed
    }
    unsafe fn slide(&mut self,h:HWND,r:Rect,start:Instant,spring:Option<Spring>){
        if self.transitions.get(&h).is_some_and(|t|t.to==r){return;}
        let Some((f,raw))=frame(h) else{return;};
        let edge=margin(f,raw);
        let prev=self.transitions.remove(&h);
        if f==r{return;}
        if self.submitted.get(&h).is_some_and(|last|start.saturating_duration_since(*last)<Duration::from_millis(74)){
            // SetWindowPos is asynchronous. Give DWM time to publish the final visible bounds.
            return;
        }
        if self.mins.get(&h).is_some_and(|m|f[0]==r[0]&&f[1]==r[1] && (0..2).all(|i|size(f)[i]==size(r)[i].max(m[i]))){return;}
        let spring=if (0..4).all(|i|f[i].abs_diff(r[i])<=2){None}else{spring};
        self.transitions.insert(h,Transition::new(f,r,edge,pid(h),start,spring,prev.as_ref()));
    }

    pub fn toggle(&mut self){
        self.master=!self.master;
        self.groups.clear(); self.mins.clear();
    }
    pub unsafe fn begin(&mut self,h:HWND){
        if !candidate(h){return;}
        let owner=pid(h);
        if self.drag.is_some_and(|(w,_)|w==h) && self.drag_start.is_some_and(|g|g.owner==owner){return;}
        let Some((visible,_))=frame(h) else{return;};
        let Some((m,_,_,_))=monitor(h) else{return;};
        // A just-restored window can enter its native move loop before the first sync.
        let slot=self.last.get(&h).copied().unwrap_or(visible);
        self.transitions.remove(&h);
        self.submitted.remove(&h);
        self.drag_start=Some(Grab{owner,monitor:m,visible});
        self.drag=Some((h,slot));
    }
    /// Use exactly the same target for the focus preview and the eventual drop.
    pub unsafe fn swap_target(&self)->Option<HWND>{
        let (h,_)=self.drag?;
        let start=self.drag_start?;
        let (now,_)=frame(h)?;
        if !start.moved(now) || !start.same_slot(pid(h),monitor(h)?.0) || !candidate(h){return None;}
        let mut pt=POINT::default();
        if GetCursorPos(&mut pt)==0{return None;}
        self.order.iter().find_map(|&(other,id)|{
            if other==h || !self.last.contains_key(&other) || pid(other)!=id {return None;}
            // Use the actual visible tile, not a future destination behind it.
            let (visible,_)=frame(other)?;
            (inside(visible,pt.x,pt.y) && monitor(other)?.0==start.monitor && candidate(other)).then_some(other)
        })
    }
    pub unsafe fn end(&mut self){
        let target=self.swap_target();
        let Some((h,was))=self.drag.take() else{return;};
        let Some(start)=self.drag_start.take() else{return;};
        if !candidate(h){return;}
        let Some((m,_,_,_))=monitor(h) else{return;};
        // DPI changes across screens alter the visible size. Leave both splits alone.
        if !start.same_slot(pid(h),m){return;}
        let Some((now,_))=frame(h) else{return;};
        if let Some(to)=target{
            if let (Some(i),Some(j))=(self.order.iter().position(|w|w.0==h),self.order.iter().position(|w|w.0==to)){self.order.swap(i,j);}
        }else if self.last.contains_key(&h){
            let g=self.groups.entry(m).or_default();
            for (node,pct) in layout::resized(&g.cuts,was,start.split_edges(was,now)){
                if node==0{g.ratio=pct;}else if node<16{g.shares[node]=pct as u8;}
            }
        }
    }
    pub unsafe fn key(&mut self,key:usize){
        if self.drag.is_some(){return;}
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
            if !self.last.contains_key(&w) || monitor(w)?.0!=m || !candidate(w){return None;} Some((i,*self.last.get(&w)?))
        }).collect();
        let Some(ix)=pairs.iter().position(|p|self.order[p.0].0==h) else{return;};
        let dir=match key{1=>Dir::Left,3=>Dir::Right,6=>Dir::Up,8=>Dir::Down,5=>Dir::Left,_=>Dir::Right};
        if let Some(j)=layout::neighbor(&pairs.iter().map(|p|p.1).collect::<Vec<_>>(),ix,dir){
            if key>4{self.order.swap(pairs[ix].0,pairs[j].0);}else{SetForegroundWindow(self.order[pairs[j].0].0);}
        }
    }
    pub unsafe fn sync(&mut self,settle:bool)->bool{
        if let Some((h,_))=self.drag{
            if self.drag_start.is_some_and(|g|g.owner==pid(h))&&candidate(h){return false;}
            self.drag=None;self.drag_start=None;
        }
        let mut open=Vec::<HWND>::new();
        if EnumWindows(Some(enumerate),(&mut open as *mut Vec<HWND>) as isize)==0{return false;}
        if !self.minimizing.is_empty(){
            let now=Instant::now();
            self.minimizing.retain(|&h,&mut (id,until)|now<until && pid(h)==id);
            open.retain(|h|!self.minimizing.contains_key(h));
        }
        // Preserve each slot while Windows animates or hides its owner, but never tile those handles.
        self.order.retain(|&(h,id)|IsWindow(h)!=0 && pid(h)==id);
        self.monitors.retain(|h,_|open.contains(h));
        for &h in &open{
            let Some((m,_,_,_))=monitor(h) else{continue;};
            if self.monitors.insert(h,m)!=Some(m) || !self.order.iter().any(|w|w.0==h){
                self.transitions.remove(&h);
                self.last.remove(&h);
                self.submitted.remove(&h);
                self.mins.remove(&h);
            }
        }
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
            let Some(&m)=self.monitors.get(&h) else{continue;};
            by_screen.entry(m).or_default().push(h);
        }
        let start=Instant::now();
        for(m,wins) in by_screen {
            let Some((_,_,work,gap))=monitor(wins[0]) else{continue;};
            let g=self.groups.entry(m).or_default();
            let spring=g.reflow(wins.len(),self.motion);
            if settle && !membership_changed{
                for &h in &wins {
                    if self.transitions.contains_key(&h){retry=true;continue;}
                    if let (Some(&r),Some((f,_)))=(self.last.get(&h),frame(h)){
                        if f[0].abs_diff(r[0])>3 || f[1].abs_diff(r[1])>3 {continue;}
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
                if size(r)[0]<110 || size(r)[1]<70 {
                    self.last.remove(&h);
                    self.transitions.remove(&h);
                    self.submitted.remove(&h);
                    continue;
                }
                if self.last.insert(h,r)!=Some(r){
                    self.submitted.remove(&h);
                    retry=true;
                }
                self.slide(h,r,start,spring);
            }
        }
        retry
    }
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn minimizing_and_returning_share_a_screen_spring(){
        let m=Motion::default();
        let mut group=Group::default();
        assert_eq!(group.reflow(3,m),m.follow());
        assert_eq!(group.reflow(2,m),m.sink());
        assert_eq!(group.reflow(3,m),m.follow());
        assert_eq!(group.reflow(2,Motion{reduced:true,..m}),None);
        assert_eq!(group.reflow(3,Motion{reduced:true,..m}),None);
    }
    #[test]fn a_skipped_frame_never_brings_back_a_finished_split(){
        let now=Instant::now();
        let from=[12,12,950,1050];
        let to=[12,12,3790,1050];
        let tr=Transition::new(from,to,[0;4],1,now,Motion::default().follow(),None);
        for t in [260,380,500,640,950]{
            assert_eq!(tr.sample(now+Duration::from_millis(t)),(to,[0.;4]));
        }
    }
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
    #[test]fn interrupted_grab_only_moves_the_edge_being_resized(){
        let grab=Grab{owner:42,monitor:1,visible:[-740,20,-100,730]};
        let slot=[-960,12,-12,948];
        assert!(grab.moved([-640,21,1,730]));
        assert!(!grab.moved([-740,20,-100,730]));
        assert!(!grab.moved([-840,20,-100,730]));
        assert_eq!(grab.split_edges(slot,[-840,20,-100,730]),[-840,12,-12,948]);
        assert_eq!(grab.split_edges(slot,[-700,70,-60,780]),slot);
        assert!(!grab.same_slot(43,1));
        assert!(!grab.same_slot(42,2));
    }
    #[test]fn edge_coordinates_stay_local_and_half_open(){
        let a=[i32::MIN+12,12,i32::MIN+800,800];
        let b=[a[0]+60,12,a[2]+60,800];
        assert!(inside(a,a[0],12));
        assert!(!inside(a,a[2],12));
        assert!(!inside(a,a[0],800));
        let now=Instant::now();
        let tr=Transition::new(a,b,[0;4],1,now,Motion::default().follow(),None);
        assert_eq!(tr.sample(now).0,a);
        assert_eq!(tr.sample(now+Duration::from_millis(500)).0,b);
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
