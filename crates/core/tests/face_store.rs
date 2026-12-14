//! The face store gate (FACES.md Phase 1 §2): schema, scan recording, online
//! clustering with the collision guard, the person verbs' store semantics
//! (name/merge/delete/confirm), counts, and the ghost-row cascade. Runs on a
//! temp `face.sqlite` — no model, no GPU, pure store arithmetic.

use digup_core::face_store::{FaceRecord, FaceStore, ScanOf};

fn v(x: f32, y: f32) -> Vec<f32> {
    // 8-d unit vectors, enough to exercise the store's blob layout (fp16 round
    // trip is exact for these small integers-and-halves values).
    let n = (x * x + y * y).sqrt();
    let mut v = vec![x / n, y / n];
    v.resize(8, 0.0);
    v
}

fn rec(x: f32, y: f32) -> FaceRecord {
    FaceRecord {
        box_: [0.0, 0.0, 10.0, 10.0],
        kps: [[1.0, 2.0], [3.0, 4.0], [5.0, 6.0], [7.0, 8.0], [9.0, 10.0]],
        score: 0.9,
        vector: v(x, y),
    }
}

/// A face record with a caller-chosen vector (the clustering gate needs
/// anchors on specific axes; `rec` only spells the 2-D case).
fn rec_vec(vector: Vec<f32>) -> FaceRecord {
    FaceRecord {
        box_: [0.0, 0.0, 10.0, 10.0],
        kps: [[1.0, 2.0], [3.0, 4.0], [5.0, 6.0], [7.0, 8.0], [9.0, 10.0]],
        score: 0.9,
        vector,
    }
}

