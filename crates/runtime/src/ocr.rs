//! F-A: the text recognition the engine's `ocr` segments are filled from — `OCR` in the engine
//! (`Extractors.swift:144` + `Extractors+Apple.swift:116-141`), where it is Apple Vision and
//! **nothing on Linux and Windows** (`Images+Portable.swift:98-103`: `isAvailable = false`,
//! `text(ofImageAt:) = ""`). This module is the engine's first producer that runs on every
//! platform: ocrs on its own two ONNX weights, on CPU, in this process.
//!
//! Why one producer for every platform, and not Vision on macOS: an `ocr` segment's TEXT is stored
//! in the index, and words are matched from it. A macOS-only producer means the same file, indexed
//! twice, carries different text on two machines — the index stops answering identically on every
//! platform, which is the law the ⑨/⑩c bars are built on. CPU-only for the same reason: rten's
//! GPU backends shift float outputs per platform, and recognition runs on the detection boxes'
//! pixels.
//!
//! What it is for, in the engine's own words (`Indexer.swift:556`): "The words on screen are for
//! keyword search: codes, names and errors typed exactly. Meaning comes from the picture alone."
//! The segment rides with `vec = NULL` (schema v3, `index_store.rs:704`), so OCR text never enters
//! the vector matrix and never moves a `z`.
//!
//! Scope, in the engine's shape: screenshots only (`Indexer.swift:420`, `screenshot ? … : ""`),
//! read at the file's FULL resolution — Vision reads `fullImage(url)`, not the ≤1536 copy
//! embedding runs on, because small UI text is what screenshots are full of.

use std::path::Path;

use digup_native::rgb::RgbImage;

#[cfg(feature = "ocr")]
use crate::models::OcrModelFiles;

/// The characters text recognition may produce (the noise filter). ocrs' recognition model carries
/// a wider alphabet than it can read, and on the pixel-crisp text of a screenshot it fills in
/// glyphs that aren't there: measured on this box 2026-11-28, the pinned fixture
/// `crates/runtime/tests/fixtures/index-shot-Screenshot-Desk.png` came back as 21 characters of
/// noise (`100:00:00.000`, `0`, `L`, `C`, `C`). Restricting the decode to the alphabet a
/// screenshot is written in cannot invent a character outside it, so the garbage reads lose their
/// alphabet. Letters upper and lower, digits, the punctuation UI text and code use, and the
/// symbols a terminal draws: no curly quotes, no em dashes, no box drawing, no currency beyond
/// `$`/`€`/`£`, and no non-Latin letter at all — the producer reads Latin script only (ocrs'
/// README, issue #8), which is why `reads_arabic` says false.
///
/// Newlines are NOT in the set: ocrs joins recognized lines with `\n` itself (`get_text`), so a
/// newline in the alphabet would let a line's decode swallow its own separator.
///
/// Measured, so its effect is on the record and not an expectation (2026-11-29, min of 3, the
/// three images of the `DECODE` note, filter on and off): the text is **identical** with and
/// without it on all three, and the timings are inside each other's noise. It is a floor, not a
/// filter that fixes misreads: what it makes impossible is a non-Latin glyph, a box-drawing
/// character, a curly quote entering a stored `ocr` segment from a model that produced it out of
/// what it saw. The `100:00:00.000` noise of the pinned fixture is inside the alphabet, and the
/// alphabet cannot make it go away.
#[cfg(feature = "ocr")]
const ALLOWED_CHARS: &str = concat!(
    "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
    "abcdefghijklmnopqrstuvwxyz",
    "0123456789",
    " .,:;!?'\"()[]{}-_/\\&@#%*+=~^|<>$€£°±×÷·§¶"
);

/// The recognition decode: ocrs decodes the CRNN's per-step logits greedily (the best label at
/// each step) or by beam search over `width` candidates. Measured on this box 2026-11-29, on
/// identical bytes, min of 3, all four combinations of the two settings × the filter on/off:
///
/// ```text
/// sample-screen.png (1440×900, 30 lines)  greedy 1.102 / 0.905 s   beam 0.987 / 1.280 s   2436 chars, every one of the four
/// index-shot-Screenshot-Desk.png (1280×800) greedy 0.147 / 0.135 s  beam 0.139 / 0.119 s   21 chars, every one of the four
/// shotS.png (1744×256, 2 big lines)       greedy 0.254 / 0.167 s  beam 0.201 / 0.232 s   19 chars greedy, 20 beam
/// ```
///
/// Beam search produced the same text as greedy on both engine images and one character more on
/// the third, and its cost was not separable from the box's noise. So the engine takes ocrs' own
/// default, Greedy: the accurate setting is not paid for when the accuracy does not arrive.
/// (Swift's measured ".accurate beats fast" law — `Extractors+Apple.swift:122-124` — is about
/// Vision's two recognition levels, which are a different axis from a CTC decoder's search width;
/// it is cited here because it is the engine's law about paying for accuracy, and this is the
/// measurement that decides whether this producer has that trade to make.)
#[cfg(feature = "ocr")]
const DECODE: ocrs::DecodeMethod = ocrs::DecodeMethod::Greedy;

