# Capture dates — the Calendar filter (canon, 2026-12-01)

The user's ask: a **Calendar** button right of People; a *from* date and a *to* date; a search then
answers only the files **taken in that window**, and the semantic search runs over the window
(the pool law — the window's own z, not the whole field's winners kept by a post-filter). The
instruction on collecting dates: *"collect information about date the same way that photoprism and
immich does this."* This file is the binding precedent list, the storage decision with its measured
numbers, and the semantics the engines and the UIs must agree on.

## 1. The precedence, measured against the two systems named

**PhotoPrism** — `internal/meta/exif.go`, read 2026-12-01, quoted:

```go
var exifDateTimeTags = []string{"DateTimeOriginal", "DateTimeCreated", "CreateDate", "DateTimeDigitized"}
var exifSubSecTags   = []string{"SubSecTimeOriginal", "SubSecTime", "SubSecTimeDigitized"}
const exifModifiedTag = "DateTime"   // tag 0x0132: "when the file was last changed", NOT a capture tag
```

First non-zero tag wins; `TakenNs` is the first SubSec tag with a positive integer; `DateTime`
(0x0132) becomes `ModifiedAt` and nothing else; the last resort inside EXIF is the **GPS
timestamp** (UTC); the time zone comes from the GPS position (`tz.Position`); **IFD1 (thumbnail)
values never override IFD0** (their issue #2231). Their whole-library ordering, from their own FAQ:
metadata → **original file names** → file-system modification time.

**Immich** — `server/src/services/metadata.service.ts`, read 2026-12-01, quoted:

```ts
'SubSecDateTimeOriginal', 'SubSecCreateDate', 'DateTimeOriginal', 'CreationDate', 'CreateDate',
'MediaCreateDate', 'DateTimeCreated', 'GPSDateTime', 'DateTimeUTC', 'SonyDateTime2',
```

`modifyDate: stats.mtime`; a zone-less EXIF string is the **wall clock** (`setZone('UTC',
{keepLocalTime:true})`); the fallback is *"earliest of file creation and modification"*
(`stats.birthtimeMs ? Math.min(mtimeMs, birthtimeMs) : mtime`) and their log says so; their own
comment records that **Linux exposes no birth time** ("FileCreateDate is not available on linux").

**DigUp's chain** — this order, and the source is stored per file as `info.taken_from` (the label is
relayed in every hit; the UI says which files are only dated by file time, PhotoPrism's law for
calendar albums):

| label | source |
|---|---|
| `exif` | EXIF `DateTimeOriginal` (0x9003) → `DateTimeDigitized` (0x9004) → `DateTime` (0x0132, IFD0 — ExifTool's `CreateDate`, PhotoPrism's `ModifyDate`: the last-resort capture reading, labeled); fraction from `SubSecTimeOriginal` (0x9006) → `SubSecTime` (0x9005) → `SubSecTimeDigitized` (0x9007); **IFD0 wins over IFD1** |
| `gps` | GPS `DateStamp` (0x0011) + `TimeStamp` (0x0007), UTC |
| `container` | ffprobe's format metadata `creation_time` (video, audio — the container's own creation stamp, ISO 8601 with its zone) |
| `name` | the file's own name: `YYYY-MM-DD`, `YYYY_MM_DD`, `YYYY-MM-DDTHH:MM:SS`, `YYYY-MM-DD HH:MM:SS`, `YYYYMMDDHHMMSS`, `YYYYMMDD`, only in a sane range (1970 … today + 2 days) — PhotoPrism ranks names above the file system |
| `file` | the file's modification time (`files.mtime`). Immich's earliest-of-birth-and-mtime needs a birth time Linux does not expose; on Linux that IS mtime |

Recorded gaps, named rather than hidden: XMP sidecars (`xmp:CreateDate`, `photoshop:DateCreated`),
EXIF `TimeZone`/`OffsetTime*` tags, and Windows/macOS file birth time.

`info.taken` (the raw EXIF `DateTimeOriginal` string) is **unchanged** — the Swift-era relay,
byte-parity gates included. The new keys are additive: `taken_at`, `taken_from`.

## 2. Where the epoch lives — measured, not assumed

Measured on this box (ai-ubuntu-computer) against the **live app index** — a copy of
`~/.local/share/digup/index/index.sqlite`: `user_version = 7`, **173,225 files**
(136,398 image, 27,071 video, 4,819 doc, 4,783 pdf, 85 audio, 69 screenshot), **90,076 with an
EXIF `taken` string**. Query = the mask the search needs: the ids of the files in one year's window
(9,519 ids). Times are `python3 - sqlite3` wall-clock, first run after the cache is warm:

