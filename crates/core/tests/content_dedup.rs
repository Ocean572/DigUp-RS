//! B0 (content dedup, `docs/implementation/dedup-A-B0-design-2026-12.md`): the store-level
//! laws, pinned on the bytes — the v7 → v8 write-time conversion, the twin copy's
//! byte-identity + FTS remap + info law, and the searcher's content grouping (`paths[]`,
//! `show_duplicates`, the numbers-don't-move law).
//!
//! No model anywhere: every vector here is a hand-written constant, every hash a constant.
//! The parity gate's own law rides too: the index dumps read explicit column lists, so
//! `content_hash` never enters a dump — the ⑨ suite's fixture comparison is the live pin
//! (a leaked column moves every fixture byte and reddens it).

use digup_core::index_store::{IndexStore, StoreMode};
use digup_core::searcher::{SearchHit, SearchOptions, Searcher};
use digup_core::{Candidate, FileKind, Modality, SegmentKind};
use rusqlite::Connection;

fn cand(path: &str, kind: FileKind) -> Candidate {
    Candidate {
        path: path.to_string(),
        kind,
        size: 100,
        mtime: 1.0,
        inode: 7,
        device: 3,
    }
}

fn open(dir: &std::path::Path, name: &str) -> IndexStore {
    IndexStore::open(dir, name).unwrap()
}

/// One content segment as the copy check reads it: kind, modality, excerpt, vec bytes.
type ContentSeg = (String, String, Option<String>, Option<Vec<u8>>);

/// One L2-normalized-ish direction per file: (0.6, 0.8, …) and (0.8, 0.6, …) — dot 0.96,
/// both unit-length, distinct contents stand apart in the vector loop.
fn vec_a() -> Vec<f32> {
    let mut v = vec![0.0f32; 768];
    v[0] = 0.6;
    v[1] = 0.8;
    v
}

fn vec_b() -> Vec<f32> {
    let mut v = vec![0.0f32; 768];
    v[0] = 0.8;
    v[1] = 0.6;
    v
}

// MARK: The v7 → v8 write-time conversion

/// The compat law, extended (design §B0.8): a v7 store OPENS and READS verbatim — no
/// column, no rehash, version untouched — and the FIRST WRITE verb converts it (the
/// write-time commit: the point of no return is the write, never the read).
#[test]
fn v7_store_reads_verbatim_and_the_first_write_verb_converts_it() {
    let tmp = tempfile::tempdir().unwrap();
    let store = open(tmp.path(), digup_core::MAIN_FILE);
    // Two rows, done, before the downgrade — the conversion must leave every row NULL.
    let a = store.insert(&cand("/data/a.jpg", FileKind::Image)).unwrap();
    let b = store.insert(&cand("/data/b.jpg", FileKind::Image)).unwrap();
    store.finish(a, "done", None, Default::default()).unwrap();
    store.finish(b, "done", None, Default::default()).unwrap();
    drop(store);

    // Downgrade to v7: drop the partial index, drop the column, restamp.
    {
        let conn = Connection::open(tmp.path().join(digup_core::MAIN_FILE)).unwrap();
        conn.execute_batch("DROP INDEX files_content_hash;")
            .expect("the partial index drops");
        conn.execute_batch("ALTER TABLE files DROP COLUMN content_hash;")
            .expect("the additive column drops");
        conn.execute_batch("PRAGMA user_version = 7;")
            .expect("the stamp rides back to v7");
    }

    // The open is a VERBATIM v7 read: version untouched, mode says V7, the rows read.
    let store = open(tmp.path(), digup_core::MAIN_FILE);
    assert_eq!(store.db.user_version().unwrap(), 7, "a read never migrates");
    assert_eq!(store.mode(), StoreMode::V7);
    let rows = store.files_under(&["/data".to_string()]).unwrap();
    assert_eq!(rows.len(), 2, "the v7 rows read verbatim");

    // The first WRITE verb converts: the column lands, every row reads NULL (the rehash
    // fills them — the conversion writes nothing but the schema), the counters stand.
    store
        .set_content_hash(a, &[9u8; 32])
        .expect("the write converts");
    assert_eq!(store.db.user_version().unwrap(), 8, "the write lands v8");
    assert_eq!(store.mode(), StoreMode::V8);
    let conn = Connection::open(tmp.path().join(digup_core::MAIN_FILE)).unwrap();
    let nulls: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM files WHERE content_hash IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let filled: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM files WHERE content_hash IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        (nulls, filled),
        (1, 1),
        "the conversion fills nothing; the one written hash stands"
    );
    assert!(
        store.counters_are_consistent().unwrap(),
        "the additive column fires no counter trigger — the counters stand"
    );
    // The store still reads, now as v8.
    assert_eq!(store.files_under(&["/data".to_string()]).unwrap().len(), 2);
}

