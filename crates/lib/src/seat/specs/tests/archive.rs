use super::super::archive::{admit, empty, layer, open, pack, portable, unpack};
use std::collections::BTreeMap;

fn files() -> BTreeMap<String, Vec<u8>> {
    BTreeMap::from([
        (
            "unit/mark.sx".to_string(),
            b"pub fn mark() -> i64 { 1 }\n".to_vec(),
        ),
        (
            "unit/other.sx".to_string(),
            b"pub fn other() -> i64 { 2 }\n".to_vec(),
        ),
    ])
}

fn raw(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (path, body) in entries {
        let mut block = [0u8; 512];
        block[..path.len()].copy_from_slice(path.as_bytes());
        block[100..108].copy_from_slice(b"0000644\0");
        block[108..116].copy_from_slice(b"0000000\0");
        block[116..124].copy_from_slice(b"0000000\0");
        let size = format!("{:011o}\0", body.len());
        block[124..136].copy_from_slice(size.as_bytes());
        block[136..148].copy_from_slice(b"00000000000\0");
        block[156] = b'0';
        block[257..263].copy_from_slice(b"ustar\0");
        block[263..265].copy_from_slice(b"00");
        let sum: u32 = block
            .iter()
            .enumerate()
            .map(|(i, b)| {
                if (148..156).contains(&i) {
                    u32::from(b' ')
                } else {
                    u32::from(*b)
                }
            })
            .sum();
        block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        out.extend(block);
        out.extend(*body);
        out.extend(vec![0; (512 - body.len() % 512) % 512]);
    }
    out.extend([0; 1024]);
    out
}

#[test]
fn round() {
    let packed = pack(&files()).expect("pack");
    let opened = unpack(&packed.bytes).expect("unpack");
    assert_eq!(opened, files());
    assert_eq!(packed.members.len(), 2);
}

#[test]
fn refused() {
    for path in [
        "../mark.sx",
        "/mark.sx",
        "unit/mark.txt",
        "unit/../../mark.sx",
        "",
        "a:b/mark.sx",
        "unit/a:b.sx",
        "unit/a<b.sx",
        "unit/a>b.sx",
        "unit/a\"b.sx",
        "unit/a|b.sx",
        "unit/a?b.sx",
        "unit/a*b.sx",
        "unit/a\x01b.sx",
        "unit/a\x1fb.sx",
        "unit/a\x7fb.sx",
        "dir./mark.sx",
        "dir /mark.sx",
        "con/mark.sx",
        "unit/Con.sx",
        "unit/PRN.extra.sx",
        "unit/aux.sx",
        "unit/NUL.sx",
        "unit/com0.sx",
        "unit/COM9.sx",
        "unit/lpt0.sx",
        "unit/LPT9.extra.sx",
    ] {
        assert!(admit(path).is_err(), "{path}");
        let map = BTreeMap::from([(path.to_string(), b"ok\n".to_vec())]);
        assert!(pack(&map).is_err(), "{path}");
        assert!(unpack(&raw(&[(path, b"ok\n")])).is_err(), "{path}");
    }
    for segment in [
        "mark.sx.", "mark.sx ", "dir.", "dir ", "CON", "com0", "LPT9",
    ] {
        assert!(!portable(segment), "{segment}");
    }
    for segment in ["console.sx", "com10.sx", "prn1.sx", "mark.sx"] {
        assert!(portable(segment), "{segment}");
    }
    let mut bad = pack(&files()).expect("pack").bytes;
    bad.pop();
    assert!(unpack(&bad).unwrap_err().contains("truncated"));
}

#[test]
fn collisions() {
    let pair = BTreeMap::from([
        ("unit/Mark.sx".to_string(), b"one\n".to_vec()),
        ("unit/mark.sx".to_string(), b"two\n".to_vec()),
    ]);
    assert!(pack(&pair).unwrap_err().contains("collides on case"));
    let archive = raw(&[("unit/Mark.sx", b"one\n"), ("unit/mark.sx", b"two\n")]);
    assert!(unpack(&archive).unwrap_err().contains("collides on case"));
}

#[test]
fn tombstone() {
    let blank = BTreeMap::new();
    assert!(pack(&blank).is_err());
    let bundle = layer(&blank, true).expect("empty layer");
    assert_eq!(bundle, empty());
    assert_eq!(bundle.bytes.len(), 1024);
    assert!(bundle.bytes.iter().all(|byte| *byte == 0));
    assert!(unpack(&bundle.bytes).is_err());
    assert!(open(&bundle.bytes, true).expect("unpack").is_empty());
}
