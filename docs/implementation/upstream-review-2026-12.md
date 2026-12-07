# Upstream review — ARahim3/DigUp (2026-12-06)

Review-only round: no engine/server/UI code changed. The brief: survey what the upstream
community wants (open issues, open PRs, the 529 forks), map it against the Rust port
(Ocean572/DigUp-RS v0.9.4), note what is missing here, and log the direction candidates.
Per the standing brief, features/bugs/issues/directions under consideration are recorded here.

Method: `gh api` against ARahim3/DigUp (repo facts, all open issues + PRs, fork roster,
per-fork commit surveys) and code verification in this repo before any claim was made
public. Every "shipped" status below cites a code location or a release.

## 1. Upstream state (measured 2026-12-06)

- **ARahim3/DigUp**: 6,647 stars, 529 forks, MIT, Swift, created 2026-10-08.
  Last push **2026-10-26** — stale ~6 weeks. **Discussions are disabled**
  (`has_discussions: false`), so community signal lives entirely in issues, PRs and forks.
- Open: **68 issues + 15 PRs** (GitHub counts 103).
- **Our port** (Ocean572/DigUp-RS): v0.9.4 released 2026-12-03 (Calendar capture-date
  filter); v0.9.3 shipped video moments + camera RAW; v0.9.2 shipped OCR on every
  platform. 5 stars / 1 fork at review time. Already offered upstream: issue **#215**
  (staged PR series), **#183** (self-hosted server PoC), **#193** (counters), and a
  2026-12-06 comment on **#216** (toolmakers.dev). None of those got a duplicate comment
  this round.

## 2. What the community wants — themes mapped to our port

Status legend: **shipped** = verified in code/release; **partial** = the core ask is met
on one surface or an adjacent feature exists; **absent** = not in the port.

### 2.1 Media-format coverage

| Issue | Ask | Status | Evidence |
|---|---|---|---|
| #152 | RAW formats (.ARW …) | **shipped** | `crates/native/src/raw.rs` pure-Rust decoder; `rules.rs` lists avif/psd/tga/pnm/ppm/pgm/cr2/nef/arw/dng/raf/orf/rw2 and cites #152; v0.9.3 |
| #182 | NEF/TIFF indexer exit (code 5) | **shipped** | decode budget (`cli/main.rs` cites #182) + pure-Rust decoder |
| #146 | Apple Mail .emlx | **shipped** | `rules.rs` "emlx" + `crates/core/src/mail.rs` |
| #127 | Typst .typ files | **shipped** | `code.rs` cites #127; own Typst language tag |
| #69 | Outlook .pst | absent | no match in `crates/` |
| #168 | Chinese spoken-audio search | absent | no transcription surface |

### 2.2 People / faces

| Issue | Ask | Status | Evidence |
|---|---|---|---|
| #133 | Name people, search by name | **shipped** | People tab (`shell/ui/faces.js`: `personLabel`, `named:true`), server `faces_persons`, `person` verb pools that person's photos in the engine (`server/main.rs:1723`) |
| #121 | User-managed labels (people + production assets) | partial | named people exist; asset labels do not |

The **rahulsaipandit** fork built person recognition (detect → group → People window →
search by person) — the same territory, already shipped here.

### 2.3 Search scoping and filtering

| Issue | Ask | Status | Evidence |
|---|---|---|---|
| #66 | `name:` prefix | **shipped** | `model.rs` `NameQuery::PREFIX` (Model.swift parity) |
| #180 | Filter by file type / metadata | partial | kind filter on both fronts (`server/ui` search-controller `kinds`, CLI `--kind`); "other metadata" filters absent |
| #188 | CLI `--in` + `--ext` scope | **shipped** (CLI) | `cli/main.rs` cites #206/#132/#188: `--in` scope paths + `--ext` allow-list, composable with `--kind`; GUI scoping = named targets (server) |
| #132 | Search one specific folder | partial | CLI `--in` + server named targets (`?target=`); desktop UI picker absent |
| #206 | Sort results (date/size/name) + scope | partial | scope yes; **sort absent** (the rahulsaipandit fork has it) |
| #196 | Per-folder skip lists | absent | per-TARGET skip lists exist (`targets.rs` cites #196) but the ask is per-folder inside one index |
| #219 | Document-type menu doesn't match results | unverified | our kind filter groups results; the mismatch bug itself not measured here |

