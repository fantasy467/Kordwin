//! Minimal fragmented MP4 (ftyp/moov/moof/mdat) parser for YouTube-style DASH AAC
//! streams: extracts AAC AudioSpecificConfig from moov and per-sample offsets from
//! each moof/traf/tfhd/tfdt/trun. Pure parsing; no network/log secrets.

#[derive(Clone, Debug)]
pub struct BoxHeader {
    pub offset: u64,
    pub size: u64,
    pub kind: [u8; 4],
    pub header_len: u64,
}

fn be_u32(b: &[u8], off: usize) -> Option<u32> {
    b.get(off..off + 4)?.try_into().ok().map(u32::from_be_bytes)
}

fn be_u64(b: &[u8], off: usize) -> Option<u64> {
    b.get(off..off + 8)?.try_into().ok().map(u64::from_be_bytes)
}

/// Parse a box header at `off` within `data` (absolute file offset `base`).
pub fn parse_box(data: &[u8], off: usize, base: u64) -> Option<BoxHeader> {
    let size32 = be_u32(data, off)? as u64;
    let kind: [u8; 4] = data.get(off + 4..off + 8)?.try_into().ok()?;
    let (size, header_len) = if size32 == 1 {
        (be_u64(data, off + 8)?, 16u64)
    } else if size32 == 0 {
        ((data.len() - off) as u64, 8u64)
    } else {
        (size32, 8u64)
    };
    if size < header_len {
        return None;
    }
    Some(BoxHeader {
        offset: base + off as u64,
        size,
        kind,
        header_len,
    })
}

pub fn top_level_boxes(data: &[u8], base: u64) -> Vec<BoxHeader> {
    let mut out = Vec::new();
    let mut off = 0usize;
    while off + 8 <= data.len() {
        let Some(h) = parse_box(data, off, base) else {
            break;
        };
        let total = h.size as usize;
        let payload_off = off + h.header_len as usize;
        out.push(h.clone());
        if total == 0 || off + total > data.len() {
            // Partial box at end of currently downloaded head: stop.
            let _ = payload_off;
            break;
        }
        off += total;
    }
    out
}

#[derive(Clone, Debug)]
pub struct Sample {
    pub offset: u64,
    pub size: u32,
    pub duration: u32,
    pub timestamp: u64,
}

#[derive(Clone, Debug)]
pub struct FragInit {
    pub moov_end: u64,
    pub track_id: u32,
    pub timescale: u32,
    pub sample_rate: u32,
    pub channels: u16,
    pub asc: Vec<u8>,
    pub fragmented: bool,
}

fn find_child(
    data: &[u8],
    start: usize,
    end: usize,
    kind: &[u8; 4],
    base: u64,
) -> Option<BoxHeader> {
    let mut off = start;
    while off + 8 <= end {
        let h = parse_box(data, off, base)?;
        if &h.kind == kind {
            return Some(h);
        }
        let total = h.size as usize;
        if total < 8 || off + total > end {
            break;
        }
        off += total;
    }
    None
}

fn box_payload<'a>(data: &'a [u8], h: &BoxHeader, base: u64) -> Option<&'a [u8]> {
    let off = (h.offset - base) as usize + h.header_len as usize;
    let end = (h.offset - base) as usize + h.size as usize;
    data.get(off..end.min(data.len()))
}

fn find_desc(data: &[u8], start: usize, end: usize, want_tag: u8) -> Option<Vec<u8>> {
    let mut i = start;
    while i + 2 <= end {
        let tag = data[i];
        i += 1;
        // variable-length descriptor size (7-bit groups, max 4 bytes)
        let mut len = 0usize;
        for _ in 0..4 {
            if i >= end {
                return None;
            }
            let b = data[i];
            i += 1;
            len = (len << 7) | (b & 0x7f) as usize;
            if b & 0x80 == 0 {
                break;
            }
        }
        if i + len > end {
            return None;
        }
        if tag == want_tag {
            return Some(data[i..i + len].to_vec());
        }
        // descend into container descriptors (ES_Descriptor=3, DecoderConfig=4)
        if tag == 0x03 && len >= 3 {
            let flags = data[i + 2];
            let mut sub = i + 3;
            if flags & 0x80 != 0 {
                sub += 2;
            }
            if flags & 0x40 != 0 {
                sub += data.get(sub).copied().unwrap_or(0) as usize + 1;
            }
            if flags & 0x20 != 0 {
                sub += 2;
            }
            if let Some(v) = find_desc(data, sub, i + len, want_tag) {
                return Some(v);
            }
        } else if tag == 0x04 && len >= 13 {
            if let Some(v) = find_desc(data, i + 13, i + len, want_tag) {
                return Some(v);
            }
        }
        i += len;
    }
    None
}

