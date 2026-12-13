# Review round — 2026-12-13 (overnight, post-v0.9.6)

Review-only round: no product code changed. Seven review passes over the current tree —
crates/core; crates/runtime + crates/services; crates/server + crates/cli; crates/native +
crates/platform; shell (Tauri + UI); Python server/worker; deploy/scripts/CI — plus
orchestrator sweeps: PII hunt, unsafe inventory, TODO/dead-code/commented-out scan,
line-ending policy, CI-matrix survey, and the project's own gates run on this box (§0).
Prior rounds (`rust-code-review-2026-11.md`, `stage-11-review-round.md`, `review-round.md`)
were skimmed; their fixed items are not re-reported. Two Nov deferrals are still true today
(`read_auth`, Windows `/dev/urandom`) and are reported as current state, marked.

Every finding was verified against current source with file:line evidence; dead-code and
reachability claims were grep-checked; parity-pinned literals (JSONL wire strings, SQL text,
CLI human output) were checked load-bearing before being considered. Detailed per-area reports:
`/tmp/opencode/review-2026-12/0{1..7}-*.md` (scratch; this document is the record).

**Tally: 3 HIGH · 20 MED · 61 LOW (84 items; the full item table is the chat record of this
round).** Nothing unsound in any `unsafe` block anywhere. No TODO/FIXME/HACK anywhere. No
real PII (hostnames/first-names/handles are the whole PII story, §5).

## 0. Gate status on this box (measured 2026-12-13)

- `cargo clippy --workspace --all-targets -- -D warnings` — **PASS** (exit 0, zero warnings),
  with `Vendor/llama` built (llama.cpp b11461 + no-logits patch, CPU flavor).
- `cargo test --workspace --no-fail-fast` — **394 passed · 0 failed · 5 ignored**. The 5
  ignores are documented on-demand/child-process pins (`#[ignore = ...]` in searcher.rs,
  reload_memory.rs, vectors.rs, pdf.rs). Suite env: the pinned models (hash-verified download
  from `ggml-org/embeddinggemma-2-GGUF@bfcd298`, CI's recipe) + `DIGUP_BACKENDS=Vendor/llama/lib`
  + `LD_LIBRARY_PATH` (shared-library llama build) — the documented env per
  `scripts/rust/audit.sh:13,73-79`.
- Environment notes for this box (not project bugs): `/usr/bin/cc` is GCC 15.2 while
  `/usr/bin/c++` is Clang 21 — llama.cpp's CMake then applies Clang-only flags to GCC-compiled
  C and fails; the release chain already forces `CC=clang CXX=clang++` for this reason
  (rust-release.yml:108-112). This machine's ffmpeg is 8.0.1 (the pin is 4.4.2; the seam test
  tolerates it here). `nvcc` is present but broken — CUDA flavor fails; CPU flavor is the gate.
- Note what the gates do NOT cover: a bare fresh clone (no `Vendor/llama`) does not build at
  all — §1.3.

## 1. HIGH — fix first

### 1.1 `.doc` reader panics on malformed/truncated Word 97+ files — `crates/core/src/word.rs`
Two panic paths on untrusted input, verified line by line:
- **word.rs:158, 203** — the FIB guard admits `len >= 0x1A8` (424 bytes), but the version-8
  branch reads `u32_at(word_document, 0x1A6)` (bytes `0x1A6..0x1AA`), so a 424–425-byte
  `WordDocument` stream indexes out of bounds. `u32_at`/`u16_at` (word.rs:228-239) index
  directly, no bounds check.
- **word.rs:280, 286** — `clx_pieces` reads `u16_at(&clx[pos + 1..], 0)` for kinds `0x01`/`0x02`;
  a CLX ending in a 1-byte kind tail panics instead of declining the corrupt piece table —
  the exact case the function exists to refuse.
Both are craftable with trivial files and also arise from truncated downloads; the indexer's
`.doc` extraction path hits them on every such file. rtf.rs:271-274 records that extractor
crashes are this project's measured interruption path.
**Fix:** raise the guard to `0x1AA`; make the `*_at` reads bounds-checked (or pre-check
`clx.len() - pos >= 3` per kind).

### 1.2 Windows server: `/dev/urandom`-only randomness, yet `digup-server.exe` ships — `crates/server`
- `media.rs:161-166` (`random_hex12`) and `security.rs:216-222` (`urlsafe_token`) open
  `/dev/urandom` with no `cfg(windows)` fallback (grep-verified; the crate's only cfg(unix)
  sites are unrelated).
- `scripts/rust/package-windows.sh:39` copies `digup-server.exe` into the Windows payload.
- On Windows every open fails: boot key-mint kills startup; job/hit mints 500. security.rs:213
  asserts "the server ships in a Linux container" — the Windows payload contradicts it.
