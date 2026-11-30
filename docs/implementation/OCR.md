# F-A: text recognition (OCR) in the engine

**Specification + measured record, v1 (2026-11-29).** Rides branch `feature/ocr`. The engine's
`ocr` segments were wired and empty on Linux/Windows since the first release: Swift's producer is
Apple Vision (`Extractors+Apple.swift:116-141`) and the portable side says
`OCR.isAvailable = false`, `text(ofImageAt:) = ""` (`Images+Portable.swift:98-103`). This is the
engine's first producer that runs on every platform.

Binding gates below are the build order; a stage is not done until its numbers are measured and
recorded here.

---

## Scope, in the engine's own shape

* **Screenshots only** (`Indexer.swift:420` — `screenshot ? OCR.text(…) : ""`), read at the
  file's **full resolution** (`OCR.text(ofImageAt:)` uses `fullImage(url)`, not the ≤1536 copy the
  vision encoder runs on): small UI text is what screenshots are full of.
* **Keyword channel only.** An `ocr` segment rides with `vec = NULL` (schema v3,
  `index_store.rs:704`) and the vector matrix loads `WHERE s.vec IS NOT NULL`, so OCR text never
  enters the matrix and never moves a `z`. The engine's own words
  (`Indexer.swift:556`): "The words on screen are for keyword search: codes, names and errors
  typed exactly. Meaning comes from the picture alone."