### 2.4 Find-similar / dedup

| Issue | Ask | Status | Evidence |
|---|---|---|---|
| #162 | Find similar by reference image | **shipped** | `digup find <photo>` + REST `/find-like` (`cli/main.rs` cites #162/#121) |
| #102 | Video-frame dedup with temporal coverage | **shipped** | change-aware sampling (`media.rs:381` cites #102+#118) |
| — | File-level content dedup / similar-file scan | absent | two forks built it (rahulsaipandit `similar-scan`; DigUp-Enhanced one-entry-per-content) — direction candidate §5.1 |

### 2.5 Video quality and progression

| Issue | Ask | Status | Evidence |
|---|---|---|---|
| #117 | Multiple distinct moments per video | **shipped** | `searcher.rs:960` per-video moments; v0.9.3 "video answers three moments" |
| #118 | Change-aware denser sampling | **shipped** | `media.rs:381` (#102+#118) |
| #116 | Keep video matches during reindex | **shipped** | `indexer.rs:1375`: video/audio rows kept live until terminal state |
| #122/#123 | Progressive video indexing / light previews | absent | job-layer work |
| #217 | Duplicated first JPEG shifts frame timestamps | unverified | our sampling is fixed-interval `fps=` (Swift parity); the bug class not measured here |
| — | Keyframe-only decode speedup (MCShotty fork, claims 10–25×) | absent | direction candidate §5.7 |

### 2.6 Indexing performance

| Issue | Ask | Status | Evidence |
|---|---|---|---|
| #110 | Sync only changed folders | **shipped** | `indexer.rs` `sync_gated`: dir-snapshot gate + row-check; measured on the 1.7M-file bench |
| #48 | Batch document embeddings | **shipped** | `embedder.rs` maxSequences mixed batches, one `llama_process` call |
| #70 | Batch image embeddings | **shipped** (batching) | same mechanism; the prefetch half is not claimed |
| #155 | Text-only run loads all encoders | **shipped** | SharedEmbedder stickiness (`ocr.rs` cites the #155 law) |
| #193 | Counters instead of aggregates | **shipped** | schema v6 counters + 8 triggers (our own issue; proposed upstream) |
| #3 | Excessive memory use | unverified | our perf tracker (our issue #36) covers part; not measured against #3's scenario |
| #98 | Max time/embeddings per large file | unverified | `--time-limit` exists but is not the per-file ask |

### 2.7 Windows reliability

Architecture removes whole crash classes (the port links **no Foundation**; SQLite is
rusqlite; paths are UTF-8 through std):

- **#130** non-ASCII path 0xC000001D — class absent.
- **#220** Foundation.dll crash past ~700 MB DB — class absent.
- **#175** 7th-Gen Intel access violation — crash class is Swift/Foundation-side; not
  separately measured here.
- **#171** password-protected OOXML crash — **shipped**: `word.rs` detects FIB bit 8 +
  MS-OFFCRYPTO encryption stream, answers "password-protected" (PR #172's territory).
- **#169** GBK/CP936 mojibake — **shipped**: `charset.rs` decline-by-default sniff
  (GB18030/GBK/CP936, Big5, Shift-JIS; superset law measured).

Still open upstream, not addressed here: #173 Cryptomator/WinFsp, #174 fixed 15-min read
timeout, #181 SMB drives, #204 CRYPT_E_REVOCATION_OFFLINE, #161 model download, #97
"indexed but no results", #67 "0 files indexed". The MCShotty fork works the same ground
(OS TLS certs, download backoff, surrogate sanitization, UTF-8 stdio, batched Windows
crawl) — the Rust port's std/UTF-8 shape makes the surrogate/stdio classes absent by
construction; the download-reliability items are unverified here.

### 2.8 Encoding and localization

- **shipped**: #169 (above).
- **absent**: UI/CLI localization — #77 (multilingual, Chinese priority), #159 (Chinese
  README), PRs #34/#112 (Chinese localizations); the **mpjsilva** fork did full pt-BR
  (UI + CLI + docs) + RPM; **DigUp-Enhanced** made Chinese its default README.

### 2.9 Agent / AI integration

