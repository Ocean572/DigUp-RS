//! Issue #152, the pure-Rust way (the user law of 2026-11-28: pure Rust, no new third-party C
//! dependencies): camera RAW through `flashraw` (MIT OR Apache-2.0, pure Rust — no vendor seam, so
//! the licenses ride the payload's Cargo crate graph and `scripts/rust/notices-rust.py` picks them
//! up from Cargo's own record).
//!
//! The pinned ffmpeg 9.0.2 has no camera-RAW decoder (its `rawvideo` is raw RGB), and stb decodes
//! rasters, so before this round every RAW extension fell through to `not_read_yet`'s decline.
//! `flashraw` covers the families the crawl files as pictures — CR2, NEF, ARW, DNG, RAF, ORF, RW2 —
//! and demosaics, white-balances, colour-transforms and gamma-encodes to display-ready sRGB, with
//! the shot's EXIF orientation APPLIED. The bitmap therefore arrives UPRIGHT: the callers must not
//! turn it by the EXIF tag as well (the same rule the ffmpeg path follows, where ImageIO applies the
//! orientation itself).
//!
//! The engine's guard rail stays the engine's: the picture is sized from its own header BEFORE any
//! pixel buffer exists, and a file the decoder refuses answers the engine's `can't decode image`,
//! the shape every reader here uses.

use std::path::Path;

use digup_core::extract::ExtractError;
use flashraw::{DecodeOptions, FlashRaw, OutputFormat};

use crate::image::{decode_memory_budget, decode_size, PORTABLE_DECODE_BYTES_PER_PIXEL};
use crate::rgb::RgbImage;

/// The camera RAW families `not_read_yet` used to name — the ones the engine's crawl files as
/// pictures, and the ones `flashraw` unpacks.
const RAW: [&str; 7] = ["cr2", "nef", "arw", "dng", "raf", "orf", "rw2"];

/// Does THIS build read RAW? Always: the decoder is pure Rust, so every platform the engine
/// builds on reads it (the LibRaw plan declined Windows; a Rust crate has no platform seam).
pub fn available() -> bool {
    true
}

/// `true` for the extension when this build reads RAW.
pub fn supported(extension: &str) -> bool {
    available() && RAW.contains(&extension)
}

fn unreadable() -> ExtractError {
    ExtractError::Unreadable {
        why: "can't decode image".into(),
    }
}

/// `ImageExtractor.decodeRaw`: open the file (headers only — the crate maps it), take the sizes
/// from its own metadata, run the same memory preflight the stb path runs from its header, then
/// develop the sensor data into display-ready 8-bit sRGB, upright. The sizes are the RENDERED
/// picture's (`width`/`height` are the display sizes, after the crop and the orientation), the way
/// `prepare` reports the picture as shown.
pub fn decode(path: &Path) -> Result<RgbImage, ExtractError> {
    let raw = FlashRaw::open_path(path).map_err(|_| unreadable())?;
    let meta = raw.metadata();
    let (width, height) = (i64::from(meta.width), i64::from(meta.height));
    if width <= 0 || height <= 0 {
        return Err(unreadable());
    }

    // The engine's preflight, in the stb path's exact shape (issue #182 review S4): WRAPPING
    // multiplications, so a file lying about its dimensions gives a huge estimate and the refusal
    // names THAT number, never an overflow trap inside the guard built to stop traps.
    let pixels = (width.max(0) as u64).wrapping_mul((height.max(0)) as u64);
    let estimate = pixels.wrapping_mul(PORTABLE_DECODE_BYTES_PER_PIXEL);
    let budget = decode_memory_budget();
    if budget != 0 && estimate > budget {
        return Err(ExtractError::Unreadable {
            why: format!(
                "needed an estimated {} of memory to read: a picture of {} MP (the helper's limit is {})",
                decode_size(estimate),
                pixels / 1_000_000,
                decode_size(budget)
            ),
        });
    }

    // Rgba8 is the display-ready output: demosaic, white balance, camera → sRGB, the transfer
    // curve, AND the orientation applied. The alpha channel is 255 for every RAW decode (there is
    // no alpha in a sensor capture); the engine's contract is 3-channel RGB, so it goes.
    let frame = raw
        .decode(DecodeOptions {
            output: OutputFormat::Rgba8,
            ..Default::default()
        })
        .map_err(|_| unreadable())?;
    let (width, height) = (frame.width as usize, frame.height as usize);
    if width == 0 || height == 0 {
        return Err(unreadable());
    }
    let rgba = frame.data.as_u8().ok_or_else(unreadable)?;
    if rgba.len() < width * height * 4 {
        return Err(unreadable());
    }
    let mut pixels = Vec::with_capacity(width * height * 3);
    // `as_chunks::<4>` is the four-bytes-at-a-time form clippy asks for (MSRV 1.89 has it):
    // the RGBA rows, and the tail the length guard above leaves empty.
    let (rows, tail) = rgba[..width * height * 4].as_chunks::<4>();
    if !tail.is_empty() {
        return Err(unreadable());
    }
    for px in rows {
        pixels.extend_from_slice(&px[..3]);
    }
    Ok(RgbImage {
        width,
        height,
        pixels,
    })
}
