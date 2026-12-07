//! Query words and FTS5 patterns (the `Searcher.swift` statics, ⑩a): what keyword search
//! looks for, how a query becomes FTS5 patterns, the kinds a query asks for, and when a
//! query is a code/ID lookup. The word lists ride verbatim from Searcher.swift:383/437 —
//! English, Bengali and Arabic, in the spelling `terms` sees (normalized, lowercase).
//!
//! The Swift statics split words with `CharacterSet.alphanumerics` (the Letters, Numbers,
//! combining Marks and connector punctuation — the Mc of a Bengali matra and the underscore
//! of a code name survive the split, the ZWJ between letters does not).

use std::collections::{BTreeSet, HashSet};
use std::sync::OnceLock;

use unicode_segmentation::UnicodeSegmentation;

use crate::model::FileKind;
use crate::search_text::{
    inflects, is_alphanumeric_scalar, is_letter_character, is_number_character, normalized,
    simple_lowercase,
};

fn stopwords() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| STOPWORDS.iter().copied().collect())
}

pub const STOPWORDS: [&str; 91] = [
    "a",
    "an",
    "the",
    "of",
    "in",
    "on",
    "at",
    "to",
    "for",
    "with",
    "and",
    "or",
    "my",
    "me",
    "that",
    "this",
    "these",
    "those",
    "from",
    "about",
    "where",
    "what",
    "which",
    "who",
    "when",
    "is",
    "was",
    "are",
    "were",
    "be",
    "it",
    "its",
    "some",
    "any",
    "find",
    "show",
    "file",
    "files",
    "photo",
    "photos",
    "picture",
    "image",
    "images",
    "screenshot",
    "screenshots",
    "video",
    "videos",
    "pdf",
    "document",
    "documents",
    "recording",
    "এবং",
    "ও",
    "এই",
    "সেই",
    "একটি",
    "আমার",
    "থেকে",
    "জন্য",
    "সাথে",
    "মধ্যে",
    "কোথায়",
    "কোন",
    "কী",
    "কি",
    "যে",
    "ছবি",
    "স্ক্রিনশট",
    "ভিডিও",
    "ফাইল",
    "পিডিএফ",
    "في",
    "من",
    "على",
    "الى",
    "عن",
    "مع",
    "هذا",
    "هذه",
    "ذلك",
    "التي",
    "الذي",
    "اين",
    "ما",
    "صورة",
    "صور",
    "لقطة",
    "شاشة",
    "فيديو",
    "ملف",
    "مستند",
];

pub const KIND_WORDS: [(&str, FileKind); 43] = [
    ("screenshot", FileKind::Screenshot),
    ("screenshots", FileKind::Screenshot),
    ("photo", FileKind::Image),
    ("photos", FileKind::Image),
    ("picture", FileKind::Image),
    ("pictures", FileKind::Image),
    ("image", FileKind::Image),
    ("images", FileKind::Image),
    ("pdf", FileKind::Pdf),
    ("pdfs", FileKind::Pdf),
    ("paper", FileKind::Pdf),
    ("papers", FileKind::Pdf),
    ("document", FileKind::Doc),
    ("documents", FileKind::Doc),
    ("note", FileKind::Doc),
    ("notes", FileKind::Doc),
    ("video", FileKind::Video),
    ("videos", FileKind::Video),
    ("clip", FileKind::Video),
    ("movie", FileKind::Video),
    ("audio", FileKind::Audio),
    ("song", FileKind::Audio),
    ("podcast", FileKind::Audio),
    ("voice", FileKind::Audio),
    ("sound", FileKind::Audio),
    ("স্ক্রিনশট", FileKind::Screenshot),
    ("ছবি", FileKind::Image),
    ("পিডিএফ", FileKind::Pdf),
    ("নোট", FileKind::Doc),
    ("ভিডিও", FileKind::Video),
    ("অডিও", FileKind::Audio),
    ("গান", FileKind::Audio),
    ("রেকর্ডিং", FileKind::Audio),
    ("لقطة", FileKind::Screenshot),
    ("صورة", FileKind::Image),
    ("صور", FileKind::Image),
    ("مستند", FileKind::Doc),
    ("ملاحظات", FileKind::Doc),
    ("فيديو", FileKind::Video),
    ("مقطع", FileKind::Video),
    ("صوت", FileKind::Audio),
    ("تسجيل", FileKind::Audio),
    ("اغنية", FileKind::Audio),
];

/// The content words of a query, normalized as keyword search keeps its text
/// (Searcher.swift:398): split on non-alphanumerics, words of two scalars or more count,
/// kind words and stopwords drop out — they describe what to look for, not what's in it.
/// `names: true` (a "name:" search) keeps the stopwords: that list is a prose concept and
/// a name search's words are name fragments ("Invoices" starts with "in"). First
/// occurrence order, deduplicated, as the engine's `seen.insert(…).inserted` filter.
pub fn terms(text: &str, names: bool) -> Vec<String> {
    let folded = simple_lowercase(&normalized(text));
    let stops = stopwords();
    let mut seen: HashSet<String> = HashSet::new();
    folded
        .split(|c: char| !is_alphanumeric_scalar(c))
        .filter(|word| word.chars().count() >= 2 && (names || !stops.contains(*word)))
        .filter(|word| seen.insert((*word).to_string()))
        .map(String::from)
        .collect()
}

/// FTS5 patterns for the query's words (Searcher.swift:410): quoted, and as prefixes for
/// the last word while it's being typed and for words of languages that attach endings.
pub fn patterns(terms: &[String], prefix_last: bool) -> Vec<String> {
    terms
        .iter()
        .enumerate()
        .map(|(index, term)| {
            let prefix = (prefix_last && index == terms.len() - 1) || inflects(term);
            format!("\"{term}\"{}", if prefix { "*" } else { "" })
        })
        .collect()
}

/// The query's words as an FTS5 OR-query (Searcher.swift:425); nil when the query has no
/// words left after the stopword drop.
pub fn fts_query(text: &str, prefix_last: bool) -> Option<String> {
    let words = terms(text, false);
    if words.is_empty() {
        return None;
    }
    Some(patterns(&words, prefix_last).join(" OR "))
}

/// Kinds the query asks for ("…in a video", "screenshot of…", "ভিডিওতে"): a soft boost,
/// not a filter (Searcher.swift:443). Bengali attaches case endings, so a Bengali kind
/// word counts at the start of a longer word too (`inflects` keys of three scalars up).
/// `hasPrefix` is Swift's Character-wise test: "স্ক্রিনশটের" does NOT start with
/// "স্ক্রিনশট" — the words' graphemes split differently at the joined vowel ("্রি" is one
/// Character where the key has "্র" + "ি"), where a byte prefix would match. Measured in
/// ⑩a's cross-check (scenario `k124`).
pub fn kind_hints(text: &str) -> BTreeSet<FileKind> {
    let folded = simple_lowercase(&normalized(text));
    folded
        .split(|c: char| !is_alphanumeric_scalar(c))
        .filter_map(|word| {
            KIND_WORDS
                .iter()
                .find(|(key, _)| *key == word)
                .or_else(|| {
                    KIND_WORDS.iter().find(|(key, _)| {
                        inflects(key) && key.chars().count() >= 3 && grapheme_starts_with(word, key)
                    })
                })
                .map(|&(_, kind)| kind)
        })
        .collect()
}

fn grapheme_starts_with(word: &str, key: &str) -> bool {
    let mut word_g = word.graphemes(true);
    key.graphemes(true).all(|g| word_g.next() == Some(g))
}

/// Codes and IDs ("K7Q2LM", "TRX50") and long numbers ("4815162342") mean nothing to an
/// embedding but everything to keyword search (Searcher.swift:285): a query made of them
/// weighs words double and meaning half. Each term must carry a number, and letters or
/// four characters. `Character.isNumber` and `Character.isLetter` (measured in ⑩a's
/// cross-check, scenario `facts-grapheme`) test the **first scalar** of the Character:
/// isNumber is Nd∪Nl∪No, isLetter is the Letters, the Spacing and Enclosing Marks and the
/// Letter Numbers — plain digits, `²` and combining marks are NOT letters, so "123" is
/// not a lookup ("4815162342" is, by the four-character rule). Counts are graphemes.
pub fn is_lookup(terms: &[String]) -> bool {
    !terms.is_empty()
        && terms.iter().all(|term| {
            let firsts: Vec<char> = term
                .graphemes(true)
                .filter_map(|g| g.chars().next())
                .collect();
            let has_number = firsts.iter().any(|&c| is_number_character(c));
            if !has_number {
                return false;
            }
            let has_letter = firsts.iter().any(|&c| is_letter_character(c));
            has_letter || term.graphemes(true).count() >= 4
        })
}

// --------------------------------------------------------------------------------
// The Searcher class (Searcher.swift): the query pipeline over an IndexStore —
// meaning (vectors scored on the query's scale), words (FTS5 with the stemmer, the
// code identifier as one phrase), the fusion score, and the hit assembly with the
// code definition focus. ⑩c; the statics above are its query-side halves.
// --------------------------------------------------------------------------------

use std::cmp::Ordering;
use std::collections::HashMap;
use std::ffi::OsStr;

use serde_json::Value;

use crate::code_lookup;
use crate::db::Sql;
use crate::index_store::{IndexStore, StoreMode, CODE_FILE};
use crate::model::{Modality, NameQuery, SegmentKind};
use crate::options::IndexOptions;
use crate::scoring::{self, VectorMatrix, OCR_EXACT_BONUS, OCR_NUDGE, WORD_WEIGHT, Z_GATE};
use crate::search_text::{matches_folded, snippet, trim_whitespaces_newlines, Folded};
use crate::vectors::DIMENSION;

/// `Searcher.codeWordWeight`: code's words count for less than a prose index's (they
/// are everywhere in code — the measured evals in Searcher.swift:103).
pub const CODE_WORD_WEIGHT: f64 = 1.0;

