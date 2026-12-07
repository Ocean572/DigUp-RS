//! `DocExtractor` (Extractors.swift:159) + `readText`/`richText`/`Zip`/`asHTML`
//! (Platform/Portable/Docs+Portable.swift): plain text from txt/md directly, HTML by stripping
//! tags, rtf/docx/odt through the file's own XML, spreadsheets and presentations from their XML
//! (`OfficeText`), and Apple Mail's `.emlx` through `MailMessage`.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use regex::Regex;

use crate::extract::ExtractError;
use crate::{mail, office, rtf, word, zipfile};

/// Plain text from one file, as the indexer reads it.
pub fn text_of(path: &std::path::Path) -> Result<String, ExtractError> {
    let ext = crate::code::extension_of(&path.to_string_lossy()).to_lowercase();
    match ext.as_str() {
        "docx" | "doc" | "odt" | "rtf" => rich_text(path, &ext),
        "xlsx" | "pptx" | "ods" | "odp" => office::text(path, &ext),
        "html" | "htm" => Ok(plain_text_from_html(&read_text(path)?)),
        "emlx" => {
            // Apple Mail's message files: header lines + text bodies (issue #146); nil = the raw text.
            let mail_text = read_text(path)?;
            Ok(mail::text(mail_text.as_bytes()).unwrap_or(mail_text))
        }
        _ => read_text(path),
    }
}

/// `DocExtractor.readText`: Foundation's encoding guess, measured on this box (Swift 6.4 /
/// swift-corelibs): a BOM picks UTF-8 / UTF-16 / UTF-32 (UTF-32 BOMs first, so "FF FE 00 00" is
/// UTF-32LE and not UTF-16LE with a tail); without a BOM the bytes must be strict UTF-8 — NULs
/// and U+FFFE included, which a strict UTF-8 reader keeps as the characters they are — and
/// anything that fails to decode reads as ISO-Latin-1 (every byte a character).
pub fn read_text(path: &std::path::Path) -> Result<String, ExtractError> {
    let bytes = std::fs::read(path).map_err(|error| ExtractError::Unreadable {
        why: error.to_string(),
    })?;
    let head = &bytes[..bytes.len().min(4)];
    let decoded = if head.starts_with(&[0x00, 0x00, 0xFE, 0xFF]) {
        decode_utf32(&bytes[4..], true)
    } else if head.starts_with(&[0xFF, 0xFE, 0x00, 0x00]) {
        decode_utf32(&bytes[4..], false)
    } else if head.starts_with(&[0xFE, 0xFF]) {
        decode_utf16(&bytes[2..], true)
    } else if head.starts_with(&[0xFF, 0xFE]) {
        decode_utf16(&bytes[2..], false)
    } else if head.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Ok(String::from_utf8_lossy(&bytes[3..]).into_owned());
    } else {
        // #169: strict UTF-8 wins; a legacy family the bytes decode CLEANLY in wins next;
        // the pinned Latin-1 stays the answer when the sniff declines (Foundation parity,
        // `tests/doc.rs` pins every row of it). The consume form (PA-03): the old
        // `bytes.clone()` paid a whole-file copy per text read just to keep the bytes for the
        // error path — `from_utf8` hands them back on failure, so nothing is copied and the
        // decode order is untouched.
        return Ok(match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => {
                let bytes = error.into_bytes();
                match crate::charset::sniff(&bytes) {
                    Some(sniffed) => sniffed.text,
                    None => crate::charset::latin1(&bytes),
                }
            }
        });
    };
    // A BOM whose body does not decode falls back the way `readText` does: Latin-1 over the
    // whole file, BOM included.
    Ok(decoded.unwrap_or_else(|| fallback_latin1(&bytes)))
}

fn fallback_latin1(bytes: &[u8]) -> String {
    crate::charset::latin1(bytes)
}

fn decode_utf16(bytes: &[u8], big_endian: bool) -> Option<String> {
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    // Built straight from the byte pairs (PA-19): the old shape staged every unit in a
    // whole-file `Vec<u16>` (2 bytes per unit, ~1.5x the file on top of the output) before
    // `String::from_utf16` validated it. The walk below applies the SAME validity rules —
    // a high surrogate needs its low partner, anything else must be a scalar — so the
    // answers are identical, minus the array.
    let mut out = String::with_capacity(bytes.len());
    let mut units = bytes.chunks(2).map(|pair| {
        if big_endian {
            u16::from_be_bytes([pair[0], pair[1]])
        } else {
            u16::from_le_bytes([pair[0], pair[1]])
        }
    });
    while let Some(unit) = units.next() {
        if (0xD800..=0xDBFF).contains(&unit) {
            let Some(low) = units.next() else {
                return None; // a high surrogate with no partner: from_utf16 refuses too
            };
            if !(0xDC00..=0xDFFF).contains(&low) {
                return None;
            }
            let value = 0x1_0000 + ((u32::from(unit) - 0xD800) << 10) + (u32::from(low) - 0xDC00);
            // The pair's range is exactly the supplementary planes: always a scalar.
            out.push(char::from_u32(value)?);
        } else {
            // `from_u32` refuses the surrogate range, so a lone low surrogate (or any
            // invalid scalar) fails the way `from_utf16` fails it.
            out.push(char::from_u32(u32::from(unit))?);
        }
    }
    Some(out)
}