/// The engine's text recognition, loaded once per process (`OnceLock`): the weights are 2.5 + 9.7
/// MB, and an index run reads thousands of screenshots — a load per file would be the cost of the
/// feature. It is NOT the embedder and never rides `SharedEmbedder`'s sticky path: the #155 law is
/// about the embedding models keeping their decision about the media encoders, and an OCR engine
/// has no business in that decision (it would re-emit `model` on every text call).
#[cfg(feature = "ocr")]
static ENGINE: std::sync::OnceLock<Option<ocrs::OcrEngine>> = std::sync::OnceLock::new();

#[cfg(feature = "ocr")]
fn engine() -> Option<&'static ocrs::OcrEngine> {
    ENGINE
        .get_or_init(|| {
            let folder = OcrModelFiles::locate()?;
            let detection = rten::Model::load_file(folder.join(OcrModelFiles::DET.name)).ok()?;
            let recognition = rten::Model::load_file(folder.join(OcrModelFiles::REC.name)).ok()?;
            ocrs::OcrEngine::new(ocrs::OcrEngineParams {
                detection_model: Some(detection),
                recognition_model: Some(recognition),
                allowed_chars: Some(ALLOWED_CHARS.to_string()),
                decode_method: DECODE,
                ..Default::default()
            })
            .ok()
        })
        .as_ref()
}

/// `OCR.isAvailable` (`Extractors.swift:144`): text recognition can run here — the feature is
/// built in and both pinned weights are in the models folder. Callers gate on it the way the
/// engine gates its `scans_ocr` backfill (`index_store.rs:1980`); every failure is an
/// unavailability, never an error: Swift's Vision call is `try? … perform([request])`
/// (`Extractors+Apple.swift:128`), so a recognition that fails leaves the file its picture and
/// its name, indexing on.
///
/// **`DIGUP_OCR=0` turns it off**, and the cross-engine parity gates use that switch (⑨
/// `crates/runtime/tests/index.rs`, ⑩c `crates/runtime/tests/search.rs`): the vendored answers
/// those gates compare against are the Swift twin's runs **on Linux**, where the engine's own
/// portable OCR is unavailable (`Images+Portable.swift:100`). A parity gate must measure the
/// engine, not a producer the other side does not have — the twin has no OCR on Linux, so no
/// cross-engine bar for the producer can exist, and the gates run producer-free by name.
///
/// `DIGUP_OCR=0` — the switch the parity gates use (⑨ `crates/runtime/tests/index.rs`,
/// ⑩c `crates/runtime/tests/search.rs`). It gates the READ PATH, not just `available()`: a run
/// with the switch set stores no OCR text anywhere — no `ocr` segment, no `ocr_chars`, no
/// backfill — which is what "producer-free" has to mean for a byte-parity gate. Gating only the
/// callers of `available()` leaves the screenshot read live, and the store grows a `segcounters`
/// row the twin cannot have (measured on this box 2026-11-29: ⑨ answered `SEGCOUNTS|C/Screenshots|0`
/// on the Rust side, `SEGCOUNTS` 7 lines against the vendored 6, while the events leg's counts
/// matched, because the digits ride out of both sides' notes there).
#[cfg(feature = "ocr")]
fn enabled() -> bool {
    std::env::var_os("DIGUP_OCR").as_deref() != Some(std::ffi::OsStr::new("0"))
}

pub fn available() -> bool {
    #[cfg(feature = "ocr")]
    {
        enabled() && engine().is_some()
    }
    #[cfg(not(feature = "ocr"))]
    {
        false
    }
}

/// `OCR.readsArabic` (`Extractors+Apple.swift:132-137`): the Arabic repair's gate. Vision asks its
/// recognizer which languages it supports and takes the answer; ocrs recognizes the Latin alphabet
/// only (its README, tracked in ocrs issue #8), so the answer is false here, and the page's
/// `PageTextProblem::lostLetters` repair stays inert exactly as it stays inert on a Mac whose
/// Vision reports no Arabic — one gate, one shape, no special case for this producer.
pub fn reads_arabic() -> bool {
    false
}

