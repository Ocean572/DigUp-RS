//! #117 + #116: the video-side answer laws, pinned model-free.
//!
//! The store rows are written BY HAND here (`add_segment` with crafted fp16-shaped vectors), so
//! these pins need no model files and no downloads (the user's fixture law, 2026-11-28) — the
//! same shape the #178/#189 CLI suite runs with its `FakeEmbedder`
//! (`crates/runtime/tests/cli_scope.rs`). The vectors are chosen so the z statistics are exact
//! and the arithmetic is small enough to check by hand: 24 rows at `V0` and a target file's rows
//! at `V1`, `cos(V0, V1) = 0.3`. Over the target's modality group the mean and deviation land on
//! `z(V1) = 2.45` for the image group (28 rows) and `2.83` for the audio group (27 rows) — both
//! over the engine's 2.0σ gate, while the 24 filler rows sit at `z ≈ -0.4` and answer nothing.
//! The query text names no word any file carries, so the keyword side contributes no candidates
//! and every number below is the semantic path's own.
//!
//! * #117: a video that stands out answers with up to TWO more moments (`MAX_MOMENTS = 3`), each
//!   at least `MOMENT_GAP = 8 s` from every moment already picked (the dedup of nearby adjacent
//!   samples the issue asks for), in timeline order, inside a budget of `limit / 4` extras.
//! * #116: the frame/audio rows stay LIVE while the file re-indexes, and the video/audio commit
//!   transactions swap them out atomically.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use digup_core::db::Sql;
use digup_core::index_store::{IndexStore, MAIN_FILE};
use digup_core::searcher::{SearchHit, SearchOptions, Searcher};
use digup_core::{Candidate, FileKind, Modality, SegmentKind};

const DIM: usize = 768;
/// The filler row: a unit vector on axis 0.
fn v0() -> Vec<f32> {
    let mut v = vec![0.0f32; DIM];
    v[0] = 1.0;
    v
}
/// The target row: 0.3 from `v0` (cos = 0.3), normalized.
fn v1() -> Vec<f32> {
    let mut v = vec![0.0f32; DIM];
    v[0] = 0.3;
    v[1] = (1.0 - 0.09f32).sqrt();
    v
}

struct Fixture {
    pub store: IndexStore,
    pub video: i64,
    pub audio: i64,
    pub photos: Vec<i64>,
}

/// The corpus: 24 photo rows + a 4-frame video in the image group, 24 audio-window rows + a
/// 3-window audio file in the audio group. Every file `done`, every row carrying its vector.
fn fixture(root: &Path) -> Fixture {
    let index = root.join("index");
    let store = IndexStore::open(&index, MAIN_FILE).expect("the store opens");
    let candidate = |name: &str, kind: FileKind| Candidate {
        path: root.join(name).to_string_lossy().into_owned(),
        kind,
        size: 1024,
        mtime: 1_700_000_000.0,
        inode: 1,
        device: 1,
    };

    let insert = |store: &IndexStore, name: &str, kind: FileKind| -> i64 {
        let id = store.insert(&candidate(name, kind)).expect("insert");
        store
            .finish(id, "done", None, HashMap::new())
            .expect("finish");
        id
    };

    let mut photos = Vec::new();
    for n in 0..24 {
        let id = insert(&store, &format!("photo-{n:02}.jpg"), FileKind::Image);
        store
            .add_segment(
                id,
                SegmentKind::Image,
                Modality::Image,
                None,
                None,
                None,
                None,
                Some(&v0()),
            )
            .expect("the photo row");
        photos.push(id);
    }

    let video = insert(&store, "video-clip.mp4", FileKind::Video);
    for (loc, end) in [(1.0, 2.0), (2.0, 20.0), (20.0, 31.0), (31.0, 46.0)] {
        store
            .add_segment(
                video,
                SegmentKind::Frame,
                Modality::Image,
                Some(loc),
                Some(end),
                None,
                None,
                Some(&v1()),
            )
            .expect("the frame row");
    }

    let audio = insert(&store, "voice-clip.m4a", FileKind::Audio);
    for (loc, end) in [(3.0, 30.0), (12.0, 40.0), (25.0, 50.0)] {
        store
            .add_segment(
                audio,
                SegmentKind::Audio,
                Modality::Audio,
                Some(loc),
                Some(end),
                None,
                None,
                Some(&v1()),
            )
            .expect("the audio window");
    }
    for n in 0..24 {
        let id = insert(&store, &format!("voice-{n:02}.m4a"), FileKind::Audio);
        store
            .add_segment(
                id,
                SegmentKind::Audio,
                Modality::Audio,
                Some(0.0),
                Some(30.0),
                None,
                None,
                Some(&v0()),
            )
            .expect("the filler window");
    }

    Fixture {
        store,
        video,
        audio,
        photos,
    }
}