// MARK: The twin copy

/// The copy law (design §B0.4): every CONTENT segment copies byte-identically (the engine
/// is deterministic — same bytes, same f16 blobs, so a copy is lossless), the FTS row
/// remaps to the new segment id (the twin is keyword-findable as if it had been embedded),
/// the NAME segment does NOT copy (path-derived; the twin keeps its own), and the info
/// law: content facts ride, name/file-derived capture dates are re-derived per row,
/// progress markers drop.
#[test]
fn twin_copy_is_byte_identical_remapped_and_honest_about_its_info() {
    let tmp = tempfile::tempdir().unwrap();
    let store = open(tmp.path(), digup_core::MAIN_FILE);

    // The twin SOURCE: done, one image segment (vector + excerpt/text), a name-derived
    // capture date, a progress marker.
    let a = store
        .insert(&cand("/data/alpha.jpg", FileKind::Image))
        .unwrap();
    let mut info_a = std::collections::HashMap::new();
    info_a.insert("width".to_string(), "4000".to_string());
    info_a.insert("taken_at".to_string(), "111".to_string());
    info_a.insert("taken_from".to_string(), "name".to_string());
    info_a.insert("read_to".to_string(), "40".to_string());
    info_a.insert("read_end".to_string(), "41".to_string());
    store.finish(a, "done", None, info_a).unwrap();
    store
        .add_segment(
            a,
            SegmentKind::Image,
            Modality::Image,
            None,
            None,
            Some("a red kite over a green field"),
            Some("a red kite over a green field"),
            Some(&vec_a()),
        )
        .unwrap();

    // The COPY TARGET: inserted (its own name row), same bytes → same hash.
    let b = store
        .insert(&cand("/data/beta.jpg", FileKind::Image))
        .unwrap();
    let hash = [7u8; 32];
    store.set_content_hash(a, &hash).unwrap();
    store.set_content_hash(b, &hash).unwrap();
    assert_eq!(store.twin_for(&hash, b).unwrap(), Some(a));
    assert_eq!(
        store.twin_for(&hash, a).unwrap(),
        None,
        "a is the lowest id — nothing precedes it"
    );

    let copied = store.copy_content_twin(a, b).unwrap();
    assert_eq!(
        copied, 1,
        "one CONTENT segment copies — the name row is not content"
    );

    // The copy is byte-identical: same kind, modality, excerpt, and the SAME vec bytes.
    let conn = Connection::open(tmp.path().join(digup_core::MAIN_FILE)).unwrap();
    let seg_of = |file: i64| -> Vec<ContentSeg> {
        conn.prepare(
            "SELECT kind, modality, excerpt, vec FROM segments WHERE file = ? AND kind != 'name' ORDER BY id",
        )
        .unwrap()
        .query_map([file], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<Vec<u8>>>(3)?,
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    };
    let segs_a = seg_of(a);
    let segs_b = seg_of(b);
    assert_eq!(segs_a, segs_b, "the content segments copy byte-for-byte");
    assert_eq!(segs_b.len(), 1);

    // The name law: b's name row is BETA's own (path-derived), never alpha's.
    let name_of = |file: i64| -> String {
        conn.query_row(
            "SELECT f.name FROM fts f JOIN segments s ON s.id = f.rowid \
             WHERE s.file = ? AND s.kind = 'name'",
            [file],
            |r| r.get(0),
        )
        .unwrap()
    };
    let name_b = name_of(b);
    assert!(
        name_b.contains("beta"),
        "the twin's name row is its own path's: {name_b}"
    );
    assert!(
        !name_b.contains("alpha"),
        "the source's name never copies: {name_b}"
    );

    // The FTS remap: the twin's copied segment is keyword-findable — a search for the
    // excerpt's words answers the twin through its remapped row. The twins carry the same
    // content hash, so the DEFAULT answer collapses them (one row, the copies ride
    // `paths[]`); the opt-out answers both rows — the findability pin rides the opt-out,
    // the collapse shape is pinned here too.
    let mut searcher = Searcher::new(&store, false).expect("the searcher");
    let collapsed = searcher
        .search(
            "kite",
            None,
            &SearchOptions {
                limit: 20,
                ..SearchOptions::default()
            },
        )
        .expect("search");
    assert_eq!(
        collapsed.len(),
        1,
        "the twins collapse to their representative: {collapsed:?}"
    );
    assert_eq!(collapsed[0].path, "/data/alpha.jpg");
    assert_eq!(
        collapsed[0].paths,
        vec!["/data/alpha.jpg".to_string(), "/data/beta.jpg".to_string()],
        "the collapsed twin rides the representative's paths list"
    );
    let hits = searcher
        .search(
            "kite",
            None,
            &SearchOptions {
                show_duplicates: true,
                ..SearchOptions::default()
            },
        )
        .expect("search");
    let paths: Vec<&str> = hits.iter().map(|h| h.path.as_str()).collect();
    assert_eq!(
        paths,
        vec!["/data/alpha.jpg", "/data/beta.jpg"],
        "the remapped FTS row makes the twin findable: {paths:?}"
    );
    // …and the twin's hit points at ITS OWN segment (the remapped row, not the source's).
    let twin_hit = hits.iter().find(|h| h.path.ends_with("beta.jpg")).unwrap();
    let own: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM segments WHERE file = ? AND id = ?",
            (b, twin_hit.segment_id),
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(own, 1, "the twin's hit rides its own remapped segment");

    // The info law: the content fact rides; the name-derived capture date is RE-DERIVED
    // for the twin from its own path/time (never the source's); the progress markers drop.
    let info_b: std::collections::HashMap<String, String> = serde_json::from_str(
        &conn
            .query_row("SELECT info FROM files WHERE id = ?", [b], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        info_b.get("width").map(String::as_str),
        Some("4000"),
        "the content fact rides"
    );
    assert_ne!(
        info_b.get("taken_at").map(String::as_str),
        Some("111"),
        "the source's name-derived date never rides — finish re-derives from the twin's own"
    );
    assert!(
        !info_b.contains_key("read_to") && !info_b.contains_key("read_end"),
        "the progress markers drop: {info_b:?}"
    );

    // The state law: the twin is done, its hash stands, the counters stand.
    let state_b: String = conn
        .query_row("SELECT state FROM files WHERE id = ?", [b], |r| r.get(0))
        .unwrap();
    assert_eq!(state_b, "done");
    let hash_b: Option<Vec<u8>> = conn
        .query_row("SELECT content_hash FROM files WHERE id = ?", [b], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(
        hash_b,
        Some(hash.to_vec()),
        "the copy never touches the row's own hash"
    );
    assert!(
        store.counters_are_consistent().unwrap(),
        "the seg_ai trigger counts the copies"
    );
}

// MARK: The searcher's content grouping

/// The grouping law (design §B0.3): exact duplicates collapse POST-ranking (no score, z,
/// or cosine moves), the dropped copies ride the representative's `paths[]`, and
/// `show_duplicates` restores one row per path with the exact pre-B0 shape.
#[test]
fn search_collapses_identical_content_and_the_numbers_never_move() {
    let tmp = tempfile::tempdir().unwrap();
    let store = open(tmp.path(), digup_core::MAIN_FILE);

    // Three done files: a and b carry IDENTICAL bytes (same hash, same vector — the
    // deterministic engine's own law), c is its own content.
    let a = store.insert(&cand("/data/a.jpg", FileKind::Image)).unwrap();
    let b = store.insert(&cand("/data/b.jpg", FileKind::Image)).unwrap();
    let c = store.insert(&cand("/data/c.jpg", FileKind::Image)).unwrap();
    let hash = [3u8; 32];
    store.set_content_hash(a, &hash).unwrap();
    store.set_content_hash(b, &hash).unwrap();
    // c carries NO hash — the never-rehashed row: it is always its own content.
    for (file, vec) in [(a, vec_a()), (b, vec_a()), (c, vec_b())] {
        store
            .add_segment(
                file,
                SegmentKind::Image,
                Modality::Image,
                None,
                None,
                None,
                None,
                Some(&vec),
            )
            .unwrap();
        store
            .finish(file, "done", None, Default::default())
            .unwrap();
    }

    let mut searcher = Searcher::new(&store, true).expect("the searcher loads vectors");
    // A query word no segment carries: the keyword path answers nothing, the vector loop
    // ranks. The gate opens (a 3-vector pool cannot reach 2σ — the engine's small-corpus
    // law), so every candidate stands and the grouping is what moves the answer.
    let opts = SearchOptions {
        limit: 20,
        z_gate: -1e9,
        ..SearchOptions::default()
    };
    let grouped = searcher
        .search("xylophone", Some(&vec_a()), &opts)
        .expect("the grouped search");
    let ungrouped = searcher
        .search(
            "xylophone",
            Some(&vec_a()),
            &SearchOptions {
                show_duplicates: true,
                ..opts
            },
        )
        .expect("the opt-out search");

    // Grouped: a and b collapse to their top-scoring representative (a — lower id breaks
    // the tie), c stands alone. The dropped copy rides paths[].
    assert_eq!(grouped.len(), 2, "the duplicate collapses: {grouped:?}");
    let rep = &grouped[0];
    assert_eq!(rep.path, "/data/a.jpg");
    assert_eq!(
        rep.paths,
        vec!["/data/a.jpg".to_string(), "/data/b.jpg".to_string()],
        "the representative's own path first, the rest path-sorted"
    );
    assert_eq!(grouped[1].path, "/data/c.jpg");
    assert!(
        grouped[1].paths.is_empty(),
        "unique content (no hash) answers no paths list"
    );

    // Opt-out: one row per path, the EXACT pre-B0 shape — no paths field anywhere.
    assert_eq!(
        ungrouped.len(),
        3,
        "show_duplicates answers every copy: {ungrouped:?}"
    );
    for hit in &ungrouped {
        assert!(
            hit.paths.is_empty(),
            "the opt-out carries no paths field: {:?}",
            hit.path
        );
    }
    // The tie order: a and b score alike, the lower id leads.
    assert_eq!(ungrouped[0].path, "/data/a.jpg");
    assert_eq!(ungrouped[1].path, "/data/b.jpg");
    assert_eq!(ungrouped[2].path, "/data/c.jpg");

    // The numbers-don't-move law: the representative's score, z, and cosine are IDENTICAL
    // with and without grouping — grouping drops rows, it never re-scores.
    let u = ungrouped.iter().find(|h| h.path == "/data/a.jpg").unwrap();
    assert_eq!(rep.score, u.score, "grouping never moves a score");
    assert_eq!(rep.z, u.z, "grouping never moves a z");
    assert_eq!(rep.cosine, u.cosine, "grouping never moves a cosine");
    // …and the collapsed copy carries the SAME numbers as the representative (same
    // content, same vector — the engine's determinism, made visible).
    let dup = ungrouped.iter().find(|h| h.path == "/data/b.jpg").unwrap();
    assert_eq!(dup.score, u.score);
    assert_eq!(dup.z, u.z);
}

/// The scope law (design §B0.5): `paths[]` respects the search's own pool — a hit never
/// answers a path the scope excludes.
#[test]
fn paths_respect_the_search_scope() {
    let tmp = tempfile::tempdir().unwrap();
    let store = open(tmp.path(), digup_core::MAIN_FILE);
    let a = store
        .insert(&cand("/data/one/a.jpg", FileKind::Image))
        .unwrap();
    let b = store
        .insert(&cand("/else/where/b.jpg", FileKind::Image))
        .unwrap();
    let hash = [5u8; 32];
    store.set_content_hash(a, &hash).unwrap();
    store.set_content_hash(b, &hash).unwrap();
    for (file, vec) in [(a, vec_a()), (b, vec_a())] {
        store
            .add_segment(
                file,
                SegmentKind::Image,
                Modality::Image,
                None,
                None,
                None,
                None,
                Some(&vec),
            )
            .unwrap();
        store
            .finish(file, "done", None, Default::default())
            .unwrap();
    }

    let mut searcher = Searcher::new(&store, true).expect("the searcher");
    let scope = vec!["/data/one".to_string()];
    let hits = searcher
        .search(
            "xylophone",
            Some(&vec_a()),
            &SearchOptions {
                limit: 20,
                z_gate: -1e9,
                under: Some(&scope),
                ..SearchOptions::default()
            },
        )
        .expect("the scoped search");
    assert_eq!(hits.len(), 1, "the scope keeps only /data/one: {hits:?}");
    assert_eq!(
        hits[0].paths,
        vec!["/data/one/a.jpg".to_string()],
        "the out-of-scope twin never rides the paths list"
    );
    // The unscoped answer carries both.
    let all = searcher
        .search(
            "xylophone",
            Some(&vec_a()),
            &SearchOptions {
                limit: 20,
                z_gate: -1e9,
                ..SearchOptions::default()
            },
        )
        .expect("the unscoped search");
    assert_eq!(all.len(), 1, "the duplicate still collapses unscoped");
    assert_eq!(
        all[0].paths,
        vec![
            "/data/one/a.jpg".to_string(),
            "/else/where/b.jpg".to_string()
        ],
        "both copies ride, path-sorted"
    );
}

/// The pre-B0 shape, pinned: a store that never converted (v7) or never hashed answers
/// every file as its own content — no grouping, no paths, the exact old answer.
#[test]
fn a_store_without_hashes_answers_every_file_as_its_own_content() {
    let tmp = tempfile::tempdir().unwrap();
    let store = open(tmp.path(), digup_core::MAIN_FILE);
    let a = store.insert(&cand("/data/a.jpg", FileKind::Image)).unwrap();
    let b = store.insert(&cand("/data/b.jpg", FileKind::Image)).unwrap();
    for (file, vec) in [(a, vec_a()), (b, vec_a())] {
        store
            .add_segment(
                file,
                SegmentKind::Image,
                Modality::Image,
                None,
                None,
                None,
                None,
                Some(&vec),
            )
            .unwrap();
        store
            .finish(file, "done", None, Default::default())
            .unwrap();
    }
    // No hash on either row (the never-rehashed library): identical vectors, but content
    // identity is the HASH's law, not the vector's — both rows stand.
    let mut searcher = Searcher::new(&store, true).expect("the searcher");
    let hits: Vec<SearchHit> = searcher
        .search(
            "xylophone",
            Some(&vec_a()),
            &SearchOptions {
                limit: 20,
                z_gate: -1e9,
                ..SearchOptions::default()
            },
        )
        .expect("search");
    assert_eq!(hits.len(), 2, "no hash, no grouping: {hits:?}");
    for hit in &hits {
        assert!(hit.paths.is_empty());
    }
}
