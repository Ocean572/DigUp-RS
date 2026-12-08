# Content dedup / similar-file scan — evaluation (2026-12-06)

The question: the two forks that built dedup territory (rahulsaipandit's "Similar
pictures" scan, githug2024/DigUp-Enhanced's index-time content dedup) — is either
implementation beneficial here, and would it actually make a difference / improve
performance? Review-only round; no code changed. Measurements below are local,
read-only, aggregate-only (the live app index + the bench corpus on this box).

## 1. What the two forks built

### A. rahulsaipandit — "Similar pictures" (scan-first, non-destructive)

Commit `085720f5c2` (2026-11-26) + the fork's own `docs/downstream-fork-changes.md`:

- `digup similar [--threshold 0.9] [-n 200] [--json]` — **read-only** all-pairs
  cosine scan over the image vectors the index already holds (`segments.vec`,
  `kind='image'`). Lists candidate pairs, embeds nothing, writes nothing.
- `digup similar-scan <folders> --index DIR` — indexes chosen folders into a
  **scratch index** (refuses to run without `--index`; the real index is never
  touched), pictures only, storing a 64-bit **dHash taken at four quarter turns**
  in `info.dhash` at index time. A copy = embedding cosine ≥ 0.8 **AND** dHash
  distance ≤ 6 bits at some rotation (the hash runs first — it is cheaper).
- **Complete-linkage grouping**: two sets join only when every cross pair matches,
  so a chain A~B, B~C cannot pull A and C together (their hard-won review fix —
  groups are offered for deletion, a wrong join costs a picture).
- Blank/flat pictures are left out (`isDistinctive`: popcount 8..56).
- Shell window: groups with size/pixels/date/folder, "tick all but the best"
  (most pixels → biggest file → oldest), confirmed "Move to Recycle Bin";
  scratch-folder lifecycle (lock file, leftover sweep, `DIGUP_SIMILAR_TEMP`).

**Their own measured limits (from their changelog — load-bearing for us):**

- **Cosine alone cannot confirm a copy.** Resized copies score 0.987–0.998, but
  two *different* photos taken 3 s apart reached 0.987, and 180°-turned copies
  only reached 0.88–0.93 — the ranges overlap and 180° copies fall below the
  threshold. The dHash separates cleanly: copies ≤ 1 bit, different pictures
  ≥ 12 bits (5° rotations fail at up to 24 bits — a known limit).
- **All-pairs is O(n²): "fine for thousands of pictures, not for hundreds of
  thousands."** Their test set was 96 files (16 photos × 6 variants) → 16
  groups, no wrong joins; thresholds explicitly *not tuned for a real library*.
- The window UI was never opened in a GUI session (their own admission); burst
  shots of one scene are deliberately not joined.

### B. githug2024/DigUp-Enhanced — index-time content dedup (XXH3-128)

Commit `9a6a913af5` (2026-12-05), `Sources/DigUpKit/ContentHash.swift` +
`Tests/DigUpKitTests/ContentDedupTests.swift`, and their CHANGELOG (the design doc —
still marked "Unreleased" on their side):

- Streaming **XXH3-128** (16-byte) content fingerprint, 1–4 MB blocks, cancellable;
  xxHash v0.8.3 vendored via fetch-vendor (BSD-2, blob-SHA-pinned). Same bytes →
  same fingerprint regardless of path/name/metadata.
- Schema (their v5→v6): `content` table (`content_hash BLOB UNIQUE`, `hash_algo`
  `'xxh3-128'|'migrated'`, size, created_at); `files.content_id`; **`segments`
  keyed to content** (the `file` column survives as the "primary path"); two
  indexes. Identical bytes → one content entry + one set of segments — "embedding
  happens once, ever, per content".
- **Migration never reads file contents**: old rows get placeholder `content`
  entries with `hash_algo='migrated'` (hash derived from the file id, unique) —
  the migration is interruptible, re-entrant, cannot fail on one unreadable file;
  auto `.bak` backup first; single transaction + rollback. **Consequence: their
  dedup is forward-only** — existing duplicates consolidate only when files are
  re-hashed/re-indexed, not at migration.
- Scan behavior: `Indexer.sync` hashes "new path + new inode" files; a hit on
  existing content reuses it (`dedup_hits`, no re-embed); idempotent re-scans;
  orphan content cleaned on delete; concurrency converges via the UNIQUE
  constraint + `ON CONFLICT DO NOTHING`; `IndexOptions.dedupEnabled` defaults
  **true**.
- **Search surface**: results are deduped by content **by default**; each hit
  carries an additive `paths: [String]` (all paths of the content, primary
  first); CLI `--show-duplicates` and an MCP `show_duplicates` flag restore the
  old one-row-per-path behavior. Every existing reply field is preserved.
- Tests pin: copies share one content (1 content / 2 paths / 1 vector set); a
  move keeps the content; in-place edits and re-scans behave as before.
- Context: dedup shipped inside a larger fork (directory tree UI, filename
  filter, search profiles, index slices, hf-mirror, zh README). No evidence yet
  of a large-library run; their tests are FakeEmbedder scratch-folder tests.

## 2. Our state today (the seams)

- **No content hash, no dedup anywhere.** Every file row gets its own segments
  and vectors: the live index holds 173,225 rows → **486,611 vector segments**
  (frame 174,191 · image 136,177 · page 84,798 · audio 45,380 · chunk 29,597 ·
  page_image 16,468). Kinds: image 136,109 (313.8 GiB) · video 27,054 (506.9
  GiB) · pdf 4,756 · doc 4,484 · audio 85 · screenshot 68.
- **The searcher loads every vector** (`searcher.rs`: `SELECT s.id, s.file,
  s.modality, s.vec ...` over all segments) — brute force. Any vector reduction
  is a proportional search-speed win, and it shrinks the z-gate pool too.
- **Schema v7** (`schema.rs`: files/segments/anchors/counters/segcounters/dirs/
  meta) — no content table; dedup would be a **v8** (the v6→v7 portable-anchor
  migration is the precedent shape).
- **Dependencies**: `sha2` is already a workspace dep (runtime + native tests) —
  a content-hash seam needs **no new dependency**. XXH3 would (not proposed).
  dHash needs no dependency: `RgbImage::load` (native/image.rs) + ~100 lines.
- **Parity law**: the cross-engine dumps canonicalize `info` JSON; a new `info`
  key (like `taken_at`/`taken_from` before it) must be canon-dropped or gated —
  their scratch-mode-only `pictureHashes` flag is the clean precedent (the real
  index never gains the key).
- We already ship **find-like** (`digup find <photo>`, REST `/find-like`, MCP
  tool) — single-reference similarity. Their `similar` pairs mode is the batch
  version; `similar-scan` is the copy-detection version.

## 3. Measurements on the real corpus (the live app index — one personal Nextcloud files root, ~1.5 TiB on a 2 TB HDD; aggregate numbers only)

Prefilter from the index itself (no HDD reads):

- **Hardlinks: 0** — every duplicate would be a full copy (inode groups = 0).
- **Size groups**: 15,222 size-groups hold >1 member; 35,661 of 172,556 done rows
  (20.7%) sit in them; the ceiling if every size match were a content dup is
  20,439 redundant rows (11.8%). Size collisions (same size, different bytes —
  common for small files) make the true rate lower; hash verification below.
- **Where the candidates are** (rows in multi-member size groups): image 20,581
  rows / 9,714 distinct sizes / 37 GiB · **video 11,502 rows / 4,685 sizes /
  104 GiB** · doc 1,899 · pdf 1,666 · screenshot 12 · audio 1. Video carries
  ~74% of the candidate byte mass — and each video is the most expensive file to
  embed (~6.4 frame vectors + audio each).
- **Index DB shape**: index.sqlite = 1,569 MiB, of which ~713 MiB (45%) is f16
  vector blobs (486,611 × 1,536 B); FTS holds 304,087 rows. A content-dedup win
  applies to both the vector share and the FTS rows of duplicated text.

Hash verification (two tiers, since the size cap matters — video candidates run
large):

- **Tier A — full sha256**: a random sample of candidate size-groups whose members
  are all ≤ 128 MiB (2,500 pair-groups + 1,500 triple+-groups, seed 20261206) →
  exact-dup rate among candidates, by kind, extrapolated over the small tier.
- **Tier B — census of the oversized tail**: ALL candidate rows > 128 MiB (127
  rows / 54 GiB) fingerprinted via size + first-4-MiB + last-4-MiB sha256 proxy
  (a 100 % census, no extrapolation; the proxy can in principle over-merge two
  same-size files with identical heads and tails — noted, not observed).
- **Part 2 — dHash near-dups**: 2,000 randomly sampled `kind='image'` rows,
  64-bit dHash at 4 quarter turns (full-image rotation, 9×8 BILINEAR resize),
  distinctive filter popcount 8..56, near-dup = min Hamming over the **4×4
  rotation cross-pairs** ≤ 6 ("at some rotation" — validated: rot-90/rot-180
  copies measured 0 bits, resized copy 1 bit, different pictures 22 bits on a
  synthetic check; the fork's own separation was copies ≤ 1 / different ≥ 12).

**Results (2026-12-06, measured on this box, seed 20261206):**

- **Tier A — exact duplicates (full sha256, 9,827 files hashed, 0 skipped):**
  **50.3% of candidate rows are exact content duplicates** (4,939 redundant files
  in 3,390 clusters). By kind — share of sampled candidate files that are members
  of an exact-dup cluster: **video 94.8%** (3,332/3,513) · **pdf 88.8%** ·
  **doc 84.2%** · **image 77.8%** (4,118/5,296). Size collisions were the weak
  signal: half of same-size candidates are truly identical bytes.
- **Tier B — oversized census (127 rows > 128 MiB, 54 GiB):** 49 dup clusters,
  **72 redundant rows (56.7%)** — the expensive tail behaves like the rest.
- **Extrapolation: ~17,931 redundant rows of 172,556 done = 10.4% of the live
  index is exact content duplicates** (small tier 35,534 × 50.3% = 17,859 +
  Tier-B census 72). Approximate per-kind split of the redundant rows (cluster
  sizes assumed like the sample's): image ~9.5k · video ~6.5k · doc+pdf ~1.8k.
- **Part 2 — near-dups (dHash ≤ 6 at some rotation, 1,914 distinctive images of
  a 2,000 random sample; 1,936 decoded, 64 unreadable):** 1,085 near-dup pairs;
  **317 files (16.6%) sit in ≥ 1 near pair** — an upper bound (chaining), and it
  includes exact dups. Reading together with Tier A: exact dups ≈ 10% of rows,
  near-dup-flagged images ≈ 17% → roughly **6–7% of images are similar-but-not-
  identical** (resaves, turns, edits) that no content hash can ever catch. That
  gap is exactly what option A's scan addresses.
- **Part 3 — result flooding on real queries (2026-12-06, live index, read-only):**
  the question B0 actually answers is "do *search results* stack copies", which is a
  different measurement from index-wide dup rates. 14 representative queries derived
  from the corpus's own filename tokens (family, christmas, birthday party, summer,
  roxie, beach, friends, easter, blue dog, trip, lecture notes, exam review, sunset
  beach, flowers — no stored query history exists to replay); each took its top-20
  hits, sha256-hashed those specific files (248 unique; 17 skipped, mostly oversized
  videos — the rate is very slightly undercounted), and counted hits whose content
  duplicates another hit **in the same result set**:
  - **Overall: 52/280 = 18.6% of top-20 hits are exact duplicates** of another hit in
    the same result; **11 of 14** queries had ≥ 1 duplicate.
  - **It is NOT the photos.** Photo-heavy queries flood at 0–15% (christmas 0/20, blue
    dog 0/20, easter 3/20, roxie 0/20). The flood is concentrated in **duplicate
    videos** (beach 14/20 = 70%, summer 6/20, birthday party 3/20) and **duplicate
    lecture docs/PDFs** (lecture notes 6/20, exam review 2/20).
  - Reading: B0's `paths[]` grouping pays off most on video/lecture searches; for
    photos it fires only on queries that happen to hit duplicated subjects. Moderate,
    situational benefit — consistent with the user's decision to build B0 anyway (the
    clustering UX is what they want, and the video/lecture flood is real).

## 4. Analysis

### Option A — port the similar-scan (read-only verb + scratch mode)

**Benefit: UX, not performance.** It gives users the find-and-clean-copies tool
two fork authors judged worth building, and it answers the #102-adjacent demand
the review flagged as the top community gap (§5.1 of the upstream review). It
does not speed up indexing or search; it helps indirectly (a cleaned library is
a smaller index).

**Cost: low, and parity-safe.**

- Their SQL shape (`segments.vec JOIN files`) runs as-is on our v7 store (paths
  via the v7 absolute-path assembly).
- dHash in Rust: grayscale + 9×8 cell averages + 4 rotations over `RgbImage`
  (~100–150 lines); complete-linkage union-find (~60 lines); the distinctiveness
  filter and hash-before-cosine ordering adopt verbatim (their measured fixes).
- Parity: scratch-mode-only hashing (their `pictureHashes` gate) keeps the real
  index byte-identical → no canon work, no gate churn.
- **Scale fix required (our improvement over theirs)**: O(n²) all-pairs dies at
  our 136K images. The concrete shape: **pigeonhole block bucketing** — for
  Hamming ≤ 6, splitting the 64-bit hash into 7 blocks guarantees two copies
  share at least one identical block, so bucket by (rotation, block, value),
  full-popcount only inside buckets, cosine-verify only survivors; rayon over
  buckets. Exact-duplicate pairs (distance 0) additionally bucket for free by
  the full hash. Their own doc concedes the naive shape "is not for hundreds of
  thousands" — ours must be.
- Rotation limit (5° fails) inherits from dHash — same known limit, stated.

### Option B — index-time content dedup (the performance lever)

**Benefit: real, proportional to the exact-dup rate** (measurement §3 decides):

- **Indexing**: embedding is the bottleneck (~1.4 files/s on the 1070; hashing
  is ~0.5–1 GB/s). Duplicate bytes skip embedding entirely → wall time falls by
  roughly `dup_rate × embed_share`. Videos carry the most weight per file (~7
  vectors + the most expensive decode/embed each): 27,054 videos → 174,191 frame
  vectors alone.
- **The one-time rehash pass** (what makes B pay for an EXISTING library — their
  forward-only migration would not): this corpus is ~843 GiB (images 313.8 +
  videos 506.9 + docs/pdf ~22); a full rehash at HDD sequential speeds is
  roughly **47–94 minutes once**, after which every duplicate in the library is
  consolidated. At the MEASURED 10.4% dup rate that is ~17.9k files whose
  embeddings are never computed — ≈ 3.6 h of indexing time per full pass at the
  measured 1.4 files/s mixed rate (weighted heavier: video candidates are 94.8%
  dups and videos embed slowest), plus every future re-scan.
- **Search**: the brute-force scan reads every segment vector — fewer unique
  vectors is a proportional scan speedup; the z-pool shrinks with it.
- **Storage**: 486,611 vectors × 1,536 B ≈ 713 MiB of the 1,569 MiB index DB
  (45%); the dup share of that is saved (and the FTS rows of duplicated text
  with it — 304,087 FTS rows today).
- **Result quality**: no duplicate flood (top-10 all the same photo); cleaner
  modality means; result diversity improves — the quiet win users feel first.
  Their `paths: [String]` + default content-dedup + `--show-duplicates` opt-out
  is the right surface shape (additive, backward-compatible).

**Cost: the deep law surgery.** This is not an additive feature:

- **Schema v8**: `content` table + `files.content_id` + segments keyed to
  content; the v7→v8 migration must keep existing indexes opening/reading/
  searching unchanged (the v6→v7 precedent, but wider). Their placeholder-migration
  trick (hash derived from file id, `hash_algo='migrated'`) is the safe shape:
  migration reads zero file bytes, is interruptible, re-entrant, rollback-able.
- **Counters + triggers**: files/searchable/vectors semantics split (rows vs
  contents); the 8 counter triggers, `rebuildCounters`/`countersAreConsistent`,
  and the estimate verb's cost forecast all change shape.
- **The z law moves**: modality means are computed over the pool's rows; dedup
  changes pool composition → **every z shifts** → the 2.0σ gate's behavior
  changes → every measured z pin and the "fewer strong hits on tiny corpora"
  law need re-measurement. This is measured-law territory, not a refactor.
- **Reconcile laws**: move/rename (content kept), in-place edit (content_id
  changes → re-embed), prune (content with zero rows dropped), hardlinks (zero
  in our corpus today, but the law must be right), and the `sync_gated`
  snapshot gate's interaction with content identity.
- **Parity gates diverge**: the Swift reference has no dedup → the twin gate,
  reference-vector fixtures and index dumps need a dedup-off switch or a re-pin
  plan; the contract suite's count pins (test_index_contract / test_api /
  test_jobs / test_mcp) all move.