fn search(fixture: &Fixture, limit: usize) -> Vec<SearchHit> {
    let mut searcher = Searcher::new(&fixture.store, true).expect("the searcher");
    searcher
        .search(
            "quiet",
            Some(&v1()),
            &SearchOptions {
                limit,
                ..SearchOptions::default()
            },
        )
        .expect("search")
}

fn locs_of(hits: &[SearchHit], name: &str) -> Vec<f64> {
    hits.iter()
        .filter(|hit| hit.path.ends_with(name))
        .map(|hit| hit.loc.unwrap_or(-1.0))
        .collect()
}

/// #117, measured: the clip that stands out answers its best second plus the two moments 8 s
/// apart from it, in timeline order — and nothing else: the photos sit below the gate and the
/// audio file is not a video, so it keeps the one-best-segment rule.
#[test]
fn a_video_answers_its_distinct_moments() {
    let folder = tempfile::tempdir().expect("temp folder");
    let fixture = fixture(folder.path());
    let hits = search(&fixture, 20);

    let video = locs_of(&hits, "video-clip.mp4");
    assert_eq!(
        video,
        vec![1.0, 20.0, 31.0],
        "the best second plus two moments, in timeline order: {hits:?}"
    );
    assert_eq!(
        locs_of(&hits, "voice-clip.m4a"),
        vec![3.0],
        "the audio file keeps the one-best rule (#117 is the video's)"
    );
    for path in &fixture
        .photos
        .iter()
        .map(|_| "photo-00.jpg")
        .collect::<Vec<&str>>()
    {
        assert!(
            locs_of(&hits, path).is_empty(),
            "the filler photos stay below the gate"
        );
    }

    let frames: Vec<&SearchHit> = hits
        .iter()
        .filter(|hit| hit.path.ends_with("video-clip.mp4"))
        .collect();
    assert_eq!(frames.len(), 3);
    assert_eq!(
        frames
            .iter()
            .filter(|hit| hit.segment == SegmentKind::Frame)
            .count(),
        3,
        "every moment points at a frame segment"
    );
    for hit in &frames {
        assert!(
            hit.z.unwrap_or(0.0) >= 2.0,
            "every moment stands out: {hit:?}"
        );
        assert!(hit.cosine.is_some(), "the moment carries its cosine");
        assert!(
            hit.keyword_rank.is_none(),
            "a moment is a semantic pick, not a keyword row"
        );
    }
    // The dedup of nearby adjacent samples: no two moments of one clip are under 8 s apart.
    for pair in frames.windows(2) {
        let gap = (pair[1].loc.unwrap() - pair[0].loc.unwrap()).abs();
        assert!(
            gap >= 8.0,
            "{gap} s apart is a nearby sample, not a second moment"
        );
    }
    // The distinct moments are distinct rows.
    let ids: HashSet<i64> = frames.iter().map(|hit| hit.segment_id).collect();
    assert_eq!(ids.len(), 3, "three distinct segments");
}

/// #117's bounded cost: the extras ride a budget of `limit / 4`, and the answer list stays
/// within the limit the caller asked for.
#[test]
fn the_moments_stay_inside_the_limit_and_their_budget() {
    let folder = tempfile::tempdir().expect("temp folder");
    let fixture = fixture(folder.path());

    // limit 4 → a budget of 1 extra: the video answers twice, and the list is 4 at most.
    let hits = search(&fixture, 4);
    assert!(hits.len() <= 4, "the limit is the cap: {} hits", hits.len());
    assert_eq!(
        locs_of(&hits, "video-clip.mp4"),
        vec![1.0, 20.0],
        "one extra moment fits the budget of limit/4"
    );

    // limit 2 → budget 0: the expansion does not run at all.
    let hits = search(&fixture, 2);
    assert_eq!(
        locs_of(&hits, "video-clip.mp4"),
        vec![1.0],
        "no budget, no extras"
    );
    assert!(hits.len() <= 2, "the limit is the cap: {} hits", hits.len());
}

