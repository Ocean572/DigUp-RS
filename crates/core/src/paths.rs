//! Path operations as Swift's `NSString`/`URL` do them (`FolderSelection`, `Crawler`): the
//! crawl compares and reports paths, so the pieces (extension, stem, parent) and the
//! lexical standardization must behave exactly as Foundation does — `Path` alone does not
//! (`Path::parent` of "a/b" is "a", `deletingLastPathComponent` of "/a/b" is "/a", and the
//! crawl stops at "/" with `parent.count > 1`).

use std::path::{Path, PathBuf};

/// The llama.cpp log beside the index, by the name the app and the server read it under:
/// `worker.log` for the indexing worker (`main.swift:519`'s `makeEmbedder(textOnly: false, log:)`,
/// IndexService.swift), `worker-query.log` for the query encoder (`SearchService.swift`). The
/// helpers write them, the shell shows their tails, so the names are the engine's, not a
/// caller's: `digup_core::paths::WORKER_LOG` is their one home. The shell's own copy
/// (`shell/src-tauri`, which links nothing) spells them as literals.
pub const WORKER_LOG: &str = "worker.log";
pub const WORKER_QUERY_LOG: &str = "worker-query.log";

/// Windows spells every path the engine touches in ONE form: slashes. Foundation
/// (`URL(fileURLWithPath:)`, `standardizedFileURL`) normalizes `\` to `/` there, so the
/// Swift-era rows, scope bounds, and range comparisons were all slash-form, byte-wise.
/// Rust's `PathBuf::push` and `std::fs::canonicalize` answer backslashes, and a mixed
/// spelling splits the byte-wise comparisons the scope rides on: rows stored
/// `D:/root/files\x.png` (walkdir joining a slash root with `\`) fall out of a scope
/// whose bound ends `/` (0x2F < 0x5C) — measured 2026-11-19 on the packages gate: sync
/// added 5 rows, scoped counters reported `files:0 pending:0`, the second sync called the
/// same files new, and the re-INSERT died `UNIQUE constraint failed: files.path`.
/// On unix this is the identity (a backslash is a filename character there).
pub fn to_slashes(path: &str) -> String {
    if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_string()
    }
}

/// `URL.standardizedFileURL.path` (`Crawler.swift:60, 65` — the roots the walk runs on;
/// `FolderSelection` standardizes the same way): lexical cleanup of ".", ".." and duplicate
/// slashes, RFC 3986's remove-dot-segments. A ".." at the root is dropped (Foundation: `/..`
/// standardizes to `/`). Symlinks are NOT resolved (that is `real_path` below). The crawler
/// standardizes its roots, so every string the walk reports — the progress lines' `root:`,
/// the `leftOut` keys, every candidate path, and the dataset roots exclusion — is canonical:
/// `/data/photos/.`, `/data//photos`, `/data/photos/` all answer `/data/photos`
/// (DIGUP_SERVER_APP_TARGETS carries the operator's colon-listed root strings). On Windows
/// `\` is a separator (Foundation normalizes it, `to_slashes` above), so `C:\a\b` and
/// `C:/a/b` standardize alike; verbatim and UNC roots (`\\?\`, `\\server`) return in slash
/// form untouched — they carry no dot-segments to clean.
pub fn standardize(path: &str) -> String {
    let path = to_slashes(path);
    if cfg!(windows) && path.starts_with("//") {
        return path;
    }
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => continue,
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push(part);
                }
            }
            _ => parts.push(part),
        }
    }
    let joined = parts.join("/");
    if absolute {
        format!("/{}", joined)
    } else if joined.is_empty() {
        ".".to_string()
    } else {
        joined
    }
}

/// `NSString.deletingLastPathComponent`: "/a/b" → "/a", "/a" → "/", "/" → "/".
/// The crawl's recursion guards lean on this: it stops when the parent is "/" (count 1).
pub fn parent(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(0) => "/".to_string(),
        Some(index) => trimmed[..index].to_string(),
        // "a" → ""; "/" → "/" (Foundation keeps the root a root: `parent.count > 1` is the
        // crawl's recursion guard).
        None if path.starts_with('/') => "/".to_string(),
        None => String::new(),
    }
}

