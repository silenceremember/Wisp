//! Soft shadows for restored desktop windows. Each source has four disjoint,
//! passive strips. Windows retains the layered pixels. Only two scratch DIBs
//! are shared across all applications, and translation needs no new pixels.
use super::*;
use std::{collections::HashMap,ptr::{null,null_mut},sync::OnceLock};

const PASSIVE:u32 = WS_EX_NOACTIVATE|WS_EX_TRANSPARENT|WS_EX_TOOLWINDOW|WS_EX_LAYERED;
const POSITION:u32 = SWP_NOACTIVATE|SWP_NOOWNERZORDER|SWP_NOSIZE|SWP_SHOWWINDOW;
#[link(name="kernel32")]
extern "system"{fn GetModuleHandleW(name:*const u16)->HINSTANCE;}

unsafe extern "system" fn proc(h:HWND,msg:u32,w:WPARAM,l:LPARAM)->LRESULT{
    match msg{
        WM_NCHITTEST=>HTTRANSPARENT as _,
        WM_MOUSEACTIVATE=>MA_NOACTIVATE as _,
        WM_ERASEBKGND=>1,
        _=>DefWindowProcW(h,msg,w,l)
    }
}

unsafe fn new_strip()->HWND{
    static ATOM:OnceLock<u16>=OnceLock::new();
    let module=GetModuleHandleW(null());
    let atom=*ATOM.get_or_init(||{
        let name:Vec<_>="WinRustSmoothShadow\0".encode_utf16().collect();
        let wc=WNDCLASSW{lpfnWndProc:Some(proc),hInstance:module,lpszClassName:name.as_ptr(),..Default::default()};
        RegisterClassW(&wc)
    });
    if atom==0{return null_mut();}
    CreateWindowExW(PASSIVE,atom as usize as *const u16,null(),WS_POPUP,0,0,0,0,
        null_mut(),null_mut(),module,null())
}

#[derive(Clone,Copy,PartialEq,Eq,Debug)]
struct Rect{x:i32,y:i32,w:i32,h:i32}

#[derive(Clone,Copy,PartialEq,Eq,Debug)]
struct Style{reach:i32,corner:i32,amount:u8,dark:bool}
impl Style{
    fn new(dpi:u32,amount:u8,dark:bool)->Self{
        let px=|dip:u32|((dip*dpi.clamp(72,480)+48)/96) as i32;
        // DWMWCP_ROUND follows the native eight-DIP frame. The 22-DIP
        // radius of a Smooth panel would pull the shadow off the window.
        Self{reach:px(34),corner:px(8),amount:amount.min(100),dark}
    }
    fn offset(self)->i32{(self.reach as f32*0.18).round() as i32}
    // Smooth GlassStyle's soft penumbra plus its shorter contact term.
    fn alpha(self,d:f32)->u8{
        let reach=self.reach as f32;
        let soft=0.62*(1.-(d/reach+0.12).clamp(0.,1.)).powi(3);
        let contact=0.30*(1.-(d/(reach*0.22)).clamp(0.,1.)).powi(2);
        let scale=(self.amount as f32/50.)*if self.dark{1.}else{0.55};
        ((soft+contact)*scale*255.).round().clamp(0.,255.) as u8
    }
    fn bands(self,r:Rect)->[Rect;4]{
        let (s,dy)=(self.reach,self.offset());
        let (x,y,w,h)=(r.x,r.y,r.w,r.h);
        [
            Rect{x:x-s,y:y-s+dy,w:w+2*s,h:s-dy},
            Rect{x:x-s,y:y+h,w:w+2*s,h:s+dy},
            Rect{x:x-s,y,w:s+self.corner,h},
            Rect{x:x+w-self.corner,y,w:s+self.corner,h},
        ]
    }
}