/// #116, the store law: a re-queue keeps a VIDEO/AUDIO file's extracted rows live, and the
/// text/code/photo kinds keep the old drop-at-requeue rule (their rows stream incrementally).
#[test]
fn a_requeued_video_keeps_its_moments_live() {
    let folder = tempfile::tempdir().expect("temp folder");
    let fixture = fixture(folder.path());
    let count = |store: &IndexStore, id: i64, kind: &str| -> i64 {
        let mut n = 0;
        store
            .db
            .query(
                "SELECT count(*) FROM segments WHERE file = ? AND kind = ?",
                [Sql::Int(id), Sql::Text(kind.to_string())],
                |row| {
                    n = row.int(0);
                    Ok(())
                },
            )
            .expect("count");
        n
    };

    let photo = fixture.photos[0];
    assert_eq!(count(&fixture.store, photo, "image"), 1);

    // The video re-queues: 4 frame rows, state pending, and the rows are STILL THERE.
    let changed = Candidate {
        path: folder
            .path()
            .join("video-clip.mp4")
            .to_string_lossy()
            .into_owned(),
        kind: FileKind::Video,
        size: 2048,
        mtime: 1_700_000_100.0,
        inode: 2,
        device: 1,
    };
    fixture
        .store
        .requeue_as(fixture.video, &changed)
        .expect("requeue");
    assert_eq!(
        count(&fixture.store, fixture.video, "frame"),
        4,
        "the old moments stay searchable while the clip re-indexes"
    );
    assert_eq!(
        count(&fixture.store, fixture.audio, "audio"),
        3,
        "an audio re-queue keeps its windows the same way"
    );

    // A photo re-queues by the old rule: its rows go with the re-queue.
    fixture
        .store
        .requeue_as(
            photo,
            &Candidate {
                path: folder
                    .path()
                    .join("photo-00.jpg")
                    .to_string_lossy()
                    .into_owned(),
                kind: FileKind::Image,
                size: 2048,
                mtime: 1_700_000_100.0,
                inode: 3,
                device: 1,
            },
        )
        .expect("requeue the photo");
    assert_eq!(
        count(&fixture.store, photo, "image"),
        0,
        "the incremental kinds keep the drop-at-requeue rule"
    );

    // And the live rows answer: the searcher loads every vector row, state unfiltered.
    let hits = search(&fixture, 20);
    assert_eq!(
        locs_of(&hits, "video-clip.mp4"),
        vec![1.0, 20.0, 31.0],
        "a re-queued clip keeps answering its moments mid-job"
    );
}

/// #116: the whole-index reset (the model/settings changed) queues everything again and keeps
/// the frame/audio rows — the moments stay searchable until each file's new embeddings land.
#[test]
fn a_reset_keeps_the_media_rows_and_queues_everything() {
    let folder = tempfile::tempdir().expect("temp folder");
    let fixture = fixture(folder.path());
    fixture.store.reset_all().expect("reset");

    let count_rows = |kind: &str| -> i64 {
        let mut n = 0;
        fixture
            .store
            .db
            .query(
                "SELECT count(*) FROM segments WHERE kind = ?",
                [Sql::Text(kind.to_string())],
                |row| {
                    n = row.int(0);
                    Ok(())
                },
            )
            .expect("count the rows");
        n
    };
    let frames = count_rows("frame");
    let audio_rows = count_rows("audio");
    let images = count_rows("image");
    let names = count_rows("name");
    assert_eq!(frames, 4, "the frame rows survive the reset");
    assert_eq!(audio_rows, 27, "the audio windows survive the reset");
    assert_eq!(images, 0, "the photo rows go: they stream incrementally");
    assert_eq!(
        names, 50,
        "the name rows survive — every file keeps its name row"
    );
    let counts = fixture.store.counts().expect("counts");
    assert_eq!(
        counts.vectors,
        frames + audio_rows,
        "only the media vectors are left, and the counters say so"
    );
    assert!(
        fixture.store.counters_are_consistent().expect("counters"),
        "the v6 counters keep count of the rows the reset left"
    );
    assert_eq!(
        counts
            .by_kind_and_state
            .get("video")
            .map(|by_state| by_state.get("pending").copied().unwrap_or(0)),
        Some(1),
        "the clip is queued again (the reset queues everything)"
    );

    // The keyword side answers the queued clip: the reset queues the file, its rows are live,
    // and the name row is searchable. (The moments' z needs a populated modality group: with
    // the photo rows gone by design, the 4 frame rows are the group, all with the same cosine
    // — the engine's honest 0σ, not a hole. The moments law is pinned with a populated pool in
    // `a_video_answers_its_distinct_moments` and `a_requeued_video_keeps_its_moments_live`.)
    let mut searcher = Searcher::new(&fixture.store, true).expect("the searcher");
    let hits = searcher
        .search(
            "clip",
            None,
            &SearchOptions {
                limit: 20,
                ..SearchOptions::default()
            },
        )
        .expect("search");
    assert!(
        hits.iter().any(|hit| hit.path.ends_with("video-clip.mp4")),
        "a reset clip stays searchable: {hits:?}"
    );
    assert!(
        hits.iter()
            .all(|hit| !hit.path.ends_with("photo-00.jpg") || hit.segment == SegmentKind::Name),
        "the photo's vector rows are gone; only its name row is left"
    );
}

