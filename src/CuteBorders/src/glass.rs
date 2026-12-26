//! Alpha-composited, non-interactive rim. No framebuffer capture and no idle animation.
use super::*;
use std::ptr::{null,null_mut};
type Rect=[i32;4];
#[derive(Default)]
pub struct Glass { hwnd:HWND, last:Option<(HWND,Rect,u32,u32,bool)> }
fn pixel(x:f32,y:f32,w:f32,h:f32,s:f32,tint:u32,landing:bool)->u32 {
    let (cx,cy)=(w*0.5,h*0.5);
    let radius=8.*s;
    let u=(x-cx).abs()-(cx-14.*s);
    let v=(y-cy).abs()-(cy-14.*s);
    let d=((u.max(0.).powi(2)+v.max(0.).powi(2)).sqrt()+u.max(v).min(0.)-radius)/s;
    if !(-0.55..6.).contains(&d){return 0;}
    let glint=(0.5+0.5*(x/w*7.6+y/h*4.3-0.75).cos()).powi(3);
    let edge=(1.-(d-2.65).abs()*1.65).max(0.);
    let line=(1.-(d-0.48).abs()*1.32).max(0.);
    let veil=(1.-(d-1.65).abs()/1.55).clamp(0.,1.);
    let bloom=(1.-(d-2.9).max(0.)/3.1).powi(2);
    let a=((35.*bloom+veil*77.+line*104.+edge*(65.+glint*114.))*
           (if landing{1.24}else{1.})*(d+0.55).clamp(0.,1.)).min(248.);
    let light=(glint*0.34+edge*0.50+line*0.20).min(1.);
    let chan=|shift:u32|(((tint>>shift & 255) as f32*(1.-light)+255.*light)*a/255.)as u32;
    ((a as u32)<<24)|(chan(0)<<16)|(chan(8)<<8)|chan(16)
}
impl Glass {
 pub fn visible(&self)->bool{self.last.is_some()}
 pub unsafe fn hide(&mut self){
    if self.last.take().is_some(){ShowWindow(self.hwnd,SW_HIDE);}
 }
 pub unsafe fn update(&mut self,target:HWND,r:Rect,dpi:u32,tint:u32,landing:bool){
    let key=(target,r,dpi,tint,landing);
    if self.last==Some(key){return;}
    let scale=dpi as f32/96.;
    let pad=(6.*scale).round() as i32;
    let (x,y)=(r[0]-pad,r[1]-pad);
    let (w,h)=(r[2]-r[0]+2*pad,r[3]-r[1]+2*pad);
    if w<50||h<50||w as i64*h as i64>36_000_000 {self.hide();return;}
    if self.hwnd.is_null(){
        let class:Vec<_>="STATIC\0".encode_utf16().collect();
        self.hwnd=CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_LAYERED|WS_EX_NOACTIVATE|WS_EX_TRANSPARENT,
            class.as_ptr(),null(),WS_POPUP,x,y,w,h,null_mut(),null_mut(),null_mut(),null());
        if self.hwnd.is_null(){return;}
    }
    let flags=SWP_NOACTIVATE|SWP_NOOWNERZORDER|SWP_SHOWWINDOW;
    if self.last.is_some_and(|(_,old,dp,c,p)| old[2]-old[0]==w-2*pad && old[3]-old[1]==h-2*pad && dp==dpi&&c==tint&&p==landing){
        if SetWindowPos(self.hwnd,target,x,y,w,h,flags)!=0{self.last=Some(key);}
        return;
    }
    let mut info=BITMAPINFO::default();
    info.bmiHeader=BITMAPINFOHEADER{biSize:std::mem::size_of::<BITMAPINFOHEADER>() as _,biWidth:w,biHeight:-h,
        biPlanes:1,biBitCount:32,biCompression:BI_RGB,..Default::default()};
    let mut raw=null_mut();
    let dc=CreateCompatibleDC(null_mut());
    if dc.is_null(){self.hide();return;}
    let bmp=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&mut raw,null_mut(),0);
    if bmp.is_null(){DeleteDC(dc);self.hide();return;}
    let old=SelectObject(dc,bmp);
    let buf=std::slice::from_raw_parts_mut(raw as *mut u32,(w*h)as usize);
    buf.fill(0);
    let rim=(16.*scale).ceil() as i32;
    for j in 0..h {
        let end=if j<rim||j>=h-rim{w}else{rim.min(w/2)};
        for i in (0..end).chain((if end==w{w}else{w-end})..w){
            buf[(j*w+i)as usize]=pixel(i as f32+0.5,j as f32+0.5,w as _,h as _,scale,tint,landing);
        }
    }
    let blend=BLENDFUNCTION{BlendOp:AC_SRC_OVER as _,BlendFlags:0,SourceConstantAlpha:255,AlphaFormat:AC_SRC_ALPHA as _};
    let ok=UpdateLayeredWindow(self.hwnd,null_mut(),&POINT{x,y},&SIZE{cx:w,cy:h},dc,&POINT{x:0,y:0},0,&blend,ULW_ALPHA);
    SelectObject(dc,old);DeleteObject(bmp);DeleteDC(dc);
    if ok!=0&&SetWindowPos(self.hwnd,target,x,y,w,h,flags)!=0{self.last=Some(key);}else{self.hide();}
 }
}
impl Drop for Glass{fn drop(&mut self){unsafe{if !self.hwnd.is_null(){DestroyWindow(self.hwnd);}}}}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn clear_center_and_premultiplied_edges(){
    for s in [1.,1.25,1.5,2.]{
        let f=|y|pixel(225.,y,450.,320.,s,0xeb9ec1,false);
        assert_eq!(f(160.),0);assert_eq!(f(0.),0);
        let edge=f(3.4*s);let a=edge>>24;
        assert!(a>50&&a<255);
        for shift in [0,8,16]{assert!(edge>>shift&255<=a);}
    }
 }
}
