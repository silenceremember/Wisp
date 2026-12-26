//! Compact, non-activating, click-through layout picker. Its physical hit rectangles
//! come from the same Zone used on drop. No work or visible window when idle.
use super::*;
use zone::Zone;
use layout::Mode;
use smooth_motion::{Animated,Motion};
use std::{ptr::{null,null_mut},time::Instant};

#[link(name="kernel32")]
extern "system"{fn GetModuleHandleW(name:*const u16)->HINSTANCE;}
unsafe extern "system" fn paint(h:HWND,msg:u32,w:WPARAM,l:LPARAM)->LRESULT{
    match msg{
        WM_NCHITTEST=>HTTRANSPARENT as _,
        WM_MOUSEACTIVATE=>MA_NOACTIVATE as _,
        WM_ERASEBKGND=>1,
        _=>DefWindowProcW(h,msg,w,l)
    }
}
unsafe fn create()->HWND{
    let name=windows_sys::core::w!("WispTilingZone");
    let module=GetModuleHandleW(null());
    let wc=WNDCLASSW{hInstance:module,lpfnWndProc:Some(paint),lpszClassName:name,..Default::default()};
    RegisterClassW(&wc);
    CreateWindowExW(WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW|WS_EX_LAYERED|WS_EX_TRANSPARENT|WS_EX_TOPMOST,
        name,null(),WS_POPUP,0,0,0,0,null_mut(),null_mut(),module,null())
}