| shape | mask query | setup |
|---|---|---|
| parse `info.taken` at query time (`strftime`) | **81 ms** | none |
| epoch stored in `info.taken_at`, no index | **48 ms** | backfill 0.42 s |
| epoch in `info` + **expression index** on the JSON key | **2.3 ms** | index 0.08 s |
| epoch in a real `files.taken_at` **column** + index (a schema v8) | **2.1 ms** | column+fill+index 0.23 s |

**Decision: the epoch rides `info` (no schema change) with an expression index.** The indexed
shape is 2 ms, the unindexed shape is 48 ms per search — so the index is not optional. The
column is 2.1 ms and costs a **schema v8** plus a change to the byte shape of `FILES` (the parity
gate pins `USER_VERSION` and the `FILES` rows); the expression index reaches the same speed with
`PRAGMA user_version` **staying 7** and every pinned table's bytes untouched, so v8 is not spent
here. The counters law (v6) says the same thing from the other side: a hot numeric fact gets an
index, never a scan.

The one-time move, run on store open when `meta.taken_at_epoch` is unset (Rust, not SQL, because
the wall-clock→epoch conversion needs the machine's local zone): parse every stored `info.taken`
(EXIF chain semantics), write `taken_at` + `taken_from`, create `files_taken_at`, stamp the meta
key. 0.42 s at 173k rows; a store with no `taken` strings pays the index only. New files get the
keys at index time.

`CREATE INDEX files_taken_at ON files(cast(json_extract(info,'$.taken_at') as integer));` —
the query must spell the expression **exactly** this way, or SQLite scans.

## 3. Semantics: a window is a POOL

* `after` / `before`: epoch seconds, **inclusive**, and both optional (an open-ended window is a
  "since" or "until" search). The UIs send `YYYY-MM-DD`: `after` is that day's start, `before` is
  that day's end (23:59:59), so a pick of one day is that day.
* The window **pools** the search, exactly like `person:` (the pool law, round twelve): candidates
  are the window's files **and** the z-statistics see only the window's rows — modality means,
  pool mean, deviation. The answer carries `taken_from: {"from": …, "to": …, "from_day": …,
  "to_day": …}` naming the window it ran on (the engine's epochs plus their day spellings in the
  indexing machine's zone), so no consumer mistakes the numbers for the whole field's. Absent on
  an unwindowed answer.
* `under:` / `ext:` keep their pinned #178 post-keep shape (whole-field z, rows dropped after
  ranking). Window ∩ person ∩ under is the intersection of the pools — a file must satisfy all of
  them.
* A window that matches no file answers **no hits**, not an unscoped search (the empty-scope rule).
  `after > before` is a 422 at the API edge and a CLI refusal.
* Files dated by `file` (mtime, not capture) are **in** the window when their mtime is in it, and
  every hit names its source — `info.taken_from` on the hit's relayed `info` map (`exif` | `gps` |
  `container` | `name` | `file`), so a wall of "2019" answers scanned-by-mtime files honestly. They
  are never silently mixed in unlabeled. The label rides **inside `info`**, the map the engine
  already publishes: no surface mints a per-hit date field of its own (the "no invented numbers"
  law), and every `info` value stays a string — a JSON number in that map makes the engine's own
  `[String: String]` cast empty the whole thing, which is pinned
  (`the_capture_keys_stay_strings_so_the_info_map_survives`).

## 4. Verbs, endpoints, surfaces

* CLI: `--after`/`--before` (valued, `YYYY-MM-DD` or epoch) on `search` and `find-similar`.
* `search-service`: `search` and `find_similar` take `after`/`before`; the reply carries
  `taken_from` when a window ran, and the per-hit label rides where the engine keeps a file's
  facts — `info.taken_at` (the epoch, as a string) and `info.taken_from` (the source that named
  it), relayed inside each hit's `info` map. No surface adds a date field of its own, and the
  pre-Calculator `taken` key (`"2022:01:10 10:20:36"`) rides untouched beside them.
* `POST /api/v1/search`, `/api/v1/find-like`, and the MCP `search`/`find_like` tools: same names,
  same rules; a malformed date is the API's 422 shape, `after > before` is a 422 naming both.
* Desktop app: the **Calendar** chip sits right of People, opening a panel with two native date
  inputs (`from`, `to`), five quick ranges, **Apply** and **Any time**; the chip's own label is the
  active window (`2022.01.01 → 2022.12.31`, `from …`, `until …`, `Calendar: any time`). The web UI
  carries the same window right of the People dropdown as two native date inputs (a pick applies on
  the spot, `any time` clears it), same verb fields, same labeled z's: the footer line says
  `Taken <from_day> → <to_day> · N results`, and the shell's status line says the same. Panels carry
  **no scroller and no height cap** (the bundle-wide `test_media_ui` pin). The window is a
  files-side control on both fronts: the code side drops it, and it never pools a
  "find like this" (a pool is a text-search act — the same law the People filter states).
* The server never invents a date: the dates are the engine's, the counts are the engine's, and the
  window label is the engine's.
