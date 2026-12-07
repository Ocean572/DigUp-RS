//! B0 (content dedup, `docs/implementation/dedup-A-B0-design-2026-12.md`) — the
//! indexer-side laws: the rehash retrofit fills every NULL row (skipping unreadable
//! files, resuming after a stop, idempotent), and `run` intercepts twins BEFORE the
//! embedding — against the STORE only (a committed `done` twin is copied; the seam is
//! parity-safe by construction: a fresh index has no committed twin, so the first run
//! of an index is the pipeline's, event for event). No model anywhere: the fake
//! embedder counts what it was asked to embed, and the twin's law is that it is never
//! asked.
//!
//! Unix-only (the suite's temp folders, as `cli_scope.rs` is).

#![cfg(unix)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use digup_core::index_store::IndexStore;
use digup_core::options::IndexOptions;
use digup_core::searcher::{SearchOptions, Searcher};
use digup_core::{Candidate, FileKind};
use digup_runtime::indexer::{rehash, Indexer};
use digup_runtime::worker::{Embedder, Embedding, WorkerInfo};

/// The engine's own vector width (vectors.rs): the fake writes real-shaped rows.
const DIM: usize = 768;

fn temp_folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("digup-content-dedup-{name}"));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn write(folder: &Path, name: &str, body: &str) -> PathBuf {
    let path = folder.join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&path, body).unwrap();
    path
}

fn cand(path: &Path, kind: FileKind) -> Candidate {
    Candidate {
        path: path.to_string_lossy().into_owned(),
        kind,
        size: std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0),
        mtime: 1.0,
        inode: 7,
        device: 3,
    }
}

/// The fake embedder that COUNTS: every text it is asked to embed rides the shared
/// counter — the twin's law is that the copy is never asked, and the counter is the pin.
struct CountingEmbedder {
    info: WorkerInfo,
    texts: Arc<AtomicUsize>,
}

impl CountingEmbedder {
    fn new(texts: Arc<AtomicUsize>) -> Self {
        Self {
            info: WorkerInfo {
                model: "fake-embed".to_string(),
                revision: "dedup-test-0001".to_string(),
                runtime: "rust-port".to_string(),
                dtype: "f32".to_string(),
                dim: DIM,
                text_only: true,
                load_seconds: Some(0.0),
            },
            texts,
        }
    }
}

impl Embedder for CountingEmbedder {
    fn info(&self) -> &WorkerInfo {
        &self.info
    }

    fn embed_texts(&self, texts: &[String]) -> digup_runtime::Result<Vec<Vec<f32>>> {
        self.texts.fetch_add(texts.len(), Ordering::SeqCst);
        // Deterministic PER TEXT: identical bytes → the identical row (the twin law's
        // own shape), different text → a different row. The base (0.6, 0.8, …) is
        // L2-normalized; the checksum nudges one component so distinct contents stand
        // apart (the z scale stays degenerate — the answers are decided by words, the
        // shape the Swift FakeEmbedder gave).
        Ok(texts
            .iter()
            .map(|t| {
                let mut v = vec![0.0f32; DIM];
                v[0] = 0.6;
                v[1] = 0.8;
                let sum: u32 = t.bytes().map(|b| b as u32).sum();
                v[2] = (sum % 997) as f32 / 997.0 * 0.1;
                v
            })
            .collect::<Vec<Vec<f32>>>())
    }

    fn embed_images(
        &self,
        paths: &[String],
        _budget: i32,
    ) -> digup_runtime::Result<Vec<Embedding>> {
        Ok(paths
            .iter()
            .map(|_| Embedding::failed("fake embedder: no media"))
            .collect())
    }

    fn embed_audio(&self, paths: &[String]) -> digup_runtime::Result<Vec<Embedding>> {
        Ok(paths
            .iter()
            .map(|_| Embedding::failed("fake embedder: no media"))
            .collect())
    }

    fn close(&mut self) {}
}

// MARK: The rehash retrofit