struct Mask{style:Style,stride:usize,pixels:Vec<u32>,cutout:Vec<u8>}
impl Mask{
    fn new(style:Style)->Self{
        // One rounded corner mirrored across a single stretch column. Premultiplied black.
        let n=(style.reach+style.corner) as usize;
        let stride=n*2+1;
        let mut pixels=vec![0;stride*(n+1)];
        for y in 0..=n{
            let dy=(y as f32-0.5).max(0.);
            for x in 0..=n{
                let dx=(x as f32-0.5).max(0.);
                let d=dx.hypot(dy)-style.corner as f32;
                let px=(style.alpha(d) as u32)<<24;
                pixels[y*stride+n-x]=px;
                pixels[y*stride+n+x]=px;
            }
        }
        // Falloff moves down with the light. The hole stays exactly on the
        // visible frame, including the small wedges outside its four arcs.
        let c=style.corner as usize;
        let cutout=(0..c*c).map(|i|{
            let dx=(c-i%c) as f32-0.5;
            let dy=(c-i/c) as f32-0.5;
            ((dx.hypot(dy)-c as f32+0.5).clamp(0.,1.)*255.).round() as u8
        }).collect();
        Self{style,stride,pixels,cutout}
    }
    fn paint(&self,index:usize,body:Rect,band:Rect,stride:usize,dst:&mut [u32]){
        let s=self.style.reach as usize;
        let c=self.style.corner as usize;
        let n=self.stride/2;
        let w=band.w as usize;
        for (i,out) in dst.chunks_exact_mut(stride).take(band.h as usize).enumerate(){
            let y=band.y-body.y+i as i32-self.style.offset();
            let j=(self.style.corner-y).max(y+1+self.style.corner-body.h).max(0) as usize;
            let row=&self.pixels[j*self.stride..(j+1)*self.stride];
            match index{
                0|1=>{
                    out[..n].copy_from_slice(&row[..n]);
                    out[n..w-n].fill(row[n]);
                    out[w-n..w].copy_from_slice(&row[n+1..]);
                }
                _=>{
                    let left=index==2;
                    let start=if left{0}else{self.stride-n};
                    let src=&row[start..start+n];
                    if left{
                        out[..s].copy_from_slice(&src[..s]);
                        out[s..n].fill(0);
                    }else{
                        out[c..n].copy_from_slice(&src[c..]);
                        out[..c].fill(0);
                    }
                    let near=i.min(body.h as usize-1-i);
                    if near<c{
                        for x in 0..c{
                            let col=if left{s+x}else{c-1-x};
                            let a=(src[col]>>24)*u32::from(self.cutout[near*c+x]);
                            out[col]=((a+127)/255)<<24;
                        }
                    }
                }
            }
        }
    }
}

struct Dib{dc:HDC,bmp:HBITMAP,old:HGDIOBJ,bits:*mut u32,w:usize,h:usize}
impl Dib{
    unsafe fn new(w:usize,h:usize)->Option<Self>{
        let dc=CreateCompatibleDC(null_mut());
        if dc.is_null(){return None;}
        let mut info=BITMAPINFO::default();
        info.bmiHeader=BITMAPINFOHEADER{
            biSize:std::mem::size_of::<BITMAPINFOHEADER>() as u32,biWidth:w as i32,biHeight:-(h as i32),
            biPlanes:1,biBitCount:32,biCompression:BI_RGB,..Default::default()
        };
        let mut bits=null_mut();
        let bmp=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&mut bits,null_mut(),0);
        if bmp.is_null()||bits.is_null(){
            if !bmp.is_null(){DeleteObject(bmp);}
            DeleteDC(dc);return None;
        }
        let old=SelectObject(dc,bmp);
        if old.is_null(){DeleteObject(bmp);DeleteDC(dc);return None;}
        Some(Self{dc,bmp,old,bits:bits.cast(),w,h})
    }
    unsafe fn upload(&mut self,hwnd:HWND,mask:&Mask,body:Rect,index:usize,band:Rect)->bool{
        let pixels=std::slice::from_raw_parts_mut(self.bits,self.w*self.h);
        mask.paint(index,body,band,self.w,pixels);
        let point=POINT{x:band.x,y:band.y};
        let size=SIZE{cx:band.w,cy:band.h};
        let blend=BLENDFUNCTION{BlendOp:AC_SRC_OVER as _,BlendFlags:0,SourceConstantAlpha:255,AlphaFormat:AC_SRC_ALPHA as _};
        UpdateLayeredWindow(hwnd,null_mut(),&point,&size,self.dc,&POINT::default(),0,&blend,ULW_ALPHA)!=0
    }
}
impl Drop for Dib{
    fn drop(&mut self){unsafe{SelectObject(self.dc,self.old);DeleteObject(self.bmp);DeleteDC(self.dc);}}
}

#[derive(Default)]
struct Cache{
    scratch:[Option<Dib>;2],
    masks:HashMap<i32,Mask>,
}
impl Cache{
    unsafe fn draw(&mut self,h:HWND,style:Style,body:Rect,index:usize,band:Rect)->bool{
        let mask=self.masks.entry(style.reach).or_insert_with(||Mask::new(style));
        if mask.style!=style{*mask=Mask::new(style);}
        let slot=&mut self.scratch[index/2];
        let (w,hgt)=(band.w as usize,band.h as usize);
        if slot.as_ref().is_none_or(|d|d.w<w || d.h<hgt){
            let (cw,ch)=slot.as_ref().map_or((0,0),|d|(d.w,d.h));
            let (ax,ay)=if index<2{(256,16)}else{(16,256)};
            *slot=Dib::new(w.max(cw).next_multiple_of(ax),hgt.max(ch).next_multiple_of(ay));
        }
        slot.as_mut().is_some_and(|d|d.upload(h,mask,body,index,band))
    }
}