- **Effort**: a multi-week engine round touching the deepest laws in the repo —
  the kind of change the AGENTS.md engine discipline exists for. Not a
  server-convenience edit.

**Staging path (the way to get the win without the surgery all at once):**

- **B0 — hash column + result-level dedup (no z disturbance).** Schema v8 adds a
  `content_hash` column to `files` (additive migration, placeholder rows for old
  data in their shape). The indexer hashes new/changed files; when a hash matches
  an already-embedded twin, the new row **copies the twin's vectors** (byte-identical
  — embedding time saved, pool unchanged, counters unchanged, the row stays
  searchable) instead of re-embedding. Search groups hits by content hash and
  answers `paths[]` per content + `--show-duplicates` (their surface shape).
  **Every vector stays in the pool → no z shift, no parity divergence in scores,
  no counter re-pin.** Wins: indexing time (dup bytes never embedded), result
  diversity, and the hash infrastructure B1 needs. An optional one-time rehash
  pass (~47–94 min on this corpus) retrofits the existing library.
- **B1 — shared content (the space/scan win, later).** The `content` table +
  content-keyed segments turn copied vectors into shared ones: storage and the
  search scan shrink by the dup share — and **the z pool moves**, so B1 is its
  own measured round with the re-pin plan. Only worth it if B0's numbers (and
  the community pull) justify the law surgery.

