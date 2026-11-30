//! F-A A3 measurement probe (dev-only, `--features ocr`): what a scanned PDF's page yields to
//! text recognition AT THE ENGINE'S RENDER SIZES.
//!
//! ```sh
//! LD_LIBRARY_PATH=Vendor/llama/lib:$PWD/Vendor/pdfium/lib DIGUP_BACKENDS=$PWD/Vendor/llama/lib \
//! DIGUP_MODELS=$HOME/digup-data/models \
//!   cargo run -q --release -p digup-runtime --features ocr --example ocr_pages -- \
//!     /tmp/opencode/fa-scan/corpus/scan-000.pdf 280 1000 2000
//! ```
//!
//! Why this is the A3 number: Swift's scanned-page OCR runs on the page picture the prepare
//! stage renders for the vision encoder — `render(page, pixels: renderPixels)` then
//! `OCR.text(in: image)` (`Extractors+Apple.swift:176-188`), so the pixels OCR sees are the
//! embedding budget (`page_budget`, 280), and only the Arabic `lostLetters` repair renders at
//! 2000. What a page yields therefore IS a function of that budget, and the wave's value is the
//! yield: a page whose glyphs shrink below recognition stores nothing while costing a re-index.
//!
//! The probe renders with the engine's own seam (`pdf::render_preview`) and reads the file with
//! the engine's own producer (`ocr::text_of`), so both numbers are the shipped code paths.

use std::path::PathBuf;
use std::time::Instant;

use digup_native::pdf;
use digup_runtime::ocr;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first() else {
        eprintln!("usage: ocr_pages <pdf> [pixels …]");
        std::process::exit(1);
    };
    let budgets: Vec<usize> = if args.len() > 1 {
        args[1..]
            .iter()
            .map(|a| a.parse().expect("pixels"))
            .collect()
    } else {
        vec![280, 1000, 1536, 2000]
    };
    let pdf = PathBuf::from(path);
    let pages = pdf::pages_of(&pdf);
    println!("{path}: {} pages", pages.max(1));
    // Page 1, warm-up first: the first OCR call pays the model load (`ENGINE`'s OnceLock).
    for pixels in budgets {
        let out = std::env::temp_dir().join(format!("ocr-pages-{pixels}.png"));
        let render = Instant::now();
        pdf::render_preview(1, &pdf, pixels, &out).expect("the page renders");
        let rendered = render.elapsed().as_secs_f64();
        ocr::text_of(&out);
        let started = Instant::now();
        let text = ocr::text_of(&out);
        let read = started.elapsed().as_secs_f64();
        println!(
            "  {pixels} px: render {:.3} s, ocr {:.3} s, {} chars, {} lines | {}",
            rendered,
            read,
            text.chars().count(),
            text.lines().count(),
            text.lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(46)
                .collect::<String>()
        );
    }
}
