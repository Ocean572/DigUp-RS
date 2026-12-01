//! Issue #152's proofs: camera RAW read by pure Rust (`crates/native/src/raw.rs`, the
//! `flashraw` developer). The user law of 2026-11-28 is pure Rust with no new third-party C
//! dependency, so the LibRaw plan of PR #14 is dropped and the families it names are developed
//! by a Rust decoder instead.
//!
//! Two layers, deliberately:
//!
//! * A **fixture built from bytes in the suite** (`raw_fixture/`, the small TIFF writer and the
//!   minimal monochrome DNG it writes). It carries no external artwork, so it lives here, and
//!   its developed pixels are pinned by SHA-256: the same bytes develop to the same pixels on
//!   every machine, because the pipeline is fixed-point arithmetic under the file's own identity
//!   colour matrix — no font, locale, or camera-database lookup reaches the answer.
//! * The **public camera RAW samples**, held out of git the way the suite-corpus convention
//!   holds every other real picture: `DIGUP_RAW_FIXTURES` names the folder and the files are
//!   pinned below by SHA-256. Those are real sensor data from four camera families — the proof
//!   the seam reaches real files at the sizes the cameras really shoot.
//!
//! The refusals ride the engine's own note shapes: `can't decode image` for a file the
//! developer refuses. The memory watchdog's arms are in `raw_budget.rs` (its own process: the
//! budget is a process-wide static).

mod raw_fixture;

use std::path::Path;

use digup_core::extract::ExtractError;
use digup_native::image;
use digup_native::raw;
use raw_fixture::{digest, dng, gradient, write_fixture};

// ---------------------------------------------------------------------------
// 1. The family is read, on every platform, and nothing declines by extension any more.
// ---------------------------------------------------------------------------

#[test]
#[allow(clippy::assertions_on_constants)]
fn every_raw_family_is_read_and_nothing_declines_by_extension() {
    // Pure Rust means no platform seam: the LibRaw plan answered "not on Windows", a Rust crate
    // has no platform on which it is absent, so `available()` is a constant `true`.
    assert!(raw::available());
    for ext in ["cr2", "nef", "arw", "dng", "raf", "orf", "rw2"] {
        assert!(raw::supported(ext), "{ext}: a family #152 names");
    }
    // `prepare` asks with the extension lowercased, and the other families are not RAW's.
    for ext in ["svg", "png", "jpg", "cr3", "raw", ""] {
        assert!(!raw::supported(ext), "{ext}: not a camera RAW family");
    }
    // The Swift era's `notReadYet` list is empty: every name it refused is read now, so its
    // notes are gone. The next format nothing decodes is named in `image::not_read_yet`.
    for ext in ["cr2", "nef", "arw", "dng", "raf", "orf", "rw2", "svg"] {
        assert_eq!(
            image::not_read_yet(ext),
            None,
            "{ext}: still declined by extension"
        );
    }
}

// ---------------------------------------------------------------------------
// 2. The in-suite DNG develops to pinned pixels — the same bytes, the same answer everywhere.
// ---------------------------------------------------------------------------

