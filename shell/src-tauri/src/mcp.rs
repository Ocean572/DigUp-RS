//! The desktop app's MCP integration (Settings → General).
//!
//! The engine IS an MCP server: `digup mcp` on stdin/stdout speaks JSON-RPC 2.0 the way every
//! MCP client speaks it, on the folders this app indexes. Nothing runs as a service and nothing
//! is installed — the agent spawns the binary. The app's job is only to hand the agent the entry
//! that spawns it, and it does that in the three shapes agents read:
//!
//! * **Claude Desktop** (`claude_desktop_config.json` under the vendor's Claude folder —
//!   Application Support on the Mac, `%APPDATA%` on Windows, `~/.config` on Linux): the checkbox
//!   adds ONE server entry named `digup`, refreshed whenever the folders change.
//! * **Any other client** (Cursor, Claude Code, Codex CLI, Gemini CLI, opencode, …): the same
//!   `mcpServers` document as text, `config_text` — the panel's Copy button puts it on the
//!   clipboard, and each client's own MCP settings take it verbatim.
//! * **A project folder** (`.mcp.json` — the file Claude Code, Cursor, Codex CLI and opencode read
//!   in a project): `write_project_config` merges our entry into the person's file.
//!
//! Every one of those files is the person's, not ours: every other server and every other key is
//! left where it is, the write is atomic, the first write keeps one `.digupbak` copy, and a file
//! we cannot read as JSON is refused, never rebuilt — "your settings are yours" is the rule the
//! panel states. A machine with no Claude folder is told so plainly: the app does not create
//! another program's install folder, and the copy route needs no install at all.

use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// Claude Desktop's settings file, per OS. A machine that names no user config folder
/// has none (and the switch says so) — the file's folder appearing is Claude's install.
pub fn config_file() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join("Library/Application Support/Claude"));
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA").map(|appdata| PathBuf::from(appdata).join("Claude"));
    #[cfg(all(unix, not(target_os = "macos")))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .map(|config| config.join("Claude"));
    base.map(|folder| folder.join("claude_desktop_config.json"))
}

/// The entry: `digup mcp` over the app's current daemon arguments. The `search-service`
/// token becomes `mcp` — the flags and folders after it are verbatim, so the agent reads
/// exactly what the app indexes (the entry refresh rides `apply_folders`, like the helper's
/// own launch list).
pub fn entry(helper: &Path, daemon_args: &[String]) -> Value {
    let mut args = vec!["mcp".to_string()];
    args.extend(daemon_args.iter().skip(1).cloned());
    json!({"command": helper.display().to_string(), "args": args})
}

/// The words a refusal uses to name the file it touches. The Claude sentences are the pinned ones
/// the tests quote; a project's file rides the same shapes under its own name.
const CLAUDE_OWNER: &str = "Claude Desktop's settings";
const PROJECT_OWNER: &str = "the folder's .mcp.json settings";

/// Add/replace the `digup` server. A missing file inside an existing Claude folder is a
/// fresh install's shape: a clean document. A missing Claude folder is "not installed
/// here", said plainly — the app does not create another program's install folder.
pub fn enable(path: &Path, helper: &Path, daemon_args: &[String]) -> Result<(), String> {
    let folder_ok = path.parent().map(Path::exists).unwrap_or(false);
    if !folder_ok {
        return Err(
            "Claude Desktop is not installed here: its settings folder is not on this computer"
                .into(),
        );
    }
    enable_in(path, helper, daemon_args, CLAUDE_OWNER)
}

/// Remove the `digup` server, leaving every other entry. A missing file has nothing to
/// remove: a clean answer, and no file created to say so.
pub fn disable(path: &Path) -> Result<(), String> {
    disable_in(path, CLAUDE_OWNER)
}

/// A project's `.mcp.json` (the file Claude Code, Cursor, Codex CLI and opencode read in a project
/// folder): our entry, merged into whatever the folder's file already holds. The folder must be
/// there — a path the panel picked cannot be a path that does not exist.
pub fn write_project_config(
    folder: &Path,
    helper: &Path,
    daemon_args: &[String],
) -> Result<(), String> {
    if !folder.is_dir() {
        return Err("that folder is not on this computer".into());
    }
    enable_in(
        &folder.join(".mcp.json"),
        helper,
        daemon_args,
        PROJECT_OWNER,
    )
}

/// Remove our entry from a folder's `.mcp.json`, leaving every other server there.
pub fn clear_project_config(folder: &Path) -> Result<(), String> {
    disable_in(&folder.join(".mcp.json"), PROJECT_OWNER)
}