/// The trailing-slash form of `folder` as a **prefix**: `folder` when it already ends with `/`,
/// else `folder + "/"` — the bound `is_inside` builds. Callers that need the bound itself (a
/// `strip_prefix` group, an index-range start, a cut offset) take it from here, so the engine
/// spells the rule once (FolderSelection.swift:107).
pub fn bound(folder: &str) -> String {
    if folder.ends_with('/') {
        folder.to_string()
    } else {
        format!("{folder}/")
    }
}

/// `FolderSelection.isInside`: is `path` a path under `folder`? The workspace's ONE
/// implementation (the engine spells it once, FolderSelection.swift:107): the prefix is the
/// folder with its trailing slash kept, or one slash appended — so a folder is never inside
/// itself ("a" is not under "a/"), and the filesystem root IS inside itself ("/" carries
/// its own slash, and `files_under`'s covering rule uses that exactly as
/// IndexStore.swift:607 does).
pub fn is_inside(path: &str, folder: &str) -> bool {
    path.starts_with(&bound(folder))
}

/// `FolderSelection.realPath` (FolderSelection.swift:116-124): the realpath of a path, the
/// path itself when it can't be resolved (the walk reports real paths: /private/var where the
/// root says /var). The engine's two branches are the two system calls, and the port mirrors
/// the split: `realpath(3)` exists only in the libc crate's unix module (measured on this box
/// 2026-11-13: `libc::realpath` on `x86_64-pc-windows-msvc` → `error[E0425]: cannot find
/// function realpath in crate libc`, which is the whole `crates/core` Windows build dying at
/// this line, and `.github/workflows/rust-release.yml:45` gates the Gates matrix on
/// `windows-latest`), so Windows gets Foundation's branch —
/// `URL(fileURLWithPath:).resolvingSymlinksInPath()`, whose Rust shape is
/// `std::fs::canonicalize`. `canonicalize` answers a verbatim path (`\\?\C:\Users…`), which
/// Foundation's URL does not, so the prefix is dropped; the comparison these values feed
/// (`model.rs::path_ranges`, `crawler.rs`'s scope) is bytewise, and a `\\?\` spelling would
/// never match the root the app stored.
pub fn real_path(path: &str) -> String {
    #[cfg(unix)]
    {
        let Ok(c_path) = std::ffi::CString::new(path) else {
            return path.to_string();
        };
        unsafe {
            let resolved = libc::realpath(c_path.as_ptr(), std::ptr::null_mut());
            if resolved.is_null() {
                return path.to_string();
            }
            let text =
                String::from_utf8_lossy(std::ffi::CStr::from_ptr(resolved).to_bytes()).into_owned();
            libc::free(resolved as *mut libc::c_void);
            text
        }
    }
    #[cfg(not(unix))]
    {
        let resolved = std::fs::canonicalize(Path::new(path)).ok().map(|real| {
            let text = real.to_string_lossy().into_owned();
            let text = match text.strip_prefix(r"\\?\") {
                Some(stripped) => stripped.to_string(),
                None => text,
            };
            // canonicalize answers backslashes; the comparison these values feed is
            // bytewise against the slash-form roots the engine stores — Foundation's
            // resolvingSymlinksInPath spells Windows with slashes (to_slashes above).
            to_slashes(&text)
        });
        resolved.unwrap_or_else(|| path.to_string())
    }
}