#[test]
fn a_dng_we_build_develops_to_the_pinned_pixels() {
    // Measured on ai-ubuntu-computer (x86_64) with flashraw 0.5.3 and the crate's default
    // features (rayon + SIMD kernels + mmap + the pure-Rust ICC tables).
    const PIXELS_SHA: &str = "71efa3b9a4ff8cb79eb395bd62f19eb392a928091ca3b875e14d920ce51c81ae";

    let work = tempfile::tempdir().expect("a work folder");
    let file = write_fixture(
        work.path(),
        "synthetic-monochrome.dng",
        &dng(8, 6, &gradient(), None),
    );

    let image = raw::decode(&file).expect("the fixture develops");
    assert_eq!(
        (image.width, image.height),
        (8, 6),
        "the header's own sizes"
    );
    assert_eq!(
        image.pixels.len(),
        8 * 6 * 3,
        "packed RGB, three bytes per pixel"
    );
    // DIGUP_RAW_PRINT=1 is the suite's record mode: print what this box measured, and let the
    // sanity asserts below run. The digest pin is the assertion the suite ships with.
    if std::env::var("DIGUP_RAW_PRINT").is_ok() {
        println!("DIGUP_RAW_PRINT fixture 8x6: {}", digest(&image.pixels));
    } else {
        assert_eq!(digest(&image.pixels), PIXELS_SHA, "the fixture's pixels");
    }

    // Monochrome under an identity matrix: R = G = B, and the gradient survives the develop —
    // black stays black, white reaches white, the steps never run backwards. A buffer that
    // developed nothing is all zeros; the raw samples copied verbatim are 0, 64, 128 …, not the
    // sRGB-encoded values a developer answers.
    let mut levels: Vec<u8> = Vec::new();
    for px in image.pixels.chunks(3) {
        assert_eq!(px[0], px[1], "monochrome R = G");
        assert_eq!(px[1], px[2], "monochrome G = B");
        levels.push(px[0]);
    }
    // The ramp tops at 64,155 of the 65,535 full scale (98 %), and sRGB encodes that as 254 —
    // so the honest pin is "black stays black, near-white reaches near-white", not 255.
    assert_eq!(levels.first().copied(), Some(0), "black stays black");
    assert!(
        levels.last().copied().is_some_and(|last| last >= 250),
        "the top of the ramp develops to near-white: {:?}",
        levels.last()
    );
    assert!(
        levels.windows(2).all(|w| w[0] <= w[1]),
        "the gradient is monotonic: {levels:?}"
    );

    // Same bytes, same answer, twice: the develop has no clock and no RNG, and rayon's chunks
    // are fixed by the size, so a second decode is byte-identical.
    let again = raw::decode(&file).expect("the fixture develops twice");
    assert_eq!(again.pixels, image.pixels, "the develop is deterministic");
}

// ---------------------------------------------------------------------------
// 3. The refusal of a file that only has a RAW name.
// ---------------------------------------------------------------------------

#[test]
fn a_file_named_raw_that_is_not_raw_is_declined_by_name() {
    // #14's fixture, kept: the name says CR2, the bytes are prose. The refusal is the engine's
    // generic decode note, because the developer read the header and stopped.
    let work = tempfile::tempdir().expect("a work folder");
    let junk = b"Not a RAW picture, just its name for the refusal.\n";
    let file = write_fixture(work.path(), "raw-fake.cr2", junk);

    let err = raw::decode(&file).expect_err("a prose file is not RAW");
    assert_eq!(
        err.to_string(),
        "unreadable: can't decode image",
        "the note shape"
    );

    // `prepare` routes the family to the reader, so the same file answers the same note through
    // the indexing seam — and it writes no prepared copy.
    let out = work.path().join("out");
    std::fs::create_dir_all(&out).expect("the prepared-copy folder");
    match image::prepare(&file, 2_000_000, 1, &out, true) {
        Err(ExtractError::Unreadable { why }) => {
            assert_eq!(why, "can't decode image", "prepare's note");
        }
        other => panic!("a prose .cr2 answered {other:?}, not the decode note"),
    }
    assert_eq!(
        std::fs::read_dir(&out)
            .expect("the prepared-copy folder")
            .count(),
        0,
        "a refused file writes no prepared copy"
    );
}

// ---------------------------------------------------------------------------
// 4. Real camera files, four families, out of git (the suite-corpus convention).
// ---------------------------------------------------------------------------