/// One keyword row as the scan fetches it: the file, the segment it matched, the snippet SQLite
/// built, the segment's text as written when the normalization changed it (`fts.original`, NULL
/// when it didn't), the segment's kind, and — `ocr` rows only — the words as the keyword index
/// holds them (`fts.body`, the exactness evidence F-A's bonus is keyed on).
type KeywordRow = (
    i64,
    i64,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// One search result (Searcher.swift:3): the file, the segment to point at, the
/// engine's own numbers (score, z, cosine) relayed verbatim, and what the app opens on.
#[derive(Debug, Clone)]
pub struct SearchHit {
    pub path: String,
    pub kind: FileKind,
    /// Fused rank score, for ordering only.
    pub score: f64,
    /// How far the best segment stands out for this query (`meaning`), when there is one.
    pub z: Option<f64>,
    pub cosine: Option<f64>,
    /// 1-based rank among the keyword matches.
    pub keyword_rank: Option<usize>,
    pub segment: SegmentKind,
    pub segment_id: i64,
    /// PDF page, or seconds into audio/video.
    pub loc: Option<f64>,
    pub loc_end: Option<f64>,
    pub excerpt: Option<String>,
    pub modified: f64,
    pub size: i64,
    pub info: HashMap<String, String>,
    /// Code: the line to open at within the stretch (`loc`…`loc_end`); nil: its first line.
    pub focus: Option<f64>,
    /// B0 (content dedup): the OTHER paths of this hit's content — every in-scope file
    /// whose bytes hash alike, this hit's own path first, the rest in path order. Empty
    /// when the content is unique (or the store carries no hashes): the answer field
    /// rides only when there is more than one, so every pre-B0 consumer sees the exact
    /// shape it always did.
    pub paths: Vec<String>,
}

/// Metadata and full stored text of a single indexed segment (`SegmentDetail`,
/// Searcher.swift #178: the `show` verb's rows).
#[derive(Debug, Clone, PartialEq)]
pub struct SegmentDetail {
    pub segment_id: i64,
    pub path: String,
    pub kind: FileKind,
    pub segment: SegmentKind,
    pub loc: Option<f64>,
    pub loc_end: Option<f64>,
    pub excerpt: Option<String>,
    pub text: Option<String>,
    pub modified: f64,
    pub size: i64,
    pub info: HashMap<String, String>,
}

/// The knobs of `search` (Searcher.swift:115), the engine's defaults spelled out.
#[derive(Debug, Clone)]
pub struct SearchOptions<'a> {
    pub kinds: Option<&'a std::collections::HashSet<FileKind>>,
    pub limit: usize,
    pub z_gate: f64,
    pub word_weight: Option<f64>,
    pub prefix_last: bool,
    /// `under:` (#178/#189): scope the answer to files inside these folders or file paths
    /// (CLI `--in`/`--here`, the agent skills). Nil: unscoped. Every canonical spelling of
    /// each root joins the comparison — realpath and git-worktree→main-repo mappings are
    /// resolved once by `search_targets`, and on Windows scoping ignores case, as Windows
    /// file systems do. An empty scope answer is no hits, not an unscoped search.
    pub under: Option<&'a [String]>,
    /// `person:` (round twelve, 2026-11-27, the user's pool law): the PEOPLE-scoped search.
    /// This is the face store's set of the person's photo paths, and it POOLS the search:
    /// only the files at these paths are candidates, AND the z-gate is computed over the
    /// pool (modality means, pool mean, deviation all see the pool's rows only) — the
    /// engine's honest numbers for the query WITHIN the person's photos, not the global
    /// field's winners kept by a post-filter (`under:` stays its pinned #178 shape: rows
    /// dropped after ranking, z's verbatim — that is why this is its own field). Paths are
    /// the store's own crawl spellings, joined by exact match against the index rows. An
    /// empty pool answers no hits, like an empty scope.
    pub person_files: Option<&'a std::collections::HashSet<String>>,
    /// `Calendar:` (round thirteen, 2026-12-01, `docs/implementation/METADATA.md` §3): the
    /// capture-date window, seconds and **inclusive on both edges**; an absent edge is unbounded
    /// (a "since" or "until" search). Like `person:` this is a POOL: only the files taken in the
    /// window are candidates, and the z-statistics see the window's rows only — the engine's honest
    /// numbers for the query WITHIN those dates. The window's files are the ones whose
    /// `info.taken_at` is in it, which is every file the engine can date: the EXIF/GPS chain, the
    /// container's `creation_time`, a date written in the file's name, then its modification time,
    /// and every hit says which one answered (`info.taken_from`). An empty window answers no hits.
    pub taken_between: Option<crate::dates::TakenWindow>,
    /// B0 (content dedup): answer one row per path — skip the content grouping that
    /// collapses exact duplicates to their representative. The opt-out the fork's surface
    /// settled on; absent/false groups (the default), true restores the pre-B0 shape.
    pub show_duplicates: bool,
}

impl Default for SearchOptions<'_> {
    fn default() -> Self {
        Self {
            kinds: None,
            limit: 20,
            z_gate: Z_GATE,
            word_weight: None,
            prefix_last: false,
            under: None,
            person_files: None,
            taken_between: None,
            show_duplicates: false,
        }
    }
}

/// The hybrid searcher (Searcher.swift:31): meaning + words over one index. `is_code`
/// is the code index's searcher — `IndexStore.codeFile` decides, as in the engine.
pub struct Searcher<'a> {
    store: &'a IndexStore,
    matrix: Option<VectorMatrix>,
    row_file: Vec<i64>,
    row_segment: Vec<i64>,
    row_modality: Vec<Modality>,
    row_sets_scale: Vec<bool>,
    file_kind: HashMap<i64, FileKind>,
    /// `filePath` (#189): the folder scope and `segments(ofFile:)` match paths against
    /// these, filled by `reloadFiles`.
    file_path: HashMap<i64, String>,
    pub vector_source: Option<String>,
    pub vectors_loaded: bool,
}

impl<'a> Searcher<'a> {
    pub fn new(store: &'a IndexStore, load_vectors: bool) -> Result<Self, crate::db::Error> {
        let mut searcher = Self {
            store,
            matrix: None,
            row_file: Vec::new(),
            row_segment: Vec::new(),
            row_modality: Vec::new(),
            row_sets_scale: Vec::new(),
            file_kind: HashMap::new(),
            file_path: HashMap::new(),
            vector_source: None,
            vectors_loaded: false,
        };
        if load_vectors {
            searcher.reload()?;
        } else {
            searcher.reload_files()?;
        }
        Ok(searcher)
    }

    /// `store.file.lastPathComponent == IndexStore.codeFile`.
    pub fn is_code(&self) -> bool {
        self.store.file.file_name() == Some(OsStr::new(CODE_FILE))
    }

    /// `vectorCount`.
    pub fn vector_count(&self) -> usize {
        self.row_file.len()
    }

    /// `reload` (Searcher.swift:57): re-read files + meta, then every vector with its
    /// segment's scale flags. `VectorStorage(rows:)` answers nil for zero rows — the
    /// "nothing to load" branch with `vectorsLoaded` set.
    pub fn reload(&mut self) -> Result<(), crate::db::Error> {
        // B0: the store may have been converted by an index job in another process since
        // this daemon opened it (v7 → v8, the write-time commit) — pick the new layout up
        // before reading, so the content grouping activates without a restart.
        self.store.refresh_mode()?;
        self.release_vectors();
        self.reload_files()?;
        let mut rows = 0i64;
        self.store.db.query(
            "SELECT COUNT(*) FROM segments WHERE vec IS NOT NULL",
            [],
            |row| {
                rows = row.int(0);
                Ok(())
            },
        )?;
        let rows = rows as usize;
        let Some(mut matrix) = VectorMatrix::new(rows) else {
            self.vectors_loaded = true; // nothing to load
            return Ok(());
        };
        let steps = IndexOptions::default();
        // Streamed, as `Searcher.swift:74` does (`row.copyBlob(3, to: matrix.halves + row * dim, …)`
        // inside the query callback): the rows are written into the matrix and the side arrays
        // as they arrive, so the peak of a vector load is the matrix itself. Staging every
        // row first (`Vec<VectorRow>`: a 1,536-byte blob plus three Strings per row) doubled
        // the transient — ~350 MB alive at once on 100 k vectors, in the searcher daemon that
        // prewarms for 20-30 s at boot and is the long-lived process on a shared box.
        //
        // The fields are taken out for the query because the closure writes them while
        // `self.store` is borrowed to read; `matrix` and the counters are locals.
        let mut row_file = std::mem::take(&mut self.row_file);
        let mut row_segment = std::mem::take(&mut self.row_segment);
        let mut row_modality = std::mem::take(&mut self.row_modality);
        let mut row_sets_scale = std::mem::take(&mut self.row_sets_scale);
        self.store.db.query(
            "SELECT s.id, s.file, s.modality, s.vec, s.kind, s.loc, f.kind, CAST(json_extract(f.info, '$.pages') AS INTEGER) \
             FROM segments s JOIN files f ON f.id = s.file WHERE s.vec IS NOT NULL ORDER BY s.id",
            [],
            |row| {
                // Swift's guard `rowFile.count < rows, copyBlob(…)`: a full matrix is done;
                // a blob that is not a vector is dropped (the row is NOT appended, the next
                // row fills this matrix row).
                if row_file.len() >= rows {
                    return Ok(());
                }
                let Some(bytes) = row.blob(3) else {
                    return Ok(());
                };
                if !matrix.set_row(row_file.len(), &bytes) {
                    return Ok(());
                }
                let modality = row.text(2).unwrap_or_default();
                let kind = row.text(4).unwrap_or_default();
                let file_kind = row.text(6).unwrap_or_default();
                let pages = row.int(7);
                let loc_is_null = row.is_null(5);
                let loc = row.double(5);
                row_file.push(row.int(1));
                row_segment.push(row.int(0));
                row_modality.push(Modality::parse(&modality).unwrap_or(Modality::None));
                // Past the first step of a long PDF (its pages) or document (its chunks).
                let place = if loc_is_null { 0 } else { loc.trunc() as i64 };
                let later = if file_kind == "pdf" {
                    kind != SegmentKind::Chunk.as_str()
                        && pages > steps.big_pdf_pages
                        && place > steps.pdf_step
                } else {
                    kind == SegmentKind::Chunk.as_str() && place > steps.doc_step
                };
                row_sets_scale.push(!later);
                Ok(())
            },
        )?;
        self.row_file = row_file;
        self.row_segment = row_segment;
        self.row_modality = row_modality;
        self.row_sets_scale = row_sets_scale;
        self.matrix = Some(matrix);
        self.vectors_loaded = true;
        Ok(())
    }

