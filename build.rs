include!("src/files.rs");
fn main() {
    for path in ["wisp.rc", "assets", "cursors", "src/files.rs"] {
        println!("cargo:rerun-if-changed={path}");
    }
    embed_resource::compile("wisp.rc", embed_resource::NONE)
        .manifest_required()
        .unwrap();
    let mut buf = Vec::new();
    let mut bounds = vec![0];
    for name in FILES {
        let dir = if name.ends_with(".ani") {
            "assets"
        } else {
            "cursors"
        };
        buf.extend(std::fs::read(format!("{dir}/{name}")).unwrap());
        bounds.push(buf.len());
    }
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("bounds.in"), format!("{bounds:?}")).unwrap();
    // Literal blocks up to 128 bytes or references to up to 130 bytes in the preceding 64 KiB.
    let mut data = Vec::new();
    let mut dict = std::collections::HashMap::new();
    let (mut i, mut start) = (0, 0);
    while i < buf.len() {
        let mut len = 0;
        let mut distance = 0;
        if i + 4 <= buf.len() {
            let key = u32::from_le_bytes(buf[i..i + 4].try_into().unwrap());
            if let Some(j) = dict.insert(key, i) {
                distance = i - j;
                if distance <= 65535 {
                    while len < 130 && i + len < buf.len() && buf[j + len] == buf[i + len] {
                        len += 1;
                    }
                }
            }
        }
        if len >= 4 || i - start == 128 {
            if i > start {
                data.push((i - start - 1) as u8);
                data.extend(&buf[start..i]);
            }
            start = i;
        }
        if len >= 4 {
            data.push(128 + (len - 3) as u8);
            data.extend((distance as u16).to_le_bytes());
            i += len;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < i {
        data.push((i - start - 1) as u8);
        data.extend(&buf[start..]);
    }
    std::fs::write(out.join("cursors.bin"), data).unwrap();
}
