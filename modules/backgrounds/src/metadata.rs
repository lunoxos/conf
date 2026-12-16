use std::{collections::HashMap, path::PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Details {
    pub name: Option<String>,
    pub artist: Option<String>,
}

pub fn load(dirs: &[PathBuf]) -> HashMap<PathBuf, Details> {
    let mut known = HashMap::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "xml"))
            .collect();
        files.sort();
        for file in files {
            let Ok(xml) = std::fs::read_to_string(&file) else {
                continue;
            };
            for (path, details) in parse_wallpapers(&xml) {
                known.entry(path).or_insert(details);
            }
        }
    }
    known
}

pub fn parse_wallpapers(xml: &str) -> Vec<(PathBuf, Details)> {
    let mut found = Vec::new();
    for block in xml.split("<wallpaper").skip(1) {
        let block = block.split("</wallpaper>").next().unwrap_or(block);
        let details = Details { name: element(block, "name"), artist: element(block, "artist") };
        for tag in ["filename", "filename-dark"] {
            if let Some(file) = element(block, tag) {
                found.push((PathBuf::from(file), details.clone()));
            }
        }
    }
    found
}

fn element(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let start = block.find(&open)? + open.len();
    let end = start + block[start..].find(&format!("</{tag}>"))?;
    let text = unescape(block[start..end].trim());
    (!text.is_empty()).then_some(text)
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

pub fn exif_artist(bytes: &[u8]) -> Option<String> {
    tiff_artist(jpeg_exif(bytes).or_else(|| png_exif(bytes))?)
}

fn jpeg_exif(bytes: &[u8]) -> Option<&[u8]> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2;
    while bytes.get(at) == Some(&0xFF) {
        let marker = *bytes.get(at + 1)?;
        let length = u16::from_be_bytes([*bytes.get(at + 2)?, *bytes.get(at + 3)?]) as usize;
        let body = bytes.get(at + 4..at + 2 + length)?;
        if marker == 0xE1 && body.starts_with(b"Exif\0\0") {
            return Some(&body[6..]);
        }
        if marker == 0xDA {
            return None;
        }
        at += 2 + length;
    }
    None
}

fn png_exif(bytes: &[u8]) -> Option<&[u8]> {
    png_chunks(bytes).find_map(|(kind, data)| (kind == b"eXIf").then_some(data))
}

pub fn png_text(bytes: &[u8], key: &str) -> Option<String> {
    png_chunks(bytes).find_map(|(kind, data)| {
        let (found, value) = data.split_at(data.iter().position(|&byte| byte == 0)?);
        (kind == b"tEXt" && found == key.as_bytes()).then(|| String::from_utf8_lossy(&value[1..]).into_owned())
    })
}

fn png_chunks(bytes: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut at = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") { 8 } else { bytes.len() };
    std::iter::from_fn(move || {
        let header = bytes.get(at..at + 8)?;
        let length = u32::from_be_bytes(header[..4].try_into().ok()?) as usize;
        let data = bytes.get(at + 8..(at + 8).checked_add(length)?)?;
        at += 12 + length;
        (&header[4..] != b"IEND").then_some((&header[4..], data))
    })
}

fn tiff_artist(tiff: &[u8]) -> Option<String> {
    let big_endian = match tiff.get(..2)? {
        b"MM" => true,
        b"II" => false,
        _ => return None,
    };
    let u16_at = |at: usize| {
        let bytes = [*tiff.get(at)?, *tiff.get(at + 1)?];
        Some(if big_endian { u16::from_be_bytes(bytes) } else { u16::from_le_bytes(bytes) })
    };
    let u32_at = |at: usize| {
        let bytes: [u8; 4] = tiff.get(at..at + 4)?.try_into().ok()?;
        Some(if big_endian { u32::from_be_bytes(bytes) } else { u32::from_le_bytes(bytes) })
    };
    let ifd = u32_at(4)? as usize;
    for index in 0..u16_at(ifd)? as usize {
        let entry = ifd + 2 + index * 12;
        if u16_at(entry)? != 0x013B {
            continue;
        }
        let length = u32_at(entry + 4)? as usize;
        let start = if length <= 4 { entry + 8 } else { u32_at(entry + 8)? as usize };
        let raw = tiff.get(start..start.checked_add(length)?)?;
        let text = String::from_utf8_lossy(raw).trim_end_matches('\0').trim().to_string();
        return (!text.is_empty()).then_some(text);
    }
    None
}

#[cfg(test)]
#[path = "../tests/metadata.rs"]
mod tests;