    /// `releaseVectors` (Searcher.swift:82): free the vectors; keyword search keeps working.
    pub fn release_vectors(&mut self) {
        self.matrix = None;
        self.row_file = Vec::new();
        self.row_segment = Vec::new();
        self.row_modality = Vec::new();
        self.row_sets_scale = Vec::new();
        self.vectors_loaded = false;
    }

    /// `reloadFiles` (Searcher.swift:92, #189): the file-kind and file-path maps, and
    /// `vector_source`. v7 (#195): paths arrive ASSEMBLED (anchor + rel) — the map keeps the
    /// same absolute shape v6 stored, so `under:`, the hits, and every client contract are
    /// byte-identical.
    pub fn reload_files(&mut self) -> Result<(), crate::db::Error> {
        let sql = format!(
            "SELECT f.id, f.kind, {} FROM files f{}",
            self.store.abs_path_sql(),
            self.store.anchors_join()
        );
        // Rows land in fresh maps as they arrive (PA-16) — the `reload()` pattern: staging
        // every (id, kind, path) row in a Vec first "doubled the transient" (the vectors'
        // own lesson, ~100+ MiB alive at once on a 1.8M-file index, after EVERY done job).
        // The maps are assigned only on success, so a query error leaves the old maps
        // standing, exactly as the staged shape did.
        let mut file_kind = std::collections::HashMap::new();
        let mut file_path = std::collections::HashMap::new();
        self.store.db.query(&sql, [], |row| {
            let id = row.int(0);
            if let Some(kind) = row.text(1).and_then(|k| FileKind::parse(&k)) {
                file_kind.insert(id, kind);
            }
            file_path.insert(id, row.text(2).unwrap_or_default());
            Ok(())
        })?;
        self.file_kind = file_kind;
        self.file_path = file_path;
        self.vector_source = self.store.meta("vector_source")?;
        Ok(())
    }

    /// `score` (Searcher.swift:307): cosine of the query with every loaded vector. The
    /// engine scores `rowFile.count` rows, not the matrix's capacity rows.
    fn score(&self, query: &[f32]) -> Vec<f32> {
        let rows = self.row_file.len();
        if rows == 0 {
            return Vec::new();
        }
        if let Some(matrix) = &self.matrix {
            // The matrix scores its capacity rows and the engine keeps the FIRST `rowFile.count`
            // of them: a prefix of the one buffer it scored into, not a second `vec![0.0; rows]`
            // beside it (a full-size allocation plus a copy per query). `load` never lets
            // `row_file` outrun the matrix rows, so the prefix is the whole answer.
            let mut all = matrix.score(query);
            all.truncate(rows.min(all.len()));
            return all;
        }
        vec![0.0f32; rows]
    }

    /// `text(ofSegment:)` (Searcher.swift:376): the text as it's written.
    pub fn text_of_segment(&self, id: i64) -> Result<Option<String>, crate::db::Error> {
        let mut text = None;
        self.store.db.query(
            "SELECT coalesce(original, body) FROM fts WHERE rowid = ?",
            [Sql::Int(id)],
            |row| {
                text = row.text(0);
                Ok(())
            },
        )?;
        Ok(text)
    }

