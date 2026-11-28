//! #102 + #118: the video sampler's laws, pinned two ways.
//!
//! The rule itself (`media::anchored_keeps`) is the engine's own arithmetic on the grid it
//! decoded — the pins below feed it synthetic slot grids, so they run with NO tool, NO fixture
//! and NO download (the user's fixture law, 2026-11-28): a static shot gets a coverage anchor
//! every `4 × interval` seconds (#102 — the 47 s clip that answered ONE frame at 0 s and made
//! the event at 43 s unfindable), a shot change keeps its frame, and the denser grid means a
//! flash inside a static stretch lands on a slot (#118 — it used to fall between samples).
//!
//! The seam-level pins replay the sampler on the suite's OWN media fixtures (`media-*` —
//! synthetic lavfi clips the repo already carries) and compare it against the pinned Swift
//! relay's sampler on the same bytes. Only engine-decided facts are pinned: the grid the keeps
//! sit on, the coverage gaps, the `end` chain, the frame-file count, `hasAudio`, the declines.
//! What the ffmpeg build decides (which frames its decoder hands back, how many) is not the
//! engine's fact — the same bar the media suite runs (`ANSWER_FFMPEG`, `crates/native/tests/
//! media.rs`), so these pins ride any pinned build. A missing ffmpeg/ffprobe is an environment
//! failure, never a skip.

use std::path::{Path, PathBuf};

use digup_native::media;

/// A plain shot: the 8×8 average hash of a flat dark field.
const DARK: u64 = 0x0000_0000_0000_0000;
/// Another shot: the opposite field — 64 bits from `DARK`.
const BRIGHT: u64 = 0xFFFF_FFFF_FFFF_FFFF;
/// A small localized motion: 4 bits from `DARK` — inside the dedup rule (≤ 4 bits = same shot).
const NEAR: u64 = 0x0000_0000_0000_000F;

/// A grid of `count` slots every `step` seconds from `first`, all carrying `hash`.
fn grid(count: usize, step: f64, first: f64, hash: u64) -> Vec<(f64, Option<u64>)> {
    (0..count)
        .map(|index| (first + index as f64 * step, Some(hash)))
        .collect()
}

fn starts(slots: &[(f64, Option<u64>)], keeps: &[usize]) -> Vec<f64> {
    keeps.iter().map(|index| slots[*index].0).collect()
}

/// The #102 case, measured: the 46.7 s static clip. The old rule answered ONE frame at 0 s;
/// the anchored rule answers the anchor cadence — one every `4 × interval` = 12 s.
#[test]
fn a_static_shot_answers_an_anchor_every_four_intervals() {
    let slots = grid(47, 1.0, 0.5, DARK); // the 46.7 s clip on the 1 s dense grid
    let keeps = media::anchored_keeps(&slots, 12.0);
    assert_eq!(
        starts(&slots, &keeps),
        vec![0.5, 12.5, 24.5, 36.5],
        "one frame every 12 s, not one frame at 0 s"
    );
}

/// The pinned Swift relay's rule is THIS rule with the anchor at infinity: `keyframes` keeps
/// one frame per shot and nothing else. The byte-pinned 143 media answers ride that sampler.
#[test]
fn the_pinned_dedup_is_the_same_rule_without_the_anchor() {
    // Three shots with local motion inside each: the plain rule keeps exactly the shot starts.
    let mut slots = Vec::new();
    let shots = [(DARK, 6usize), (NEAR, 4), (BRIGHT, 6)];
    let mut at = 0.5f64;
    for (hash, count) in shots {
        for _ in 0..count {
            slots.push((at, Some(hash)));
            at += 1.0;
        }
    }
    // 0.5 (DARK) and 10.5 (BRIGHT): NEAR is 4 bits from DARK — inside the rule, it drops, and
    // the shot change keeps at the first BRIGHT slot.
    assert_eq!(
        starts(&slots, &media::anchored_keeps(&slots, f64::INFINITY)),
        vec![0.5, 10.5],
        "the plain rule: one frame per shot, local motion inside a shot drops"
    );
    // With the anchor the same grid also carries coverage — and never fewer frames.
    let anchored = media::anchored_keeps(&slots, 12.0);
    assert!(anchored.len() >= 2, "anchoring only ever adds a frame");
}