| Issue | Ask | Status | Evidence |
|---|---|---|---|
| #160/#167 | MCP server | **shipped** | `digup mcp` (stdio) + `POST /api/v1/mcp` (streamable HTTP) + Connect-Claude-Desktop toggle |
| #177 | CLI for terminal/coding agents | partial→mostly shipped | scope, keyword lookup without the encoder (FTS5), segment inspection (`show`); agent **skill files** absent — MCP is the agent seam here |
| #198 | Plugin/custom search | absent | — |
| #208/#210 | SLM + GraphRAG | absent | gsaaad fork: local SLM, multi-hop GraphRAG, CAG, JSONL fine-tuning. Direction candidate §5.11 — tension with "the engine never invents numbers": such a layer sits ABOVE engine answers, optional |

### 2.10 Portable index and counters

- **#195 portable .digup index** — **shipped**: schema v7 portable layout
  (`index_store.rs`: "v7 is the portable layout", `migrate_portable`, "S2 (#195)"); rows
  are (anchor, rel path), absolute paths assembled at the row edge. External drives work.
- **#193 counters** — shipped (v6 counters; our own issue).

### 2.11 Datasets and special folders

| Issue | Ask | Status | Evidence |
|---|---|---|---|
| #213 | Subfolders refused as "datasets", no whitelist | **shipped** (escape hatch) | chosen roots are never datasets (`rules.rs`); `--include-datasets` CLI flag + server setting |
| #153 | Make dataset detection a setting | partial | the flag above; no UI toggle yet |
| #165 | Final Cut Pro .fcpbundle | absent | — |
| #61 | On-demand placeholders (OneDrive/iCloud) skipped | absent | our crawl leaves placeholders alone (parity law); hydration handling is a crawler-law change |
| #166 | "Expression tree too large" at 1,000+ folders | unverified | not measured here |

### 2.12 Desktop UX

- **shipped**: #148 copy-file-path (`shell/src-tauri/src/main.rs:710` cites #148);
  #170 helper scope follows live Settings (`shell/helper.rs:148` cites #170);
  #129 Code-tab skip folders (`shell/src-tauri/src/main.rs:2282` cites #129);
  global search shortcut (Windows/macOS/X11 global grab + Wayland guidance, `hotkey.rs`).
- **absent**: #57/#58 app launcher (the **FabianoC13** fork: Raycast-style launcher +
  Quick AI/DeepSeek + clipboard history); #176 Double-Command trigger; #140 multi-select
  + delete results; #143 music preview; #147 open PPTX at the matched slide; #149 Evince
  from AppImage; #150 WAV inline preview; #99 QuickLook highlight; #115 live refresh;
  #124 folder-access check; #144 explicitly-selected hidden subfolders.

### 2.13 Models and backends

- **shipped**: device choice is the engine's (CUDA/CPU measured; `backend.rs`: Metal on
  Mac, CUDA or Vulkan elsewhere); SharedEmbedder stickiness; batched embeddings;
  `download-model` + cached-model-dir support.
- **absent**: #47 ANE/Core ML; #28 Intel-Mac Metal correctness (unverified); #126 own
  embedding server; #151 small-corpus absolute-cosine floor (PR #163) — **tension with
  the 2.0σ z-gate law** ("fewer strong hits on tiny corpora" is the engine's measured
  behavior; the port never invents numbers). Needs a user decision before any adoption.
- The **MCShotty** fork went the other way on backends: Intel NPU via LiteRT-LM +
  OpenVINO static ONNX, instant device switch, plus `digup doctor` + a Diagnostics tab
  with live performance metrics. Direction candidates §5.6/§5.9.

### 2.14 Packaging and distribution

- Ours: win-x64 exe, Linux .deb + AppImage, macOS universal .app/.dmg, payload tiles,
  update feeds, ghcr server images. **No RPM.**
- mpjsilva fork: RPM + pt-BR + Wayland desktop entry. MCShotty: installers built on PRs.
  ravinsinnasami: copy-upstream-releases workflow only.

## 3. Open PRs (15) — coverage on our side

