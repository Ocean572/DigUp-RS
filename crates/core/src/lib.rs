//! digup-core — the DigUp engine core in Rust (ARCHITECTURE_MAP.md §3).
//!
//! Phase 1 scope: the rusqlite storage foundation (`db`, `schema`, `index_store`) reproducing the
//! Swift engine's `index.sqlite` / `code.sqlite` at `user_version = 6` — the connection contract,
//! the FTS5 table + tokenizer, and the v6 counters + 8 triggers. The value model (`model`), text
//! normalization (`search_text`), and the vector format (`vectors`) support it. Crawler, extractors,
//! and search land in later phases.
//!
//! v7 (#195, round ten): the portable layout — `anchors` + anchor-relative `files.path` +
//! `UNIQUE(anchor, path)`, answers assembled at the row edge. A v6 store opens and reads
//! verbatim (`StoreMode::V6`); its first WRITE verb runs the migration (`migrate_portable`).

pub mod charset;
pub mod code;
pub mod code_lookup;
pub mod costs;
pub mod crawler;
pub mod dates;
pub mod db;
pub mod doc;
pub mod estimator;
pub mod extract;
pub mod face_cluster;
pub mod face_store;
/// `pub` on purpose: `digup-services` filters code-search hits through it
/// (`search_service.rs`'s `use digup_core::folder_selection`).
pub mod folder_selection;
pub mod index_store;
pub mod jsonline;
pub mod mail;
pub mod model;
pub mod office;
pub mod options;
pub mod paths;
pub mod rtf;
pub mod rules;
pub mod schema;
pub mod scoring;
pub mod search_text;
pub mod searcher;
pub mod uuid;
pub mod vectors;
pub mod word;
pub mod xmlscan;
/// `pub` on purpose: the core integration test `crates/core/tests/doc.rs` opens a zip through
/// it (an integration test is a separate crate, so `pub(crate)` would not reach it).
pub mod zipfile;

pub use db::{Database, Error, Result, Sql};
pub use index_store::{
    Anchor, Counts, DirSnap, IndexStore, MigrationReport, StoreMode, CODE_FILE, MAIN_FILE,
    SCHEMA_VERSION,
};
pub use model::{Candidate, FileKind, FileRecord, Modality, SegmentKind};
