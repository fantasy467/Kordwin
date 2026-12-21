//! Minimal ZIP archive writer/reader (DEFLATE via `flate2`, std-only CRC32).
//!
//! Used by the local diagnostics bundle export (P5-C) and the portable-win
//! packaging xtask (P5-B). No external zip crate; `flate2` is already in the
//! dependency tree (transitively via `png`/`miniz_oxide`).

use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use std::io::{Read, Write};

const SIG_LOCAL: u32 = 0x0403_4b50;
const SIG_CENTRAL: u32 = 0x0201_4b50;
const SIG_EOCD: u32 = 0x0605_4b50;

/// CRC-32 (IEEE 802.3 polynomial, reflected 0xEDB88320).
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Convert a unix timestamp (seconds) into MS-DOS date/time fields.
fn dos_datetime(unix_secs: u64) -> (u16, u16) {
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let (h, m, s) = (
        (rem / 3600) as u16,
        ((rem % 3600) / 60) as u16,
        (rem % 60) as u16,
    );
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = (yoe + era * 400) as i32;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u16;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 } as u16;
    if mo <= 2 {
        y += 1;
    }
    let year = (y.clamp(1980, 2107) - 1980) as u16;
    let date = (year << 9) | (mo << 5) | d;
    let time = (h << 11) | (m << 5) | (s / 2);
    (date, time)
}

/// Streaming-friendly in-memory ZIP writer (entries buffered until `finish`).
pub struct ZipWriter {
    entries: Vec<ZipEntry>,
    unix_time: u64,
}

struct ZipEntry {
    name: String,
    crc: u32,
    compressed: Vec<u8>,
    uncompressed_len: u32,
    is_dir: bool,
}

impl ZipWriter {
    pub fn new(unix_time: u64) -> Self {
        Self {
            entries: Vec::new(),
            unix_time,
        }
    }

    /// Add a file entry (DEFLATE level 6). `name` uses forward slashes.
    pub fn add_file(&mut self, name: &str, data: &[u8]) {
        let crc = crc32(data);
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        let compressed = match enc.write_all(data).and_then(|_| enc.finish()) {
            Ok(c) => c,
            Err(_) => data.to_vec(),
        };
        // Fall back to STORE if deflate did not help (tiny files).
        let compressed = if compressed.len() >= data.len() {
            data.to_vec()
        } else {
            compressed
        };
        self.entries.push(ZipEntry {
            name: name.to_string(),
            crc,
            compressed,
            uncompressed_len: data.len() as u32,
            is_dir: false,
        });
    }

    /// Add a directory entry (name must end with `/`).
    pub fn add_dir(&mut self, name: &str) {
        let name = if name.ends_with('/') {
            name.to_string()
        } else {
            format!("{name}/")
        };
        self.entries.push(ZipEntry {
            name,
            crc: 0,
            compressed: Vec::new(),
            uncompressed_len: 0,
            is_dir: true,
        });
    }

    pub fn file_count(&self) -> usize {
        self.entries.iter().filter(|e| !e.is_dir).count()
    }