fn decode_utf32(bytes: &[u8], big_endian: bool) -> Option<String> {
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = String::new();
    for group in bytes.chunks(4) {
        let value = if big_endian {
            u32::from_be_bytes([group[0], group[1], group[2], group[3]])
        } else {
            u32::from_le_bytes([group[0], group[1], group[2], group[3]])
        };
        out.push(char::from_u32(value)?);
    }
    Some(out)
}

/// The `<tag … />` strip patterns, compiled ONCE per tag for the process: `as_html` runs the
/// same handful of tags on every docx/odt it reads, and building them per call is per-file work
/// on the indexer's hot path. The pattern bytes are the site's own `format!`, unchanged.
static TAG_PATTERNS: LazyLock<Mutex<HashMap<String, Regex>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// The compiled pattern for one tag (the same `<{tag}\\b[^>]*/?>` the site built inline), taken
/// from the cache; a tag seen for the first time compiles once and is inserted.
fn tag_pattern(tag: &str) -> Regex {
    let mut cache = TAG_PATTERNS.lock().expect("tag pattern cache");
    if let Some(pattern) = cache.get(tag) {
        return pattern.clone();
    }
    let pattern = Regex::new(&format!("<{tag}\\b[^>]*/?>")).expect("tag pattern");
    cache.insert(tag.to_string(), pattern.clone());
    pattern
}

/// Word-processing XML as the little HTML `plain_text_from_html` reads: paragraph ends become
/// `</p>`, breaks `<br>`, tabs and spaces a space; every other tag is stripped there.
///
/// The first pass works on the borrowed XML (PA-05): the old shape copied the whole part
/// (`xml.to_string()`) before the first replacement could reuse it — a 64 MiB document.xml
/// paid one full copy up front. A pass whose pattern matches nothing takes NO copy:
/// `replace_all` answers `Borrowed` for a no-match, and the old shape's `into_owned()` on
/// it was a pure copy — the string is unchanged either way, so the output is the same
/// bytes, and taking the `Cow::Owned` arm answers in ONE scan (no `is_match` pre-pass).
fn as_html(xml: &str, paragraphs: &[&str], breaks: &[&str], spaces: &[&str]) -> String {
    let mut text: Option<String> = None;
    for tag in paragraphs {
        let from = format!("</{tag}>");
        text = Some(match text {
            Some(text) => text.replace(&from, "</p>"),
            None => xml.replace(&from, "</p>"),
        });
    }
    let mut text = text.unwrap_or_else(|| xml.to_string());
    for &tag in breaks {
        let pattern = tag_pattern(tag);
        if let std::borrow::Cow::Owned(replaced) = pattern.replace_all(&text, "<br>") {
            text = replaced;
        }
    }
    for &tag in spaces {
        let pattern = tag_pattern(tag);
        if let std::borrow::Cow::Owned(replaced) = pattern.replace_all(&text, " ") {
            text = replaced;
        }
    }
    text
}

fn rich_text(path: &std::path::Path, ext: &str) -> Result<String, ExtractError> {
    // `richText` answers the text file's own words BEFORE it opens a zip: an RTF is not a zip,
    // and a legacy .doc is an OLE compound file — the `word` reader (F-D) opens it, pure Rust.
    if ext == "rtf" {
        return Ok(rtf::text(&read_text(path)?));
    }
    if ext == "doc" {
        return word::text(path);
    }
    let zip = zipfile::ZipArchive::open(path)?;
    match ext {
        "docx" => Ok(plain_text_from_html(&as_html(
            &zip.entry("word/document.xml")?,
            &["w:p"],
            &["w:br", "w:cr"],
            &["w:tab"],
        ))),
        "odt" => Ok(plain_text_from_html(&as_html(
            &zip.entry("content.xml")?,
            &["text:p", "text:h"],
            &["text:line-break"],
            &["text:tab", "text:s"],
        ))),
        _ => unreachable!("richText is asked only for docx, doc, odt and rtf"),
    }
}