    /// Metadata and full stored text of segment `id`, or nil when no segment has that id
    /// (`segment(id:)`, Searcher.swift #178: the `show` verb's lookup). The text is the
    /// FTS row's, `original` winning over the tokenized `body`; a segment no FTS row
    /// covers (a vector-only image) reports metadata with `text: nil`.
    pub fn segment(&self, id: i64) -> Result<Option<SegmentDetail>, crate::db::Error> {
        let mut detail: Option<SegmentDetail> = None;
        let sql = format!(
            "SELECT s.id, {}, f.kind, s.kind, s.loc, s.loc_end, s.excerpt, f.mtime, f.size, f.info, \
             coalesce(fts.original, fts.body) \
             FROM segments s JOIN files f ON f.id = s.file{} \
             LEFT JOIN fts ON fts.rowid = s.id WHERE s.id = ?",
            self.store.abs_path_sql(),
            self.store.anchors_join()
        );
        self.store.db.query(&sql, [Sql::Int(id)], |row| {
            // Swift casts the info JSON to [String: String]; any non-string value fails
            // the cast, and the whole map falls back to empty (the hit loop's rule).
            let mut info: HashMap<String, String> = HashMap::new();
            if let Some(json) = row.text(9) {
                if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&json) {
                    let mut all_strings = true;
                    let mut entries: HashMap<String, String> = HashMap::new();
                    for (key, value) in map {
                        match value {
                            Value::String(text) => {
                                entries.insert(key, text);
                            }
                            _ => all_strings = false,
                        }
                    }
                    if all_strings {
                        info = entries;
                    }
                }
            }
            detail = Some(SegmentDetail {
                segment_id: row.int(0),
                path: row.text(1).unwrap_or_default(),
                kind: FileKind::parse(&row.text(2).unwrap_or_default()).unwrap_or(FileKind::Doc),
                segment: SegmentKind::parse(&row.text(3).unwrap_or_default())
                    .unwrap_or(SegmentKind::Name),
                loc: (!row.is_null(4)).then(|| row.double(4)),
                loc_end: (!row.is_null(5)).then(|| row.double(5)),
                excerpt: row.text(6),
                text: row.text(10),
                modified: row.double(7),
                size: row.int(8),
                info,
            });
            Ok(())
        })?;
        Ok(detail)
    }

    /// All content segments (excluding the synthetic 'name' segment) of the file at
    /// `path`, ordered by location (`segments(ofFile:)`, Searcher.swift #178). The path
    /// is tried under every canonical spelling — realpath, worktree→main-repo — and on
    /// Windows the lookup ignores case, as `same_path` does.
    pub fn segments_of_file(&self, path: &str) -> Result<Vec<SegmentDetail>, crate::db::Error> {
        let targets = crate::folder_selection::search_targets(&[path.to_string()]);
        let file_id = self
            .file_path
            .iter()
            .find(|(_, stored)| {
                targets.iter().any(|target| {
                    crate::folder_selection::same_path(
                        target,
                        stored,
                        crate::folder_selection::IS_WINDOWS,
                    )
                })
            })
            .map(|(id, _)| *id);
        let Some(file_id) = file_id else {
            return Ok(Vec::new());
        };
        let mut ids: Vec<i64> = Vec::new();
        self.store.db.query(
            "SELECT id FROM segments WHERE file = ? AND kind != 'name' ORDER BY loc, id",
            [Sql::Int(file_id)],
            |row| {
                ids.push(row.int(0));
                Ok(())
            },
        )?;
        let mut out: Vec<SegmentDetail> = Vec::new();
        for id in ids {
            if let Some(detail) = self.segment(id)? {
                out.push(detail);
            }
        }
        Ok(out)
    }

    /// `isIndexed` (Searcher.swift:421): keyword search finds `pattern` in some file.
    fn is_indexed(&self, pattern: &str, names_only: bool) -> Result<bool, crate::db::Error> {
        let sql = format!(
            "SELECT 1 FROM fts{} WHERE fts MATCH ?{} LIMIT 1",
            if names_only {
                " JOIN segments s ON s.id = fts.rowid"
            } else {
                ""
            },
            if names_only {
                " AND s.kind = 'name'"
            } else {
                ""
            }
        );
        let mut found = false;
        self.store
            .db
            .query(&sql, [Sql::Text(pattern.to_string())], |_| {
                found = true;
                Ok(())
            })?;
        Ok(found)
    }

    /// `codePlace` (Searcher.swift:263): the stretch to point at and the line to open at.
    /// A looked-up name points at the stretch that DEFINES it, when one does.
    /// The query words this file's OCR text has to account for (F-A, A4). The engine's keyword
    /// channel matches the FOLDER words as readily as the typed ones: `digup search <folder>
    /// <words>` puts the folder in the search text, and a name row's FTS tokens ARE the path's
    /// words (the s343 law — an excerpt quotes `var tmp digup-check …`). Asking a picture to
    /// contain "tmp" and "corpus" would ask the screenshot to repeat the folder it lives in, and
    /// the exact-word bonus would never fire on a real search at all (measured on this box
    /// 2026-11-29: the CLI's terms for a 3-word query in a 5-folder path are 8 terms, 5 of them
    /// the path). So a word the file carries in its own name row is dropped from the
    /// requirement: the bonus is about the words the person typed being legible in the picture.
    fn required_of(
        &self,
        file: i64,
        terms: &[String],
        cache: &mut HashMap<i64, std::collections::HashSet<String>>,
    ) -> Vec<String> {
        let words = cache.entry(file).or_insert_with(|| {
            let path = self.file_path.get(&file).map(String::as_str).unwrap_or("");
            simple_lowercase(&normalized(path))
                .split(|c: char| !is_alphanumeric_scalar(c))
                .filter(|part| !part.is_empty())
                .map(String::from)
                .collect()
        });
        terms
            .iter()
            .filter(|term| !words.contains(term.as_str()))
            .cloned()
            .collect()
    }

    fn code_place(
        &self,
        file: i64,
        segment: i64,
        identifier: Option<&[String]>,
        query: &str,
        terms: &[String],
        words_here: bool,
    ) -> Result<(i64, Option<f64>), crate::db::Error> {
        let name = trim_whitespaces_newlines(query).replace("()", "");
        if let Some(identifier) = identifier {
            let mut best: Option<(i64, i64, i32)> = None; // (segment, line, strength)
            let mut rows: Vec<(i64, f64, Option<String>)> = Vec::new();
            self.store.db.query(
                "SELECT s.id, s.loc, coalesce(fts.original, fts.body) FROM fts JOIN segments s ON s.id = fts.rowid \
                 WHERE fts MATCH ? AND s.file = ? ORDER BY s.loc LIMIT 300",
                [Sql::Text(code_lookup::phrase(identifier)), Sql::Int(file)],
                |row| {
                    rows.push((row.int(0), row.double(1), row.text(2)));
                    Ok(())
                },
            )?;
            for (segment, loc, text) in rows {
                if best.map(|b| b.2).unwrap_or(0) >= 2 {
                    break; // the guard `best?.strength ?? 0 < 2`
                }
                let Some(text) = text else { continue };
                let Some(found) = code_lookup::definition(&name, &text, loc.trunc() as i64) else {
                    continue;
                };
                if found.1 > best.map(|b| b.2).unwrap_or(0) {
                    best = Some((segment, found.0, found.1));
                }
            }
            if let Some((segment, line, _)) = best {
                return Ok((segment, Some(line as f64)));
            }
        }
        if !(words_here || identifier.is_some()) {
            return Ok((segment, None));
        }
        let Some(text) = self.text_of_segment(segment)? else {
            return Ok((segment, None));
        };
        let mut first = 1i64;
        self.store.db.query(
            "SELECT loc FROM segments WHERE id = ?",
            [Sql::Int(segment)],
            |row| {
                first = row.double(0).trunc() as i64;
                Ok(())
            },
        )?;
        let words: Vec<String> = match identifier {
            None => terms.to_vec(),
            Some(_) => vec![simple_lowercase(&name)],
        };
        Ok((
            segment,
            code_lookup::first_line(&words, &text, first).map(|line| line as f64),
        ))
    }

    /// `find like this` (#162/#121, 2026-11-25): the indexed kind of the reference
    /// file. The reference picture must be embedded at the media budget its stored
    /// twin used at index time (photo/screenshot — the `IndexOptions` pair the
    /// indexer embeds with), so the cosine lands on the same scale as its twin's
    /// vector. `reloadFiles` (#189) fills both maps, so this answers with the file
    /// map alone — no vectors loaded, no model.
    pub fn indexed_kind(&self, path: &str) -> Option<crate::model::FileKind> {
        self.file_path
            .iter()
            .find(|(_, stored)| *stored == path)
            .and_then(|(id, _)| self.file_kind.get(id).copied())
    }

    /// The whole query pipeline (Searcher.swift:115): meaning + words + fusion + hits.
    pub fn search(
        &mut self,
        text: &str,
        query_vector: Option<&[f32]>,
        opts: &SearchOptions<'_>,
    ) -> Result<Vec<SearchHit>, crate::db::Error> {
        let is_code = self.is_code();
        let word_weight = opts.word_weight.unwrap_or(if is_code {
            CODE_WORD_WEIGHT
        } else {
            WORD_WEIGHT
        });
        // "name: …": names only, no query vector, the model never runs for it.
        let mut text = text.to_string();
        let mut query_vector: Option<Vec<f32>> = query_vector.map(|q| q.to_vec());
        let mut names_only = false;
        if let Some(names) = NameQuery::text_of(&text) {
            text = names;
            query_vector = None;
            names_only = true;
        }
        if query_vector.is_some() && !self.vectors_loaded {
            self.reload()?;
        }
        // `under:` (#178/#189): the scope's canonical spellings are resolved once —
        // realpath and worktree→main-repo mappings included — then every indexed file is
        // tested against them (kind filter folded in), so the vector loop, the FTS scan
        // and the coverage pass all answer for the scope only. Windows scoping ignores
        // case: the targets are lowered once here, each file's path as it's checked.
        let ignore_case = crate::folder_selection::IS_WINDOWS;
        let targets: Option<Vec<String>> = opts.under.map(|roots| {
            let targets = crate::folder_selection::search_targets(roots);
            if ignore_case {
                targets.iter().map(|t| t.to_lowercase()).collect()
            } else {
                targets
            }
        });
        let allowed_ids: Option<std::collections::HashSet<i64>> = {
            let under_ids: Option<std::collections::HashSet<i64>> =
                targets.as_ref().map(|targets| {
                    self.file_path
                        .iter()
                        .filter(|(id, path)| {
                            let kind_ok = match opts.kinds {
                                None => true,
                                Some(kinds) => self
                                    .file_kind
                                    .get(id)
                                    .is_some_and(|kind| kinds.contains(kind)),
                            };
                            // PA-12: no per-file copy on the case-sensitive shape —
                            // `matches` compares borrowed; only the Windows
                            // case-insensitive arm needs the lowered string.
                            let checked = if ignore_case {
                                std::borrow::Cow::Owned(path.to_lowercase())
                            } else {
                                std::borrow::Cow::Borrowed(path.as_str())
                            };
                            kind_ok && crate::folder_selection::matches(&checked, targets, false)
                        })
                        .map(|(id, _)| *id)
                        .collect()
                });
            // `person_files:` (round twelve): join the face store's paths onto the index
            // rows by exact path (both are crawl spellings of the same roots), the kind
            // filter folded the same way `under:` folds it. A path the index no longer
            // carries is simply not in the pool — ghost rows never score.
            let person_ids: Option<std::collections::HashSet<i64>> =
                opts.person_files.map(|paths| {
                    self.file_path
                        .iter()
                        .filter(|(id, path)| {
                            paths.contains(path.as_str())
                                && match opts.kinds {
                                    None => true,
                                    Some(kinds) => self
                                        .file_kind
                                        .get(id)
                                        .is_some_and(|kind| kinds.contains(kind)),
                                }
                        })
                        .map(|(id, _)| *id)
                        .collect()
                });
            // `Calendar:` (round thirteen, METADATA.md §3): the window's ids, from the store's
            // indexed mask query. The kind filter folds in exactly as `under:` and `person:` fold
            // it: with a pool present, `allowed` never consults `file_kind`.
            let taken_ids: Option<std::collections::HashSet<i64>> = match opts.taken_between {
                Some((from, to)) => {
                    let ids: std::collections::HashSet<i64> = self
                        .store
                        .file_ids_with_taken_between(from, to)?
                        .into_iter()
                        .collect();
                    Some(match opts.kinds {
                        None => ids,
                        Some(kinds) => ids
                            .into_iter()
                            .filter(|id| {
                                self.file_kind
                                    .get(id)
                                    .is_some_and(|kind| kinds.contains(kind))
                            })
                            .collect(),
                    })
                }
                None => None,
            };
            // Every pool a file must satisfy: a window ∩ a person ∩ a scope is their intersection,
            // and an empty one answers no hits (the empty-scope rule).
            [under_ids, person_ids, taken_ids]
                .into_iter()
                .flatten()
                .reduce(|pool, other| pool.intersection(&other).copied().collect())
        };
        if allowed_ids.as_ref().is_some_and(|set| set.is_empty()) {
            return Ok(Vec::new());
        }
        let allowed = |file: i64| -> bool {
            match &allowed_ids {
                Some(ids) => ids.contains(&file),
                None => match opts.kinds {
                    None => true,
                    Some(kinds) => self
                        .file_kind
                        .get(&file)
                        .is_some_and(|kind| kinds.contains(kind)),
                },
            }
        };

        // Meaning: every vector scored on this query's scale, each file's best segment kept.
        let mut best: HashMap<i64, (f64, f64, usize)> = HashMap::new();
        // #117 (2026-11-28): the per-row z for VIDEO files, kept so the answer can carry
        // several temporally distinct moments of the same clip, not just its best second.
        let mut video_rows: HashMap<i64, Vec<(f64, f64, usize)>> = HashMap::new();
        if let Some(query) = &query_vector {
            if query.len() == DIMENSION && !self.row_file.is_empty() {
                let scores = self.score(query);
                // The pool law (round twelve, the user's People-scoped search; round thirteen,
                // the Calendar window): with a person pool or a date window, the z-statistics see
                // ONLY the pool's rows — modality means, pool mean, deviation all computed over
                // the pool, so its own standouts stand out (`under:` stays its pinned #178 shape:
                // z's from the whole field, rows dropped after ranking — that is the pool's
                // difference).
                let pool_mask: Option<Vec<bool>> =
                    (opts.person_files.is_some() || opts.taken_between.is_some()).then(|| {
                        (0..scores.len())
                            .map(|row| {
                                self.row_sets_scale[row]
                                    && allowed_ids
                                        .as_ref()
                                        .is_some_and(|ids| ids.contains(&self.row_file[row]))
                            })
                            .collect()
                    });
                let scale: &[bool] = pool_mask.as_deref().unwrap_or(&self.row_sets_scale);
                let meaning = scoring::meaning(&scores, &self.row_modality, Some(scale));
                for row in 0..scores.len() {
                    if !allowed(self.row_file[row]) {
                        continue;
                    }
                    let z = meaning[row];
                    if z > best
                        .get(&self.row_file[row])
                        .map(|b| b.0)
                        .unwrap_or(f64::NEG_INFINITY)
                    {
                        best.insert(self.row_file[row], (z, f64::from(scores[row]), row));
                    }
                    if self.file_kind.get(&self.row_file[row]) == Some(&FileKind::Video) {
                        video_rows.entry(self.row_file[row]).or_default().push((
                            z,
                            f64::from(scores[row]),
                            row,
                        ));
                    }
                }
            }
        }

        // Words: FTS5 over names, folders, OCR, page and document text; a code name is
        // one phrase. The row scan is collected first, then filtered exactly as the
        // engine's row callback guards run: cap, kind filter, first sighting per file.
        let terms = terms(&text, names_only);
        let identifier = if is_code {
            code_lookup::identifier(&text)
        } else {
            None
        };
        let mut words: Vec<(i64, i64, Option<String>)> = Vec::new();
        let mut coverage: HashMap<i64, f64> = HashMap::new();
        // F-A (A4): which files got their words from an `ocr` segment, and which of those read
        // every one of the query's words as a whole word. Recorded from the window the keyword
        // scan already fetched — no extra scan, no change to bm25's order, so `keyword_rank`,
        // the snippet, the segment the app points at and the 1000-row window all stay the
        // answers they are. The record runs BEFORE the cap / kind filter / first-sighting
        // filters below: the policy is about where a file's words came from, and every matching
        // `ocr` row of the window is evidence, not only the row the file ends up represented by.
        let mut ocr_files: std::collections::HashSet<i64> = std::collections::HashSet::new();
        let mut ocr_exact: std::collections::HashSet<i64> = std::collections::HashSet::new();
        // The folder words a file's own NAME row carries, cached per file (the helper below).
        let mut path_words: HashMap<i64, std::collections::HashSet<String>> = HashMap::new();
        let mut patterns: Vec<String> = match &identifier {
            Some(id) => vec![code_lookup::phrase(id)],
            None => patterns(&terms, opts.prefix_last),
        };
        if identifier.is_none() {
            // A word that is in no file as typed matches as the start of longer words.
            for index in 0..terms.len() {
                if patterns[index].ends_with('*') {
                    continue;
                }
                let count = terms[index].graphemes(true).count();
                if !(count >= 3 || (names_only && count >= 2)) {
                    continue;
                }
                if !self.is_indexed(&patterns[index], names_only)? {
                    patterns[index].push('*');
                }
            }
        }
        if !patterns.is_empty() {
            let mut seen: std::collections::HashSet<i64> = std::collections::HashSet::new();
            // The scope rides into the FTS scan before bm25/LIMIT 1000 (#178): the 1000-row
            // window is the scope's 1000 best, not the whole index's. Swift's
            // `" AND s.file IN (\(ids))"` — one paren each side: the interpolation's parens
            // are syntax, not characters (the doubled paren was rejected by SQLite, AGENTS.md).
            let file_filter = match &allowed_ids {
                None => String::new(),
                Some(ids) => {
                    let files: String = ids
                        .iter()
                        .map(|id| id.to_string())
                        .collect::<Vec<String>>()
                        .join(",");
                    format!(" AND s.file IN ({files})")
                }
            };
            // `fts.original` is stored only where the keyword normalization CHANGED the text
            // (`keyword_text`'s law: "Text that normalizing changed is quoted as it's written"),
            // so it is NULL for ordinary Latin text — the common case. The exactness test needs
            // the row's words, and the column that always has them is `fts.body` (the normalized
            // text bm25 itself indexes; `search_text::matches` normalizes again, idempotently).
            // It is fetched by CASE, `ocr` rows only: a window of 1000 document chunks is
            // megabytes of text, and the fusion never asks for it.
            let sql =
                format!(
                "SELECT s.file, s.id, snippet(fts, {}, '«', '»', '…', 12), fts.original, s.kind, \
                 CASE WHEN s.kind = 'ocr' THEN fts.body END FROM fts \
                 JOIN segments s ON s.id = fts.rowid WHERE fts MATCH ?{}{} \
                 ORDER BY bm25(fts, 3.0, 1.0) LIMIT 1000",
                if names_only { 0 } else { 1 },
                if names_only { " AND s.kind = 'name'" } else { "" },
                file_filter
            );
            let mut rows: Vec<KeywordRow> = Vec::new();
            self.store
                .db
                .query(&sql, [Sql::Text(patterns.join(" OR "))], |row| {
                    rows.push((
                        row.int(0),
                        row.int(1),
                        row.text(2),
                        row.text(3),
                        row.text(4),
                        row.text(5),
                    ));
                    Ok(())
                })?;
            for (file, segment, sql_snippet, original, kind, body) in rows {
                if kind.as_deref() == Some("ocr") {
                    ocr_files.insert(file);
                    // The exactness test on the row's own words, as the keyword index holds them.
                    // `matches` is the engine's whole-word rule (SearchText.swift:62: a whole
                    // word, and for a language that attaches endings the whole word it starts),
                    // so a bm25 hit that only matched the start of a longer word is not an exact
                    // hit here. No `ocr` body, no evidence: the nudge stands, the bonus stays
                    // unearned.
                    if !ocr_exact.contains(&file) {
                        let words = self.required_of(file, &terms, &mut path_words);
                        if !words.is_empty() {
                            // Fold the body once, test every term against that one fold
                            // (PA-15): the old shape folded the same text once per term.
                            let folded = Folded::new(body.as_deref().unwrap_or(""));
                            if words
                                .iter()
                                .all(|term| !matches_folded(term, &folded).is_empty())
                            {
                                ocr_exact.insert(file);
                            }
                        }
                    }
                }
                if words.len() >= 100 {
                    continue;
                }
                if !allowed(file) {
                    continue;
                }
                if !seen.insert(file) {
                    continue;
                }
                // Text that normalizing changed is quoted as it's written.
                let snippet = match &original {
                    Some(text) => snippet(text, &terms, 12).or(sql_snippet),
                    None => sql_snippet,
                };
                words.push((file, segment, snippet));
            }
            if !words.is_empty() {
                let files: String = words
                    .iter()
                    .map(|word| word.0.to_string())
                    .collect::<Vec<String>>()
                    .join(",");
                for pattern in &patterns {
                    let sql = format!(
                        "SELECT DISTINCT s.file FROM fts JOIN segments s ON s.id = fts.rowid \
                         WHERE fts MATCH ? AND s.file IN ({}){}",
                        files,
                        if names_only {
                            " AND s.kind = 'name'"
                        } else {
                            ""
                        }
                    );
                    let mut hits: Vec<i64> = Vec::new();
                    self.store
                        .db
                        .query(&sql, [Sql::Text(pattern.clone())], |row| {
                            hits.push(row.int(0));
                            Ok(())
                        })?;
                    for file in hits {
                        *coverage.entry(file).or_insert(0.0) += 1.0 / patterns.len() as f64;
                    }
                }
            }
        }

        // A file qualifies by standing out in meaning, or by holding at least half the words.
        let lookup = is_lookup(&terms) || identifier.is_some();
        let (meaning_weight, words_weight) = if lookup {
            (0.5, word_weight * 2.0)
        } else {
            (1.0, word_weight)
        };
        let hinted = kind_hints(&text);
        let mut candidates: std::collections::HashSet<i64> = best
            .iter()
            .filter(|(_, scored)| scored.0 >= opts.z_gate)
            .map(|(file, _)| *file)
            .collect();
        for (file, share) in &coverage {
            if *share >= 0.5 {
                candidates.insert(*file);
            }
        }
        let mut scored: Vec<(i64, f64)> = Vec::new();
        for file in &candidates {
            let mut score = meaning_weight * best.get(file).map(|b| b.0).unwrap_or(0.0).max(0.0)
                + words_weight * coverage.get(file).copied().unwrap_or(0.0).powf(1.5);
            if let Some(kind) = self.file_kind.get(file) {
                if hinted.contains(kind) {
                    score += 1.0;
                }
            }
            // F-A (A4): the screenshot-OCR boosts, and they ride exactly here — after
            // qualification (`candidates` is built from the 2.0σ gate and the half-the-words
            // rule above), and only on the fused score. So the hit SET is the set the engine
            // already answers: the boosts reorder, they never admit or drop a file, and the
            // relayed numbers a hit carries (`z`, `cosine`, `keyword_rank`) are untouched
            // numbers. `strong` is not untouched: it is `strong_count` over the fused scores
            // cut at 0.5× the top (cli main.swift's `--strong`), so lifting the top lifts the
            // cut — the magnitudes are small on purpose (0.4 and 1.7 against a 2.0-wide gate)
            // and the delta is a measured bar in `digup eval`, not an assumption.
            //
            // Inert where it must be: `name:` queries scan `s.kind = 'name'` rows only, the
            // code index has no `ocr` segment at all, and a scope (`under:`, `person_files:`)
            // is applied before this loop — so an out-of-scope file can neither earn a boost
            // nor hand one to a file inside it.
            if ocr_files.contains(file) {
                score += OCR_NUDGE;
            }
            if ocr_exact.contains(file) {
                score += OCR_EXACT_BONUS;
            }
            scored.push((*file, score));
        }
        // The keyword rank per file is its first sighting; meaning wins the pointer when it
        // stands out, else the segment the words matched. Built before the sort (#189):
        // at equal fused scores the better keyword rank wins, and file id breaks the rest.
        let mut word_rank: HashMap<i64, (usize, i64, Option<String>)> = HashMap::new();
        for (index, word) in words.iter().enumerate() {
            word_rank
                .entry(word.0)
                .or_insert((index + 1, word.1, word.2.clone()));
        }
        scored.sort_by(|a, b| {
            match b.1.partial_cmp(&a.1) {
                Some(Ordering::Equal) => {}
                Some(order) => return order,
                None => return Ordering::Equal,
            }
            let rank_a = word_rank.get(&a.0).map(|w| w.0).unwrap_or(usize::MAX);
            let rank_b = word_rank.get(&b.0).map(|w| w.0).unwrap_or(usize::MAX);
            rank_a.cmp(&rank_b).then_with(|| a.0.cmp(&b.0))
        });

        // B0 (content dedup): collapse exact duplicates — files whose bytes hash alike —
        // to their top-scoring representative. Grouping is POST-ranking and POST-z: the
        // score list it dedups is already computed, so no score, z, or cosine moves, and
        // the z-gate pool (computed over every vector, twin copies included) is untouched.
        // The dropped copies ride their representative's `paths[]` instead of stacking in
        // the answer; `show_duplicates` restores one row per path. A store without the
        // column (v7 or older, or hashes not filled yet) answers exactly as before: every
        // file is its own content.
        let mut content_hashes: HashMap<i64, [u8; 32]> = HashMap::new();
        let scored: Vec<(i64, f64)> = if self.store.mode() == StoreMode::V8 && !opts.show_duplicates
        {
            content_hashes = self.content_hashes_of(scored.iter().map(|(file, _)| *file))?;
            let mut seen: HashSet<[u8; 32]> = HashSet::new();
            let mut grouped = Vec::with_capacity(scored.len());
            for (file, score) in scored {
                match content_hashes.get(&file) {
                    // A copy of content already represented above in this list: dropped
                    // (its path rides the representative's `paths[]`, answered below).
                    Some(hash) if !seen.insert(*hash) => {}
                    _ => grouped.push((file, score)),
                }
            }
            grouped
        } else {
            scored
        };

        let mut hits: Vec<SearchHit> = Vec::new();
        let mut hit_files: Vec<i64> = Vec::new();
        for (file, score) in scored.into_iter().take(opts.limit) {
            let rank = hits.len();
            let semantic = best.get(&file).copied();
            let keyword = word_rank.get(&file);
            let use_meaning = semantic
                .map(|s| s.0 >= opts.z_gate || keyword.is_none())
                .unwrap_or(false);
            let mut segment_id = match (use_meaning, semantic, keyword) {
                (true, Some(s), _) => self.row_segment[s.2],
                (false, _, Some(k)) => k.1,
                _ => continue,
            };
            let mut focus: Option<f64> = None;
            if is_code {
                // The definition is looked for in the first 10 results only.
                let (segment, line) = self.code_place(
                    file,
                    segment_id,
                    if rank < 10 {
                        identifier.as_deref()
                    } else {
                        None
                    },
                    &text,
                    &terms,
                    keyword.map(|k| k.1 == segment_id).unwrap_or(false) || identifier.is_some(),
                )?;
                segment_id = segment;
                focus = line;
            }
            let mut path = String::new();
            let mut kind = FileKind::Doc;
            let mut modified = 0.0;
            let mut size = 0i64;
            let mut info_json: Option<String> = None;
            let show_sql = format!(
                "SELECT {}, f.kind, f.mtime, f.size, f.info FROM files f{} WHERE f.id = ?",
                self.store.abs_path_sql(),
                self.store.anchors_join()
            );
            self.store.db.query(&show_sql, [Sql::Int(file)], |row| {
                path = row.text(0).unwrap_or_default();
                kind = FileKind::parse(&row.text(1).unwrap_or_default()).unwrap_or(FileKind::Doc);
                modified = row.double(2);
                size = row.int(3);
                info_json = row.text(4);
                Ok(())
            })?;
            // Swift casts the info JSON to [String: String]; any non-string value fails
            // the cast, and the whole map falls back to empty.
            let mut info: HashMap<String, String> = HashMap::new();
            if let Some(json) = &info_json {
                if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(json) {
                    let mut all_strings = true;
                    let mut entries: HashMap<String, String> = HashMap::new();
                    for (key, value) in map {
                        match value {
                            Value::String(text) => {
                                entries.insert(key, text);
                            }
                            _ => all_strings = false,
                        }
                    }
                    if all_strings {
                        info = entries;
                    }
                }
            }
            let mut segment = SegmentKind::Name;
            let mut loc: Option<f64> = None;
            let mut loc_end: Option<f64> = None;
            let mut stored_excerpt: Option<String> = None;
            self.store.db.query(
                "SELECT kind, loc, loc_end, excerpt FROM segments WHERE id = ?",
                [Sql::Int(segment_id)],
                |row| {
                    segment = SegmentKind::parse(&row.text(0).unwrap_or_default())
                        .unwrap_or(SegmentKind::Name);
                    loc = (!row.is_null(1)).then(|| row.double(1));
                    loc_end = (!row.is_null(2)).then(|| row.double(2));
                    stored_excerpt = row.text(3);
                    Ok(())
                },
            )?;
            // Quote the matched words only when they come from the segment we point at; a
            // segment with no place and no text of its own borrows them from its file's
            // OCR text — unless the match came from a name segment.
            let mut excerpt = keyword
                .filter(|k| k.1 == segment_id)
                .and_then(|k| k.2.clone())
                .filter(|text| text.contains("«"))
                .map(|text| crate::extract::excerpt(&text, 400));
            if excerpt.is_none() && stored_excerpt.is_none() && loc.is_none() {
                if let Some(matched) = keyword {
                    if let Some(text) = &matched.2 {
                        if text.contains("«") {
                            let mut matched_kind: Option<String> = None;
                            self.store.db.query(
                                "SELECT kind FROM segments WHERE id = ?",
                                [Sql::Int(matched.1)],
                                |row| {
                                    matched_kind = row.text(0);
                                    Ok(())
                                },
                            )?;
                            if matched_kind.as_deref() != Some(SegmentKind::Name.as_str()) {
                                excerpt = Some(crate::extract::excerpt(text, 400));
                            }
                        }
                    }
                }
            }
            // B0: the representative's other paths — every in-scope file whose bytes hash
            // alike, this hit's own path first, the rest in path order. Empty for unique
            // content (or a store without hashes): the answer field rides only when there
            // is more than one, so pre-B0 consumers never see it.
            let mut paths: Vec<String> = Vec::new();
            if let Some(hash) = content_hashes.get(&file) {
                paths = self.content_paths(hash, file, &allowed)?;
            }
            hits.push(SearchHit {
                path,
                kind,
                score,
                z: semantic.map(|s| s.0),
                cosine: semantic.map(|s| s.1),
                keyword_rank: keyword.map(|k| k.0),
                segment,
                segment_id,
                loc,
                loc_end,
                excerpt: excerpt.or(stored_excerpt),
                modified,
                size,
                info,
                focus,
                paths,
            });
            hit_files.push(file);
        }

        // #117 (2026-11-28): a video that stands out answers with up to TWO more moments,
        // not just its best second. Frame and audio rows over the z-gate, each at least
        // MOMENT_GAP seconds from every moment already picked (the dedup of nearby
        // adjacent samples the issue asks for), in timeline order right after the file's
        // hit. The result limit stays the cap: extra moments ride in a bounded budget
        // (limit/4) and the list is truncated to the limit.
        const MOMENT_GAP: f64 = 8.0;
        const MAX_MOMENTS: usize = 3;
        let mut moment_budget = opts.limit / 4;
        if moment_budget > 0 && !video_rows.is_empty() {
            let mut with_moments: Vec<SearchHit> = Vec::with_capacity(hits.len() + moment_budget);
            for (index, hit) in hits.into_iter().enumerate() {
                let file = hit_files[index];
                with_moments.push(hit.clone());
                if moment_budget == 0 || hit.kind != FileKind::Video {
                    continue;
                }
                if hit.z.unwrap_or(f64::NEG_INFINITY) < opts.z_gate {
                    continue;
                }
                let rows = match video_rows.get(&file) {
                    Some(rows) => rows.clone(),
                    None => continue,
                };
                // The second of every scored row of this clip.
                let mut times: HashMap<i64, f64> = HashMap::new();
                self.store.db.query(
                    "SELECT id, loc FROM segments WHERE file = ? AND loc IS NOT NULL",
                    [Sql::Int(file)],
                    |row| {
                        times.insert(row.int(0), row.double(1));
                        Ok(())
                    },
                )?;
                let main_time = hit.loc.unwrap_or(0.0);
                let mut rows = rows;
                rows.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(Ordering::Equal));
                let mut picked: Vec<(f64, i64, f64, f64)> = Vec::new();
                for (z, cosine, row) in rows {
                    let segment_id = self.row_segment[row];
                    if segment_id == hit.segment_id {
                        continue;
                    }
                    if z < opts.z_gate || picked.len() + 1 >= MAX_MOMENTS {
                        continue;
                    }
                    let loc = match times.get(&segment_id) {
                        Some(loc) => *loc,
                        None => continue,
                    };
                    if (loc - main_time).abs() < MOMENT_GAP
                        || picked
                            .iter()
                            .any(|(_, _, _, at)| (loc - *at).abs() < MOMENT_GAP)
                    {
                        continue;
                    }
                    picked.push((z, segment_id, cosine, loc));
                }
                picked.sort_by(|a, b| a.3.partial_cmp(&b.3).unwrap_or(Ordering::Equal));
                for (z, segment_id, cosine, loc) in picked {
                    if moment_budget == 0 {
                        break;
                    }
                    moment_budget -= 1;
                    let mut segment = SegmentKind::Frame;
                    let mut loc_end: Option<f64> = None;
                    let mut stored_excerpt: Option<String> = None;
                    self.store.db.query(
                        "SELECT kind, loc_end, excerpt FROM segments WHERE id = ?",
                        [Sql::Int(segment_id)],
                        |row| {
                            segment = SegmentKind::parse(&row.text(0).unwrap_or_default())
                                .unwrap_or(SegmentKind::Frame);
                            loc_end = (!row.is_null(1)).then(|| row.double(1));
                            stored_excerpt = row.text(2);
                            Ok(())
                        },
                    )?;
                    with_moments.push(SearchHit {
                        segment,
                        segment_id,
                        z: Some(z),
                        cosine: Some(cosine),
                        keyword_rank: None,
                        loc: Some(loc),
                        loc_end,
                        excerpt: stored_excerpt,
                        focus: None,
                        ..hit.clone()
                    });
                }
            }
            hits = with_moments;
            hits.truncate(opts.limit);
        }
        Ok(hits)
    }

    /// B0: the content hashes of the given files, batched — one `IN` query per 500 ids.
    /// Files without a hash (NULL — a pre-rehash row) are simply absent: they never group.
    /// A store that is not v8 answers empty (the column is not there to read).
    fn content_hashes_of(
        &self,
        files: impl Iterator<Item = i64>,
    ) -> Result<HashMap<i64, [u8; 32]>, crate::db::Error> {
        let mut hashes = HashMap::new();
        if self.store.mode() != StoreMode::V8 {
            return Ok(hashes);
        }
        let mut ids: Vec<i64> = Vec::new();
        for file in files {
            ids.push(file);
            if ids.len() == 500 {
                Self::hash_chunk(self.store, &ids, &mut hashes)?;
                ids.clear();
            }
        }
        if !ids.is_empty() {
            Self::hash_chunk(self.store, &ids, &mut hashes)?;
        }
        Ok(hashes)
    }

    /// One chunk of the B0 hash batch: the `IN` list varies per call, so the statement
    /// cache misses by design (PA-04) — a PK-range scan is what a candidate set costs.
    fn hash_chunk(
        store: &IndexStore,
        ids: &[i64],
        hashes: &mut HashMap<i64, [u8; 32]>,
    ) -> Result<(), crate::db::Error> {
        let placeholders = vec!["?"; ids.len()].join(", ");
        let sql = format!("SELECT id, content_hash FROM files WHERE id IN ({placeholders})");
        let params: Vec<Sql> = ids.iter().map(|id| Sql::Int(*id)).collect();
        store.db.query(&sql, params, |row| {
            let id = row.int(0);
            if let Some(bytes) = row.blob(1) {
                if bytes.len() == 32 {
                    let mut hash = [0u8; 32];
                    hash.copy_from_slice(&bytes);
                    hashes.insert(id, hash);
                }
            }
            Ok(())
        })
    }

    /// The B0 paths list: every file whose content hash matches, restricted to the same
    /// pool the search answers (`allowed` — the scope law: a hit never answers a path the
    /// pool excludes), the representative's own path first, the rest in path order. Only
    /// called for a file that carries a hash; a unique content answers just the
    /// representative, and the caller leaves the field out below two paths.
    fn content_paths(
        &self,
        hash: &[u8; 32],
        rep: i64,
        allowed: &dyn Fn(i64) -> bool,
    ) -> Result<Vec<String>, crate::db::Error> {
        let sql = format!(
            "SELECT f.id, {} FROM files f{} WHERE f.content_hash = ?",
            self.store.abs_path_sql(),
            self.store.anchors_join()
        );
        let mut kept: Vec<(i64, String)> = Vec::new();
        self.store
            .db
            .query(&sql, [Sql::Blob(hash.to_vec())], |row| {
                let id = row.int(0);
                if allowed(id) {
                    kept.push((id, row.text(1).unwrap_or_default()));
                }
                Ok(())
            })?;
        let mut rest: Vec<String> = kept
            .iter()
            .filter(|(id, _)| *id != rep)
            .map(|(_, path)| path.clone())
            .collect();
        rest.sort();
        match kept.iter().find(|(id, _)| *id == rep) {
            Some((_, path)) => {
                let mut paths = Vec::with_capacity(rest.len() + 1);
                paths.push(path.clone());
                paths.extend(rest);
                Ok(paths)
            }
            None => Ok(rest),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Candidate, Modality, SegmentKind};
    use std::path::Path;

    fn candidate(path: &str, kind: FileKind) -> Candidate {
        Candidate {
            path: path.to_string(),
            kind,
            size: 100,
            mtime: 1.0,
            inode: 7,
            device: 3,
        }
    }

    fn vector(value: f32) -> [f32; 768] {
        [value; 768]
    }

    /// The streamed vector load (`reload`), pinned at the two rules the loop implements:
    ///
    /// * a blob that is not a vector is DROPPED, the row is not appended, and the next row
    ///   takes the matrix slot it left (`Searcher.swift:74`'s guard + `copyBlob`), so the
    ///   matrix rows and the side arrays stay index-aligned with a short blob in the middle
    ///   of the crawl order;
    /// * the scale flags: the FIRST step of a long PDF (page 5 of a 145-page book, step 30)
    ///   and of a long document (chunk 1, step 40) is scale-corrected, and everything past
    ///   the first step is not — a page 61's vector was made alone, so z must not compare it
    ///   as part of the file's scale.
    #[test]
    fn reload_drops_a_short_blob_and_flags_the_rows_past_the_first_step() {
        let tmp = tempfile::tempdir().expect("a temp folder");
        let store = IndexStore::open(tmp.path(), crate::MAIN_FILE).expect("an index");

        let photo = store
            .insert(&candidate("/data/a.jpg", FileKind::Image))
            .unwrap();
        store
            .finish(photo, "done", None, HashMap::new())
            .expect("the photo is done");
        for (kind, modality, excerpt, value) in [
            (SegmentKind::Image, Modality::Image, "good image", 0.5f32),
            (SegmentKind::Ocr, Modality::Text, "good ocr", 0.25),
            (SegmentKind::Image, Modality::Image, "broken blob", 0.125),
        ] {
            store
                .add_segment(
                    photo,
                    kind,
                    modality,
                    None,
                    None,
                    Some(excerpt),
                    Some(excerpt),
                    Some(&vector(value)),
                )
                .expect("a segment");
        }
        // A 3-byte blob in the middle of the id order: the engine's `copyBlob` guard drops it.
        store
            .db
            .run(
                "UPDATE segments SET vec = ? WHERE excerpt = ?",
                [Sql::Blob(vec![1u8, 2, 3]), Sql::Text("broken blob".into())],
            )
            .expect("the blob is made too short to be a vector");

        let book = store
            .insert(&candidate("/data/books/long.pdf", FileKind::Pdf))
            .unwrap();
        store
            .finish(
                book,
                "partial",
                Some("read to page 60"),
                [("pages".to_string(), "145".to_string())]
                    .into_iter()
                    .collect(),
            )
            .expect("the book is partial");
        for page in [5.0, 61.0] {
            store
                .add_segment(
                    book,
                    SegmentKind::Page,
                    Modality::Text,
                    Some(page),
                    Some(page),
                    Some("page words"),
                    Some("page words"),
                    Some(&vector(0.2)),
                )
                .expect("a page");
        }

        let notes = store
            .insert(&candidate("/data/notes/big.txt", FileKind::Doc))
            .unwrap();
        store
            .finish(notes, "partial", None, HashMap::new())
            .expect("the document is partial");
        for chunk in [1.0, 45.0] {
            store
                .add_segment(
                    notes,
                    SegmentKind::Chunk,
                    Modality::Text,
                    Some(chunk),
                    Some(chunk),
                    Some("chunk words"),
                    Some("chunk words"),
                    Some(&vector(0.2)),
                )
                .expect("a chunk");
        }

        let searcher = Searcher::new(&store, true).expect("the searcher loads");
        // The rowids: files 1, 2, 3 (photo, book, notes); the photo's segments 2,3,4 — 4
        // carries the short blob — then pages 6,7 and chunks 9,10.
        assert_eq!(
            searcher.vector_count(),
            6,
            "the short blob is not in the matrix"
        );
        assert_eq!(
            searcher.row_segment,
            vec![2, 3, 6, 7, 9, 10],
            "segment 4 is dropped, and segment 6 fills the matrix slot it left — the side \
             arrays stay aligned with the matrix rows, which is what the streaming loop writes"
        );
        assert_eq!(
            searcher.row_file,
            vec![1, 1, 2, 2, 3, 3],
            "each matrix row's file rides with it"
        );
        assert_eq!(
            searcher.row_sets_scale,
            vec![true, true, true, false, true, false],
            "the first step of a long file is scale-corrected; page 61 of 145 and chunk 45 are not"
        );
        assert_eq!(
            searcher.row_modality,
            vec![
                Modality::Image,
                Modality::Text,
                Modality::Text,
                Modality::Text,
                Modality::Text,
                Modality::Text
            ],
            "the modality column rides along with the matrix row"
        );

        let mut searcher = searcher;
        searcher.release_vectors();
        assert_eq!(
            searcher.vector_count(),
            0,
            "releaseVectors empties the matrix"
        );
        searcher.reload().expect("and reload loads it again");
        assert_eq!(
            searcher.vector_count(),
            6,
            "the same six rows, in the same order"
        );
    }

    /// The pool fixture (round twelve, 2026-11-27, the user's People-scoped search):
    /// six photos of one person — one wakeboarding standout among her own frames — and
    /// four crowd photos that all score above her best. On the FULL field her standout
    /// is crowded out (no z reaches the 2.0σ gate); inside her pool it stands out.
    /// `person_files` pools the candidates AND the z statistics; `under:` keeps its
    /// pinned #178 shape (z from the whole field, rows dropped) — this fixture is the
    /// measured proof that the two controls mean different things, on the same store.
    fn pool_store(tmp: &Path) -> IndexStore {
        let store = IndexStore::open(tmp, crate::MAIN_FILE).expect("an index");
        let rows: Vec<(&str, f32)> = vec![
            ("/data/l/p1.jpg", 0.50),
            ("/data/l/p2.jpg", 0.51),
            ("/data/l/p3.jpg", 0.52),
            ("/data/l/p4.jpg", 0.53),
            ("/data/l/p5.jpg", 0.54),
            ("/data/l/p6.jpg", 0.87),
            ("/data/c/c1.jpg", 0.85),
            ("/data/c/c2.jpg", 0.86),
            ("/data/c/c3.jpg", 0.88),
            ("/data/c/c4.jpg", 0.89),
        ];
        for (path, value) in rows {
            let file = store
                .insert(&candidate(path, FileKind::Image))
                .expect("a photo");
            store
                .finish(file, "done", None, HashMap::new())
                .expect("done");
            store
                .add_segment(
                    file,
                    SegmentKind::Ocr,
                    Modality::Text,
                    None,
                    None,
                    Some("wakeboarding on the lake"),
                    Some("wakeboarding on the lake"),
                    Some(&vector(value)),
                )
                .expect("an ocr row with the photo's words and vector");
        }
        store
    }

    #[test]
    fn the_person_pool_answers_inside_the_persons_photos_where_under_drops_the_same_rows() {
        let tmp = tempfile::tempdir().expect("a temp folder");
        let store = pool_store(tmp.path());
        let mut searcher = Searcher::new(&store, true).expect("the searcher loads");
        let query = vector(1.0f32);

        // The whole field, words that match nothing: candidates are z-gate only, and
        // the crowd crowds her out — the user's measured complaint, pinned.
        let global = searcher
            .search("zzqx", Some(&query), &SearchOptions::default())
            .expect("the global answer");
        assert!(
            global.is_empty(),
            "the full field's 2.0σ gate keeps nobody: her best photo is crowded out by \
             the higher-scoring crowd — {global:?}"
        );

        // `under:` (the pinned #178 law): her folder scopes the ROWS, z stays the whole
        // field's — the same answer stays empty. The folder scope is a keep-filter, not
        // a pool; this is exactly why `person_files` is its own field.
        let folder = ["/data/l".to_string()];
        let scoped = searcher
            .search(
                "zzqx",
                Some(&query),
                &SearchOptions {
                    under: Some(&folder[..]),
                    ..SearchOptions::default()
                },
            )
            .expect("the scoped answer");
        assert!(
            scoped.is_empty(),
            "under: keeps its global-field z — the pool law is not the scope law: {scoped:?}"
        );

        // `person_files:` (the pool law): her six photos are the field — the z-gate
        // is computed INSIDE the pool and her wakeboarding frame answers.
        let pool: std::collections::HashSet<String> = [
            "/data/l/p1.jpg",
            "/data/l/p2.jpg",
            "/data/l/p3.jpg",
            "/data/l/p4.jpg",
            "/data/l/p5.jpg",
            "/data/l/p6.jpg",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        let pooled = searcher
            .search(
                "zzqx",
                Some(&query),
                &SearchOptions {
                    person_files: Some(&pool),
                    ..SearchOptions::default()
                },
            )
            .expect("the pooled answer");
        assert_eq!(
            pooled
                .iter()
                .map(|hit| hit.path.as_str())
                .collect::<Vec<_>>(),
            vec!["/data/l/p6.jpg"],
            "in her pool the standout stands out (z ≥ 2.0σ in-pool) and nothing else clears \
             the gate — the engine's honest in-pool numbers"
        );
        assert!(pooled[0].z.unwrap() >= crate::scoring::Z_GATE);

        // Words ride the pool too: the same keyword rows, restricted. All ten photos
        // carry "wakeboarding"; globally every one answers, in her pool only hers do.
        let global_words = searcher
            .search("wakeboarding", None, &SearchOptions::default())
            .expect("the global keyword answer");
        assert_eq!(global_words.len(), 10, "every photo carries the words");
        let pooled_words = searcher
            .search(
                "wakeboarding",
                None,
                &SearchOptions {
                    person_files: Some(&pool),
                    ..SearchOptions::default()
                },
            )
            .expect("the pooled keyword answer");
        assert_eq!(
            pooled_words.len(),
            6,
            "the keyword scan answers the pool only"
        );
        assert!(
            pooled_words
                .iter()
                .all(|hit| hit.path.starts_with("/data/l/")),
            "{pooled_words:?}"
        );
    }

    /// The child half of `the_vector_load_peaks_at_the_matrix`: open the index the parent
    /// built, load its vectors, and print the process's high-water mark. A fresh process is
    /// the point — `VmHWM` is the peak of everything that ran before it, so a child that
    /// builds the fixture and loads it in one process measures the fixture, not the load.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "run by the_vector_load_peaks_at_the_matrix as a child: loads, then reports VmHWM"]
    fn loads_the_vectors_of_the_index_it_is_given() {
        let dir = std::env::var("DIGUP_PEAK_DB").expect("the index folder to load");
        println!("BEFORE {}", peak_kilobytes());
        let store =
            IndexStore::open(std::path::Path::new(&dir), crate::MAIN_FILE).expect("an index");
        let searcher = Searcher::new(&store, true).expect("the load runs");
        println!("ROWS {}", searcher.vector_count());
        println!("PEAK {}", peak_kilobytes());
    }

    /// The kernel's own high-water mark of this process (`VmHWM` in `/proc/self/status`).
    #[cfg(target_os = "linux")]
    fn peak_kilobytes() -> usize {
        std::fs::read_to_string("/proc/self/status")
            .expect("/proc/self/status")
            .lines()
            .find_map(|line| {
                line.strip_prefix("VmHWM:")
                    .and_then(|tail| tail.trim().trim_end_matches(" kB").parse::<usize>().ok())
            })
            .expect("the kernel's high-water mark")
    }

    /// Run one of the peak children (the `--ignored` halves below) on the fixture the parent
    /// built, and read the two kilobyte counts it reports.
    #[cfg(target_os = "linux")]
    fn peak_child(test: &str, dir: &std::path::Path) -> (usize, usize) {
        use std::io::BufRead;

        let mut child = std::process::Command::new(
            std::env::current_exe().expect("the test binary, re-run as the child"),
        )
        .args(["--ignored", "--exact", test, "--nocapture"])
        .env("DIGUP_PEAK_DB", dir)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("the peak child starts");
        let reader = std::io::BufReader::new(child.stdout.take().expect("the child's stdout"));
        let (mut before, mut peak) = (None, None);
        for line in reader.lines() {
            let line = line.expect("a line of the child's report");
            if let Some(tail) = line.strip_prefix("BEFORE ") {
                before = Some(tail.parse::<usize>().expect("a kilobyte count"));
            }
            if let Some(tail) = line.strip_prefix("PEAK ") {
                peak = Some(tail.parse::<usize>().expect("a kilobyte count"));
            }
        }
        let status = child.wait().expect("the child finished");
        assert!(status.success(), "{test} exited cleanly");
        (
            before.expect("the child reported its base"),
            peak.expect("the child reported its peak"),
        )
    }

    /// The staged shape the pin is about, as its own child: every row is read into owned
    /// memory (the 1,536-byte blob, the two ids, the modality and kind strings, with `Vec`
    /// doubling on the way up) and held while the matrix is loaded — `audit-base`'s loader,
    /// reproduced so the two shapes can be measured in ONE environment.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "run by the_vector_load_peaks_at_the_matrix as the staged-shape child"]
    fn stages_every_vector_row_before_the_matrix() {
        let dir = std::env::var("DIGUP_PEAK_DB").expect("the index folder to load");
        println!("BEFORE {}", peak_kilobytes());
        let store =
            IndexStore::open(std::path::Path::new(&dir), crate::MAIN_FILE).expect("an index");
        let mut staged: Vec<(i64, i64, Vec<u8>, String, String)> = Vec::new();
        store
            .db
            .query(
                "SELECT s.id, s.file, s.modality, s.vec, s.kind \
                 FROM segments s WHERE s.vec IS NOT NULL ORDER BY s.id",
                [],
                |row| {
                    staged.push((
                        row.int(1),
                        row.int(0),
                        row.blob(3).unwrap_or_default(),
                        row.text(2).unwrap_or_default(),
                        row.text(4).unwrap_or_default(),
                    ));
                    Ok(())
                },
            )
            .expect("the rows are read");
        let rows = staged.len();
        // Keep the staged rows alive to the peak: a compiler that dropped them would measure
        // the streamed shape and report it as the staged one.
        std::hint::black_box(&staged);
        let searcher = Searcher::new(&store, true).expect("the load runs");
        std::hint::black_box(&staged);
        println!("STAGED {rows} ROWS {}", searcher.vector_count());
        println!("PEAK {}", peak_kilobytes());
    }

    /// The load's peak, measured in a process whose only work is the load: 8,192 segments of
    /// real 1,536-byte float16 vectors is a 12.6 MB matrix, and the window must cost the
    /// matrix plus a few MB of reader, not twice that. The shape at `audit-base` staged every
    /// row first (`Vec<VectorRow>`: the blob, three Strings and the fields per row, with `Vec`
    /// doubling on the way up), which is the searcher daemon's boot cost on top of a matrix
    /// that is already the index's size — on the 3M-segment class of indexes, hundreds of MB.
    ///
    /// The pin is the DIFFERENCE between the two shapes, both measured in the same
    /// environment on the same fixture, with a coarse absolute ceiling beside it. An absolute
    /// floor alone is not a runner-grade pin (measured 2026-11-30, ci.yml run 46367111707):
    /// the streamed child cost 36,916 kB on the GitHub runner against the 36,864 kB floor
    /// measured on ai-ubuntu-computer — 52 kB over, and the same shape on this box the same
    /// day measured **36,460 kB**, 404 kB under the floor it had been passing by 3.6 MB. The
    /// floor is box state, not code: the vectors are read through the 1 GiB mmap so touching
    /// the file's pages lands in RSS (page-cache state), and kernels report RSS in coarser
    /// steps with transparent huge pages. The staging cost is heap allocation, which no
    /// page-cache warmth removes, so the difference is the stable fact.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_vector_load_peaks_at_the_matrix() {
        let rows: usize = 8_192;
        let tmp = tempfile::tempdir().expect("a temp folder");
        let store = IndexStore::open(tmp.path(), crate::MAIN_FILE).expect("an index");
        let value = vector(0.5);
        store
            .db
            .transaction(|| {
                for n in 0..rows {
                    let file = store
                        .insert(&candidate(
                            &format!("/data/pictures/{n}.jpg"),
                            FileKind::Image,
                        ))
                        .expect("a file");
                    store
                        .finish(file, "done", None, HashMap::new())
                        .expect("done");
                    store
                        .add_segment(
                            file,
                            SegmentKind::Image,
                            Modality::Image,
                            None,
                            None,
                            Some("a picture"),
                            Some("a picture"),
                            Some(&value),
                        )
                        .expect("a vector");
                }
                Ok(())
            })
            .expect("the fixture is built");
        drop(store);

        // Streamed first: the child that runs second sees the file's pages already in the page
        // cache, and that favor belongs to the staged shape, so the margin below is the
        // conservative direction.
        let (streamed_base, streamed_peak) = peak_child(
            "searcher::tests::loads_the_vectors_of_the_index_it_is_given",
            tmp.path(),
        );
        let (staged_base, staged_peak) = peak_child(
            "searcher::tests::stages_every_vector_row_before_the_matrix",
            tmp.path(),
        );
        let streamed = streamed_peak.saturating_sub(streamed_base);
        let staged = staged_peak.saturating_sub(staged_base);

        // The staged row's footprint: 1,536 bytes of blob, two i64s, two Strings, and the `Vec`
        // doubling on the way up. Measured with this fixture: 50,256 kB staged against 36,460 kB
        // streamed = 13,796 kB for 8,192 rows, 1.68 kB per row. The gate asks for 1 kB per row,
        // so a regression to the staged shape is caught and box-to-box noise (the 52 kB named
        // above) is not.
        let per_row_kb: usize = 1;
        assert!(
            staged >= streamed + rows * per_row_kb,
            "staged {staged} kB above its {staged_base} kB base against streamed {streamed} kB \
             above {streamed_base} kB: the difference is {} kB for {rows} rows, under the {} kB/row \
             the staged row's footprint must cost — the streamed load is not measurably cheaper \
             than staging every row",
            staged - streamed,
            per_row_kb
        );

        // The coarse ceiling beside it: the window's own floor is TWO matrix sizes (the
        // vectors are read through the 1 GiB mmap, `db::MMAP_SIZE`, so touching the file's
        // pages costs a second copy of the blobs), plus the reader, SQLite's pages and the
        // allocator — 12 MB measured on this box, 16 MB as the ceiling so a runner's page-cache
        // state is not a red build. A regression that stages rows is caught by the pin above;
        // this one catches a load that loses the matrix entirely.
        let matrix = rows * 768 * 2; // float16 halves; scored as float32
        let ceiling = matrix / 1024 * 2 + (16 << 10);
        assert!(
            streamed <= ceiling,
            "loading {rows} vectors cost {streamed} kB on top of the child's {streamed_base} kB \
             base; the matrix is {} kB and the window's ceiling (file pages through the mmap, \
             SQLite's pages, the allocator) is {ceiling} kB",
            matrix / 1024
        );
        // A measurement pin carries its numbers: the gate line is what a red box is compared to.
        println!(
            "vector-load peak gate: streamed {streamed} kB (base {streamed_base}), staged \
             {staged} kB (base {staged_base}), difference {} kB = {} kB/row, ceiling {ceiling} kB",
            staged - streamed,
            (staged - streamed) / rows
        );
    }
}
