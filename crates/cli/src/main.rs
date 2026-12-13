//! The `digup` binary — Rust port. Phase 2+ implements the one-shot CLI verb by verb; the
//! services (JSON-lines) land in Phase 3+.
//!
//! Implemented here: `speed` and `speed --model` (`main.swift:474-613`), which is how a Linux
//! machine learns where its model should run — the GPU measured against the processor, the
//! winner kept as `device` in `costs.json` beside the index. Everything else is the Phase-1
//! self-test: opening a v6 index and reporting it, so the workspace wiring stays visible.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use digup_services::costs::{MeasuredCosts, Speed};
use digup_services::emit;
use digup_services::speed as modelspeed;
use digup_services::system_load;
use unicode_segmentation::UnicodeSegmentation;

/// `usage` (main.swift:11-53): the CLI's own words, byte-for-byte (the Swift literal's
/// 4-space strip is baked into the file; Swift prints it verbatim).
const USAGE: &str = include_str!("usage.txt");

mod mcp;

/// `Arguments` (main.swift:59-95): known valued flags take exactly one value, repeated
/// ones collect a list, `--*` are bare flags, everything else is positional.
struct Arguments {
    flags: Vec<String>,
    values: BTreeMap<String, String>,
    lists: BTreeMap<String, Vec<String>>,
    positional: Vec<String>,
}

/// `Arguments.valued`: flags that need a value.
const VALUED: [&str; 31] = [
    "--index",
    "--limit",
    "--kind",
    "-n",
    "--zgate",
    "--z-gate",
    // The Calendar window (`docs/implementation/METADATA.md` §4): `search` and `find-similar`.
    "--after",
    "--before",
    "--word-weight",
    "--new-limit",
    "--linger",
    "--shot-tokens",
    "--code-stretch",
    "--encoder-idle",
    "--to",
    "--memory-limit",
    "--faces-models",
    "--faces-dir",
    "--det-model",
    "--emb-model",
    "--faces-consent",
    "--faces-tier",
    "--merge-threshold",
    "--collision-margin",
    "--model-idle",
    "--faces-workers",
    "--faces-min-faces",
    "--faces-min-score",
    "--time-limit",
    "--tries",
    "--when-quiet",
];

/// `Arguments.repeated`: flags that collect a list.
const REPEATED: [&str; 6] = [
    "--exclude",
    "--exclude-ext",
    "--code-root",
    "--code-exclude",
    "--in",
    "--ext",
];