fn tmp_store(tag: &str) -> FaceStore {
    let dir = std::env::temp_dir().join(format!("digup-face-gate-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    FaceStore::open(&dir).expect("face.sqlite opens and migrates")
}

fn scan_of(path: &str) -> ScanOf<'_> {
    ScanOf {
        path,
        size: 10,
        mtime: 100.0,
        width: 1200,
        height: 800,
        det_model: "det",
        emb_model: "emb",
    }
}

#[test]
fn schema_lands_at_version_three_with_the_faces_layout() {
    let s = tmp_store("schema");
    assert_eq!(s.db.user_version().unwrap(), 3);
    // The faces' file is its own — the main index's name never appears here.
    assert!(s.file.to_str().unwrap().ends_with("face.sqlite"));
    let c = s.counts().unwrap();
    assert_eq!((c.faces, c.persons, c.pending), (0, 0, 0));
    // Schema 2's scan table and schema 3's crop map are part of the base layout.
    s.db.query("SELECT count(*) FROM scans", [], |_| Ok(()))
        .expect("the scans table is there (schema 2)");
    s.db.query("SELECT width, height FROM faces", [], |_| Ok(()))
        .expect("the crop map is there (schema 3)");
    // The cover cards (round eleven): the file for a person rides a `covers`
    // folder INSIDE the faces home, named by the person id — beside
    // face.sqlite, never beside the index.
    let cover = s.cover_file(7);
    assert!(cover.starts_with(s.directory.join("covers")));
    // The cover is a real file path (the platform's own separator), named by the person id:
    // the FILE NAME is the pin (the separator rides the platform), so the last component
    // is exactly "7.jpg" — not "x7.jpg", not "covers7.jpg".
    assert_eq!(cover.file_name(), Some(std::ffi::OsStr::new("7.jpg")));
}

#[test]
fn a_recorded_scan_makes_the_file_fresh_and_a_change_makes_it_stale() {
    // The piggyback freshness key is the FILE's fact, not the face rows': a faceless
    // decode is recorded too, and the exact (path, size, mtime) is what answers.
    let s = tmp_store("fresh");
    assert!(!s.is_fresh("/p/a.jpg", 10, 100.0).unwrap());
    s.record_scan(scan_of("/p/a.jpg"), &[], 1.0).unwrap(); // the faceless case
    assert!(s.is_fresh("/p/a.jpg", 10, 100.0).unwrap());
    assert!(!s.is_fresh("/p/a.jpg", 11, 100.0).unwrap()); // the file grew
    assert!(!s.is_fresh("/p/a.jpg", 10, 101.0).unwrap()); // and aged
    let mut rows = 0i64;
    s.db.query("SELECT faces FROM scans WHERE path = '/p/a.jpg'", [], |r| {
        rows = r.int(0);
        Ok(())
    })
    .unwrap();
    assert_eq!(rows, 0, "a faceless scan records the scan, not a face");
    // Pruning the scope takes the scan fact out with the file: back in scope, re-scan.
    s.prune_outside(&|p: &str| p != "/p/a.jpg").unwrap();
    assert!(!s.is_fresh("/p/a.jpg", 10, 100.0).unwrap());
}

#[test]
fn a_schema_one_store_lands_at_three_with_its_faces_kept() {
    // The migration chain a live deployment runs (the main index's own chain shape):
    // schema 1 → the scans backfill → the crop map. The store's faces, persons and
    // the queue are the user's data — the chain adds, it never rewrites them.
    let dir = std::env::temp_dir().join("digup-face-gate-migrate");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the folder");
    {
        let db = digup_core::db::Database::open(&dir.join("face.sqlite")).expect("the file");
        db.execute(
            "CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE persons(id INTEGER PRIMARY KEY, name TEXT, centroid BLOB NOT NULL,
                 count INTEGER NOT NULL DEFAULT 0, cover REAL NOT NULL DEFAULT 100,
                 created_at REAL NOT NULL, named_at REAL);
             CREATE TABLE faces(id INTEGER PRIMARY KEY, path TEXT NOT NULL, size INTEGER NOT NULL,
                 mtime REAL NOT NULL, box TEXT NOT NULL, kps TEXT NOT NULL, score REAL NOT NULL,
                 det_model TEXT NOT NULL, emb_model TEXT NOT NULL, vec BLOB NOT NULL,
                 person INTEGER REFERENCES persons(id) ON DELETE SET NULL, scanned_at REAL NOT NULL);
             CREATE TABLE pending(face INTEGER PRIMARY KEY REFERENCES faces(id) ON DELETE CASCADE,
                 ts REAL NOT NULL);
             INSERT INTO persons(id, centroid, count, cover, created_at) VALUES (1, x'0000', 1, 100, 1.0);
             INSERT INTO faces(path, size, mtime, box, kps, score, det_model, emb_model, vec, person, scanned_at)
                 VALUES ('/p/a.jpg', 10, 100.0, '[0, 0, 10, 10]',
                         '[[1,2],[3,4],[5,6],[7,8],[9,10]]', 0.9, 'd', 'e', x'0000000000000000', 1, 1.0);
             PRAGMA user_version = 1;",
        )
        .expect("a schema-1 store");
    }
    let s = FaceStore::open(&dir).expect("the store migrates");
    assert_eq!(s.db.user_version().unwrap(), 3);
    assert_eq!(
        s.counts().unwrap().faces,
        1,
        "the face row survived the chain"
    );
    // Schema 2's backfill: the recorded file is fresh under the new key, the queue intact.
    assert!(s.is_fresh("/p/a.jpg", 10, 100.0).unwrap());
    // Schema 3's map: the pre-map row reads 0 — the honest fallback (the People tab
    // shows such a photo uncropped, and a re-scan at a changed mtime fills the map).
    let row = &s.faces_of("/p/a.jpg").unwrap()[0];
    assert_eq!((row.width, row.height), (0.0, 0.0));
}