/// Unowned desktop applications only. A shadow cannot itself pass this filter.
unsafe fn source(h:HWND,amount:u8,dark:bool)->Option<(u32,Rect,Style)>{
    if amount==0||h.is_null()||IsWindowVisible(h)==0||IsIconic(h)!=0||IsZoomed(h)!=0{return None;}
    let ex=GetWindowLongW(h,GWL_EXSTYLE)as u32;
    if ex&(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE|WS_EX_TRANSPARENT|WS_EX_TOPMOST)!=0{return None;}
    let flags=GetWindowLongW(h,GWL_STYLE)as u32;
    if !native::framed(flags) || !GetWindow(h,GW_OWNER).is_null(){return None;}
    let mut pid=0;
    if GetWindowThreadProcessId(h,&mut pid)==0||pid==GetCurrentProcessId(){return None;}
    let mut name=[0u16;64];
    let n=GetClassNameW(h,name.as_mut_ptr(),64).max(0) as usize;
    let class=&name[..n];
    if class.iter().copied().take(11).eq("SmoothShell".encode_utf16()) ||
        ["Progman","WorkerW","Shell_TrayWnd","Shell_SecondaryTrayWnd","Windows.UI.Core.CoreWindow","#32770"]
          .iter().any(|s|class.iter().copied().eq(s.encode_utf16())){return None;}
    let (m,b)=native::restored(h)?;
    let (mut dx,mut dy)=(96,96);
    if GetDpiForMonitor(m,MDT_EFFECTIVE_DPI,&mut dx,&mut dy)<0{dx=96;}
    let style=Style::new(dx,amount,dark);
    let (w,t)=(b.right.checked_sub(b.left)?,b.bottom.checked_sub(b.top)?);
    if !(style.corner*2..=16384).contains(&w)||!(style.corner*2..=16384).contains(&t){return None;}
    // Check integer headroom for all four expanded screen-space rectangles.
    b.left.checked_sub(style.reach)?;
    b.top.checked_sub(style.reach)?;
    b.right.checked_add(style.reach)?;
    b.bottom.checked_add(style.reach+style.offset())?;
    Some((pid,Rect{x:b.left,y:b.top,w,h:t},style))
}

struct Shadow{pid:u32,parts:[HWND;4],last:Option<(Rect,Style)>}
impl Shadow{
    unsafe fn new(pid:u32)->Option<Self>{
        let mut item=Self{pid,parts:[null_mut();4],last:None};
        for h in &mut item.parts{
            *h=new_strip();
            if h.is_null(){return None;}
        }
        Some(item)
    }
    unsafe fn update(&mut self,cache:&mut Cache,owner:HWND,r:Rect,style:Style)->bool{
        let bands=style.bands(r);
        let redraw=self.last.is_none_or(|(p,s)|s!=style||p.w!=r.w||p.h!=r.h);
        let mut ordered=true;
        let mut anchor=owner;
        for (i,&h) in self.parts.iter().enumerate(){
            if redraw && !cache.draw(h,style,r,i,bands[i]){return false;}
            ordered &= GetWindow(anchor,GW_HWNDNEXT)==h;
            anchor=h;
        }
        if !ordered||self.last.is_none()||(!redraw && self.last.is_some_and(|(p,_)|p!=r)){
            // Stitch the four slices directly behind their source. Never move the
            // source or a neighbouring window. Pure moves keep the existing order.
            if IsWindow(owner)==0||GetWindowLongW(owner,GWL_EXSTYLE)as u32&WS_EX_TOPMOST!=0{return false;}
            let mut batch=BeginDeferWindowPos(4);
            if batch.is_null(){return false;}
            anchor=owner;
            let flags=POSITION|if ordered{SWP_NOZORDER}else{0};
            for (&h,b) in self.parts.iter().zip(bands){
                batch=DeferWindowPos(batch,h,anchor,b.x,b.y,0,0,flags);
                if batch.is_null(){return false;}
                anchor=h;
            }
            if EndDeferWindowPos(batch)==0{return false;}
        }
        self.last=Some((r,style));
        true
    }
}
impl Drop for Shadow{
    fn drop(&mut self){unsafe{
        for &h in &self.parts{if !h.is_null(){DestroyWindow(h);}}
    }}
}