* **Scanned PDF pages** (`page_image` segments) get the same reading, on the same rendered
  picture Swift's page OCR reads (`Extractors+Apple.swift:176-188`), under Swift's acceptance
  rule: keep OCR's reading only where it says MORE than the page's own text layer
  (`read.count > text.count`, grapheme clusters). A `glyphOrder` page (Bengali, Hindi) is never
  OCR-read; the Arabic `lostLetters` repair runs behind `OCR.readsArabic`, which is **false** for
  this producer (ocrs recognizes the Latin alphabet only — its README, tracked in ocrs issue #8),
  so that repair stays inert exactly as it stays inert on a Mac whose Vision reports no Arabic.
* **Backfill** (`read_again_once`, `index_store.rs`): files with `page_image` segments are queued
  once, stamped `scans_ocr` in `meta`.

## Producer (A1) — the decision and why

**One producer for every platform: `ocrs` 0.14.0 (Apache-2.0, Robert Knight) on CPU, behind the
cargo feature `ocr` on `digup-runtime`.** Vision on macOS alone would mean the same file, indexed
twice, carries **different text** on two machines — the index stops answering identically on every
platform, which is the law the ⑨/⑩c cross-engine bars are built on. GPU inference is out for the
same reason: rten's GPU backends shift float outputs per platform, and recognition runs on the
detection boxes' pixels.

* Wiring: `ocr = ["digup-runtime/ocr"]` on `digup-cli`; payload and app builds enable it
  (`scripts/rust/package-{linux,macos,windows}.sh`, `scripts/package-{linux,windows}.sh`, the
  server image's `rust-engine-builder` + `rust-engine-payload` stages). Built without it, the
  engine answers the portable engine's answer: `""`, no `ocr` segments.
* Deps: `ocrs = "0.14.0"` (`default-features = false, features = ["onnx"]`) + `rten = "0.28"`,
  **no GPU features**. ONNX-only: upstream is phasing out the `.rten` model format. No C runtime
  binary joins the payload, and no image codec: the engine's own decoded RGB reaches ocrs as
  packed row-major bytes (`RgbImage` → `ImageSource::from_bytes`).
* The engine loads once per process (`OnceLock`): 2.5 + 9.7 MB of weights, and an index run reads
  thousands of screenshots. It is NOT the embedder and never rides `SharedEmbedder`'s sticky path
  (#155 is about the media encoders' decision, which an OCR engine has no part in).
* Every failure is an unavailability, never an error: Swift's call is `try? … perform([request])`,
  so a recognition that fails leaves the file its picture and its name, indexing on.

## Weights (A1) — pinned, user-supplied, disclosed

`OcrModelFiles` (`crates/runtime/src/models.rs`), same law as `FaceModelFiles`: pinned name,
size, sha256; a fetch that arrives with a different hash is refused, never renamed into place;
they enter a machine only through `digup download-model --ocr`, and **ship in no payload tile**.

| file | bytes | sha256 |
| --- | --- | --- |
| `text-detection.onnx` | 2,499,479 | `a917b23dbd9524b465df7e922641b3ff2981623df4ded5a0234004ef2fee7cfe` |
| `text-recognition.onnx` | 9,713,177 | `86c145c2edb96c8caed5b1ebb8f44d706408922211451c309c625157dd6061c5` |

URLs: `https://ocrs-models.s3-accelerate.amazonaws.com/<name>` — the ocrs project's own model
host, measured 2026-11-29 to answer 200 with these exact content-lengths; the hashes are the ones
measured on this box 2026-11-28 (`/tmp/opencode/ocrw`). `.github/workflows/server.yml` carries
both hashes in the drift guard and both names in its file-name loop, so a pin moves in the same
PR that moves the download.

**Licensing disclosure.** The code is Apache-2.0. The weights are trained **exclusively on
HierText** (`ocrs-models` README: "All models … trained exclusively on datasets which are a) open
and b) have non-restrictive licenses. This currently includes: HierText (CC-BY-SA 4.0)").
CC-BY-SA 4.0 is an attribution + share-alike term on the training data, not a non-commercial term
— the reason the weights ship in no payload tile and arrive by a user-initiated download, so the
attribution travels with the machine that chooses them, the way the face packs do.

## Measured producer settings (this box, min of 3, identical bytes)

Decode = greedy vs beam search (width 4), noise filter = `allowed_chars` on/off:

| image | greedy | beam 4 | chars |
| --- | --- | --- | --- |
| `sample-screen.png` 1440×900, 30 lines | 1.102 / 0.905 s | 0.987 / 1.280 s | 2436 in all four |
| `index-shot-Screenshot-Desk.png` 1280×800 | 0.147 / 0.135 s | 0.139 / 0.119 s | 21 in all four |
| `shotS.png` 1744×256, 2 large lines | 0.254 / 0.167 s | 0.201 / 0.232 s | 19 greedy, 20 beam |

(first number = filter off, second = filter on; `(s, ocrs, image)` — the ocrs spike harness,
`/tmp/opencode/ocr-spike`.)

* **Decode = `Greedy`** (ocrs' own default): beam produced the same text as greedy on both engine
  images and one character more on the third, and its cost was not separable from the box's noise.
  Swift's ".accurate beats fast" law (`Extractors+Apple.swift:122-124`) is Vision's two recognition
  levels, a different axis from a CTC decoder's search width; the measurement above is what decides
  whether this producer has that trade to make, and it does not.
* **`allowed_chars` stays on** (the Latin alphabet + digits + UI/terminal punctuation), measured
  **null effect** on all three images — text identical with and without it, timings inside each
  other's noise. It is a floor, not a fix: what it makes impossible is a non-Latin glyph, a
  box-drawing character or a curly quote entering a stored `ocr` segment. The `100:00:00.000`
  noise of the pinned fixture is inside the alphabet, and the alphabet cannot make it go away.
* Quality measured on this box: dense ~14 px text reads ~85 % character-accurate (30 of 30 lines
  detected); raw 5×7 bitmap glyphs and very large glyphs read badly (`HGFFSOEEDLOGSN 42`).

## A2 — the cost the estimate uses

`speed` (no `--model`) times the producer on **the engine's own sample screen**
(`Speed+Apple.swift:84-99`'s layout redrawn in code: 1440×900, 30 lines × 12 words from the
engine's 20-word list, 5×7 bitmaps at 2× — no asset, no download), warm-up then the best of two,
against the M4 Pro's published `baseline.ocr = 0.43` s (`Speed+Apple.swift:15`). The ratio lands in
`MeasuredCosts.Speed.ocr`, which `expected()` applies to the screenshot kind as
`max(embedding, ocr)` — OCR runs beside the model and usually sets the pace
(`MeasuredCosts.swift:115`). `speed --model --json` is untouched: no new relay field.

Measured on this box: `ocr 1.146 s (M4 Pro 0.430 s, ×2.7)`.

## A3 — the scanned-page wave, measured at the engine's own render

The wave is the backfill Swift has (`Indexer.swift:623-625` names the pages it read):
`read_again_once` queues files with `page_image` segments once, `scans_ocr` stamps the index, and
each page is read on the picture the engine renders for the vision encoder — the same
`render(page, pixels: renderPixels)` Swift's page OCR reads (`Extractors+Apple.swift:176-188`),
where `renderPixels` is the embedding budget (`page_budget` = 280, the fingerprint's `page280`).
So the wave's value is a function of that budget, and the budget is a parity fact: the vision rows
are built from the same render.

Measured on this box with the shipped code path (`pdf::render_preview` + `ocr::text_of`, the
`ocr_pages` probe; min of the runs, a faithful scanner-shape page = A4 at 300 dpi, 12 pt text,
43 lines, ~3160 characters, written as a JPEG-in-PDF by Pillow's own writer, quality 90):

| render budget | render | OCR | read |
| --- | --- | --- | --- |
| **280 px (the shipped budget)** | 0.045 s | 0.093 s | **0 chars** |
| 600 px | 0.047 s | 0.966 s | **3173 chars**, 43 lines |
| 1000 px | 0.048 s | 0.875 s | 3162 chars |
| 1536 px | 0.064 s | 0.862 s | 3162 chars |
| 2000 px | 0.094 s | 1.124 s | 3162 chars |

The ink measure says the render is real at every budget (ink fraction 0.0157 → 0.0908, 109 → 1180
dark rows), and the read has a **knee between 280 and 600 px**: 280 px (≈4 px glyphs) yields
nothing, and from 600 px the page is read completely — 1000, 1536 and 2000 px buy nothing over
600 px. The shipped wave therefore pays ~0.14 s per page and stores **0 characters** on dense
scans. The wave measured end to end (40 scanned 2-page PDFs, an index built without the weights
then a run with them): pass 1 answers `files 40 · page_image 40 · ocr rows 0 · scans_ocr absent`;
pass 2 answers `scans_ocr 1` with `ocr rows 0 (0 chars)` and the engine's own tally
`done in 2 min: 40 done`.

**Recorded, not taken here (the user's 2026-11-29 law: no silent change of what the index
stores):** a wave that renders its own 600 px picture for OCR (leaving the vision encoder's 280 px
render, and every vector, untouched) buys the whole yield for ≈1.0 s per page — a 1000-page scanned
library is ≈17 minutes one-time, and the answer changes only for files the wave re-reads.

**Fixture caveat, measured:** hand-built raw PDFs (a JPEG XObject wrapped by hand, as the A3
benchmark started out) render **blank** through PDFium — ink fraction 0.0000, 0 dark rows, 0 chars
at every budget, 280 through 2000 px. Nothing about that page reaches the picture. A scan fixture
must be written by a real PDF writer (Pillow's `save(..., "PDF")`, a scanner app, `img2pdf`), and
that is what the numbers above are measured on. Measuring scanned-page OCR on a hand-wrapped PDF
answers "0 chars" for the wrong reason.

## A4 — the ranking policy (the user's 2026-11-29 decisions)

Two constants in `crates/core/src/scoring.rs`, applied on the fused score **after** qualification
(`searcher.rs`), keyed on `kind = 'ocr'` rows **alone**:

* `OCR_NUDGE = 0.4` — a file whose query words came out of an `ocr` segment counts a little higher.
  Under the kind hint's +1.0 and the words term's 2.0 on purpose: it breaks near-ties toward the
  screenshot, cannot overtake a real semantic standout, and an explicit "screenshot of…" still wins.
* `OCR_EXACT_BONUS = 1.7` — the `ocr` row's own words hold every one of the query's words as a
  **whole** word (`search_text::matches`, the engine's rule). The keyword channel cannot tell this
  from its side: bm25 sees the prefix-starred patterns, so "wakeboar*" matching a "wakeboard" row
  and an exact "wakeboard" row look alike. Not a round number: the fusion's ties fall to
  `keyword_rank` then file id (the s316/s339 crawl-order law), and a boost landing on integers
  manufactures ties out of nothing.

* **Contained by decision:** the bonus is OCR-only, not "every file with an exact word hit",
  because `--strong` is `strong_count` over these scores cut at 0.5× the top — a bonus every query
  paid would move `strong` engine-wide. Order-only by construction: the boosts run after
  qualification, so they reorder and never admit or drop a file, and the relayed numbers
  (`z`, `cosine`, `keyword_rank`) are untouched. Inert where it must be: `name:` scans
  `s.kind = 'name'` rows, the code index has no `ocr` segment, and a scope (`under:`,
  `person_files:`) applies before the loop.
* **Two measured traps** (the pins in `crates/core/tests/ocr_ranking.rs` are on them):
  1. `fts.original` is stored **only where normalization changed the text** — NULL for ordinary
     Latin text, the common case. The exactness test reads `fts.body`, fetched by
     `CASE WHEN s.kind = 'ocr' THEN fts.body END` so a window of 1000 document chunks never drags
     megabytes of text through the fusion.
  2. `digup search <folder> <words>` puts the **folder in the search text**, and a name row's FTS
     tokens ARE that path's words (the s343 law — an excerpt quotes `var tmp digup-check …`).
     Measured: a 3-word query in a 5-folder path gives 8 terms, 5 of them the path. Demanding
     "tmp" and "corpus" of a picture means the bonus never fires on a real search, so a word the
     file carries in its own name row is dropped from the requirement (`required_of`).
* **OCR coverage down-weighting is deferred** to a separate measured step (the user's decision):
  a screenshot's words are a whole screen of them, so its coverage is 1.0 for almost any query;
  what that does to fusion is a measurement on real indexes, not a guess in this release.

Pins: 4 in `crates/core/tests/ocr_ranking.rs` (exact bonus ordering + the score arithmetic read
off the fusion's constants; prefix-only match earns the nudge and never the bonus; `name:` never
sees either; folder words are not demanded of the picture).

## A4 measured — the same corpus indexed twice (`/tmp/opencode/fa-eval`)

Screenshots whose words exist only as pixels (15–16 px glyphs, 1440×900), documents whose prose
carries the same words, and two photos that carry none of them. Top hit · `strong` · score:

| query | no OCR | with OCR |
| --- | --- | --- |
| `invoice payment declined` | doc `invoice-notes.txt` · 3 strong · 3.530 | screenshot `error.png` · 5 strong · 4.696 |
| `invoice 4171 payment declined` | doc `invoice-notes.txt` · 2 strong · 3.886 | screenshot `invoice.png` · 2 strong · 4.886 |
| `billing 555-0117` | doc `invoice-notes.txt` · 5 strong · 2.159 | screenshot `invoice.png` · 1 strong · 5.069 |
| `10.0.0.7 8787` | doc `travel-notes.txt` · 5 strong · 2.599 | screenshot `error.png` · 2 strong · 4.943 |
| `retry_after_seconds attempts` | doc `error-log-notes.txt` · 2 strong · 3.783 | screenshot `error.png` · 2 strong · 5.393 |
| `kyoto rollout ledger account 88` | doc `invoice-notes.txt` · 3 strong · 2.785 | screenshot `invoice.png` · 2 strong · 4.758 |
| `budget review travel kyoto march` | doc `travel-notes.txt` · 1 strong · 3.742 | screenshot `meeting.png` · 2 strong · 5.192 |
| `pay by 12 march keep the account open` | doc `invoice-notes.txt` · 2 strong · 3.069 | screenshot `invoice.png` · 2 strong · 5.346 |
| `wakeboard logan` | image `wakeboard-logan.jpg` · 2 strong · 3.924 | image `wakeboard-logan.jpg` · 2 strong · 3.924 |
| `hiking trail` | image `hiking trail at Námafjall.jpg` · 3 strong · 3.800 | image `hiking trail at Námafjall.jpg` · 3 strong · 3.800 |

The last two rows are the containment proof: the corpus's OCR-free files answer byte-identically on
both sides. Where a screenshot's pixels carry the query's words, the screenshot moves to the front
and `strong` follows the evidence — `billing 555-0117` (a string only a screenshot shows) answers
the screenshot at 5.069 with `strong` 1, where the document wins on the no-OCR side with 5 weak hits.
The nudge-without-bonus rows (`invoice payment declined` → `error.png`, whose screen carries the
words in prose) show the two constants' separate jobs.

## Cross-engine parity — the producer the twin does not have

The Swift twin on Linux has **no** producer, so the vendored ⑨/⑩c answers carry no `ocr` rows, no
`ocr_chars`, no `scans_ocr` stamp. A parity gate measures the engine, not a producer the other side
does not have, so both gates run producer-free **by name**: `DIGUP_OCR=0`, set inside
`cross_engine_index_build` and `search_answers_match_the_engine`.

**The switch gates the READ PATH, not just `available()` — measured the hard way.** Gating only the
callers of `available()` (the scanned-page wave, the backfill) leaves the screenshot read live: ⑨
answered `SEGCOUNTS|C/Screenshots|0` on the Rust side — a `segcounters` row for a bucket whose
segments carry no vector, i.e. real `ocr` rows in a store that was supposed to be producer-free —
**7 SEGCOUNTS lines against the vendored 6**, while the events leg PASSED, because the digits ride
out of both sides' notes there and a count-equality bar cannot see that the digits differ. The
check therefore sits in `ocr::text_of_image` (`enabled()`), which every read path goes through, and
`available()` reads the same helper. Control: ⑨ on `main` (no feature) measured green in 274.56 s,
so the 7-vs-6 was the producer, not the harness.

⑨ carries the bars that guard the switch is real (named, counted per side, the ffmpeg-statuses
shape): `META|scans_ocr` rows and `ocr` SEGMENTS rows leave the Rust side (asserted **0** on the
pinned side; the row count cross-checked against the files whose `info` says it read characters),
and `ocr N chars` notes, `ocr_chars` digits, `SEGCOUNTS` numbers and `, N read by OCR` details
leave **both** sides as `N`. Measured with the feature built in (this box, models present,
`DIGUP_DEVICE=cpu DIGUP_THREADS=8`, ffmpeg seam 8.0.1 on its named bar):

```
events main: 3 ocr char counts rode out of both sides' notes
events main: 50 lines, 0 differing
dump main: the producer's bar — 0 ocr segments out of the rust side (0 files read text),
           0 scans_ocr stamp, 3 ocr_chars counts, 0 OCR page details, 6 SEGCOUNTS lines as N|N
dump main: 650 lines — 644 identical, 6 vector drift (min cosine 1.0000000000),
           4 media window rows (window end + its vector) on the ffmpeg-build bar
dump code: the producer's bar — 0 ocr segments, 0 scans_ocr stamp, 0 ocr_chars counts,
           0 OCR page details, 6 SEGCOUNTS lines as N|N
dump code: 585 lines — 581 identical, 4 vector drift (min cosine 1.0000000000)
test result: ok. 3 passed; 0 failed; finished in 471.62 s
```

## Gates

* Engine: `cargo test --workspace` default features — **50 suites, 322 passed / 0 failed /
  3 ignored**, rc=0, and the same with **`--features digup-cli/ocr`** — **50 suites, 322 passed /
  0 failed / 3 ignored**, rc=0 (this box, `LD_LIBRARY_PATH`+`DIGUP_BACKENDS`+`DIGUP_MODELS`,
  `DIGUP_DEVICE=cpu DIGUP_THREADS=8`; ⑨ + ⑩c run producer-free inside it, and
  `media::tests::hit_cache_*` is the timing pin that needs an isolated re-run on a loaded box).
* clippy `--workspace --all-targets -- -D warnings`: plain, `--features digup-cli/faces` and
  `--features digup-cli/ocr` — rc=0 / rc=0 / rc=0. `cargo fmt --all --check` rc=0.
* ⑨ with the `ocr` feature built in: green (the numbers are in the parity section above),
  471.62 s; the control run of ⑨ on `main` (no feature) green in 274.56 s.
* Contract suite (`server-test-rust`, wiped `/index`, four mounts, alone on the box):
  **187 passed / 0 failed / 0 skipped, 272.24 s** — the count the T1-7 round measured: the suite's
  corpus has no screenshots and no scanned PDFs, so the feature is inert there by construction and
  moves no answer. `server/docker/Dockerfile` builds the payload with `digup-cli/ocr`, so the
  server's payload and the app's share the producer (index parity).
* Live end-to-end on `/tmp/opencode/fa-test` (5 files): `desk.png (ocr 21 chars)`,
  `notes.png (ocr 2436 chars)`, 2 `ocr` segments with modality `none` + `vec NULL`,
  `meta scans_ocr=1`, `user_version 7`, `info {"ocr_chars": "2436"}`; search
  `invoice payment declined` → `notes.png` first at **4.7076** = z 0.6076 + 2.0 words + 0.4 nudge
  + 1.7 exact, the document 3.6117, `strong` = 2.

## Open items (recorded, not shipped in this round)

* **The app has no OCR download affordance.** The weights arrive by
  `digup download-model --ocr`; the app's model flows are the embed model's download and the
  People tab's consent-gated face packs. A Settings row for the OCR weights is a UI round (the
  shell panel + the server UI + vitest, with the app rebuilt and relaunched), not a CLI round —
  recorded so the next round names it.
* **OCR coverage down-weighting** (the user's 2026-11-29 decision): measured separately, after
  real indexes show what a whole screen of words does to the fusion's coverage term.
* **The page-render size question (A3).** The shipped wave reads the page at the engine's
  `page_budget` (280 px) — Swift's parity shape — and the measured yield there is **0 characters**
  on a dense scan, while 600 px reads the same page completely at ≈1.0 s/page (the A3 table above).
  A dedicated 600 px OCR render for backfilled pages is a cost + what-the-index-stores decision the
  user owns; the wave is measured, the number is in this file, and the change is not taken silently.