fn rounded(x:f32,y:f32,w:f32,h:f32,r:f32)->f32{
    let a=x.abs()-w+r;
    let b=y.abs()-h+r;
    a.max(0.).hypot(b.max(0.))+a.max(b).min(0.)-r
}
fn pixel(x:f32,y:f32,scale:f32,hot:Option<Mode>,accent:u32,dark:bool)->u32{
    let d=rounded(x-68.,y-28.,68.,28.,25.);
    let mask=|distance:f32| (0.5-distance*scale).clamp(0.,1.);
    let shade=rounded(x-68.,y-31.,67.,27.,25.);
    let shadow=(1.-shade.max(0.)/11.).clamp(0.,1.).powi(3)*0.4;
    let bg=if dark{0x211a19}else{0xf9f5f5};
    let ink=if dark{0xfefefe}else{0x261c1a};
    let falloff=(1.-y/60.).clamp(0.,1.);
    let mut rgb=borders::mix(bg,accent,0.04+0.12*falloff);
    rgb=borders::mix(rgb,ink,mask(d.abs()-0.7)*0.21);
    let left=x<68.;
    let cx=if left{36.}else{100.};
    let dx=x-cx;
    let selected=hot==Some(if left{Mode::Dwindle}else{Mode::Master});
    let pane=mask(rounded(dx,y-28.,30.,22.,16.));
    rgb=borders::mix(rgb,accent,pane*if selected{1.}else{0.115});
    let c=if !selected{ink}else if (accent&255)*299+((accent>>8)&255)*587+((accent>>16)&255)*114>144000{0x261918}else{0xffffff};
    let tile=|ox:f32,oy:f32,w:f32,h:f32|mask(rounded(dx-ox,y-28.-oy,w,h,1.65));
    let mut glyph=tile(-8.,0.,6.5,11.);
    if left{glyph=glyph.max(tile(8.,-6.5,6.5,4.5)).max(tile(4.,6.,2.5,5.)).max(tile(12.,6.,2.5,5.));}
    else{for t in [-8.0,0.,8.]{glyph=glyph.max(tile(8.,t,6.5,2.7));}}
    rgb=borders::mix(rgb,c,glyph*if selected{1.}else{0.86});
    let a=mask(d)*if selected{1.}else{0.949};
    let alpha=(a+shadow*(1.-a))*255.;
    let channel=|shift:u32|(((rgb>>shift)&255)as f32*a).round()as u32;
    ((alpha.round()as u32)<<24)|(channel(0)<<16)|(channel(8)<<8)|channel(16)
}
unsafe fn draw(h:HWND,z:Zone,accent:u32,dark:bool,opacity:u8)->bool{
    let [l,t,r,b]=z.area;
    let scale=(r-l)as f32/136.;
    let pad=(14.*scale).ceil()as i32;
    let w=r-l+2*pad;let height=b-t+2*pad;
    if w<=0 || height<=0 || w>1536 || height>1024{return false;}
    let mut info=BITMAPINFO::default();
    info.bmiHeader.biSize=std::mem::size_of::<BITMAPINFOHEADER>()as u32;
    info.bmiHeader.biWidth=w;info.bmiHeader.biHeight=-height;
    info.bmiHeader.biPlanes=1;info.bmiHeader.biBitCount=32;
    let dc=CreateCompatibleDC(null_mut());
    if dc.is_null(){return false;}
    let mut ptr=null_mut();
    let bmp=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&mut ptr,null_mut(),0);
    if bmp.is_null(){DeleteDC(dc);return false;}
    let prev=SelectObject(dc,bmp);
    if prev.is_null(){DeleteObject(bmp);DeleteDC(dc);return false;}
    let data=std::slice::from_raw_parts_mut(ptr.cast::<u32>(),(w*height)as usize);
    for (iy,row) in data.chunks_exact_mut(w as usize).enumerate(){
        let y=(iy as f32+0.5-pad as f32)*56./(b-t).max(1)as f32;
        for (ix,p) in row.iter_mut().enumerate(){
            let x=(ix as f32+0.5-pad as f32)/scale;
            *p=pixel(x,y,scale,z.hot,accent,dark);
        }
    }
    let blend=BLENDFUNCTION{BlendOp:AC_SRC_OVER as _,BlendFlags:0,SourceConstantAlpha:opacity,AlphaFormat:AC_SRC_ALPHA as _};
    let ok=UpdateLayeredWindow(h,null_mut(),&POINT{x:l-pad,y:t-pad},&SIZE{cx:w,cy:height},dc,&POINT::default(),0,&blend,ULW_ALPHA)!=0;
    SelectObject(dc,prev);DeleteObject(bmp);DeleteDC(dc);
    ok
}
pub struct Tint{
    hwnd:HWND, last:Option<(Zone,u32,bool,u8)>, opacity:Animated,
}
impl Default for Tint{fn default()->Self{Self{hwnd:null_mut(),last:None,opacity:Animated::new(0.)}}}
impl Tint{
    pub fn moving(&self)->bool{self.last.is_some() && self.opacity.target()==0.}
    pub unsafe fn update(&mut self,z:Option<Zone>,accent:u32,m:Motion,dark:bool){
        if z.is_none()&&self.last.is_none(){self.opacity.set(0.);return;}
        let time=Instant::now();
        let target=if z.is_some(){1.}else{0.};
        if self.opacity.target()!=target||m.reduced{self.opacity.go(time,target,m.feedback());}
        let alpha=(self.opacity.value(time).clamp(0.,1.)*255.).round()as u8;
        if alpha==0{
            if self.last.take().is_some(){ShowWindow(self.hwnd,SW_HIDE);}
            return;
        }
        let Some((z,c,d))=z.map(|p|(p,accent,dark)).or_else(||self.last.map(|(p,c,d,_)|(p,c,d)))else{return;};
        let state=(z,c,d,alpha);
        if self.last==Some(state){return;}
        if self.hwnd.is_null(){self.hwnd=create();}
        if self.hwnd.is_null(){return;}
        let blended=if self.last.is_some_and(|(old,r,mode,_)|(old,r,mode)==(z,c,d)){
            let blend=BLENDFUNCTION{BlendOp:AC_SRC_OVER as _,BlendFlags:0,SourceConstantAlpha:alpha,AlphaFormat:AC_SRC_ALPHA as _};
            UpdateLayeredWindow(self.hwnd,null_mut(),null(),null(),null_mut(),null(),0,&blend,ULW_ALPHA)!=0
        }else{false};
        if !blended && !draw(self.hwnd,z,c,d,alpha){return;}
        if self.last.is_none(){
            SetWindowPos(self.hwnd,HWND_TOPMOST,0,0,0,0,SWP_SHOWWINDOW|SWP_NOSIZE|SWP_NOMOVE|SWP_NOACTIVATE|SWP_NOOWNERZORDER);
        }
        self.last=Some(state);
    }
}
impl Drop for Tint{fn drop(&mut self){unsafe{if !self.hwnd.is_null(){DestroyWindow(self.hwnd);}}}}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn capsule_is_premultiplied_and_directional(){
        for dark in [true,false]{
            for selected in [None,Some(Mode::Dwindle),Some(Mode::Master)]{
                let px=|x,y|pixel(x,y,1.,selected,0xf7a6cb,dark);
                assert_eq!(px(0.,0.),0);
                assert!(px(36.,28.)>>24>220);
                for y in -14..70{for x in -14..150{
                    let p=px(x as f32,y as f32);
                    for shift in [0,8,16]{assert!((p>>shift)&255<=p>>24);}
                }}
                assert_eq!(px(15.,28.)!=px(79.,28.),selected.is_some());
            }
        }
    }
}