/// The config any MCP client reads: the same `mcpServers` document Claude Desktop's file carries,
/// as text. Every client's own MCP settings take this shape — Claude Desktop's file, a project's
/// `.mcp.json`, a client's config UI — so the panel's Copy button is the route that needs nothing
/// installed on this computer.
pub fn config_text(helper: &Path, daemon_args: &[String]) -> String {
    let doc = json!({ "mcpServers": { "digup": entry(helper, daemon_args) } });
    format!(
        "{}\n",
        serde_json::to_string_pretty(&doc).expect("a built document")
    )
}

/// Is our entry in a client's settings file? The panel's state line reads this: the file is the
/// person's, so we look at one key and nothing else, and a file we cannot read answers "no entry".
pub fn entry_is_present(path: &Path) -> bool {
    read_document(path, CLAUDE_OWNER)
        .map(|doc| {
            doc.get("mcpServers")
                .and_then(Value::as_object)
                .is_some_and(|servers| servers.contains_key("digup"))
        })
        .unwrap_or(false)
}

fn enable_in(
    path: &Path,
    helper: &Path,
    daemon_args: &[String],
    owner: &str,
) -> Result<(), String> {
    let mut doc = read_document(path, owner)?;
    backup_once(path).map_err(|error| format!("cannot back up {owner}: {error}"))?;
    let servers = doc
        .entry("mcpServers".to_string())
        .or_insert_with(|| json!({}));
    let Some(servers) = servers.as_object_mut() else {
        return Err(format!(
            "{owner} mcpServers entry is not a settings list — fixing it is your call"
        ));
    };
    servers.insert("digup".to_string(), entry(helper, daemon_args));
    write_document(path, &doc, owner)
}

fn disable_in(path: &Path, owner: &str) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let mut doc = read_document(path, owner)?;
    backup_once(path).map_err(|error| format!("cannot back up {owner}: {error}"))?;
    if let Some(servers) = doc.get_mut("mcpServers").and_then(Value::as_object_mut) {
        servers.remove("digup");
    }
    write_document(path, &doc, owner)
}

fn read_document(path: &Path, owner: &str) -> Result<Map<String, Value>, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(error) => return Err(format!("cannot read {owner}: {error}")),
    };
    if text.trim().is_empty() {
        return Ok(Map::new()); // an empty file means an empty document, not a broken one
    }
    match serde_json::from_str::<Value>(text.trim()) {
        Ok(Value::Object(doc)) => Ok(doc),
        Ok(_) => Err(format!(
            "{owner} are not a settings list — fixing them is your call"
        )),
        Err(_) => Err(format!(
            "{owner} do not read as JSON — fixing them is your call; DigUp will not rewrite them"
        )),
    }
}

fn write_document(path: &Path, doc: &Map<String, Value>, owner: &str) -> Result<(), String> {
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(&Value::Object(doc.clone())).expect("a built document")
    );
    let temp = path.with_extension("json.digup-tmp");
    fs::write(&temp, &text).map_err(|error| format!("cannot write {owner}: {error}"))?;
    fs::rename(&temp, path).map_err(|error| format!("cannot write {owner}: {error}"))
}

