//! Minimal ZIP central-directory reader used for theme package validation.
//!
//! The `zip` crate's archive index keys entries by file name and therefore
//! silently merges duplicate entry names, which would hide the "duplicate
//! file" rule and undercount entries. This reader follows the central
//! directory exactly as stored, preserving duplicates and order, and extracts
//! entries (stored or deflated) with a hard byte budget.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Clone, Debug)]
pub struct ZipEntry {
    pub name: String,
    pub size: u64,
    pub comp_size: u64,
    pub method: u16,
    pub local_header_offset: u64,
    pub is_dir: bool,
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}
fn u64_at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3], b[i + 4], b[i + 5], b[i + 6], b[i + 7]])
}

/// Reads the central directory entries in archive order.
pub fn read_entries(path: &Path) -> Result<Vec<ZipEntry>, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let file_len = file.metadata().map_err(|e| e.to_string())?.len();
    if file_len < 22 {
        return Err("not a zip".into());
    }
    let tail_len = file_len.min(65_557) as usize;
    let mut tail = vec![0u8; tail_len];
    file.seek(SeekFrom::Start(file_len - tail_len as u64)).map_err(|e| e.to_string())?;
    file.read_exact(&mut tail).map_err(|e| e.to_string())?;
    // Find the End Of Central Directory record (last occurrence).
    let eocd = (0..=tail_len - 22)
        .rev()
        .find(|&i| tail[i] == 0x50 && tail[i + 1] == 0x4b && tail[i + 2] == 0x05 && tail[i + 3] == 0x06)
        .ok_or_else(|| "missing end of central directory".to_string())?;
    let mut count = u16_at(&tail, eocd + 10) as u64;
    let mut cd_size = u32_at(&tail, eocd + 12) as u64;
    let mut cd_offset = u32_at(&tail, eocd + 16) as u64;

    if count == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
        // ZIP64: the locator sits immediately before the EOCD.
        if eocd >= 20 {
            let loc = &tail[eocd - 20..eocd];
            if u32_at(loc, 0) == 0x0706_4b50 {
                let z64_offset = u64_at(loc, 8);
                file.seek(SeekFrom::Start(z64_offset)).map_err(|e| e.to_string())?;
                let mut z = [0u8; 56];
                file.read_exact(&mut z).map_err(|e| e.to_string())?;
                if u32_at(&z, 0) == 0x0606_4b50 {
                    count = u64_at(&z, 32);
                    cd_size = u64_at(&z, 40);
                    cd_offset = u64_at(&z, 48);
                }
            }
        }
    }
    if count > 100_000 || cd_size > 64 * 1024 * 1024 {
        return Err("central directory too large".into());
    }
    file.seek(SeekFrom::Start(cd_offset)).map_err(|e| e.to_string())?;
    let mut cd = vec![0u8; cd_size as usize];
    file.read_exact(&mut cd).map_err(|e| e.to_string())?;

    let mut entries = Vec::with_capacity(count as usize);
    let mut pos = 0usize;
    for _ in 0..count {
        if pos + 46 > cd.len() || u32_at(&cd, pos) != 0x0201_4b50 {
            return Err("invalid central directory".into());
        }
        let flags = u16_at(&cd, pos + 8);
        let method = u16_at(&cd, pos + 10);
        let mut size = u32_at(&cd, pos + 24) as u64;
        let mut comp_size = u32_at(&cd, pos + 20) as u64;
        let name_len = u16_at(&cd, pos + 28) as usize;
        let extra_len = u16_at(&cd, pos + 30) as usize;
        let comment_len = u16_at(&cd, pos + 32) as usize;
        let mut offset = u32_at(&cd, pos + 42) as u64;
        let name_start = pos + 46;
        if name_start + name_len + extra_len + comment_len > cd.len() {
            return Err("invalid central directory entry".into());
        }
        let name_bytes = &cd[name_start..name_start + name_len];
        // ZIP64 extended information extra field (id 0x0001).
        if size == 0xFFFF_FFFF || comp_size == 0xFFFF_FFFF || offset == 0xFFFF_FFFF {
            let extra = &cd[name_start + name_len..name_start + name_len + extra_len];
            let mut p = 0usize;
            while p + 4 <= extra.len() {
                let id = u16_at(extra, p);
                let len = u16_at(extra, p + 2) as usize;
                if p + 4 + len > extra.len() {
                    break;
                }
                if id == 0x0001 {
                    let mut q = p + 4;
                    if size == 0xFFFF_FFFF && q + 8 <= p + 4 + len {
                        size = u64_at(extra, q);
                        q += 8;
                    }
                    if comp_size == 0xFFFF_FFFF && q + 8 <= p + 4 + len {
                        comp_size = u64_at(extra, q);
                        q += 8;
                    }
                    if offset == 0xFFFF_FFFF && q + 8 <= p + 4 + len {
                        offset = u64_at(extra, q);
                    }
                    break;
                }
                p += 4 + len;
            }
        }
        let name = decode_name(name_bytes, flags);
        let is_dir = name.ends_with('/') || name.ends_with('\\');
        entries.push(ZipEntry {
            name,
            size,
            comp_size,
            method,
            local_header_offset: offset,
            is_dir,
        });
        pos = name_start + name_len + extra_len + comment_len;
    }
    Ok(entries)
}

