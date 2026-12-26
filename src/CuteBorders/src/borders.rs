//! Focus and drag feedback through the native DWM rim. The interior preview lives only during a drag.
use super::*;
use smooth_motion::{Motion, Speed, Style};
use std::{collections::HashMap,path::Path,time::{Instant,Duration}};

#[derive(Clone,Copy,PartialEq,Eq)]
pub struct Look {
    pub motion:Motion,
    active:u32,
    passive:u32,
    base:u32,
    pub hover:u32,
    pub tint:bool,
    pub shadow:u8,
    pub dark:bool,
    high_contrast:bool,
}
pub(super) fn mix(a:u32,b:u32,t:f32)->u32 {
    let mut out=0;
    for k in [0,8,16]{
        let x=((a>>k)&255u32) as f32;
        let y=((b>>k)&255u32) as f32;
        out|=((x+(y-x)*t.clamp(0.,1.)).round() as u32)<<k;
    }
    out
}
fn motion(s:&str, reduced:bool)->Motion{
    let mut p=s.split_whitespace();
    Motion{speed:match p.next(){Some("relaxed")=>Speed::Relaxed, Some("snappy")=>Speed::Snappy,_=>Speed::Normal},
        style:if p.next()==Some("calm"){Style::Calm}else{Style::Springy}, reduced}
}
pub unsafe fn motion_preferences(root:&Path)->(Motion,bool){
        let mut animations=1i32;
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION,0,(&mut animations as *mut i32).cast(),0);
        let mut hc=HIGHCONTRASTW::default();
        hc.cbSize=std::mem::size_of::<HIGHCONTRASTW>()as u32;
        let high_contrast=SystemParametersInfoW(SPI_GETHIGHCONTRAST,hc.cbSize,(&mut hc as *mut HIGHCONTRASTW).cast(),0)!=0&&hc.dwFlags&HCF_HIGHCONTRASTON!=0;
        let text=std::fs::read_to_string(root.join("smooth.motion")).unwrap_or_default();
        (motion(&text,animations==0||high_contrast),high_contrast)
}
impl Look {
    pub unsafe fn read(root:&Path, colors:(u32,u32))->Self {
        let text=|p:&str|std::fs::read_to_string(root.join(p)).unwrap_or_default();
        let palette=text("smooth.palette");
        let mut values=palette.split_whitespace().map(|v|v.parse::<u32>().ok().filter(|c|*c<=0xffffff));
        let light=values.next().flatten()==Some(0);
        let base=values.next().flatten().unwrap_or(0x19161a);
        let line=values.next().flatten().unwrap_or(mix(base,0xffffff,0.09));
        let cfg=text("appearance.ini");
        let manual=cfg.split_whitespace().next().and_then(|s|s.parse::<u32>().ok()).is_some_and(|mask|mask&2!=0)
            || text("accent.color").trim().parse::<u32>().is_ok_and(|v|v<=0xffffff);
        let (motion,high_contrast)=motion_preferences(root);
        let key:Vec<u16>=r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize".encode_utf16().chain([0]).collect();
        let field:Vec<u16>="EnableTransparency\0".encode_utf16().collect();
        let mut val=1u32;
        let mut n=4;
        use windows_sys::Win32::System::Registry::*;
        let opacity=RegGetValueW(HKEY_CURRENT_USER,key.as_ptr(),field.as_ptr(),RRF_RT_REG_DWORD,std::ptr::null_mut(),(&mut val as *mut u32).cast(),&mut n);
        let tint=!high_contrast && colors.0<=0xffffff && (opacity!=0||val!=0);
        let tone=if light{0x111111}else{0xffffff};
        // Preserve explicit colours. A linked rim takes a little of the panel tint.
        let active=if manual||colors.0>0xffffff{colors.0}else{mix(line,colors.0,0.66)};
        let strength=text("smooth.shadow").trim().parse::<u8>().ok().filter(|v|*v<=100).unwrap_or(50);
        Self{active,tint,shadow:if high_contrast{0}else{strength},dark:!light,passive:colors.1,base:line,hover:if colors.0>0xffffff{line}else{mix(colors.0,tone,0.36)},
             motion,high_contrast}
    }
    fn pick(self,h:HWND,active:HWND,target:Option<HWND>)->u32{
        if target==Some(h){self.hover}else if active==h{self.active}else{self.passive}
    }
}
fn shade(color:u32,base:u32)->u32{if color>0xffffff{base}else{color}}
fn sample(from:u32,to:u32,base:u32,t:f32)->u32{
    if t<=0.{return from;}
    if t>=1.{return to;}
    let f=t*t*(3.-2.*t);
    mix(shade(from,base),shade(to,base),f)
}
unsafe fn corner(h:HWND)->Option<i32>{
    let mut c=0i32;
    (DwmGetWindowAttribute(h,DWMWA_WINDOW_CORNER_PREFERENCE as u32,(&mut c as *mut i32).cast(),4)>=0).then_some(c)
}
unsafe fn set_corner(h:HWND,c:i32)->bool{
    DwmSetWindowAttribute(h,DWMWA_WINDOW_CORNER_PREFERENCE as u32,(&c as *const i32).cast(),4)>=0
}