    /// Serialize the archive (local headers + data + central directory + EOCD).
    pub fn finish(self) -> Vec<u8> {
        let (date, time) = dos_datetime(self.unix_time);
        let mut out: Vec<u8> = Vec::new();
        let mut central: Vec<u8> = Vec::new();
        for e in &self.entries {
            let name = e.name.as_bytes();
            let offset = out.len() as u32;
            // Heuristic: STORE if compressed size == raw size and crc matches raw
            // (add_file falls back to store for tiny files); deflate otherwise.
            let method: u16 = if e.is_dir || e.compressed.len() >= e.uncompressed_len as usize {
                0
            } else {
                8
            };
            let ver_needed: u16 = 20;
            // Local file header
            out.extend_from_slice(&SIG_LOCAL.to_le_bytes());
            out.extend_from_slice(&ver_needed.to_le_bytes());
            out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 names
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&time.to_le_bytes());
            out.extend_from_slice(&date.to_le_bytes());
            out.extend_from_slice(&e.crc.to_le_bytes());
            out.extend_from_slice(&(e.compressed.len() as u32).to_le_bytes());
            out.extend_from_slice(&e.uncompressed_len.to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // extra len
            out.extend_from_slice(name);
            out.extend_from_slice(&e.compressed);

            // Central directory header
            central.extend_from_slice(&SIG_CENTRAL.to_le_bytes());
            central.extend_from_slice(&0x031Eu16.to_le_bytes()); // made by: unix, v3.0
            central.extend_from_slice(&ver_needed.to_le_bytes());
            central.extend_from_slice(&0x0800u16.to_le_bytes());
            central.extend_from_slice(&method.to_le_bytes());
            central.extend_from_slice(&time.to_le_bytes());
            central.extend_from_slice(&date.to_le_bytes());
            central.extend_from_slice(&e.crc.to_le_bytes());
            central.extend_from_slice(&(e.compressed.len() as u32).to_le_bytes());
            central.extend_from_slice(&e.uncompressed_len.to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes()); // extra len
            central.extend_from_slice(&0u16.to_le_bytes()); // comment len
            central.extend_from_slice(&0u16.to_le_bytes()); // disk start
            central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
            let ext_attr: u32 = if e.is_dir { 0x41ED_0010 } else { 0x81A4_0000 };
            central.extend_from_slice(&ext_attr.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name);
        }
        let central_offset = out.len() as u32;
        let central_size = central.len() as u32;
        out.extend_from_slice(&central);
        // End of central directory
        out.extend_from_slice(&SIG_EOCD.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // disk
        out.extend_from_slice(&0u16.to_le_bytes()); // cd start disk
        out.extend_from_slice(&(self.entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(self.entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&central_size.to_le_bytes());
        out.extend_from_slice(&central_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // comment len
        out
    }
}

/// Decompressed entry returned by [`read_entries`] (for verification & tests).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipReadEntry {
    pub name: String,
    pub data: Vec<u8>,
}

/// Parse and decompress every entry of a zip archive produced by [`ZipWriter`]
/// (or any standard store/deflate zip). Used by tests and bundle self-checks.
pub fn read_entries(bytes: &[u8]) -> Result<Vec<ZipReadEntry>, String> {
    // Locate EOCD from the end (comment length 0 expected; scan last 64KB).
    let min = bytes.len().saturating_sub(65_536);
    let mut eocd = None;
    let mut i = bytes.len().saturating_sub(22);
    loop {
        if i + 4 <= bytes.len()
            && u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) == SIG_EOCD
        {
            eocd = Some(i);
            break;
        }
        if i == min {
            break;
        }
        if i == 0 {
            break;
        }
        i -= 1;
    }
    let eocd = eocd.ok_or_else(|| "zip: EOCD not found".to_string())?;
    let count = u16::from_le_bytes(bytes[eocd + 10..eocd + 12].try_into().unwrap()) as usize;
    let mut p = u32::from_le_bytes(bytes[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if p + 46 > bytes.len()
            || u32::from_le_bytes(bytes[p..p + 4].try_into().unwrap()) != SIG_CENTRAL
        {
            return Err("zip: bad central directory header".into());
        }
        let method = u16::from_le_bytes(bytes[p + 10..p + 12].try_into().unwrap());
        let crc = u32::from_le_bytes(bytes[p + 16..p + 20].try_into().unwrap());
        let comp_len = u32::from_le_bytes(bytes[p + 20..p + 24].try_into().unwrap()) as usize;
        let uncomp_len = u32::from_le_bytes(bytes[p + 24..p + 28].try_into().unwrap()) as usize;
        let name_len = u16::from_le_bytes(bytes[p + 28..p + 30].try_into().unwrap()) as usize;
        let extra_len = u16::from_le_bytes(bytes[p + 30..p + 32].try_into().unwrap()) as usize;
        let comment_len = u16::from_le_bytes(bytes[p + 32..p + 34].try_into().unwrap()) as usize;
        let local_off = u32::from_le_bytes(bytes[p + 42..p + 46].try_into().unwrap()) as usize;
        let name = String::from_utf8_lossy(&bytes[p + 46..p + 46 + name_len]).to_string();
        p += 46 + name_len + extra_len + comment_len;
        if local_off + 30 > bytes.len()
            || u32::from_le_bytes(bytes[local_off..local_off + 4].try_into().unwrap()) != SIG_LOCAL
        {
            return Err("zip: bad local header".into());
        }
        let l_name_len =
            u16::from_le_bytes(bytes[local_off + 26..local_off + 28].try_into().unwrap()) as usize;
        let l_extra_len =
            u16::from_le_bytes(bytes[local_off + 28..local_off + 30].try_into().unwrap()) as usize;
        let data_start = local_off + 30 + l_name_len + l_extra_len;
        if data_start + comp_len > bytes.len() {
            return Err("zip: truncated entry data".into());
        }
        let raw = &bytes[data_start..data_start + comp_len];
        let data = match method {
            0 => raw.to_vec(),
            8 => {
                let mut dec = DeflateDecoder::new(raw);
                let mut buf = Vec::with_capacity(uncomp_len);
                dec.read_to_end(&mut buf)
                    .map_err(|e| format!("zip: inflate failed: {e}"))?;
                buf
            }
            m => return Err(format!("zip: unsupported method {m}")),
        };
        if data.len() != uncomp_len || crc32(&data) != crc {
            return Err(format!("zip: size/crc mismatch for {name}"));
        }
        out.push(ZipReadEntry { name, data });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_known_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn zip_roundtrip_files_and_dirs() {
        let mut w = ZipWriter::new(1_797_868_800);
        w.add_dir("logs");
        w.add_file(
            "logs/kordwin.log",
            b"hello log line\n".repeat(40).as_slice(),
        );
        w.add_file("tiny.txt", b"x");
        w.add_file("empty.txt", b"");
        w.add_file("中文/说明.txt", "单元测试内容".as_bytes());
        assert_eq!(w.file_count(), 4);
        let bytes = w.finish();
        // Signatures present.
        assert_eq!(&bytes[0..4], b"PK\x03\x04");
        let entries = read_entries(&bytes).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "logs/",
                "logs/kordwin.log",
                "tiny.txt",
                "empty.txt",
                "中文/说明.txt"
            ]
        );
        assert_eq!(entries[1].data, b"hello log line\n".repeat(40));
        assert_eq!(entries[2].data, b"x");
        assert!(entries[3].data.is_empty());
        assert_eq!(entries[4].data, "单元测试内容".as_bytes());
        // Compressed payload is smaller than raw for the repetitive file.
        assert!(bytes.len() < 600);
        println!("ZIP roundtrip entries=5 bytes={} PASS", bytes.len());
    }

    #[test]
    fn zip_read_rejects_corruption() {
        let mut w = ZipWriter::new(1);
        w.add_file("a.txt", b"abcdef".repeat(30).as_slice());
        let mut bytes = w.finish();
        // Flip a byte inside the first entry's compressed payload.
        let name_len = u16::from_le_bytes(bytes[26..28].try_into().unwrap()) as usize;
        let data_at = 30 + name_len;
        bytes[data_at] ^= 0xFF;
        assert!(read_entries(&bytes).is_err());
    }
}
