//! F-A (A4): the screenshot-OCR boosts on the fused score — keyed on `kind = 'ocr'` rows,
//! applied after qualification, and nothing else.
//!
//! These pins run with NO query vector, which is the point: with no vector there is no meaning
//! term, so every score below is the words term and the boosts, read off the fusion's own
//! arithmetic (`searcher.rs`'s fusion loop). The keyword channel is also the only channel OCR
//! text has at all — an `ocr` segment is stored with `vec = NULL` (schema v3,
//! `index_store.rs:704`) and the vector matrix loads `WHERE s.vec IS NOT NULL`
//! (`searcher.rs:455`) — so a store with no vectors is exactly the world an `ocr` row lives in.

use std::collections::HashMap;

use digup_core::index_store::IndexStore;
use digup_core::scoring::{OCR_EXACT_BONUS, OCR_NUDGE, WORD_WEIGHT};
use digup_core::searcher::{SearchOptions, Searcher};
use digup_core::{Candidate, FileKind, Modality, SegmentKind};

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

fn segment(
    store: &IndexStore,
    file: i64,
    kind: SegmentKind,
    loc: Option<f64>,
    text: &str,
) -> digup_core::db::Result<()> {
    store.add_segment(
        file,
        kind,
        Modality::Text,
        loc,
        None,
        Some(text),
        Some(text),
        None,
    )
}

/// The four files, the query "invoice payment declined":
///
/// * the document chunk holding all three words in prose,
/// * the screenshot whose OCR read all three,
/// * the screenshot whose OCR read two of the three,
/// * the screenshot whose NAME holds two of the three and which has no `ocr` segment at all,
/// * the screenshot whose OCR read one of the three (under the half-the-words bar).
fn store() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let store = IndexStore::open(tmp.path(), digup_core::MAIN_FILE).unwrap();
    store.set_scope(Some(vec!["/s".to_string()])).unwrap();
    let doc = store
        .insert(&cand("/s/invoice-notes.txt", FileKind::Doc))
        .unwrap();
    segment(
        &store,
        doc,
        SegmentKind::Chunk,
        Some(1.0),
        "Invoice for the payment that was declined.",
    )
    .unwrap();
    let exact = store
        .insert(&cand("/s/Screenshots/notes.png", FileKind::Screenshot))
        .unwrap();
    segment(
        &store,
        exact,
        SegmentKind::Ocr,
        None,
        "INVOICE PAYMENT DECLINED BUDGET",
    )
    .unwrap();
    let partial = store
        .insert(&cand("/s/Screenshots/budget.png", FileKind::Screenshot))
        .unwrap();
    segment(&store, partial, SegmentKind::Ocr, None, "INVOICE PAYMENT").unwrap();
    let named = store
        .insert(&cand("/s/Invoice payment.png", FileKind::Screenshot))
        .unwrap();
    let one = store
        .insert(&cand("/s/Screenshots/desk.png", FileKind::Screenshot))
        .unwrap();
    segment(&store, one, SegmentKind::Ocr, None, "declined 12:00").unwrap();
    for file in [doc, exact, partial, named, one] {
        store.finish(file, "done", None, HashMap::new()).unwrap();
    }
    tmp
}

#[test]
fn an_exact_ocr_reading_outranks_the_document_that_matched_the_same_words() {
    let tmp = store();
    let store = IndexStore::open(tmp.path(), digup_core::MAIN_FILE).unwrap();
    let mut searcher = Searcher::new(&store, false).unwrap();
    let hits = searcher
        .search("invoice payment declined", None, &SearchOptions::default())
        .unwrap();
    let paths: Vec<&str> = hits.iter().map(|hit| hit.path.as_str()).collect();
    assert_eq!(
        paths,
        vec![
            "/s/Screenshots/notes.png",
            "/s/invoice-notes.txt",
            "/s/Screenshots/budget.png",
            "/s/Invoice payment.png",
        ],
        "the screenshot whose OCR read every word goes first; the document that matched the \
         same words in prose keeps its place under it; the two-thirds matches follow; the \
         one-word screenshot is not a candidate at all — the boosts reorder, they never admit \
         or drop a file"
    );
    let by_path: HashMap<&str, f64> = hits
        .iter()
        .map(|hit| (hit.path.as_str(), hit.score))
        .collect();
    // The fusion's arithmetic, read off the constants: no meaning term (no vector), so the
    // words term is `WORD_WEIGHT × coverage^1.5`, plus the OCR terms.
    let all_words = WORD_WEIGHT;
    let two_of_three = WORD_WEIGHT * (2.0 / 3.0f64).powf(1.5);
    assert!(
        (by_path["/s/Screenshots/notes.png"] - (all_words + OCR_NUDGE + OCR_EXACT_BONUS)).abs()
            < 1e-9,
        "all words, exact, from the `ocr` row: {} vs {}",
        by_path["/s/Screenshots/notes.png"],
        all_words + OCR_NUDGE + OCR_EXACT_BONUS
    );
    assert!(
        (by_path["/s/invoice-notes.txt"] - all_words).abs() < 1e-9,
        "the document's score is the words term ALONE — the exact-word bonus is keyed on \
         `kind = 'ocr'` rows, so an exact word hit in a document chunk pays nothing (the \
         user's 2026-11-29 containment decision: `strong` is `strong_count` over these \
         scores cut at 0.5× the top, and a bonus every query paid would move it everywhere)"
    );
    assert!(
        (by_path["/s/Screenshots/budget.png"] - (two_of_three + OCR_NUDGE)).abs() < 1e-9,
        "two of three words: the nudge, no bonus — the bonus is every word, whole",
    );
    assert!(
        (by_path["/s/Invoice payment.png"] - two_of_three).abs() < 1e-9,
        "the screenshot that matched on its NAME and has no `ocr` segment gets NEITHER boost: \
         the policy is about words that came out of text recognition, not about being a \
         screenshot (names already carry bm25's 3.0 column weight)"
    );
    assert!(
        hits.iter().all(|hit| hit.z.is_none()),
        "no vector, so no `z`: the relayed standing-out number is not a number the boosts \
         can touch, and `ocr` rows are keyword-only by schema (vec = NULL, and the matrix \
         loads `vec IS NOT NULL`)"
    );
}