- CI never catches it: server.yml is Linux-only; the release chain's Windows leg builds +
  smoke-tests the GUI payload only.
**Fix:** a Windows randomness source (`BCryptGenRandom`/`getrandom` behind `cfg(windows)`),
keeping the "report refusals, never paper over" law. (Nov-2026 deferral of "/dev/urandom
pooling" was about read performance, not this.)

### 1.3 Documented degraded build is broken: a fresh clone WITHOUT `Vendor/llama` does not build — `crates/runtime/build.rs` + `crates/services` + runtime tests/examples
build.rs:5-7 promises "a fresh clone builds" when `Vendor/llama` is absent
(`cfg(llama_unavailable)` compiles the embedder out). Measured false (clippy, exit 101):
`crates/services/src/index_service.rs:45`, `search_service.rs:31`, `worker.rs:18` import
`LlamaEmbedder`/`model_info`/`VECTOR_VERSION` unconditionally, and runtime's own
`tests/index.rs:58`, `tests/corpus.rs:318`, `tests/reference_vectors.rs:17`,
`examples/embed.rs:9` do too. Either finish the degradation (gate or stub the consumers) or
correct the promise and make the vendor step unmistakable.

## 2. MED

### 2.1 Portability cluster (Windows ships today)
- **Path-separator containment** — `crates/server/src/targets.rs:301, 350`, `main.rs:3130, 3141`:
  containment checks string-suffix with `"/"`; Windows canonicalize returns backslash/`\\?\`
  paths → `media_file` 404s everything, `target_for_path` always MAIN. `fold` also drops
  `Component::Prefix` (drive letters vanish).
- **CLI home fallback** — `crates/cli/src/main.rs:561-567, 586-592, 606-608`: HOME/XDG with
  `.` fallback, no `USERPROFILE` anywhere (grep-verified repo-wide) → native-Windows index
  becomes cwd-relative. check-windows-package.sh passes only because MSYS sets HOME.
- **Three inconsistent HOME fallbacks** — `services/src/search_service.rs:83` → `""`,
  `runtime/src/models.rs:398` → `.`, `core/src/paths.rs:304` → `/root`. Unify in one
  `home()` in core (HOME → USERPROFILE → fail loudly).
- **Windows liveness check can delete live scratch** — `services/src/index_service.rs:1074-1087`:
  `is_gone()` maps `ERROR_ACCESS_DENIED` to "process gone" → scratch cleanup could delete
  another live process's dir. Unknowable liveness = alive.
- **Git filter degrades silently on Windows** — `core/src/crawler.rs:210-245`: hardcoded
  `/usr/bin:/bin` + `/dev/null` env; on Windows the git-kept-files filter stops applying
  with no signal the index shape changed. Resolve via `paths::find_program("git")`.
- **Shell half-applies the empty-env filter** — `shell/src-tauri/src/options.rs:142-152`: the
  XDG arm filters empty strings; the `LOCALAPPDATA`/`HOME` arms don't → empty HOME yields a
  cwd-relative index path.

### 2.2 Server stalls / worker starvation
- **StatusCache holds its Mutex across a 60 s subprocess** — `server/src/main.rs:130-147`:
  a wedged engine serializes /status, /health, /targets behind one lock (plus a double clone).
  Single-flight the miss-fetch outside the lock.
- **Blocking `std::fs` on tokio workers in the media path** — `server/src/main.rs:894, 1024,
  1108, 1137, 3160`; `media.rs:313-331` synchronous 1 MiB reads in span_stream's poll (the
  code itself cites davfs2/FUSE short reads). The 200 path uses tokio::fs; the 206 path
  doesn't. `spawn_blocking` (or tokio::fs) for both.

### 2.3 Wrong env var in the faces-service CLI default
`cli/src/main.rs:257-262` defaults `--faces-models` from `DIGUP_MODELS_DIR`, but the
runtime's one models env is `DIGUP_MODELS` (`runtime/src/models.rs:331`, `usage.txt:79`);
`DIGUP_MODELS_DIR` is only the compose host-bind var. `face_service.rs:320/325` has no
locate() fallback → unset `DIGUP_MODELS_DIR` = cwd-relative ONNX path, confusing failure,
even when the documented `DIGUP_MODELS` points at the weights. Fix: default to `MODELS_ENV`.

### 2.4 Redundancy worth fixing now
- **`DEFINERS` word list duplicated verbatim** — `core/src/code.rs:393-431` +
  `code_lookup.rs:27-61, 141-143`: the 33-word array + `defines_something` in two pub/live
  copies; silent drift risk on the one Swift list they mirror. Keep one home.
- **Info-JSON parse inlined 3×** — `core/src/searcher.rs:630-647, 1331-1348` + private
  `IndexStore::parse_info` (index_store.rs:1834). Parity-sensitive behavior in three places;
  make `parse_info` the one home.
- **Python docs describe a retired layer as current** — one sweep needed (details in §3.7):
  server/README.md:3-4, 63, 328-332; test_api.py:3; test_api_docs.py:3-5 (claims "no engine,
  no corpus, no container" — the fixture now spawns the live server); test_cli.py:29;
  test_media_ui.py:7; engine/cli.py:35; Dockerfile:350, 386; API.md:28. This repo treats
  docs as the compatibility promise, so vocabulary rot after the FastAPI/Swift retirements
  is contract-relevant.

### 2.5 Search hot-path clones / N+1
- `services/src/search_service.rs:973, 988-992`: full roots/skipped/types vectors cloned per
  search request; `Arc`-share them.
- `services/src/face_service.rs:727-790`: pending-faces review does `row_of` per output row
  (up to 500/request); batch the IDs.

### 2.6 Panic hygiene
- `services/src/index_service.rs:951`: `Duration::from_secs_f64(linger)` panics on
  negative/NaN — filter/clamp.
- `core/src/face_store.rs:916`: `partial_cmp().unwrap()` panics on NaN cosine from a corrupt
  face blob; the crate's own convention is `unwrap_or(Equal)`/`total_cmp`.
- `runtime/src/face.rs:177-179, 136-143`: `partial_cmp().unwrap()` + unchecked indexing on
  model output (mitigated: sha256-pinned models; one-line `get`/`filter_map` removes it).

### 2.7 Unsafe hygiene (low-impact, real shape)
- `shell/src-tauri/src/clipboard.rs:33, 123`: `GlobalLock` result written through with no
  null check, while the adjacent `GlobalAlloc` *is* null-checked; the SAFETY comments omit
  it. Practically never fails, but it is an inconsistency in otherwise careful unsafe code.
- `core/src/crawler.rs` git env (§2.1) doubles as an unsafe-adjacent hardcoding item.

### 2.8 Deploy/CI correctness drift
- **`scripts/rust/audit.sh:161-162` validates compose files that don't exist** —
  `docker-compose.rust.yml`/`.rust.nvidia.yml` are gitignored local-only files (`.gitignore:93`);
  on any clean checkout the compose leg of the repo's own audit always fails (`ok=0` →
  "a compose shape does not validate"). Point the leg at the real shapes or delete the two
  lines; README.md:121,130 carry the same stale names. An audit that cries wolf trains
  operators to ignore it.
- **`CUDA_ARCHS:-native` default contradicts the repo's own measured header** —
  `deploy/docker-compose.nvidia.yml:45`, `all-in-one.yml:64` default to `native`, while the
  same file's header (nvidia.yml:17-18) and deploy/README.md:66 record "apt cmake 3.22.1
  rejects 6.1/native" (measured 2026-11-04). The documented GPU path
  (`--profile nvidia up --build`) dies at CMake configure on the repo's own builder. CI is
  unaffected (server.yml:571 passes an explicit list). Make the default a safe fat list or
  force explicitness.

## 3. LOW

### 3.1 crates/core
- `index_store.rs:57, 1178, 1188` — v7 abs-path CASE SQL verbatim 3× despite `abs_path_sql()` existing.
- `index_store.rs:239-240` — dangling mid-sentence doc fragment on `migrate_plan`.
- `index_store.rs:2419-2445` — dead `pictures_drawn` branch (`draws_pictures = false`).
- `crawler.rs:633-636` — unreachable hidden-name check (538-545 already skips).
- `face_store.rs:388-392` — sole interpolated `DELETE IN` vs the file's placeholder pattern
  (ids are internal i64s; consistency, not injection).
- `code.rs:689-691` — `languages()` full-map clone, test-only caller, and its doc claim
  "engine callers use it" is false today.
- `index_store.rs:2584-2594` — unconditional `norm.clone()` on the FTS-insert hot path even
  when normalization is identity; compare-then-move.

### 3.2 crates/runtime + crates/services
- `indexer.rs:436` — dead `summary.unchanged += 0` no-op.
- `mcp.rs:429-433` — both branches of the version check yield the same constant.
- `search_service.rs:333` — pub `hit_fields` wrapper with zero callers (tests included).
- `search_service.rs:849, 1064` — negative `limit` casts wrap to huge usize; the sibling
  handler (`face_service.rs:890-894`) does `.filter(|n| *n > 0)` right. Adopt the sibling pattern.
- `crashnotes.rs:32-34, 102` — `static mut` reads: compiles on edition 2021, hard error under
  2024; migrate to `AtomicPtr` preemptively.
- `runtime/examples/{face_spike,face_embed_crops,ocr_probe}.rs` + doc comments
  (`models.rs:138`, `ocr.rs:268`) — `/tmp/opencode/...` scratch defaults from the author's
  workflow; examples should use env vars or placeholders.
- `watchdog.rs` — memory watchdog reads `/proc` only; no-op on macOS/Windows (documented
  in-code; recorded so the campaign shows it was seen and accepted).

### 3.3 crates/server + crates/cli
- `security.rs:463-467` — `read_auth` still prod-dead (test-only) while its poison-carry
  pattern is inlined at ~20 sites (current state of the Nov deferral); `main.rs:39` carries
  `#![allow(dead_code)]` for it.
- `service.rs:183-185` — `SearchService::running()` zero callers.
- `protocol.rs:489-504 vs 520-534` — 16-line timeout-error block duplicated verbatim
  (pinned parity string — drift risk).
- `validate.rs:259-263` — the `person` doc paragraph sits on `check_taken_window` (belongs
  on `check_person`).
- `cli.rs:140-144`, `targets.rs:64-68` — regex compiled per call (6× per status answer on
  cache miss; per registry row); `OnceLock<Regex>`.
- `media.rs:276` — `start + MAX_RANGE_SPAN - 1` can overflow on huge network-supplied `start`
  (debug panic, release wraps; wire answer still 416 — verify).

### 3.4 crates/native + crates/platform
- `ffmpeg.rs:19-21` — dead `find` wrapper, zero callers repo-wide (real lookups use
  `paths::find_program`).
- `media.rs:753` (+`:596`) — no-op `let _ = Path::new(&dir);` propping up an orphan import.
- `build.rs:45-52, 65-73` — the "once pdf.rs exists" conditionals are permanently true
  (file committed); comments + fingerprint rationale stale.
- `media.rs:308-344 vs 416-452` — `keyframes`/`sample_moments` duplicate ~50 lines of
  ffmpeg-args/read_dir/sort scaffolding, **already drifted** in the `max_frames` guard
  (`:303` vs `:412`). Factor the decode-and-list step.
- `pdf.rs:181-219 vs 307-339` — `with_document` and `open` copy the same security-relevant
  open/cap/password sequence; build one on the other.
- `crates/platform` — zero-code workspace member whose stated job landed in `crates/native`;
  its cited `ARCHITECTURE_MAP.md` doesn't exist in the repo. Delete the crate (and the
  member/alias lines) or give it its first real reader.