/// The public camera RAW samples: name, the SHA-256 of the file, its measured frame, the
/// SHA-256 of the pixels the engine's reader develops. Provenance as the suite-corpus
/// convention holds every real picture — fetched, never committed, and the digests below are
/// the pin, so a mirror serves as well as the original:
///
/// * `RAW_LEICA_M8.DNG` — rawsamples.ch `/raws/leica/m8/` (verified 200 on 2026-11-30), Leica M8.
/// * `RAW_NIKON_D90.NEF` — rawsamples.ch `/raws/nikon/d90/` (200), Nikon D90.
/// * `RAW_SONY_A700.ARW` — rawsamples.ch `/raws/sony/a700/` (200), Sony a700.
/// * `sample_canon_400d1.cr2` — the Canon EOS 400D CR2 the RAW-decoder rounds circulate under
///   that name (the CR2 reference sample of the open-source RAW world).
///
/// The frames are the FULL sensor frames the RAW headers report: these cameras ship the whole
/// CCD area, black borders included, so 3916×2634 is the Leica M8's frame, not the 3152×2136
/// crop a JPEG exporter answers. `DIGUP_RAW_PRINT=1` prints what a run measured (the suite's
/// record convention).
const SAMPLES: [(&str, &str, u32, u32, &str); 4] = [
    (
        "RAW_LEICA_M8.DNG",
        "081bc2378ad24e36670ad39028fd167953dfb4972699b00404a303744c5be4b6",
        3916,
        2634,
        "9e3e4b86ba98110b82bf6404cabe5664b3b1df0408fe0f1557c2cb8a6969c896",
    ),
    (
        "RAW_NIKON_D90.NEF",
        "56fab62c37d10905654583307e551e0de3ccf66aa3d663197be05b4c5193b733",
        4288,
        2848,
        "4d5d07ce7296eed94f59fb16cc1e329b232ebf9cb4aef99bce7711237478dd68",
    ),
    (
        "RAW_SONY_A700.ARW",
        "af64d1d52b3cc4f55b2050e45e6022ebf7d7553f14e2810a0558b6a5589bd978",
        4256,
        2856,
        "c8ee6ed067c9f55dadb7240ca6dd87b140b85eb8664754e30d59e2126abbda12",
    ),
    (
        "sample_canon_400d1.cr2",
        "ad715c9e850eeb446bfdfd0d89b73a4a54d2653d023fec7eb5148de080d35480",
        3888,
        2592,
        "dac66499430a01dcee99f28d5dc8ed418318f748187f50c45a544900518e19c0",
    ),
];

#[test]
fn real_camera_raw_files_develop_like_photos() {
    // #152's proof on sensor data: four families through the engine's reader, at the sizes the
    // cameras shoot, with the develop pinned digit-for-digit (the same law the SVG round pins
    // its renders by: resvg/flashraw are fixed-point, so the same bytes give the same pixels).
    let Ok(folder) = std::env::var("DIGUP_RAW_FIXTURES") else {
        eprintln!("skipped: DIGUP_RAW_FIXTURES is not set (public camera RAW samples)");
        return;
    };
    let print = std::env::var("DIGUP_RAW_PRINT").is_ok();
    let work = tempfile::tempdir().expect("a work folder");

    let mut seen = 0;
    for (name, sha, width, height, pixels_sha) in SAMPLES {
        let source = Path::new(&folder).join(name);
        let Ok(bytes) = std::fs::read(&source) else {
            eprintln!("skipped: {name} is not in DIGUP_RAW_FIXTURES");
            continue;
        };
        assert_eq!(digest(&bytes), *sha, "{name}: the fixture's own bytes");
        let file = write_fixture(work.path(), name, &bytes);

        let image =
            raw::decode(&file).unwrap_or_else(|e| panic!("{name}: the reader refused it ({e})"));
        // DIGUP_RAW_PRINT=1 is the suite's record mode: print what this box measured, and hold
        // the pins back — they are the facts a run on a new machine records, then ships.
        if print {
            println!(
                "DIGUP_RAW_PRINT {name}: {}x{} pixels {}",
                image.width,
                image.height,
                digest(&image.pixels)
            );
        } else {
            assert_eq!(
                (image.width, image.height),
                (width as usize, height as usize),
                "{name}: the frame the RAW header reports, upright"
            );
            assert_eq!(
                image.pixels.len(),
                width as usize * height as usize * 3,
                "{name}: packed RGB"
            );
            assert_eq!(digest(&image.pixels), *pixels_sha, "{name}: the develop");
        }

        // A real photograph is not a flat field and not a dead buffer: the pixels have to move.
        let mut colors = std::collections::HashSet::new();
        for px in image.pixels.chunks(3) {
            colors.insert((px[0], px[1], px[2]));
        }
        assert!(
            colors.len() > 10_000,
            "{name}: {} distinct colours — a decode that developed nothing is flat",
            colors.len()
        );
        seen += 1;
    }
    assert_eq!(seen, SAMPLES.len(), "every pinned RAW sample was present");
}
