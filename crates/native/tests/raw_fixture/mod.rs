#![allow(dead_code)]
//! The camera RAW fixtures, built from bytes inside the suite: a small little-endian TIFF
//! writer and the minimal monochrome DNG the RAW tests decode (`raw.rs`, `raw_budget.rs`).
//!
//! A fixture with no external artwork can live in the suite, and it is the only honest way to
//! pin a decoder's output digit-for-digit: the bytes are the test's own, so a digest of what
//! the reader answers is a fact about the reader, not about somebody's photograph. The public
//! camera RAW samples stay out of git the way every real picture in this suite does
//! (`DIGUP_RAW_FIXTURES`), and they ride the same writer's pin: `dng` is the shape, the
//! samples are the families.
//!
//! Tag numbers are spelled as `flashraw_core::tiff::tags` spells them — the reader that
//! decodes the file decides what the file must carry, and it reads these.

use std::path::{Path, PathBuf};

use sha2::{Digest as _, Sha256};

pub fn digest(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub mod tag {
    pub const IMAGE_WIDTH: u16 = 0x0100;
    pub const IMAGE_LENGTH: u16 = 0x0101;
    pub const BITS_PER_SAMPLE: u16 = 0x0102;
    pub const COMPRESSION: u16 = 0x0103;
    pub const PHOTOMETRIC: u16 = 0x0106;
    pub const MAKE: u16 = 0x010F;
    pub const MODEL: u16 = 0x0110;
    pub const STRIP_OFFSETS: u16 = 0x0111;
    pub const ORIENTATION: u16 = 0x0112;
    pub const SAMPLES_PER_PIXEL: u16 = 0x0115;
    pub const ROWS_PER_STRIP: u16 = 0x0116;
    pub const STRIP_BYTE_COUNTS: u16 = 0x0117;
    pub const DNG_VERSION: u16 = 0xC612;
    pub const UNIQUE_CAMERA_MODEL: u16 = 0xC614;
    pub const BLACK_LEVEL: u16 = 0xC61A;
    pub const WHITE_LEVEL: u16 = 0xC61D;
    pub const COLOR_MATRIX1: u16 = 0xC621;
    pub const COLOR_MATRIX2: u16 = 0xC622;
    pub const CAMERA_CALIBRATION1: u16 = 0xC623;
    pub const CAMERA_CALIBRATION2: u16 = 0xC624;
    pub const BASELINE_EXPOSURE: u16 = 0xC62A;
}

/// One directory entry: tag, TIFF type, count, and the value bytes as stored (little-endian).
pub struct Entry {
    tag: u16,
    typ: u16,
    count: u32,
    value: Vec<u8>,
}

pub fn short(tag: u16, v: &[u16]) -> Entry {
    Entry {
        tag,
        typ: 3,
        count: v.len() as u32,
        value: v.iter().flat_map(|x| x.to_le_bytes()).collect(),
    }
}

pub fn long(tag: u16, v: &[u32]) -> Entry {
    Entry {
        tag,
        typ: 4,
        count: v.len() as u32,
        value: v.iter().flat_map(|x| x.to_le_bytes()).collect(),
    }
}

pub fn ascii(tag: u16, s: &str) -> Entry {
    let mut value = s.as_bytes().to_vec();
    value.push(0);
    Entry {
        tag,
        typ: 2,
        count: value.len() as u32,
        value,
    }
}

pub fn byte(tag: u16, v: &[u8]) -> Entry {
    Entry {
        tag,
        typ: 1,
        count: v.len() as u32,
        value: v.to_vec(),
    }
}

/// SRATIONAL (type 10): the signed rational the DNG spec writes its matrices and black levels in.
pub fn srational(tag: u16, v: &[(i32, i32)]) -> Entry {
    Entry {
        tag,
        typ: 10,
        count: v.len() as u32,
        value: v
            .iter()
            .flat_map(|&(n, d)| n.to_le_bytes().into_iter().chain(d.to_le_bytes()))
            .collect(),
    }
}

/// A little-endian TIFF under construction: directories and out-of-line values append to the
/// buffer, and `finish` patches the header's first-IFD offset. Entries are sorted by tag and
/// values longer than four bytes go out of line, the way every reader expects them.
pub struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self {
            buf: b"II*\0\0\0\0\0".to_vec(),
        }
    }

    /// Append raw bytes at an even offset; returns where they landed.
    pub fn append(&mut self, bytes: &[u8]) -> u32 {
        if self.buf.len() % 2 == 1 {
            self.buf.push(0);
        }
        let at = self.buf.len() as u32;
        self.buf.extend(bytes);
        at
    }

    /// Append one directory (no next IFD); returns its offset.
    pub fn ifd(&mut self, mut entries: Vec<Entry>) -> u32 {
        entries.sort_by_key(|e| e.tag);
        let start = self.buf.len();
        let values_at = start + 2 + 12 * entries.len() + 4;
        let mut table = (entries.len() as u16).to_le_bytes().to_vec();
        let mut tail = Vec::new();
        for e in &entries {
            table.extend(e.tag.to_le_bytes());
            table.extend(e.typ.to_le_bytes());
            table.extend(e.count.to_le_bytes());
            if e.value.len() <= 4 {
                table.extend(&e.value);
                table.extend(std::iter::repeat_n(0u8, 4 - e.value.len()));
            } else {
                table.extend(((values_at + tail.len()) as u32).to_le_bytes());
                tail.extend(&e.value);
                if e.value.len() % 2 == 1 {
                    tail.push(0);
                }
            }
        }
        table.extend(0u32.to_le_bytes());
        self.buf.extend(table);
        self.buf.extend(tail);
        start as u32
    }

    pub fn finish(mut self, first_ifd: u32) -> Vec<u8> {
        self.buf[4..8].copy_from_slice(&first_ifd.to_le_bytes());
        self.buf
    }
}