static SCRIPT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<script\b.*?</script\s*>").unwrap());
static STYLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<style\b.*?</style\s*>").unwrap());
static COMMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->").unwrap());
static HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<head\b.*?</head\s*>").unwrap());
static BLOCK_END: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)<(br|/p|/div|/li|/h[1-6]|/tr|/section|/article)\b[^>]*>").unwrap()
});
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
static NUMERIC_ENTITY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"&#(x[0-9a-fA-F]+|[0-9]+);").unwrap());
static RUNS_OF_SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t]+").unwrap());
static AROUND_NEWLINES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\n\s*").unwrap());

/// Good enough for search: drops scripts, styles and comments, turns block ends into line
/// breaks, strips the remaining tags, and decodes common entities.
///
/// Every replacing pass skips the copy that would change nothing (PA-05): the old shape ran
/// ~15 full-copy passes end-to-end per docx/odt/html — a regex pass that matched nothing
/// still paid its `into_owned` copy (a no-match `replace_all` answers `Borrowed`; `into_owned`
/// on it is a pure copy), and each of the ten entity passes copied the text even when the
/// entity was absent (`str::replace` on an absent pattern is the identity). The regex passes
/// take `replace_all`'s `Cow::Owned` arm — a no-match is dropped (no copy) and a match costs
/// ONE scan (no `is_match` pre-pass); the entity passes keep a `contains` guard (`str::replace`
/// has no borrowed arm). The output is the same bytes with less traffic; the pass ORDER is
/// untouched — it is the engine's, and one entity's replacement can create text the next
/// entity matches ("&amp;lt;").
pub fn plain_text_from_html(html: &str) -> String {
    // The first passes work on the borrowed input (PA-05 follow-up): a document without a
    // script/style/comment/head pays ZERO copies until the first matching pass — the old
    // shape copied the whole text up front (`html.to_string()`) before the first replace
    // could reuse it. `as_html` keeps the same shape for the same reason. Every regex pass
    // takes `replace_all`'s `Cow::Owned` arm: a no-match answers `Borrowed` and is dropped
    // (the old shape's `into_owned()` on it was a pure copy), and a match costs ONE scan —
    // no `is_match` pre-pass.
    let mut text: Option<String> = None;
    for (pattern, replacement) in [
        (&*SCRIPT, " ".to_string()),
        (&*STYLE, " ".to_string()),
        (&*COMMENT, " ".to_string()),
        (&*HEAD, " ".to_string()),
    ] {
        let source = text.as_deref().unwrap_or(html);
        if let std::borrow::Cow::Owned(replaced) = pattern.replace_all(source, replacement) {
            text = Some(replaced);
        }
    }
    let mut text = text.unwrap_or_else(|| html.to_string());
    if let std::borrow::Cow::Owned(replaced) = BLOCK_END.replace_all(&text, "\n") {
        text = replaced;
    }
    if let std::borrow::Cow::Owned(replaced) = TAG.replace_all(&text, " ") {
        text = replaced;
    }
    // The engine loops these over a Swift Dictionary, whose iteration order is randomized per
    // process; the port runs them in the engine's written order. Inputs where one entity's
    // replacement creates text that matches the next entity ("&amp;lt;") answer in the engine in
    // that run's order — no other process can reproduce it, so the port is deterministic here.
    // The `contains` guard skips the pass's copy when the entity is absent (`str::replace` on
    // an absent pattern is the identity — the old shape paid the copy anyway).
    for (entity, character) in [
        ("&nbsp;", " "),
        ("&amp;", "&"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&apos;", "'"),
        ("&mdash;", "—"),
        ("&ndash;", "–"),
        ("&hellip;", "…"),
    ] {
        if text.contains(entity) {
            text = text.replace(entity, character);
        }
    }
    if let std::borrow::Cow::Owned(replaced) =
        NUMERIC_ENTITY.replace_all(&text, |caps: &regex::Captures| {
            let code = &caps[1];
            let value = match code.strip_prefix('x') {
                Some(hex) => crate::xmlscan::parse_radix(hex, 16),
                None => crate::xmlscan::parse_radix(code, 10),
            };
            value
                .and_then(char::from_u32)
                .map(|ch| ch.to_string())
                .unwrap_or_else(|| " ".to_string())
        })
    {
        text = replaced;
    }
    if let std::borrow::Cow::Owned(replaced) = RUNS_OF_SPACES.replace_all(&text, " ") {
        text = replaced;
    }
    if let std::borrow::Cow::Owned(replaced) = AROUND_NEWLINES.replace_all(&text, "\n") {
        text = replaced;
    }
    office::trim_ws(&text)
}

static CHUNK_SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t\u{00A0}]+").unwrap());
static THREE_NEWLINES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n\s*\n\s*\n+").unwrap());
static ANY_SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

