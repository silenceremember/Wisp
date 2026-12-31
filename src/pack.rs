use crate::cursor::FILES;
const BOUNDS: [usize; 18] = include!(concat!(env!("OUT_DIR"), "/bounds.in"));
pub fn bytes(name: &str) -> &'static [u8] {
    static DATA: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let bytes = DATA.get_or_init(|| {
        let mut src = include_bytes!(concat!(env!("OUT_DIR"), "/cursors.bin")).as_slice();
        let mut data = Vec::with_capacity(BOUNDS[17]);
        while let Some((&tag, rest)) = src.split_first() {
            if tag < 128 {
                let n = tag as usize + 1;
                data.extend_from_slice(&rest[..n]);
                src = &rest[n..];
            } else {
                let n = u16::from_le_bytes([rest[0], rest[1]]) as usize;
                for _ in 0..(tag as usize - 128 + 3) {
                    data.push(data[data.len() - n]);
                }
                src = &rest[2..];
            }
        }
        assert_eq!(data.len(), BOUNDS[17]);
        data
    });
    let i = FILES.iter().position(|n| *n == name).unwrap();
    &bytes[BOUNDS[i]..BOUNDS[i + 1]]
}
#[test]
fn matches_originals() {
    for n in FILES {
        let dir = if n.ends_with(".ani") {
            "assets"
        } else {
            "cursors"
        };
        assert!(bytes(n) == std::fs::read(format!("{dir}/{n}")).unwrap());
        assert!(
            crate::cursor::render(bytes(n)) == std::fs::read(format!("cursors/{n}")).unwrap(),
            "{n}"
        );
    }
}
