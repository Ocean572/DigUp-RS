//! F-A measurement probe (dev-only, `--features ocr`): the engine's own sample screen, and
//! what the producer's settings cost and produce on it.
//!
//! ```sh
//! LD_LIBRARY_PATH=Vendor/llama/lib DIGUP_MODELS=$HOME/digup-data/models \
//!   cargo run -q --release -p digup-runtime --features ocr --example ocr_probe -- /tmp/opencode/fa-test
//! ```
//!
//! It writes the sample the speed check measures (`ocr::sample_screen`), times the producer as
//! the engine runs it (its decode setting and its noise filter included), and reads every PNG
//! given as an extra argument, which is how the pinned fixtures get their `ocr_chars` bars.
//! The decode-setting comparison (`DECODE` in `ocr.rs`) is a change to that constant and a
//! re-run of this probe, which is the point: the engine measures, the constant records what
//! the measurement said.

use std::time::Instant;

use digup_runtime::ocr;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let folder = args
        .first()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/tmp/opencode/fa-test"));
    std::fs::create_dir_all(&folder).expect("the probe folder");

    println!("available: {}", ocr::available());
    let screen = ocr::sample_screen();
    let out = folder.join("sample-screen.png");
    screen.write(&out, true).expect("the sample screen writes");
    println!(
        "sample: {}x{} → {}",
        screen.width,
        screen.height,
        out.to_string_lossy()
    );

    ocr::text_of_image(&screen);
    let mut best = f64::INFINITY;
    let mut text = String::new();
    for _ in 0..3 {
        let started = Instant::now();
        text = ocr::text_of_image(&screen);
        best = best.min(started.elapsed().as_secs_f64());
    }
    println!(
        "engine (beam 4, allowed_chars): {:.3} s, {} chars, {} lines, factor ×{:.2}",
        best,
        text.chars().count(),
        text.lines().count(),
        best / ocr::BASELINE_SECONDS
    );
    let lines: Vec<&str> = text.lines().take(3).collect();
    for line in lines {
        println!("  | {line}");
    }

    for path in &args[1..] {
        let started = Instant::now();
        let read = ocr::text_of(std::path::Path::new(path));
        println!(
            "{path}: {:.3} s, ocr_chars={}, {} lines",
            started.elapsed().as_secs_f64(),
            digup_core::xmlscan::grapheme_len(&read),
            read.lines().count()
        );
        for line in read.lines().take(8) {
            println!("  | {line}");
        }
    }
}