/// The first write under our hand keeps one backup copy, named for our own touch.
fn backup_once(path: &Path) -> std::io::Result<()> {
    if path.exists() {
        let backup = path.with_extension("json.digupbak");
        if !backup.exists() {
            fs::copy(path, &backup)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn daemon() -> Vec<String> {
        vec![
            "search-service".into(),
            "--index".into(),
            "/home/me/digup-index".into(),
            "--code-root".into(),
            "/home/me/code".into(),
            "/data/photos".into(),
        ]
    }

    #[test]
    fn the_entry_is_the_app_daemon_arguments_with_the_mcp_verb() {
        let entry = entry(Path::new("/usr/lib/DigUp/helper/digup"), &daemon());
        assert_eq!(entry["command"], "/usr/lib/DigUp/helper/digup");
        let args = entry["args"].as_array().expect("args");
        assert_eq!(args[0], "mcp");
        let joined = args
            .iter()
            .map(|a| a.as_str().expect("text"))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(!joined.contains("search-service"), "{joined}");
        assert!(joined.contains("--index /home/me/digup-index"), "{joined}");
        assert!(joined.contains("--code-root /home/me/code"), "{joined}");
        assert!(joined.ends_with("/data/photos"), "{joined}");
    }

    #[test]
    fn enabling_adds_only_the_digup_server_and_keeps_everything_else() {
        let work = tempfile::tempdir().expect("a work folder");
        let file = work.path().join("claude_desktop_config.json");
        fs::write(
            &file,
            r#"{"mcpServers":{"other":{"command":"x"}},"preferences":{"theme":"dark"}}"#,
        )
        .expect("an existing file");
        enable(&file, Path::new("/helper/digup"), &daemon()).expect("enable writes");
        let doc: Value =
            serde_json::from_str(&fs::read_to_string(&file).expect("read back")).expect("json");
        let servers = doc["mcpServers"].as_object().expect("servers");
        assert_eq!(servers.len(), 2, "the person's server and ours");
        assert!(servers.contains_key("other"));
        assert_eq!(
            doc["preferences"]["theme"], "dark",
            "a key outside mcpServers"
        );
        assert_eq!(servers["digup"]["args"].as_array().expect("args")[0], "mcp");
        assert!(
            work.path()
                .join("claude_desktop_config.json.digupbak")
                .exists(),
            "the first write backs up"
        );
    }

    #[test]
    fn disabling_removes_only_the_digup_server() {
        let work = tempfile::tempdir().expect("a work folder");
        let file = work.path().join("claude_desktop_config.json");
        fs::write(&file, r#"{"mcpServers":{"other":{"command":"x"}}}"#).expect("a file");
        enable(&file, Path::new("/helper/digup"), &daemon()).expect("enable");
        disable(&file).expect("disable");
        let doc: Value =
            serde_json::from_str(&fs::read_to_string(&file).expect("read back")).expect("json");
        let servers = doc["mcpServers"].as_object().expect("servers");
        assert!(!servers.contains_key("digup"), "our entry is gone");
        assert!(servers.contains_key("other"), "the person's entry stays");
    }

    #[test]
    fn a_fresh_install_file_is_created_and_a_missing_install_is_named() {
        let work = tempfile::tempdir().expect("a work folder");
        let file = work.path().join("claude_desktop_config.json");
        enable(&file, Path::new("/helper/digup"), &daemon())
            .expect("the folder is there, the file may be new");
        let doc: Value =
            serde_json::from_str(&fs::read_to_string(&file).expect("read back")).expect("json");
        assert!(doc["mcpServers"]["digup"].is_object());
        // No Claude folder at all: the switch's answer names the fact.
        let missing = work.path().join("nope/claude_desktop_config.json");
        assert_eq!(
            enable(&missing, Path::new("/helper/digup"), &daemon()).unwrap_err(),
            "Claude Desktop is not installed here: its settings folder is not on this computer"
        );
        disable(&missing).expect("nothing to remove is a clean answer");
        assert!(!missing.exists(), "disable created no file");
    }

    #[test]
    fn a_file_we_cannot_read_is_refused_not_rebuilt() {
        let work = tempfile::tempdir().expect("a work folder");
        let file = work.path().join("claude_desktop_config.json");
        fs::write(&file, "{ not json").expect("a broken file");
        let before = fs::read_to_string(&file).expect("read");
        let error = enable(&file, Path::new("/helper/digup"), &daemon()).expect_err("refused");
        assert!(error.contains("not read as JSON"), "{error}");
        assert_eq!(
            fs::read_to_string(&file).expect("read back"),
            before,
            "the person's bytes are untouched"
        );
        assert!(disable(&file).is_err(), "disable reads before it removes");
        assert_eq!(fs::read_to_string(&file).expect("still untouched"), before);
        fs::write(&file, r#"{"mcpServers":"not a list"}"#).expect("a hostile shape");
        assert!(enable(&file, Path::new("/helper/digup"), &daemon()).is_err());
    }

    #[test]
    fn an_empty_file_is_an_empty_document_not_a_broken_one() {
        let work = tempfile::tempdir().expect("a work folder");
        let file = work.path().join("claude_desktop_config.json");
        fs::write(&file, "\n").expect("an empty file");
        enable(&file, Path::new("/helper/digup"), &daemon())
            .expect("an empty file accepts the entry");
        assert!(fs::read_to_string(&file)
            .expect("read back")
            .contains("\"digup\""));
    }

    /// The Copy button's text is what the file writers write: one fact, so a client that reads the
    /// clipboard and a client that reads the file get the same command and the same folders.
    #[test]
    fn the_copied_text_is_the_entry_the_writers_write() {
        let text = config_text(Path::new("/helper/digup"), &daemon());
        let doc: Value = serde_json::from_str(&text).expect("the clipboard text is JSON");
        let servers = doc["mcpServers"].as_object().expect("servers");
        assert_eq!(servers.len(), 1, "the copy names one server: ours");
        assert_eq!(
            servers["digup"],
            entry(Path::new("/helper/digup"), &daemon())
        );
        let args = servers["digup"]["args"].as_array().expect("args");
        assert_eq!(args[0], "mcp");
        assert_eq!(servers["digup"]["command"], "/helper/digup");
        // It is the same bytes `enable` puts in the file, under the same key.
        let work = tempfile::tempdir().expect("a work folder");
        let file = work.path().join("claude_desktop_config.json");
        enable(&file, Path::new("/helper/digup"), &daemon()).expect("enable");
        let written: Value =
            serde_json::from_str(&fs::read_to_string(&file).expect("read back")).expect("json");
        assert_eq!(written["mcpServers"]["digup"], servers["digup"]);
    }

    /// A project's `.mcp.json`: the same entry, merged. The folder's own servers and keys survive,
    /// the first write backs up, and a file that is not JSON is refused untouched — the Claude
    /// writer's laws, under the project file's own name.
    #[test]
    fn a_projects_mcp_json_merges_and_keeps_what_the_folder_already_had() {
        let work = tempfile::tempdir().expect("a work folder");
        fs::write(
            work.path().join(".mcp.json"),
            r#"{"mcpServers":{"theirs":{"command":"y"}},"source":"theirs"}"#,
        )
        .expect("an existing project file");
        write_project_config(work.path(), Path::new("/helper/digup"), &daemon()).expect("writes");
        let doc: Value =
            serde_json::from_str(&fs::read_to_string(work.path().join(".mcp.json")).expect("read"))
                .expect("json");
        let servers = doc["mcpServers"].as_object().expect("servers");
        assert_eq!(servers.len(), 2, "the folder's server and ours");
        assert!(servers.contains_key("theirs"));
        assert_eq!(doc["source"], "theirs", "a key outside mcpServers");
        assert_eq!(servers["digup"]["args"].as_array().expect("args")[0], "mcp");
        assert!(
            work.path().join(".mcp.json.digupbak").exists(),
            "the first write backs up"
        );

        clear_project_config(work.path()).expect("clears");
        let after: Value =
            serde_json::from_str(&fs::read_to_string(work.path().join(".mcp.json")).expect("read"))
                .expect("json");
        let servers = after["mcpServers"].as_object().expect("servers");
        assert!(!servers.contains_key("digup"), "our entry is gone");
        assert!(servers.contains_key("theirs"), "the folder's entry stays");
    }

    #[test]
    fn a_broken_project_file_is_refused_under_its_own_name() {
        let work = tempfile::tempdir().expect("a work folder");
        fs::write(work.path().join(".mcp.json"), "{ not json").expect("a broken file");
        let before = fs::read_to_string(work.path().join(".mcp.json")).expect("read");
        let error = write_project_config(work.path(), Path::new("/helper/digup"), &daemon())
            .expect_err("refused");
        assert!(
            error.contains(".mcp.json settings do not read as JSON"),
            "the refusal names the project file: {error}"
        );
        assert_eq!(
            fs::read_to_string(work.path().join(".mcp.json")).expect("read back"),
            before,
            "the folder's bytes are untouched"
        );
        // A folder that is not there is named, and no file appears anywhere.
        let missing = work.path().join("nope");
        assert_eq!(
            write_project_config(&missing, Path::new("/helper/digup"), &daemon()).unwrap_err(),
            "that folder is not on this computer"
        );
        clear_project_config(&missing).expect("nothing to remove is a clean answer");
        assert!(!missing.exists());
    }

    /// The panel's state line reads the file's one key: added reads true, a file without our entry
    /// reads false, a broken file reads false, and no file is not an error.
    #[test]
    fn the_state_line_reads_only_our_own_key() {
        let work = tempfile::tempdir().expect("a work folder");
        let file = work.path().join("claude_desktop_config.json");
        assert!(!entry_is_present(&file), "no file: no entry");
        fs::write(&file, r#"{"mcpServers":{"other":{"command":"x"}}}"#).expect("a file");
        assert!(!entry_is_present(&file), "their entry is not ours");
        enable(&file, Path::new("/helper/digup"), &daemon()).expect("enable");
        assert!(entry_is_present(&file), "added");
        fs::write(&file, "{ not json").expect("a broken file");
        assert!(
            !entry_is_present(&file),
            "unreadable reads no entry, it is not an error"
        );
    }
}