#[test]
fn face_rows_carry_the_source_pixels_the_crop_maps_onto() {
    // box/kps are source pixels; /preview is a scaled render — the thin client
    // crops with the row's own width/height (measured 2026-11-22: without them the
    // People tab cannot place a face inside the preview handle it is given).
    let s = tmp_store("dims");
    s.record_scan(scan_of("/p/a.jpg"), &[rec(1.0, 0.0)], 1.0)
        .unwrap();
    let row = &s.faces_of("/p/a.jpg").unwrap()[0];
    assert_eq!((row.width, row.height), (1200.0, 800.0));
    assert_eq!(
        row.box_,
        [0.0, 0.0, 10.0, 10.0],
        "the box rides in those pixels"
    );
}

#[test]
fn scan_recording_queues_faces_and_replaces_by_file() {
    let s = tmp_store("record");
    let faces = vec![rec(1.0, 0.0), rec(0.0, 1.0)];
    let n = s.record_scan(scan_of("/p/a.jpg"), &faces, 1.0).unwrap();
    assert_eq!(n, 2);
    let c = s.counts().unwrap();
    assert_eq!((c.faces, c.pending), (2, 2));
    // A re-scan of the same file replaces wholesale — never double rows.
    let n = s
        .record_scan(scan_of("/p/a.jpg"), &faces[..1], 2.0)
        .unwrap();
    assert_eq!(n, 1);
    let c = s.counts().unwrap();
    assert_eq!((c.faces, c.pending), (1, 1));
}

#[test]
fn clustering_groups_faces_by_their_vectors() {
    let s = tmp_store("cluster");
    // Two people: (1,0)-ish and (0,1)-ish; one ambiguous face between them.
    let faces = vec![
        rec(1.0, 0.05),
        rec(1.0, -0.05),
        rec(0.05, 1.0),
        rec(0.7, 0.7),
    ];
    s.record_scan(scan_of("/p/a.jpg"), &faces, 1.0).unwrap();
    let done = s.run_clustering(0.5, 0.10, 1, 100).unwrap();
    // The ambiguous face (0.7,0.7) sits ~0.707 from P0 and ~0.742 from P1 — above
    // threshold at both, inside the collision margin: the guard defers it.
    // (min_faces = 1 here: this gate pins the collision guard, not the core law —
    // the core law's own gate is `the_core_law_opens_persons_only_from_min_faces`.)
    let c = s.counts().unwrap();
    assert_eq!(c.faces, 4);
    assert_eq!(c.persons, 2);
    assert_eq!(done, 3, "two opens and one merge leave the queue");
    assert_eq!(c.pending, 1, "the collision-deferred face stays queued");
    assert_eq!(c.assigned, 3);
    let persons = s.list_persons().unwrap();
    assert_eq!(persons.len(), 2);
    let counts: Vec<i64> = persons.iter().map(|p| p.count).collect();
    assert!(counts.contains(&2), "the pair merged: counts {counts:?}");
    // The deferred face answers in the pending queue, and confirm-person decides it.
    let q = s.pending_faces(10).unwrap();
    assert_eq!(q.len(), 1);
    s.confirm_face(q[0].0, persons[0].id, 2.0).unwrap();
    let c = s.counts().unwrap();
    assert_eq!((c.pending, c.assigned), (0, 4));
}