/// #116's atomic swap: the commit transaction deletes the old rows and inserts the new ones
/// inside ONE transaction — the file never sits between the two, and old never mixes with new.
#[test]
fn the_commit_swap_replaces_the_rows_in_one_transaction() {
    let folder = tempfile::tempdir().expect("temp folder");
    let fixture = fixture(folder.path());
    let store = &fixture.store;

    store
        .db
        .transaction(|| {
            store.delete_segments(fixture.video, true)?;
            for (loc, end) in [(5.0, 15.0), (35.0, 46.0)] {
                store.add_segment(
                    fixture.video,
                    SegmentKind::Frame,
                    Modality::Image,
                    Some(loc),
                    Some(end),
                    None,
                    None,
                    Some(&v1()),
                )?;
            }
            Ok(())
        })
        .expect("the swap");

    let mut left: Vec<f64> = Vec::new();
    store
        .db
        .query(
            "SELECT loc FROM segments WHERE file = ? AND kind = 'frame' ORDER BY loc",
            [Sql::Int(fixture.video)],
            |row| {
                left.push(row.double(0));
                Ok(())
            },
        )
        .expect("the rows");
    assert_eq!(
        left,
        vec![5.0, 35.0],
        "the new moments, and only the new ones"
    );

    // The name row survived the swap (`keeping_name`).
    let mut names = 0;
    store
        .db
        .query(
            "SELECT count(*) FROM segments WHERE file = ? AND kind = 'name'",
            [Sql::Int(fixture.video)],
            |row| {
                names = row.int(0);
                Ok(())
            },
        )
        .expect("the name row");
    assert_eq!(names, 1, "the swap keeps the name row");

    let hits = search(&fixture, 20);
    assert_eq!(
        locs_of(&hits, "video-clip.mp4"),
        vec![5.0, 35.0],
        "search answers the swapped moments"
    );
}

/// #116's other half (measured in the contract suite, 2026-11-28): the rows stay live DURING
/// the job, and a run that ends DECLINED (skipped/failed) ends with the file's media rows —
/// `delete_segments` and the terminal state land in ONE transaction (the indexer's commit
/// law). A file the engine refuses must not keep answering as searchable frames whose file
/// info (duration!) is gone — the shape the hiking pin caught as a KeyError on the suite.
#[test]
fn a_video_that_declines_at_reindex_loses_its_old_moments() {
    let folder = tempfile::tempdir().expect("temp folder");
    let fixture = fixture(folder.path());
    let store = &fixture.store;

    // Re-queue the clip: rows live, state pending (the #116 promise).
    store
        .requeue_as(
            fixture.video,
            &Candidate {
                path: folder
                    .path()
                    .join("video-clip.mp4")
                    .to_string_lossy()
                    .into_owned(),
                kind: FileKind::Video,
                size: 2048,
                mtime: 1_700_000_100.0,
                inode: 2,
                device: 1,
            },
        )
        .expect("requeue");
    let mut before = 0;
    store
        .db
        .query(
            "SELECT count(*) FROM segments WHERE file = ? AND kind = 'frame'",
            [Sql::Int(fixture.video)],
            |row| {
                before = row.int(0);
                Ok(())
            },
        )
        .expect("count");
    assert_eq!(before, 4, "the kept-live rows answer mid-job");

    // The new run declines: the terminal commit (finish `skipped`) swaps the rows OUT in the
    // same transaction — exactly the indexer's decline path.
    store
        .db
        .transaction(|| {
            store.delete_segments(fixture.video, true)?;
            store.finish(
                fixture.video,
                "skipped",
                Some("no frames or sound"),
                HashMap::new(),
            )
        })
        .expect("the decline commit");

    let mut frames = -1;
    store
        .db
        .query(
            "SELECT count(*) FROM segments WHERE file = ? AND kind = 'frame'",
            [Sql::Int(fixture.video)],
            |row| {
                frames = row.int(0);
                Ok(())
            },
        )
        .expect("count");
    assert_eq!(
        frames, 0,
        "a declined clip's old moments leave with the terminal state"
    );

    let mut names = -1;
    store
        .db
        .query(
            "SELECT count(*) FROM segments WHERE file = ? AND kind = 'name'",
            [Sql::Int(fixture.video)],
            |row| {
                names = row.int(0);
                Ok(())
            },
        )
        .expect("count");
    assert_eq!(names, 1, "the name row rides the decline (keeping_name)");

    // And the ghost shape the suite caught is gone: no frame row answers for the declined file.
    let hits = search(&fixture, 20);
    assert!(
        locs_of(&hits, "video-clip.mp4").is_empty(),
        "the declined clip answers no moments: {hits:?}"
    );
    // The engine's scope law rides the decline: a `skipped` file is not searchable (the
    // status op counts searchable = done + partial), so its name row answers nothing either.
    assert!(
        !hits.iter().any(|hit| hit.path.ends_with("video-clip.mp4")),
        "a declined clip is out of the search scope whole: {hits:?}"
    );
}