## 5. Recommendation (decided on the measured numbers)

The decision rule set before measuring: **≥ ~10% exact-dup rate → both (A first,
then B as its own round); < ~5% → A only.** Measured: **10.4%** — the top branch
fires, and two secondary numbers push the same way:

1. **A (similar-scan port) ships first.** It is cheap, parity-safe (scratch-mode
   hashing never touches the real index), and it is the ONLY tool that reaches the
   **~6–7% similar-but-not-identical image population** (16.6% near-dup-flagged
   vs ~10% exact) — resaves, quarter-turns, edits — which content hashing can
   never catch. It answers the top community gap (§5.1 of the review) with both
   forks' measured fixes adopted (complete linkage, distinctiveness filter,
   hash-before-cosine) and one fix of ours (pigeonhole block bucketing for the
   136K-image scale, where their all-pairs O(n²) dies — their own doc concedes
   it).
2. **B0 (hash column + twin-vector copy + result-level `paths[]` dedup) is the
   next round, and the numbers pay for it:** ~17.9k rows (10.4%) would skip
   embedding entirely — ≈ 3.6 h per full index pass at the measured 1.4 files/s
   mixed rate, weighted heavier than that because **94.8% of video candidates are
   dups and videos are the slowest type to embed**; plus result diversity (no
   10%-duplicate-flood top-10); plus the hash infrastructure B1 needs. B0 is
   additive-schema + indexer-hook work with **no z shift, no counter re-pin, no
   parity divergence** (every vector stays in the pool). The one-time rehash pass
   to retrofit the existing library is ~47–94 min of HDD reads, once.
