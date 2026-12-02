//! The capture-date chain (`docs/implementation/METADATA.md` §1–§3) on the store: which source
//! stamps a file's `info.taken_at`, the label (`info.taken_from`) that says so, the one-time fill of
//! a pre-Calculator index, and the window mask's edges.
//!
//! The epochs themselves are pinned in `crates/core/src/dates.rs` (its tests read the wall clock in
//! the machine's own zone), and the tag chain that feeds them is pinned in
//! `crates/native/tests/exif_dates.rs`. What lives here is the store's law: every `done` file ends
//! with a date and the label naming where it came from; the info map stays `[String: String]` (the
//! engine's own cast rule — a number in it empties the whole map); the fill runs once and is
//! idempotent; and a store the fill never stamped refuses a date search instead of answering the
//! whole field's winners for it.
//!
//! No model is involved: these are store verbs, so the gate runs without the pinned models.
use std::collections::HashMap;

use serde_json::Value;

use digup_core::db::Sql;
use digup_core::index_store::IndexStore;
use digup_core::{dates, Candidate, FileKind, MAIN_FILE};

fn cand(path: &str, kind: FileKind, mtime: i64) -> Candidate {
    Candidate {
        path: path.to_string(),
        kind,
        size: 100,
        mtime: mtime as f64,
        inode: 7,
        device: 3,
    }
}