/// The identity 3×3 matrix as signed rationals — what ColorMatrix and CameraCalibration carry.
pub fn identity3() -> Vec<(i32, i32)> {
    vec![
        (1, 1),
        (0, 1),
        (0, 1),
        (0, 1),
        (1, 1),
        (0, 1),
        (0, 1),
        (0, 1),
        (1, 1),
    ]
}

/// A 16-bit **monochrome** DNG: one IFD that is also the raw image (Photometric 1, BlackIsZero,
/// more than 8 bits per sample — the shape `flashraw`'s `find_raw_ifd` takes), uncompressed
/// 16-bit strips, no CFA (a monochrome sensor has none), black 0 and white 65535, and the
/// file's own identity colour matrices, so nothing outside the file develops it.
///
/// `declared_bytes` lets a fixture CLAIM more payload than the bytes it holds: the header is
/// honest about a big picture and the strips run out. That is how the memory-watchdog test
/// reaches its refusal without shipping a 24 MB fixture.
pub fn dng(width: u32, height: u32, samples: &[u16], declared_bytes: Option<u32>) -> Vec<u8> {
    let payload: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut w = Writer::new();
    let strip = w.append(&payload);
    let ifd = w.ifd(vec![
        long(tag::IMAGE_WIDTH, &[width]),
        long(tag::IMAGE_LENGTH, &[height]),
        short(tag::BITS_PER_SAMPLE, &[16]),
        short(tag::COMPRESSION, &[1]),
        short(tag::PHOTOMETRIC, &[1]),
        short(tag::SAMPLES_PER_PIXEL, &[1]),
        long(tag::STRIP_OFFSETS, &[strip]),
        long(
            tag::STRIP_BYTE_COUNTS,
            &[declared_bytes.unwrap_or(payload.len() as u32)],
        ),
        short(tag::ROWS_PER_STRIP, &[height as u16]),
        short(tag::ORIENTATION, &[1]),
        ascii(tag::MAKE, "DigUp"),
        ascii(tag::MODEL, "Synthetic"),
        ascii(tag::UNIQUE_CAMERA_MODEL, "DigUp Synthetic"),
        byte(tag::DNG_VERSION, &[1, 0, 0, 0]),
        srational(tag::BLACK_LEVEL, &[(0, 1)]),
        long(tag::WHITE_LEVEL, &[65535]),
        srational(tag::COLOR_MATRIX1, &identity3()),
        srational(tag::COLOR_MATRIX2, &identity3()),
        srational(tag::CAMERA_CALIBRATION1, &identity3()),
        srational(tag::CAMERA_CALIBRATION2, &identity3()),
        srational(tag::BASELINE_EXPOSURE, &[(0, 1)]),
    ]);
    w.finish(ifd)
}

/// The 8×6 fixture picture: samples stepping 0, 4096, 8192 … A buffer that developed nothing
/// (all zeros, or the raw samples copied verbatim) shows up at once against a pinned digest.
pub fn gradient() -> Vec<u16> {
    // 47 × 1365 = 64,155 — the top of the ramp stays inside the 16-bit range the fixture
    // declares, and the steps are far apart enough that no rounding collapses them.
    (0..48u16).map(|i| i * 1365).collect()
}

pub fn write_fixture(folder: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = folder.join(name);
    std::fs::write(&path, bytes).expect("write the fixture");
    path
}
