//! The memory watchdog on the camera RAW path (the #182 guard rail, applied to #152's Rust
//! reader): the size is read from the RAW header BEFORE any pixel buffer exists, and the refusal
//! NAMES the estimate. This is its own test file on purpose — `set_decode_memory_budget` is a
//! process-wide static, so the budget arms live in a process that decodes nothing else (the law
//! `decode_robustness.rs` states for the same reason).

mod raw_fixture;

use digup_core::extract::ExtractError;
use digup_native::image;
use digup_native::raw;
use raw_fixture::{dng, write_fixture};

#[test]
fn the_memory_watchdog_refuses_a_raw_picture_by_name() {
    // The fixture CLAIMS 4000×3000 (12 MP) and holds a few kilobytes of strips: the 96 MB the
    // engine's 8 B/px estimate names is the whole point, and the test proves the buffer is
    // never built — an affordable test for a refusal that must happen before the allocation.
    let work = tempfile::tempdir().expect("a work folder");
    let samples: Vec<u16> = (0..4096u16).map(|i| i * 7).collect();
    let file = write_fixture(
        work.path(),
        "watchdog.dng",
        &dng(4000, 3000, &samples, Some(4000 * 3000 * 2)),
    );

    let budget = 50_000_000u64;
    image::set_decode_memory_budget(budget);
    let why = match raw::decode(&file) {
        Err(ExtractError::Unreadable { why }) => why,
        other => panic!(
            "the watchdog answered {:?}, not the estimate",
            other.map(|i| (i.width, i.height))
        ),
    };
    image::set_decode_memory_budget(0);

    // `decode_size` spells numbers the engine's way: whole mebibytes below a GiB
    // (`bytes >> 20`), so 96,000,000 B is 91 MB and a 50,000,000 B limit is 47 MB. The pin is
    // the whole note, built from the engine's own spelling.
    assert_eq!(
        why,
        format!(
            "needed an estimated {} of memory to read: a picture of {} MP (the helper's limit is {})",
            image::decode_size(12_000_000 * image::PORTABLE_DECODE_BYTES_PER_PIXEL),
            12_000_000 / 1_000_000,
            image::decode_size(budget)
        ),
        "the estimate, the size and the limit, all named"
    );

    // With no limit the preflight stands aside, and the reader's truncation policy answers the
    // frame the header declared: the rows the strips hold develop, the rest comes out black.
    // That is the law of #152's decoder — a truncated RAW is a decode, not an error — so it is
    // pinned as a law, not reported as a bug. The watchdog's job is the memory guard, and the
    // guard ran ABOVE this decode, which is the order the numbers below prove.
    let image = raw::decode(&file).expect("the reader's truncation policy");
    assert_eq!(
        (image.width, image.height),
        (4000, 3000),
        "the declared frame"
    );
    assert_eq!(image.pixels.len(), 4000 * 3000 * 3, "packed RGB");
    let black = image.pixels.chunks(3).filter(|px| *px == [0, 0, 0]).count();
    assert!(
        black * 100 > image.pixels.len() / 3 * 99,
        "the rows the file holds develop and the rest is black: {black} black pixels of {}",
        image.pixels.len() / 3
    );
    assert!(
        image.pixels[..4096 * 3].chunks(3).any(|px| px != [0, 0, 0]),
        "the strips that ARE there developed"
    );
}