| PR | Author | Ask | Our status |
|---|---|---|---|
| #210 | gsaaad | local SLM + multi-hop GraphRAG | absent (§5.11) |
| #189 | CharlZKP | Windows/Linux CLI scoped search + agent skill | CLI search/scope shipped (cross-platform); skills absent |
| #178 | chadneal | CLI terminal/coding-agent search, segment inspection | shipped (cited in `cli/main.rs`) |
| #172 | dandai | ignore password-protected OOXML (crash) | shipped (`word.rs` Locked) |
| #164 | Sucotasch | dataset detection as a setting | partial (`--include-datasets`) |
| #163 | Sucotasch | small-corpus z-gate absolute floor | absent — law tension (§2.13) |
| #157 | Mouradif | open recordings at moment in VLC (macOS) | absent |
| #145 | siraben | reduce indexing memory + search stalls | partial (our #29/#33 closed; not the same scenario) |
| #114 | Lothnic | incremental sync on watcher events | shipped (`sync_gated`; watcher-driven trigger absent) |
| #112 | shimon-ai-dev | Simplified Chinese macOS UI | absent |
| #79 | siraben | exclude secret/password files from every mode | shipped (`rules.rs` Issue #8: secret rule fires in all modes) |
| #65 | Naoray | app results in the search window | absent |
| #58 | adeetya-u | launch apps from the search panel | absent |
| #36 | Hevarh1 | opt-in indexing in Low Power Mode | absent |
| #34 | MaxTheHaters | Traditional Chinese localization | absent |

## 4. Fork survey (529 forks; 12 with commits since 2026-10-27)

| Fork | Last push | What they build | Overlap with us |
|---|---|---|---|
| githug2024/DigUp-Enhanced | 12-06 | content dedup (one entry per unique content), filename filter, search profiles, index slices, residual-tree cleanup, zh README, hf-mirror model source | filename filter ≈ our `name:`; rest absent |
| MCShotty/DigUp | 12-06 | Intel NPU (LiteRT-LM+OpenVINO), `digup doctor` + Diagnostics tab, keyframe-only video decode (10–25× claim), Windows UTF-8/surrogate/TLS fixes, Copilot key hook, .exe discovery, PR-built installers | crash classes absent in the Rust port; rest absent |
| rahulsaipandit/DigUp | 11-26 | person recognition + People window + search by person, `similar-scan` dedup window, sort by date/size/name, PSD/TGA/PNM Rust decode, env-var folders | people + RAW-adjacent shipped here; dedup + sort absent |
| gsaaad/DigUp | 11-12 | SLM + GraphRAG + CAG + JSONL fine-tuning; exact-quote search; inverted index; PDF stream decompression; CamelCase/hyphen token split | absent (§5.11/§5.12) |
| mpjsilva/DigUp | 11-25 | pt-BR UI/CLI/docs, RPM packaging, Wayland entry | absent |
| FabianoC13/DigUp-Launcher | 11-08 | Raycast-style launcher, Quick AI (DeepSeek), clipboard history | absent |
| theclaymethod/DigUp | 10-31 | native discovery / design-lifecycle CLI work (6 commits, niche) | unclear |
| CharlZKP / gsaaad / chadneal | — | PR authors (#189 / #210 / #178) | CLI coverage shipped |
| Debchik/MindSearch, paulbryan, alona789, jw5812018, MaTriXy, yagoangelini, listyk269, murataskin, dev-anubhavj, umzcio, deepmindru-afk, meric5488, ravinsinnasami, sheeeng, + ~500 older | ≤11-25 | **no new commits** — mirror/test forks (MindSearch is a rename only; ravinsinnasami added a release-copy workflow) | n/a |

Reading: the community's energy splits into (a) **format/encoding coverage** (mostly
shipped here), (b) **people + dedup + sort** (rahulsaipandit/DigUp-Enhanced territory —
people shipped, dedup/sort are the live gaps), (c) **new backends** (NPU/ANE), (d)
**localization** (zh/pt-BR), (e) **AI layers** (GraphRAG/SLM/launcher). The stale
upstream means (b)–(e) are where "bring people over" has the most pull.

## 5. Direction candidates (NOT committed — for future implementation rounds)

Ordered by community signal × fit with the port's laws:

1. **Content dedup / similar-file scan** (#102-adjacent; two forks built it). Fits the
   brute-force vector law: pairwise scan over existing vectors, no new model.
   → **Evaluated 2026-12-06 in `dedup-eval-2026-12.md`** (both fork implementations read;
   measured on the live index: 10.4% exact-dup rows, 16.6% near-dup images →
   decided: port A (similar-scan) first, then B0 content-hash dedup; B1 deferred).
2. **Result sort by date/size/name** (#206; rahulsaipandit fork). Cheap post-ranking
   sort on fields the index already carries; relevance order stays the default.
3. **GUI folder scoping + per-folder skip** (#132/#188-GUI/#196). Server side has named
   targets; the desktop picker is the missing surface.
4. **Localization framework** (zh first: #77/#159/#34/#112; pt-BR precedent fork).
   Both fronts (shell + web UI) in the same round, per the faces-UI law.
5. **Model-mirror switching** (hf-mirror; DigUp-Enhanced). A `download-model` option;
   pinned hashes unchanged (the drift guard keeps biting).
6. **`digup doctor` / diagnostics** (MCShotty). Fits "relay the engine's facts verbatim"
   — device, agreement, index health, model pins.
7. **Keyframe-only video decode option** (MCShotty 10–25× claim). Needs a measurement
   gate against the `fps=` parity sampling before adoption.
8. **Progressive video indexing** (#122/#123). Bigger; job-layer work.
9. **NPU backend** (Intel OpenVINO/LiteRT-LM; MCShotty). New runtime backend seam;
   would need the GPU gate's agreement discipline (≥ 0.999 cosine vs CPU).
10. **ANE/Core ML backend** (#47). macOS-only seam, same agreement discipline.
11. **GraphRAG/SLM layer** (#198/#208/#210). Sits ABOVE engine answers as an optional
    layer; the engine law (never invent numbers) stays intact.
12. **Exact-quote phrase search** (gsaaad). FTS5 phrase queries; must respect the
    tokenizer laws (path splitting, token-count canonicalization).
13. **Audio transcription** (#168). New engine surface (whisper-class seam); large round.
14. **Outlook .pst extraction** (#69). New extractor.
15. **App launcher / OS integration** (#57/#58; Copilot key; FabianoC13 fork).
    Shell-level, per-OS.
16. **RPM packaging** (mpjsilva precedent). Packaging lane; CI workflow.
17. **Small-corpus z-gate floor** (#151/PR #163). **Needs a user decision**: tension
    with the 2.0σ z-gate law and "the engine never invents numbers".
18. **Dataset-detection UI toggle** (#153). Small; rides on `--include-datasets`.
19. **On-demand placeholder hydration** (#61). Crawler-law change; measure first.
20. **Memory audit follow-through** (#3/#98/#145). Our perf tracker (our #36) already
    carries part of this.

## 6. Comment log (2026-12-06, posted as Ocean572)

Simple one-to-three-line pointers ("this is available in our port") on issues where the
feature is verified shipped; bug-fix pointers where the crash class is gone. Skipped:
our own #215/#183/#193/#216, and every issue whose feature is absent or unverified here.

All 32 posted 2026-12-06/07 (run log `/tmp/opencode/upstream-comments-log.txt`, bodies
in `/tmp/opencode/upstream-comments/`); spot-checked live on #152, #79, #220.

| # | Topic | Result |
|---|---|---|
| 152 | RAW formats | posted |
| 182 | NEF/TIFF crash | posted |
| 169 | GBK mojibake | posted |
| 171 | password-protected OOXML | posted |
| 130 | non-ASCII path crash | posted |
| 220 | Foundation 700 MB crash | posted |
| 66 | name: prefix | posted |
| 146 | .emlx | posted |
| 133 | people naming | posted |
| 162 | find similar | posted |
| 160 | MCP | posted |
| 167 | MCP | posted |
| 127 | Typst | posted |
| 129 | Code-tab skip folders | posted |
| 155 | encoder stickiness | posted |
| 48 | batched doc embeddings | posted |
| 70 | batched image embeddings | posted |
| 110 | incremental sync | posted |
| 117 | video moments | posted |
| 102 | temporal coverage | posted |
| 118 | change-aware sampling | posted |
| 116 | reindex keep-live | posted |
| 148 | copy file path | posted |
| 170 | helper scope | posted |
| 211 | Windows/Linux support | posted |
| 188 | CLI --in/--ext | posted |
| 177 | CLI agent search | posted |
| 132 | one-folder search | posted |
| 213 | dataset subfolders | posted |
| 153 | dataset setting | posted |
| 195 | portable index | posted |
| 79 | secret-file exclusion (PR) | posted |

## 7. Housekeeping

- No code changes this round; this document is the only artifact, left **uncommitted**
  for user review.
- Comments are public and carry no personal data (repo link + feature description only).
- The fork roster is public GitHub data; handles appear only where they built something.