// Some apps rebuild their non-client area on restore or a DPI change.
// Retry on the existing slow refresh, never on each animation frame.
fn corner_needed(current:Option<i32>,owned:bool)->bool{
    current.map_or(!owned,|c|c!=DWMWCP_ROUND)
}
unsafe fn round_window(h:HWND,original:&mut Option<i32>){
    let current=corner(h);
    if corner_needed(current,original.is_some()) && set_corner(h,DWMWCP_ROUND){
        *original=Some(current.unwrap_or(DWMWCP_DEFAULT));
    }
}
struct Rim{
    corner:Option<i32>,
    owner:u32,original:u32,shown:u32,from:u32,to:u32,start:Instant,duration:Duration,
}
unsafe fn owner(h:HWND)->u32{
    let mut id=0;
    GetWindowThreadProcessId(h,&mut id);
    id
}
// Some Windows builds accept DWMWA_BORDER_COLOR but reject reads with E_INVALIDARG.
// Only reset a rim we previously wrote, and respect any readable third-party override.
unsafe fn color(h:HWND)->Option<u32>{
    let mut c=DWMWA_COLOR_DEFAULT;
    (DwmGetWindowAttribute(h,DWMWA_BORDER_COLOR as u32,(&mut c as *mut u32).cast(),4)>=0).then_some(c)
}
fn can_reset(original:u32,shown:u32,current:Option<u32>)->bool{
    shown!=original && current.is_none_or(|c|c==shown)
}
unsafe fn apply(h:HWND,c:u32)->bool{
    DwmSetWindowAttribute(h,DWMWA_BORDER_COLOR as u32,(&c as *const u32).cast(),4)>=0
}
unsafe fn eligible(h:HWND)->bool{
    if IsWindowVisible(h)==0||IsZoomed(h)!=0||IsIconic(h)!=0{return false;}
    let style=GetWindowLongW(h,GWL_STYLE)as u32;
    if !native::framed(style) ||
       GetWindowLongW(h,GWL_EXSTYLE)as u32&(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE|WS_EX_TRANSPARENT)!=0{return false;}
    let mut name=[0u16;48];
    let n=GetClassNameW(h,name.as_mut_ptr(),48).max(0) as usize;
    let class=&name[..n];
    if class.iter().copied().take(11).eq("SmoothShell".encode_utf16()) ||
       ["Progman","WorkerW","Shell_TrayWnd","Shell_SecondaryTrayWnd","Windows.UI.Core.CoreWindow"]
           .iter().any(|s|class.iter().copied().eq(s.encode_utf16())){return false;}
    native::restored(h).is_some()
}
#[derive(Default)]
pub struct Borders{
    rims:HashMap<HWND,Rim>,
    live:HashSet<HWND>,
    target:Option<HWND>,
}
impl Borders{
    pub fn moving(&self)->bool{!self.live.is_empty()}
    unsafe fn release(&mut self,h:HWND){
        self.live.remove(&h);
        if let Some(r)=self.rims.remove(&h){
            if owner(h)!=r.owner{return;}
            if can_reset(r.original,r.shown,color(h)){apply(h,r.original);}
            if let Some(before)=r.corner{
                if corner(h).is_none_or(|c|c==DWMWCP_ROUND){set_corner(h,before);}
            }
        }
    }
    pub unsafe fn reset(&mut self){
        self.target=None;
        for h in self.rims.keys().copied().collect::<Vec<_>>(){self.release(h);}
    }
    pub unsafe fn refresh(&mut self,active:HWND,look:Look){
        let mut windows=Vec::<HWND>::new();
        if EnumWindows(Some(collect),(&mut windows as *mut Vec<HWND>) as isize)==0{return;}
        for h in self.rims.keys().copied().filter(|h|!windows.contains(h)).collect::<Vec<_>>(){self.release(h);}
        for h in windows{self.update(h,active,look,true);}
    }
    pub unsafe fn drag(&mut self,next:Option<HWND>,active:HWND,look:Look){
        if self.target==next{return;}
        let prior=std::mem::replace(&mut self.target,next);
        for h in prior.into_iter().chain(next){self.retarget(h,active,look);}
    }
    pub unsafe fn retarget(&mut self,h:HWND,active:HWND,look:Look){
        self.update(h,active,look,false);
    }
    unsafe fn update(&mut self,h:HWND,active:HWND,look:Look,verify:bool){
        if h.is_null(){return;}
        if look.high_contrast||!eligible(h){self.release(h);return;}
        let id=owner(h);
        if id==0{return;}
        if self.rims.get(&h).is_some_and(|r|r.owner!=id){self.release(h);}
        let goal=look.pick(h,active,self.target);
        let now=Instant::now();
        let fresh=!self.rims.contains_key(&h);
        let r=self.rims.entry(h).or_insert_with(||{
            let original=color(h).unwrap_or(DWMWA_COLOR_DEFAULT);
            Rim{corner:None,owner:id,original,shown:original,from:original,to:original,start:now,duration:Duration::ZERO}
        });
        if fresh || verify{round_window(h,&mut r.corner);}
        if verify && !fresh && !self.live.contains(&h){
            // Preserve the app's latest colour for cleanup when changing state.
            if let Some(c)=color(h).filter(|&c|c!=r.shown){r.original=c;r.shown=c;}
            if r.to==goal && r.shown!=goal && apply(h,goal){r.shown=goal;}
        }
        if r.to==goal && !(look.motion.reduced&&self.live.contains(&h)){return;}
        r.from=r.shown;
        r.to=goal;
        r.start=now;
        r.duration=if goal==look.passive{look.motion.content_out()}else{look.motion.content_in()};
        if r.duration.is_zero() || r.from==goal || (r.from>0xffffff&&goal>0xffffff){
            if r.shown!=goal&&apply(h,goal){r.shown=goal;}
            self.live.remove(&h);
        }else{self.live.insert(h);}
    }
    pub unsafe fn advance(&mut self,look:Look){
        let now=Instant::now();
        self.live.retain(|&h|{
            let Some(r)=self.rims.get_mut(&h) else{return false};
            if owner(h)!=r.owner || !eligible(h){return false;}
            let t=now.duration_since(r.start).as_secs_f32()/r.duration.as_secs_f32();
            let c=sample(r.from,r.to,look.base,t);
            if c!=r.shown{
                if !apply(h,c){return false;}
                r.shown=c;
            }
            t<1.
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn restored_chrome_and_write_only_corner_preferences(){
        assert!(corner_needed(Some(DWMWCP_DONOTROUND),true));
        assert!(corner_needed(Some(DWMWCP_DEFAULT),true));
        assert!(!corner_needed(Some(DWMWCP_ROUND),false));
        assert!(corner_needed(None,false));
        assert!(!corner_needed(None,true));
        assert!(native::framed(WS_CAPTION));
        assert!(native::framed(WS_THICKFRAME|WS_MAXIMIZEBOX));
        assert!(!native::framed(WS_POPUP));
        assert!(!native::framed(WS_CHILD|WS_CAPTION));
    }
    #[test]fn write_only_border_resets_without_clobbering_readable_override(){
        assert!(can_reset(DWMWA_COLOR_DEFAULT,0x121314,None));
        assert!(!can_reset(DWMWA_COLOR_DEFAULT,DWMWA_COLOR_DEFAULT,None));
        assert!(can_reset(0x313233,0x121314,Some(0x121314)));
        assert!(!can_reset(0x313233,0x121314,Some(0x515253)));
    }
    #[test]fn dwm_sentinels_never_become_bright_white(){
        for i in 1..100{
            let c=sample(DWMWA_COLOR_NONE,0x503020,0x0e0e0e,i as f32/100.);
            assert!(c<=0x503020);
        }
        assert_eq!(sample(0x121212,DWMWA_COLOR_NONE,0,1.),DWMWA_COLOR_NONE);
    }
    #[test]fn focus_reverses_without_flash(){
        let c=sample(0x101010,0x986655,0x202020,0.5);
        assert_eq!(sample(c,0x101010,0x202020,0.),c);
        assert_eq!(sample(c,0x101010,0x202020,1.),0x101010);
    }
    #[test]fn drop_feedback_moves_between_tiles_and_leaves_focus_intact(){
        let l=Look{motion:Motion::default(),active:0xabcdef,passive:DWMWA_COLOR_NONE,base:0,hover:0x888888,tint:true,shadow:50,dark:true,high_contrast:false};
        let (a,b,c)=(1usize as HWND,2usize as HWND,3usize as HWND);
        assert_eq!(l.pick(a,a,Some(b)),l.active);
        assert_eq!(l.pick(b,a,Some(b)),l.hover);
        assert_eq!(l.pick(b,a,Some(c)),l.passive);
        assert_eq!(l.pick(c,a,None),l.passive);
    }
    #[test]fn shell_speed_and_reduced_motion(){
        assert!(motion("snappy springy",false).content_in()<motion("relaxed calm",false).content_in());
        assert!(motion("snappy springy",true).content_in().is_zero());
        assert_eq!(motion("",false),Motion::default());
    }
}