/// The retrofit law (design §B0.6): every NULL row gets its bytes' sha256 (the content
/// identity — the stored hash IS `sha256` of the file), unreadable files skip honestly,
/// a stopped pass resumes (nothing half-written), and a second pass has nothing to do.
#[test]
fn rehash_fills_null_rows_skips_unreadable_and_is_idempotent() {
    let folder = temp_folder("rehash");
    let root = folder.join("media");
    std::fs::create_dir_all(&root).unwrap();
    let a = write(&root, "a.txt", "the first document about kites");
    let b = write(&root, "b.txt", "the second document about boats");
    let gone = write(
        &root,
        "gone.txt",
        "this file will be deleted before the pass",
    );

    let index = folder.join("index");
    let store = IndexStore::open(&index, digup_core::MAIN_FILE).unwrap();
    let a_id = store.insert(&cand(&a, FileKind::Doc)).unwrap();
    let b_id = store.insert(&cand(&b, FileKind::Doc)).unwrap();
    let gone_id = store.insert(&cand(&gone, FileKind::Doc)).unwrap();
    for id in [a_id, b_id, gone_id] {
        store.finish(id, "done", None, HashMap::new()).unwrap();
    }
    // The unreadable file: deleted after its row landed — the pass skips it honestly.
    std::fs::remove_file(&gone).unwrap();

    // A stopped pass writes nothing: the resume law (the next run starts fresh).
    let stopped = rehash(&store, &|| true, &mut |_, _, _| {}).unwrap();
    assert_eq!(
        (stopped.hashed, stopped.skipped),
        (0, 0),
        "a stopped pass hashes nothing"
    );

    let mut seen = 0i64;
    let report = rehash(&store, &|| false, &mut |done, total, _path| {
        assert_eq!(total, 3, "the pass owes every NULL row");
        seen = done;
    })
    .expect("the rehash pass");
    assert_eq!(seen, 2, "progress rides every row but the last stop");
    assert_eq!(report.hashed, 2, "the two readable rows hash");
    assert_eq!(report.skipped, 1, "the deleted file skips honestly");
    let expected_bytes =
        std::fs::metadata(&a).unwrap().len() as i64 + std::fs::metadata(&b).unwrap().len() as i64;
    assert_eq!(report.bytes, expected_bytes, "the read bytes are counted");

    // The stored hash IS the file's sha256 — the content identity, byte for byte.
    let stored_hash = |id: i64| -> Option<Vec<u8>> {
        let conn = rusqlite::Connection::open(&store.file).unwrap();
        conn.query_row("SELECT content_hash FROM files WHERE id = ?", [id], |r| {
            r.get(0)
        })
        .ok()
    };
    let sha = |path: &Path| -> Vec<u8> {
        use sha2::{Digest, Sha256};
        let bytes = std::fs::read(path).unwrap();
        let digest = Sha256::digest(bytes);
        digest.to_vec()
    };
    assert_eq!(
        stored_hash(a_id),
        Some(sha(&a)),
        "a's hash is its bytes' sha256"
    );
    assert_eq!(
        stored_hash(b_id),
        Some(sha(&b)),
        "b's hash is its bytes' sha256"
    );
    assert_eq!(
        stored_hash(gone_id),
        None,
        "the unreadable row keeps its NULL — the next run retries it"
    );

    // Idempotent for the hashed rows: a second pass re-hashes nothing. The unreadable row
    // is the honest exception — it still owes a hash, so it is retried and skipped again
    // (the next run retries it once the file is back).
    let again = rehash(&store, &|| false, &mut |_, _, _| {}).unwrap();
    assert_eq!(
        (again.hashed, again.bytes),
        (0, 0),
        "the retrofit re-hashes nothing"
    );
    assert_eq!(
        again.skipped, 1,
        "the unreadable row is retried, and skips again"
    );
}

// MARK: The twin interception in `run`