- `exif.rs:150-157, 597` — a crafted date-tag `count` makes `bytes()` allocate a file-sized
  Vec before the 2 MB block cache refuses (bounded by file size, no budget check); cap the
  count (dates ≤ 25 bytes) or route through the decode budget.
- `cvops.rs:87` — `resize_linear` panics on w=0 via pub-API misuse (unreachable from files;
  every decoder rejects zero dimensions). Early-return on `w == 0 || h == 0`.

### 3.5 shell (Tauri + UI)
- `main.rs:3642-3644` — comment claims the faces bridge "speaks `verb:` to `faces_ask`":
  `faces_ask` exists nowhere; faces.js:24 actually speaks `op:` to `ask`. Doubly wrong
  comment — would mislead anyone pinning the bridge.
- `helper.rs:364-369` — identical 3-line doc block duplicated verbatim above `run_scoped`.
- `lib.rs` — one blank line; no tests dir, zero `digup_shell` consumers: cargo builds an
  empty lib target for nothing.
- `ui/{results,settings,setup}.js` — `bytes()`/`element()` duplicated verbatim across pages
  with no home comment (faces.js:9-10 proves the convention exists).
- `setup.js:555` — local `firstTime` shadows the module-level wizard flag (line 21).
- `main.rs:2354-2357` — error says "not in a dev run" on macOS, where the real reason is the
  platform (UI hides the control, so unreachable through the app today).
