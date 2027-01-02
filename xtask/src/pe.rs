//! Minimal PE (Portable Executable) reader for packaging verification.
//! Parses machine, subsystem and the import table DLL names using std only.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeInfo {
    /// COFF machine (0x8664 = x86-64, 0x14c = x86, 0xaa64 = arm64).
    pub machine: u16,
    /// Optional-header subsystem (2 = Windows GUI, 3 = Windows CUI/console).
    pub subsystem: u16,
    /// Imported DLL names in first-seen order (deduplicated).
    pub dlls: Vec<String>,
}

fn rd16(b: &[u8], off: usize) -> Result<u16, String> {
    b.get(off..off + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or_else(|| format!("pe: truncated at {off}"))
}

fn rd32(b: &[u8], off: usize) -> Result<u32, String> {
    b.get(off..off + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| format!("pe: truncated at {off}"))
}

fn cstr(b: &[u8], off: usize) -> Result<String, String> {
    if off >= b.len() {
        return Err(format!("pe: string offset {off} out of range"));
    }
    let end = b[off..]
        .iter()
        .position(|&c| c == 0)
        .map(|p| off + p)
        .unwrap_or(b.len());
    Ok(String::from_utf8_lossy(&b[off..end]).into_owned())
}

struct Section {
    va: u32,
    vsize: u32,
    raw_ptr: u32,
    raw_size: u32,
}

fn rva_to_off(sections: &[Section], rva: u32) -> Option<usize> {
    for s in sections {
        let span = s.vsize.max(s.raw_size);
        if rva >= s.va && rva < s.va.saturating_add(span) {
            return Some((s.raw_ptr + (rva - s.va)) as usize);
        }
    }
    None
}

/// Parse a PE image (PE32 or PE32+) and return machine / subsystem / imports.
pub fn parse_pe(bytes: &[u8]) -> Result<PeInfo, String> {
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return Err("pe: missing MZ header".into());
    }
    let e_lfanew = rd32(bytes, 0x3C)? as usize;
    if bytes.get(e_lfanew..e_lfanew + 4) != Some(b"PE\0\0") {
        return Err("pe: missing PE signature".into());
    }
    let coff = e_lfanew + 4;
    let machine = rd16(bytes, coff)?;
    let num_sections = rd16(bytes, coff + 2)? as usize;
    let opt_size = rd16(bytes, coff + 16)? as usize;
    let opt = coff + 20;
    let magic = rd16(bytes, opt)?;
    let (subsystem_off, dd_off, num_dd_off) = match magic {
        0x20B => (68, 112, 108), // PE32+
        0x10B => (68, 96, 92),   // PE32
        m => return Err(format!("pe: unknown optional header magic {m:#x}")),
    };
    let subsystem = rd16(bytes, opt + subsystem_off)?;
    let num_dd = rd32(bytes, opt + num_dd_off)? as usize;
    // Import table = data directory index 1.
    let (import_rva, import_size) = if num_dd > 1 {
        let d = opt + dd_off + 8;
        (rd32(bytes, d)?, rd32(bytes, d + 4)?)
    } else {
        (0, 0)
    };
    // Section table follows the optional header.
    let sec_base = opt + opt_size;
    let mut sections = Vec::with_capacity(num_sections);
    for i in 0..num_sections {
        let s = sec_base + i * 40;
        sections.push(Section {
            vsize: rd32(bytes, s + 8)?,
            va: rd32(bytes, s + 12)?,
            raw_size: rd32(bytes, s + 16)?,
            raw_ptr: rd32(bytes, s + 20)?,
        });
    }
    let mut dlls: Vec<String> = Vec::new();
    if import_rva != 0 && import_size != 0 {
        let Some(start) = rva_to_off(&sections, import_rva) else {
            return Err("pe: import directory RVA not mapped".into());
        };
        let mut p = start;
        // IMAGE_IMPORT_DESCRIPTOR is 20 bytes; zeroed descriptor terminates.
        loop {
            if p + 20 > bytes.len() {
                break;
            }
            let desc = &bytes[p..p + 20];
            if desc.iter().all(|&b| b == 0) {
                break;
            }
            let name_rva = rd32(bytes, p + 12)?;
            if name_rva != 0 {
                if let Some(off) = rva_to_off(&sections, name_rva) {
                    let dll = cstr(bytes, off)?;
                    if !dll.is_empty() && !dlls.iter().any(|d| d.eq_ignore_ascii_case(&dll)) {
                        dlls.push(dll);
                    }
                }
            }
            p += 20;
        }
    }
    Ok(PeInfo {
        machine,
        subsystem,
        dlls,
    })
}

pub fn machine_name(machine: u16) -> &'static str {
    match machine {
        0x8664 => "x86-64",
        0x14c => "x86",
        0xAA64 => "arm64",
        _ => "unknown",
    }
}

pub fn subsystem_name(subsystem: u16) -> &'static str {
    match subsystem {
        2 => "Windows GUI",
        3 => "Windows CUI (console)",
        _ => "other",
    }
}