/// The interception law (design §B0.2, corrected 2026-12-07 at the v0.9.5 release
/// gate): `run` hashes the queue first — a file whose bytes match an already-COMMITTED
/// `done` twin copies it (the worker never sees it). Queue-internal duplicates are the
/// pipeline's own: the event contract is one event per file with the pipeline's state
/// and note (the ⑩ suite pins the stream byte-for-byte), so a fresh index's first run
/// is the pipeline's exactly — and the twin arrives in a LATER run, where the committed
/// source is there to copy. The embed counter is the pin: run 1 embeds the two distinct
/// contents; run 2's copy is never asked.
#[test]
fn index_run_copies_a_committed_twin_without_embedding() {
    let folder = temp_folder("twins");
    let root = folder.join("media");
    std::fs::create_dir_all(&root).unwrap();
    let text = "a kite flies over a green field on a windy afternoon";
    write(&root, "one.txt", text);
    write(
        &root,
        "three.txt",
        "a different document about boats on the lake",
    );

    let index = folder.join("index");
    let store = IndexStore::open(&index, digup_core::MAIN_FILE).unwrap();
    let texts = Arc::new(AtomicUsize::new(0));
    let make = {
        let texts = texts.clone();
        move || -> digup_runtime::Result<Box<dyn Embedder>> {
            Ok(Box::new(CountingEmbedder::new(texts.clone())))
        }
    };
    let mut indexer = Indexer::new(store, IndexOptions::default(), Box::new(make)).unwrap();
    indexer
        .sync(std::slice::from_ref(&root), &mut |_| {})
        .expect("sync");
    // Owned summaries: `Event` is borrowed by the callback (and not Clone) — the pin
    // reads (path, state, note), which is all the laws below ask of it.
    let mut events: Vec<(String, String, Option<String>)> = Vec::new();
    indexer
        .run(None, None, &|| false, &mut |event| {
            events.push((event.path.clone(), event.state.clone(), event.note.clone()))
        })
        .expect("run");

    // Run 1: the two distinct contents answer and embed — a fresh index has no
    // committed twin, so nothing is intercepted (the queue-internal law is the
    // pipeline's: both files settle with their own events).
    assert_eq!(events.len(), 2, "both files answer: {events:?}");
    for (path, state, _) in &events {
        assert_eq!(state, "done", "{path} settled {state}");
    }
    assert_eq!(
        texts.load(Ordering::SeqCst),
        2,
        "run 1 embeds the two distinct contents"
    );

    // The copy arrives in a LATER run — the cross-run seam, the shape the re-index
    // cost actually lives in.
    write(&root, "two.txt", text); // the byte-identical twin of one.txt
    indexer
        .sync(std::slice::from_ref(&root), &mut |_| {})
        .expect("sync");
    let mut second: Vec<(String, String, Option<String>)> = Vec::new();
    indexer
        .run(None, None, &|| false, &mut |event| {
            second.push((event.path.clone(), event.state.clone(), event.note.clone()))
        })
        .expect("the second run");

    assert_eq!(second.len(), 1, "only the copy answers: {second:?}");
    let (path, state, note) = &second[0];
    assert!(
        path.ends_with("two.txt"),
        "the copy answers, not the source: {path}"
    );
    assert_eq!(state, "done", "the copy settles done: {state}");
    // One event says the twin's note: it copied, it did not embed.
    assert!(
        note.as_deref()
            .is_some_and(|note| note.starts_with("content twin of #")),
        "the twin's event names its source: {note:?}"
    );
    assert_eq!(
        texts.load(Ordering::SeqCst),
        2,
        "the twin copy never reached the embedder"
    );

    // The store's law: the twin's segments are the source's, byte for byte (the engine's
    // determinism — same bytes, same vectors — made visible in the copy).
    let conn = rusqlite::Connection::open(&indexer.store.file).unwrap();
    let file_of = |name: &str| -> i64 {
        conn.query_row(
            "SELECT f.id FROM files f JOIN anchors a ON a.id = f.anchor \
             WHERE a.abs || '/' || f.path = ?",
            [format!("{}/{}", root.to_string_lossy(), name)],
            |r| r.get(0),
        )
        .unwrap()
    };
    let one = file_of("one.txt");
    let two = file_of("two.txt");
    let three = file_of("three.txt");
    let segs_of = |file: i64| -> Vec<(String, Option<Vec<u8>>)> {
        conn.prepare("SELECT kind, vec FROM segments WHERE file = ? AND kind != 'name' ORDER BY id")
            .unwrap()
            .query_map([file], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<Vec<u8>>>(1)?))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let segs_one = segs_of(one);
    let segs_two = segs_of(two);
    assert!(
        !segs_one.is_empty(),
        "the first occurrence embedded its chunk"
    );
    assert_eq!(
        segs_one, segs_two,
        "the twin's segments copy the source's, byte for byte"
    );
    let segs_three = segs_of(three);
    assert_ne!(
        segs_one.first().map(|(_, v)| v.clone()),
        segs_three.first().map(|(_, v)| v.clone()),
        "a different content embeds its own vector"
    );

    // The keyword law: the twin is findable through its remapped row — the opt-out
    // answers both files (the grouped default collapses them, the twin's law pins it).
    let mut searcher = Searcher::new(&indexer.store, false).expect("the searcher");
    let hits = searcher
        .search(
            "kite",
            None,
            &SearchOptions {
                show_duplicates: true,
                limit: 20,
                ..SearchOptions::default()
            },
        )
        .expect("search");
    let names: Vec<String> = hits
        .iter()
        .map(|h| {
            Path::new(&h.path)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert!(
        names.contains(&"one.txt".to_string()) && names.contains(&"two.txt".to_string()),
        "the twin is keyword-findable: {names:?}"
    );
    assert!(
        indexer.store.counters_are_consistent().unwrap(),
        "the copied segments keep the counters honest"
    );

    // The resume law: a third run has nothing pending — nothing embeds, nothing copies.
    let mut third = 0usize;
    indexer
        .run(None, None, &|| false, &mut |_event| third += 1)
        .expect("the third run");
    assert_eq!(third, 0, "a settled index answers no events");
    assert_eq!(
        texts.load(Ordering::SeqCst),
        2,
        "the third run embeds nothing"
    );
    indexer.finish();
}

/// The measured defect's regression pin (2026-12-07, the v0.9.5 release gate's ⑩
/// failure): a duplicate of a file the pipeline FAILS gets its own honest event and the
/// index settles. The queue-internal deferral this replaced deferred the copy behind the
/// failed first occurrence, found no `done` twin to copy, and left it pending SILENTLY —
/// no event, the run's `done` counter never reaching `total`, and the row re-queued
/// (re-hashed) every run forever. The fake embedder refuses every media file, so two
/// byte-identical images both fail: both must answer, and a second run must answer
/// nothing (a failed row is terminal — the #171/#182 law).
#[test]
fn a_duplicate_of_a_failed_file_fails_with_its_own_event_and_the_index_settles() {
    let folder = temp_folder("failed-twin");
    let root = folder.join("media");
    std::fs::create_dir_all(&root).unwrap();
    let bytes = vec![7u8; 64];
    std::fs::write(root.join("one.jpg"), &bytes).unwrap();
    std::fs::write(root.join("two.jpg"), &bytes).unwrap(); // the byte-identical twin

    let index = folder.join("index");
    let store = IndexStore::open(&index, digup_core::MAIN_FILE).unwrap();
    let texts = Arc::new(AtomicUsize::new(0));
    let make = {
        let texts = texts.clone();
        move || -> digup_runtime::Result<Box<dyn Embedder>> {
            Ok(Box::new(CountingEmbedder::new(texts.clone())))
        }
    };
    let mut indexer = Indexer::new(store, IndexOptions::default(), Box::new(make)).unwrap();
    indexer
        .sync(std::slice::from_ref(&root), &mut |_| {})
        .expect("sync");
    let mut events: Vec<(String, String)> = Vec::new();
    indexer
        .run(None, None, &|| false, &mut |event| {
            events.push((event.path.clone(), event.state.clone()))
        })
        .expect("run");

    assert_eq!(
        events.len(),
        2,
        "both duplicates answer with their own event: {events:?}"
    );
    for (path, state) in &events {
        assert_eq!(
            state, "failed",
            "the fake embedder refuses both, each with its own event: {path} {state}"
        );
    }
    assert_eq!(
        texts.load(Ordering::SeqCst),
        0,
        "the media never reaches a text embedder"
    );

    // The settle law: a failed row is terminal (#171/#182) — the second run answers
    // nothing. Under the deferral the copy stayed pending here, re-queued every run.
    let mut second = 0usize;
    indexer
        .run(None, None, &|| false, &mut |_event| second += 1)
        .expect("the second run");
    assert_eq!(
        second, 0,
        "nothing stays pending: the second run answered {second} events"
    );
    indexer.finish();
}