#[test]
fn the_collision_guard_defers_through_the_store_with_three_persons() {
    // Issue #32 at the store level, built the way the engine builds it: three
    // persons opened by anchor faces whose similarity to the x-axis face is
    // 0.72 / 0.68 / 0.51 (merge threshold 0.5, collision margin 0.1). The
    // anchors sit on ORTHOGONAL axes beside the x-axis, so they are mutually
    // far below the threshold (0.49 / 0.37 / 0.35): they open as three
    // persons and never collide with each other. The queued face's true
    // runner-up gap is 0.72 − 0.68 = 0.04 < margin — ambiguous, stays queued.
    // The person-id order (1, 2, 3 = scan order) is exactly the order in
    // which the runner-up bug merged the face into person 1: the last
    // candidate's 0.51 overwrote 0.68 as `second`, inflating the gap to
    // 0.21 ≥ margin.
    let s = tmp_store("runnerup");
    let anchor = |s_: f32, axis: usize| {
        let mut v = vec![0.0f32; 8];
        v[0] = s_;
        v[axis] = (1.0 - s_ * s_).max(0.0).sqrt();
        v
    };
    let anchors = vec![
        rec_vec(anchor(0.72, 1)),
        rec_vec(anchor(0.68, 2)),
        rec_vec(anchor(0.51, 3)),
    ];
    s.record_scan(scan_of("/p/a.jpg"), &anchors, 1.0).unwrap();
    let done = s.run_clustering(0.5, 0.10, 1, 100).unwrap();
    assert_eq!(done, 3, "the three anchors open three persons");
    // The ambiguous face: [1, 0, …] — its similarity to each person is that
    // person's first coordinate, f16-round-tripped exactly as the store holds
    // it (the noise, ~5e-4, is far below the 0.04 gap the guard reads).
    s.record_scan(scan_of("/p/b.jpg"), &[rec(1.0, 0.0)], 2.0)
        .unwrap();
    let done = s.run_clustering(0.5, 0.10, 1, 100).unwrap();
    let c = s.counts().unwrap();
    assert_eq!(done, 0, "the ambiguous face stays queued");
    assert_eq!((c.faces, c.persons, c.pending), (4, 3, 1));
    let persons = s.list_persons().unwrap();
    let counts: Vec<i64> = persons.iter().map(|p| p.count).collect();
    assert!(
        counts.iter().all(|&n| n == 1),
        "the deferred face merged into nobody: {counts:?}"
    );
}

#[test]
fn pending_faces_carry_their_unit_vectors_back() {
    let s = tmp_store("pending");
    s.record_scan(scan_of("/p/a.jpg"), &[rec(3.0, 4.0)], 1.0)
        .unwrap();
    let q = s.pending_faces(10).unwrap();
    assert_eq!(q.len(), 1);
    let n: f32 = q[0].1.iter().map(|x| x * x).sum::<f32>().sqrt();
    assert!((n - 1.0).abs() < 1e-3, "fp16 round trip of the unit vector");
}

#[test]
fn verbs_the_person_surface_needs_work_on_the_store() {
    let s = tmp_store("verbs");
    s.record_scan(
        scan_of("/p/a.jpg"),
        &[rec(1.0, 0.02), rec(1.0, -0.02), rec(0.0, 1.0)],
        1.0,
    )
    .unwrap();
    s.run_clustering(0.5, 0.10, 1, 100).unwrap();
    let persons = s.list_persons().unwrap();
    let (a, b) = (persons[0].id, persons[1].id);

    // name-person
    s.name_person(a, "Angela", 2.0).unwrap();
    let persons = s.list_persons().unwrap();
    assert_eq!(
        persons.iter().find(|p| p.id == a).unwrap().name.as_deref(),
        Some("Angela")
    );
    assert_eq!(s.counts().unwrap().named, 1);

    // person-faces / faces-of answer the join the UI needs
    let pf = s.person_faces(a).unwrap();
    assert_eq!(pf.len(), 2);
    assert_eq!(pf[0].path, "/p/a.jpg");
    let fo = s.faces_of("/p/a.jpg").unwrap();
    assert_eq!(fo.len(), 3);

    // merge-persons: b moves into a, counts sum, b is gone
    s.merge_persons(a, b).unwrap();
    let persons = s.list_persons().unwrap();
    assert_eq!(persons.len(), 1);
    assert_eq!(persons[0].id, a);
    assert_eq!(persons[0].count, 3);
    assert_eq!(s.counts().unwrap().assigned, 3);

    // delete-person: faces return to the queue, the person is gone
    s.delete_person(a).unwrap();
    let c = s.counts().unwrap();
    assert_eq!((c.persons, c.assigned, c.pending), (0, 0, 3));

    // confirm-person: a queued face joins a named person
    let q = s.pending_faces(1).unwrap();
    s.run_clustering(0.5, 0.10, 1, 1).unwrap();
    let persons = s.list_persons().unwrap();
    let p = persons[0].id;
    let rest: Vec<_> = s
        .pending_faces(10)
        .unwrap()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    for face in rest {
        s.confirm_face(face, p, 3.0).unwrap();
    }
    let c = s.counts().unwrap();
    assert_eq!((c.faces, c.assigned, c.pending), (3, 3, 0));
    let _ = q;
}

