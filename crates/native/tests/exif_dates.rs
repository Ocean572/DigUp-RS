//! The capture-date chain (`exif.rs` + `docs/implementation/METADATA.md` §1), on hand-built TIFFs:
//! which tag wins, what a blank tag does, the SubSec fraction, the GPS timestamp as UTC, and the
//! thumbnail IFD's standing rule (IFD0 wins; PhotoPrism's issue #2231).
//!
//! The epochs themselves are pinned in `crates/core/src/dates.rs` (its tests read the wall clock in
//! the machine's own zone, so they pass on a CST box, a UTC runner and a Mac alike). What these
//! tests pin is the chain: the tag the answer comes from, and the label that says so.
use std::fs;

use digup_core::dates;
use digup_native::exif;

/// One IFD entry: its tag, its TIFF type, its count, and the bytes of its value (the ASCII values
/// carry the NUL the writers include, so the count is the payload's length).
struct Entry {
    tag: u16,
    kind: u16,
    count: u32,
    payload: Vec<u8>,
}

fn ascii(tag: u16, text: &str) -> Entry {
    let mut payload = text.as_bytes().to_vec();
    payload.push(0);
    Entry {
        tag,
        kind: 2,
        count: payload.len() as u32,
        payload,
    }
}

fn rationals(tag: u16, parts: &[(i64, i64)]) -> Entry {
    let mut payload = Vec::new();
    for &(numerator, denominator) in parts {
        payload.extend_from_slice(&(numerator as u32).to_le_bytes());
        payload.extend_from_slice(&(denominator as u32).to_le_bytes());
    }
    Entry {
        tag,
        kind: 5,
        count: parts.len() as u32,
        payload,
    }
}

fn long(tag: u16, value: u32) -> Entry {
    Entry {
        tag,
        kind: 4,
        count: 1,
        payload: value.to_le_bytes().to_vec(),
    }
}

fn short(tag: u16, value: u16) -> Entry {
    Entry {
        tag,
        kind: 3,
        count: 1,
        payload: [value as u8, (value >> 8) as u8, 0, 0].to_vec(),
    }
}

/// A little-endian TIFF: the header, IFD0, its payloads, the Exif IFD, its payloads, the GPS IFD,
/// its payloads. Values of four bytes or fewer ride the entry itself; longer ones ride an offset,
/// exactly as TIFF spells them. The `Exif IFD` (0x8769) and `GPS Info` (0x8825) pointers are filled
/// with the layout below, so a fixture names them as `long(tag, 0)` and gets the real offsets.
/// `ifd1` is the thumbnail IFD IFD0 points at.
fn tiff(ifd0: &[Entry], exif_ifd: &[Entry], gps: &[Entry], ifd1: &[Entry]) -> Vec<u8> {
    let size = |entries: &[Entry]| 2 + 12 * entries.len() + 4;
    let payloads = |entries: &[Entry]| -> usize {
        entries
            .iter()
            .filter(|e| e.payload.len() > 4)
            .map(|e| e.payload.len())
            .sum()
    };
    let ifd0_at = 8usize;
    let exif_at = ifd0_at + size(ifd0) + payloads(ifd0);
    let gps_at = exif_at + size(exif_ifd) + payloads(exif_ifd);
    let ifd1_at = gps_at + size(gps) + payloads(gps);
    let next_ifd = if ifd1.is_empty() { 0 } else { ifd1_at as u32 };

    let mut out = Vec::new();
    out.extend_from_slice(b"II*\0");
    out.extend_from_slice(&(ifd0_at as u32).to_le_bytes());

    let block =
        |entries: &[Entry], at: usize, next: u32, pointers: &[(u16, u32)], out: &mut Vec<u8>| {
            let mut offset = at + size(entries);
            out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
            for entry in entries {
                out.extend_from_slice(&entry.tag.to_le_bytes());
                out.extend_from_slice(&entry.kind.to_le_bytes());
                out.extend_from_slice(&entry.count.to_le_bytes());
                if let Some((_, target)) = pointers.iter().find(|(tag, _)| *tag == entry.tag) {
                    out.extend_from_slice(&target.to_le_bytes());
                } else if entry.payload.len() <= 4 {
                    let mut value = entry.payload.clone();
                    value.resize(4, 0);
                    out.extend_from_slice(&value);
                } else {
                    out.extend_from_slice(&(offset as u32).to_le_bytes());
                    offset += entry.payload.len();
                }
            }
            // The next-IFD pointer closes the entry list, and the payloads follow it.
            out.extend_from_slice(&next.to_le_bytes());
            for entry in entries {
                if entry.payload.len() > 4 {
                    out.extend_from_slice(&entry.payload);
                }
            }
        };

    block(
        ifd0,
        ifd0_at,
        next_ifd,
        &[(0x8769, exif_at as u32), (0x8825, gps_at as u32)],
        &mut out,
    );
    block(exif_ifd, exif_at, 0, &[], &mut out);
    block(gps, gps_at, 0, &[], &mut out);
    block(ifd1, ifd1_at, 0, &[], &mut out);
    out
}

fn read(bytes: &[u8], name: &str) -> exif::Exif {
    let work = tempfile::tempdir().expect("a work folder");
    let path = work.path().join(name);
    fs::write(&path, bytes).expect("write the fixture");
    // The tempdir is dropped when the caller is done with the answer it read.
    let meta = exif::read(&path).expect("the TIFF this builder makes has EXIF");
    drop(work);
    meta
}