fn parse_stsd(data: &[u8], h: &BoxHeader, base: u64) -> Option<(u32, u16, Vec<u8>)> {
    let p = box_payload(data, h, base)?;
    if p.len() < 8 {
        return None;
    }
    let entry_count = be_u32(p, 4)?;
    let mut off = 8usize;
    for _ in 0..entry_count.min(8) {
        let e = parse_box(p, off, 0)?;
        if &e.kind == b"mp4a" && off + (e.size as usize) <= p.len() {
            let payload = off + 8;
            let end = off + e.size as usize;
            if payload + 28 > end {
                return None;
            }
            let channels = u16::from_be_bytes([p[payload + 16], p[payload + 17]]);
            let sr_fixed = be_u32(p, payload + 24)?;
            let sample_rate = (sr_fixed >> 16).max(8000);
            // find esds among children of mp4a
            let mut co = payload + 28;
            while co + 8 <= end {
                let ch = parse_box(p, co, 0)?;
                if &ch.kind == b"esds" {
                    let cp = co + 8;
                    let ce = co + (ch.size as usize).min(end - co);
                    if cp + 4 <= ce {
                        if let Some(asc) = find_desc(p, cp + 4, ce, 0x05) {
                            return Some((sample_rate, channels.max(1), asc));
                        }
                    }
                }
                let step = ch.size as usize;
                if step < 8 {
                    break;
                }
                co += step;
            }
        }
        let step = e.size as usize;
        if step < 8 {
            break;
        }
        off += step;
    }
    None
}

fn parse_trak(data: &[u8], trak: &BoxHeader, base: u64, fragmented: bool) -> Option<FragInit> {
    let trak_off = (trak.offset - base) as usize;
    let trak_end = (trak.offset - base) as usize + trak.size as usize;
    let tkhd = find_child(data, trak_off + 8, trak_end.min(data.len()), b"tkhd", base)?;
    let tkhd_p = box_payload(data, &tkhd, base)?;
    let ver = *tkhd_p.first()?;
    let tid_off = if ver == 1 { 20 } else { 12 };
    let track_id = be_u32(tkhd_p, tid_off)?;
    let mdia = find_child(data, trak_off + 8, trak_end.min(data.len()), b"mdia", base)?;
    let mdia_off = (mdia.offset - base) as usize;
    let mdia_end = mdia_off + mdia.size as usize;
    let mdhd = find_child(data, mdia_off + 8, mdia_end.min(data.len()), b"mdhd", base)?;
    let mdhd_p = box_payload(data, &mdhd, base)?;
    let mdhd_ver = *mdhd_p.first()?;
    let timescale = if mdhd_ver == 1 {
        be_u32(mdhd_p, 20)?
    } else {
        be_u32(mdhd_p, 12)?
    };
    let minf = find_child(data, mdia_off + 8, mdia_end.min(data.len()), b"minf", base)?;
    let minf_off = (minf.offset - base) as usize;
    let minf_end = minf_off + minf.size as usize;
    let stbl = find_child(data, minf_off + 8, minf_end.min(data.len()), b"stbl", base)?;
    let stbl_off = (stbl.offset - base) as usize;
    let stbl_end = stbl_off + stbl.size as usize;
    let stsd = find_child(data, stbl_off + 8, stbl_end.min(data.len()), b"stsd", base)?;
    let (sample_rate, channels, asc) = parse_stsd(data, &stsd, base)?;
    Some(FragInit {
        moov_end: 0,
        track_id,
        timescale: timescale.max(1),
        sample_rate,
        channels,
        asc,
        fragmented,
    })
}

/// Parse a file header buffer (must include complete moov). Returns None if not
/// fragmented or moov/stsd/esds missing (caller falls back to Symphonia probe).
pub fn parse_init(data: &[u8]) -> Option<FragInit> {
    let boxes = top_level_boxes(data, 0);
    let moov = boxes.iter().find(|b| &b.kind == b"moov")?;
    if moov.offset + moov.size > data.len() as u64 {
        return None;
    }
    let moov_off = moov.offset as usize;
    let moov_end = moov.offset as usize + moov.size as usize;
    let fragmented = find_child(data, moov_off + 8, moov_end, b"mvex", 0).is_some()
        || boxes.iter().any(|b| &b.kind == b"moof");
    if !fragmented {
        return None;
    }
    let mut off = moov_off + 8;
    while off + 8 <= moov_end {
        let h = parse_box(data, off, 0)?;
        if &h.kind == b"trak" {
            if let Some(mut init) = parse_trak(data, &h, 0, true) {
                init.moov_end = moov.offset + moov.size;
                return Some(init);
            }
        }
        let step = h.size as usize;
        if step < 8 {
            break;
        }
        off += step;
    }
    None
}

/// Parse one complete `moof` box and return its samples with absolute file offsets.
pub fn parse_moof(moof: &[u8], moof_offset: u64, init_timescale: u32) -> Vec<Sample> {
    let Some(moof_h) = parse_box(moof, 0, moof_offset) else {
        return Vec::new();
    };
    if &moof_h.kind != b"moof" || moof.len() < moof_h.size as usize {
        return Vec::new();
    }
    let mut samples = Vec::new();
    let mut off = moof_h.header_len as usize;
    let moof_end = moof_h.size as usize;
    while off + 8 <= moof_end {
        let Some(traf) = parse_box(moof, off, moof_offset) else {
            break;
        };
        if &traf.kind == b"traf" {
            let p_off = off + traf.header_len as usize;
            let p_end = (off + traf.size as usize).min(moof_end);
            parse_traf(
                moof,
                p_off,
                p_end,
                moof_offset,
                init_timescale,
                &mut samples,
            );
        }
        let step = traf.size as usize;
        if step < 8 {
            break;
        }
        off += step;
    }
    samples
}

