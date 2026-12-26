//! A drop requires the pointer inside one of two visible targets on the same monitor.
//! Only a move loop is allowed to join a layout. SHOW and LOCATIONCHANGE never enroll a window.
use super::*;
use layout::{Rect,Mode};

#[derive(Debug,Clone,Copy,Default,Eq,PartialEq)]
pub enum Scale { #[default] Small, Medium, Large }
impl Scale {
    pub fn parse(raw:&str)->Self {
        match raw.trim() { "medium"=>Self::Medium,"large"=>Self::Large,_=>Self::Small }
    }
    fn units(self)->i32{match self{Self::Small=>100,Self::Medium=>130,Self::Large=>165}}
}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub struct Zone{pub area:Rect,pub hot:Option<Mode>,pub screen:isize}
impl Zone {
    fn on(screen:isize, work:Rect, dpi:u32, size:Scale, x:i32,y:i32)->Self {
        let px=|n:i32| (n*dpi.clamp(72,480) as i32*size.units()+4800)/9600;
        let w=px(136).min((work[2]-work[0]-20).max(1));
        let h=px(56).min((work[3]-work[1]-40).max(1));
        let l=work[0]+(work[2]-work[0]-w)/2;
        // Leave the system top-edge maximize gesture accessible.
        let t=work[1]+((dpi.clamp(72,480) * 36+48)/96) as i32;
        let u=(x-l) as f32*136./w as f32;
        let v=(y-t) as f32*56./h as f32;
        let hit=|c:f32| ((u-c).abs()-14.).max(0.).hypot(((v-28.).abs()-6.).max(0.))<=16.;
        let hot=if hit(36.){Some(Mode::Dwindle)}else if hit(100.){Some(Mode::Master)}else{None};
        Self{area:[l,t,l+w,t+h],hot,screen}
    }
    pub unsafe fn cursor(h:HWND,size:Scale)->Option<Self>{
        let mut pt=POINT::default();
        if GetCursorPos(&mut pt)==0{return None;}
        let m=MonitorFromPoint(pt,MONITOR_DEFAULTTONULL);
        let mut info=MONITORINFO::default();
        info.cbSize=std::mem::size_of::<MONITORINFO>()as u32;
        if m.is_null() || GetMonitorInfoW(m,&mut info)==0{return None;}
        let r=info.rcWork;
        let mut dpi=0;let mut v=0;
        if GetDpiForMonitor(m,MDT_EFFECTIVE_DPI,&mut dpi,&mut v)<0 || dpi==0{dpi=GetDpiForWindow(h).max(96);}
        Some(Self::on(m as isize,[r.left,r.top,r.right,r.bottom],dpi,size,pt.x,pt.y))
    }
}

#[cfg(test)] mod tests {
    use super::*;
    #[test]fn only_the_schemes_accept_a_drop(){
        for scale in [Scale::Small,Scale::Medium,Scale::Large] {
            for dpi in [96,120,144,192,288]{
                let work=[-2560,-120,0,1264];
                let zone=|x,y| Zone::on(2,work,dpi,scale,x,y);
                let [l,t,r,b]=zone(0,0).area;
                let y=(t+b)/2;
                assert!(l>work[0] && r<0 && t>work[1] && b<work[3]);
                assert_eq!(zone(l+(r-l)/4,y).hot,Some(Mode::Dwindle));
                assert_eq!(zone(r-(r-l)/4,y).hot,Some(Mode::Master));
                for p in [(l,y),(r,y),((l+r)/2,y),(l+1,t),(l+(r-l)/4,work[1]),(l,work[3])] {
                    assert_eq!(zone(p.0,p.1).hot,None);
                }
            }
        }
    }
    #[test]fn default_is_compact(){
        assert_eq!(Scale::parse("wrong"),Scale::Small);
        assert_eq!(Zone::on(1,[0,0,1920,1026],96,Scale::default(),0,0).area,[892,36,1028,92]);
    }
}