fn main() {
    // The engine's Estimator counts PDF pages with PDFium (`PDF+Portable.swift:136`); install
    // the same library's count before any verb reads a folder.
    digup_native::pdf::install_pages_hook();
    let argv: Vec<String> = std::env::args().skip(1).collect();
    // main.swift:726 — no args, `-h`, `--help`, `help`: the usage text, exit 0. An
    // unknown command is the same text with exit 2 (the switch's default).
    match argv.first().map(String::as_str) {
        None | Some("-h") | Some("--help") | Some("help") => {
            println!("{USAGE}");
            return;
        }
        _ => {}
    }
    let args = match parse(&argv) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };
    let command = args.positional.first().map(String::as_str);
    // An app's helper goes when the app does (main.swift:717): the JSON-lines daemons and
    // the `--json` estimate watch their parent (ParentWatch); a manual run has a parent
    // that outlives them.
    if matches!(
        command,
        Some("index-service" | "worker" | "search-service" | "download-model" | "faces-service")
    ) || (command == Some("estimate") && args.flags.iter().any(|f| f == "--json"))
    {
        digup_services::parentwatch::start();
    }
    // Where this machine's speed check found its processor faster than its GPU, the model
    // runs on the processor (main.swift:725).
    if command != Some("speed") {
        let folder = args.index_folder();
        if digup_services::costs::MeasuredCosts::load(&folder)
            .speed
            .as_ref()
            .and_then(|speed| speed.device.as_deref())
            == Some("cpu")
        {
            // Degraded build: no backend to configure.
            #[cfg(not(llama_unavailable))]
            digup_runtime::set_cpu_only(true);
        }
    }
    // Queries are a few words: the processor encodes one in hundredths of a second, and
    // starts sooner than a GPU (an RTX 4050 laptop: a search from scratch 1.8 s on its i7,
    // 3.0 s on the GPU under Vulkan). Indexing keeps the GPU (main.swift:728, non-macOS).
    if command == Some("search-service") {
        // Degraded build: no backend to configure.
        #[cfg(not(llama_unavailable))]
        digup_runtime::set_cpu_only(true);
    }
    match command {
        Some("status") => {
            // `status(...)` (main.swift:398): the engine's own words — the server
            // parses these lines, so the shape is the contract.
            if let Err(e) = status(&args) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Some("speed") => {
            if let Err(e) = speed(&args) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Some("estimate") => {
            if let Err(e) = estimate(&args) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Some("index") => {
            if let Err(e) = index(&args) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Some("rehash") => {
            // B0's one-time retrofit: fill the content hashes the pre-B0 library never had.
            if let Err(e) = rehash(&args) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Some("search") => {
            if let Err(e) = search(&args) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Some("find") => {
            // `digup find <photo>` (#162/#121): "find like this".
            if let Err(e) = find(&args) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Some("show") => {
            // `show(...)` (main.swift #178): the stored segment text, no model.
            if let Err(e) = show(&args) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Some("mcp") => {
            // The Model Context Protocol front-end (stdio JSON-RPC): a thin client of
            // the same daemon the app spawns, relaying the engine's answers verbatim.
            if let Err(e) = mcp::mcp(&args, &argv) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Some("eval") => {
            if let Err(e) = evaluate(&args) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Some("worker") => {
            let text_only = args.flags.iter().any(|flag| flag == "--text-only");
            std::process::exit(digup_services::worker::worker_service(text_only));
        }
        Some("search-service") => {
            // searchService(_:) (SearchService.swift:379): the folders as the
            // daemon sees them, the idle seconds as the shell asked (`--encoder-idle`).
            let config = digup_services::search_service::SearchConfig {
                index: args.index_folder(),
                roots: args.positional[1..]
                    .iter()
                    .map(|p| digup_services::search_service::folder_url(p))
                    .collect(),
                skipped: args
                    .list("--exclude")
                    .iter()
                    .map(|p| digup_services::search_service::folder_url(p))
                    .collect(),
                types: digup_core::options::IndexOptions::extensions(
                    &args.list("--exclude-ext").join(","),
                ),
                code_roots: args
                    .list("--code-root")
                    .iter()
                    .map(|p| digup_services::search_service::folder_url(p))
                    .collect(),
                code_skipped: args
                    .list("--code-exclude")
                    .iter()
                    .map(|p| digup_services::search_service::folder_url(p))
                    .collect(),
                idle_seconds: args
                    .value("--encoder-idle")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(300.0),
                // The People-scoped search (round twelve): the faces home + consent
                // record ride the SAME flag spellings the faces daemon takes. Named =
                // the `person:` field can pool a search (read-only window, consent
                // re-checked per request); unnamed = the field refuses, plain searches
                // never touch the store.
                faces_dir: args.value("--faces-dir").map(url_path),
                faces_consent: args.value("--faces-consent").map(PathBuf::from),
            };
            std::process::exit(digup_services::search_service::serve(config));
        }
        Some("download-model") => {
            // downloadModel(_:) (DownloadModel.swift): the events are the contract;
            // it exits 0 on `done`, 1 on `error`.
            std::process::exit(download_model(&args));
        }
        #[cfg(feature = "faces")]
        Some("faces-service") => {
            // The faces verbs daemon (FACES.md Phase 2 §2): the faces' file rides
            // the device-side home `--faces-dir/<anchor-hash>/face.sqlite` (#195
            // privacy move), the ONNX pins are user-supplied in the models folder
            // (the license gate's posture), thresholds are the clustering knobs,
            // and the models unload after their idle window (Phase 2 §4).
            let models = args
                .value("--faces-models")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    // The runtime's ONE models env (`digup_runtime::models::MODELS_ENV`);
                    // the server publishes it on every helper spawn (`EngineConfig::env`),
                    // so the daemon's default must read the same name the server sets —
                    // spelled as a literal here because the CLI links no runtime crate.
                    PathBuf::from(std::env::var("DIGUP_MODELS").unwrap_or_default())
                });
            let emb = args.value("--emb-model").unwrap_or("").to_string();
            if emb.is_empty() {
                // No default embedder ships: face embedders ride the user-supplied
                // acceptance gate (FACES.md Phase 0 #1 + the consent gate).
                eprintln!(
                    "error: faces-service needs --emb-model (face embedders are user-supplied)"
                );
                std::process::exit(1);
            }
            let config = digup_services::face_service::FaceServiceConfig {
                index: args.index_folder(),
                faces_dir: faces_root(&args),
                models,
                det_model: args
                    .value("--det-model")
                    .unwrap_or("scrfd_10g_bnkps.onnx")
                    .to_string(),
                emb_model: emb,
                merge_threshold: args
                    .value("--merge-threshold")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0.5),
                collision_margin: args
                    .value("--collision-margin")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0.10),
                model_idle: args
                    .value("--model-idle")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(60.0),
                consent: args.value("--faces-consent").map(PathBuf::from),
                workers: args
                    .value("--faces-workers")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0),
                // The core law and the score floor (FACES.md 2026-11-23, Immich's
                // minFaces/minScore laws): defaults are Immich's shipped values
                // for the core law (3), and the detector's own gate for the
                // score floor (0.5 — a knob, not a change).
                min_faces: args
                    .value("--faces-min-faces")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(3),
                min_score: args
                    .value("--faces-min-score")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0.5),
                excluded_folders: args
                    .list("--exclude")
                    .iter()
                    .map(|folder| folder_url(folder).to_string_lossy().into_owned())
                    .collect(),
            };
            std::process::exit(digup_services::face_service::face_service(config));
        }
        Some("index-service") => {
            // indexService(_:) (main.swift:421): the media options and the code
            // index's overrides, the watchdog and the crash notes beside the index,
            // the decode budget the same limit (issue #182).
            let index = args.index_folder();
            let mut code_options = args.options();
            code_options.code = true;
            code_options.excluded_folders = args
                .list("--code-exclude")
                .iter()
                .map(|p| folder_url(p).to_string_lossy().into_owned())
                .collect();
            let config = digup_services::index_service::IndexServiceConfig {
                index: index.clone(),
                roots: args.positional[1..].iter().map(|p| folder_url(p)).collect(),
                code_roots: args
                    .list("--code-root")
                    .iter()
                    .map(|p| folder_url(p))
                    .collect(),
                options: args.options(),
                code_options,
                prune: args.flag("--prune"),
                backfill: args.flag("--backfill"),
                new_files_limit: args
                    .value("--new-limit")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(50),
                linger: args
                    .value("--linger")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(60.0),
            };
            // `&*` and not `<<`: a --memory-limit above 2^44 MB would overflow-shift
            // and trap in the helper's own setup (#182 review N1); saturating gives a
            // limit no file reaches, which is what such an argument means.
            let memory_limit = args
                .value("--memory-limit")
                .and_then(|v| v.parse::<u64>().ok())
                .map(|megabytes| megabytes.wrapping_mul(1 << 20))
                .unwrap_or_else(digup_services::watchdog::default_memory_limit);
            let time_limit = args
                .value("--time-limit")
                .and_then(|v| v.parse().ok())
                .unwrap_or(digup_services::watchdog::DEFAULT_TIME_LIMIT);
            digup_services::watchdog::Watchdog::new(&index, memory_limit, time_limit).start();
            digup_native::image::set_decode_memory_budget(memory_limit);
            digup_services::crashnotes::install(&index);
            std::process::exit(digup_services::index_service::index_service(config));
        }
        _ => {
            // main.swift's switch default: the usage text, exit 2.
            println!("{USAGE}");
            std::process::exit(2);
        }
    }
}

mod formats;

fn parse(argv: &[String]) -> Result<Arguments, String> {
    let mut flags = Vec::new();
    let mut values = BTreeMap::new();
    let mut lists: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut positional = Vec::new();
    let mut index = 0;
    while index < argv.len() {
        let argument = &argv[index];
        if VALUED.contains(&argument.as_str()) || REPEATED.contains(&argument.as_str()) {
            let Some(value) = argv.get(index + 1) else {
                return Err(format!("{argument} needs a value"));
            };
            if REPEATED.contains(&argument.as_str()) {
                lists
                    .entry(argument.clone())
                    .or_default()
                    .push(value.clone());
            } else {
                values.insert(argument.clone(), value.clone());
            }
            index += 2;
        } else if argument.starts_with("--") || argument == "-h" || argument == "-C" {
            flags.push(argument.clone());
            index += 1;
        } else {
            positional.push(argument.clone());
            index += 1;
        }
    }
    Ok(Arguments {
        flags,
        values,
        lists,
        positional,
    })
}

impl Arguments {
    fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|flag| flag == name)
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    fn list(&self, name: &str) -> Vec<String> {
        self.lists.get(name).cloned().unwrap_or_default()
    }

    /// #178/#189's search flags, as Swift's `Arguments.all/keyword/wantText/strongOnly`.
    fn all(&self) -> bool {
        self.flag("--all")
    }

    fn keyword(&self) -> bool {
        self.flag("--keyword")
    }

    fn want_text(&self) -> bool {
        self.flag("--text")
    }

    fn strong_only(&self) -> bool {
        self.flag("--strong")
    }

    /// `Arguments.zGate` (#178): `--zgate`, with `--z-gate` accepted beside it.
    fn z_gate(&self) -> f64 {
        self.value("--zgate")
            .or(self.value("--z-gate"))
            .and_then(|v| v.parse().ok())
            .unwrap_or(digup_core::scoring::Z_GATE)
    }

    /// `Arguments.scopePaths` (#178/#189): the folder or file paths `--in` names, plus
    /// the working folder for `--here`/`-C`; nil when unscoped. The paths ride the
    /// verb's URL shape (tilde, cwd, standardize), and on Windows their drive letters
    /// are capitalized the way the crawler's rows have them, so a shell reporting
    /// `c:\…` still finds the index's `C:/…`.
    fn scope_paths(&self) -> Option<Vec<String>> {
        let mut paths: Vec<String> = self
            .list("--in")
            .iter()
            .map(|p| folder_url(p).to_string_lossy().into_owned())
            .collect();
        if self.flag("--here") || self.flag("-C") {
            paths.push(
                url_path(
                    &std::env::current_dir()
                        .unwrap_or_default()
                        .to_string_lossy(),
                )
                .to_string_lossy()
                .into_owned(),
            );
        }
        if paths.is_empty() {
            return None;
        }
        Some(
            paths
                .iter()
                .map(|p| digup_core::folder_selection::upper_drive(p, cfg!(windows)))
                .collect(),
        )
    }

    /// `--after`/`--before` (round thirteen, `docs/implementation/METADATA.md` §4): the
    /// capture-date window. `YYYY-MM-DD` is that day whole, `YYYY-MM` its month, `YYYY` its year,
    /// a bare integer is an epoch; both edges inclusive, and both optional (a "since" or an
    /// "until" search). An `--after` past its `--before` is a refusal, not a window said quietly.
    fn taken_window(&self) -> Result<Option<digup_core::dates::TakenWindow>, String> {
        let edge = |name: &str, last: bool| -> Result<Option<i64>, String> {
            match self.value(name) {
                None => Ok(None),
                Some(text) => digup_core::dates::window_edge(text, last)
                    .map(Some)
                    .ok_or_else(|| format!("{name} is not a date: {text} (say YYYY-MM-DD)")),
            }
        };
        let from = edge("--after", false)?;
        let to = edge("--before", true)?;
        if let (Some(from), Some(to)) = (from, to) {
            if from > to {
                return Err(format!(
                    "--after {} is after --before {}",
                    self.value("--after").unwrap_or_default(),
                    self.value("--before").unwrap_or_default()
                ));
            }
        }
        Ok(match (from, to) {
            (None, None) => None,
            (from, to) => Some((from, to)),
        })
    }

    /// `Arguments.options` (main.swift:104-114): what the crawl and the estimate run under.
    fn options(&self) -> digup_core::options::IndexOptions {
        let mut options = digup_core::options::IndexOptions::default();
        options.code = self.flag("--code");
        options.include_code = self.flag("--include-code");
        options.include_datasets = self.flag("--include-datasets");
        options.excluded_folders = self
            .list("--exclude")
            .iter()
            .map(|folder| folder_url(folder).to_string_lossy().into_owned())
            .collect();
        options.excluded_extensions =
            digup_core::options::IndexOptions::extensions(&self.list("--exclude-ext").join(","));
        options
    }

    /// `Arguments.store()` (main.swift:101-103): which SQLite file this verb reads and writes.
    /// `--code` names the code index, so `index`/`status` work on `code.sqlite` and its own
    /// fingerprint; the main store's media fingerprint (`photo140 shot280 …`) has nothing to
    /// say about a code run. Measured 2026-11-13 by `scripts/rust/twin-gate.sh`: on a folder
    /// holding a media index, `index --code` answers exit 0 with its rows in `code.sqlite` —
    /// gating a code run by the main store's settings is the port refusing its own index.
    fn store_file(&self) -> &'static str {
        if self.flag("--code") {
            digup_core::CODE_FILE
        } else {
            digup_core::MAIN_FILE
        }
    }

    /// `Arguments.indexFolder`: `--index` (with `~`), else the platform's default
    /// (`AppPaths.defaultIndex`: `$XDG_DATA_HOME/digup/index`, or `~/.local/share/digup/index`).
    fn index_folder(&self) -> PathBuf {
        // `Arguments.indexFolder` (main.swift:94-95): `--index` is
        // `URL(fileURLWithPath: expandingTildeInPath).standardizedFileURL` and
        // the default is `AppPaths.defaultIndex.standardizedFileURL` — the
        // standardize is part of the relayed fact: status's `index`, the
        // folder the WAL sidecars and the server's writer lock ride, the
        // strings in every reply. `/data/idx/../idx/`, `/data//idx` and
        // `/data/idx/.` all answer `/data/idx` in the engine; the audit-base
        // relayed the caller's string verbatim. The roots ride the same
        // shape (`folder_url`, main.swift:127-128).
        if let Some(chosen) = self.value("--index") {
            return url_path(chosen);
        }
        let base = match std::env::var("XDG_DATA_HOME") {
            Ok(value) if !value.is_empty() => PathBuf::from(value),
            _ => digup_core::paths::home()
                .map(|home| home.join(".local/share"))
                .unwrap_or_else(|| refuse_no_home()),
        };
        url_path(&base.join("digup").join("index").to_string_lossy())
    }
}

/// The device-side faces root (#195, the privacy boundary): `--faces-dir`, the
/// `DIGUP_FACES_DIR` env, or the default index's sibling
/// (`$XDG_DATA_HOME/digup/faces`). Faces never ride in-tree — `.digup` carries
/// index + previews only, so carrying a folder carries its index, never its faces.
#[cfg(feature = "faces")]
fn faces_root(args: &Arguments) -> PathBuf {
    if let Some(chosen) = args.value("--faces-dir") {
        return url_path(chosen);
    }
    if let Ok(value) = std::env::var("DIGUP_FACES_DIR") {
        if !value.is_empty() {
            return url_path(&value);
        }
    }
    let base = match std::env::var("XDG_DATA_HOME") {
        Ok(value) if !value.is_empty() => PathBuf::from(value),
        _ => digup_core::paths::home()
            .map(|home| home.join(".local/share"))
            .unwrap_or_else(|| refuse_no_home()),
    };
    base.join("digup").join("faces")
}

fn expand_tilde(path: &str) -> PathBuf {
    // The core's ONE home (HOME → USERPROFILE → None, the review's §2.1). Without a
    // home the tilde rides literally — there is nothing honest to expand it to.
    let Some(home) = digup_core::paths::home() else {
        return PathBuf::from(path);
    };
    if path == "~" {
        return home;
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return home.join(rest);
    }
    PathBuf::from(path)
}

/// The default folders need a home: without one (neither HOME nor USERPROFILE
/// set — the review's §2.1), refuse loudly instead of indexing cwd-relatively.
fn refuse_no_home() -> ! {
    eprintln!("error: no home folder — set HOME (or USERPROFILE on Windows)");
    std::process::exit(1);
}

/// `speed(_:)` (main.swift:476): the model-free check is Metal's (none here), then what
/// indexing has measured on this machine.
fn speed(args: &Arguments) -> Result<(), String> {
    if args.flag("--model") {
        return model_speed(args);
    }
    println!("no speed check here (no Metal): the fixed costs stand in until indexing has measured this machine's");
    let folder = args.index_folder();
    // F-A (A2): the multiplies are Metal's and the model is `speed --model`'s, but the text
    // recognition a screenshot's indexing costs can be timed on every platform, so it is timed
    // here — the engine's own sample screen, warm-up then the best of two
    // (`Speed+Apple.swift:76-82`'s shape), against the M4 Pro's published time for that screen
    // (`baseline.ocr = 0.43`). `MeasuredCosts.expected` reads `ocr` only where `kinds` isn't
    // there, and the screenshot cost takes `max(embedding, ocr)`: OCR runs beside the model and
    // usually sets the pace (`MeasuredCosts.swift:115`). No new relay field — this verb's lines
    // are the CLI's own words, and `speed --model --json` is untouched.
    if let Some(seconds) = digup_runtime::ocr::measure() {
        let factor = seconds / digup_runtime::ocr::BASELINE_SECONDS;
        let mut speed = MeasuredCosts::load(&folder)
            .speed
            .clone()
            .unwrap_or_default();
        speed.ocr = factor;
        MeasuredCosts::set_speed(speed, &folder, false);
        println!(
            "  ocr {:.3} s (M4 Pro {:.3} s, ×{:.1})",
            seconds,
            digup_runtime::ocr::BASELINE_SECONDS,
            factor
        );
    }
    let measured = MeasuredCosts::load(&folder);
    let home = std::env::var("HOME").unwrap_or_default();
    let line = format!(
        "measured by indexing ({}):",
        formats::tilde(&MeasuredCosts::file(&folder).to_string_lossy(), &home)
    ) + if measured.tallies.is_empty() {
        " nothing yet"
    } else {
        ""
    };
    println!("{line}");
    for (name, tally) in &measured.tallies {
        println!(
            "  {name} {:.4} s each, over {:.0}",
            tally.seconds / tally.units,
            tally.units
        );
    }
    Ok(())
}

/// `processorAlone` (main.swift:497): the model timed on the processor alone, in a process of
/// its own (llama.cpp loads its backends once a process), with the vectors it made, and how
/// long it took to load.
fn processor_alone(folder: &Path, tries: i64) -> Result<(modelspeed::Measurement, f64), String> {
    let program = std::env::current_exe().map_err(|e| format!("where is digup? {e}"))?;
    let output = Command::new(program)
        .args([
            "speed",
            "--model",
            "--measure-only",
            "--json",
            "--tries",
            &tries.to_string(),
            "--index",
            &folder.to_string_lossy(),
        ])
        // The runtime's ONE device env (`digup_runtime::backend::DEVICE_ENV`), spelled
        // as a literal because the CLI links no runtime crate (the twin comment law:
        // server/config.rs:145) — degraded builds pass the child the same name.
        .env("DIGUP_DEVICE", "cpu")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .and_then(|child| child.wait_with_output())
        .map_err(|e| format!("the processor's speed check failed: {e}"))?;
    if !output.status.success() {
        return Err("the processor's speed check failed".to_string());
    }
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let line = text.lines().last().unwrap_or("").to_string();
    let reply: serde_json::Value = serde_json::from_str(&line)
        .map_err(|_| "the processor's speed check failed".to_string())?;
    let seconds: BTreeMap<String, f64> = serde_json::from_value(
        reply
            .get("seconds")
            .cloned()
            .unwrap_or(serde_json::Value::Null),
    )
    .map_err(|_| "the processor's speed check failed".to_string())?;
    let times =
        modelspeed::Times::from_fields(&seconds).ok_or("the processor's speed check failed")?;
    let vectors: std::collections::HashMap<String, Vec<f32>> = reply
        .get("vectors")
        .cloned()
        .unwrap_or(serde_json::Value::Null)
        .as_object()
        .map(|map| {
            map.iter()
                .filter_map(|(name, value)| {
                    let items = value.as_array()?;
                    Some((
                        name.clone(),
                        items
                            .iter()
                            .filter_map(|item| item.as_f64().map(|x| x as f32))
                            .collect(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    let measurement = modelspeed::Measurement {
        times,
        vectors,
        tries: reply
            .get("tries")
            .and_then(|v| v.as_array())
            .map(|items| items.iter().filter_map(|item| item.as_f64()).collect())
            .unwrap_or_default(),
        steady: reply
            .get("steady")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        others: reply.get("others").and_then(|v| v.as_f64()).unwrap_or(0.0),
    };
    let load = reply.get("load").and_then(|v| v.as_f64()).unwrap_or(0.0);
    Ok((measurement, load))
}

/// `embedderSource()` (main.swift:208): llama.cpp's, known without starting it — a worker
/// folder in the environment (the payload's helper) means the CLI can't know.
fn embedder_source() -> Option<&'static str> {
    if std::env::var_os("DIGUP_WORKER_DIR").is_some() {
        None
    } else {
        Some("llama.cpp")
    }
}

/// `modelSpeed` (main.swift:534): the model timed on this machine, kept in costs.json beside
/// the index for estimates. Where there's a GPU it's timed against the processor alone, and
/// the faster is kept (`device`) for every helper: a weak integrated GPU can be slower than its
/// processor. The GPU is kept only if its vectors are the processor's too (cosine 0.999, as
/// ReferenceVectorTests asks). The processor goes first, so a GPU that's clearly slower stops
/// after two tries.
fn model_speed(args: &Arguments) -> Result<(), String> {
    let folder = args.index_folder();
    let json = args.flag("--json");
    let tries = args
        .value("--tries")
        .and_then(|value| value.parse().ok())
        .unwrap_or(3);
    let log = folder.join(digup_core::paths::WORKER_LOG);
    let open_embedder = || -> Result<Box<dyn digup_runtime::worker::Embedder>, String> {
        let models = digup_runtime::LlamaModels::locate().map_err(|e| e.to_string())?;
        // The runtime's one door (worker.rs): the vendored llama.cpp's embedder when
        // `Vendor/llama` is there, the honest refusal when it isn't — the speed check
        // says why instead of the binary failing to build on a vendor-less clone.
        digup_runtime::worker::new_embedder(&models, false, None, Some(&log))
            .map_err(|e| e.to_string())
    };
    if args.flag("--measure-only") {
        let started = Instant::now();
        let model = open_embedder()?;
        let load = started.elapsed().as_secs_f64();
        let measured = modelspeed::measure(model.as_ref(), tries, None)?;
        drop(model);
        let mut fields = serde_json::Map::new();
        fields.insert("event".into(), serde_json::json!("speed"));
        fields.insert("seconds".into(), serde_json::json!(measured.times.fields()));
        fields.insert("load".into(), serde_json::json!(load));
        fields.insert("vectors".into(), serde_json::json!(measured.vectors));
        fields.insert("tries".into(), serde_json::json!(measured.tries));
        fields.insert("steady".into(), serde_json::json!(measured.steady));
        fields.insert("others".into(), serde_json::json!(measured.others));
        emit::emit(&serde_json::Value::Object(fields));
        return Ok(());
    }
    let saved = MeasuredCosts::load(&folder);
    let mut speed = saved.speed.clone().unwrap_or(Speed {
        embedding: 1.0,
        ocr: 1.0,
        ..Default::default()
    });
    #[cfg(not(llama_unavailable))]
    let compares =
        !digup_runtime::cpu_only() && digup_runtime::has_gpu() && embedder_source().is_some();
    #[cfg(llama_unavailable)]
    let compares = false; // degraded build: no embedder, nothing to compare.
    let checks = if speed.kinds.is_none() {
        0
    } else {
        speed.checks.unwrap_or(1)
    };
    let again = checks < 3
        && (speed.doubtful == Some(true) || saved.pace().map(|pace| pace < 0.25) == Some(true));
    if args.flag("--if-needed") {
        if let Some(kinds) = &speed.kinds {
            if (speed.device.is_some() || !compares) && !again {
                if json {
                    let mut fields = serde_json::Map::new();
                    fields.insert("event".into(), serde_json::json!("speed"));
                    fields.insert("kinds".into(), serde_json::json!(kinds));
                    fields.insert("measured".into(), serde_json::json!(false));
                    emit::emit(&serde_json::Value::Object(fields));
                }
                return Ok(());
            }
        }
    }
    let quiet = args
        .value("--when-quiet")
        .and_then(|value| value.parse().ok())
        .map(system_load::wait_for_quiet)
        .unwrap_or((0.0, true, None));
    let (waited, settled, calmest) = quiet;
    let started = Instant::now();
    let alone = if compares {
        Some(processor_alone(&folder, tries)?)
    } else {
        None
    };
    let loading = Instant::now();
    let model = open_embedder()?;
    let mut load = loading.elapsed().as_secs_f64();
    let measured = modelspeed::measure(
        model.as_ref(),
        tries,
        alone.as_ref().map(|(alone, _)| alone.total()),
    )?;
    drop(model);
    let mut kept = measured.clone();
    let mut other = alone.as_ref().map(|(alone, _)| alone.clone());
    let mut compared = serde_json::Map::new();
    if let Some((alone, alone_load)) = &alone {
        let agreement = modelspeed::agreement(&measured.vectors, &alone.vectors);
        let fields_of = |run: &modelspeed::Measurement, load: f64| {
            serde_json::json!({
                "seconds": run.times.fields(),
                "load": load,
                "tries": run.tries,
                "steady": run.steady,
                "others": run.others,
            })
        };
        compared.insert("gpu".into(), fields_of(&measured, load));
        compared.insert("cpu".into(), fields_of(alone, *alone_load));
        compared.insert("agreement".into(), serde_json::json!(agreement));
        speed.device = Some(if agreement >= 0.999 && measured.total() <= alone.total() {
            "gpu".to_string()
        } else {
            "cpu".to_string()
        });
        if speed.device.as_deref() == Some("cpu") {
            kept = alone.clone();
            other = Some(measured.clone());
            load = *alone_load;
        }
    }
    // Close times from a run whose best wasn't seen twice could have gone the other way.
    let close = other
        .as_ref()
        .map(|other| !other.steady && other.total() < kept.total() * 1.3)
        .unwrap_or(false);
    speed.kinds = Some(modelspeed::factors(&kept.times));
    speed.checks = Some(checks + 1);
    speed.doubtful = if !kept.steady || close {
        Some(true)
    } else {
        None
    };
    // What indexing measured on the other device doesn't hold on this one.
    let forget = saved
        .speed
        .as_ref()
        .and_then(|saved| saved.device.as_ref())
        .map(|saved| Some(saved.as_str()) != speed.device.as_deref())
        .unwrap_or(false);
    MeasuredCosts::set_speed(speed.clone(), &folder, forget);
    let total = started.elapsed().as_secs_f64();
    if json {
        let mut fields = serde_json::Map::new();
        fields.insert("event".into(), serde_json::json!("speed"));
        fields.insert("kinds".into(), serde_json::json!(speed.kinds));
        fields.insert("seconds".into(), serde_json::json!(kept.times.fields()));
        fields.insert("load".into(), serde_json::json!(load));
        fields.insert("total".into(), serde_json::json!(total));
        fields.insert("measured".into(), serde_json::json!(true));
        fields.insert("tries".into(), serde_json::json!(kept.tries));
        fields.insert("others".into(), serde_json::json!(kept.others));
        fields.insert("waited".into(), serde_json::json!(waited));
        fields.insert("settled".into(), serde_json::json!(settled));
        fields.insert(
            "doubtful".into(),
            serde_json::json!(speed.doubtful.unwrap_or(false)),
        );
        fields.insert("checks".into(), serde_json::json!(checks + 1));
        if let Some(calmest) = calmest {
            fields.insert("calmest".into(), serde_json::json!(calmest));
        }
        if let Some(device) = &speed.device {
            fields.insert("device".into(), serde_json::json!(device));
        }
        for (key, value) in compared {
            fields.insert(key, value);
        }
        emit::emit(&serde_json::Value::Object(fields));
        return Ok(());
    }
    if waited > 0.0 {
        println!(
            "waited {waited:.0} s for other programs to settle{}",
            if settled { "" } else { " (they didn't)" }
        );
    }
    if let Some(device) = &speed.device {
        println!(
            "runs on the {}",
            if device == "cpu" {
                "processor (faster here than the GPU)"
            } else {
                "GPU"
            }
        );
    }
    println!(
        "the model loaded in {:.2} s; the check took {:.1} s; tries {}",
        load,
        total,
        kept.tries
            .iter()
            .map(|seconds| format!("{seconds:.2} s"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let baseline = modelspeed::baseline_fields();
    for (name, seconds) in kept.times.fields() {
        let base = baseline.get(&name).copied().unwrap_or(seconds);
        println!(
            "  {name} {:.3} s (M4 Pro {:.3} s, ×{:.1})",
            seconds,
            base,
            seconds / base
        );
    }
    if speed.doubtful == Some(true) {
        println!("in doubt (a busy moment): timed again at the next --if-needed");
    }
    let home = std::env::var("HOME").unwrap_or_default();
    println!(
        "kept in {}: {}",
        formats::tilde(&MeasuredCosts::file(&folder).to_string_lossy(), &home),
        speed
            .kinds
            .as_ref()
            .map(|kinds| kinds
                .iter()
                .map(|(name, value)| format!("{name} ×{:.1}", value))
                .collect::<Vec<_>>()
                .join(" · "))
            .unwrap_or_default()
    );
    Ok(())
}

/// `estimate` (main.swift:212-300): what indexing these folders will cost here, from
/// metadata alone. Costs come from what indexing has measured on this machine
/// (`MeasuredCosts`); until then the M4 Pro's fixed numbers, scaled by the speed check.
/// `index(_:)` (main.swift:516): the human one-shot index — the store, the
/// full model with its log beside the index, the sync, the first pass over the
/// pending queue, and the rest of the long files. The lines are the CLI's own
/// words (`pad`/`lpad`/`duration`/`statesLine` in main.swift); the contract
/// suite seeds its store with exactly this verb.
fn index(args: &Arguments) -> Result<(), String> {
    use digup_core::IndexStore;
    use digup_runtime::indexer::{Indexer, MakeEmbedder};
    use digup_runtime::models::LlamaModels;
    if args.positional.len() < 2 {
        return Err("which folders? e.g. digup index ~/DigUpTestbed".to_string());
    }
    // `Arguments.folders()` (main.swift:117): the same refusals, the same words.
    let mut folders: Vec<PathBuf> = Vec::new();
    for folder_arg in &args.positional[1..] {
        let folder = folder_url(folder_arg);
        if !std::fs::metadata(&folder)
            .map(|meta| meta.is_dir())
            .unwrap_or(false)
        {
            return Err(format!("not a folder: {folder_arg}"));
        }
        if !digup_core::crawler::can_list(&folder.to_string_lossy()) {
            return Err(format!("can't read {folder_arg} (macOS privacy settings?)"));
        }
        folders.push(folder);
    }
    let index_folder = args.index_folder();
    let log = index_folder.join(digup_core::paths::WORKER_LOG);
    let store = IndexStore::open(&index_folder, args.store_file()).map_err(|e| e.to_string())?;
    if args.flag("--reindex") {
        store.reset_all().map_err(|e| e.to_string())?;
    }
    // `makeEmbedder(textOnly: false, log:)` (main.swift:519): the full model, its
    // llama.cpp log beside the index — the same file the app's runs append to.
    let make_embedder: MakeEmbedder = Box::new(move || {
        let models = LlamaModels::locate()?;
        digup_runtime::worker::new_embedder(&models, false, None, Some(&log))
    });
    let mut indexer =
        Indexer::new(store, args.options(), make_embedder).map_err(|e| e.to_string())?;
    indexer.costs_folder = Some(index_folder.clone());
    #[cfg(not(llama_unavailable))]
    {
        indexer.embedder_source = Some(digup_runtime::model_info().vector_source());
    }
    #[cfg(llama_unavailable)]
    {
        // Degraded build: no encoder pipeline to describe — `digup index` refuses
        // embeddings with the vendor's own words, so there is no source to pin.
    }
    // The engine's "read what older indexes couldn't" pass (IndexStore.swift:810). The OCR
    // capability rides in from the producer: on a build with the `ocr` feature and both pinned
    // weights in the models folder, this is where a scan-only index gets its pages read.
    indexer
        .store
        .read_again_once(digup_runtime::ocr::available())
        .map_err(|e| e.to_string())?;
    indexer.check_model().map_err(|e| e.to_string())?;
    let sync = indexer
        // #110: the index verb rides the gated sync — full crawl (and snapshot fill)
        // on a fresh store, the prefilter + gated walk + row-check once the snapshot
        // speaks. The sync laws are shared verbatim.
        .sync_gated(&folders, &mut |_| {})
        .map_err(|e| e.to_string())?;
    let home = std::env::var("HOME").unwrap_or_default();
    println!(
        "index: {}",
        formats::tilde(&indexer.store.file.to_string_lossy(), &home)
    );
    println!(
        "sync: {} new · {} changed · {} moved · {} removed · {} unchanged",
        sync.added, sync.changed, sync.moved, sync.removed, sync.unchanged
    );
    if !sync.crawl.skipped.is_empty() {
        println!("skipped: {}", skipped_line(&sync.crawl.skipped));
    }
    let mut datasets: Vec<(&String, &i64)> = sync.crawl.datasets.iter().collect();
    datasets.sort();
    for (folder, count) in datasets {
        println!(
            "looks like a dataset (skipped): {} ({} files)",
            formats::tilde(folder, &home),
            formats::number(*count)
        );
    }
    let limit = args.value("--limit").and_then(|value| value.parse().ok());
    let started = Instant::now();
    let states = indexer
        .run(limit, None, &|| false, &mut |event| {
            let name = Path::new(&event.path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| event.path.clone());
            let note = event
                .note
                .as_ref()
                .map(|note| format!("  ({note})"))
                .unwrap_or_default();
            println!(
                "[{}/{}] {} {} {:5.2}s  {}{}",
                formats::lpad(&event.done.to_string(), 4),
                event.total,
                formats::pad(event.kind.as_str(), 10),
                formats::pad(&event.state, 7),
                event.seconds,
                name,
                note
            );
        })
        .map_err(|e| e.to_string())?;
    if states.is_empty() {
        println!("nothing pending");
    } else {
        println!(
            "done in {}: {}",
            formats::duration(started.elapsed().as_secs_f64()),
            formats::states_line(&states.into_iter().collect())
        );
    }
    // The rest of long files, as the app does once nothing is pending (not
    // after a --limit run: things still are).
    if limit.is_none()
        && indexer
            .store
            .unfinished_count()
            .map_err(|e| e.to_string())?
            .0
            > 0
    {
        let started = Instant::now();
        let finished = indexer
            .finish_long_files(&|| false, &mut |step| {
                let name = Path::new(&step.path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| step.path.clone());
                let note = step
                    .note
                    .as_ref()
                    .map(|note| format!("  ({note})"))
                    .unwrap_or_default();
                println!(
                    "[rest {}/{}] {} {} {:5.2}s  {}{}",
                    formats::lpad(&step.done.to_string(), 5),
                    step.total,
                    formats::pad(step.kind.as_str(), 4),
                    formats::pad(&step.state, 7),
                    step.seconds,
                    name,
                    note
                );
            })
            .map_err(|e| e.to_string())?;
        println!(
            "the rest of long files in {}: {}",
            formats::duration(started.elapsed().as_secs_f64()),
            if finished.is_empty() {
                "none finished".to_string()
            } else {
                formats::states_line(&finished.into_iter().collect())
            }
        );
    }
    indexer.finish(); // frees the model, clears the scratch folder
    Ok(())
}

/// `rehash` (B0, `docs/implementation/dedup-A-B0-design-2026-12.md`): the one-time
/// content-hash retrofit — reads every file the index never hashed (every NULL row, the
/// FULL pass), computes its sha256, and fills the row. No model, no embedding, no
/// vectors: bytes and rows only. Running it IS the point of no return — the first
/// write converts a v7 store to v8 (the write-time commit law: an older build refuses
/// a v8 store), which is what the usage text spells out. The v6 store refuses honestly
/// (the portable migration rides an index job first).
fn rehash(args: &Arguments) -> Result<(), String> {
    // Safety guard (measured twice, 2026-12-07 & 2026-12-09): rehash's FIRST act is
    // converting the store (v7->v8) and rewriting hashes — running it IS the point of
    // no return. With no `--index` it silently targets the DEFAULT (live) index folder,
    // so a bare probe — `digup rehash`, even `digup rehash --help` (an unrecognized flag
    // that falls through to the same default) — starts migrating the real index before
    // the caller knows what happened. Require an explicit target; the error says how.
    if args.value("--index").is_none() {
        return Err(
            "rehash requires an explicit --index <folder> — refusing to default to the \
             live index folder. Name the index you mean to rehash, e.g. \
             --index /path/to/scratch-index."
                .to_string(),
        );
    }
    use digup_core::IndexStore;
    let store =
        IndexStore::open(&args.index_folder(), args.store_file()).map_err(|e| e.to_string())?;
    let json = args.flag("--json");
    let home = std::env::var("HOME").unwrap_or_default();
    // Progress to stderr every 250 rows (a 173k-row pass is minutes of silence
    // otherwise); stdout stays the report's channel, so a redirected stdout is clean.
    let mut shown = 0i64;
    let report = digup_runtime::indexer::rehash(&store, &|| false, &mut |done, total, path| {
        if json || done - shown < 250 {
            return;
        }
        eprintln!(
            "rehash: {}/{}  {}",
            formats::number(done),
            formats::number(total),
            formats::tilde(path, &home)
        );
        shown = done;
    })
    .map_err(|e| e.to_string())?;
    if json {
        let mut row = serde_json::Map::new();
        row.insert("hashed".into(), serde_json::json!(report.hashed));
        row.insert("skipped".into(), serde_json::json!(report.skipped));
        row.insert("bytes".into(), serde_json::json!(report.bytes));
        row.insert("seconds".into(), serde_json::json!(report.seconds));
        println!("{}", swift_json_value(&serde_json::Value::Object(row)));
        return Ok(());
    }
    if report.hashed == 0 && report.skipped == 0 {
        println!("rehash: nothing to hash — every row already carries one");
        return Ok(());
    }
    println!(
        "rehash: {} hashed · {} unreadable · {:.1} GiB read · {}",
        formats::number(report.hashed),
        formats::number(report.skipped),
        report.bytes as f64 / (1024.0 * 1024.0 * 1024.0),
        formats::duration(report.seconds)
    );
    Ok(())
}

/// `status(_:)` (main.swift:398): the CLI's own status text — the index path,
/// vector + segment counts, the per-kind table, the fingerprint, this build's
/// tag, the bytes on disk. `formats.rs` pins the exact shapes; the server
/// parses these lines and shows the engine's words, so a line this port
/// cannot produce is a line the server must not fake.
/// `status(_:)` (main.swift:398, #178/#189): the engine's own words — the server
/// parses these lines, so the shape is the contract. `--all` reports both stores;
/// `--in`/`--here` scope the counts to files under the given folders (the store's
/// scope, resolved through every canonical spelling); `--json` answers
/// `statusFields` — the same counts, machine-readable.
fn status(args: &Arguments) -> Result<(), String> {
    use digup_core::IndexStore;
    let scope = args
        .scope_paths()
        .map(|paths| digup_core::folder_selection::search_targets(&paths));
    let home = std::env::var("HOME").unwrap_or_default();
    if args.all() {
        let index = args.index_folder();
        let mut stores =
            vec![IndexStore::open(&index, digup_core::MAIN_FILE).map_err(|e| e.to_string())?];
        let code_path = std::path::PathBuf::from(format!(
            "{}/{}",
            index.to_string_lossy(),
            digup_core::CODE_FILE
        ));
        if code_path.exists() {
            stores
                .push(IndexStore::open(&index, digup_core::CODE_FILE).map_err(|e| e.to_string())?);
        }
        for store in &stores {
            store.set_scope(scope.clone()).map_err(|e| e.to_string())?;
        }
        if args.flag("--json") {
            let rows: Vec<serde_json::Value> = stores
                .iter()
                .map(|store| status_fields(store, &home))
                .collect::<Result<Vec<_>, _>>()?;
            println!("{}", swift_json(&rows));
            return Ok(());
        }
        for (idx, store) in stores.iter().enumerate() {
            if idx > 0 {
                println!();
            }
            print_store_status(store, &home).map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    let store =
        IndexStore::open(&args.index_folder(), args.store_file()).map_err(|e| e.to_string())?;
    store.set_scope(scope).map_err(|e| e.to_string())?;
    if args.flag("--json") {
        // Swift prints the dict itself here (JSONSerialization on a single dict),
        // not a one-row array.
        println!("{}", swift_json_value(&status_fields(&store, &home)?));
        return Ok(());
    }
    print_store_status(&store, &home).map_err(|e| e.to_string())?;
    Ok(())
}

/// `statusFields` (main.swift #178): the counts keyed as Swift's sorted-key JSON
/// writes them (`swift_json` sorts), with the store's scope and fingerprint riding
/// in only when they are set.
fn status_fields(store: &digup_core::IndexStore, home: &str) -> Result<serde_json::Value, String> {
    use serde_json::{Map, Value};
    let counts = store.counts().map_err(|e| e.to_string())?;
    let mut row = Map::new();
    row.insert(
        "index".into(),
        Value::String(store.file.to_string_lossy().into_owned()),
    );
    row.insert("vectors".into(), serde_json::json!(counts.vectors));
    row.insert("segments".into(), serde_json::json!(counts.segments));
    let mut by_kind = Map::new();
    for (kind, states) in &counts.by_kind_and_state {
        let mut states_row = Map::new();
        for (state, count) in states {
            states_row.insert(state.clone(), serde_json::json!(count));
        }
        by_kind.insert(kind.clone(), Value::Object(states_row));
    }
    row.insert("by_kind".into(), Value::Object(by_kind));
    row.insert(
        "unfinished_files".into(),
        serde_json::json!(counts.unfinished),
    );
    row.insert("unfinished_units".into(), serde_json::json!(counts.left));
    row.insert("size_bytes".into(), serde_json::json!(index_size(store)));
    row.insert(
        "build_tag".into(),
        Value::String(digup_runtime::build_tag().to_string()),
    );
    row.insert(
        "vector_version".into(),
        serde_json::json!(digup_runtime::VECTOR_VERSION),
    );
    if let Some(scope) = store.scope() {
        row.insert(
            "scope".into(),
            Value::Array(scope.iter().map(|p| Value::String(p.clone())).collect()),
        );
    }
    if let Some(fingerprint) = store.meta("fingerprint").map_err(|e| e.to_string())? {
        row.insert("fingerprint".into(), Value::String(fingerprint));
    }
    let _ = home;
    Ok(Value::Object(row))
}

/// `IndexStore.size(of:)`: the database and its write-ahead log.
fn index_size(store: &digup_core::IndexStore) -> i64 {
    [
        store.file.clone(),
        std::path::PathBuf::from(format!("{}-wal", store.file.to_string_lossy())),
    ]
    .iter()
    .map(|path| std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0))
    .sum()
}

/// `printStoreStatus` (main.swift #178): the human block — the store, its scope when
/// one is set, and the counts.
fn print_store_status(store: &digup_core::IndexStore, home: &str) -> digup_core::db::Result<()> {
    use digup_core::model::FileKind;
    let counts = store.counts()?;
    println!(
        "index: {}",
        formats::tilde(&store.file.to_string_lossy(), home)
    );
    if let Some(scope) = store.scope() {
        let spelled: Vec<String> = scope.iter().map(|p| formats::tilde(p, home)).collect();
        println!("scope: {}", spelled.join(", "));
    }
    println!(
        "vectors: {} in {} segments",
        formats::number(counts.vectors),
        formats::number(counts.segments)
    );
    for kind in [
        FileKind::Screenshot,
        FileKind::Image,
        FileKind::Pdf,
        FileKind::Doc,
        FileKind::Audio,
        FileKind::Video,
        FileKind::Code,
    ] {
        let Some(states) = counts.by_kind_and_state.get(kind.as_str()) else {
            continue; // a kind with no rows prints no line (Swift's `guard let … else continue`)
        };
        let total: i64 = states.values().sum();
        println!(
            "  {} {}   {}",
            formats::pad(kind.as_str(), 11),
            formats::lpad(&formats::number(total), 6),
            formats::states_line(states)
        );
    }
    if counts.unfinished > 0 {
        println!(
            "long files still being read: {} ({} pages and chunks left)",
            formats::number(counts.unfinished),
            formats::number(counts.left)
        );
    }
    if let Some(fingerprint) = store.meta("fingerprint")? {
        println!("built with: {fingerprint}");
    }
    println!(
        "this digup: llama.cpp {}, vectors {}",
        digup_runtime::build_tag(),
        digup_runtime::VECTOR_VERSION
    );
    // `IndexStore.size(of:)`: the database and its write-ahead log.
    let mut size = 0i64;
    for path in [
        store.file.clone(),
        std::path::PathBuf::from(format!("{}-wal", store.file.to_string_lossy())),
    ] {
        size += std::fs::metadata(&path)
            .map(|m| m.len() as i64)
            .unwrap_or(0);
    }
    println!("size: {}", formats::file_size(size));
    Ok(())
}

fn estimate(args: &Arguments) -> Result<(), String> {
    if args.positional.len() < 2 {
        return Err("which folders? e.g. digup estimate ~/Documents".to_string());
    }
    let json = args.flag("--json");
    if json {
        digup_services::parentwatch::start(); // an app's helper goes when the app does
    }
    let options = args.options();
    let index_folder = args.index_folder();
    let measured = MeasuredCosts::load(&index_folder);
    // The model-free speed check that fills a missing `speed` is Metal's (`Speed.measure`
    // returns nil here); the estimate runs on what's kept, whatever it is.
    let costs = measured.costs();
    let calibrated = measured.speed.is_some() || !measured.tallies.is_empty();
    let home = std::env::var("HOME").unwrap_or_default();
    let mut total = 0.0;
    for folder_arg in &args.positional[1..] {
        let folder = folder_url(folder_arg);
        // One folder that isn't there or can't be read mustn't sink the others.
        let readable = std::fs::metadata(&folder)
            .map(|meta| meta.is_dir())
            .unwrap_or(false)
            && digup_core::crawler::can_list(&folder.to_string_lossy());
        if !readable {
            if json {
                let mut fields = serde_json::Map::new();
                fields.insert("folder".into(), serde_json::json!(folder));
                fields.insert("readable".into(), serde_json::json!(false));
                fields.insert("seconds".into(), serde_json::json!(0));
                fields.insert("files".into(), serde_json::json!({}));
                fields.insert("pdf_pages".into(), serde_json::json!(0));
                fields.insert("audio_seconds".into(), serde_json::json!(0));
                fields.insert("video_seconds".into(), serde_json::json!(0));
                emit::emit(&serde_json::Value::Object(fields));
            } else {
                println!(
                    "{}    can't read it (not there, or not allowed in macOS privacy settings)",
                    formats::tilde(&folder.to_string_lossy(), &home)
                );
            }
            continue;
        }
        let started = Instant::now();
        let crawl =
            digup_core::crawler::crawl(std::slice::from_ref(&folder), &options, &mut |_| {});
        let parts = digup_core::estimator::estimates_by_subfolder(
            &crawl.candidates,
            &folder.to_string_lossy(),
            &options,
            &costs,
        );
        let mut estimate = digup_core::estimator::Estimate::default();
        for part in parts.values() {
            estimate.add(part);
        }
        // Biggest first; the app lists them under the folder, so a long first pass can be cut down.
        let mut subfolders: Vec<(String, &digup_core::estimator::Estimate)> = parts
            .iter()
            .filter(|(key, _)| key.as_str() != folder.to_string_lossy().as_ref())
            .map(|(key, value)| (key.clone(), value))
            .collect();
        subfolders.sort_by(|a, b| {
            b.1.seconds
                .partial_cmp(&a.1.seconds)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0))
        });
        total += estimate.seconds;
        if json {
            // One line per folder, as soon as it's done (the app's onboarding shows them as they come).
            let mut fields = serde_json::Map::new();
            fields.insert("folder".into(), serde_json::json!(folder));
            fields.insert("seconds".into(), serde_json::json!(estimate.seconds));
            fields.insert("readable".into(), serde_json::json!(true));
            fields.insert("files".into(), files_json(&estimate));
            fields.insert("kind_seconds".into(), kind_seconds_json(&estimate));
            fields.insert("calibrated".into(), serde_json::json!(calibrated));
            fields.insert("pdf_pages".into(), serde_json::json!(estimate.pdf_pages));
            fields.insert(
                "pdf_pages_total".into(),
                serde_json::json!(estimate.pdf_pages_total),
            );
            fields.insert(
                "audio_seconds".into(),
                serde_json::json!(estimate.audio_seconds),
            );
            fields.insert(
                "video_seconds".into(),
                serde_json::json!(estimate.video_seconds),
            );
            fields.insert("long_files".into(), serde_json::json!(estimate.long_files));
            fields.insert(
                "later_seconds".into(),
                serde_json::json!(estimate.later_seconds),
            );
            fields.insert(
                "code_stretches".into(),
                serde_json::json!(estimate.code_stretches),
            );
            fields.insert("bytes".into(), serde_json::json!(estimate.bytes));
            fields.insert(
                "subfolders".into(),
                serde_json::json!(subfolders
                    .iter()
                    .take(500)
                    .map(|(key, value)| {
                        let mut entry = serde_json::Map::new();
                        entry.insert("folder".into(), serde_json::json!(key));
                        entry.insert("seconds".into(), serde_json::json!(value.seconds));
                        entry.insert("files".into(), files_json(value));
                        entry.insert("kind_seconds".into(), kind_seconds_json(value));
                        entry.insert("long_files".into(), serde_json::json!(value.long_files));
                        entry.insert(
                            "later_seconds".into(),
                            serde_json::json!(value.later_seconds),
                        );
                        entry.insert("bytes".into(), serde_json::json!(value.bytes));
                        entry
                    })
                    .collect::<Vec<_>>()),
            );
            fields.insert(
                "skipped".into(),
                serde_json::json!(crawl.skipped.values().sum::<i64>()),
            );
            fields.insert("left_out".into(), serde_json::json!(crawl.skipped));
            fields.insert("datasets".into(), serde_json::json!(crawl.datasets.len()));
            fields.insert(
                "ms".into(),
                serde_json::json!((started.elapsed().as_secs_f64() * 1000.0) as i64),
            );
            emit::emit(&serde_json::Value::Object(fields));
            continue;
        }
        let mut kinds: Vec<String> = Vec::new();
        for kind in [
            digup_core::model::FileKind::Screenshot,
            digup_core::model::FileKind::Image,
            digup_core::model::FileKind::Pdf,
            digup_core::model::FileKind::Doc,
            digup_core::model::FileKind::Audio,
            digup_core::model::FileKind::Video,
            digup_core::model::FileKind::Code,
        ] {
            let Some(count) = estimate.files.get(&kind).copied() else {
                continue;
            };
            if count == 0 {
                continue;
            }
            match kind {
                digup_core::model::FileKind::Pdf => kinds.push(format!(
                    "{} PDFs ({} pages; {} in the first pass)",
                    formats::number(count),
                    formats::number(estimate.pdf_pages_total),
                    formats::number(estimate.pdf_pages)
                )),
                digup_core::model::FileKind::Audio => kinds.push(format!(
                    "{} audio ({})",
                    formats::number(count),
                    formats::duration(estimate.audio_seconds)
                )),
                digup_core::model::FileKind::Video => kinds.push(format!(
                    "{} video ({})",
                    formats::number(count),
                    formats::duration(estimate.video_seconds)
                )),
                digup_core::model::FileKind::Code => kinds.push(format!(
                    "{} code {} ({} stretches)",
                    formats::number(count),
                    if count == 1 { "file" } else { "files" },
                    formats::number(estimate.code_stretches)
                )),
                _ => kinds.push(format!(
                    "{} {}{}",
                    formats::number(count),
                    kind.as_str(),
                    if count == 1 { "" } else { "s" }
                )),
            }
        }
        println!(
            "{}    first index ≈ {}{}",
            formats::tilde(&folder.to_string_lossy(), &home),
            formats::duration(estimate.seconds),
            if options.code {
                format!(", index ≈ {}", byte_count(estimate.bytes as i64))
            } else {
                String::new()
            }
        );
        println!(
            "  {}",
            if kinds.is_empty() {
                "nothing to index".to_string()
            } else {
                kinds.join(" · ")
            }
        );
        if estimate.long_files > 0 {
            println!(
                "  then the rest of {} long {} ≈ {}",
                formats::number(estimate.long_files),
                if estimate.long_files == 1 {
                    "file"
                } else {
                    "files"
                },
                formats::duration(estimate.later_seconds)
            );
        }
        if !subfolders.is_empty() {
            println!(
                "  biggest subfolders: {}{}",
                subfolders
                    .iter()
                    .take(5)
                    .map(|(key, value)| format!(
                        "{} ≈ {}",
                        digup_core::paths::last_component(key),
                        formats::duration(value.seconds)
                    ))
                    .collect::<Vec<_>>()
                    .join(" · "),
                if subfolders.len() > 5 {
                    format!(" · {} more", formats::number((subfolders.len() - 5) as i64))
                } else {
                    String::new()
                }
            );
        }
        if !crawl.skipped.is_empty() {
            println!("  skipped: {}", skipped_line(&crawl.skipped));
        }
        if !crawl.skipped_folders.is_empty() {
            println!(
                "  folders not walked: {}",
                skipped_line(&crawl.skipped_folders)
            );
        }
        let mut datasets: Vec<(String, i64)> = crawl
            .datasets
            .iter()
            .map(|(f, c)| (f.clone(), *c))
            .collect();
        datasets.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        for (dataset_folder, count) in datasets {
            println!(
                "  looks like a dataset (skipped): {} ({} files)",
                formats::tilde(&dataset_folder, &home),
                formats::number(count)
            );
        }
        println!(
            "  (looked at it in {:.2} s)",
            started.elapsed().as_secs_f64()
        );
    }
    if args.positional.len() > 2 && !json {
        println!("all together ≈ {}", formats::duration(total));
    }
    Ok(())
}

/// `Arguments.folderURL`: the URL shape of main.swift:127-128 — the tilde
/// first (`expandingTildeInPath`), then `URL(fileURLWithPath:)`, which
/// makes a RELATIVE argument absolute against the process's CWD, then
/// `standardizedFileURL` (`paths::standardize`: `.`/`..` removed lexically,
/// doubled slashes collapsed, the trailing slash dropped, surplus `..` at
/// the root dropped). The index rows carry the root strings (AGENTS.md's
/// out-of-scope rule): a relative launch must name the folder it resolves
/// to, not the spelling the shell typed.
fn folder_url(path: &str) -> PathBuf {
    url_path(path)
}

/// The shared `URL(fileURLWithPath:)` + `standardizedFileURL` shape (see
/// `folder_url` and `index_folder`).
fn url_path(path: &str) -> PathBuf {
    let expanded = expand_tilde(path);
    let absolute = if expanded.starts_with("/") {
        expanded
    } else {
        std::env::current_dir().unwrap_or_default().join(expanded)
    };
    PathBuf::from(digup_core::paths::standardize(&absolute.to_string_lossy()))
}

/// `files(estimate)`: FileKind raw values → counts (the JSON contract).
fn files_json(estimate: &digup_core::estimator::Estimate) -> serde_json::Value {
    let map = estimate
        .files
        .iter()
        .map(|(kind, count)| (kind.as_str().to_string(), serde_json::json!(count)))
        .collect::<serde_json::Map<_, _>>();
    serde_json::Value::Object(map)
}

fn kind_seconds_json(estimate: &digup_core::estimator::Estimate) -> serde_json::Value {
    let map = estimate
        .kind_seconds
        .iter()
        .map(|(kind, seconds)| (kind.as_str().to_string(), serde_json::json!(seconds)))
        .collect::<serde_json::Map<_, _>>();
    serde_json::Value::Object(map)
}

/// `skippedLine`: reason → count, biggest first. Ties are the engine's dictionary order, which
/// Swift seeds per process (the engine's own two runs of the same folder list the same counts
/// in different orders), so they are ordered by name here; the counts are what is pinned.
fn skipped_line(skipped: &std::collections::HashMap<String, i64>) -> String {
    let mut lines: Vec<(i64, &String)> = skipped
        .iter()
        .map(|(reason, count)| (*count, reason))
        .collect();
    lines.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    lines
        .iter()
        .map(|(count, reason)| format!("{} {}", formats::number(*count), reason))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// `ByteCountFormatter.string(fromByteCount:, countStyle: .file)`, pinned by probing the
/// formatter on this engine (Swift 6.4 / corelibs): the unit is chosen from the byte count
/// (base 1000, 999 999 B is "1,000 KB" — the unit never promotes after rounding), then the
/// mantissa keeps 0 decimals for bytes and KB, 1 for MB, 2 from GB up, with trailing zeros
/// trimmed ("1049999999999 → 1.05 TB", "1000000000000 → 1 TB") and thousands groups in the
/// integer part ("999999 → 1,000 KB"). 1 byte is singular.
fn byte_count(bytes: i64) -> String {
    const UNITS: [&str; 7] = ["byte", "KB", "MB", "GB", "TB", "PB", "EB"];
    // The formatter rounds to nearest with ties to even: 10 450 B is "10 KB", 11 500 B is "12 KB".
    const DECIMALS: [usize; 7] = [0, 0, 1, 2, 2, 2, 2];
    // The unit follows the byte count (base 1000); 999 999 B stays KB and reads "1,000 KB".
    let unit = if bytes < 1000 {
        0
    } else {
        ((bytes as f64).log10() / 3.0).floor().max(0.0) as usize
    };
    let value = if unit == 0 {
        bytes as f64
    } else {
        bytes as f64 / 1000f64.powi(unit as i32)
    };
    let text = if DECIMALS[unit] == 0 {
        formats::number(value.round_ties_even() as i64)
    } else {
        let rounded = format!("{:.*}", DECIMALS[unit], value);
        let rounded = rounded
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string();
        let (head, tail) = match rounded.find('.') {
            Some(at) => (rounded[..at].to_string(), rounded[at..].to_string()),
            None => (rounded.clone(), String::new()),
        };
        format!(
            "{}{}",
            formats::number(head.parse::<i64>().unwrap_or(0)),
            tail
        )
    };
    let unit_name = match unit {
        0 if bytes == 1 => "byte",
        0 => "bytes",
        _ => UNITS[unit],
    };
    format!("{text} {unit_name}")
}

/// `CodeQuery` (Model.swift:110): the "code:" prefix that routes a query to the
/// code index. `text(of:)`: what's typed after it ("" for "code:" alone), nil for
/// anything that isn't a code query. The engine's own parser (`digup_core::model::
/// CodeQuery::text_of`, the mirror of Swift's grapheme-aware + full-lowercase shape —
/// identical to `NameQuery`); the CLI's old chars+ascii_lowercase copy diverged from
/// the reference on leading-trim granularity and non-ASCII case (2026-12-05 review M2).
fn code_query_text(query: &str) -> Option<String> {
    digup_core::model::CodeQuery::text_of(query)
}

/// `Arguments.kinds()` (main.swift:145): the `--kind` list, the refusal worded verbatim.
fn search_kinds(
    args: &Arguments,
) -> Result<Option<std::collections::HashSet<digup_core::model::FileKind>>, String> {
    use digup_core::model::FileKind;
    match args.value("--kind") {
        None => Ok(None),
        Some(list) => {
            let mut set = std::collections::HashSet::new();
            for item in list.split(',') {
                // #178/#189: kinds are spelled case-insensitively, "document/documents/docs"
                // mean the doc kind, and code joins the list.
                let raw = item.trim().to_lowercase();
                let mapped = match raw.as_str() {
                    "document" | "documents" | "docs" => "doc",
                    _ => raw.as_str(),
                };
                match FileKind::parse(mapped) {
                    Some(kind) => {
                        set.insert(kind);
                    }
                    None => {
                        return Err(format!(
                        "unknown kind {item}; use screenshot, image, pdf, doc, audio, video, code"
                    ))
                    }
                }
            }
            Ok(Some(set))
        }
    }
}

/// `queryVectors` (main.swift:351): the queries through a text-only worker whose
/// log rides beside the index; nil when the index has no vectors (keyword-only
/// search), an error when two pipelines' vectors would meet.
fn query_vectors(
    queries: &[String],
    store: &digup_core::IndexStore,
    searcher: &digup_core::searcher::Searcher<'_>,
    prompt: fn(&str) -> String,
) -> Result<Option<Vec<Vec<f32>>>, String> {
    use digup_runtime::LlamaModels;
    if searcher.vector_count() == 0 || queries.is_empty() {
        return Ok(None);
    }
    let models = LlamaModels::locate().map_err(|e| e.to_string())?;
    let log = store.directory.join(digup_core::paths::WORKER_QUERY_LOG);
    let embedder = digup_runtime::worker::new_embedder(&models, true, None, Some(&log))
        .map_err(|e| e.to_string())?;
    if let Some(source) = &searcher.vector_source {
        let mine = embedder.info().vector_source();
        if *source != mine {
            return Err(format!(
                "index vectors come from {source} but the query encoder is {mine}"
            ));
        }
    }
    let prompted: Vec<String> = queries.iter().map(|q| prompt(q)).collect();
    Ok(Some(
        embedder.embed_texts(&prompted).map_err(|e| e.to_string())?,
    ))
}

/// `location(_:)` (main.swift:178): the place a hit points at, in the CLI's words.
fn location(hit: &digup_core::searcher::SearchHit) -> String {
    location_kind(hit.segment, hit.loc, hit.loc_end, hit.focus)
}

/// `location(_:loc:locEnd:focus:)` (main.swift #178): the same words for a `show`
/// row, whose segment the search never ranked.
fn location_kind(
    segment: digup_core::model::SegmentKind,
    loc: Option<f64>,
    loc_end: Option<f64>,
    focus: Option<f64>,
) -> String {
    use digup_core::model::SegmentKind;
    match segment {
        SegmentKind::Page | SegmentKind::PageImage => loc
            .map(|loc| format!("p. {}", loc as i64))
            .unwrap_or_default(),
        SegmentKind::Audio => loc
            .map(|loc| format!("at {} (sound)", formats::clock(loc)))
            .unwrap_or_default(),
        SegmentKind::Frame => loc
            .map(|loc| format!("at {}", formats::clock(loc)))
            .unwrap_or_default(),
        SegmentKind::Chunk => loc
            .map(|loc| format!("part {}", loc as i64))
            .unwrap_or_default(),
        SegmentKind::Lines => loc
            .map(|loc| {
                format!("lines {}–{}", loc as i64, loc_end.unwrap_or(loc) as i64)
                    + &focus
                        .map(|focus| format!(", opens at {}", focus as i64))
                        .unwrap_or_default()
            })
            .unwrap_or_default(),
        SegmentKind::Cells => loc
            .map(|loc| {
                if loc_end == Some(loc) {
                    format!("cell {}", loc as i64)
                } else {
                    format!("cells {}–{}", loc as i64, loc_end.unwrap_or(loc) as i64)
                }
            })
            .unwrap_or_default(),
        SegmentKind::Ocr => "text in image".to_string(),
        _ => String::new(),
    }
}

/// Foundation's number shape for `JSONSerialization` (probed on this box against
/// Swift 6.4's writer, digit for digit): shortest round-trip digits — like Rust's
/// `{:e}` — written in exponent form when the leading digit's power is < -4 or
/// ≥ 16 ("1e-05", "1e+16"), decimal form otherwise, integral values bare ("3"),
/// negative zero "-0", exponents signed with at least two digits.
fn swift_number(value: &serde_json::Number) -> String {
    if let Some(int) = value.as_i64() {
        return int.to_string();
    }
    if let Some(int) = value.as_u64() {
        return int.to_string();
    }
    let Some(number) = value.as_f64() else {
        return value.to_string();
    };
    if number == 0.0 {
        return if number.is_sign_negative() {
            "-0".to_string()
        } else {
            "0".to_string()
        };
    }
    let sign = if number.is_sign_negative() { "-" } else { "" };
    // The shortest decimal Rust's LowerExp prints: "d[.ddd]eE", digits + the power
    // of the leading digit.
    let text = format!("{:e}", number.abs());
    let (digits_part, exp_part) = text.split_once('e').expect("LowerExp prints e");
    let exponent: i32 = exp_part
        .parse()
        .expect("LowerExp prints an integer exponent");
    let digits: String = digits_part.chars().filter(|c| *c != '.').collect();
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    // The leading digit's power: 1.23e15 → 15; 0.0001234 → 1.234e-4 → -4.
    let leading = exponent;
    if !(-4..16).contains(&leading) {
        // "1e+16", "9.9e-05", "-1.5e-10": a signed, two-at-least-digit exponent.
        let head = &digits[..1];
        let tail = &digits[1..];
        let mantissa = if tail.is_empty() {
            head.to_string()
        } else {
            format!("{head}.{tail}")
        };
        return format!("{sign}{mantissa}e{:+03}", leading);
    }
    // Fixed form: the point sits after the digit at the `leading` power.
    let len = digits.len() as i32;
    let out = if leading >= len - 1 {
        format!("{}{}", digits, "0".repeat((leading - (len - 1)) as usize))
    } else if leading >= 0 {
        let split = (leading + 1) as usize; // digits up to and including the point's left side
        format!("{}.{}", &digits[..split], &digits[split..])
    } else {
        format!("0.{}{}", "0".repeat((-leading - 1) as usize), digits)
    };
    format!("{sign}{out}")
}

/// JSONSerialization `[.prettyPrinted, .sortedKeys]` (main.swift:379-381), probed
/// byte-for-byte against Swift 6.4 on this box: 2-space indents, `"key" : value`
/// separators, `/` escaped as `\/`, controls as the short escapes with uppercase
/// `\uXXXX` for the rest, empty containers printed as `[`, a blank line, the
/// closing indent — serde's Map is a BTreeMap, so `hit_fields` rows arrive sorted.
fn swift_json(rows: &[serde_json::Value]) -> String {
    swift_json_value(&serde_json::Value::Array(rows.to_vec()))
}

/// `JSONSerialization.data(withJSONObject:, [.prettyPrinted, .sortedKeys])` for any
/// value — `status --json` without `--all` prints the dict itself (main.swift #178).
fn swift_json_value(value: &serde_json::Value) -> String {
    fn esc(s: &str) -> String {
        let mut out = String::with_capacity(s.len() + 2);
        for c in s.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '/' => out.push_str("\\/"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                '\u{8}' => out.push_str("\\b"),
                '\u{c}' => out.push_str("\\f"),
                c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04X}", c as u32)),
                c => out.push(c),
            }
        }
        out
    }
    fn write(value: &serde_json::Value, indent: usize, out: &mut String) {
        use serde_json::Value;
        match value {
            Value::Object(map) => {
                let open = " ".repeat(indent);
                if map.is_empty() {
                    out.push_str("{\n\n");
                    out.push_str(&open);
                    out.push('}');
                    return;
                }
                out.push_str("{\n");
                let inner = " ".repeat(indent + 2);
                // `.sortedKeys`: lexicographic key order (the Map is insertion-ordered
                // under serde_json's preserve_order — Foundation sorts on writing).
                let mut entries: Vec<(&String, &serde_json::Value)> = map.iter().collect();
                entries.sort_by(|(a, _), (b, _)| a.as_bytes().cmp(b.as_bytes()));
                for (index, (key, item)) in entries.into_iter().enumerate() {
                    if index > 0 {
                        out.push_str(",\n");
                    }
                    out.push_str(&inner);
                    out.push('"');
                    out.push_str(&esc(key));
                    out.push_str("\" : ");
                    write(item, indent + 2, out);
                }
                out.push('\n');
                out.push_str(&open);
                out.push('}');
            }
            Value::Array(items) => {
                let open = " ".repeat(indent);
                if items.is_empty() {
                    out.push_str("[\n\n");
                    out.push_str(&open);
                    out.push(']');
                    return;
                }
                out.push_str("[\n");
                let inner = " ".repeat(indent + 2);
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push_str(",\n");
                    }
                    out.push_str(&inner);
                    write(item, indent + 2, out);
                }
                out.push('\n');
                out.push_str(&open);
                out.push(']');
            }
            Value::String(text) => {
                out.push('"');
                out.push_str(&esc(text));
                out.push('"');
            }
            Value::Number(number) => out.push_str(&swift_number(number)),
            Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
            Value::Null => out.push_str("null"),
        }
    }
    let mut out = String::new();
    write(value, 0, &mut out);
    out
}

/// `--ext` (#206/#132/#188, 2026-11-25): the search extension ALLOW-list, normalized
/// the way the engine spells extensions — lowercase, leading dots stripped, commas
/// split, blanks dropped (the `IndexOptions::extensions` shape, as an allow-list).
/// Empty: no filter (the daemon's `ext` field follows the same law).
fn extensions_allow(values: &[String]) -> std::collections::HashSet<String> {
    values
        .iter()
        .flat_map(|value| value.split(','))
        .map(|value| value.trim().trim_start_matches('.').to_lowercase())
        .filter(|value| !value.is_empty())
        .collect()
}

/// `search(_:)` (main.swift:362, #178/#189): one query, the store's ranking relayed
/// verbatim. The human lines and the `--json` rows are the CLI's own contract; the hits'
/// numbers come from the engine (the daemon's `hit_fields` — the same rows).
/// `--code`/`code:` pick the code index, `--all` searches both stores with ONE query
/// encoder pass (the pair `Prompts.query` + `Prompts.codeQuery` embedded together),
/// `--in`/`--here` scope the answer, `--ext` keeps named extensions, `--keyword` skips
/// the model, `--strong` cuts the weak tail, `--text` prints each matched segment's
/// stored text.
fn search(args: &Arguments) -> Result<(), String> {
    use digup_core::searcher::SearchHit;
    use digup_core::IndexStore;
    let mut query = args.positional[1..].join(" ");
    if query.is_empty() {
        return Err("search for what?".to_string());
    }
    let prefixed_code = code_query_text(&query);
    if let Some(text) = prefixed_code.clone() {
        query = text;
    }
    let use_code = args.flag("--code") || prefixed_code.is_some();
    if query.is_empty() {
        return Err("search the code for what?".to_string());
    }
    let limit = args
        .value("-n")
        .and_then(|v| v.parse::<i64>().ok())
        .map(|n| n.max(0) as usize)
        .unwrap_or(10);
    let kinds = search_kinds(args)?;
    let scope = args.scope_paths();
    let ext = extensions_allow(&args.list("--ext"));
    let keyword = args.keyword();
    let word_weight = args.value("--word-weight").and_then(|v| v.parse().ok());
    let z_gate = args.z_gate();
    let taken = args.taken_window()?;
    let started = Instant::now();

    /// `search_all`/`search_one`'s answer: the hits paired with the store that
    /// found them (0 = main, 1 = code, 2 = the single store; so `--text` reads the
    /// text from the right database), the opened stores, the engine's vector count,
    /// and the encoder's seconds (`encoded - started`).
    struct SearchFlow {
        paired: Vec<(usize, SearchHit)>,
        main_store: Option<IndexStore>,
        code_store: Option<IndexStore>,
        store: Option<IndexStore>,
        total_vectors: i64,
        encoded_ms: f64,
    }

    /// `scope.as_deref()` as a named higher-order fn: the same helper serves both
    /// shapes' options with their different lifetimes.
    fn scope_of<'a, 'b>(scope: &'a Option<Vec<String>>) -> Option<&'b [String]>
    where
        'a: 'b,
    {
        scope.as_deref()
    }

    /// The knobs the two branches share (clippy's 7-argument ceiling is why they ride
    /// in a struct: the Swift original reads the same knobs straight off `args`).
    struct FlowParams<'a> {
        query: &'a str,
        keyword: bool,
        limit: usize,
        kinds: Option<&'a std::collections::HashSet<digup_core::model::FileKind>>,
        scope: &'a Option<Vec<String>>,
        word_weight: Option<f64>,
        z_gate: f64,
        /// `--after`/`--before` (round thirteen): the capture-date window, seconds, inclusive.
        taken: Option<digup_core::dates::TakenWindow>,
        /// `--show-duplicates` (B0): answer one row per path instead of collapsing exact
        /// duplicates to their representative.
        show_duplicates: bool,
        started: Instant,
    }

    /// `search(_:)`'s `--all` branch (#178): both stores, ONE text-only encoder pass
    /// embedding the pair `Prompts.query` + `Prompts.codeQuery`, the merged ranking
    /// (score desc, segment id breaking ties) cut to `limit`.
    fn run_all(index: &std::path::Path, p: &FlowParams<'_>) -> Result<SearchFlow, String> {
        use digup_core::index_store::{CODE_FILE, MAIN_FILE};
        use digup_core::searcher::{SearchOptions, Searcher};
        use digup_core::IndexStore;
        use std::path::PathBuf;
        let main_store = IndexStore::open(index, MAIN_FILE).map_err(|e| e.to_string())?;
        // The code index is optional in this shape: an index folder with no code.sqlite
        // searches the main store alone.
        let code_path = PathBuf::from(format!("{}/{}", index.to_string_lossy(), CODE_FILE));
        let code_store = if code_path.exists() {
            Some(IndexStore::open(index, CODE_FILE).map_err(|e| e.to_string())?)
        } else {
            None
        };
        let mut searchers: Vec<Searcher<'_>> = Vec::new();
        searchers.push(Searcher::new(&main_store, !p.keyword).map_err(|e| e.to_string())?);
        if let Some(code_store) = &code_store {
            searchers.push(Searcher::new(code_store, !p.keyword).map_err(|e| e.to_string())?);
        }
        let vectors_present = searchers.iter().any(|s| s.vector_count() > 0);

        let mut main_vector: Option<Vec<f32>> = None;
        let mut code_vector: Option<Vec<f32>> = None;
        if !p.keyword && vectors_present {
            let log = PathBuf::from(format!(
                "{}/{}",
                main_store.directory.to_string_lossy(),
                "worker-query.log"
            ));
            let models = digup_runtime::LlamaModels::locate().map_err(|e| e.to_string())?;
            let embedder = digup_runtime::worker::new_embedder(&models, true, None, Some(&log))
                .map_err(|e| e.to_string())?;
            for searcher in &searchers {
                if let Some(source) = &searcher.vector_source {
                    let mine = embedder.info().vector_source();
                    if *source != mine {
                        return Err(format!(
                            "index vectors come from {source} but the query encoder is {mine}"
                        ));
                    }
                }
            }
            let pair = embedder
                .embed_texts(&[
                    digup_runtime::prompts::query(p.query),
                    digup_runtime::prompts::code_query(p.query),
                ])
                .map_err(|e| e.to_string())?;
            // Swift's indices verbatim: `pair.first` for main, `pair[1]` when the
            // pair has a second row — the shape the batch guarantees.
            main_vector = pair.first().cloned();
            if pair.len() > 1 {
                code_vector = pair[1].clone().into();
            }
            drop(embedder);
        }
        let encoded_ms = p.started.elapsed().as_secs_f64();

        let base = SearchOptions {
            kinds: p.kinds,
            limit: p.limit,
            z_gate: p.z_gate,
            word_weight: p.word_weight,
            prefix_last: false,
            under: scope_of(p.scope),
            person_files: None,
            taken_between: p.taken,
            show_duplicates: p.show_duplicates,
        };
        let mut paired: Vec<(usize, SearchHit)> = Vec::new();
        let main_hits = searchers[0]
            .search(p.query, main_vector.as_deref(), &base)
            .map_err(|e| e.to_string())?;
        paired.extend(main_hits.into_iter().map(|hit| (0usize, hit)));
        if searchers.len() > 1 {
            let code_hits = searchers[1]
                .search(p.query, code_vector.as_deref(), &base)
                .map_err(|e| e.to_string())?;
            paired.extend(code_hits.into_iter().map(|hit| (1usize, hit)));
        }
        // The merged ranking (#178): score desc, segment id breaking ties.
        paired.sort_by(|a, b| {
            b.1.score
                .partial_cmp(&a.1.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.1.segment_id.cmp(&b.1.segment_id))
        });
        paired.truncate(p.limit);
        let total_vectors: i64 = searchers.iter().map(|s| s.vector_count() as i64).sum();
        Ok(SearchFlow {
            paired,
            main_store: Some(main_store),
            code_store,
            store: None,
            total_vectors,
            encoded_ms,
        })
    }

    /// `search(_:)`'s single-store branch: the main store, or `--code`/`code:` the
    /// code one; `--keyword` answers off the FTS5 scan with no model and no vectors.
    fn run_one(
        index: &std::path::Path,
        store_file: &str,
        p: &FlowParams<'_>,
    ) -> Result<SearchFlow, String> {
        use digup_core::searcher::{SearchOptions, Searcher};
        use digup_core::IndexStore;
        let store = IndexStore::open(index, store_file).map_err(|e| e.to_string())?;
        let mut searchers: Vec<Searcher<'_>> =
            vec![Searcher::new(&store, !p.keyword).map_err(|e| e.to_string())?];
        let prompt: fn(&str) -> String = if store_file == digup_core::CODE_FILE {
            digup_runtime::prompts::code_query
        } else {
            digup_runtime::prompts::query
        };
        let vector = if p.keyword {
            None
        } else {
            query_vectors(&[p.query.to_string()], &store, &searchers[0], prompt)?
                .and_then(|mut groups| groups.pop())
        };
        let encoded_ms = p.started.elapsed().as_secs_f64();
        let opts = SearchOptions {
            kinds: p.kinds,
            limit: p.limit,
            z_gate: p.z_gate,
            word_weight: p.word_weight,
            prefix_last: false,
            under: scope_of(p.scope),
            person_files: None,
            taken_between: p.taken,
            show_duplicates: p.show_duplicates,
        };
        let hits = searchers[0]
            .search(p.query, vector.as_deref(), &opts)
            .map_err(|e| e.to_string())?;
        let paired: Vec<(usize, SearchHit)> = hits.into_iter().map(|hit| (2usize, hit)).collect();
        let total_vectors: i64 = searchers.iter().map(|s| s.vector_count() as i64).sum();
        Ok(SearchFlow {
            paired,
            main_store: None,
            code_store: None,
            store: Some(store),
            total_vectors,
            encoded_ms,
        })
    }

    let index = args.index_folder();
    let params = FlowParams {
        query: &query,
        keyword,
        limit,
        kinds: kinds.as_ref(),
        scope: &scope,
        word_weight,
        z_gate,
        taken,
        show_duplicates: args.flag("--show-duplicates"),
        started,
    };
    let flow = if args.all() && !use_code {
        run_all(&index, &params)?
    } else {
        run_one(&index, args.store_file(), &params)?
    };
    let SearchFlow {
        mut paired,
        main_store,
        code_store,
        store,
        total_vectors,
        encoded_ms,
    } = flow;
    // `--ext` (#206/#132/#188): the extension allow-list is a post-ranking KEEP, the
    // same law as the daemon's filter chain — the engine's ranked rows ride verbatim,
    // nothing is re-scored, and the answer can come back shorter than `-n`.
    if !ext.is_empty() {
        paired.retain(|(_, hit)| {
            ext.contains(&digup_core::code::extension_of(&hit.path).to_lowercase())
        });
    }
    // The store each paired hit rode: 0 main, 1 code, 2 the single one. `--text`
    // reads segment text straight off the store — `Searcher::new(_, false)` is the
    // file-map-only shape: no vectors, no model.
    let mut text_searchers: Vec<digup_core::searcher::Searcher<'_>> = Vec::new();
    for store in [&main_store, &code_store, &store]
        .into_iter()
        .filter_map(|store| store.as_ref())
    {
        text_searchers
            .push(digup_core::searcher::Searcher::new(store, false).map_err(|e| e.to_string())?);
    }
    let text_searcher_of = |which: usize| -> &digup_core::searcher::Searcher<'_> {
        match which {
            0 => &text_searchers[0],
            1 => &text_searchers[1],
            _ => &text_searchers[text_searchers.len() - 1],
        }
    };
    let search_ms = (started.elapsed().as_secs_f64() - encoded_ms) * 1000.0;

    // `--strong`: the engine's own cutoff — the hits that score at least 0.5× the top.
    let scores: Vec<f64> = paired.iter().map(|(_, hit)| hit.score).collect();
    let strong_cutoff = digup_core::scoring::strong_count(&scores, 0.5);
    if args.strong_only() {
        let keep = strong_cutoff.min(paired.len());
        paired.truncate(keep);
    }

    if args.flag("--json") {
        let texts: Vec<Option<String>> = if args.want_text() {
            paired
                .iter()
                .map(|(which, hit)| {
                    text_searcher_of(*which)
                        .text_of_segment(hit.segment_id)
                        .ok()
                        .flatten()
                })
                .collect()
        } else {
            paired.iter().map(|_| None).collect()
        };
        let rows: Vec<serde_json::Value> = paired
            .iter()
            .enumerate()
            .map(|(index, (_, hit))| {
                digup_services::search_service::hit_fields_text(
                    hit,
                    Some(index < strong_cutoff),
                    texts[index].as_deref(),
                )
            })
            .collect();
        println!("{}", swift_json(&rows));
        return Ok(());
    }
    if paired.is_empty() {
        println!("no good matches");
    }
    let home = std::env::var("HOME").unwrap_or_default();
    for (rank, (which, hit)) in paired.iter().enumerate() {
        let mut why: Vec<String> = Vec::new();
        if let Some(z) = hit.z {
            why.push(format!("z {:.1}", z));
        }
        if let Some(words) = hit.keyword_rank {
            why.push(format!("words #{words}"));
        }
        // `seg <id>` (#178): the number `digup show` reads back.
        why.push(format!("seg {}", hit.segment_id));
        let place = location(hit);
        let name = Path::new(&hit.path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| hit.path.clone());
        println!(
            "{}. {} {}{}   ({})",
            formats::lpad(&(rank + 1).to_string(), 2),
            formats::pad(hit.kind.as_str(), 10),
            name,
            if place.is_empty() {
                String::new()
            } else {
                format!("  [{place}]")
            },
            why.join(", ")
        );
        let folder = Path::new(&hit.path)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        println!("      {}", formats::tilde(&folder, &home));
        // B0: the content's other copies — the count only; the paths themselves ride in
        // `--json` ("paths"), and `--show-duplicates` answers every copy as its own row.
        if hit.paths.len() > 1 {
            let extra = hit.paths.len() - 1;
            println!(
                "      +{} identical {}",
                extra,
                if extra == 1 { "copy" } else { "copies" }
            );
        }
        let full_text = if args.want_text() {
            // Swift's `try? entry.searcher.text(ofSegment:)`: a read failure prints
            // the excerpt, never a crash.
            text_searcher_of(*which)
                .text_of_segment(hit.segment_id)
                .ok()
                .flatten()
        } else {
            None
        };
        if let Some(text) = &full_text {
            if !text.is_empty() {
                print_segment_text(text, hit.segment, hit.loc, "      ");
            }
        } else if let Some(excerpt) = &hit.excerpt {
            if !excerpt.is_empty() {
                let cut: String = excerpt.graphemes(true).take(160).collect();
                println!("      “{cut}”");
            }
        }
    }
    // The Calendar window's own line (round thirteen, 2026-12-01, METADATA.md §3): the z's
    // above are the POOL's, so the footer names the pool — the engine's day spellings
    // (`window_label`), nothing the CLI invented.
    if let Some((from, to)) = taken {
        let (from_day, to_day) = digup_core::dates::window_label(from, to);
        println!("(taken {from_day} → {to_day})");
    }
    if keyword {
        println!("(keyword search · {:.0} ms)", search_ms.max(0.0));
    } else {
        println!(
            "({} vectors · query encoder {:.2} s incl. start-up · search {:.0} ms)",
            total_vectors,
            encoded_ms,
            search_ms.max(0.0)
        );
    }
    Ok(())
}

/// `digup find <photo>` (#162/#121, 2026-11-25): "find like this". The
/// reference picture — an indexed photo/screenshot (kind read off its index
/// row, the budget its stored twin embedded at) or any picture on disk
/// (the engine's own screenshot name/folder law) — becomes the query
/// vector through the FULL-shape media encoder; the pool is ranked by
/// cosine. It is the search pipeline minus the words: `search("")` skips
/// the FTS scan, so the z gate, `--kind`, `--in`/`--here`, `--ext`,
/// `--strong` and `--json` all ride exactly as `search`'s do. The
/// reference's own row drops out of its answer (the faces `similar` law).
fn find(args: &Arguments) -> Result<(), String> {
    use digup_core::model::FileKind;
    use digup_core::searcher::{SearchHit, SearchOptions, Searcher};
    use digup_core::IndexStore;
    let Some(reference) = args
        .positional
        .get(1)
        .map(|p| folder_url(p).to_string_lossy().into_owned())
        .filter(|p| !p.is_empty())
    else {
        return Err("find like what? digup find <photo>".to_string());
    };
    let reference = digup_core::folder_selection::upper_drive(&reference, cfg!(windows));
    if !std::path::Path::new(&reference).is_file() {
        return Err(format!("no such file: {reference}"));
    }
    let limit = args
        .value("-n")
        .and_then(|v| v.parse::<i64>().ok())
        .map(|n| n.max(0) as usize)
        .unwrap_or(10);
    let kinds = search_kinds(args)?;
    let scope = args.scope_paths();
    let ext = extensions_allow(&args.list("--ext"));
    let z_gate = args.z_gate();
    let taken = args.taken_window()?;
    let started = Instant::now();

    let index = args.index_folder();
    let store = IndexStore::open(&index, digup_core::MAIN_FILE).map_err(|e| e.to_string())?;
    let mut searcher = Searcher::new(&store, true).map_err(|e| e.to_string())?;
    let kind = match searcher.indexed_kind(&reference) {
        Some(kind @ (FileKind::Image | FileKind::Screenshot)) => kind,
        Some(other) => {
            return Err(format!(
                "find like this: a {} is not a picture",
                other.as_str()
            ))
        }
        None if digup_core::rules::is_screenshot(&reference) => FileKind::Screenshot,
        None => FileKind::Image,
    };
    let options = digup_core::options::IndexOptions::default();
    let budget = match kind {
        FileKind::Screenshot => options.screenshot_budget,
        _ => options.photo_budget,
    };
    // The FULL shape: a picture takes up to 1120 tokens, the text-only 512
    // context cannot serve it (embedder.rs:101-104). The log rides beside
    // the index, as `query_vectors`' text-only worker's does.
    let log = std::path::PathBuf::from(format!(
        "{}/{}",
        store.directory.to_string_lossy(),
        "worker-query.log"
    ));
    let models = digup_runtime::LlamaModels::locate().map_err(|e| e.to_string())?;
    let embedder = digup_runtime::worker::new_embedder(&models, false, Some(2048), Some(&log))
        .map_err(|e| e.to_string())?;
    // The same source-match gate as `query_vectors`: two pipelines' vectors
    // must never meet.
    if let Some(source) = &searcher.vector_source {
        let mine = embedder.info().vector_source();
        if *source != mine {
            return Err(format!(
                "index vectors come from {source} but the media encoder is {mine}"
            ));
        }
    }
    let vector = embedder
        .embed_images(std::slice::from_ref(&reference), budget as i32)
        .map_err(|e| e.to_string())?
        .into_iter()
        .next()
        .and_then(|row| row.vector)
        .ok_or_else(|| format!("the media encoder gave no vector for {reference}"))?;
    // One-shot process: the model's memory goes back before the answer prints.
    drop(embedder);
    let encoded_ms = started.elapsed().as_secs_f64();

    let opts = SearchOptions {
        kinds: kinds.as_ref(),
        limit,
        z_gate,
        word_weight: None,
        prefix_last: false,
        under: scope.as_deref(),
        // Find like this answers pictures across the field: the People pool (#195-era
        // round twelve) is a text-search act, the CLI's find verb carries no pool.
        person_files: None,
        taken_between: taken,
        // B0: exact duplicates collapse to their representative here too (the opt-out is
        // the text search's act, not this one's).
        show_duplicates: false,
    };
    let mut paired: Vec<SearchHit> = searcher
        .search("", Some(&vector), &opts)
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|hit| hit.path != reference)
        .collect();
    // `--ext` rides the same post-ranking KEEP as `search`'s: the engine's
    // ranked rows stay verbatim, nothing is re-scored.
    if !ext.is_empty() {
        paired
            .retain(|hit| ext.contains(&digup_core::code::extension_of(&hit.path).to_lowercase()));
    }
    let scores: Vec<f64> = paired.iter().map(|hit| hit.score).collect();
    let strong_cutoff = digup_core::scoring::strong_count(&scores, 0.5);
    if args.strong_only() {
        let keep = strong_cutoff.min(paired.len());
        paired.truncate(keep);
    }
    let search_ms = (started.elapsed().as_secs_f64() - encoded_ms) * 1000.0;

    if args.flag("--json") {
        let rows: Vec<serde_json::Value> = paired
            .iter()
            .enumerate()
            .map(|(index, hit)| {
                digup_services::search_service::hit_fields_text(
                    hit,
                    Some(index < strong_cutoff),
                    None,
                )
            })
            .collect();
        println!("{}", swift_json(&rows));
        return Ok(());
    }
    let name = std::path::Path::new(&reference)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or(reference.clone());
    println!("find like: {name} ({} · {budget} tokens)", kind.as_str());
    if paired.is_empty() {
        println!("no good matches");
    }
    let home = std::env::var("HOME").unwrap_or_default();
    for (rank, hit) in paired.iter().enumerate() {
        let mut why: Vec<String> = Vec::new();
        if let Some(z) = hit.z {
            why.push(format!("z {:.1}", z));
        }
        why.push(format!("seg {}", hit.segment_id));
        let place = location(hit);
        let hit_name = std::path::Path::new(&hit.path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| hit.path.clone());
        println!(
            "{}. {} {}{}   ({})",
            formats::lpad(&(rank + 1).to_string(), 2),
            formats::pad(hit.kind.as_str(), 10),
            hit_name,
            if place.is_empty() {
                String::new()
            } else {
                format!("  [{place}]")
            },
            why.join(", ")
        );
        let folder = std::path::Path::new(&hit.path)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        println!("      {}", formats::tilde(&folder, &home));
    }
    // The window the reference's pool was cut from (round thirteen, METADATA.md §3–§4): the
    // verb publishes `--after`/`--before` for API/CLI clients, and the answer says the pool its
    // z's belong to. The app's own find-like never pools (a window is a text-search act).
    if let Some((from, to)) = taken {
        let (from_day, to_day) = digup_core::dates::window_label(from, to);
        println!("(taken {from_day} → {to_day})");
    }
    println!(
        "({} vectors · media encoder {:.2} s incl. start-up · search {:.0} ms)",
        searcher.vector_count(),
        encoded_ms,
        search_ms.max(0.0)
    );
    Ok(())
}

/// `printSegmentText` (main.swift #178): the stored text of a segment, source lines
/// numbered from `loc` for a code stretch, plain for page/chunk/transcript text.
fn print_segment_text(
    text: &str,
    segment: digup_core::model::SegmentKind,
    loc: Option<f64>,
    indent: &str,
) {
    use digup_core::model::SegmentKind;
    // Swift's split: `omittingEmptySubsequences: false` over `"\n"` and `"\r\n"` —
    // empty lines kept, CRLF consumed whole (no stray `\r` left on the line).
    let lines: Vec<&str> = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    if segment == SegmentKind::Lines {
        let first = loc.unwrap_or(1.0) as i64;
        let width = formats::number(first + (lines.len() as i64 - 1).max(0))
            .chars()
            .count();
        for (offset, line) in lines.iter().enumerate() {
            println!(
                "{}{} | {}",
                indent,
                formats::lpad(&formats::number(first + offset as i64), width),
                line
            );
        }
    } else {
        for line in &lines {
            println!("{indent}{line}");
        }
    }
}

/// `show(_:)` (main.swift #178): the full stored text behind a segment id (`seg <id>`
/// from search output) or a file path, with no model and no vectors. A bare number is
/// an id (Swift's `Int64(raw)`, when that name is not a file on disk); everything
/// else is a path, tried under every canonical spelling — realpath and worktree→main.
/// Unflagged, it checks `index.sqlite` then `code.sqlite`; `--code` reads the code
/// store alone; `--all` collects from every store it opens.
fn show(args: &Arguments) -> Result<(), String> {
    use digup_core::searcher::{Searcher, SegmentDetail};
    use digup_core::{IndexStore, CODE_FILE, MAIN_FILE};
    use std::path::PathBuf;
    if args.positional.len() < 2 {
        return Err("show which segment ID or file path?".to_string());
    }
    let index = args.index_folder();
    let main_path = PathBuf::from(format!("{}/{}", index.to_string_lossy(), MAIN_FILE));
    let code_path = PathBuf::from(format!("{}/{}", index.to_string_lossy(), CODE_FILE));
    let mut stores: Vec<IndexStore> = Vec::new();
    if args.flag("--code") {
        stores.push(IndexStore::open(&index, CODE_FILE).map_err(|e| e.to_string())?);
    } else {
        if main_path.exists() {
            stores.push(IndexStore::open(&index, MAIN_FILE).map_err(|e| e.to_string())?);
        }
        if code_path.exists() {
            stores.push(IndexStore::open(&index, CODE_FILE).map_err(|e| e.to_string())?);
        }
        if stores.is_empty() {
            stores.push(IndexStore::open(&index, MAIN_FILE).map_err(|e| e.to_string())?);
        }
    }
    let mut searchers: Vec<Searcher<'_>> = Vec::new();
    for store in &stores {
        searchers.push(Searcher::new(store, false).map_err(|e| e.to_string())?);
    }

    let home = std::env::var("HOME").unwrap_or_default();
    let mut results: Vec<SegmentDetail> = Vec::new();
    for raw in &args.positional[1..] {
        let expanded = expand_tilde(raw);
        // Swift's `Int64(raw)` + `FileManager.fileExists(atPath:)`: a bare number is a
        // segment id unless that name exists on disk (fileExists counts a directory too).
        let id = raw
            .parse::<i64>()
            .ok()
            .filter(|_| !std::fs::metadata(&expanded).is_ok());
        if let Some(id) = id {
            let mut matched = false;
            for searcher in &searchers {
                if let Some(detail) = searcher.segment(id).map_err(|e| e.to_string())? {
                    results.push(detail);
                    matched = true;
                    if !args.all() {
                        break;
                    }
                }
            }
            if !matched {
                return Err(format!("no segment {id}"));
            }
        } else {
            let abs_path = url_path(&expanded.to_string_lossy());
            let candidates = digup_core::folder_selection::search_targets(&[abs_path
                .to_string_lossy()
                .into_owned()]);
            let mut matched = false;
            for searcher in &searchers {
                for candidate in &candidates {
                    let segs = searcher
                        .segments_of_file(candidate)
                        .map_err(|e| e.to_string())?;
                    if !segs.is_empty() {
                        results.extend(segs);
                        matched = true;
                        break;
                    }
                }
                if matched && !args.all() {
                    break;
                }
            }
            if !matched {
                return Err(format!("file not in index: {raw}"));
            }
        }
    }

    if args.flag("--json") {
        let rows: Vec<serde_json::Value> = results
            .iter()
            .map(digup_services::search_service::segment_fields)
            .collect();
        println!("{}", swift_json(&rows));
        return Ok(());
    }
    for (idx, detail) in results.iter().enumerate() {
        if idx > 0 {
            println!();
        }
        let place = location_kind(detail.segment, detail.loc, detail.loc_end, None);
        println!(
            "{}  {}{}   (seg {}, {})",
            detail.kind.as_str(),
            formats::tilde(&detail.path, &home),
            if place.is_empty() {
                String::new()
            } else {
                format!("  [{place}]")
            },
            detail.segment_id,
            detail.segment.as_str()
        );
        if let Some(text) = &detail.text {
            if !text.is_empty() {
                print_segment_text(text, detail.segment, detail.loc, "  ");
            }
        } else {
            println!("  (no stored text)");
        }
    }
    Ok(())
}

/// `evaluate(_:)` (main.swift:611): recall of known answers (evals/*.json). Ranks,
/// R@1/R@5/R@10, MRR and the weaker-matches fold are the engine's own search, run
/// through the same knobs (`--zgate`, `--word-weight`, `-n`).
fn evaluate(args: &Arguments) -> Result<(), String> {
    use digup_core::model::{FileKind, SegmentKind};
    use digup_core::searcher::{SearchOptions, Searcher};
    use digup_core::{IndexStore, CODE_FILE, MAIN_FILE};

    #[derive(Clone, Copy, Default)]
    struct Row {
        n: i64,
        at1: i64,
        at5: i64,
        at10: i64,
        mrr: f64,
    }

    let file = args.positional.get(1).ok_or("which eval file?")?;
    let doc: serde_json::Value = serde_json::from_slice(
        &std::fs::read(expand_tilde(file)).map_err(|e| format!("{file}: {e}"))?,
    )
    .map_err(|e| format!("{file}: {e}"))?;
    let base_raw = doc
        .get("base")
        .and_then(|b| b.as_str())
        .ok_or("eval file has no base")?;
    let queries = doc
        .get("queries")
        .and_then(|q| q.as_array())
        .ok_or("eval file has no queries")?;
    // The testbed kept elsewhere (another drive on Windows, wherever CI puts it).
    const TESTBED: &str = "~/DigUpTestbed";
    let base = match std::env::var("DIGUP_TESTBED") {
        Ok(testbed) if base_raw.starts_with(TESTBED) => {
            format!("{}{}", testbed, &base_raw[TESTBED.len()..])
        }
        _ => expand_tilde(base_raw).to_string_lossy().into_owned(),
    };
    // "code: …" queries search the code index (with its prompt), the others the main one.
    let texts: Vec<String> = queries
        .iter()
        .map(|q| {
            let text = q.get("q").and_then(|q| q.as_str()).unwrap_or("");
            code_query_text(text).unwrap_or_else(|| text.to_string())
        })
        .collect();
    let is_code: Vec<bool> = queries
        .iter()
        .map(|q| code_query_text(q.get("q").and_then(|q| q.as_str()).unwrap_or("")).is_some())
        .collect();
    let depth = args
        .value("-n")
        .and_then(|v| v.parse::<i64>().ok())
        .map(|n| n.max(0) as usize)
        .unwrap_or(10);
    let z_gate = args.z_gate();
    let word_weight = args.value("--word-weight").and_then(|v| v.parse().ok());
    let index = args.index_folder();
    let main_store = if is_code.iter().any(|code| !*code) {
        Some(IndexStore::open(&index, MAIN_FILE).map_err(|e| e.to_string())?)
    } else {
        None
    };
    let code_store = if is_code.iter().any(|code| *code) {
        Some(IndexStore::open(&index, CODE_FILE).map_err(|e| e.to_string())?)
    } else {
        None
    };
    let mut main_searcher: Option<Searcher<'_>> = main_store
        .as_ref()
        .map(|store| Searcher::new(store, true))
        .transpose()
        .map_err(|e| e.to_string())?;
    let mut code_searcher: Option<Searcher<'_>> = code_store
        .as_ref()
        .map(|store| Searcher::new(store, true))
        .transpose()
        .map_err(|e| e.to_string())?;
    let mut vectors: Vec<Option<Vec<f32>>> = vec![None; queries.len()];
    for group in [false, true] {
        let slots: Vec<usize> = (0..queries.len())
            .filter(|i| is_code[*i] == group)
            .collect();
        if slots.is_empty() {
            continue;
        }
        let (searcher, store, prompt) = if group {
            (
                code_searcher.as_mut().expect("the code searcher"),
                code_store.as_ref().expect("the code store"),
                digup_runtime::prompts::code_query as fn(&str) -> String,
            )
        } else {
            (
                main_searcher.as_mut().expect("the main searcher"),
                main_store.as_ref().expect("the main store"),
                digup_runtime::prompts::query as fn(&str) -> String,
            )
        };
        let group_texts: Vec<String> = slots.iter().map(|i| texts[*i].clone()).collect();
        if let Some(embedded) = query_vectors(&group_texts, store, &*searcher, prompt)? {
            for (slot, vector) in slots.iter().zip(embedded) {
                vectors[*slot] = Some(vector);
            }
        }
    }
    let mut by_tag: Vec<(String, Row)> = Vec::new();
    let mut shown = 0i64;
    let mut listed = 0i64;
    let mut folded = 0i64; // the app's weaker-matches fold (Searcher.strongCount)
    for (i, query) in queries.iter().enumerate() {
        let kinds: Option<std::collections::HashSet<FileKind>> = query
            .get("kind")
            .and_then(|k| k.as_str())
            .and_then(FileKind::parse)
            .map(|kind| std::collections::HashSet::from([kind]));
        let searcher: &mut Searcher<'_> = if is_code[i] {
            code_searcher.as_mut().expect("the code searcher")
        } else {
            main_searcher.as_mut().expect("the main searcher")
        };
        let opts = SearchOptions {
            kinds: kinds.as_ref(),
            limit: depth,
            z_gate,
            word_weight,
            prefix_last: false,
            under: None,
            person_files: None,
            taken_between: None,
            // B0: eval measures the engine's ranked rows — grouping stays at its default
            // (the eval corpora carry no duplicates, so it is a no-op there by fact).
            show_duplicates: false,
        };
        let hits = searcher
            .search(&texts[i], vectors[i].as_deref(), &opts)
            .map_err(|e| e.to_string())?;
        let scores: Vec<f64> = hits.iter().map(|hit| hit.score).collect();
        let strong = digup_core::scoring::strong_count(&scores, 0.5) as i64;
        shown += strong;
        listed += hits.len() as i64;
        // Paths relative to `base`; "path@6-12" also requires the hit to start in [6, 12).
        let targets: Vec<(String, Option<(f64, f64)>)> = query
            .get("expect")
            .and_then(|e| e.as_array())
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| {
                        let entry = entry.as_str().unwrap_or("");
                        let mut parts = entry.splitn(2, '@');
                        let head = parts.next().unwrap_or("");
                        let range = parts.next().and_then(|tail| {
                            let numbers: Vec<f64> =
                                tail.split('-').filter_map(|s| s.parse().ok()).collect();
                            if numbers.len() == 2 {
                                Some((numbers[0], numbers[1]))
                            } else {
                                None
                            }
                        });
                        (format!("{base}/{head}"), range)
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        // A place to be at: a page or moment starts in the range; a stretch of
        // code overlaps it (its lines or cells).
        let rank = hits
            .iter()
            .position(|hit| {
                targets.iter().any(|(path, range)| {
                    hit.path == *path
                        && match range {
                            Some((low, high)) => match hit.segment {
                                SegmentKind::Lines | SegmentKind::Cells => hit
                                    .loc
                                    .map(|loc| loc <= *high && hit.loc_end.unwrap_or(loc) >= *low)
                                    .unwrap_or(false),
                                _ => hit
                                    .loc
                                    .map(|loc| loc >= *low && loc <= *high)
                                    .unwrap_or(false),
                            },
                            None => true,
                        }
                })
            })
            .map(|found| found + 1);
        if let Some(rank) = rank {
            if (rank as i64) > strong {
                folded += 1;
            }
        }
        let tag = query
            .get("tag")
            .and_then(|t| t.as_str())
            .unwrap_or("all")
            .to_string();
        for key in [tag.clone(), "ALL".to_string()] {
            let existing = by_tag.iter_mut().find(|(k, _)| *k == key);
            match existing {
                Some((_, row)) => {
                    row.n += 1;
                    if let Some(rank) = rank {
                        if rank <= 1 {
                            row.at1 += 1;
                        }
                        if rank <= 5 {
                            row.at5 += 1;
                        }
                        if rank <= 10 {
                            row.at10 += 1;
                        }
                        row.mrr += 1.0 / rank as f64;
                    }
                }
                None => {
                    let mut row = Row {
                        n: 1,
                        ..Default::default()
                    };
                    if let Some(rank) = rank {
                        if rank <= 1 {
                            row.at1 = 1;
                        }
                        if rank <= 5 {
                            row.at5 = 1;
                        }
                        if rank <= 10 {
                            row.at10 = 1;
                        }
                        row.mrr = 1.0 / rank as f64;
                    }
                    by_tag.push((key, row));
                }
            }
        }
        let top = hits
            .first()
            .map(|hit| {
                let name = Path::new(&hit.path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| hit.path.clone());
                let place = location(hit);
                // main.swift:674 — `"\(($0.path as NSString).lastPathComponent)"`: the
                // parens around Swift's interpolation are syntax, not characters, so the
                // name prints bare (measured on this box: `top: seg_6s.mp4 [at 0:00]`).
                format!(
                    "{}{}",
                    name,
                    if place.is_empty() {
                        String::new()
                    } else {
                        format!(" [{place}]")
                    }
                )
            })
            .unwrap_or_else(|| "-".to_string());
        let rank_field = rank
            .map(|rank| formats::lpad(&format!("#{rank}"), 4))
            .unwrap_or_else(|| "miss".to_string());
        let qtext = query.get("q").and_then(|q| q.as_str()).unwrap_or("");
        println!(
            "{}  {} {} top: {}",
            rank_field,
            formats::pad(&tag, 11),
            formats::pad(&format!("“{qtext}”"), 42),
            top
        );
    }
    println!();
    println!(
        "{} {}  {}  {}  {}  {}",
        formats::pad("tag", 12),
        formats::lpad("n", 3),
        formats::lpad("R@1", 5),
        formats::lpad("R@5", 5),
        formats::lpad("R@10", 5),
        formats::lpad("MRR", 5)
    );
    by_tag.sort_by_key(|(key, _)| if key == "ALL" { "~" } else { key.as_str() }.to_string());
    for (tag, row) in &by_tag {
        let n = row.n as f64;
        println!(
            "{} {}  {:5.2}  {:5.2}  {:5.2}  {:5.2}",
            formats::pad(tag, 12),
            formats::lpad(&row.n.to_string(), 3),
            row.at1 as f64 / n,
            row.at5 as f64 / n,
            row.at10 as f64 / n,
            row.mrr / n
        );
    }
    let count = queries.len().max(1) as f64;
    println!(
        "weaker-matches fold (below 0.5× the top score): {:.1} of {:.1} results shown per query; {} expected {} folded",
        shown as f64 / count,
        listed as f64 / count,
        folded,
        if folded == 1 { "answer" } else { "answers" }
    );
    Ok(())
}

/// `emit` of DownloadModel.swift: the JSON lines, keys in the order each event lists them.
/// The line itself is services' `emit` (the one writer: sorted keys straight to fd 1).
fn emit_event(event: &str, fields: serde_json::Map<String, serde_json::Value>) {
    let mut row = serde_json::Map::new();
    row.insert(
        "event".to_string(),
        serde_json::Value::String(event.to_string()),
    );
    for (key, value) in fields {
        row.insert(key, value);
    }
    emit::emit(&serde_json::Value::Object(row));
}

/// `json_object` / `json_str` / `json_int`: the `download-model` event rows' builders —
/// they assemble the `Map` (the JSON values), they never spell a line. `core/jsonline.rs`
/// is the authoritative emitter (Foundation's `.sortedKeys` bytes) and `services::emit` is
/// the one writer; these three are used only by `download_model`'s progress/finish events.
fn json_object<I: IntoIterator<Item = (String, serde_json::Value)>>(
    items: I,
) -> serde_json::Map<String, serde_json::Value> {
    items.into_iter().collect()
}

fn json_str(value: &str) -> serde_json::Value {
    serde_json::Value::String(value.to_string())
}

fn json_int(value: i64) -> serde_json::Value {
    serde_json::json!(value)
}

/// `downloadModel(_:)` (DownloadModel.swift) + its `FileFetcher` (FileFetcher.swift),
/// with `curl` as the transport (every OS ships it, so the port adds no HTTP stack):
/// the events, the resume (curl's `-C -` sends the Range and keeps it across the
/// redirect, as FileFetcher does), the ≤5-a-second progress with one final event
/// when the transfer ends, and the sha256 gate before a file gets its name.
/// One pinned file seen whole — the uniform view `download_model` and `fetch`
/// work on: the two EmbeddingGemma files, or the user-supplied face weights
/// (`--faces`, FACES.md Phase 0 #1: no cached-copy path, the packs have no
/// pinned HF snapshot — the sha256 IS the pin).
struct Pin<'a> {
    name: &'a str,
    bytes: i64,
    sha256: &'a str,
    url: String,
    /// The HF-cache copy candidate (embed models only; face packs: None).
    cache: Option<&'a digup_runtime::models::ModelFile>,
}

fn download_model(args: &Arguments) -> i32 {
    use digup_runtime::models::{FaceModelFiles, ModelFiles, OcrModelFiles};
    use std::time::Duration;

    let faces = args.flag("--faces");
    // F-A: the two ocrs weights ride the same hash-gated loop as the face packs — pinned URL,
    // pinned sha256, `.partial` then rename, "arrived damaged, three times". They ship in no
    // payload tile: the code is Apache-2.0 and the models train on HierText (CC-BY-SA 4.0), so
    // the weights are user-initiated, as `OcrModelFiles` records.
    let ocr = args.flag("--ocr");
    // The tier the People tab names (2026-12-01, the user's ask): `--faces-tier w600k_mbf.onnx`
    // fetches the detector + that ONE embedder — a scan needs the detector and one face store
    // rides one embedder (FACES.md §3), so choosing People costs the tier chosen, not the six
    // packs (~30 MB for `w600k_mbf`, not ~720 MB). Without it the verb is unchanged: every
    // missing pack. The name is a pin, checked before a byte is fetched.
    let tier = args.value("--faces-tier");
    if tier.is_some() && !faces {
        eprintln!("error: --faces-tier names a face embedder; it goes with --faces");
        return 1;
    }
    let folder = match args.value("--to") {
        Some(dir) => folder_url(dir),
        None => match ModelFiles::installed() {
            Some(dir) => dir,
            None => refuse_no_home(),
        },
    };
    if let Err(e) = std::fs::create_dir_all(&folder) {
        eprintln!("error: {e}");
        return 1;
    }
    let face_set: Vec<&digup_runtime::models::FaceModelFile> = match &tier {
        Some(name) => match FaceModelFiles::set_for_tier(name) {
            Ok(set) => set,
            Err(e) => {
                eprintln!("error: {e}");
                return 1;
            }
        },
        None => FaceModelFiles::ALL.iter().collect(),
    };
    let pins: Vec<Pin> = if faces {
        FaceModelFiles::missing_in(&folder, &face_set)
            .into_iter()
            .map(|file| Pin {
                name: file.name,
                bytes: file.bytes,
                sha256: file.sha256,
                url: file.url.to_string(),
                cache: None,
            })
            .collect()
    } else if ocr {
        OcrModelFiles::missing(&folder)
            .into_iter()
            .map(|file| Pin {
                name: file.name,
                bytes: file.bytes,
                sha256: file.sha256,
                url: file.url.to_string(),
                cache: None,
            })
            .collect()
    } else {
        ModelFiles::missing(&folder)
            .into_iter()
            .map(|file| Pin {
                name: file.name,
                bytes: file.bytes,
                sha256: file.sha256,
                url: ModelFiles::url(file),
                cache: Some(file),
            })
            .collect()
    };
    let all_total = if faces {
        // The chosen set's own bytes: a tier download's percentage is the tier's, not the six
        // packs' (the shells paint bytes/total from these events, so the denominator IS the
        // download the user asked for).
        FaceModelFiles::bytes_of(&face_set)
    } else if ocr {
        OcrModelFiles::total_bytes()
    } else {
        ModelFiles::total_bytes()
    };
    let mut done = all_total - pins.iter().map(|file| file.bytes).sum::<i64>();
    for file in &pins {
        let final_path = folder.join(file.name);
        // A checksum-matched file in the Hugging Face cache is copied, not fetched.
        let cached_ok = file
            .cache
            .and_then(ModelFiles::cached_copy)
            .map(|cached| {
                ModelFiles::sha256(&cached)
                    .map(|hash| hash == file.sha256)
                    .unwrap_or(false)
            })
            .unwrap_or(false);
        if cached_ok {
            emit_event(
                "file",
                json_object([
                    ("name".to_string(), json_str(file.name)),
                    ("bytes".to_string(), json_int(file.bytes)),
                    ("from".to_string(), json_str("cache")),
                ]),
            );
            let partial = folder.join(format!("{}.partial", file.name));
            let _ = std::fs::remove_file(&partial);
            let cached =
                ModelFiles::cached_copy(file.cache.expect("the cache copy, checked just now"))
                    .expect("the cache copy, checked just now");
            if let Err(e) = std::fs::copy(&cached, &partial)
                .and_then(|_| std::fs::rename(&partial, &final_path))
            {
                eprintln!("error: {e}");
                return 1;
            }
            done += file.bytes;
            continue;
        }
        emit_event(
            "file",
            json_object([
                ("name".to_string(), json_str(file.name)),
                ("bytes".to_string(), json_int(file.bytes)),
                ("from".to_string(), json_str("download")),
            ]),
        );
        let mut failures = 0i32;
        loop {
            match fetch(file, &folder, done, all_total) {
                Outcome::Downloaded(partial) => {
                    emit_event(
                        "verifying",
                        json_object([("name".to_string(), json_str(file.name))]),
                    );
                    let hash = match ModelFiles::sha256(&partial) {
                        Ok(hash) => hash,
                        Err(e) => {
                            eprintln!("error: {e}");
                            return 1;
                        }
                    };
                    if hash != file.sha256 {
                        let _ = std::fs::remove_file(&partial);
                        failures += 1;
                        if failures >= 3 {
                            emit_event(
                                "error",
                                json_object([(
                                    "message".to_string(),
                                    json_str(&format!(
                                        "{} arrived damaged, three times",
                                        file.name
                                    )),
                                )]),
                            );
                            return 1;
                        }
                        emit_event(
                            "retry",
                            json_object([
                                (
                                    "message".to_string(),
                                    json_str(&format!("{} arrived damaged", file.name)),
                                ),
                                ("seconds".to_string(), json_int(0)),
                            ]),
                        );
                        continue;
                    }
                    if let Err(e) = std::fs::rename(&partial, &final_path) {
                        eprintln!("error: {e}");
                        return 1;
                    }
                    done += file.bytes;
                }
                Outcome::Failed(message, retry) => {
                    failures += 1;
                    if !retry || failures > 20 {
                        emit_event(
                            "error",
                            json_object([("message".to_string(), json_str(&message))]),
                        );
                        return 1;
                    }
                    // A flaky link resumes where it stopped: 2, 4, 8 … seconds apart, a minute at most.
                    let seconds = 60i32.min(1 << failures.min(6));
                    emit_event(
                        "retry",
                        json_object([
                            ("message".to_string(), json_str(&message)),
                            ("seconds".to_string(), json_int(seconds as i64)),
                        ]),
                    );
                    std::thread::sleep(Duration::from_secs(seconds as u64));
                }
            }
            break;
        }
    }
    emit_event(
        "done",
        json_object([("folder".to_string(), json_str(&folder.to_string_lossy()))]),
    );
    0
}

enum Outcome {
    Downloaded(PathBuf),
    Failed(String, bool),
}

/// One try at one file (FileFetcher.swift's `start` + delegate): the file lands on
/// disk as `<name>.partial`, curl resumes it with a Range, the progress events are
/// read off the file at FileFetcher's pace (≥0.2 s apart), and one last event tells
/// how far it got when the transfer ends — as Swift's `didCompleteWithError` does.
fn fetch(file: &Pin, folder: &Path, before: i64, all_total: i64) -> Outcome {
    use std::time::{Duration, Instant};

    let partial = folder.join(format!("{}.partial", file.name));
    let mut written = std::fs::metadata(&partial)
        .map(|m| m.len() as i64)
        .unwrap_or(0);
    if written > file.bytes {
        let _ = std::fs::remove_file(&partial);
        written = 0;
    }
    if written == file.bytes {
        // The file is already complete on disk (a previous run stopped after the last
        // byte): FileFetcher reports it downloaded without making a request.
        return Outcome::Downloaded(partial);
    }
    // curl writes into the partial; `-C -` resumes from its size (the Range survives
    // Hugging Face's redirect to its CDN, which `-L` follows); `-f` fails on 4xx/5xx,
    // and `--speed-limit/--speed-time` mirror the 60 s "no bytes" request timeout.
    let mut child = match Command::new("curl")
        .arg("-sS")
        .arg("-L")
        .arg("-f")
        .arg("-C")
        .arg("-")
        .arg("--speed-limit")
        .arg("1")
        .arg("--speed-time")
        .arg("60")
        .arg("-o")
        .arg(&partial)
        .arg("-w")
        .arg("%{http_code}")
        .arg(&file.url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(e) => return Outcome::Failed(format!("curl did not start: {e}"), true),
    };
    let mut last_report = Instant::now() - Duration::from_millis(200);
    loop {
        std::thread::sleep(Duration::from_millis(200));
        let written = std::fs::metadata(&partial)
            .map(|m| m.len() as i64)
            .unwrap_or(0);
        if last_report.elapsed() >= Duration::from_millis(200) {
            last_report = Instant::now();
            emit_event(
                "progress",
                json_object([
                    ("name".to_string(), json_str(file.name)),
                    ("bytes".to_string(), json_int(written)),
                    ("total".to_string(), json_int(file.bytes)),
                    ("all_bytes".to_string(), json_int(before + written)),
                    ("all_total".to_string(), json_int(all_total)),
                ]),
            );
        }
        if child
            .try_wait()
            .expect("curl is here, it can be waited for")
            .is_some()
        {
            break;
        }
    }
    let output = match child.wait_with_output() {
        Ok(output) => output,
        Err(e) => return Outcome::Failed(format!("curl did not end: {e}"), true),
    };
    let status = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let written = std::fs::metadata(&partial)
        .map(|m| m.len() as i64)
        .unwrap_or(0);
    // The one event that always lands at the end (FileFetcher's final `progress`).
    emit_event(
        "progress",
        json_object([
            ("name".to_string(), json_str(file.name)),
            ("bytes".to_string(), json_int(written)),
            ("total".to_string(), json_int(file.bytes)),
            ("all_bytes".to_string(), json_int(before + written)),
            ("all_total".to_string(), json_int(all_total)),
        ]),
    );
    match output.status.code() {
        Some(0) => {
            if written == file.bytes {
                Outcome::Downloaded(partial)
            } else {
                Outcome::Failed("The download stopped early".to_string(), true)
            }
        }
        Some(22) => {
            // `-f` answered a 4xx/5xx: the status decides retry, as FileFetcher's
            // response handler does (429 and the 5xx family are flaky links).
            let code: i64 = status.parse().unwrap_or(0);
            Outcome::Failed(
                format!("Hugging Face answered {code}"),
                code == 429 || code >= 500,
            )
        }
        Some(23) => Outcome::Failed(
            "Can't save the model: the disk write stopped".to_string(),
            false,
        ),
        Some(28) => Outcome::Failed(
            "The download stopped: no bytes for a minute".to_string(),
            true,
        ),
        Some(code) => Outcome::Failed(
            format!(
                "curl exited {code}{tail}",
                tail = if stderr.is_empty() {
                    String::new()
                } else {
                    format!(": {stderr}")
                }
            ),
            true,
        ),
        None => Outcome::Failed("the download stopped".to_string(), true),
    }
}

#[cfg(test)]
mod tests {
    use super::byte_count;
    use super::extensions_allow;
    use super::parse;
    use super::rehash;
    use super::search_kinds;

    /// `Arguments.store()` (main.swift:101-103): `--code` names `code.sqlite` — the store a
    /// code run answers its fingerprint to. The port opened `index.sqlite` for `index --code`
    /// and `status --code`, so a code run into a folder that already holds a media index
    /// refused its own index on the media fingerprint ("index: … photo140 shot280 … now: …
    /// code1 lines1800", exit 1) where the reference answers exit 0 with its rows in
    /// `code.sqlite`. Measured 2026-11-13 by `scripts/rust/twin-gate.sh`, which indexes main
    /// then code into one store; the twin corpus is small, so this verb is not otherwise
    /// covered by the pinned suites (they pass each store explicitly through the library).
    #[test]
    fn the_code_flag_names_the_code_store() {
        let store_of = |argv: &[&str]| {
            let owned: Vec<String> = argv.iter().map(|arg| arg.to_string()).collect();
            parse(&owned).map(|args| args.store_file())
        };
        assert_eq!(
            store_of(&["index", "some-folder"]),
            Ok(digup_core::MAIN_FILE)
        );
        assert_eq!(
            store_of(&["index", "some-folder", "--code"]),
            Ok(digup_core::CODE_FILE)
        );
        assert_eq!(
            store_of(&["status", "--index", "/tmp/idx", "--code"]),
            Ok(digup_core::CODE_FILE)
        );
        assert_eq!(
            store_of(&["status", "--index", "/tmp/idx"]),
            Ok(digup_core::MAIN_FILE)
        );
    }

    /// rehash target guard (measured 2026-12-07 & 2026-12-09): a bare `rehash` — no
    /// `--index` — refuses instead of defaulting to the live index folder and converting
    /// it (v7->v8). The footgun bit twice: a bare probe and `rehash --help` (an
    /// unrecognized flag that falls through to the same default). The guard fires BEFORE
    /// `IndexStore::open`, so this test never touches a store. An explicit `--index`
    /// stands the guard down.
    #[test]
    fn rehash_refuses_a_bare_invocation() {
        let err = rehash(&parse(&["rehash"].map(String::from)).unwrap()).unwrap_err();
        assert!(
            err.contains("explicit --index"),
            "the bare refusal must name --index, got: {err}"
        );
        // With --index present the guard's condition is met (the full verb needs a real
        // store, so assert the condition the guard reads, not the run).
        let named = parse(&["rehash", "--index", "/tmp/scratch"].map(String::from)).unwrap();
        assert!(
            named.value("--index").is_some(),
            "an explicit --index stands the guard down"
        );
    }

    /// The number shapes are pinned from probing Swift 6.4's `JSONSerialization`
    /// writer on this box (jsonprobe3/4.out): shortest digits, exponent form when
    /// the leading power is < -4 or ≥ 16, fixed form bare-integral, "-0" for the
    /// signed zero.
    #[test]
    fn the_cli_paths_are_the_url_standardized_shape() {
        // F-13 residual (a): main.swift:94-95 (`--index`) and 127-128
        // (the roots) run `URL(fileURLWithPath:
        // expandingTildeInPath).standardizedFileURL`. The standardize is
        // the port's measured `paths::standardize`; `URL(fileURLWithPath:)`
        // absolutizes a relative argument against the CWD. The audit-base
        // ran `expand_tilde` alone on `--index` — the relayed `index` string
        // carried the caller's `..`, doubled slashes and trailing slash.
        use super::{expand_tilde, url_path, PathBuf};
        let cwd = std::env::current_dir().unwrap();
        assert_eq!(url_path("/data/idx/"), PathBuf::from("/data/idx"));
        assert_eq!(url_path("/data//idx"), PathBuf::from("/data/idx"));
        assert_eq!(url_path("/data/x/../idx/."), PathBuf::from("/data/idx"));
        assert_eq!(url_path("/.."), PathBuf::from("/")); // surplus .. at the root drops
        assert_eq!(url_path("/a/b/../.."), PathBuf::from("/"));
        assert_eq!(url_path("rel"), cwd.join("rel")); // URL(fileURLWithPath:) absolutizes
        assert_eq!(url_path("./rel"), cwd.join("rel"));
        // The pops are lexical and climb ABOVE the CWD: standardizedFileURL
        // removes the pair a/.. then the pair cli/.., so a/../../rel from
        // crates/cli is crates/rel — what URL.standardizedFileURL answers.
        assert_eq!(url_path("a/../../rel"), cwd.parent().unwrap().join("rel"));
        let home = digup_core::paths::home().expect("the test box has a home");
        assert_eq!(url_path("~/x/"), home.join("x")); // the tilde runs FIRST
        assert_eq!(url_path("~"), home);
        // The audit-base shape, recorded inline (the fails-before): the
        // `--index` string passed expand_tilde untouched — verbatim garbage.
        assert_eq!(
            expand_tilde("/data/idx/../idx/").to_string_lossy(),
            "/data/idx/../idx/"
        );
        assert_eq!(expand_tilde("rel").to_string_lossy(), "rel");
        // And the relayed fact rides index_folder:
        let owned: Vec<String> = ["status", "--index", "/data/idx/../idx/"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        let args = parse(&owned).unwrap();
        assert_eq!(args.index_folder(), PathBuf::from("/data/idx"));
    }

    #[test]
    fn swift_number_shapes() {
        let cases: [(f64, &str); 16] = [
            (0.0, "0"),
            (-0.0, "-0"),
            (3.0, "3"),
            (2.5, "2.5"),
            (0.1, "0.1"),
            (1760000000.5, "1760000000.5"),
            (0.9708202862739563, "0.9708202862739563"),
            (1e15, "1000000000000000"),
            (1e16, "1e+16"),
            (1e17, "1e+17"),
            (1e18, "1e+18"),
            (1e21, "1e+21"),
            (1e-4, "0.0001"),
            (1e-5, "1e-05"),
            (9.9e-5, "9.9e-05"),
            (2.5e-8, "2.5e-08"),
        ];
        for (value, want) in cases {
            let number = serde_json::Number::from_f64(value).expect("every case is a finite f64");
            let got = super::swift_number(&number);
            assert_eq!(got, want, "{value}");
        }
        // Swift's writer's string escapes and container shapes (jsonprobe.out / 2.out).
        let rows = vec![serde_json::json!({
            "path": "/media/a/b.jpg",
            "info": {},
            "excerpt": "“café” — বাংলা \n tab\\ end\u{01}\u{1c}\u{7f}",
            "n": 1.0,
            "neg": -0.0,
        })];
        let want = "[\n  {\n    \"excerpt\" : \"“café” — বাংলা \\n tab\\\\ end\\u0001\\u001C\u{7f}\",\n    \"info\" : {\n\n    },\n    \"n\" : 1,\n    \"neg\" : -0,\n    \"path\" : \"\\/media\\/a\\/b.jpg\"\n  }\n]";
        assert_eq!(super::swift_json(&rows), want);
        // Empty top-level answers print "[", a blank line, "]" (jsonprobe.out).
        assert_eq!(super::swift_json(&[]), "[\n\n]");
    }

    /// `ByteCountFormatter(countStyle: .file)`, pinned by probing the formatter (Swift 6.4,
    /// corelibs Foundation) on these exact byte counts.
    #[test]
    fn byte_counts_match_the_formatter() {
        let cases: [(i64, &str); 34] = [
            (1, "1 byte"),
            (999, "999 bytes"),
            (1000, "1 KB"),
            (1049, "1 KB"),
            (1050, "1 KB"),
            (1150, "1 KB"),
            (1449, "1 KB"),
            (1450, "1 KB"),
            (1949, "2 KB"),
            (1950, "2 KB"),
            (4100, "4 KB"),
            (9999, "10 KB"),
            (10450, "10 KB"),
            (10500, "10 KB"),
            (10999, "11 KB"),
            (11000, "11 KB"),
            (11500, "12 KB"),
            (12300, "12 KB"),
            (41000, "41 KB"),
            (99999, "100 KB"),
            (105000, "105 KB"),
            (123000, "123 KB"),
            (999999, "1,000 KB"),
            (1000000, "1 MB"),
            (1234567, "1.2 MB"),
            (4100000, "4.1 MB"),
            (99999999, "100 MB"),
            (104999999, "105 MB"),
            (123456789, "123.5 MB"),
            (1049999999, "1.05 GB"),
            (1234567890, "1.23 GB"),
            (999999999999, "1,000 GB"),
            (1049999999999, "1.05 TB"),
            (1234567890123, "1.23 TB"),
        ];
        for (bytes, expected) in cases {
            assert_eq!(byte_count(bytes), expected, "{bytes}");
        }
    }

    /// The #178/#189 argument shapes: `--in` collects (REPEATED), `-C` and the new
    /// bare flags parse as flags, `--z-gate` takes its value (VALUED), and
    /// `scopePaths` is the folder_url + upper_drive shape — nil when unscoped.
    #[test]
    fn the_scope_flags_parse_the_pr_shape() {
        let args = parse(
            &[
                "search",
                "retry",
                "--in",
                "/data/photos",
                "--in",
                "/home/me/repo",
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(
            args.scope_paths(),
            Some(vec![
                "/data/photos".to_string(),
                "/home/me/repo".to_string()
            ])
        );
        assert!(args.list("--in").len() == 2);

        let unscoped = parse(&["search", "retry"].map(String::from)).unwrap();
        assert_eq!(unscoped.scope_paths(), None);

        // `-C` is a bare flag (not valued: the next token stays positional).
        let here = parse(&["search", "-C", "retry"].map(String::from)).unwrap();
        assert!(here.flag("-C"));
        let scoped = here.scope_paths().expect("--here scopes to the cwd");
        assert_eq!(scoped.len(), 1, "the cwd is the one scope");

        let flags =
            parse(&["search", "x", "--all", "--keyword", "--text", "--strong"].map(String::from))
                .unwrap();
        assert!(flags.all() && flags.keyword() && flags.want_text() && flags.strong_only());

        // --z-gate beside --zgate (Swift's zGate accessor).
        let gate = parse(&["search", "x", "--z-gate", "1.5"].map(String::from)).unwrap();
        assert_eq!(gate.z_gate(), 1.5);
        let gate = parse(&["search", "x", "--zgate", "2.5"].map(String::from)).unwrap();
        assert_eq!(gate.z_gate(), 2.5);
        let gate = parse(&["search", "x"].map(String::from)).unwrap();
        assert_eq!(gate.z_gate(), 2.0);
    }

    /// `--ext` (#206/#132/#188, 2026-11-25): collects as a REPEATED flag (its value
    /// never lands in the positional words) and `extensions_allow` normalizes the way
    /// the engine spells extensions — lowercase, leading dots stripped, commas split,
    /// blanks dropped. Empty: no filter.
    #[test]
    fn the_ext_flag_collects_and_the_allow_list_normalizes() {
        let args = parse(
            &[
                "search",
                "wakeboarding",
                "--ext",
                "mp4",
                "--ext",
                ".PDF,heic",
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(args.list("--ext"), ["mp4", ".PDF,heic"]);
        assert_eq!(args.positional, ["search", "wakeboarding"]);
        let allow = extensions_allow(&args.list("--ext"));
        assert_eq!(
            allow,
            ["mp4", "pdf", "heic"]
                .iter()
                .map(|s| s.to_string())
                .collect::<std::collections::HashSet<String>>()
        );
        assert!(extensions_allow(&[]).is_empty(), "empty: no filter");
        assert!(extensions_allow(&[" ".to_string()]).is_empty());
    }

    /// `kinds()` (#178/#189): case-insensitive, "document/documents/docs" map to doc,
    /// code joins the list, and the refusal names the full list.
    #[test]
    fn kinds_accept_the_agent_spellings() {
        use digup_core::model::FileKind;
        let kinds_of = |argv: &[&str]| {
            let owned: Vec<String> = argv.iter().map(|arg| arg.to_string()).collect();
            let args = parse(&owned).expect("the arguments parse");
            search_kinds(&args).map(|kinds| kinds.expect("a --kind list answers a set"))
        };
        let set = kinds_of(&["search", "x", "--kind", "Docs, PDF,CODE "]).expect("accepted");
        assert!(
            set.contains(&FileKind::Doc)
                && set.contains(&FileKind::Pdf)
                && set.contains(&FileKind::Code)
        );
        assert_eq!(set.len(), 3);

        let err = kinds_of(&["search", "x", "--kind", "screenshot,spreadsheet"]).unwrap_err();
        assert_eq!(
            err,
            "unknown kind spreadsheet; use screenshot, image, pdf, doc, audio, video, code"
        );
    }
}