#[test]
fn unload_unnamed_drops_the_unnamed_group_and_requeues_their_faces() {
    // The user's law (2026-11-27, the "Unload unnamed" button): the named people are
    // the anchors — the unnamed clusters dissolve, their faces requeue (the same
    // evidence law as `delete-person`), the named members are never touched.
    let s = tmp_store("unload");
    assert_eq!(
        s.unload_unnamed().unwrap(),
        (0, 0),
        "an empty store is a no-op"
    );
    s.record_scan(
        scan_of("/p/a.jpg"),
        &[rec(1.0, 0.02), rec(1.0, -0.02), rec(0.9, 0.05)],
        1.0,
    )
    .unwrap();
    s.record_scan(scan_of("/p/b.jpg"), &[rec(0.0, 1.0), rec(0.02, 1.0)], 1.0)
        .unwrap();
    s.run_clustering(0.5, 0.10, 1, 100).unwrap();
    // Name exactly one of the two clusters: the one carrying /p/a.jpg.
    let named_id = s
        .list_persons()
        .unwrap()
        .iter()
        .find(|p| {
            s.person_faces(p.id)
                .unwrap()
                .iter()
                .any(|f| f.path == "/p/a.jpg")
        })
        .expect("a person carries the named faces")
        .id;
    s.name_person(named_id, "Alex", 2.0).unwrap();

    let (persons_dropped, faces_queued) = s.unload_unnamed().unwrap();
    assert_eq!((persons_dropped, faces_queued), (1, 2));
    let c = s.counts().unwrap();
    assert_eq!(
        (c.faces, c.persons, c.named, c.assigned, c.pending),
        (5, 1, 1, 3, 2),
        "the unnamed person is gone, its faces are queued, the named members stand"
    );
    assert_eq!(s.person_faces(named_id).unwrap().len(), 3);

    // Idempotent: nothing unnamed is left, so nothing moves.
    assert_eq!(s.unload_unnamed().unwrap(), (0, 0));

    // The requeued faces are clustering material again: the close ones join the
    // named centroid, the far ones reform their own cluster (the engine's law,
    // the counts relay it).
    s.record_scan(scan_of("/p/c.jpg"), &[rec(1.0, 0.01)], 1.0)
        .unwrap();
    s.run_clustering(0.5, 0.10, 1, 100).unwrap();
    let c = s.counts().unwrap();
    assert_eq!(
        (c.faces, c.assigned, c.pending),
        (6, 6, 0),
        "the queue is clustering material: close joins the name, far reforms its own cluster"
    );
    assert_eq!(s.person_faces(named_id).unwrap().len(), 4);
}

#[test]
fn find_similar_is_a_brute_force_cosine_ranking() {
    let s = tmp_store("similar");
    s.record_scan(
        scan_of("/p/a.jpg"),
        &[rec(1.0, 0.0), rec(0.5, 0.5), rec(0.0, 1.0)],
        1.0,
    )
    .unwrap();
    let hits = s.find_similar(&v(1.0, 0.1), 3).unwrap();
    assert_eq!(hits.len(), 3);
    assert!(hits[0].1 > hits[1].1 && hits[1].1 > hits[2].1);
    assert!(hits[0].0.path == "/p/a.jpg");
}