/// Splits text into ~`size`-character pieces (~450 tokens) that overlap a little, breaking at
/// whitespace. Swift counts CHARACTERS, so the port walks grapheme clusters.
///
/// The walk only ever looks at the current `size`-grapheme window, so no whole-text grapheme
/// array is built (issue #29): that array alone is 16 bytes per grapheme of the WHOLE document —
/// ~262 MiB for a 16 MiB file — allocated before the output cap applies. The window moves forward
/// only; the consumed front is dropped with `drain` (the audio-windows precedent — a head index
/// would be the memory bug, not the fix). A one-grapheme lookahead past the window tells the last
/// chunk from an interior one, so `end >= len` (the original's stop) becomes "the window is not
/// interior". The full character count stays the caller's separate `grapheme_len` pass over the
/// RAW text — it is NOT fused here, where the cleaned text would undercount.
pub fn chunks(text: &str, size: i64, overlap: i64, limit: i64) -> Vec<String> {
    // A plain string, so Swift puts the real tab and no-break space in the class; the regex
    // crate spells them the same.
    let clean = CHUNK_SPACES.replace_all(text, " ");
    let clean = THREE_NEWLINES.replace_all(&clean, "\n\n");
    let clean = office::trim_ws(&clean);
    let is_ws = |cluster: &str| cluster.chars().all(char::is_whitespace);
    let mut graphemes =
        unicode_segmentation::UnicodeSegmentation::graphemes(clean.as_str(), true).peekable();

    let mut out: Vec<String> = Vec::new();
    let size = size as usize;
    let overlap = overlap as usize;
    // `window` holds the graphemes of the current window; `window[0]` sits at absolute grapheme
    // index `start`. `graphemes` is positioned just past `window`'s last grapheme, so the
    // invariant is `window == clean's graphemes at [start, start + window.len())`.
    let mut window: Vec<&str> = Vec::new();
    let mut start = 0usize;
    while (out.len() as i64) < limit {
        // Fill the window up to `size` graphemes, or until the text runs out.
        while window.len() < size {
            match graphemes.next() {
                Some(grapheme) => window.push(grapheme),
                None => break,
            }
        }
        // Interior (more text follows) exactly when the window is full AND a grapheme remains
        // past it — the one-grapheme EOF lookahead. `window.len()` is then min(size, len - start),
        // so `end = start + window.len()` is the window's absolute end and the buffer stays
        // bounded at `size` graphemes.
        let interior = window.len() == size && graphemes.peek().is_some();
        let mut end = window.len();
        if interior {
            // Break at the last whitespace, when that keeps more than half the window.
            if let Some(space) = (0..end).rev().find(|at| is_ws(window[*at])) {
                if space > size / 2 {
                    end = space;
                }
            }
        }
        let chunk = office::trim_ws(&window[..end].concat());
        if !chunk.is_empty() {
            out.push(chunk);
        }
        if !interior {
            // The window reached the end of the text: this was the last chunk.
            break;
        }
        let end_abs = start + end;
        let mut next = if end_abs >= overlap + start {
            end_abs - overlap
        } else {
            end_abs
        };
        if next <= start {
            next = end_abs;
        }
        // Start the next chunk on a word boundary.
        while next < end_abs && !is_ws(window[next - start]) {
            next += 1;
        }
        let next_start = if next < end_abs { next } else { end_abs };
        // Drop the consumed front; the carry stays and the refill above extends it.
        window.drain(..(next_start - start)).for_each(drop);
        start = next_start;
    }
    out
}

/// One line, at most `limit` characters: for result lists.
pub fn excerpt(text: &str, limit: usize) -> String {
    // Only the start is shown, so only the start is cleaned up (a page or a chunk can be
    // thousands of characters) — and only the start is WALKED (PA-13): the old shape collected
    // every grapheme of the text to use the first `limit*8`, one full 16-byte-per-cluster array
    // per page/chunk. A peekable iterator takes the prefix and peeks once past it: the
    // "was anything left" answer the old `prefix_len < clusters.len()` gave is the peek.
    let mut graphemes = unicode_segmentation::UnicodeSegmentation::graphemes(text, true).peekable();
    let mut prefix = String::new();
    let mut prefix_len = 0usize;
    while prefix_len < limit * 8 {
        match graphemes.next() {
            Some(cluster) => {
                prefix.push_str(cluster);
                prefix_len += 1;
            }
            None => break,
        }
    }
    let truncated = graphemes.peek().is_some();
    let line = office::trim_ws_in(
        &ANY_SPACES.replace_all(&prefix, " "),
        crate::search_text::is_whitespace_set,
    );
    let line_clusters: Vec<&str> =
        unicode_segmentation::UnicodeSegmentation::graphemes(line.as_str(), true).collect();
    if line_clusters.len() > limit || truncated {
        return format!(
            "{}…",
            line_clusters[..limit.min(line_clusters.len())].concat()
        );
    }
    line
}
