//! The video's own HTTP server — loopback only.
//!
//! Measured 2026-12-12: WebKitGTK's MEDIA pipeline cannot see a custom-scheme
//! handler. `<img src="asset://...">` paints (the image loader consults the
//! registered scheme handler), but `<video src="asset://...">` stalls at
//! networkState 2 forever — the media loader only speaks file/http(s), and the
//! scheme handler lives in the UI process where the media loader never looks
//! (reproduced standalone: file:// from a file:// origin plays to readyState 4;
//! asset:// never leaves networkState 2; file:// from a tauri:// origin is
//! refused — cross-origin file access). The panel's `<video>` therefore rides a
//! tiny loopback HTTP server: WebKit's media loads http natively, byte ranges
//! (seeking to the matched moment) included.
//!
//! Gates, in order: the random token in the path (a stray local probe finds no
//! endpoint), the scope roots (only the folders the app already shows — the
//! same grant the asset protocol carries), regular files only. The server binds
//! 127.0.0.1 on an ephemeral port; nothing external can reach it.

use std::io::{Read, Seek, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// The installed server, once; the `media_src` command reads it.
static MEDIA: Mutex<Option<MediaServer>> = Mutex::new(None);

pub struct MediaServer {
    port: u16,
    token: String,
    roots: Vec<PathBuf>,
}

impl MediaServer {
    /// Bind the loopback listener and start accepting. The roots are the scope:
    /// every served path must resolve under one of them (canonicalized).
    pub fn start(roots: Vec<PathBuf>) -> std::io::Result<MediaServer> {
        let token = token();
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let server = MediaServer {
            port,
            token: token.clone(),
            roots,
        };
        let accepted_roots = server.roots.clone();
        std::thread::Builder::new()
            .name("digup-media".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    match stream {
                        Ok(stream) => {
                            let roots = accepted_roots.clone();
                            let token = token.clone();
                            std::thread::spawn(move || serve(stream, &token, &roots));
                        }
                        Err(_) => break,
                    }
                }
            })?;
        Ok(server)
    }

    pub fn install(roots: Vec<PathBuf>) -> std::io::Result<()> {
        let server = MediaServer::start(roots)?;
        *MEDIA.lock().expect("media lock") = Some(server);
        Ok(())
    }

    /// The installed server's URL for a path (the `media_src` command's entry).
    pub fn installed_url_for(path: &Path) -> Result<String, String> {
        let guard = MEDIA.lock().expect("media lock");
        guard
            .as_ref()
            .ok_or_else(|| "the media server is not running".to_string())?
            .url_for(path)
    }

    /// The URL for a path: scope-checked, percent-encoded, token in the path.
    pub fn url_for(&self, path: &Path) -> Result<String, String> {
        if !self.in_scope(path) {
            return Err(format!("{path:?} is outside the folders DigUp shows"));
        }
        let encoded = percent_encode(path.to_string_lossy().as_bytes());
        let encoded = encoded.trim_start_matches('/');
        Ok(format!(
            "http://127.0.0.1:{}/{}/{}",
            self.port, self.token, encoded
        ))
    }

    fn in_scope(&self, path: &Path) -> bool {
        let Ok(canonical) = path.canonicalize() else {
            return false;
        };
        self.roots.iter().any(|root| {
            root.canonicalize()
                .map(|root| canonical.starts_with(root))
                .unwrap_or(false)
        })
    }
}

/// A short random token: nanoseconds ^ pid ^ a counter, hex. Not a secret key —
/// the scope check is the gate; the token only keeps stray local probes off the
/// endpoint (they would find no path shape to guess). Cross-platform, no deps.
fn token() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mixed = (nanos as u64)
        ^ ((std::process::id() as u64) << 32)
        ^ ((COUNTER.fetch_add(1, Ordering::Relaxed) as u64) << 16);
    format!("{mixed:016x}")
}