/// `OCR.text(in:)` (`Extractors+Apple.swift:125-130`): the text in a decoded picture, one string
/// per recognized line, joined by `\n`. Empty when recognition has nothing to say, when it can't
/// run, and when the picture can't be read — the `try?` shape, never an error out of the indexer.
#[cfg(feature = "ocr")]
pub fn text_of_image(image: &RgbImage) -> String {
    // The switch is honored here, at the read, for every caller (the screenshot call site, the
    // scanned-page wave, the probe, `measure`): see `enabled()`.
    if !enabled() {
        return String::new();
    }
    let Some(engine) = engine() else {
        return String::new();
    };
    // ocrs wants row-major RGB with (width, height) as u32s; `RgbImage` is packed exactly that
    // way (`rgb.rs`: "packed RGB, three bytes per pixel, row by row"). No re-pack, no copy.
    let (Ok(width), Ok(height)) = (u32::try_from(image.width), u32::try_from(image.height)) else {
        return String::new();
    };
    let Ok(source) = ocrs::ImageSource::from_bytes(&image.pixels, (width, height)) else {
        return String::new();
    };
    let Ok(input) = engine.prepare_input(source) else {
        return String::new();
    };
    engine.get_text(&input).unwrap_or_default()
}

#[cfg(not(feature = "ocr"))]
pub fn text_of_image(_image: &RgbImage) -> String {
    String::new()
}

/// `OCR.text(ofImageAt:)` (`Extractors+Apple.swift:139-141`): the text in the picture at `path`,
/// read at the file's FULL resolution. Swift's `fullImage(url)` decodes the file with no size cap;
/// the prepared copy the vision encoder runs on is scaled to 1536 (`Indexer.swift:416`), and small
/// UI text does not survive that. stb's decode ceiling is the engine's own ceiling (80 MP), so a
/// screenshot bigger than that is unreadable here for both producers.
#[cfg(feature = "ocr")]
pub fn text_of(path: &Path) -> String {
    match RgbImage::load(path) {
        Some(image) => text_of_image(&image),
        None => String::new(),
    }
}

#[cfg(not(feature = "ocr"))]
pub fn text_of(_path: &Path) -> String {
    String::new()
}

/// The M4 Pro's time for the sample screen (`Speed+Apple.swift:15`: `baseline = (multiplies:
/// 0.046, ocr: 0.43)`, measured 2026-10-12) — the denominator of the ratio `MeasuredCosts`
/// scales the screenshot cost by.
pub const BASELINE_SECONDS: f64 = 0.43;

/// The 20 words and the exact layout of the engine's own sample screen
/// (`Speed+Apple.swift:84-99`, `sampleScreen()`): a 1440×900 white page, 30 lines of 12 words
/// drawn from this list by `words[i * 7 + line * 3]`, 28 px line pitch, black on white — "a
/// made-up screenshot: like a window of notes". The same shape is what the baseline number is
/// the time *of*, so the probe measures the same workload, not a comparison with someone
/// else's.
#[cfg(feature = "ocr")]
const SAMPLE_WORDS: [&str; 20] = [
    "invoice", "payment", "declined", "meeting", "Tuesday", "the", "project", "notes", "about",
    "budget", "travel", "Kyoto", "error", "server", "report", "lunch", "with", "draft", "review",
    "march",
];