pub fn has_dll_ci(dlls: &[String], name: &str) -> bool {
    dlls.iter().any(|d| d.eq_ignore_ascii_case(name))
}

/// MinGW runtime DLLs that must never be imported (must link msvcrt only).
pub fn mingw_runtime_dlls(dlls: &[String]) -> Vec<String> {
    dlls.iter()
        .filter(|d| {
            let l = d.to_ascii_lowercase();
            l.starts_with("libgcc")
                || l.starts_with("libwinpthread")
                || l.starts_with("libstdc++")
                || l.starts_with("libssp")
        })
        .cloned()
        .collect()
}

#[cfg(test)]
pub(crate) mod testutil {
    /// Build a tiny synthetic PE32+ image with a `.idata` import table.
    pub fn synth_pe(subsystem: u16, machine: u16, dlls: &[&str]) -> Vec<u8> {
        // Layout: 0x000 MZ/headers, optional at 0x80, sections at ..., .idata at 0x400.
        let e_lfanew = 0x80usize;
        let opt = e_lfanew + 4 + 20;
        let opt_size = 240usize; // PE32+ optional header size
        let sec_base = opt + opt_size;
        let idata_rva = 0x1000u32;
        let idata_raw = 0x400usize;
        let mut b = vec![0u8; 0x1000];
        b[0..2].copy_from_slice(b"MZ");
        b[0x3C..0x40].copy_from_slice(&(e_lfanew as u32).to_le_bytes());
        b[e_lfanew..e_lfanew + 4].copy_from_slice(b"PE\0\0");
        let coff = e_lfanew + 4;
        b[coff..coff + 2].copy_from_slice(&machine.to_le_bytes());
        b[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes()); // 1 section
        b[coff + 16..coff + 18].copy_from_slice(&(opt_size as u16).to_le_bytes());
        b[opt..opt + 2].copy_from_slice(&0x20Bu16.to_le_bytes());
        b[opt + 68..opt + 70].copy_from_slice(&subsystem.to_le_bytes());
        b[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());
        // DataDirectory[1] = import table
        b[opt + 112 + 8..opt + 112 + 12].copy_from_slice(&idata_rva.to_le_bytes());
        b[opt + 112 + 12..opt + 112 + 16].copy_from_slice(&100u32.to_le_bytes());
        // Section header: .idata
        let s = sec_base;
        b[s..s + 6].copy_from_slice(b".idata");
        b[s + 8..s + 12].copy_from_slice(&0x800u32.to_le_bytes());
        b[s + 12..s + 16].copy_from_slice(&idata_rva.to_le_bytes());
        b[s + 16..s + 20].copy_from_slice(&0x800u32.to_le_bytes());
        b[s + 20..s + 24].copy_from_slice(&(idata_raw as u32).to_le_bytes());
        // Import descriptors (20 bytes each + terminating zero descriptor).
        let names_base = 0x600usize;
        let mut name_rva = idata_rva + (names_base - idata_raw) as u32;
        for (i, dll) in dlls.iter().enumerate() {
            let d = idata_raw + i * 20;
            b[d + 12..d + 16].copy_from_slice(&name_rva.to_le_bytes());
            let nb = dll.as_bytes();
            b[names_base + i * 32..names_base + i * 32 + nb.len()].copy_from_slice(nb);
            // null terminator already zero
            name_rva += 32;
        }
        b
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::synth_pe;
    use super::*;

    #[test]
    fn parses_gui_subsystem_and_imports() {
        let pe = synth_pe(
            2,
            0x8664,
            &["WebView2Loader.dll", "crypt32.dll", "kernel32.dll"],
        );
        let info = parse_pe(&pe).unwrap();
        assert_eq!(info.machine, 0x8664);
        assert_eq!(info.subsystem, 2);
        assert_eq!(subsystem_name(info.subsystem), "Windows GUI");
        assert_eq!(machine_name(info.machine), "x86-64");
        assert_eq!(
            info.dlls,
            vec!["WebView2Loader.dll", "crypt32.dll", "kernel32.dll"]
        );
        assert!(has_dll_ci(&info.dlls, "webview2loader.DLL"));
        assert!(mingw_runtime_dlls(&info.dlls).is_empty());
    }

    #[test]
    fn detects_console_and_mingw_runtime() {
        let pe = synth_pe(
            3,
            0x8664,
            &["libgcc_s_seh-1.dll", "libwinpthread-1.dll", "msvcrt.dll"],
        );
        let info = parse_pe(&pe).unwrap();
        assert_eq!(info.subsystem, 3);
        assert_eq!(subsystem_name(info.subsystem), "Windows CUI (console)");
        let bad = mingw_runtime_dlls(&info.dlls);
        assert_eq!(bad, vec!["libgcc_s_seh-1.dll", "libwinpthread-1.dll"]);
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_pe(b"not a pe").is_err());
        assert!(parse_pe(&[]).is_err());
    }
}
