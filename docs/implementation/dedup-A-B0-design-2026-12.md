# Dedup Options A & B0 — nitty-gritty design for review (2026-12-06)

Companion to `dedup-eval-2026-12.md` (the measured evaluation). This doc specifies the
two options under consideration at implementation granularity so a reviewer can check
every seam against the code. **No code is written yet.**

**Status (2026-12-06):** B0 is **committed** for implementation. Decision #4 (schema
stamp) is settled — **Option A: bump to v8, forward-only, write-time commit** — and the
review optimizations are folded in. See **B0.8 (Resolutions)**; Parts A/B0 bodies below
carry the settled decisions inline.

**Status update (2026-12-07):** **B0 is SHIPPED** (v0.9.5, commit `1eed54d`, PR #40):
schema v8 `content_hash`, twin-copy at index time, `paths[]` grouping, `show_duplicates`
opt-out, `rehash` verb. **B1 is REJECTED permanently** (z-pool surgery; off the table —
see `dedup-eval-2026-12.md`). **A is DEFERRED to a future round** (user decision
2026-12-07: not building today; the spec below stands, re-verify the cited seams against
the tree before any future start). The active piece is the **B0 UI round** — the copies
surface in the preview, all fronts — recorded in **PART R** below, together with the
community research (PhotoPrism / Immich / community tools) that shaped it.

**Reading key.** Every claim is tagged:

- **[V]** = verified against the current tree, with `file:line`. A reviewer can open it.
- **[P]** = proposed design decision. Not yet in the code; a reviewer is invited to
  challenge it.
- **[RISK]** = an honest known-limitation or a place this design could go wrong.

Baseline facts the whole design rests on: `SCHEMA_VERSION = 7` **[V]**
`crates/core/src/index_store.rs:23`; vectors are 768 × float16, L2-normalized,
little-endian u16 per component, 1,536 B/blob **[V]** `crates/core/src/vectors.rs:10,18`;
the engine is a thin JSON-lines binary every front drives **[V]**
`docs/ARCHITECTURE_MAP.md` "the one fact that matters most".

---

# PART A — the similar-scan port (read-only copy detection)

## A.0 What the user gets

A new verb, `digup similar`, that finds **groups of pictures that are copies of each
other** (resaves, quarter-turns, re-encodes) across the already-indexed library, plus
a shell window that lists the groups and offers to recycle all-but-the-best. Two modes
(the fork's split, kept):

1. **In-index scan** (`digup similar [--threshold 0.8] [--bits 6] [-n 200] [--json]`):
   read-only over the live index's image vectors + stored dHash. Writes nothing.
2. **Scratch scan** (`digup similar-scan <folders> --index DIR`): indexes chosen folders
   into a throwaway index (refuses to run without `--index`), storing dHash at index
   time, then scans. The real index is never touched. **[P]** — adopted from the fork.

The defining rule, adopted verbatim from the fork's measured finding: **a copy is
embedding cosine ≥ threshold AND dHash distance ≤ `bits` at some rotation.** Cosine
alone cannot confirm a copy (their measurement: two different photos 3 s apart reached
0.987 cosine; 180°-turned copies only reached 0.88–0.93), so the hash is the decider
and cosine only corroborates. **[V — fork's `docs/downstream-fork-changes.md`]**

## A.1 The dHash algorithm, bit-exact

**[P, validated synthetically on this box]** — this is the exact procedure, and it is
the one that reproduces the fork's separation (copies ≤ 1 bit, different pictures ≥ 12):

```
dhash4(path) -> [u64; 4]:
  im = decode(path) -> grayscale L            # RgbImage::load [V crates/native/src/image.rs:129]
  if im.width < 8 or im.height < 8: return None
  for angle in {0, 90, 180, 270}:
      r  = (angle == 0) ? im : im.rotate(angle, expand=True)   # full-image rotation
      g  = r.resize(9 wide × 8 tall, BILINEAR)                 # 72 pixels
      bits = 0
      for y in 0..8:                                            # 8 rows
          for x in 0..8:                                       # 8 comparisons/row
              left  = g[y][x]
              right = g[y][x+1]
              bits = (bits << 1) | (left > right ? 1 : 0)      # 64 bits total
      hashes[angle_index] = bits
  return hashes
```

- **Rotation is of the FULL image, then resize.** Recomputing bits from a rotated
  9×8 grid yields 56-bit hashes (the bug found in the first measurement script) — do
  NOT do that. Rotate → resize → compare. **[RISK→mitigated: validated]**
- **Comparison is the 4×4 cross-min, not element-wise.** Two pictures are a copy iff
  `min over (i,j) in 4×4 of hamming(hashesA[i], hashesB[j]) ≤ bits`. Element-wise
  `hashesA[k] vs hashesB[k]` compares the wrong rotation pair (measured: a rot-90 copy
  scored 23 element-wise, 0 with the cross-min). **[V — synthetic check this round]**
- Synthetic validation numbers (this box): rot-90 copy → 0 bits, rot-180 copy → 0,
  resized copy → 1, different random pictures → 22. Matches the fork's ≤ 1 / ≥ 12.

**Distinctiveness filter** (fork's `isDistinctive`, adopted): a picture is skippable iff
`popcount(hashes[0])` is outside `8..=56` — blank/flat pictures hash to degenerate
values and would chain everything to everything. **[V — fork]**

## A.2 Scale fix: pigeonhole block bucketing (our improvement)

The fork's all-pairs scan is O(n²) and their own doc concedes it "is not for hundreds of
thousands." Our library has 136,109 images **[V — live index]**, so the port must not be
all-pairs. The construction:

- For Hamming distance ≤ k over 64 bits, split the hash into **k+1 blocks**. Two hashes
  within distance k must share at least one identical block (pigeonhole: if every block
  differed, there would be ≥ k+1 > k differing blocks). For k = 6 → **7 blocks**
  (64 = 9×6 + 10, so block widths 9,9,9,9,9,9,10).
- Bucket every picture's 4 rotation-hashes by `(rotation, block_index, block_value)`.
  A copy pair collides in ≥ 1 bucket (for the rotation pair that matches).
- Only for pictures that collide in a bucket do the full 4×4 popcount verification, and
  only survivors go to the cosine corroboration step.
- rayon over buckets; exact-duplicate pairs (distance 0) additionally bucket for free by
  the full 64-bit hash.

Complexity: O(n · 4 · 7) bucketing + verification proportional to actual near-dup
volume, not n². **[P]**

## A.3 Complete-linkage grouping (the fork's hard-won fix, adopted)

Groups are offered for deletion, so a wrong join costs a picture. Two sets join only
when **every cross pair** matches (complete linkage), so a chain A~B, B~C cannot pull A
and C together. Implementation: agglomerative complete-linkage over the verified copy
pairs (or union-find with a cross-pair check before merge). **[V — fork's review fix;
P — our Rust shape]**

## A.4 Engine seams — where the code goes

The engine is the only place that may compute or score **[V ARCHITECTURE_MAP]**. The
verb rides the existing JSON-lines op contract:

- **Op fields**: `op_fields(name)` builds `{"op": name, …}` **[V
  `crates/server/src/service.rs:68`]**. A new op `"similar_scan"` follows the
  `find_similar` handler's shape **[V `crates/services/src/search_service.rs:962`]**.
- **Engine-side handler**: a new arm in the `search_service.rs` op match, next to
  `find_similar`. It reads image vectors + stored dHash from the store, runs the bucket
  + linkage, and replies `{"groups": [...], "ms": {...}}` **[P]**.
- **CLI arm**: `match command` in `crates/cli/src/main.rs:132` gains
  `Some("similar") => similar(&args)` next to `Some("find") => find(&args)`
  **[V `crates/cli/src/main.rs:165`]**.
- **Scratch mode**: `similar-scan <folders> --index DIR` builds a temp index (the fork
  refuses to run without `--index`; lifecycle lock + leftover sweep + `DIGUP_SIMILAR_TEMP`
  adopted). The dHash is stored in the scratch index's `info` JSON only — **the real
  index never gains the key**, which is what keeps parity safe (A.6). **[V — fork's
  `pictureHashes` gate; P — our flag name]**

## A.5 Surfaces (all three fronts + shell, same round — the Faces law)

Every People-tab-style update lands on every front in the same round **[V AGENTS.md
"Faces UI law"]**. So the similar-scan ships on:

- **Shell** (the Tauri app the user tests): a `similar.rs` in `shell/src-tauri/src/`
  (the fork's shape, 210 lines there) + `shell/ui/similar.{html,css,js}` + a capability
  entry **[V — fork's file layout; P — ours]**.
- **Server UI** (Lit, `server/ui/**`): a panel. **Law:** the round-7 "panel NEVER
  scrolls" pin is bundle-wide — a new panel carries NO scroller and NO height cap,
  overflow-x: clip only, page scroll for long content **[V AGENTS.md]**.
- **REST**: `POST /api/v1/similar` in `crates/server/src/main.rs` (route table near
  `:3725`), a validator in `validate.rs` (the `find_like` validator at `:486` is the
  template), and a service method in `service.rs` (the `find_like` at `:254` is the
  template). **[P]**
- **MCP**: a `similar` tool in the three MCP surfaces — `crates/services/src/mcp.rs`
  (tool list `:134`), `crates/server/src/mcp.rs` (`:200`), `crates/cli/src/mcp.rs`
  (`:221`) — all of which already enumerate `find_like`. **[V]**

**Privacy law:** the REST surface keeps paths out of the API (the client sends a minted
`media_id`/folder handle; the server resolves it) **[V `service.rs:101` the
`find_similar` law]**. A folder-scoped similar-scan must ride the same handle law, not
raw paths, if it is exposed over REST.

## A.6 Parity safety

- **Read-only in-index mode writes nothing** → no index bytes change → no parity gate
  moves. **[P]**
- **Scratch mode stores dHash only in the scratch index's `info`.** The real index never
  gains the key. The parity dumps canonicalize `info` JSON and already drop/canon keys
  (the `taken_at`/`taken_from` precedent) **[V `crates/runtime/tests/index.rs` canon
  drops]**, so even a stray key would be canon-handled — but the scratch-only gate means
  there is nothing to handle. **[P]**
- The cross-engine twin gate and reference-vector fixtures are untouched (no new vectors,
  no score change). **[P]**

## A.7 Test plan

- **Unit (Rust)**: dHash of a synthetic rotated copy ≤ `bits`; of a different picture
  ≥ 12 (the synthetic check, pinned); distinctiveness filter drops flat images;
  pigeonhole bucketing finds every planted near-dup at distance ≤ 6 and no false bucket
  at distance > 6; complete linkage refuses to join a chain.
- **Suite (contract, in-container)**: a `similar` scenario on the suite corpus with
  planted copies (resize + rotate + re-encode) → groups found; zero-skip invariant
  holds. **[V — suite law: every SKIPPED line is a FAIL]**
- **Front**: the Lit panel pin (no scroller) + the shell window's group rendering.

## A.8 Honest limits (inherited, stated)

- **Small-angle rotations fail** (5° ≈ up to 24 bits) — inherited dHash limit. **[V —
  fork]**
- **Burst shots of one scene are not joined** (deliberate — they are not copies).
  **[V — fork]**
- Thresholds (cosine 0.8, bits 6) are the fork's untuned-on-real-libraries values; our
  16.6% near-dup measurement gives a real-library sanity check but the thresholds should
  be re-tuned on a sample before defaulting. **[RISK]**
- The window UI was never exercised in a GUI session by the fork; ours must be. **[RISK]**

---

# PART B0 — content-hash dedup (index-time, no z disturbance)

B0 is the **staged** version of content dedup: it captures the indexing-time and
result-quality wins **without moving the z law, the counters, or the parity gates.** The
deep variant (shared content-keyed segments, B1) is explicitly out of scope here — it is
the part that moves z and is deferred to its own measured round (see eval §5.3).

## B0.0 What the user gets

- Files with identical bytes are **embedded once**: a new/changed file whose bytes match
  an already-indexed file **copies that twin's vectors instead of re-embedding** (the
  expensive part is the embedding computation, not the storage).
- Search results are **grouped by content**: a hit carries an additive `paths: [String]`
  (all paths of that content, primary first), so the top-10 is not a flood of the same
  photo. `--show-duplicates` (CLI) / `show_duplicates` (MCP) restores one-row-per-path.
  **[V — fork's surface shape, adopted]**

## B0.1 Schema v8 migration — additive column only

**[P]** The migration is a single additive `ALTER`, NOT a table rebuild (this differs
from the v6→v7 rebuild precedent, and is safe precisely because nothing moves):

```sql
ALTER TABLE files ADD COLUMN content_hash BLOB;      -- 32-byte sha256, NULL = not yet hashed
CREATE INDEX IF NOT EXISTS files_content_hash ON files(content_hash)
  WHERE content_hash IS NOT NULL;                    -- PARTIAL index: tiny until the rehash
                                                      -- fills it; twin lookups only scan real hashes
PRAGMA user_version = 8;
```

The partial index is a settled optimization (B0.8 #2): before the rehash pass, nearly
every row is NULL, and a full index would carry ~173k NULL entries for no benefit.

Why this is safe (each checked against the tree):

- **Trigger-safe.** The 8 counter triggers reference `kind, state, info, path, bucket`
  — never a new column **[V `crates/core/src/schema.rs:83-147`]**. `files_au_state`
  fires `AFTER UPDATE OF kind, state, info`; a `content_hash` update does not fire it.
  `files_au_path` fires on `path, bucket`. So adding the column cannot desync counters.
- **No data movement.** `ALTER TABLE ADD COLUMN` is a schema change; existing rows read
  `content_hash = NULL`. No copy, no rowid churn, no counter re-key.
- **Interruptible / re-entrant.** One ALTER + one `CREATE INDEX IF NOT EXISTS`; a crash
  mid-migration re-runs cleanly (the `IF NOT EXISTS` precedent **[V
  `schema.rs:230`]**). Old rows stay NULL until the rehash pass fills them.
- **Migration entry point — write-time commit (settled, B0.8 #1).** The v7→v8 conversion
  does **not** run on open. A v7 store opens as a verbatim v7 read (StoreMode::V7, no
  column); the `ALTER` + partial index + `user_version = 8` stamp run **only when the
  store is actually written** — an index job or the rehash pass — exactly like the v6→v7
  "migration verb" precedent **[V `index_store.rs:603-607` the v6 verbatim-read arm]**.
  Consequence: upgrading the binary and searching read-only keeps the store at v7 (an old
  build still opens it); the point of no return is the user's own action (running the
  rehash or an index job). The searcher and every row projection handle the column's
  presence **per store mode** (a not-yet-migrated v7 store has no `content_hash`).
- **Alternative considered:** a separate `content` table (the fork's / B1's shape).
  Rejected for B0 because it forces segment re-keying (the z-moving surgery); the column
  is the minimal additive step. **[P]**

**Hash choice:** sha256 (32 B), already a workspace dep **[V `Cargo.toml:94`, used by
`crates/runtime/Cargo.toml:16`]** — **no new dependency.** The fork used XXH3-128 (16 B,
vendored C); we do not add a dep. sha256 streaming at 4 MB blocks ≈ 0.5–1 GB/s.
**[P]** Collision risk is nil for this purpose.

## B0.2 Hash computation + twin-copy seam (the indexer)

The interception happens **before the file is sent to the embed worker**, so duplicate
bytes never reach the model:

- **Seam:** the indexer's prepare/run path. `commit` (**[V `crates/runtime/src/indexer.rs:1421`]** )
  dispatches per payload (Images/Pdf/Doc/Audio/Video/Code) and calls `add_segment` at
  ~10 sites; `sync_gated` (**[V `indexer.rs:412`]** ) is the gated-sync entry; the run
  loop batches → worker `embed_images` → commit (**[V `indexer.rs:1575-1578`]**).
  **[P]** B0 inserts a step: before a file joins an embed batch, compute its sha256; if
  `SELECT id FROM files WHERE content_hash = ? AND state='done' AND id != ?` finds a
  twin, copy that twin's segments and mark the file `done` — skip the batch.
- **Correction (2026-12-07, measured at the v0.9.5 release gate):** the implementation
  first extended this seam with QUEUE-INTERNAL deferral (duplicates inside one run's
  queue held back for a post-pipeline resolve pass). The ⑩ suite
  (`cross_engine_index_build`, ffmpeg 4.4.2 + models — the gate this box self-skips)
  caught it on its first run: the event stream is pinned byte-for-byte — one event per
  file, engine order, the pipeline's own state and note — and a deferred copy can never
  honor it. A copied twin's note (`content twin of #N`) is not what the pipeline
  answered; worse, a copy whose first occurrence FAILED has no honest event at all —
  it stayed pending silently (no event, the run's `done` counter never reaching
  `total`, the row re-queued and re-hashed every run forever; the ⑩ corpus carries
  three byte-identical empty files, which is exactly where the 50-vs-48 event count
  came from). **The seam is the STORE only**, as this section always said: a fresh
  index has no committed twin, so the first run of an index is the pipeline's exactly
  (parity-safe by construction); the cross-run twins — the re-index cost that actually
  lives — are what the seam saves. Regression pin:
  `a_duplicate_of_a_failed_file_fails_with_its_own_event_and_the_index_settles`.
- **The copy method** (new, `index_store.rs`), e.g. `copy_content_segments(from, to)`:

  ```sql
  -- content segments only (kind != 'name'), vec blobs included:
  INSERT INTO segments(file, kind, modality, loc, loc_end, excerpt, vec)
  SELECT :to, kind, modality, loc, loc_end, excerpt, vec
  FROM segments WHERE file = :from AND kind != 'name';
  -- then remap FTS: for each new segment id, copy its FTS row from the old one:
  INSERT INTO fts(rowid, name, body, original)
  SELECT :new_seg_id, name, body, original FROM fts WHERE rowid = :old_seg_id;
  ```

- **The name segment is NOT copied.** Every file's name row is path-derived and created
  by `add_name_row(file, path)` at insert/move time **[V `index_store.rs:2058`, called
  at `:1315, :1337`]**; the content triggers exclude `kind='name'` **[V
  `schema.rs:129,111`]**. A twin has a different path, so its name row must be the new
  file's own. B0 copies content segments (Image/Ocr/Page/Frame/Chunk/Audio) only.
  **[P — this is the correctness crux; a reviewer should verify the segment kinds per
  payload handler]**
- **Counters stay consistent for free.** The `seg_ai` trigger fires on each inserted
  segment and bumps `segcounters` **[V `schema.rs:128-133`]** — the copied vectors are
  real rows, so the counters count them exactly as if they were embedded. No re-pin.
  **[P]**
- **Vec blobs are byte-identical to re-embedding.** The engine is deterministic (Rust
  fixed-order sums; the 1–2 ulp Swift noise floor is a Swift-only artifact **[V
  AGENTS.md "Swift's z noise floor"]**), so same bytes → same f16 blob. Copying is
  lossless, not an approximation. **[P]**
- **Re-embed path already exists:** if a twin's content later changes, the file is
  re-hashed (different hash → normal embed) and `delete_segments(file, keeping_name)`
  clears the old rows **[V `index_store.rs:2040`]** — the #116 atomic-swap shape.
  **[P]**

## B0.3 Result-level dedup (`paths[]`) — the search surface

**[P]** Grouping happens **after** ranking and **after** z, so it cannot move a score:

- The searcher already loads every vector and computes z over the pool
  **[V `crates/core/src/searcher.rs:477` load; `:968` pool means]**. B0 adds
  `content_hash` to the per-row projection (or joins it at hit assembly) so each
  `SearchHit` knows its content.
- After the hit set is built, group by `content_hash`; keep the top-scoring hit per
  content as the representative; attach `paths: [String]` (all paths of that content,
  primary first). The representative's `path`/`score`/`z`/`cosine` are unchanged.
- **Additive JSON.** `hit_fields_strong_text` (**[V
  `crates/services/src/search_service.rs:440-485`]** ) gains one optional field
  `"paths": [String]`. Every existing field (`path, kind, segment, segment_id, score,
  modified, size, info, z?, cosine?, keyword_rank?, loc?, loc_end?, focus?, excerpt?`)
  is preserved → backward-compatible for every consumer. **[P]**
- **Opt-out:** `--show-duplicates` (CLI) / `show_duplicates` (MCP) / a REST flag skips
  the grouping and answers one row per path (the fork's shape). **[V — fork; P — ours]**

**Two design decisions — pinned (settled defaults, B0.8 #3; a reviewer may still object):**

1. **`strong` / `meaning` after grouping?** `strong_count` is computed over the hit
   scores **[V `search_service.rs:936`]**. If duplicates collapse, the score list
   changes → `strong` changes. **Pinned: compute `strong` on the deduped set** (honest
   about what the user sees — the representatives are what the UI shows). This is a
   behavior change to call out in the round's notes.
2. **Does grouping change `limit` semantics?** **Pinned: collapse-then-truncate** —
   group first, then take the top `limit` representatives, so a `limit 10` answer always
   shows 10 distinct contents (not 10 rows of 3 copies). Documented in the verb help.

**Correction (2026-12-07, measured at the v0.9.5 gates):** §B0.4's "no parity divergence"
argument covers SCORES — and holds (z, cosine, score move nothing; the pool is byte-identical).
But the ⑩c pinned suite (`search_answers_match_the_engine`) compares ANSWER SHAPES, and the
grouping moves the shape: the pinned bytes were recorded on the Swift twin, which has no
dedup, so a scenario whose hit set includes a byte-identical pair (the corpus's two
`retry.py` copies — s340/s344/s347/s353) answers one representative where the record carries
both copies. The harness now measures the ranking with `show_duplicates: true` — the
pre-B0 shape the record exists in (the eval doc's sanctioned "dedup-off switch" for the
twin gate) — and the grouped default's shape stays pinned where the feature lives: the
contract suite's REST/MCP pins, the core suite's
`search_collapses_identical_content_and_the_numbers_never_move`, and the `content_dedup`
twin pins. The divergence was latent from PR #40's merge: the release run that merged it
died at the ⑨ event-count gate (see §B0.2's correction) BEFORE ⑩c ran, and PR CI carries
no models (⑩c self-skips there).

## B0.4 What does NOT change — and why (the no-degradation argument)

- **z / the 2.0σ gate.** z is computed over the **full vector pool** (every segment's
  vector, including twin copies) **before** result grouping **[V `searcher.rs:968` pool
  means; grouping is post-ranking]**. Twin copies are real rows with real vectors, so
  the pool — modality means, pool mean, deviation — is byte-identical to non-dedup.
  **No z shifts, no gate re-pin.** **[P — this is the whole point of B0 vs B1]**
- **Counters.** Copied segments are real rows; `seg_ai`/`files_*` triggers count them
  exactly **[V `schema.rs` triggers]**. `files`/`searchable`/`vectors` semantics are
  unchanged (rows still exist, vectors still exist). **No counter re-pin.** **[P]**
- **Parity gates (index side).** B0's index content is **byte-identical to what
  non-dedup would produce** (copied vectors == re-embedded vectors, determinism). The
  only schema delta is the additive `content_hash` column, which must be **added to the
  parity dump's drop/canon list** (like `indexed_at`, the `info` canon **[V
  `crates/runtime/tests/index.rs`]** ) so the dumps stay green. **[P — RISK: forget this
  and every index dump goes red]**
- **Parity gates (response side).** Result grouping changes the reply shape, so the
  response-parity pins run with the dedup opt-out (or the new `paths[]` field is added
  to the canon). The fork's law — "every existing reply field is preserved" — is the
  contract. **[P]**

## B0.5 The rehash retrofit pass (what makes B0 pay for an EXISTING library)

Both forks are **forward-only** (their migration never reads file bytes; placeholders are
derived from file id) — so existing duplicates never consolidate **[V — fork's
CHANGELOG]**. B0 adds the missing piece:

- A one-time verb (e.g. `digup rehash` / an index-job step) that computes `content_hash`
  for every row whose hash is NULL, filling the existing library. On this corpus (~843
  GiB) at HDD sequential speed ≈ **47–94 minutes once** **[V — eval §4]**.
- **Full pass, settled (B0.8 #4):** hash **every** NULL row, not just same-size
  group candidates. The size-candidate-only variant would hash ~6× fewer bytes, but it
  leaves unique-size files unhashed — a later same-size duplicate of one of those would
  not group. For a one-time pass, the simple full pass is worth more than the speedup.
- **It does NOT un-embed existing duplicates.** Their vectors already exist; the rehash
  pass only records hashes. What it unlocks:
  - **Result dedup on the existing library** — `paths[]` grouping works immediately on
    the ~10.4% already-duplicated rows (measured) **[V — eval §3]**.
  - **Future twin-copies** — once hashes exist, a re-index/re-sync that re-encounters a
    duplicate copies instead of re-embedding.
- **The existing library's duplicate vectors remain** (storage/scan savings would need
  B1's shared content — deferred). **[RISK — be honest: B0 does NOT shrink the existing
  index's vector count; it shrinks future embedding work and the result set]**

**Indexing-time benefit, stated precisely** (a reviewer will probe this):

- In **steady-state gated sync**, unchanged files are not re-embedded anyway **[V —
  `sync_gated` dir-pair gate]**, so B0's twin-copy saves embedding only for **new or
  changed files that are duplicates** of existing content.
- On a **full re-index** (model bump, index rebuild, the ~1.7M-file bench scenario), the
  ~17.9k duplicate rows (10.4%, measured) skip embedding ≈ **3.6 h saved at the measured
  1.4 files/s**, weighted heavier because video is 94.8% dup and slowest to embed
  **[V — eval §3]**.
- **[RISK]** The "3.6 h/pass" figure is a full-re-index figure, not a steady-state one.
  Do not quote it as a per-day saving.

## B0.6 Test plan

- **Migration**: v7→v8 on a populated store — column added, old rows NULL, counters
  still `countersAreConsistent` **[V `schema.rs:167`]**, an existing index opens/reads/
  searches unchanged (the v7 law, extended).
- **Twin-copy**: two byte-identical files → one content hash, second file's vectors
  byte-equal to the first's (f16 hex compare), name rows distinct, `segcounters`
  consistent, search answers both paths.
- **No-z-shift**: a query's z's are identical with and without a planted duplicate in
  the pool (the key regression pin).
- **Result dedup**: a planted duplicate group collapses to one representative + `paths[]`;
  `--show-duplicates` restores all rows; `strong`/`limit` semantics per the pinned
  decisions.
- **Rehash**: NULL hashes filled; idempotent re-run; interruptible mid-pass.
- **Suite (contract)**: zero-skip; count pins updated for the new column (the suite's
  `test_index_contract`/`test_api`/`test_jobs`/`test_mcp` count pins move **[V — eval
  §4 cost list]**).

## B0.7 Honest risks

- **Twin-copy correctness is the crux.** A wrong twin match (hash collision, or a bug in
  the segment-kind filter) silently gives a file the wrong vectors → wrong results.
  Mitigations: sha256 (no realistic collision), the `kind != 'name'` filter, and the
  byte-equality test pin. **[RISK]**
- **FTS rowid remap** must be exact (new segment ids ← old FTS rows); a miss leaves a
  twin un-findable by keyword. Pinned by a keyword-search test. **[RISK]**
- **The `content_hash` canon-drop is mandatory**; forgetting it reddens every parity
  dump. **[RISK]**
- **B0 does not shrink the existing index** (that is B1). Quote the benefit as
  future-embedding + result-quality, not current-storage. **[RISK]**

## B0.8 Resolutions (settled with the user, 2026-12-06)

The fork-in-the-road decisions and review optimizations, as settled:

1. **Decision #4 → Option A: schema v8, forward-only, write-time commit.** The repo has
   never promised schema *downgrade* compatibility — `ARCHITECTURE_MAP.md:96-98` states
   the law as "a newer-version file refuses to open … so an existing user index opens
   unchanged," i.e. old-index-opens-on-new-build, kept through the whole v1→7 chain, and
   `migrate()`'s version refusal **[V `index_store.rs:593`]** has been policy throughout.
   The backwards-compat mantra that *is* real is the **protocol** one (additive-only,
   `reconnaissance.md` rule 1) — B0 honors it via `paths[]` (every existing hit field
   preserved). v8 matches the v1→7 forward-only precedent; Option B (v7 + `meta` marker)
   would be the first time fighting that pattern and creates "is this v7 store dedup-aware
   or not" ambiguity. **Write-time commit** (B0.1) keeps the point of no return under the
   user's control: read-only search after upgrading stays v7.
2. **Partial index** on `content_hash WHERE content_hash IS NOT NULL` (B0.1) — clean win,
   no downside.
3. **`strong`/`limit` pinned**: dedup-then-truncate, `strong` computed post-dedup (B0.3).
4. **Rehash = full pass** over every NULL row (B0.5) — simplicity over a one-time 6×
   speedup; every file gets a hash so future twins always group.
5. **Fold `content_hash` into the searcher's existing row query** (`searcher.rs:477`
   already joins segments⋈files) — result grouping is then free, no per-hit lookup.
6. **Batch the twin lookups** — the indexer batches files, so one `WHERE content_hash IN
   (…)` query per batch instead of per-file.
7. **Index-time hashing stays simple**: sha256 every new/changed file as-is (~0.5–1 GB/s,
   cheap next to embedding); no size-group gating at write time.

---

# PART R — community research + the harmonized model (added 2026-12-07)

Recorded after the user asked how PhotoPrism / Immich / the community approach duplicate
and similar clustering, and before any B0-UI build. A stays DEFERRED (future round);
this part is the research record + the decisions for the **B0 UI round** (the copies
surface), which is what is active now.

## R.1 PhotoPrism — source-verified (develop branch, 2026-12-07)

PhotoPrism has **three distinct mechanisms**, and the load-bearing finding is that it does
**not** cluster near-copies perceptually — its own docs say so.

| Mechanism | How | What it produces | Source |
|---|---|---|---|
| Exact duplicates | SHA1 + size; per-hash lock while indexing; a file whose hash matches an on-disk twin is recorded in a `duplicates` table and **skipped** (`IndexDuplicate`) — it never becomes a second photo | Dups appear once in search/albums; the `duplicates` table is the list (REST-exposed since Mar 2026) — but **no UI to view/delete them** (issue #1308, ~5 years open; users threaten to switch to Immich over it) | `internal/photoprism/index_mediafile.go` `UserMediaFile`; `internal/entity/duplicate.go`; `index_filehash.go` |
| Stacking (companions, NOT copies) | Metadata-driven grouping of related files of one capture: sidecars (always), same stack name/sequence, same XMP document ID (`StackUUID`), or same time+GPS+camera-serial (`StackMeta`); merged via `photo.Merge()` into one photo with many files | RAW+JPEG+XMP shown as one stack | `index_related.go` `IndexRelated`, `index_mediafile.go` stack queries |
| Perceptual hash | Computed at index time, stored per file | Used **only for sorting** results by visual similarity. Their docs, verbatim: *"it is not yet possible to automatically stack files based on this and that the hash is not 100% precise… This is because it was developed for sorting and not for stacking or finding duplicates."* | docs.photoprism.app developer-guide/perceptual-hashes |

**Lessons for us:** (1) don't auto-join on a perceptual hash alone — theirs is sort-only
because a user experiment with auto-stacking on it reported more false positives than
dedicated tools; our A rule (cosine ≥ 0.8 **AND** dHash ≤ 6 at some rotation,
complete-linkage) is already stricter. (2) Their exact-dup skip **loses the duplicate's
identity** (the `duplicates` table is a dead end) — B0's model is better and already
shipped: rows stay real, vectors stay in the pool, z never moves, `paths[]` preserves
every copy's identity. (3) One UI surface for duplicates, not three — they never built
the view; we should. (4) Companion-stacking (RAW+JPEG → one photo) is a **different
axis** than copies (one capture, many files); it would touch the index model and is
recorded here as a separate future candidate, NOT conflated with copies.

## R.2 Immich — the review-queue model (docs.immich.app/features/duplicates-utility)

- CLIP-embedding duplicate-detection job → a **"Review duplicates"** queue; the user
  keeps/trashes per group. Auto-preselects the keeper (file size in bytes, then EXIF
  count). Trash has a 30-day safety window; metadata from trashed assets syncs to the
  keeper; optional auto-stack of kept assets; tombstones reject re-uploads.
- **Known failure mode (validates our design):** CLIP-only flags **burst shots** —
  "doesn't understand intent". This is exactly our measured 0.987-cosine-different-photos
  case (`dedup-eval-2026-12.md`): semantic similarity without a hash gate merges photos
  that are not copies. Immich has no hash gate; our A does (copies ≤ 1 dHash bit,
  different pictures ≥ 12 bits). Their threshold is a server-side ML setting; re-runs at
  100k scale are slow.
- **Worth borrowing:** the review-queue UX (grouped review, keeper preselect, safe trash)
  and the honesty of "the engine offers, the user decides" — we never auto-delete.

## R.3 Community tools (corroboration)

- **czkawka** — Blake3 exact + perceptual near-dup modes; **digiKam** — Haar-wavelet
  fingerprints; **agross/immich-duplicates** — findimagedupes dHash + a Vue browser with
  a Hamming-distance knob. The community-proven shape is dHash + Hamming threshold — the
  same rule as our A, at a different scale of strictness.

## R.4 The harmonized model (settled with the user, 2026-12-07)

One **"copies" surface** renders both layers; B0 finally gets the UI it shipped without
(`1eed54d` touched no UI code — the "clustering in the preview" is the implicit effect of
the engine sending one representative per content):

- Representative card carries a `+N copies` badge (B0 exact, from `paths[]`) and — when A
  lands — a `~N similar` badge (A near-groups). One component, two layers.
- **Preview picks the best copy to display; the user scrolls through the copies**
  (user decision 2026-12-07). The **open button acts on the copy currently displayed** —
  this is the clean resolution of the open-icon asymmetry: shell opens by path
  (`open_path`/`reveal`, `shell/ui/results.js:46`, Tauri `main.rs:668/:842`); web opens
  by handle only (`#openHit`, `server/ui/src/components/digup-app.js:362` →
  `/api/v1/media/{media_id}/file`), so the server mints a handle for every copy in
  `paths[]` and rides an additive `path_ids[]` field parallel to `paths[]`
  **[P]** — engine shape untouched, pre-B0 consumers see the byte-identical shape,
  same bookkeeping as hits (`HitCache` LRU 1024 vs ~20-hit limit: monitored, not a risk).
- **Best-copy scoring** (user decision 2026-12-07, from a Gemini proposal, reviewed):
  pure metadata rules — highest pixel resolution → lossless/RAW over compressed JPEG →
  largest file size → oldest creation timestamp — tag one copy "Best" in the expanded
  list. Index facts already stored: `size` + `mtime` columns, `info.width`/`info.height`
  for images (**[V]** `crates/runtime/src/indexer.rs:1735-1736`, `schema.rs:36-37`),
  EXIF `taken_at`/`taken_from` (**[V]** `indexer.rs:216-217`). No extra inference, no
  index change. **Two honest corrections **[RISK]**:** (1) B0's copies are
  **byte-identical** (same sha256 → same resolution/format/size), so the rules tie on
  every B0 group — the badge degenerates to a deterministic tie-break (prefer
  `taken_at` → `mtime` → shortest path); the full value of the rules arrives with A's
  near-copies, where they decide "keep the RAW, recycle the re-save". (2) The index
  stores `mtime` + EXIF taken-at, **not** file birth time — "oldest creation timestamp"
  reads as taken_at → mtime, stated as such in the UI copy.
- **Pre-check the rest for cleanup**: the "Best" badge ships with the copies surface;
  the pre-checked cleanup action ships **with A's cleanup round** (trash-move, never
  delete, per-file confirmation, honest per-file errors — PhotoPrism's #1308 lesson is
  that the delete UI is the hard part, and an unchecked pre-check on a byte-identical
  group is harmless today only because no action exists yet).
- **All fronts, same round** (Faces law): server UI (`digup-preview.js` + `digup-big.js`
  for the web) and the shell (`panel.js` `renderPreview`, `shell/ui/panel.js:270-301`)
  ride the SAME shell code on Linux/macOS/Windows at packaging time; the round is not
  done until the app is rebuilt + relaunched on this box (GPU pin pair). New UI carries
  NO scroller and NO height cap (bundle-wide `test_media_ui` pin) — the copy strip uses
  page scroll.

## R.5 The dHash correction (settled, supersedes A.0's "stored dHash")

A.0 said the in-index scan reads "image vectors + **stored dHash**" — contradicted by
A.4/A.6 (the real index never stores dHash; scratch-only, which is what keeps parity
safe). Settled 2026-12-07: **in-index mode computes dHash on the fly at scan time**
(decode each image, hash, compare; read-only, nothing written); **scratch mode stores it
at index time in the scratch index only**. Cosine-only-without-dHash is **not** an
acceptable fallback (fork measured different photos at 0.987 cosine). On-the-fly decode
is proven feasible (`/tmp/opencode/dedup-measure.py` measured 2,000 images this way);
cost over 136K images is decode time on the HDD — a deliberate, cancellable scan tool.

## R.6 What the B0 UI round must not break (checked 2026-12-07)

- Engine/parity: zero impact — `paths[]`/`path_ids[]` are additive server/UI work; no
  schema, no score, no z move (grouping is post-ranking, B0.4).
- Response-shape pins: API.md + contract pins move additively; a new contract scenario
  with planted copies joins the B0 pins (`crates/{core,runtime}/tests/content_dedup.rs`).
- Hit identity: web `hitsById` is keyed by `media_id` (`search-controller.js:140`);
  copies are NOT hits — they live in separate render state, never enter the map.
- `show_duplicates` law (`crates/server/src/service.rs:202-218`) unchanged.
- Privacy: the server reads `paths[]` from the ENGINE's reply and mints handles from it;
  the client never sends paths (the REST law, `service.rs:106`).

---

# Cross-cutting (applies to both)

- **Effort.** A is a self-contained engine verb + 4 surfaces + shell window (days-to-a-
  week; no schema change). B0 is a schema migration + indexer interception + a copy
  method + a search-surface change + a rehash verb + suite re-pins (a focused engine
  round; **[P — estimate, reviewer to challenge]**).
- **Order.** A first (parity-safe, no schema, immediate community value, and it hands
  users the cleanup tool), then B0. B1 stays deferred until B0's measured numbers justify
  the z re-pin. **[V — eval §5]**
- **Git discipline.** No commits/pushes without explicit ask; engine changes are a
  separate tested protocol-compatible task; server work stays additive. **[V AGENTS.md
  §Scope]**
- **Privacy.** Nothing here uploads personal data; the REST surfaces keep paths out of
  the API behind handles **[V `service.rs:101`]**.

---

*Reviewer checklist, condensed:* (1) Is the dHash spec bit-exact and the 4×4 cross-min
right? (2) Does the pigeonhole construction hold for k=6/7 blocks? (3) Is the
`kind != 'name'` twin-copy filter complete for every payload kind? (4) Is the
`content_hash` canon-drop accounted for? (5) ~~Are the `strong`/`limit` grouping
decisions pinned?~~ **Pinned (B0.8 #3).** (6) Is the "3.6 h = full-re-index, not
steady-state" framing honest? **(7) Is the v8 write-time-commit migration shape (B0.1,
B0.8 #1) consistent with the v6 verbatim-read precedent?** *(8) Is the full-pass rehash
(B0.8 #4) the right simplicity-vs-speed trade?*