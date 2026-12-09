use std::collections::BTreeMap;
use std::path::{Component, Path};

use super::digest;
use super::seal::Member;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Bundle {
    pub bytes: Vec<u8>,
    pub digest: String,
    pub members: Vec<Member>,
}

pub fn pack(files: &BTreeMap<String, Vec<u8>>) -> Result<Bundle, String> {
    if files.is_empty() {
        return Err("spec archive contains no unit source".into());
    }
    let mut bytes = Vec::new();
    let mut members = Vec::new();
    for (path, body) in files {
        admit(path)?;
        bytes.extend(header(path, body.len())?);
        bytes.extend(body);
        bytes.extend(vec![0; pad(body.len())]);
        members.push(Member {
            path: path.clone(),
            digest: digest(body),
            size: body.len() as u64,
        });
    }
    bytes.extend([0; 1024]);
    let digest = digest(&bytes);
    Ok(Bundle {
        bytes,
        digest,
        members,
    })
}

pub fn unpack(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    if bytes.len() < 1024 || !bytes.len().is_multiple_of(512) {
        return Err("spec archive is truncated".into());
    }
    let mut files = BTreeMap::new();
    let mut offset = 0;
    while offset + 512 <= bytes.len() {
        let header = &bytes[offset..offset + 512];
        offset += 512;
        if header.iter().all(|byte| *byte == 0) {
            let tail = bytes
                .get(offset..offset + 512)
                .ok_or("spec archive is truncated")?;
            if tail.iter().any(|byte| *byte != 0) || offset + 512 != bytes.len() {
                return Err("spec archive is truncated".into());
            }
            if files.is_empty() {
                return Err("spec archive contains no unit source".into());
            }
            return Ok(files);
        }
        verify(header)?;
        if header[156] != b'0' && header[156] != 0 {
            return Err("spec archive contains a non-sx path".into());
        }
        let path = name(header)?;
        admit(&path)?;
        let size = octal(&header[124..136])?;
        let end = offset
            .checked_add(size)
            .filter(|end| *end <= bytes.len())
            .ok_or("spec archive is truncated")?;
        let body = bytes[offset..end].to_vec();
        offset = end + pad(size);
        if offset > bytes.len() {
            return Err("spec archive is truncated".into());
        }
        if files.insert(path.clone(), body).is_some() {
            return Err(format!("spec archive repeats {path}"));
        }
    }
    Err("spec archive is truncated".into())
}

pub(super) fn admit(path: &str) -> Result<(), String> {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') {
        return Err(format!("spec archive contains a non-sx path: {path}"));
    }
    if !path.ends_with(".sx") {
        return Err(format!("spec archive contains a non-sx path: {path}"));
    }
    if path.split('/').any(escaped) {
        return Err(format!("spec path escapes its archive: {path}"));
    }
    if Path::new(path)
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(format!("spec path escapes its archive: {path}"));
    }
    Ok(())
}

fn escaped(part: &str) -> bool {
    matches!(part, "" | "." | "..")
}

fn header(path: &str, size: usize) -> Result<[u8; 512], String> {
    if size > 0o7_777_777_777 {
        return Err("spec archive member is too large".into());
    }
    let mut block = [0u8; 512];
    let (name, prefix) = split(path)?;
    block[..name.len()].copy_from_slice(name.as_bytes());
    block[100..108].copy_from_slice(b"0000644\0");
    block[108..116].copy_from_slice(b"0000000\0");
    block[116..124].copy_from_slice(b"0000000\0");
    let size = format!("{size:011o}\0");
    block[124..136].copy_from_slice(size.as_bytes());
    block[136..148].copy_from_slice(b"00000000000\0");
    block[156] = b'0';
    block[257..263].copy_from_slice(b"ustar\0");
    block[263..265].copy_from_slice(b"00");
    if !prefix.is_empty() {
        block[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    }
    let sum = checksum(&block);
    let field = format!("{sum:06o}\0 ");
    block[148..156].copy_from_slice(field.as_bytes());
    Ok(block)
}

fn split(path: &str) -> Result<(String, String), String> {
    if path.len() <= 100 {
        return Ok((path.to_string(), String::new()));
    }
    let bytes = path.as_bytes();
    for index in (0..bytes.len()).rev() {
        if bytes[index] != b'/' {
            continue;
        }
        let prefix = &path[..index];
        let name = &path[index + 1..];
        if prefix.is_empty() || name.is_empty() {
            continue;
        }
        if prefix.len() <= 155 && name.len() <= 100 {
            return Ok((name.to_string(), prefix.to_string()));
        }
    }
    Err(format!("spec path does not fit an archive header: {path}"))
}

fn name(header: &[u8]) -> Result<String, String> {
    let name = field(&header[..100])?;
    let prefix = field(&header[345..500])?;
    let path = if prefix.is_empty() {
        name
    } else {
        format!("{prefix}/{name}")
    };
    if path.bytes().any(|byte| byte == 0) {
        return Err("spec archive contains a non-sx path".into());
    }
    Ok(path)
}

fn field(bytes: &[u8]) -> Result<String, String> {
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    String::from_utf8(bytes[..end].to_vec()).map_err(|_| "spec archive path is not utf8".into())
}

fn checksum(header: &[u8; 512]) -> u32 {
    header.iter().enumerate().fold(0u32, |sum, (index, byte)| {
        if (148..156).contains(&index) {
            sum + u32::from(b' ')
        } else {
            sum + u32::from(*byte)
        }
    })
}

fn verify(header: &[u8]) -> Result<(), String> {
    let mut block = [0u8; 512];
    block.copy_from_slice(header);
    let stored = u32::try_from(octal(&header[148..156])?)
        .map_err(|_| "spec archive is truncated".to_string())?;
    let field = format!("{:06o}\0 ", checksum(&block));
    block[148..156].copy_from_slice(field.as_bytes());
    if stored != checksum(&block) {
        return Err("spec archive checksum does not match".into());
    }
    Ok(())
}

fn octal(bytes: &[u8]) -> Result<usize, String> {
    let text = field(bytes)?;
    let text = text.trim();
    if text.is_empty() {
        return Err("spec archive is truncated".into());
    }
    usize::from_str_radix(text, 8).map_err(|_| "spec archive is truncated".into())
}

fn pad(size: usize) -> usize {
    (512 - size % 512) % 512
}

#[cfg(test)]
mod tests {
    use super::{admit, pack, unpack};
    use std::collections::BTreeMap;

    fn files() -> BTreeMap<String, Vec<u8>> {
        let mut held = BTreeMap::new();
        held.insert(
            "unit/mark.sx".into(),
            b"pub fn mark() -> i64 { 1 }\n".to_vec(),
        );
        held.insert(
            "unit/other.sx".into(),
            b"pub fn other() -> i64 { 2 }\n".to_vec(),
        );
        held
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
        ] {
            assert!(admit(path).is_err(), "{path}");
        }
        let mut bad = pack(&files()).expect("pack").bytes;
        bad.pop();
        assert!(unpack(&bad).unwrap_err().contains("truncated"));
    }
}