- `ui/results.js:265-270`, `ui/faces.js:60-74` — render caches never evict; keys include the
  requested pixel size, which churns on window resize/DPR change (slow leak-shaped growth).
  Bound them (LRU) or clear on size change.

### 3.6 Python server/worker
- `server/IMPLEMENTATION_STATUS.md:337-2650` duplicated verbatim at `2651-4964` — 2,314
  lines, diff-verified, 48 duplicate headings, in a file that opens "One document, kept
  current … Newest first". Delete the second copy.
- `test_mcp.py:261, 289, 311, 363, 387, 580` — the relay strip-compare block copy-pasted
  6×; the windowed variant (363-367) forgets to pop `warning` — a latent flake the siblings
  don't have. One helper.
- `test_integrations.py:50` + `test_targets.py:47` — `audit_lines` defined verbatim twice;
  support.py should own it.
- `test_jobs.py:60`, `test_v6_migration.py:31`, `test_targets.py:416` — three near-identical
  job-poll helpers; the final-state set is a protocol fact triplicated.
- `engine/config.py:43-46, 58-61, 96-99` — the excludes-appending idiom 3× (one comment
  duplicated verbatim); test_integrations.py:315 exists to keep them in sync — one method.
- `test_security.py:83` — unused `corpus, index` fixture params (same class: test_api.py:401
  re-imports `_cfg` already imported at :25).