#[test]
fn a_prefix_only_ocr_match_earns_the_nudge_and_never_the_bonus() {
    let tmp = tempfile::tempdir().unwrap();
    let store = IndexStore::open(tmp.path(), digup_core::MAIN_FILE).unwrap();
    store.set_scope(Some(vec!["/s".to_string()])).unwrap();
    // The typed words are longer in the OCR text: "invoice" is inside "invoices", "payment"
    // inside "payments", "declined" inside "declining". The keyword channel finds them (its
    // stem rule appends `*` to a word no file holds as typed), the whole-word rule does not.
    let shot = store
        .insert(&cand("/s/Screenshots/bills.png", FileKind::Screenshot))
        .unwrap();
    segment(
        &store,
        shot,
        SegmentKind::Ocr,
        None,
        "invoices payments declining budget",
    )
    .unwrap();
    store.finish(shot, "done", None, HashMap::new()).unwrap();
    let mut searcher = Searcher::new(&store, false).unwrap();
    let hits = searcher
        .search("invoice payment declined", None, &SearchOptions::default())
        .unwrap();
    assert_eq!(hits.len(), 1, "the prefix matches qualify on coverage");
    assert!(
        (hits[0].score - (WORD_WEIGHT + OCR_NUDGE)).abs() < 1e-9,
        "every word matched as the start of a longer one: the nudge, not the bonus ({} vs {})",
        hits[0].score,
        WORD_WEIGHT + OCR_NUDGE
    );
}

#[test]
fn a_name_only_query_never_sees_the_ocr_boosts() {
    let tmp = store();
    let store = IndexStore::open(tmp.path(), digup_core::MAIN_FILE).unwrap();
    let mut searcher = Searcher::new(&store, false).unwrap();
    // `name:` scans `s.kind = 'name'` rows only (`searcher.rs`'s FTS filter): the OCR channel
    // is not in the window, so the boosts are inert there by construction.
    let hits = searcher
        .search("name: notes", None, &SearchOptions::default())
        .unwrap();
    // Two name rows answer: the screenshot's (`notes.png`), and the document's
    // (`invoice-notes.txt`, which the prefix rule reaches, and which the kind hint lifts by
    // the +1.0 "note → document" boost). Neither carries an OCR term.
    assert_eq!(hits.len(), 2, "the name rows answer, in the engine's order");
    assert!(
        (hits[0].score - (WORD_WEIGHT + 1.0)).abs() < 1e-9,
        "the document: words term + the kind hint, no OCR term ({})",
        hits[0].score
    );
    assert!(
        (hits[1].score - WORD_WEIGHT).abs() < 1e-9,
        "the screenshot's name row: the words term alone — its `ocr` segment is not in the          window at all, so `name:` cannot be lifted by text recognition ({})",
        hits[1].score
    );
}
/// The CLI's search text carries the folder (`digup search <folder> <words>`), and a name row's
/// FTS tokens are that path's words (the s343 law). The exactness rule reads the folder words out
/// of the requirement — a picture is not on trial for the folder it lives in.
#[test]
fn the_folder_words_of_the_query_are_not_demanded_of_the_picture() {
    let tmp = store();
    let store = IndexStore::open(tmp.path(), digup_core::MAIN_FILE).unwrap();
    let mut searcher = Searcher::new(&store, false).unwrap();
    let hits = searcher
        .search(
            "/s/Screenshots invoice payment declined",
            None,
            &SearchOptions::default(),
        )
        .unwrap();
    let top = &hits[0];
    assert_eq!(top.path, "/s/Screenshots/notes.png");
    // 2.0 the words term (all five patterns covered: the folder's two, the query's three)
    // + 1.0 the kind hint ("screenshots" is a kind word, `KIND_WORDS` — the query names the
    // kind, so the +1.0 soft boost rides too) + 0.4 the OCR nudge + 1.7 the exact bonus.
    let expected = WORD_WEIGHT + 1.0 + OCR_NUDGE + OCR_EXACT_BONUS;
    assert!(
        (top.score - expected).abs() < 1e-9,
        "the query's own three words are all in the OCR text, whole; the folder's words are \
         the file's own name-row words, not demanded of the picture — the bonus rides on what \
         the person typed: {expected} vs {}",
        top.score
    );
}