#[test]
fn datetimeoriginal_wins_the_chain_and_says_exif() {
    let bytes = tiff(
        &[
            short(0x0112, 6),
            ascii(0x0132, "2020:01:01 00:00:00"),
            long(0x8769, 0), // filled below
        ],
        &[
            ascii(0x9003, "2022:01:10 10:20:36"),
            ascii(0x9004, "2021:05:05 05:05:05"),
        ],
        &[],
        &[],
    );
    let meta = read(&bytes, "original.jpg.tiff");
    assert_eq!(
        meta.date_time_original.as_deref(),
        Some("2022:01:10 10:20:36")
    );
    assert_eq!(
        meta.date_time_digitized.as_deref(),
        Some("2021:05:05 05:05:05"),
        "the second tag is read too, and stays for the record"
    );
    assert_eq!(meta.date_time.as_deref(), Some("2020:01:01 00:00:00"));
    let want = dates::exif_date("2022:01:10 10:20:36", None).expect("the wall clock");
    assert_eq!(
        meta.taken(),
        Some((want, "exif")),
        "the first tag of the chain wins"
    );
}

#[test]
fn a_blank_datetimeoriginal_falls_to_the_next_tag() {
    // The cameras' blank tag: `0000:00:00 00:00:00`, 20 bytes like every DateTimeOriginal.
    let bytes = tiff(
        &[long(0x8769, 0)],
        &[
            ascii(0x9003, "0000:00:00 00:00:00"),
            ascii(0x9004, "2021:05:05 05:05:05"),
        ],
        &[],
        &[],
    );
    let meta = read(&bytes, "blank.tiff");
    let want = dates::exif_date("2021:05:05 05:05:05", None).expect("the digitized stamp");
    assert_eq!(
        meta.taken(),
        Some((want, "exif")),
        "a tag that says nothing does not win the chain (PhotoPrism's rule)"
    );
}

#[test]
fn the_ifd0_date_answers_when_the_exif_ifd_has_none() {
    let bytes = tiff(&[ascii(0x0132, "2019:07:04 21:30:00")], &[], &[], &[]);
    let meta = read(&bytes, "ifd0-only.tiff");
    let want = dates::exif_date("2019:07:04 21:30:00", None).expect("DateTime, IFD0");
    assert_eq!(meta.taken(), Some((want, "exif")));
}

#[test]
fn a_thumbnail_ifd_never_overrides_the_main_ifd() {
    // IFD1 (the thumbnail) carries its own orientation and its own date. PhotoPrism's #2231: they
    // must not stand in for the picture's — so this reader never scans IFD1 at all.
    let bytes = tiff(
        &[short(0x0112, 6), ascii(0x0132, "2019:07:04 21:30:00")],
        &[],
        &[],
        &[short(0x0112, 8), ascii(0x0132, "2030:01:01 00:00:00")],
    );
    let meta = read(&bytes, "thumbnail.tiff");
    assert_eq!(
        meta.orientation, 6,
        "IFD0's orientation, not the thumbnail's"
    );
    let want = dates::exif_date("2019:07:04 21:30:00", None).expect("IFD0's date");
    assert_eq!(meta.taken(), Some((want, "exif")), "and IFD0's date");
}

#[test]
fn the_subsec_fraction_is_read_and_the_epoch_stays_whole_seconds() {
    let bytes = tiff(
        &[
            ascii(0x9005, "123"), // IFD0's SubSecTime, 4 bytes: stored inline in the entry
            long(0x8769, 0),      // the Exif IFD pointer, filled by the builder's layout
        ],
        &[
            ascii(0x9003, "2022:01:10 10:20:36"),
            ascii(0x9006, "456"), // 4 bytes with its NUL: this one rides the entry inline too
        ],
        &[],
        &[],
    );
    let meta = read(&bytes, "subsec.tiff");
    assert_eq!(meta.sub_sec.as_deref(), Some("123"), "the inline value");
    assert_eq!(meta.sub_sec_original.as_deref(), Some("456"));
    let plain = dates::exif_date("2022:01:10 10:20:36", None).expect("whole seconds");
    let with_fraction = dates::exif_date("2022:01:10 10:20:36", Some("456")).expect("the fraction");
    assert_eq!(plain, with_fraction, "the epoch is whole seconds");
    assert_eq!(meta.taken(), Some((plain, "exif")));
}

#[test]
fn the_gps_timestamp_answers_utc_and_says_gps() {
    let bytes = tiff(
        &[
            long(0x8825, 0), // the GPS IFD pointer, filled by the builder's layout
        ],
        &[ascii(0x9003, "0000:00:00 00:00:00")],
        &[
            ascii(0x0011, "2022:01:10"),
            rationals(0x0007, &[(10, 1), (20, 1), (3600, 100)]),
        ],
        &[],
    );
    let meta = read(&bytes, "gps.tiff");
    assert_eq!(meta.gps_date.as_deref(), Some("2022:01:10"));
    assert_eq!(meta.gps_time.as_deref(), Some("10:20:36"), "3600/100 = 36");
    let want = dates::container_date("2022-01-10T10:20:36Z").expect("the UTC instant");
    assert_eq!(
        meta.taken(),
        Some((want, "gps")),
        "the GPS stamp is UTC, and the label says where the date came from"
    );
}

#[test]
fn a_file_with_no_date_tags_answers_no_taken() {
    let bytes = tiff(&[short(0x0112, 3)], &[], &[], &[]);
    let meta = read(&bytes, "no-dates.tiff");
    assert_eq!(meta.orientation, 3);
    assert_eq!(meta.taken(), None);
}

#[test]
fn a_gps_date_with_no_time_still_names_its_day() {
    let bytes = tiff(&[long(0x8825, 0)], &[], &[ascii(0x0011, "2022:01:10")], &[]);
    let meta = read(&bytes, "gps-date-only.tiff");
    let want = dates::container_date("2022-01-10T00:00:00Z").expect("midnight UTC");
    assert_eq!(meta.taken(), Some((want, "gps")));
}