- `docker/Dockerfile:192, 367` — `digup --help | sed -n '2p'`: the file's own comments say
  line 2 is blank and '2p' "proves nothing"; the payload stage already switched to '1p'.
- `server/README.md:44-46` contradicts `pyproject.toml:28` (addopts already deselects
  `slow`; README says plain pytest includes it) and cites "the slow marker's test" (there
  are two) plus a stale "75 tests" count (203 collected).
- `test_api.py:416-417, 462-463, 484-485` — missing blank lines between top-level defs.
- `worker/pyproject.toml:9-10` + `digup_worker.py:66` — pins Apple-only `mlx`/`mlx-vlm`
  with no platform guard or note; `uv sync` fails opaquely on Linux/Windows. Add a
  "macOS only" marker/comment (dev-tool gap, not a gate gap).

### 3.7 Deploy/scripts/CI
(the two MED items are in §2.8)
- `scripts/testbed/sample_real.py` — dead script that copies the operator's REAL
  Desktop/Documents/Downloads (macOS-only tooling, no caller anywhere). Delete, or move under
  a marked `scripts/manual/`.
- `packages.yml:58` — the only remaining curl-pipe-shell in the workflows; the other five
  rustup sites use download-then-exec with `--proto '=https'` guards. Match the sibling pattern.
- `rust-release.yml:466`, `packages.yml:493,497` — tokens ride git URLs in process args and
  persist in `.git/config` (masking hides logs, not `ps`/on-disk config). Use a credential
  helper so the URL never contains the secret.
- `rust-release.yml:148,359,374` — `--help | sed -n '2p'` smoke checks report sed's exit
  status and line 2 is blank; the repo's own Dockerfile:126-131 and package-windows.sh:47-48
  already document/implement the correct non-empty capture. A dead binary can ship green —
  the exact failure class (loader death) the Dockerfile comment records. Capture-and-test
  non-empty, or `set -o pipefail`.
- `docker-compose.lan.yml:9-11`, `all-in-one.yml:49-50`, `deploy/README.md:70` — stale "the
  server has NO authentication" wording contradicts the bearer-token layer the repo itself
  ships (`docker-compose.yml:88-93`); reword to "no auth by default — set the token vars
  before exposing to a LAN".
- `deploy/README.md:110,113` — `DIGUP_SERVER_ALLOWED_ORIGINS` and `DIGUP_SERVER_STATUS_TTL_S`
  are documented and read by the server (security.rs:396, config.rs:443) but appear in no
  compose environment block or the Dockerfile → silently ignored on compose shapes (their
  sibling tuning vars all have readers). Add them to the base environment block.
- `deploy/README.md:101` — `DIGUP_REGISTRY` documented but read by nothing
  (docker-compose.ghcr.yml:23 hardcodes the registry). Wire it or drop the row.
- `docker-compose.yml:45-46` — comment says the toolchain floor is 1.88; Cargo.toml:24 says
  1.89. Reference the manifest instead of restating the number.
- `server.yml:119-120` — identical comment line twice.
- `docker-compose.nextcloud.yml:116-142` vs `all-in-one.yml:119-142` — the dav service
  mirrored across both Nextcloud shapes (comments already drifting); `server.yml:140-155`
  vs `:494-509` — vendor-build step duplicated (publish copy differs only by its cache
  step). Acceptable with CI coverage; extract shared fragments if they grow.
- `docker-compose.nextcloud.yml:145`, `all-in-one.yml:145` — floating `nextcloud:28-apache`
  tag in the two shapes that run a real third-party stack; the repo hash-pins Actions by SHA
  everywhere else. Pin a digest or document that production must set `DIGUP_NEXTCLOUD_TAG`.
