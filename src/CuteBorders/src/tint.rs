//! A single click-through surface directly above the destination, below the dragged
//! application. Its contents are repainted only on size or colour changes.
//! Opacity follows the same interruptible feedback spring as Smooth.
use super::*;
use smooth_motion::{Animated,Motion};
use std::{ptr::null_mut,time::Instant};

const EX:u32=WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW|WS_EX_LAYERED|WS_EX_TRANSPARENT;
const NO_INPUT:u32=SWP_NOACTIVATE|SWP_NOOWNERZORDER;
const MAX_ALPHA:u8=33;
#[link(name="kernel32")]
extern "system" {fn GetModuleHandleW(name:*const u16)->HINSTANCE;}
fn alpha(t:f32)->u8{(t.clamp(0.,1.)*MAX_ALPHA as f32).round() as u8}
fn vertex(x:i32,y:i32,c:u32)->TRIVERTEX{
    TRIVERTEX{x,y,Red:(c as u16 & 255)*257,Green:((c>>8)as u16 & 255)*257,Blue:((c>>16)as u16 & 255)*257,Alpha:0xffff}
}
unsafe extern "system" fn paint(h:HWND,msg:u32,w:WPARAM,l:LPARAM)->LRESULT{
    match msg{
        WM_NCHITTEST=>HTTRANSPARENT as _,
        WM_MOUSEACTIVATE=>MA_NOACTIVATE as _,
        WM_ERASEBKGND=>1,
        WM_PAINT=>{
            let mut ps=PAINTSTRUCT::default();
            let dc=BeginPaint(h,&mut ps);
            let mut r=RECT::default();
            GetClientRect(h,&mut r);
            let c=GetWindowLongPtrW(h,GWLP_USERDATA)as u32;
            let low=borders::mix(c,0x15151a,0.27);
            let v=[vertex(0,0,c),vertex(r.right,r.bottom,low)];
            let mesh=GRADIENT_RECT{UpperLeft:0,LowerRight:1};
            if GdiGradientFill(dc,v.as_ptr(),2,(&mesh as *const GRADIENT_RECT).cast(),1,GRADIENT_FILL_RECT_V)==0{
                let brush=CreateSolidBrush(c);
                FillRect(dc,&r,brush);
                DeleteObject(brush);
            }
            EndPaint(h,&ps);
            0
        }
        _=>DefWindowProcW(h,msg,w,l)
    }
}
unsafe fn create()->HWND{
    let name:Vec<u16>="WinRustSmoothDropTint\0".encode_utf16().collect();
    let module=GetModuleHandleW(std::ptr::null());
    let wc=WNDCLASSW{hInstance:module,lpfnWndProc:Some(paint),lpszClassName:name.as_ptr(),..Default::default()};
    RegisterClassW(&wc);
    CreateWindowExW(EX,name.as_ptr(),std::ptr::null(),WS_POPUP,0,0,0,0,null_mut(),null_mut(),module,std::ptr::null())
}
pub struct Tint{
    hwnd:HWND,
    tile:HWND,
    owner:u32,
    fill:u32,
    last:[i32;4],
    opacity:Animated,
    shown:u8,
}
impl Default for Tint{
    fn default()->Self{
        Self{hwnd:null_mut(),tile:null_mut(),owner:0,fill:u32::MAX,last:[0;4],opacity:Animated::new(0.),shown:0}
    }
}
impl Tint{
    pub fn moving(&self)->bool{!self.tile.is_null()}
    unsafe fn hide(&mut self){
        if !self.hwnd.is_null()&&self.shown!=0{ShowWindow(self.hwnd,SW_HIDE);}
        self.tile=null_mut();
        self.shown=0;
        self.opacity.set(0.);
    }
    pub unsafe fn update(&mut self,next:Option<HWND>,fill:u32,motion:Motion,enabled:bool){
        if !enabled{self.hide();return;}
        let now=Instant::now();
        if let Some(tile)=next{
            let mut id=0;
            if GetWindowThreadProcessId(tile,&mut id)==0{self.hide();return;}
            if self.tile!=tile||self.owner!=id{
                self.hide();
                self.tile=tile;
                self.owner=id;
            }
            if self.opacity.target()!=1.||motion.reduced{self.opacity.go(now,1.,motion.feedback());}
        }else{
            if self.tile.is_null(){return;}
            if self.opacity.target()!=0.||motion.reduced{self.opacity.go(now,0.,motion.feedback());}
        }
        let a=alpha(self.opacity.value(now));
        if next.is_none()&&a==0{self.hide();return;}
        if a==0{return;}
        let mut r=RECT::default();
        let mut id=0;
        let tile=self.tile;
        if GetWindowThreadProcessId(tile,&mut id)==0 || id!=self.owner || IsWindowVisible(tile)==0
            || IsIconic(tile)!=0 || IsZoomed(tile)!=0 || GetWindowLongW(tile,GWL_STYLE) as u32&WS_CAPTION!=WS_CAPTION
            || DwmGetWindowAttribute(tile,DWMWA_EXTENDED_FRAME_BOUNDS as u32,(&mut r as *mut RECT).cast(),16)<0{
            self.hide();return;
        }
        // Leave the native one-pixel rim entirely visible.
        let (x,y,w,h)=(r.left+1,r.top+1,r.right-r.left-2,r.bottom-r.top-2);
        if w<32||h<32{self.hide();return;}
        if self.hwnd.is_null(){self.hwnd=create();}
        let win=self.hwnd;
        if win.is_null(){self.hide();return;}
        let size=self.last[2]!=w||self.last[3]!=h;
        if size||self.shown==0{
            let diameter=(15*GetDpiForWindow(tile).max(96)/96)as i32;
            let clip=CreateRoundRectRgn(0,0,w+1,h+1,diameter,diameter);
            if !clip.is_null()&&SetWindowRgn(win,clip,0)==0{DeleteObject(clip);}
        }
        if self.fill!=fill||size{
            self.fill=fill;
            SetWindowLongPtrW(win,GWLP_USERDATA,fill as isize);
            InvalidateRect(win,std::ptr::null(),0);
        }
        if self.shown!=a{
            if SetLayeredWindowAttributes(win,0,a,LWA_ALPHA)==0{self.hide();return;}
        }
        let mut above=GetWindow(tile,GW_HWNDPREV);
        let same=above==win;
        if !above.is_null()&&GetWindowLongW(above,GWL_EXSTYLE)as u32&WS_EX_TOPMOST!=0{above=HWND_TOP;}
        if !same||self.last!=[x,y,w,h]||self.shown==0{
            let flags=NO_INPUT|SWP_SHOWWINDOW|if same{SWP_NOZORDER}else{0};
            if SetWindowPos(win,above,x,y,w,h,flags)==0{self.hide();return;}
            self.last=[x,y,w,h];
        }
        self.shown=a;
    }
}
impl Drop for Tint{
    fn drop(&mut self){if !self.hwnd.is_null(){unsafe{DestroyWindow(self.hwnd);}}}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn drag_never_obscures_content(){
        for i in -5..125{assert!(alpha(i as f32/100.)<=33);}
        assert_eq!(alpha(0.),0);
        assert_eq!(alpha(1.),33);
    }
    #[test]fn surface_is_passive(){
        assert_eq!(EX&WS_EX_TOPMOST,0);
        assert_ne!(EX&WS_EX_NOACTIVATE,0);
        assert_ne!(EX&WS_EX_TRANSPARENT,0);
        assert_ne!(NO_INPUT&SWP_NOACTIVATE,0);
    }
    #[test]fn tint_keeps_bgr_channels(){
        let v=vertex(-1,2,0xf7a6cb);
        assert_eq!((v.Red,v.Green,v.Blue),(0xcbcb,0xa6a6,0xf7f7));
    }
}