fn serve(mut stream: TcpStream, token: &str, roots: &[PathBuf]) {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(10)));
    let mut head = [0u8; 16384];
    let mut filled = 0;
    // Read until the header terminator (or the cap — a request that never ends gets no service).
    let end = loop {
        if filled == head.len() {
            break None;
        }
        match stream.read(&mut head[filled..]) {
            Ok(0) => break None,
            Ok(n) => {
                filled += n;
                if let Some(pos) = find(&head[..filled], b"\r\n\r\n") {
                    break Some(pos + 4);
                }
            }
            Err(_) => break None,
        }
    };
    let Some(end) = end else { return };
    let request = String::from_utf8_lossy(&head[..end]);
    let mut lines = request.lines();
    let Some(line) = lines.next() else { return };
    let mut parts = line.split(' ');
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let range = lines.find_map(|l| {
        let (name, value) = l.split_once(':')?;
        if name.eq_ignore_ascii_case("range") {
            Some(value.trim().to_string())
        } else {
            None
        }
    });

    if method != "GET" && method != "HEAD" {
        return respond(
            &mut stream,
            "405 Method Not Allowed",
            "text/plain",
            &[],
            None,
            false,
        );
    }
    // The path is /<token>/<encoded file path>; the token must be the first segment.
    let mut segments = target.trim_start_matches('/').splitn(2, '/');
    let (Some(tok), Some(rest)) = (segments.next(), segments.next()) else {
        return respond(&mut stream, "404 Not Found", "text/plain", &[], None, false);
    };
    if tok != token {
        return respond(&mut stream, "404 Not Found", "text/plain", &[], None, false);
    }
    let decoded = percent_decode(rest);
    // unix: the URL's path was trimmed of its leading slash at encode time
    // (`url_for`), so the request's put it back. Windows: the encoded path is
    // already absolute ("C:/Users/…"), and a prepended slash would make it
    // "/C:/Users/…" — a path the system cannot resolve, so every GET would
    // 404 (measured on the Windows leg: the whole file-serving suite). Only a
    // path that is not absolute rides the unix shape.
    let mut path = PathBuf::from(&decoded);
    if !path.is_absolute() {
        path = PathBuf::from(format!("/{decoded}"));
    }
    let canonical = match path.canonicalize() {
        Ok(c) => c,
        Err(_) => return respond(&mut stream, "404 Not Found", "text/plain", &[], None, false),
    };
    let in_scope = roots.iter().any(|root| {
        root.canonicalize()
            .map(|root| canonical.starts_with(root))
            .unwrap_or(false)
    });
    if !in_scope {
        return respond(&mut stream, "403 Forbidden", "text/plain", &[], None, false);
    }
    let Ok(meta) = std::fs::metadata(&canonical) else {
        return respond(&mut stream, "404 Not Found", "text/plain", &[], None, false);
    };
    if !meta.is_file() {
        return respond(&mut stream, "403 Forbidden", "text/plain", &[], None, false);
    }
    let total = meta.len();
    // The byte range, if asked: "bytes=a-b", "bytes=a-", "bytes=-n". A suffix range
    // resolves against the total before the comparison (a u64::MAX start never passes it).
    let (start, length) = match range.as_deref().and_then(parse_range) {
        Some(RangeSpec::Suffix(n)) if n > 0 => {
            let start = total.saturating_sub(n.min(total));
            (start, total - start)
        }
        Some(RangeSpec::From(start, end)) if start < total => {
            let end = end.unwrap_or(total - 1).min(total - 1);
            (start, end - start + 1)
        }
        _ => (0, total),
    };
    let mut file = match std::fs::File::open(&canonical) {
        Ok(f) => f,
        Err(_) => return respond(&mut stream, "404 Not Found", "text/plain", &[], None, false),
    };
    if file.seek(std::io::SeekFrom::Start(start)).is_err() {
        return respond(&mut stream, "404 Not Found", "text/plain", &[], None, false);
    }
    let mut body = vec![0u8; length as usize];
    if file.read_exact(&mut body).is_err() {
        body.clear();
    }
    let content_type = content_type(&canonical);
    let content_range = if start == 0 && length == total {
        None
    } else {
        let last = start + length.saturating_sub(1);
        Some(format!("bytes {start}-{last}/{}", total.saturating_sub(1)))
    };
    let status = if content_range.is_some() {
        "206 Partial Content"
    } else {
        "200 OK"
    };
    respond(
        &mut stream,
        status,
        content_type,
        &body,
        content_range.as_deref(),
        method == "HEAD",
    );
}

fn respond(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    content_range: Option<&str>,
    head_only: bool,
) {
    let mut out = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nCache-Control: private, no-store\r\nConnection: close\r\n",
        body.len()
    );
    if let Some(range) = content_range {
        out.push_str(&format!("Content-Range: {range}\r\n"));
    }
    out.push_str("\r\n");
    let _ = stream.write_all(out.as_bytes());
    if !head_only {
        let _ = stream.write_all(body);
    }
    let _ = stream.flush();
}

fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .as_deref()
    {
        Some("mp4") | Some("m4v") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("avi") => "video/x-msvideo",
        Some("ts") | Some("m2ts") => "video/mp2t",
        Some("mpg") | Some("mpeg") => "video/mpeg",
        Some("ogv") => "video/ogg",
        Some("3gp") => "video/3gpp",
        _ => "application/octet-stream",
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// A parsed `Range: bytes=...` spec. The suffix form resolves against the file's
/// total in `serve` — a u64::MAX start would never pass the `start < total` gate.
enum RangeSpec {
    From(u64, Option<u64>),
    Suffix(u64),
}

fn parse_range(value: &str) -> Option<RangeSpec> {
    let spec = value.strip_prefix("bytes=")?;
    let (start, end) = spec.split_once('-')?;
    if start.is_empty() {
        Some(RangeSpec::Suffix(end.parse().ok()?))
    } else {
        Some(RangeSpec::From(
            start.parse().ok()?,
            if end.is_empty() {
                None
            } else {
                Some(end.parse().ok()?)
            },
        ))
    }
}

const UNRESERVED: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_.~/";

fn percent_encode(bytes: &[u8]) -> String {
    let mut out = String::new();
    for &b in bytes {
        if UNRESERVED.contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(&text[i + 1..i + 3], 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A root with one file and a server on an ephemeral port — the tests live in
    /// this module, so the private port/token fields are theirs to read.
    fn fixture() -> (PathBuf, MediaServer) {
        let dir =
            std::env::temp_dir().join(format!("digup-media-test-{}-{}", std::process::id(), {
                use std::sync::atomic::{AtomicU32, Ordering};
                static N: AtomicU32 = AtomicU32::new(0);
                N.fetch_add(1, Ordering::Relaxed)
            }));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("clip.mp4"), b"0123456789abcdef").unwrap();
        let server = MediaServer::start(vec![dir.clone()]).unwrap();
        (dir, server)
    }

    fn get(port: u16, target: &str, range: Option<&str>) -> (String, Vec<u8>) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let mut request = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n");
        if let Some(range) = range {
            request.push_str(&format!("Range: {range}\r\n"));
        }
        request.push_str("\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        let split = find(&raw, b"\r\n\r\n").unwrap();
        (
            String::from_utf8_lossy(&raw[..split]).into_owned(),
            raw[split + 4..].to_vec(),
        )
    }

    /// The path portion of a served file's URL (the server resolves absolute
    /// paths against its roots — a bare filename would canonicalize to /).
    fn target(server: &MediaServer, file: &Path) -> String {
        let url = server.url_for(file).unwrap();
        url.trim_start_matches(&format!("http://127.0.0.1:{}/", server.port))
            .to_string()
    }

    #[test]
    fn a_full_get_serves_the_whole_file() {
        let (dir, server) = fixture();
        let (head, body) = get(server.port, &target(&server, &dir.join("clip.mp4")), None);
        assert!(head.contains("200 OK"), "{head}");
        assert!(head.contains("Content-Type: video/mp4"), "{head}");
        assert_eq!(body, b"0123456789abcdef");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_range_get_serves_the_slice() {
        let (dir, server) = fixture();
        let (head, body) = get(
            server.port,
            &target(&server, &dir.join("clip.mp4")),
            Some("bytes=2-5"),
        );
        assert!(head.contains("206 Partial Content"), "{head}");
        assert!(head.contains("Content-Range: bytes 2-5/15"), "{head}");
        assert_eq!(body, b"2345");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_suffix_range_serves_the_tail() {
        let (dir, server) = fixture();
        let (head, body) = get(
            server.port,
            &target(&server, &dir.join("clip.mp4")),
            Some("bytes=-4"),
        );
        assert!(head.contains("206 Partial Content"), "{head}");
        assert!(head.contains("Content-Range: bytes 12-15/15"), "{head}");
        assert_eq!(body, b"cdef");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_path_outside_the_roots_is_refused() {
        let (dir, server) = fixture();
        // ".." walks out of the root to a real file: the scope gate, not the
        // lookup. The file the walk lands on is the platform's own (the root
        // is a temp folder, so the walk out of it reaches the system folder's
        // file — /etc/hosts on unix, NOT /etc/hostname: the latter is
        // Linux-only, and a missing target answers 404 where the gate's 403 is
        // the point (measured on macOS 26); on Windows "/.." resolves against
        // the current drive's root, so the walk lands on its hosts file).
        #[cfg(windows)]
        let escape = "/../Windows/System32/drivers/etc/hosts";
        #[cfg(not(windows))]
        let escape = "/../etc/hosts";
        let (head, _) = get(server.port, &format!("/{}{escape}", server.token), None);
        assert!(head.contains("403 Forbidden"), "{head}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_missing_file_is_a_404() {
        let (dir, server) = fixture();
        let (head, _) = get(server.port, &format!("/{}/gone.mp4", server.token), None);
        assert!(head.contains("404 Not Found"), "{head}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_wrong_token_finds_no_endpoint() {
        let (dir, server) = fixture();
        let (head, _) = get(server.port, "/deadbeefdeadbeef/clip.mp4", None);
        assert!(head.contains("404 Not Found"), "{head}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_non_get_is_refused() {
        let (dir, server) = fixture();
        let mut stream = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
        stream
            .write_all(
                format!(
                    "DELETE /{}/clip.mp4 HTTP/1.1\r\nHost: x\r\n\r\n",
                    server.token
                )
                .as_bytes(),
            )
            .unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        assert!(String::from_utf8_lossy(&raw).contains("405 Method Not Allowed"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn url_for_encodes_and_scopes() {
        let (dir, server) = fixture();
        let url = server.url_for(&dir.join("clip.mp4")).unwrap();
        assert!(
            url.starts_with(&format!(
                "http://127.0.0.1:{}/{}/",
                server.port, server.token
            )),
            "{url}"
        );
        // The URL resolves back to the file through the server.
        let target = url.trim_start_matches(&format!("http://127.0.0.1:{}/", server.port));
        let (head, body) = get(server.port, target, None);
        assert!(head.contains("200 OK"), "{head}");
        assert_eq!(body, b"0123456789abcdef");
        std::fs::remove_dir_all(&dir).ok();
    }
}