- CI cache gaps (wall-clock, not correctness): ci.yml engine job runs the whole workspace
  test with no cargo cache (the shell job below has one); rust-release.yml:214-217 builds
  the test image with no `cache-from/to` (server.yml's publish uses `type=gha`);
  packages.yml caches ffmpeg but not Vendor/llama.

## 4. Unsafe inventory — sound everywhere

All `unsafe` sites audited in every pass; **no unsound block found**:
- core: 5 sites (realpath, mktime/localtime_r, u64_at bounds, estimator transmute) — sound, documented.
- runtime: llama.cpp FFI + the three `unsafe impl Send/Sync` on lock-guarded state
  (search_service.rs:90, face_service.rs:96, index_service.rs:213) — lock-guarded, verified
  by grep; risk is future edits bypassing the lock (optional: single-door accessor).
- native: pdf.rs/stb.rs FFI — reader-lifetime ordering, lock law, and free-pairing audited
  block-by-block; malformed-input tracing found no panic/UB reachable from crafted files
  (only §3.4's two bounded edges).
- server/cli: narrow justified FFI (flock writer locks, SIGTERM kill, cfg(unix) signal re-raise).
- shell: windows-sys job object, wayland, hotkey — SAFETY comments match the code; the one
  omission is clipboard.rs's unchecked `GlobalLock` (§2.7).

## 5. PII sweep — clean, with notes

**No real emails, tokens, API keys, or private keys anywhere.** Secret-pattern hits are all
synthetic fixtures (`crates/runtime/tests/fixtures/index-repo-id_ed25519` = base64 "myKey";
`scripts/testbed/make_code.py` generates fake keys to exercise the code scanner). `/home/me`,
`/home/dev` are generic fixtures; `example.org`/`example.invalid` are placeholders; face
fixtures (Merkel/Obama/Trump) are Wikimedia public figures with licenses + source URLs in
`crates/cli/tests/fixtures/faces/manifest.json`; corpus media is Commons-licensed with
attribution in `server/tests/corpus/manifest.tsv`; native fixtures are licensed fonts +
synthetic media.

Remaining items (all low, all judgment calls):
- **Hostname `ai-ubuntu-computer`** in comments: `core/src/zipfile.rs:1071`,
  `core/src/searcher.rs:2043`, `services/src/search_service.rs:1521`,
  `server/tests/test_faces.py:8, 49, 615` + throughout IMPLEMENTATION_STATUS.md —
  generalize to "the dev box"/"the measured box".
- **First names in synthetic fixtures**: `laura1/laura2.jpg` + "Laura" face name in
  `services/src/search_service.rs:1933-1979`; "Priya" in the perf sentence at
  `services/src/speed.rs:104` — rename to neutral.
- **Personal handle in a test fixture**: `shell/src-tauri/src/updates.rs:402-403` pins
  `ARahim3/DigUp` release URLs while production uses `Ocean572/DigUp-RS` — stale fixture
  embedding a personal account; use a neutral fixture.
- **Author's own data paths in docs/examples**: `$HOME/Projects/digup-data/...` in
  server/README.md:36-37, 75-76, 114-117, server/tests/proof.sh:12-13,
  server/tests/corpus2/README.md:23-24; `/tmp/opencode/...` in runtime examples (§3.2) —
  gpu-handoff.sh:40 shows the neutral shape (`${DIGUP_DATA:-$HOME/digup-data}`).
- **Git history carries upstream contributor identities** (real names + emails in commit
  metadata, inherited from ARahim3/DigUp). Normal for an open repo; flagged so the decision
  is explicit — history filtering would rewrite every commit.
- Website/docs attribute upstream authorship (`site.toml` author = Abdur Rahim, upstream
  link; bundle id `com.abdurrahim.DigUp`) — intentional branding, correct.

## 6. Cross-cutting observations

- **No TODO/FIXME/HACK/XXX anywhere** (grep-verified repo-wide). **No commented-out code**
  (heuristic scan: zero real hits). **No stray debug output**: every println! is `#[cfg(test)]`
  or `debug_assertions`/launch-flag gated.
- **Line endings**: `.gitattributes` pins LF repo-wide; no CRLF shell scripts; exec bits
  correct on all committed `.sh`.
- **CI matrix**: engine/server CI is Linux-only; packages.yml builds Windows/macOS artifacts;
  rust-release.yml runs gates on Linux and builds payloads per-OS. The Windows runtime
  behaviors in §2.1 are therefore unguarded by CI — a Windows test leg (even a smoke that
  exercises `digup-server.exe` mint paths) would close the gap.
- **Parity discipline is exceptional** — nearly every behavioral choice carries a measured
  Swift reference and a pinning test; pinned literals were not flagged as hardcoding. The
  main drift risks are the duplications in §2.4/§3 (three homes for one law).
- **Docs are treated as the contract** (API.md:1-8) — which is exactly why §2.4's vocabulary
  rot and §3.6's stale numbers matter more here than in a typical repo.

## 7. Per-area verdicts

- **crates/core** — good shape; the two word.rs panics (§1.1) are the only high items; all
  unsafe sound; parity discipline strong. (13 findings, 1 high.)
- **crates/runtime + crates/services** — no high items; portability/consistency cluster
  (§2.1) is the real work; all Send/Sync impls sound. (No high; 3 med clusters.)
- **crates/server + crates/cli** — high health otherwise; the Windows trio (§1.2, §2.1) is
  the actionable cluster since that payload genuinely ships; poison-carry law consistent;
  bounded caches/queues; honest error mapping.
- **crates/native + crates/platform** — healthy; FFI disciplined; no crafted-file panic/UB;
  small redundancy items + the zero-code `platform` crate. (No high/med.)
- **shell (Tauri + UI)** — good shape; security-critical surfaces (ask allowlist, faces
  consent wall, capabilities, CSP) correct and documented; ten small blemishes, all
  one-to-three-line fixes. (No high/med.)
- **Python server/worker** — disciplined harness, deadline-bounded waits, no mocks, no
  unsafe code; dominant issue is post-retirement vocabulary rot (§2.4) + small duplication.
  (No high; 1 med.)
- **deploy/scripts/CI** — no high items; unusually well-kept surface (SHA-pinned actions,
  hash-verified downloads, no `run:`-block injection, no swallowed failures, no new PII).
  The real problems are drift-type: the audit's compose leg always fails on a clean checkout,
  the CUDA overlay's default contradicts its own measured header, and the smoke checks can
  pass on a dead binary.
- **website** — skimmed: site.toml facts consistent, build.py self-contained (uv script,
  GitHub-API-driven changelog/downloads), no PII; space.json is viz data. Nothing actionable.

## 8. Recommended fix order (for tomorrow)

1. **§1.1** word.rs panic guards — the only crash-on-untrusted-input item; two small hunks +
   a pinning test with a crafted 424-byte WordDocument stream and a 1-byte CLX tail.
2. **§1.2** Windows randomness — `cfg(windows)` source for `random_hex12`/`urlsafe_token`;
   a Windows smoke that exercises a mint closes the CI gap.
3. **§1.3** degraded build — either gate/stub the services+tests imports or correct the
   build.rs promise; decide which, then make `cargo build` green on a vendor-less clone.
4. **§2.1** Windows portability cluster (path containment, home fallbacks, liveness, git env,
   options.rs filter) — one coherent pass; unify the HOME fallbacks in core first.
5. **§2.8** audit.sh compose shapes + CUDA_ARCHS default — both are booby traps in the
   deploy story the README documents.
6. **§2.2/2.3/2.4/2.5/2.6** server stalls, env-var fix, the two duplications, clones,
   panic hygiene.
7. **The LOW pass** as a single tidy-up round (§3.1-§3.7), PII-neutralizing the
   hostname/first-name/handle strings (§5) in the same pass.

Suggested verification per fix: the project's own gates (`cargo clippy --workspace
--all-targets -D warnings` + `cargo test --workspace` with the §0 suite env) plus the
Python contract suite for anything touching wire bytes.
## 9. Fix status — overnight campaign 2026-12-13 (all 84 items)

Waves: W1 core/native/platform/python (commit `2feb8a1`); W2 services/runtime + server/cli +
shell; W3 deploy/scripts/CI + the cross-cutting HOME unification (final commit). Gates below
were re-run on the FINAL tree, not per wave.

### HIGH
- §1.1 word.rs — FIXED: FIB guard raised to 0x1AA, `kind_length` turns the 1-byte CLX tail into
  `corrupt_piece_table()`, two pinning tests (424/425-byte streams, 1-byte tail).
- §1.2 Windows randomness — FIXED: one `security::system_random` (HOME of both mints):
  `/dev/urandom` on unix, raw-FFI `BCryptGenRandom` on Windows (no new dependency). The Windows
  path is UNCONFIRMED on this box (no Windows C toolchain for a cross-check); Linux gates pass.
- §1.3 degraded build — FIXED: `worker::new_embedder` door + `crates/services/build.rs` and the
  cli's build.rs repeat the vendor check; consumers gated; `DIGUP_LLAMA_DIR=/nonexistent
  cargo check --workspace --all-targets` PASSES on the final tree.

### MED
- §2.1 cluster — FIXED: `targets::contains`/`relative_to` component logic (POSIX bytes pinned,
  Windows case-folded), `fold` carries the drive prefix; HOME unified in ONE `core::paths::home()`
  (HOME → USERPROFILE → None, no silent fallback; cli refuses loudly, the daemons answer in their
  own shape); `is_gone()` maps only the not-found class; git filter via `paths::find_program` +
  one `git_missing` signal (W1); shell options.rs empty-env filter on all arms.
- §2.2 — FIXED: StatusCache single-flight outside the lock; `file_response`/`media_file`/
  `static_file` ride `tokio::fs` (206 path included); `span_stream` is `AsyncRead` (piece sizes
  pinned by the media tests); tokio `io-util` feature added.
- §2.3 — FIXED: `DIGUP_MODELS` literal + twin comment (the CLI links no runtime crate).
- §2.4 — FIXED: DEFINERS (`code_lookup::defines_something`), `parse_info` merged (diffed first),
  `abs_path_sql()` composed (byte-identical), python helpers consolidated (W1).
- §2.5 — PARTIAL: state clones → Arc handles; face N+1 SKIPPED — batching needs a core ids-query
  and core was out of that agent's scope; follow-up: one `face_rows_by_ids` in core + map-precompute.
- §2.6 — FIXED: linger clamp (non-finite/negative → 0), face.rs `unwrap_or(Equal)` + `get()`,
  crashnotes atomics (publish-before-install kept), dead `summary.unchanged += 0` gone;
  `hit_fields` wrapper SKIPPED — review wrong: two internal callers (search_service.rs:1013,1181);
  negative-limit casts → the sibling `.filter(|n| *n > 0)` (note: `limit:0` now falls to 40,
  matching the sibling — recorded, wire-irrelevant).
- §2.7 — FIXED: both `GlobalLock` null-checked, faces-bridge comment rewritten, duplicate doc
  block deleted, `lib.rs` deleted (zero consumers), home comments on the bytes/element copies,
  `t0`/`b0` rename, platform-truthful macOS message, render caches LRU-capped at 200,
  updates.rs fixture neutralized.
- §2.8 — FIXED: audit.sh compose leg validates only shapes in git (stale names also fixed in the
  ROOT README.md — the task's deploy/README.md path was misattributed, grep-verified);
  `CUDA_ARCHS` default → server.yml's fat list (measured apt-cmake fact in the comment).

### LOW
- §3.1 — FIXED (7/7; `pictures_drawn` KEPT provisional — its own doc names the enabling
  condition, comment added; not deleted).
- §3.2 — FIXED (mcp constant, examples env-driven, PII; `hit_fields` exception above).
- §3.3 — FIXED: auth reads/writes routed through `read_auth`/new `write_auth`; the crate-level
  `allow(dead_code)` KEPT — its comment attributes it to protocol's `call` check-false seam, not
  to read_auth; `running()` deleted; `timeout_error` deduped (bytes pinned); `person` doc moved
  onto `check_person`; regexes → `OnceLock` (targets) + a pattern-keyed cache (cli); media
  `saturating_add` on the span cap.
- §3.4 — FIXED (8/8; platform crate deleted; the keyframes/sample_moments guard drift RECORDED,
  not changed).
- §3.5 — FIXED (10/10).
- §3.6 — FIXED (12/12; Dockerfile sed legs dropped — they lacked pipefail, so only the
  `/dev/null` gate ever counted).
- §3.7 — FIXED (13 items: compose legs, fat CUDA list, sample_real.py deleted, curl-pipe-shell,
  credential helpers, non-empty smokes, auth wording, two compose env vars, DIGUP_REGISTRY wired,
  floor comment → manifest, dup comment, CI caches ×3; nextcloud floating tag DOCUMENTED —
  `DIGUP_NEXTCLOUD_TAG` was already parameterized, a digest pin is unverifiable offline; dav/
  vendor duplication left per the review's own "acceptable with CI coverage").
- §5 PII — FIXED repo-wide (hostname/first-name/handle/data-path strings neutralized).

### Gates (final tree, 2026-12-13)
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS.
- `cargo test --workspace`: 396 passed / 0 failed / 5 ignored.
- Degraded (`DIGUP_LLAMA_DIR=/nonexistent`) `cargo check --workspace --all-targets`: PASS.
- `shell/src-tauri` `cargo check`: PASS.
- Python contract suite: **210 passed / 0 failed / 2 deselected** on the final tree
  (faces/ocr feature build, `DIGUP_SERVER_UI`, face packs per CI's pinned recipe; the log is
  `/tmp/opencode/review-2026-12/contract-final.log`).

### Unconfirmed / follow-ups
- Windows runtime behavior (§1.2 BCrypt, §2.1 containment/liveness/fold, shell Windows arms):
  type-checked only where the toolchain allows; the cross-target check dies in digup-native's
  build.rs (no Windows C compiler on this box). Everything Windows stays UNCONFIRMED at runtime.
- Face N+1 batching (§2.5) — needs the core ids-query; deliberately not half-done.
- Pre-existing observation: `server/uv.lock` carries a stale version field (0.8.0→0.9.6 bump by
  `uv sync`); reverted after each sync, left for the owner.