/// `FileSystem.program(_:)` (Files+Portable.swift:146-151): the name as an OS program is
/// spelled here — `ffmpeg.exe` on Windows.
pub fn program(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// `FileManager.isExecutableFile(atPath:)`: a file the OS will run. Off Windows that is the
/// owner bits; on Windows `FileManager` asks for an executable extension, which is what the
/// candidate's name already carries (`program` added `.exe`), so presence is the test.
pub fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.is_file()
            && path
                .metadata()
                .map(|meta| meta.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// `FileSystem.executable(_:)` (Files+Portable.swift:153-168): `name` on PATH. The split is
/// the platform's (`;` on Windows, `:` elsewhere) and so is the fallback PATH
/// (`/usr/local/bin:/usr/bin:/bin` when the environment has none, the empty list on Windows).
fn on_path(name: &str) -> Option<String> {
    let (separator, default): (char, &str) = if cfg!(windows) {
        (';', "")
    } else {
        (':', "/usr/local/bin:/usr/bin:/bin")
    };
    let path = std::env::var("PATH")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| default.to_string());
    let name = program(name);
    for folder in path.split(separator).filter(|folder| !folder.is_empty()) {
        let candidate = std::path::Path::new(folder).join(&name);
        if is_executable(&candidate) {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

/// `FFmpeg.find(_:)` / `FileSystem.executable(_:)` (Media+Portable.swift:9-18):
/// `$DIGUP_FFMPEG` (a FOLDER), the folder this executable sits in, then PATH.
///
/// The engine resolves each tool ONCE (`static let ffmpeg, ffprobe`), so the answer is
/// cached here for the life of the process: the estimate asks per media file, and a tree of
/// tens of thousands of video files would re-scan `$DIGUP_FFMPEG`, the executable's folder
/// and every PATH folder per file — the estimate verb already races its own walk ceiling
/// (`DIGUP_SERVER_ESTIMATE_TIMEOUT_S`). One lookup for the whole workspace: `crates/native`'s
/// ffmpeg seam calls this too (it depends on core, not the reverse), which is the fix for the
/// two twins drifting — the copy in core was the one missing Windows' `.exe` suffix and `;`
/// PATH separator, so `duration_of` answered 0 for every media file on Windows.
pub fn find_program(name: &str) -> Option<String> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let found = {
        let cache = cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(known) = cache.get(name) {
            return known.clone();
        }
        lookup(name)
    };
    cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(name.to_string(), found.clone());
    found
}

fn lookup(name: &str) -> Option<String> {
    let spelled = program(name);
    let mut folders: Vec<std::path::PathBuf> = Vec::new();
    if let Some(chosen) = std::env::var("DIGUP_FFMPEG")
        .ok()
        .filter(|value| !value.is_empty())
    {
        folders.push(std::path::PathBuf::from(chosen));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(folder) = exe.parent() {
            folders.push(folder.to_path_buf());
        }
    }
    for folder in folders {
        let candidate = folder.join(&spelled);
        if is_executable(&candidate) {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    on_path(name)
}

/// `NSString.pathExtension` (empty for names without one, like ".hidden").
pub fn extension(name: &str) -> &str {
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
}

/// `NSString.deletingPathExtension`: the name without its extension.
pub fn stem(name: &str) -> &str {
    Path::new(name)
        .file_stem()
        .and_then(|inner| inner.to_str())
        .unwrap_or(name)
}

/// `NSString.lastPathComponent`.
pub fn last_component(name: &str) -> &str {
    Path::new(name)
        .file_name()
        .and_then(|inner| inner.to_str())
        .unwrap_or(name)
}

/// `expandingTildeInPath`: a leading `~` or `~/` is the home folder. Without a
/// home (neither HOME nor USERPROFILE set), the tilde rides literally — there
/// is nothing honest to expand it to.
pub fn expand_tilde(path: &str) -> PathBuf {
    let Some(home) = crate::paths::home() else {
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

/// The device's home folder — the ONE home for the lookup (the review's §2.1):
/// HOME first, then USERPROFILE (native Windows: MSYS sets HOME, a native
/// cmd/PowerShell session does not, and without this arm the index becomes
/// cwd-relative there). Neither set → `None`: callers refuse in their own
/// shape (the repo's law — report refusals, never paper over them; the old
/// silent `/root`/`.`/`""` fallbacks are gone). The value rides the engine's
/// ONE path form (slashes on Windows via `to_slashes`, the identity on unix) —
/// it feeds bytewise comparisons with crawl paths and folder tables.
pub fn home() -> Option<PathBuf> {
    let raw = std::env::var("HOME")
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| {
            std::env::var("USERPROFILE")
                .ok()
                .filter(|value| !value.is_empty())
        })?;
    Some(PathBuf::from(to_slashes(&raw)))
}

#[cfg(test)]
mod tests {
    use super::{is_inside, real_path, standardize, to_slashes};

    /// The engine's fallback (`guard let real = realpath(path, nil) else { return path }`,
    /// FolderSelection.swift:120): a path the system cannot resolve keeps its own spelling,
    /// so the crawl's scope and the index's path ranges stay comparable.
    #[test]
    fn a_path_that_cannot_resolve_is_answered_as_given() {
        assert_eq!(
            real_path("/definitely-not-here/x"),
            "/definitely-not-here/x"
        );
    }

    /// The ONE form the engine stores and compares (see `to_slashes`): a no-op on unix —
    /// a backslash there is a filename character, and the byte contract must not move —
    /// and the slash spelling on Windows, where Foundation spelled everything that way
    /// and the packages gate measured the split 2026-11-19.
    #[test]
    fn one_path_form_on_both_platforms() {
        if cfg!(windows) {
            assert_eq!(to_slashes(r"C:\Users\a\b.txt"), "C:/Users/a/b.txt");
            assert_eq!(standardize(r"C:\Users\a\.\b.txt"), "C:/Users/a/b.txt");
            // `c/./d/../e`: the dot is a no-op and `d/..` cancels `d`, so the walk lands on `c/e`.
            assert_eq!(standardize("C:\\a\\b//c/./d/../e"), "C:/a/b/c/e");
            // Verbatim and UNC roots carry no dot-segments to clean: slash form, untouched.
            assert_eq!(standardize(r"\\?\C:\a\b"), "//?/C:/a/b");
            assert_eq!(standardize(r"\\server\share\x"), "//server/share/x");
            let real = real_path(&std::env::temp_dir().to_string_lossy());
            assert!(
                !real.contains('\\'),
                "real_path answers the slash form: {real}"
            );
            assert!(!real.starts_with("//?/"), "and no verbatim prefix: {real}");
        } else {
            assert_eq!(to_slashes("/a\\b"), "/a\\b");
            assert_eq!(standardize("/a\\b/."), "/a\\b");
        }
    }

    /// The resolved spelling, not the one typed: the crawl reports `/private/var/folders/…`
    /// where the root says `/var/folders/…`, and `path_ranges` needs both spellings
    /// (IndexStore.swift:100-103). Compared against the target's own realpath so the
    /// platform's own `/tmp` → `/private/tmp` style rule is on both sides.
    /// `FolderSelection.isInside` (FolderSelection.swift:107-109), pinned at the shapes
    /// the workspace's callers depend on. The prefix is `folder` when it ends with `/`
    /// and `folder + "/"` otherwise — which is what makes a folder NOT inside itself
    /// ("a" does not start with "a/") while the filesystem root IS inside itself ("/"
    /// carries its own slash, and `files_under`'s covering rule reads that exactly as
    /// IndexStore.swift:607 does), and what makes a double-slash spelling refuse a
    /// plain path ("a/x" is not under "a//").
    #[test]
    fn inside_follows_the_prefix_rule() {
        assert!(is_inside("/data/in/a.jpg", "/data"));
        assert!(is_inside("/data/in/a.jpg", "/data/"));
        assert!(is_inside("/data/x//y", "/data/x//"));
        assert!(
            !is_inside("/data", "/data"),
            "a folder is not inside itself: the prefix carries the slash the path lacks"
        );
        assert!(
            !is_inside("/data/a.jpg", "/data//"),
            "the hasSuffix branch: a doubled-slash folder demands the doubled spelling"
        );
        assert!(
            is_inside("/", "/"),
            "the root carries its own slash; `files_under` skips a listed root it covers (607)"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_is_answered_by_its_target() {
        let tmp = tempfile::tempdir().expect("a temp folder");
        let target = tmp.path().join("target");
        std::fs::create_dir(&target).expect("the target folder");
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&target, &link).expect("the symlink");
        assert_eq!(
            real_path(&link.to_string_lossy()),
            real_path(&target.to_string_lossy())
        );
    }
}