/// 5×7 bitmaps, 7 rows of 5 columns, the top row first, the leftmost column at bit 4. A
/// stroke font drawn at 2× is 10×14 px — the ink of about a 15-point line, which is the
/// size the engine's sample text is. It is not Helvetica (this engine has no text
/// rasterizer, and pulling one in for a cost probe is not what the no-new-deps rule is
/// for), and it is not anti-aliased: what the probe measures is the detection model's work
/// over the page and the recognition model's work over 30 lines, and both are driven by the
/// page's size and its line count, which are the engine's numbers. The measured readings of
/// such glyphs are rough (`ocr.rs`'s header cites the noise), and for a cost probe that is
/// fine: recognition runs on every line detection found, readable or not.
#[cfg(feature = "ocr")]
const FONT: [(char, [u8; 7]); 36] = [
    (
        'A',
        [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
    ),
    (
        'B',
        [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
    ),
    (
        'C',
        [
            0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110,
        ],
    ),
    (
        'D',
        [
            0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100,
        ],
    ),
    (
        'E',
        [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
    ),
    (
        'F',
        [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
    ),
    (
        'G',
        [
            0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111,
        ],
    ),
    (
        'H',
        [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
    ),
    (
        'I',
        [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b11111,
        ],
    ),
    (
        'J',
        [
            0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100,
        ],
    ),
    (
        'K',
        [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
    ),
    (
        'L',
        [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
    ),
    (
        'M',
        [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
    ),
    (
        'N',
        [
            0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001,
        ],
    ),
    (
        'O',
        [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
    ),
    (
        'P',
        [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
    ),
    (
        'Q',
        [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
    ),
    (
        'R',
        [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
    ),
    (
        'S',
        [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
    ),
    (
        'T',
        [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
    ),
    (
        'U',
        [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
    ),
    (
        'V',
        [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
    ),
    (
        'W',
        [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001,
        ],
    ),
    (
        'X',
        [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
    ),
    (
        'Y',
        [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
    ),
    (
        'Z',
        [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
    ),
    (
        '0',
        [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
    ),
    (
        '1',
        [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
    ),
    (
        '2',
        [
            0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
        ],
    ),
    (
        '3',
        [
            0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110,
        ],
    ),
    (
        '4',
        [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
    ),
    (
        '5',
        [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
    ),
    (
        '6',
        [
            0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
    ),
    (
        '7',
        [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
    ),
    (
        '8',
        [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
    ),
    (
        '9',
        [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],
    ),
];

/// The engine's sample screen, in memory: 1440×900 white, 30 lines of 12 words, 28 px pitch,
/// the first line's baseline 40 px from the bottom edge — the engine's layout, drawn from the
/// `FONT` bitmaps at 2× (10 px wide glyphs, 5 px between characters, 15 px between words).
/// No file, no asset, no download: the bytes are the code.
#[cfg(feature = "ocr")]
pub fn sample_screen() -> RgbImage {
    const WIDTH: usize = 1440;
    const HEIGHT: usize = 900;
    const SCALE: usize = 2;
    const CHAR_GAP: usize = 5;
    const WORD_GAP: usize = 15;
    const LINE_PITCH: usize = 28;
    const SIDE: usize = 40;
    let mut image = RgbImage {
        width: WIDTH,
        height: HEIGHT,
        pixels: vec![255; WIDTH * HEIGHT * 3],
    };
    let put = |image: &mut RgbImage, x: usize, y: usize| {
        if x < WIDTH && y < HEIGHT {
            let at = (y * WIDTH + x) * 3;
            image.pixels[at] = 0;
            image.pixels[at + 1] = 0;
            image.pixels[at + 2] = 0;
        }
    };
    for line in 0..30 {
        // `y` from the TOP of the picture; the engine's CoreText `textPosition` is the line's
        // baseline 40 px up from the bottom, and line n sits 28·n higher, which is the same set
        // of baselines read from the other edge.
        let top = HEIGHT - SIDE - (line + 1) * LINE_PITCH;
        let mut x = SIDE;
        for word in 0..12 {
            let letters = SAMPLE_WORDS[(word * 7 + line * 3) % SAMPLE_WORDS.len()]
                .to_uppercase()
                .chars()
                .collect::<Vec<char>>();
            for letter in letters {
                let Some((_, rows)) = FONT.iter().find(|(glyph, _)| *glyph == letter) else {
                    x += 10 + CHAR_GAP;
                    continue;
                };
                for (row, bits) in rows.iter().enumerate() {
                    for column in 0..5 {
                        if bits & (1 << (4 - column)) == 0 {
                            continue;
                        }
                        for dy in 0..SCALE {
                            for dx in 0..SCALE {
                                put(&mut image, x + column * SCALE + dx, top + row * SCALE + dy);
                            }
                        }
                    }
                }
                x += 10 + CHAR_GAP;
            }
            x += WORD_GAP;
        }
    }
    image
}

/// The text-recognition check: the sample screen, read once to warm the models (Vision loads
/// its models the first time, `Speed+Apple.swift:79`), then the best of two timed reads —
/// `measuredSeconds().ocr` (`Speed+Apple.swift:26-31`), the same shape: one warm-up, min of 2.
/// None when text recognition can't run here, which is the portable speed check's `nil`
/// (`Speed+Portable.swift:6-7`: "no speed check here").
pub fn measure() -> Option<f64> {
    #[cfg(feature = "ocr")]
    {
        if !available() {
            return None;
        }
        let screen = sample_screen();
        text_of_image(&screen);
        let mut best = f64::INFINITY;
        for _ in 0..2 {
            let started = std::time::Instant::now();
            text_of_image(&screen);
            best = best.min(started.elapsed().as_secs_f64());
        }
        Some(best)
    }
    #[cfg(not(feature = "ocr"))]
    {
        None
    }
}

/// `MeasuredCosts.Speed.ocr`: this machine's text-recognition speed next to the M4 Pro the
/// fixed costs were measured on (1 is as fast, 2 takes twice as long).
pub fn factor() -> Option<f64> {
    measure().map(|seconds| seconds / BASELINE_SECONDS)
}
