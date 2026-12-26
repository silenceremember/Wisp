#[path="../src/wall.rs"] mod wall; fn main(){println!("desktop notified {} {:?}",wall::refresh(),std::io::Error::last_os_error());}
