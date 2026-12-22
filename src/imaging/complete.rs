//! Spots files that were cut short, such as a half-finished download or copy.
//!
//! macOS fills the missing part of these photos with grey and reports success,
//! so the end of the file has to be looked for here.

/// False when a file is known to end too early. Formats that macOS checks well
/// enough itself (WebP, GIF) always pass.
pub fn is_complete(bytes: &[u8]) -> bool {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        jpeg(bytes).is_some()
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(bytes).is_some()
    } else if bytes.get(4..8) == Some(b"ftyp") {
        heif(bytes).is_some()
    } else if bytes.starts_with(b"II*\0") {
        tiff(bytes, false).is_some()
    } else if bytes.starts_with(b"MM\0*") {
        tiff(bytes, true).is_some()
    } else if bytes.starts_with(b"BM") {
        bmp(bytes).is_some()
    } else {
        true
    }
}

fn number(bytes: &[u8], start: usize, length: usize) -> Option<usize> {
    let part = bytes.get(start..start.checked_add(length)?)?;
    Some(part.iter().fold(0, |total, byte| (total << 8) | usize::from(*byte)))
}

/// Walks the segments, then the picture data, until the end marker. Skipping
/// segments whole matters: a camera's embedded thumbnail has its own end marker.
fn jpeg(bytes: &[u8]) -> Option<()> {
    let mut at = 2;
    loop {
        at += bytes.get(at..)?.iter().position(|byte| *byte == 0xFF)?;
        let marker = *bytes.get(at + 1)?;
        match marker {
            0xD9 => return Some(()),
            // Another 0xFF is padding before the real marker.
            0xFF => at += 1,
            // A plain 0xFF in the picture data, or a marker with no contents.
            0x00 | 0x01 | 0xD0..=0xD8 => at += 2,
            _ => at += 2 + number(bytes, at + 2, 2)?,
        }
    }
}

/// Each chunk is a length, a name, the data and a checksum.
fn png(bytes: &[u8]) -> Option<()> {
    let mut at = 8usize;
    loop {
        let end = at.checked_add(number(bytes, at, 4)?)?.checked_add(12)?;
        let chunk = bytes.get(at..end)?;
        if &chunk[4..8] == b"IEND" {
            return Some(());
        }
        at = end;
    }
}

/// HEIC and AVIF are a row of boxes that each start with their own length.
fn heif(bytes: &[u8]) -> Option<()> {
    let mut at = 0;
    while at < bytes.len() {
        let length = match number(bytes, at, 4)? {
            // The last box may simply run to the end of the file.
            0 => return Some(()),
            1 => number(bytes, at + 8, 8)?,
            length => length,
        };
        at = at.checked_add(length.max(8))?;
    }
    (at == bytes.len()).then_some(())
}

/// A directory lists every tag. Long values, and the picture data itself, live
/// elsewhere in the file and have to be inside it.
fn tiff(bytes: &[u8], big_endian: bool) -> Option<()> {
    const STRIPS: usize = 273;
    const STRIP_LENGTHS: usize = 279;
    const TILES: usize = 324;
    const TILE_LENGTHS: usize = 325;

    let read = |start: usize, length: usize| {
        let mut part = bytes.get(start..start.checked_add(length)?)?.to_vec();
        if !big_endian {
            part.reverse();
        }
        number(&part, 0, length)
    };
    let directory = read(4, 4)?;
    let (mut starts, mut lengths) = (Vec::new(), Vec::new());
    for index in 0..read(directory, 2)? {
        let entry = directory + 2 + index * 12;
        let size = match read(entry + 2, 2)? {
            3 | 8 => 2,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 => 8,
            _ => 1,
        };
        let count = read(entry + 4, 4)?;
        let total = count.checked_mul(size)?;
        let values = if total <= 4 { entry + 8 } else { read(entry + 8, 4)? };
        bytes.get(values..values.checked_add(total)?)?;
        let list = match read(entry, 2)? {
            STRIPS | TILES => &mut starts,
            STRIP_LENGTHS | TILE_LENGTHS => &mut lengths,
            _ => continue,
        };
        *list = (0..count).map(|item| read(values + item * size, size)).collect::<Option<_>>()?;
    }
    let ends = starts.iter().zip(&lengths).map(|(start, length)| start.checked_add(*length));
    ends.into_iter().all(|end| end.is_some_and(|end| end <= bytes.len())).then_some(())
}

/// The size of plain picture data follows from the header. Compressed data has
/// no such rule, so it passes.
fn bmp(bytes: &[u8]) -> Option<()> {
    let read = |start: usize| {
        let part = bytes.get(start..start + 4)?;
        Some(u32::from_le_bytes(part.try_into().ok()?))
    };
    let (start, width, height) = (read(10)?, read(18)?, read(22)?.cast_signed().unsigned_abs());
    let (bits, compression) = (read(28)? & 0xFFFF, read(30)?);
    let is_plain = read(14)? >= 40 && matches!(compression, 0 | 3);
    let row = (u64::from(width) * u64::from(bits)).div_ceil(32) * 4;
    let end = u64::from(start).checked_add(row.checked_mul(u64::from(height))?)?;
    (!is_plain || end <= bytes.len() as u64).then_some(())
}