#[derive(Default)]
pub struct Shadows{
    items:HashMap<HWND,Shadow>,
    cache:Cache,
    seen:Vec<HWND>,
    light:bool,
}
impl Shadows{
    pub fn set_dark(&mut self,dark:bool){self.light=!dark;}
    pub unsafe fn refresh(&mut self,strength:u8){
        if strength==0{
            self.items.clear();
            self.cache=Cache::default();
            return;
        }
        self.seen.clear();
        if EnumWindows(Some(collect),(&mut self.seen as *mut Vec<HWND>) as isize)==0{return;}
        self.items.retain(|h,_|self.seen.contains(h));
        for i in 0..self.seen.len(){self.sync(self.seen[i],strength);}
    }
    pub unsafe fn sync(&mut self,h:HWND,strength:u8){
        let Some((pid,r,style))=source(h,strength,!self.light) else{
            self.items.remove(&h);return;
        };
        if self.items.get(&h).is_some_and(|old|old.pid!=pid){self.items.remove(&h);}
        let item=match self.items.entry(h){
            std::collections::hash_map::Entry::Occupied(e)=>e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e)=>{
                let Some(shadow)=Shadow::new(pid) else{return;};
                e.insert(shadow)
            }
        };
        if !item.update(&mut self.cache,h,r,style){self.items.remove(&h);}
    }
    pub unsafe fn follow(&mut self,strength:u8){
        self.items.retain(|&h,item|{
            let Some((pid,r,style))=source(h,strength,!self.light) else{return false;};
            item.pid==pid && item.update(&mut self.cache,h,r,style)
        });
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn overlap(a:Rect,b:Rect)->bool{
        a.x<b.x+b.w&&b.x<a.x+a.w&&a.y<b.y+b.h&&b.y<a.y+a.h
    }
    #[test]fn strips_leave_no_seams_or_overlapping_pixels(){
        for dpi in [96,120,144,168,192,288,480]{
            let s=Style::new(dpi,50,true);
            for r in [Rect{x:-2900,y:-1440,w:2383,h:1307},Rect{x:0,y:0,w:2*s.corner,h:2*s.corner}]{
                let a=s.bands(r);
                let mut total=0;
                for (i,&b) in a.iter().enumerate(){
                    if i<2{assert!(!overlap(b,r));}
                    assert!(a[i+1..].iter().all(|&c|!overlap(b,c)));
                    total+=b.w*b.h;
                }
                assert_eq!(total,(r.w+2*s.reach)*(r.h+2*s.reach)-(r.w-2*s.corner)*r.h);
            }
        }
    }
    #[test]fn edges_match_continuous_smooth_profile(){
        for dpi in [96,144,192]{
            let s=Style::new(dpi,50,true);
            let mask=Mask::new(s);
            let r=Rect{x:-963,y:16,w:505,h:289};
            for (i,b) in s.bands(r).into_iter().enumerate(){
                let stride=b.w as usize+7;
                let mut data=vec![0u32;stride*b.h as usize];
                mask.paint(i,r,b,stride,&mut data);
                for y in 0..b.h{
                    for x in 0..b.w{
                        let dx=b.x+x-r.x;
                        let dy=b.y+y-r.y-s.offset();
                        let side=|p:i32,size:i32|((p as f32+0.5-size as f32*0.5).abs()-size as f32*0.5+s.corner as f32).max(0.);
                        let d=side(dx,r.w).hypot(side(dy,r.h))-s.corner as f32;
                        let edge=side(dx,r.w).hypot(side(dy+s.offset(),r.h))-s.corner as f32;
                        let coverage=(edge+0.5).clamp(0.,1.);
                        let actual=data[y as usize*stride+x as usize]>>24;
                        let expected=(f32::from(s.alpha(d))*coverage).round() as u32;
                        assert!(actual.abs_diff(expected)<=1);
                        if coverage==0.{assert_eq!(actual,0);}
                    }
                }
            }
        }
    }
    #[test]fn strength_and_dpi_match_smooth(){
        let s=Style::new(96,50,true);
        assert_eq!((s.reach,s.corner,s.offset()),(34,8,6));
        assert_eq!(Style::new(144,50,true).corner,12);
        assert_eq!(Style::new(192,50,true).corner,16);
        assert_eq!(Style::new(96,0,true).alpha(0.),0);
        assert_eq!(s.alpha(34.),0);
        assert!(s.alpha(0.)>s.alpha(4.)&&s.alpha(4.)>s.alpha(12.));
        assert!(Style::new(96,100,true).alpha(8.)>s.alpha(8.));
        assert!(Style::new(96,50,false).alpha(0.)<s.alpha(0.));
        assert_eq!(Style::new(192,50,true).alpha(12.),s.alpha(6.));
        assert_eq!(PASSIVE&WS_EX_TOPMOST,0);
    }
}