3. **B1 (shared content / content-keyed segments) stays deferred** until B0's
   measured numbers and community pull justify it: its wins are real but
   bounded (~10% fewer unique vectors ≈ ~75 MiB of the 713 MiB blob share + a
   proportional scan speedup), and its cost is the z-pool re-pin + parity-gate
   divergence — measured-law surgery that must be its own round.
   **Update (2026-12-07): B1 is REJECTED, not deferred** — user decision: the
   z-pool surgery is a bad idea and the item is off the table permanently. B0
   (shipped, v0.9.5 `1eed54d`) covers the measured win; A (deferred to a future
   round) covers the near-dup population. See `dedup-A-B0-design-2026-12.md`
   status + PART R.
4. **The optional one-time rehash pass** (both forks lack it; theirs is
   forward-only) becomes a small standalone verb if B0 lands: hash every row
   once, consolidate, done.

Either way, our version improves on both forks: bucketed scan (scale), complete
linkage + distinctiveness filter (their measured fixes), rotation handling stated
honestly (5° rotations remain undetected — inherited dHash limit), and for B:
sha2 (already a workspace dep — no new dependency), their placeholder-migration
shape (zero file reads, interruptible, rollback-able), and the v7-migration +
counter/z re-pin discipline this repo requires.

**Decision update (2026-12-06, post-flood-measurement):** the Part-3 flooding
numbers refined the picture — result flooding is real (18.6% of top-20 hits) but
video/lecture-driven, not photo-driven. The user committed to **B0** for its
clustering UX (`paths[]` reveal-on-click) anyway; **decision #4 settled as Option A:
schema v8, forward-only, write-time commit** (the repo's schema law is
old-index-opens-on-new-build, never the reverse — `ARCHITECTURE_MAP.md:96-98`;
protocol backwards-compat is the additive-only mantra B0 honors via `paths[]`).
Design + settled resolutions: `dedup-A-B0-design-2026-12.md` §B0.8.

## 6. Housekeeping

- No code changes this round. The measurement script is local
  (`/tmp/opencode/dedup-measure.py`), read-only against the index and the corpus;
  only aggregate numbers are recorded here (no paths, no listings).
- The fork code quoted here is public (MIT), read via the GitHub API for review.