fn parse_traf(
    data: &[u8],
    start: usize,
    end: usize,
    moof_offset: u64,
    init_timescale: u32,
    out: &mut Vec<Sample>,
) {
    let mut off = start;
    let mut base_offset = moof_offset;
    let mut def_dur = 0u32;
    let mut def_size = 0u32;
    let mut base_time = 0u64;
    let mut has_tfdt = false;
    let mut truns: Vec<(usize, usize)> = Vec::new();
    let mut track_id = 0u32;
    while off + 8 <= end {
        let Some(h) = parse_box(data, off, moof_offset) else {
            break;
        };
        let p = (off + h.header_len as usize).min(end);
        let pe = (off + h.size as usize).min(end);
        match &h.kind {
            b"tfhd" if pe >= p + 8 => {
                let flags = be_u32(data, p).unwrap_or(0);
                track_id = be_u32(data, p + 4).unwrap_or(0);
                let mut q = p + 8;
                if flags & 0x01 != 0 && q + 8 <= pe {
                    base_offset = be_u64(data, q).unwrap_or(moof_offset);
                    q += 8;
                }
                if flags & 0x02 != 0 {
                    q += 4;
                }
                if flags & 0x08 != 0 && q + 4 <= pe {
                    def_dur = be_u32(data, q).unwrap_or(0);
                    q += 4;
                }
                if flags & 0x10 != 0 && q + 4 <= pe {
                    def_size = be_u32(data, q).unwrap_or(0);
                    q += 4;
                }
                if flags & 0x20 != 0 {
                    q += 4;
                }
                let _ = q;
            }
            b"tfdt" if pe >= p + 8 => {
                let ver = data[p];
                base_time = if ver == 1 {
                    be_u64(data, p + 4).unwrap_or(0)
                } else {
                    be_u32(data, p + 4).unwrap_or(0) as u64
                };
                has_tfdt = true;
            }
            b"trun" => truns.push((p, pe)),
            _ => {}
        }
        let step = h.size as usize;
        if step < 8 {
            break;
        }
        off += step;
    }
    let _ = (track_id, init_timescale);
    let mut ts = if has_tfdt { base_time } else { 0 };
    for (p, pe) in truns {
        if p + 8 > pe {
            continue;
        }
        let flags = be_u32(data, p).unwrap_or(0);
        let count = be_u32(data, p + 4).unwrap_or(0) as usize;
        let mut q = p + 8;
        let mut data_offset: i64 = 0;
        if flags & 0x01 != 0 && q + 4 <= pe {
            data_offset = i32::from_be_bytes(data[q..q + 4].try_into().unwrap()) as i64;
            q += 4;
        }
        if flags & 0x04 != 0 && q + 4 <= pe {
            q += 4;
        }
        let mut sample_off = (base_offset as i64 + data_offset).max(0) as u64;
        for _ in 0..count.min(2_000_000) {
            if q + 4 > pe {
                break;
            }
            let (dur, size) = {
                let mut dur = def_dur;
                let mut size = def_size;
                if flags & 0x100 != 0 && q + 4 <= pe {
                    dur = be_u32(data, q).unwrap_or(dur);
                    q += 4;
                }
                if flags & 0x200 != 0 && q + 4 <= pe {
                    size = be_u32(data, q).unwrap_or(size);
                    q += 4;
                }
                if flags & 0x400 != 0 && q + 4 <= pe {
                    q += 4;
                }
                if flags & 0x800 != 0 && q + 4 <= pe {
                    q += 4;
                }
                (dur, size)
            };
            if size == 0 {
                break;
            }
            out.push(Sample {
                offset: sample_off,
                size,
                duration: dur.max(1),
                timestamp: ts,
            });
            sample_off += size as u64;
            ts += dur as u64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fragmented_fixture_init_and_moof_samples() {
        let data = include_bytes!("../fixtures/frag_short.m4a");
        let init = parse_init(data).expect("fragmented init");
        assert_eq!(init.sample_rate, 44100);
        assert_eq!(init.channels, 2);
        assert!(init.asc.len() >= 2);
        assert!(init.fragmented);
        assert!(init.moov_end > 0);
        let boxes = top_level_boxes(data, 0);
        assert!(boxes.iter().any(|b| &b.kind == b"moof"));
        let moof = boxes.iter().find(|b| &b.kind == b"moof").unwrap();
        let moof_bytes = &data[moof.offset as usize..(moof.offset + moof.size) as usize];
        let samples = parse_moof(moof_bytes, moof.offset, init.timescale);
        assert!(!samples.is_empty());
        assert!(samples
            .iter()
            .all(|s| s.offset >= moof.offset && s.size > 0));
        assert!(samples[0].offset + samples[0].size as u64 <= data.len() as u64);
    }
}