/// #118: a one-second flash inside a static stretch, on the 1 s dense grid — the flash is
/// represented, and the frame that returns to the static shot is kept too (its hash is 64 bits
/// from the flash), then the anchors resume.
#[test]
fn a_flash_inside_a_static_shot_lands_in_the_index() {
    let mut slots = grid(47, 1.0, 0.5, DARK);
    slots[21].1 = Some(BRIGHT); // 21.5 s: the flash
    let kept = starts(&slots, &media::anchored_keeps(&slots, 12.0));
    assert!(kept.contains(&21.5), "the flash is searchable: {kept:?}");
    assert!(
        kept.contains(&22.5),
        "the shot after the flash is kept: {kept:?}"
    );
    assert!(
        kept.contains(&0.5) && kept.contains(&34.5),
        "the anchors resume: {kept:?}"
    );
}

/// The coverage law the anchors buy: no two kept moments sit further apart than one anchor
/// gap plus a grid step (the guarantee #102 asked for — an event is never more than that far
/// from a searchable frame), for a static clip and for a flashed one.
#[test]
fn coverage_never_leaves_a_gap_wider_than_the_anchor() {
    let step = 1.0;
    let anchor = 12.0;
    let mut slots = grid(60, step, 0.5, DARK);
    slots[21].1 = Some(BRIGHT);
    slots[40].1 = Some(NEAR); // local motion: not a change, drops
    let kept = starts(&slots, &media::anchored_keeps(&slots, anchor));
    for pair in kept.windows(2) {
        assert!(
            pair[1] - pair[0] <= anchor + step,
            "a {:.1} s gap is a hole: {kept:?}",
            pair[1] - pair[0]
        );
    }
}

/// A slot the reader could not hash keeps its place (the frame stays in the index) and does
/// not move the hash chain — the next real frame compares against the last real hash.
#[test]
fn a_slot_without_a_hash_keeps_its_place() {
    let mut slots = grid(4, 1.0, 0.5, DARK);
    slots[1].1 = None; // 1.5 s: the JPEG did not read
    let kept = starts(&slots, &media::anchored_keeps(&slots, 12.0));
    assert_eq!(
        kept,
        vec![0.5, 1.5],
        "the unhashable frame is kept, the chain does not move"
    );

    let mut slots = grid(4, 1.0, 0.5, DARK);
    slots[1].1 = Some(BRIGHT);
    slots[2].1 = Some(BRIGHT);
    slots[3].1 = Some(BRIGHT);
    let kept = starts(&slots, &media::anchored_keeps(&slots, 12.0));
    assert_eq!(kept, vec![0.5, 1.5], "the second frame of one shot dedups");
}

/// The anchor line, exactly: `gap - ε` before the anchor drops, the anchor itself keeps.
#[test]
fn the_anchor_line_is_the_gap_itself() {
    let mut slots = grid(14, 1.0, 0.5, DARK);
    slots[12].1 = Some(DARK);
    let kept = starts(&slots, &media::anchored_keeps(&slots, 12.0));
    assert_eq!(kept, vec![0.5, 12.5], "11.5 s of gap drops, 12.0 s keeps");
}

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// One folder per (test, fixture): the suite's tests run as threads in one process, so a
/// shared folder name is a race with the sibling test using the same fixture.
fn out_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("digup-moments-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn require_the_seam() {
    if digup_native::ffmpeg::ffmpeg().is_none() || digup_native::ffmpeg::ffprobe().is_none() {
        panic!(
            "ffmpeg/ffprobe not found: point DIGUP_FFMPEG at the ffmpeg build the repo ships \
             (`scripts/build-ffmpeg.sh`). An environment gap is a FAIL here, never a skip."
        );
    }
}

