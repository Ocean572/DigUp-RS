//! Named indexes (stage-13, `targets.py`): the standalone media target plus
//! per-application targets. The main media index behaves exactly as it always
//! has; an application target is a NAMED (roots, index) pair the same server
//! supervises independently — its own writer lock (the flock lives beside the
//! index folder), its own jobs log, its own search-service child, its own
//! token. The engine changes nothing: it answers for any (roots, --index) pair.
//!
//! Registry sources, merged with env winning per name:
//!   DIGUP_SERVER_APP_TARGETS=nc=/media/nc:/media/nc2:/idx/nc;dc=/media/dc:/idx/dc
//!   `<config>/targets.json` — registrations made at runtime, persisted.
//! Validation is strict on purpose: names are lowercase slugs, roots and index
//! absolute, the index may not be the main index, `media` is reserved. A
//! malformed entry is refused at startup quoting the entry — a silently-dropped
//! target is an outage nobody asked for.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;

/// `MAIN_TARGET` (targets.py): the main media index's own name — reserved.
pub const MAIN_TARGET: &str = "media";

/// Python's `{x!r}` for a string — `'nc'` with single quotes (a literal `'`
/// rides as `\'`, a backslash as `\\`, control chars as `\xNN`). The 400/409
/// detail texts quote names this way, and the gate compares them byte for
/// byte: Rust's `{:?}` prints `"nc"` — double quotes — which is NOT Python's
/// repr for a plain string.
pub fn py_repr(text: &str) -> String {
    let mut out = String::from("'");
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

#[derive(Clone, Debug)]
pub struct Target {
    pub name: String,
    pub roots: Vec<String>,
    pub index: String,
    pub main: bool,
    /// #196 (2026-11-25) per-target skip lists: folders/extension sets THIS target
    /// leaves out, merged with the global env lists at scope build. The engine's
    /// flat law already filters each list per root at walk time (crawler.rs:291),
    /// so a target's list IS its per-root scope: it applies inside its own roots.
    pub exclude: Vec<String>,
    pub exclude_ext: Vec<String>,
}

/// `^[a-z0-9][a-z0-9-]{0,31}$` — names ride in log lines, jobs files, and URLs.
/// Compiled once (the review's §3.3): `name_ok` runs per registry row, and a
/// fresh compile per row is the registry's load cost. The pattern is a constant.
fn name_ok(name: &str) -> bool {
    static NAME_RE: OnceLock<Regex> = OnceLock::new();
    NAME_RE
        .get_or_init(|| Regex::new(r"^[a-z0-9][a-z0-9-]{0,31}$").expect("slug regex"))
        .is_match(name)
}

/// `_validated`: slug rules, absolute-path rules, the "not the main index"
/// rule. The ValueError texts ride along — the API answers 400 with them.
pub fn validated(
    name: &str,
    roots_blob: &str,
    index: &str,
    main_index: Option<&str>,
) -> Result<Target, String> {
    if !name_ok(name) {
        return Err(format!(
            "application target name {} is not a lowercase slug (letters, digits, dashes, starting with a letter)",
            py_repr(name)
        ));
    }
    if name == MAIN_TARGET {
        return Err("the target name 'media' is the main media index's own — reserved".into());
    }
    let roots: Vec<String> = roots_blob
        .split(':')
        .filter(|part| !part.trim().is_empty())
        .map(|part| part.to_string())
        .collect();
    if roots.is_empty() {
        return Err(format!("application target {} has no roots", py_repr(name)));
    }
    for root in &roots {
        if !Path::new(root).is_absolute() {
            return Err(format!(
                "application target {} root {} is not an absolute path",
                py_repr(name),
                py_repr(root)
            ));
        }
    }
    if !Path::new(index).is_absolute() {
        return Err(format!(
            "application target {} index {} is not an absolute path",
            py_repr(name),
            py_repr(index)
        ));
    }
    if let Some(main) = main_index {
        // os.path.realpath: the missing tail is no obstacle — resolve what is
        // there, keep the rest.
        if resolve(index) == resolve(main) {
            return Err(format!(
                "application target {} index is the main index — targets are separate indexes by definition (docs/API.md, named indexes)",
                py_repr(name)
            ));
        }
    }
    Ok(Target {
        name: name.to_string(),
        roots,
        index: index.to_string(),
        main: false,
        // The env/registration string form carries (name, roots, index) only;
        // skip lists ride targets.json + POST (#196), filled by the callers.
        exclude: Vec::new(),
        exclude_ext: Vec::new(),
    })
}

/// `parse_app_targets`: entries split on ';', each `name=roots:index` (roots
/// colon-separated, index the LAST folder). Raises quoting the entry.
pub fn parse_app_targets(value: &str, main_index: Option<&str>) -> Result<Vec<Target>, String> {
    let mut targets = Vec::new();
    for entry in value.split(';') {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let (name, sep, rest) = match entry.find('=') {
            Some(at) => (&entry[..at], true, &entry[at + 1..]),
            None => (entry, false, ""),
        };
        let parts: Vec<&str> = rest
            .split(':')
            .map(|part| part.trim())
            .filter(|part| !part.is_empty())
            .collect();
        if !sep || parts.len() < 2 {
            return Err(format!(
                "DIGUP_SERVER_APP_TARGETS: {} is not 'name=roots:index' (the index is the last colon-separated folder)",
                py_repr(entry)
            ));
        }
        let name = name.trim().to_lowercase();
        targets.push(validated(
            &name,
            &parts[..parts.len() - 1].join(":"),
            parts[parts.len() - 1].trim(),
            main_index,
        )?);
    }
    Ok(targets)
}

/// `load_targets_file`: a missing file is the empty registry; a corrupt one is
/// refused loudly (config files are operator facts, not suggestions).
pub fn load_targets_file(path: &Path, main_index: &str) -> Result<Vec<Target>, String> {
    let raw = match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<Value>(&text)
            .map_err(|exc| format!("{}: not valid JSON ({})", path.to_string_lossy(), exc))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{}: {}", path.to_string_lossy(), error)),
    };
    let mut targets = Vec::new();
    if let Some(map) = raw.as_object() {
        for (key, spec) in map {
            let name = key.trim().to_lowercase();
            let spec_obj = spec.as_object();
            let list = |field: &str| -> Vec<String> {
                spec_obj
                    .and_then(|spec| spec.get(field))
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .map(|item| item.as_str().unwrap_or_default().to_string())
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let roots: Vec<String> = list("roots");
            let index = spec_obj
                .and_then(|spec| spec.get("index"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let exclude = list("exclude");
            let exclude_ext = list("exclude_ext");
            let mut target = validated(&name, &roots.join(":"), &index, Some(main_index))?;
            target.exclude = exclude;
            target.exclude_ext = exclude_ext;
            targets.push(target);
        }
    }
    Ok(targets)
}

/// The registry with PYTHON dict order: main first, then the file targets,
/// then env additions (env wins per name, keeping the existing position). The
/// `/targets` listing publishes this order, so it is part of the contract.
#[derive(Default)]
pub struct Registry {
    order: Vec<String>,
    by_name: BTreeMap<String, Target>,
}

impl Registry {
    pub fn get(&self, name: &str) -> Option<&Target> {
        self.by_name.get(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Target> {
        self.order.iter().filter_map(|name| self.by_name.get(name))
    }

    pub fn insert(&mut self, target: Target) {
        if !self.order.contains(&target.name) {
            self.order.push(target.name.clone());
        }
        self.by_name.insert(target.name.clone(), target);
    }
}

/// `build_registry`: main first, app targets from the persisted file, then env
/// (env wins on a name clash: the operator's env is the authority).
pub fn build_registry(
    main_roots: &[String],
    main_index: &str,
    config_dir: &Path,
) -> Result<Registry, String> {
    let mut registry = Registry::default();
    registry.insert(Target {
        name: MAIN_TARGET.to_string(),
        roots: main_roots.to_vec(),
        index: main_index.to_string(),
        main: true,
        exclude: Vec::new(),
        exclude_ext: Vec::new(),
    });
    for target in load_targets_file(&config_dir.join("targets.json"), main_index)? {
        registry.insert(target);
    }
    for target in parse_app_targets(
        &std::env::var("DIGUP_SERVER_APP_TARGETS").unwrap_or_default(),
        Some(main_index),
    )? {
        // Env wins per name (the operator's env is the authority) — the env string form
        // cannot carry skip lists, so the runtime-registered ones (targets.json, #196)
        // SURVIVE the override: a recreation must not silently drop registration facts
        // (the 2026-11-22 recreation law, same class).
        let target = match registry.get(&target.name) {
            Some(old) => Target {
                exclude: old.exclude.clone(),
                exclude_ext: old.exclude_ext.clone(),
                ..target
            },
            None => target,
        };
        registry.insert(target);
    }
    Ok(registry)
}

/// #196 (2026-11-25): a target's skip lists merge with the global env lists —
/// union, global first, repeats dropped. The engine's flat law already filters the
/// list per root at walk time (crawler.rs:291), so the union IS the per-root scope:
/// each list applies inside the roots that contain it, never wider.
pub fn merge_skips(global: &[String], target: &[String]) -> Vec<String> {
    let mut merged = global.to_vec();
    for item in target {
        if !merged.contains(item) {
            merged.push(item.clone());
        }
    }
    merged
}

/// Containment — is `path` inside `root`, or equal to it? The review's §2.1:
/// the string-suffix `starts_with("{root}/")` fails on Windows backslash paths
/// (canonicalize answers `\\?\`/backslash), so `media_file` 404'd everything
/// and `target_for_path` always answered MAIN. POSIX keeps the pinned string
/// shape byte for byte (the contract suite pins the answers — and the
/// component form diverges from it only for a root of "/" itself, the
/// reference's own shape, kept); Windows compares component-wise
/// (`Path::starts_with`, separator-agnostic), case-insensitive (the
/// filesystem's law).
pub fn contains(root: &str, path: &str) -> bool {
    if cfg!(windows) {
        let root = root.to_lowercase();
        let path = path.to_lowercase();
        Path::new(&path).starts_with(Path::new(&root))
    } else {
        path == root || path.starts_with(&format!("{root}/"))
    }
}

/// The path relative to its containing `root` (None when not contained) —
/// the faces cover seam (main.rs) checks `<home>/<hash>/covers/<name>.jpg`
/// against the resolved media path. POSIX: the pinned string strip, byte for
/// byte; Windows: the component strip, case-folded (the filesystem's law).
pub fn relative_to(root: &str, path: &str) -> Option<String> {
    if cfg!(windows) {
        let root_folded = root.to_lowercase();
        let path_folded = path.to_lowercase();
        let root = Path::new(&root_folded);
        let path = Path::new(&path_folded);
        if !path.starts_with(root) {
            return None;
        }
        let skip = root.components().count();
        let mut relative = PathBuf::new();
        for (index, part) in path.components().enumerate() {
            if index >= skip {
                if let Component::Normal(part) = part {
                    relative.push(part);
                }
            }
        }
        Some(relative.to_string_lossy().into_owned())
    } else {
        path.strip_prefix(&format!("{root}/")).map(str::to_string)
    }
}

/// `target_for_path`: which target owns a media path — the longest matching
/// root wins (a target folder mounted under the media root is the more
/// specific owner), falling back to the main target.
pub fn target_for_path(registry: &Registry, path: &str) -> String {
    let mut best = MAIN_TARGET.to_string();
    let mut best_len = -1isize;
    let resolved = resolve(path);
    for target in registry.iter() {
        for root in &target.roots {
            let r = resolve(root);
            if contains(&r, &resolved) && r.chars().count() as isize > best_len {
                best = target.name.clone();
                best_len = r.chars().count() as isize;
            }
        }
    }
    best
}

/// `Path.resolve()` / `os.path.realpath`: symlinks and `.`/`..` resolved
/// against what exists; a missing tail rides on after the existing prefix
/// (Python's strict=False shape — the media paths the engine published exist,
/// so this is their real path).
pub fn resolve(path: &str) -> String {
    let target = Path::new(path);
    let absolute = if target.is_absolute() {
        PathBuf::from(target)
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("/"))
            .join(target)
    };
    match std::fs::canonicalize(&absolute) {
        Ok(real) => real.to_string_lossy().into_owned(),
        Err(_) => lexical(&absolute).to_string_lossy().into_owned(),
    }
}

/// Drop `.` components and apply `..` lexically from an absolute start (`..` above the
/// root pops nothing — PathBuf::pop on "/" is a no-op, which is what `lexical` fed
/// `clean` before; one spelling of the fold, Python's resolve() on the missing-tail
/// path — the shape realpath produces for the existing part).
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    fold(path, &mut out);
    out
}

fn fold(path: &Path, out: &mut PathBuf) {
    // Windows carries its drive prefix (`C:`) through the fold — the review's
    // §2.1: dropping Component::Prefix lost the drive letter on the
    // canonicalize-failure path. POSIX has no Prefix component, and this loop
    // is byte-identical to the old fold for "/"-style paths: RootDir resets
    // to "/", ParentDir pops (a no-op at the root — the gate below changes
    // nothing there), Normal pushes, CurDir drops.
    let mut prefix: Option<&OsStr> = None;
    let mut root_depth = 0usize;
    for part in path.components() {
        match part {
            Component::Prefix(part) => prefix = Some(part.as_os_str()),
            Component::RootDir => {
                out.clear();
                if let Some(prefix) = prefix {
                    out.push(prefix);
                }
                out.push(std::path::MAIN_SEPARATOR_STR);
                root_depth = out.components().count();
            }
            Component::CurDir => {}
            Component::ParentDir => {
                // Pop only below the root: POSIX's "/" pop is already a no-op
                // (the gate changes no byte there); under a Windows drive the
                // separator must SURVIVE the pop, or the next push lands
                // drive-relative ("C:b", not "C:\b").
                if out.components().count() > root_depth {
                    out.pop();
                }
            }
            Component::Normal(part) => out.push(part),
        }
    }
}

#[cfg(test)]
mod tests {
    /// The two registry tests below are unix-only: the loader's roots ride a
    /// colon-joined blob (`validated` splits on ':', and `load_targets_file` joins
    /// the JSON array the same way) — the format the Python engine's `targets.py`
    /// carries, and a Windows root's drive letter ("C:") is a colon. No registry
    /// source can express a Windows root until the blob format changes, so there
    /// is no Windows shape to pin here (measured on the Windows leg: the file
    /// form's "C:/srv/web" loads as roots ["C", "/srv/web"], and "C" fails the
    /// absolute-path gate). Application targets stay unix until then.

    /// #196 (2026-11-25): `targets.json` carries each target's OWN skip lists, and
    /// a registration written without them loads as none (the byte-parity shape).
    #[test]
    #[cfg(not(windows))]
    fn targets_file_rows_carry_their_skip_lists() {
        let dir = std::env::temp_dir().join("digup-targets-skips");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("targets.json"),
            r#"{"web": {"roots": ["/srv/web"], "index": "/idx/web",
                        "exclude": ["/srv/web/cache"], "exclude_ext": ["mp4"]},
                "plain": {"roots": ["/srv/plain"], "index": "/idx/plain"}}"#,
        )
        .unwrap();
        let targets = super::load_targets_file(&dir.join("targets.json"), "/idx/main").unwrap();
        let web = targets.iter().find(|t| t.name == "web").expect("web row");
        assert_eq!(web.exclude, vec!["/srv/web/cache".to_string()]);
        assert_eq!(web.exclude_ext, vec!["mp4".to_string()]);
        let plain = targets
            .iter()
            .find(|t| t.name == "plain")
            .expect("plain row");
        assert!(plain.exclude.is_empty() && plain.exclude_ext.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// #196 (2026-11-25): an env override of a name keeps the registered skip lists
    /// (env carries roots/index only — a recreation must not drop registration facts).
    /// Pinned single-threaded: env is process-global.
    #[test]
    #[cfg(not(windows))]
    fn env_override_of_a_name_keeps_the_registered_skip_lists() {
        let dir = std::env::temp_dir().join("digup-targets-env");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("targets.json"),
            r#"{"web": {"roots": ["/srv/web"], "index": "/idx/web",
                        "exclude": ["/srv/web/cache"], "exclude_ext": ["mp4"]}}"#,
        )
        .unwrap();
        std::env::set_var("DIGUP_SERVER_APP_TARGETS", "web=/srv/other:/idx/web");
        let registry = super::build_registry(&[], "/idx/main", &dir).unwrap();
        std::env::remove_var("DIGUP_SERVER_APP_TARGETS");
        let web = registry.get("web").expect("web target");
        assert_eq!(web.roots, vec!["/srv/other".to_string()]); // env wins per name
        assert_eq!(web.exclude, vec!["/srv/web/cache".to_string()]); // the lists survive
        assert_eq!(web.exclude_ext, vec!["mp4".to_string()]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// #196 (2026-11-25): the merge law — global first, target additions after,
    /// repeats dropped (the engine's argv carries the union once per entry).
    #[test]
    fn merge_skips_is_a_global_first_union() {
        let global = ["/a".to_string(), "/b".to_string()];
        let target = ["/b".to_string(), "/c".to_string()];
        assert_eq!(
            super::merge_skips(&global, &target),
            vec!["/a".to_string(), "/b".to_string(), "/c".to_string()]
        );
        assert_eq!(super::merge_skips(&global, &[]), global.to_vec());
        assert_eq!(super::merge_skips(&[], &target), target.to_vec());
    }
}