fn info(entries: &[(&str, &str)]) -> HashMap<String, String> {
    entries
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

fn id_of(store: &IndexStore, path: &str) -> i64 {
    let mut id = 0;
    store
        .db
        .query(
            "SELECT id FROM files WHERE path = ?",
            [Sql::Text(path.to_string())],
            |row| {
                id = row.int(0);
                Ok(())
            },
        )
        .unwrap();
    assert!(id > 0, "{path} is indexed");
    id
}

fn all_ids(store: &IndexStore) -> Vec<i64> {
    let mut ids = Vec::new();
    store
        .db
        .query("SELECT id FROM files ORDER BY id", [], |row| {
            ids.push(row.int(0));
            Ok(())
        })
        .unwrap();
    ids
}

/// The stored `info` of one row, as the engine reads it (`SELECT info`). A row the index
/// skipped carries NULL, which reads as JSON `null` here so the pins can say so.
fn raw_info(store: &IndexStore, id: i64) -> Value {
    let mut text = None;
    store
        .db
        .query(
            "SELECT info FROM files WHERE id = ?",
            [Sql::Int(id)],
            |row| {
                text = row.text(0);
                Ok(())
            },
        )
        .unwrap();
    match text {
        Some(text) => serde_json::from_str(&text).expect("stored JSON"),
        None => Value::Null,
    }
}

fn taken(store: &IndexStore, id: i64) -> (i64, String) {
    let map = raw_info(store, id)
        .as_object()
        .expect("an info object")
        .clone();
    let at = map
        .get("taken_at")
        .and_then(Value::as_str)
        .expect("a done file carries its capture date")
        .to_string();
    let from = map
        .get("taken_from")
        .and_then(Value::as_str)
        .expect("and the label saying where it came from")
        .to_string();
    (
        at.parse::<i64>()
            .expect("the date is spelled as seconds, as a string"),
        from,
    )
}

/// The five files, one per source of the chain. The photo and the clip carry what the indexer
/// writes (`exif` from the EXIF/GPS chain, `container` from the container's `creation_time`); the
/// rest arrive with nothing, which is where the name and the file's own time step in. The mtimes
/// are pinned so the `file` label's answer is a number the test can name.
fn build(tmp: &std::path::Path) -> IndexStore {
    let store = IndexStore::open(tmp, MAIN_FILE).unwrap();
    store.set_scope(Some(vec!["/s".to_string()])).unwrap();

    let exif_at = dates::exif_date("2022:01:10 10:20:36", None).expect("the camera's wall clock");
    let photo = store
        .insert(&cand("/s/IMG_2022.jpg", FileKind::Image, 1_700_000_000))
        .unwrap();
    store
        .finish(
            photo,
            "done",
            None,
            info(&[
                ("width", "4000"),
                ("taken", "2022:01:10 10:20:36"),
                ("taken_at", &exif_at.to_string()),
                ("taken_from", "exif"),
            ]),
        )
        .unwrap();

    let clip_at = dates::container_date("2023-07-08T09:10:11Z").expect("the container's stamp");
    let clip = store
        .insert(&cand("/s/clip.mp4", FileKind::Video, 1_700_000_001))
        .unwrap();
    store
        .finish(
            clip,
            "done",
            None,
            info(&[
                ("duration", "12.0"),
                ("taken_at", &clip_at.to_string()),
                ("taken_from", "container"),
            ]),
        )
        .unwrap();

    // A scanner's name says its day; the dots that spell the extension are its seconds.
    let scan = store
        .insert(&cand(
            "/s/2024-03-05 14.22.33.pdf",
            FileKind::Pdf,
            1_700_000_002,
        ))
        .unwrap();
    store.finish(scan, "done", None, HashMap::new()).unwrap();

    // Nothing says a day for these two, so their modification time answers — and says so.
    let plain = store
        .insert(&cand("/s/notes.txt", FileKind::Doc, 1_700_000_003))
        .unwrap();
    store.finish(plain, "done", None, HashMap::new()).unwrap();
    let counter = store
        .insert(&cand("/s/IMG_4820.jpg", FileKind::Image, 1_700_000_004))
        .unwrap();
    store.finish(counter, "done", None, HashMap::new()).unwrap();
    store
}

#[test]
fn the_capture_date_chain_stamps_every_done_file() {
    let tmp = tempfile::tempdir().unwrap();
    let store = build(tmp.path());

    let mut stamped = 0;
    for id in all_ids(&store) {
        let (at, from) = taken(&store, id);
        assert!(at >= 0, "a capture date is an epoch, not a wall clock");
        assert!(
            matches!(
                from.as_str(),
                "exif" | "gps" | "container" | "name" | "file"
            ),
            "the label names a source of the chain, never a guess: {from}"
        );
        stamped += 1;
    }
    assert_eq!(stamped, 5, "every file the index finished carries its date");
}

#[test]
fn the_chain_picks_the_first_source_that_names_a_day() {
    let tmp = tempfile::tempdir().unwrap();
    let store = build(tmp.path());

    assert_eq!(
        taken(&store, id_of(&store, "IMG_2022.jpg")),
        (
            dates::exif_date("2022:01:10 10:20:36", None).expect("the wall clock"),
            "exif".to_string()
        ),
        "the camera's own tag wins, and the label says so"
    );
    assert_eq!(
        taken(&store, id_of(&store, "clip.mp4")),
        (
            dates::container_date("2023-07-08T09:10:11Z").expect("the container's stamp"),
            "container".to_string()
        ),
        "a video's container stamp, read with the offset it carries"
    );
    assert_eq!(
        taken(&store, id_of(&store, "2024-03-05 14.22.33.pdf")),
        (
            dates::name_date("2024-03-05 14.22.33.pdf").expect("the name's day"),
            "name".to_string()
        ),
        "the name's date, with the extension's dots read as its seconds"
    );
    assert_eq!(
        taken(&store, id_of(&store, "notes.txt")),
        (1_700_000_003, "file".to_string()),
        "nothing else named a day, so the modification time answers, said as its own"
    );
    assert_eq!(
        taken(&store, id_of(&store, "IMG_4820.jpg")),
        (1_700_000_004, "file".to_string()),
        "a camera counter is not a date"
    );
}

#[test]
fn the_capture_keys_stay_strings_so_the_info_map_survives() {
    let tmp = tempfile::tempdir().unwrap();
    let store = build(tmp.path());
    for id in all_ids(&store) {
        let map = raw_info(&store, id);
        for (key, value) in map.as_object().expect("an info object") {
            assert!(
                value.is_string(),
                "`info` is [String: String]: {key} is {value} — a number in the map makes the \
                 engine's own cast empty the whole thing"
            );
        }
        // The engine's reader sees every key, the capture keys included (a non-string value
        // empties the map it returns: `info_of`, `searcher.rs`'s hit loop).
        let info = store.info_of(id).unwrap();
        for key in map.as_object().expect("an info object").keys() {
            assert!(info.contains_key(key), "the reader keeps {key}");
        }
        assert!(info.contains_key("taken_at"), "the reader keeps taken_at");
        assert!(info.contains_key("taken_from"), "and taken_from");
    }
}

#[test]
fn a_window_is_inclusive_on_both_edges_and_names_its_days() {
    let tmp = tempfile::tempdir().unwrap();
    let store = build(tmp.path());
    assert!(
        store.meta("taken_at_epoch").unwrap().is_some(),
        "a v7 store is stamped at open (the fill is best-effort, never a refusal)"
    );

    let day = |day: &str| -> Vec<i64> {
        let from = dates::window_edge(day, false).expect("the day's first second");
        let to = dates::window_edge(day, true).expect("and its last");
        let ids = store
            .file_ids_with_taken_between(Some(from), Some(to))
            .expect("the window answers");
        // Both edges belong to the window: every id it names is inside them.
        for id in &ids {
            let (at, _) = taken(&store, *id);
            assert!((from..=to).contains(&at), "inclusive on both edges: {at}");
        }
        ids
    };
    assert_eq!(day("2022-01-10").len(), 1, "the photo's own day");
    assert_eq!(day("2022-01-09").len(), 0, "the day before holds nothing");
    assert_eq!(day("2023-07-08").len(), 1, "the clip's container day");
    assert_eq!(day("2024-03-05").len(), 1, "the scanner's day");

    // Open edges: a "since" search and an "until" search, and the field itself.
    assert_eq!(
        store
            .file_ids_with_taken_between(None, None)
            .expect("open")
            .len(),
        5
    );
    assert_eq!(
        store
            .file_ids_with_taken_between(dates::window_edge("2023-01-01", false), None)
            .expect("since")
            .len(),
        4,
        "the 2022 day drops out"
    );
    assert_eq!(
        store
            .file_ids_with_taken_between(None, dates::window_edge("2022-12-31", true))
            .expect("until")
            .len(),
        1
    );

    // The mask query SQLite can use: the expression index is there, spelled as the query spells it.
    let mut indexes = Vec::new();
    store
        .db
        .query("PRAGMA index_list(files)", [], |row| {
            if let Some(name) = row.text(1) {
                indexes.push(name);
            }
            Ok(())
        })
        .unwrap();
    assert!(
        indexes.contains(&"files_taken_at".to_string()),
        "the window mask needs the expression index: 2.3 ms against 48 ms unindexed (measured on \
         the 173 225-row app index)"
    );
}

#[test]
fn the_fill_stamps_a_pre_calculator_index_once_and_is_idempotent() {
    let tmp = tempfile::tempdir().unwrap();
    // The upgrade path, spelled as it happens on a real box: the index predates the Calculator,
    // so its rows carry no `taken_at` and its meta has no fill stamp. (`finish` is the current
    // engine's verb and stamps as it goes, so the rows the fill must find are laid down as stored
    // bytes, the way that engine left them.)
    {
        let store = IndexStore::open(tmp.path(), MAIN_FILE).unwrap();
        store.set_scope(Some(vec!["/s".to_string()])).unwrap();
        let photo = store
            .insert(&cand("/s/IMG_2022.jpg", FileKind::Image, 1_700_000_000))
            .unwrap();
        let scan = store
            .insert(&cand(
                "/s/2024-03-05 scan.pdf",
                FileKind::Pdf,
                1_700_000_001,
            ))
            .unwrap();
        let plain = store
            .insert(&cand("/s/notes.txt", FileKind::Doc, 1_700_000_002))
            .unwrap();
        for (id, info) in [
            (
                photo,
                r#"{"taken": "2022:01:10 10:20:36", "width": "4000"}"#,
            ),
            (scan, r#"{"pages": "3"}"#),
            (plain, r#"{}"#),
        ] {
            store
                .db
                .run(
                    "UPDATE files SET state = 'done', info = ? WHERE id = ?",
                    [Sql::Text(info.to_string()), Sql::Int(id)],
                )
                .unwrap();
        }
        store.set_meta("taken_at_epoch", None).unwrap();
    }

    // Opening it with this DigUp is the fill.
    let store = IndexStore::open(tmp.path(), MAIN_FILE).unwrap();
    let photo = id_of(&store, "IMG_2022.jpg");
    let scan = id_of(&store, "2024-03-05 scan.pdf");
    let plain = id_of(&store, "notes.txt");

    assert_eq!(
        taken(&store, photo),
        (
            dates::exif_date("2022:01:10 10:20:36", None).expect("the wall clock"),
            "exif".to_string()
        ),
        "the stored EXIF string becomes the epoch, and keeps its bytes"
    );
    assert_eq!(
        raw_info(&store, photo).get("taken").and_then(Value::as_str),
        Some("2022:01:10 10:20:36"),
        "the Swift-era key rides verbatim (the parity gate's bytes)"
    );
    assert_eq!(taken(&store, scan).1, "name");
    assert_eq!(taken(&store, plain), (1_700_000_002, "file".to_string()));

    // Idempotent: the meta stamp is the gate, and a second fill writes nothing.
    let stamp = store.meta("taken_at_epoch").unwrap();
    let photo_before = raw_info(&store, photo);
    store.stamp_capture_dates().unwrap();
    assert_eq!(store.meta("taken_at_epoch").unwrap(), stamp);
    assert_eq!(raw_info(&store, photo), photo_before);

    // A store the fill never stamped refuses a date search: a window answered as the whole
    // field's winners would be the engine inventing a number.
    store.set_meta("taken_at_epoch", None).unwrap();
    let error = store
        .file_ids_with_taken_between(Some(0), None)
        .expect_err("an unstamped store refuses");
    assert!(
        error.to_string().contains("no capture dates"),
        "the refusal names the cure: {error}"
    );
}

#[test]
fn a_file_the_index_skipped_keeps_its_row_untouched() {
    let tmp = tempfile::tempdir().unwrap();
    let store = build(tmp.path());
    let skipped = store
        .insert(&cand("/s/tiny.png", FileKind::Image, 1_700_000_005))
        .unwrap();
    store
        .finish(
            skipped,
            "skipped",
            Some("small image 64×64"),
            HashMap::new(),
        )
        .unwrap();
    assert_eq!(
        raw_info(&store, skipped),
        Value::Null,
        "a `skipped` file answers no search, so the chain writes nothing onto its row: the \
         Swift-era bytes (NULL info) are what the parity gate compares"
    );
    assert!(
        store.info_of(skipped).unwrap().is_empty(),
        "and the reader sees the empty map it always saw"
    );
    // The fill never reaches it either.
    store.set_meta("taken_at_epoch", None).unwrap();
    store.stamp_capture_dates().unwrap();
    assert_eq!(raw_info(&store, skipped), Value::Null);
}

#[test]
fn a_reindex_keeps_the_date_the_chain_already_answered() {
    let tmp = tempfile::tempdir().unwrap();
    let store = build(tmp.path());
    let photo = id_of(&store, "IMG_2022.jpg");
    let before = taken(&store, photo);

    // The indexer's re-run passes its own chain again (`stamp_taken` at the image site); the
    // store never re-derives a date the caller supplied.
    store
        .finish(
            photo,
            "done",
            None,
            info(&[
                ("width", "4000"),
                ("taken", "2022:01:10 10:20:36"),
                ("taken_at", &before.0.to_string()),
                ("taken_from", &before.1),
            ]),
        )
        .unwrap();
    assert_eq!(taken(&store, photo), before);

    // A document re-read merges the stored info (`info_of`), so its date survives the merge.
    let scan = id_of(&store, "2024-03-05 14.22.33.pdf");
    let scanned = taken(&store, scan);
    let mut merged = store.info_of(scan).unwrap();
    merged.insert("pages".to_string(), "3".to_string());
    store.finish(scan, "done", None, merged).unwrap();
    assert_eq!(
        taken(&store, scan),
        scanned,
        "the name's day survives the re-read, and the new fact rides beside it"
    );
    assert_eq!(
        store
            .info_of(scan)
            .unwrap()
            .get("pages")
            .map(String::as_str),
        Some("3")
    );
}