#[test]
fn ghost_rows_prune_with_the_scope_the_main_index_keeps() {
    let s = tmp_store("prune");
    s.record_scan(scan_of("/p/in.jpg"), &[rec(1.0, 0.0)], 1.0)
        .unwrap();
    s.record_scan(scan_of("/p/out.jpg"), &[rec(0.0, 1.0)], 1.0)
        .unwrap();
    let removed = s.prune_outside(&|p: &str| p == "/p/in.jpg").unwrap();
    assert_eq!(removed, 1);
    let c = s.counts().unwrap();
    assert_eq!((c.faces, c.pending), (1, 1));
    // Person counts follow the live rows after a cascade (recount ran inside).
    s.run_clustering(0.5, 0.10, 1, 100).unwrap();
    assert_eq!(s.counts().unwrap().persons, 1);
    assert_eq!(s.list_persons().unwrap()[0].count, 1);
}

#[test]
fn the_core_law_opens_persons_only_from_min_faces_up() {
    // Immich's `minFaces` law (FACES.md 2026-11-23 — the measured cure for the
    // bench fragmentation: 195,604 faces → 37,513 cards, 46 % singleton junk).
    let s = tmp_store("core-law");
    // A 3-face person and a 2-face provisional pair.
    s.record_scan(
        scan_of("/p/a.jpg"),
        &[
            rec(1.0, 0.05),
            rec(1.0, -0.05),
            rec(1.05, 0.03),
            rec(0.0, 1.0),
        ],
        1.0,
    )
    .unwrap();
    s.record_scan(scan_of("/p/b.jpg"), &[rec(0.05, 1.0)], 2.0)
        .unwrap();
    let done = s.run_clustering(0.5, 0.10, 3, 100).unwrap();
    assert_eq!(done, 3, "only the 3-face person leaves the queue");
    let c = s.counts().unwrap();
    assert_eq!((c.persons, c.assigned, c.pending), (1, 3, 2));
    assert_eq!(s.list_persons().unwrap()[0].count, 3);

    // The dissolve post-pass: raise the law above a person's count — the
    // UNNAMED person loses the card and its faces return to the queue.
    let done = s.run_clustering(0.5, 0.10, 5, 100).unwrap();
    assert_eq!(
        done, 0,
        "the queued pair never reaches 5: nothing to assign"
    );
    let c = s.counts().unwrap();
    assert_eq!(
        (c.persons, c.assigned, c.pending),
        (0, 0, 5),
        "dissolved: all faces requeued"
    );

    // A NAMED person survives any count — the human's act outranks the law.
    s.run_clustering(0.5, 0.10, 3, 100).unwrap();
    let persons = s.list_persons().unwrap();
    assert_eq!(persons.len(), 1);
    s.name_person(persons[0].id, "Angela", 3.0).unwrap();
    s.run_clustering(0.5, 0.10, 5, 100).unwrap();
    let c = s.counts().unwrap();
    assert_eq!(
        (c.persons, c.named, c.pending),
        (1, 1, 2),
        "named: exempt from dissolve"
    );
}

#[test]
fn face_vectors_are_fp16_blobs_like_the_indexs() {
    let s = tmp_store("fp16");
    s.record_scan(scan_of("/p/a.jpg"), &[rec(3.0, 4.0)], 1.0)
        .unwrap();
    let mut blob_len = 0usize;
    s.db.query("SELECT length(vec) FROM faces LIMIT 1", [], |r| {
        blob_len = r.int(0) as usize;
        Ok(())
    })
    .unwrap();
    assert_eq!(blob_len, 8 * 2, "8 dims × float16");
    let face = &s.faces_of("/p/a.jpg").unwrap()[0];
    let v = v(3.0, 4.0);
    let q = s.pending_faces(10).unwrap();
    let stored = &q[0].1;
    for (a, b) in stored.iter().zip(&v) {
        assert!((a - b).abs() < 1e-3);
    }
    let _ = face;
}