/// The sampler on the suite's own clips, measured against its own laws. Only engine-decided
/// facts are pinned; how many frames the tool's decoder hands back is the build's fact and is
/// not compared (see the header, and `ANSWER_FFMPEG` in `tests/media.rs`).
#[test]
fn the_dense_grid_covers_the_suite_clips() {
    require_the_seam();
    let fixtures = fixtures_dir();
    let interval = 3.0;
    let anchor = 4.0 * interval;
    for name in [
        "media-scenes.mp4",
        "media-noaudio.mp4",
        "media-scenesaudio.mp4",
    ] {
        let url = fixtures.join(name);
        let folder = out_dir(&format!("covers-{name}"));
        let (frames, duration, has_audio) =
            media::sample_moments(&url, interval, 1024, 1200, &folder).expect(name);
        assert!(duration > 0.0, "{name}: a duration");
        assert!(!frames.is_empty(), "{name}: a dense grid answers frames");
        let step = (interval / 3.0).max(0.5).max(duration / 1200.0);
        let first = 0.5f64.min(duration / 2.0);
        // The grid law: every kept frame sits on a slot of the grid the sampler decoded, and
        // the slots it lands on ascend strictly.
        let mut previous: Option<(f64, f64)> = None; // (start, slot index)
        for (index, frame) in frames.iter().enumerate() {
            let slot = (frame.start - first) / step;
            assert!(
                (slot - slot.round()).abs() < 1e-6 && slot >= 0.0,
                "{name}: frame {index} at {:.3} is off the {:.3} s grid",
                frame.start,
                step
            );
            let slot = slot.round();
            assert!(
                frame.start < duration,
                "{name}: a slot past the end is dropped"
            );
            if let Some((previous, previous_slot)) = previous {
                assert!(
                    slot > previous_slot,
                    "{name}: frame {index} repeats slot {previous_slot}"
                );
                assert!(frame.start > previous, "{name}: the grid is ascending");
                // The coverage law (#102) for a clip long enough to need anchors.
                if duration > 2.0 * anchor {
                    assert!(
                        frame.start - previous <= anchor + step,
                        "{name}: a {:.1} s gap is a hole",
                        frame.start - previous
                    );
                }
            }
            previous = Some((frame.start, slot));
            assert!(frame.path.exists(), "{name}: the frame file is on disk");
            // The end chain: each kept frame stands for the stretch to the next.
            let want_end = frames
                .get(index + 1)
                .map(|next| next.start)
                .unwrap_or(duration);
            assert!(
                (frame.end - want_end).abs() < 1e-6,
                "{name}: frame {index} ends at {:.3}, not {:.3}",
                frame.end,
                want_end
            );
        }
        // The drops are deletions: the folder holds exactly the kept frames.
        let jpgs = std::fs::read_dir(&folder)
            .expect("the frame folder")
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("frame-"))
            .count();
        assert_eq!(
            jpgs,
            frames.len(),
            "{name}: dropped frames leave the folder"
        );
        // `hasAudio` is the engine's fact, not the build's.
        let (_, _, pinned_audio) = media::keyframes(
            &url,
            interval,
            1024,
            1200,
            &out_dir(&format!("covers-pin-{name}")),
        )
        .expect(name);
        assert_eq!(
            has_audio, pinned_audio,
            "{name}: hasAudio is the engine's own answer"
        );
    }
}

/// The denser grid is denser: on the suite's scene-cut clip the new sampler answers at least
/// as many frames as the pinned sampler, and its first frame is the same moment.
#[test]
fn the_dense_grid_is_never_thinner_than_the_pinned_sampler() {
    require_the_seam();
    let fixtures = fixtures_dir();
    let url = fixtures.join("media-scenes.mp4");
    let dense =
        media::sample_moments(&url, 3.0, 1024, 1200, &out_dir("denser-dense")).expect("dense");
    let coarse =
        media::keyframes(&url, 3.0, 1024, 1200, &out_dir("denser-coarse")).expect("coarse");
    assert!(
        dense.0.len() >= coarse.0.len(),
        "{} dense frames against {} coarse ones on the same clip",
        dense.0.len(),
        coarse.0.len()
    );
    assert_eq!(
        dense.1, coarse.1,
        "the duration is the engine's own fact, both samplers"
    );
    assert_eq!(
        dense.0.first().map(|frame| frame.start),
        coarse.0.first().map(|frame| frame.start),
        "the first frame is the same moment"
    );
}

/// The declines ride the sampler unchanged: for every media fixture, `sample_moments` answers
/// the same accept/refuse, the same duration and the same `hasAudio` as the pinned sampler.
#[test]
fn the_declines_are_the_pinned_sampler_s_declines() {
    require_the_seam();
    let fixtures = fixtures_dir();
    for name in [
        "media-audioonly.mp4",
        "media-broken.mp4",
        "media-broken2.mp4",
        "media-empty.mp4",
        "media-junk.mp4",
        "media-noaudio.mp4",
        "media-scenes.mp4",
        "media-scenes.ts",
        "media-scenesaudio.mp4",
        "media-short.mp4",
    ] {
        let url = fixtures.join(name);
        let dense =
            media::sample_moments(&url, 3.0, 1024, 1200, &out_dir(&format!("declines-{name}")));
        let coarse = media::keyframes(
            &url,
            3.0,
            1024,
            1200,
            &out_dir(&format!("declines-pin-{name}")),
        );
        match (coarse, dense) {
            (Ok(coarse), Ok(dense)) => {
                assert_eq!(
                    (coarse.1, coarse.2, coarse.0.is_empty()),
                    (dense.1, dense.2, dense.0.is_empty()),
                    "{name}: the accept shape is the sampler's own"
                );
            }
            (Err(_), Err(_)) => {}
            (coarse, dense) => panic!(
                "{name}: the samplers disagree on accept/refuse: {:?} vs {:?}",
                coarse.map(|_| ()),
                dense.map(|_| ())
            ),
        }
    }
}