fn decode_name(bytes: &[u8], flags: u16) -> String {
    if flags & 0x0800 != 0 {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    // Many Windows tools store UTF-8 names without setting the UTF-8 flag.
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => {
            // CP437 fallback for legacy archives.
            const CP437_HIGH: [char; 128] = [
                'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', 'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', '¢', '£', '¥', '₧', 'ƒ',
                'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡', '«', '»', '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕', '╣', '║', '╗', '╝', '╜', '╛', '┐',
                '└', '┴', '┬', '├', '─', '┼', '╞', '╟', '╚', '╔', '╩', '╦', '╠', '═', '╬', '╧', '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█', '▄', '▌', '▐', '▀',
                'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', 'φ', 'ε', '∩', '≡', '±', '≥', '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', '\u{a0}',
            ];
            bytes
                .iter()
                .map(|&b| if b < 0x80 { b as char } else { CP437_HIGH[(b - 0x80) as usize] })
                .collect()
        }
    }
}

/// Opens an entry's decompressed bytes, refusing more than `max_bytes`.
pub fn read_entry_data(path: &Path, entry: &ZipEntry, max_bytes: u64) -> Result<Vec<u8>, ReadLimitError> {
    let mut file = File::open(path).map_err(|e| ReadLimitError::Other(e.to_string()))?;
    file.seek(SeekFrom::Start(entry.local_header_offset)).map_err(|e| ReadLimitError::Other(e.to_string()))?;
    let mut local = [0u8; 30];
    file.read_exact(&mut local).map_err(|e| ReadLimitError::Other(e.to_string()))?;
    if u32_at(&local, 0) != 0x0403_4b50 {
        return Err(ReadLimitError::Other("invalid local file header".into()));
    }
    let name_len = u16_at(&local, 26) as u64;
    let extra_len = u16_at(&local, 28) as u64;
    let data_offset = entry.local_header_offset + 30 + name_len + extra_len;
    file.seek(SeekFrom::Start(data_offset)).map_err(|e| ReadLimitError::Other(e.to_string()))?;
    let limited = file.take(entry.comp_size);
    let mut out = Vec::new();
    match entry.method {
        0 => {
            if entry.comp_size > max_bytes {
                return Err(ReadLimitError::TooLarge);
            }
            limited.take(max_bytes + 1).read_to_end(&mut out).map_err(|e| ReadLimitError::Other(e.to_string()))?;
        }
        8 => {
            let decoder = flate2::read::DeflateDecoder::new(limited);
            decoder.take(max_bytes + 1).read_to_end(&mut out).map_err(|e| ReadLimitError::Other(e.to_string()))?;
        }
        other => return Err(ReadLimitError::Other(format!("unsupported compression method {other}"))),
    }
    if out.len() as u64 > max_bytes {
        return Err(ReadLimitError::TooLarge);
    }
    Ok(out)
}

#[derive(Debug)]
pub enum ReadLimitError {
    TooLarge,
    Other(String),
}
