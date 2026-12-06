//! Rich Text Format, read for its words (Platform/Portable/Docs+Portable.swift:114): control
//! words dropped (paragraphs and lines kept as line breaks), escapes decoded, destination groups
//! (fonts, colors, styles, info, pictures) skipped. Enough for search.

/// The engine walks Unicode SCALARS (`rtf.unicodeScalars`), which in Rust is plain `char`.
/// The `\'hh` window: Swift's `UInt8(two chars, radix: 16)` over exactly the
/// TWO characters the reader slices (`chars[(i + 1)...(i + 2)]`). Measured
/// exhaustively on swift-corelibs 6.4 (2026-11-15): a Swift oracle over all
/// 1,089 windows of the window alphabet (hex, space, '+', '-', '_', tab, NBSP,
/// 'x', 'z', quote, 'g' - `f7all.swift`) against `u8::from_str_radix`
/// (`f7all.rs`): 1,088 of 1,089 windows agree - signs ("+4"->4, "+41"->65),
/// spaces (" 4"), underscores ("4_", "_4", "1_", "+_"), '-', quote, NBSP, "0x"
/// all behave identically. The one divergence is spelled out: Swift accepts
/// "-0" (a negative zero fits UInt8) where from_str_radix refuses. A window
/// needs its two characters (Swift's `i + 2 < count` gate); the CALLER moves
/// the reader - two on success (Swift's `i += 3`), one on refusal (the window
/// stays literal text).
/// The two window characters parsed (the `hex_window` core, PA-21's str walk shares it).
fn hex_pair(a: char, b: char) -> Option<u8> {
    let hex: String = [a, b].iter().collect();
    u8::from_str_radix(&hex, 16)
        .ok()
        .or(if hex == "-0" { Some(0) } else { None })
}

/// The char at a byte offset that always lands on a char boundary (the walk advances by whole
/// chars, so this never panics on valid input).
fn char_at(rtf: &str, at: usize) -> char {
    rtf[at..].chars().next().expect("offset lands on a char")
}

/// The `\'hh` window from a byte offset (PA-21): the two chars at `at` plus the pinned
/// `i + 2 < count` tail — one more char past the window, the Swift gate `hex_window` keeps.
/// Returns the byte and the two window chars' byte length, so the caller moves the reader by
/// exactly the chars it consumed (the window chars are not necessarily ASCII).
fn hex_window_at(rtf: &str, at: usize) -> Option<(u8, usize)> {
    let mut it = rtf[at..].chars();
    let c1 = it.next()?;
    let c2 = it.next()?;
    if it.next().is_none() {
        return None; // the gate: a window needs its two characters AND the tail
    }
    let byte = hex_pair(c1, c2)?;
    Some((byte, c1.len_utf8() + c2.len_utf8()))
}

pub fn text(rtf: &str) -> String {
    // A byte-offset cursor walk (PA-21): the old shape staged the whole file as `Vec<char>`
    // (4 bytes per char) for an index-walked parse. The reader only ever needs the current
    // char, the two-char `\'hh` window, and forward scans for control words — all sliceable
    // from the `&str`, so nothing whole-file is allocated. The control flow below is the old
    // walk's, char for char; `tests` pin it against a staged copy of that walk.
    let mut out = String::new();
    let mut at = 0usize; // the byte offset of the current char
    let mut skip_depth = 0i32; // inside a skipped group: its nesting depth
    let mut unicode_skip: i64 = 1; // \ucN: characters after \uN to skip
    let mut pending_skip = 0i64;
    let is_letter = |c: char| c.is_ascii_alphabetic();
    let is_digit = |c: char| c.is_ascii_digit();
    while at < rtf.len() {
        let c = char_at(rtf, at);
        if skip_depth > 0 {
            if c == '{' {
                skip_depth += 1;
            } else if c == '}' {
                skip_depth -= 1;
            } else if c == '\\' {
                // The old pair of `i += 1`: the backslash moves, the escaped char follows.
                at += 1;
                if at >= rtf.len() {
                    break; // the old walk ran past the end and the loop stopped
                }
            }
            at += char_at(rtf, at).len_utf8();
            continue;
        }
        match c {
            '{' => {
                let mut j = at + 1;
                if j < rtf.len() && char_at(rtf, j) == '\\' {
                    j += 1;
                    if j < rtf.len() && char_at(rtf, j) == '*' {
                        // {\* …}: a destination readers may ignore
                        skip_depth = 1;
                        at = j + 1;
                        continue;
                    }
                    let mut word = String::new();
                    while j < rtf.len() && is_letter(char_at(rtf, j)) && word.chars().count() < 32 {
                        let ch = char_at(rtf, j);
                        word.push(ch);
                        j += ch.len_utf8();
                    }
                    if SKIPPED_GROUPS.contains(&word.as_str()) {
                        skip_depth = 1;
                        at = j;
                        continue;
                    }
                }
                at += 1;
            }
            '}' => at += 1,
            '\\' => {
                at += 1;
                if at >= rtf.len() {
                    break;
                }
                let next = char_at(rtf, at);
                if next == '\'' {
                    // \'hh: a byte in the document's code page (Windows-1252
                    // here), parsed by `hex_window_at`.
                    if let Some((byte, width)) = hex_window_at(rtf, at + 1) {
                        if pending_skip > 0 {
                            pending_skip -= 1;
                        } else {
                            out.push(windows1252(byte));
                        }
                        at += 1 + width; // the quote + the 2-char window
                        continue;
                    }
                    at += 1; // refused: the quote moves one, the window is text
                } else if is_letter(next) {
                    let mut word = String::new();
                    let mut number = String::new();
                    let mut j = at;
                    while j < rtf.len() && is_letter(char_at(rtf, j)) {
                        let ch = char_at(rtf, j);
                        word.push(ch);
                        j += ch.len_utf8();
                    }
                    if j < rtf.len() && char_at(rtf, j) == '-' {
                        number.push('-');
                        j += 1;
                    }
                    while j < rtf.len() && is_digit(char_at(rtf, j)) {
                        let ch = char_at(rtf, j);
                        number.push(ch);
                        j += ch.len_utf8();
                    }
                    if j < rtf.len() && char_at(rtf, j) == ' ' {
                        j += 1; // the space ending a control word is part of it
                    }
                    match word.as_str() {
                        "par" | "line" | "sect" | "page" | "row" => out.push('\n'),
                        "tab" | "cell" => out.push('\t'),
                        "emdash" => out.push('—'),
                        "endash" => out.push('–'),
                        "lquote" => out.push('‘'),
                        "rquote" => out.push('’'),
                        "ldblquote" => out.push('“'),
                        "rdblquote" => out.push('”'),
                        "bullet" => out.push('•'),
                        "uc" => unicode_skip = parse_int(&number).unwrap_or(1),
                        "u" => {
                            // \uN is a signed 16-bit value (negative ones wrap); anything past
                            // that is a broken file, not a trap.
                            if let Some(value) = parse_int(&number) {
                                if (-65536..65536).contains(&value) {
                                    let code = if value < 0 { value + 65536 } else { value };
                                    if let Some(scalar) = char::from_u32(code as u32) {
                                        out.push(scalar);
                                    }
                                }
                            }
                            pending_skip = unicode_skip;
                        }
                        _ => {}
                    }
                    at = j;
                } else {
                    match next {
                        '\\' | '{' | '}' => out.push(next),
                        '~' => out.push(' '),
                        '\n' | '\r' => out.push('\n'),
                        _ => {} // \-, \_, \:, \| and other symbols
                    }
                    at += next.len_utf8();
                }
            }
            '\r' | '\n' => at += 1,
            _ => {
                if pending_skip > 0 {
                    pending_skip -= 1;
                } else {
                    out.push(c);
                }
                at += c.len_utf8();
            }
        }
    }
    out
}

/// Swift's `Int(text)`: an optional `+`, underscores between digits, all decimal digits.
fn parse_int(text: &str) -> Option<i64> {
    let bytes: Vec<char> = text.chars().collect();
    if bytes.is_empty() {
        return None;
    }
    let signed = bytes[0] == '-';
    let mut index = if signed || bytes[0] == '+' { 1 } else { 0 };
    // Swift's Int accepts a leading '+', and underscores between digits.
    let mut value: i128 = 0;
    let mut digits = 0usize;
    let mut previous_underscore = true;
    while index < bytes.len() {
        let ch = bytes[index];
        if ch == '_' {
            if previous_underscore || index + 1 == bytes.len() {
                return None;
            }
            previous_underscore = true;
            index += 1;
            continue;
        }
        let digit = ch.to_digit(10)?;
        value = value * 10 + i128::from(digit);
        if value > i128::from(i64::MAX) + 1 {
            return None;
        }
        digits += 1;
        previous_underscore = false;
        index += 1;
    }
    if digits == 0 {
        return None;
    }
    if signed {
        i64::try_from(-value).ok()
    } else {
        i64::try_from(value).ok()
    }
}

const SKIPPED_GROUPS: [&str; 26] = [
    "fonttbl",
    "colortbl",
    "stylesheet",
    "info",
    "pict",
    "header",
    "footer",
    "headerl",
    "headerr",
    "footerl",
    "footerr",
    "listtable",
    "listoverridetable",
    "rsidtbl",
    "generator",
    "themedata",
    "colorschememapping",
    "datastore",
    "xmlnstbl",
    "latentstyles",
    "pgdsctbl",
    "filetbl",
    "revtbl",
    "mmathPr",
    "fldinst",
    "object",
];

/// Windows-1252's upper half; the rest is Latin-1 — Swift's `specials` DICTIONARY
/// (Docs+Portable.swift:203-209), reproduced key-for-key: 27 entries covering ONLY
/// the mapped bytes, and the answer for everything else is
/// `specials[byte] ?? UInt32(byte)` — the RAW byte — which for the six undefined
/// slots (0x81, 0x8D, 0x90, 0x9D) is not a Unicode scalar (the scalars 0x81, 0x8D,
/// 0x90, 0x9D do not exist) and `Unicode.Scalar(..) ?? " "` answers " ". The
/// audit-base packed the table into a 32-entry array spanning 0x80…0x9F and indexed
/// `byte - 0x80` for the WHOLE 0x80…0xFF half: bytes 0xA0…0xFF (ÿ, the bullet
/// pages, every accented letter a Windows document writes) PANIC the indexer
/// (index 127 of 32 — a .rtf with \'ff is a crash, and a crash in the index job is
/// the measured interruption path), and the four defined-as-raw slots 0x81/0x8D/
/// 0x90/0x9D answer the control byte where the engine answers " ".
fn windows1252(byte: u8) -> char {
    let special: [(u8, u32); 27] = [
        (0x80, 0x20AC),
        (0x82, 0x201A),
        (0x83, 0x0192),
        (0x84, 0x201E),
        (0x85, 0x2026),
        (0x86, 0x2020),
        (0x87, 0x2021),
        (0x88, 0x02C6),
        (0x89, 0x2030),
        (0x8A, 0x0160),
        (0x8B, 0x2039),
        (0x8C, 0x0152),
        (0x8E, 0x017D),
        (0x91, 0x2018),
        (0x92, 0x2019),
        (0x93, 0x201C),
        (0x94, 0x201D),
        (0x95, 0x2022),
        (0x96, 0x2013),
        (0x97, 0x2014),
        (0x98, 0x02DC),
        (0x99, 0x2122),
        (0x9A, 0x0161),
        (0x9B, 0x203A),
        (0x9C, 0x0153),
        (0x9E, 0x017E),
        (0x9F, 0x0178),
    ];
    match special.iter().find(|(key, _)| *key == byte) {
        Some((_, value)) => char::from_u32(*value).unwrap_or(' '),
        // `?? UInt32(byte)` — `Unicode.Scalar(raw)` exists for 0xA0…0xFF (Latin-1
        // verbatim) and is NIL for the four gaps (the scalars 0x81, 0x8D, 0x90, 0x9D
        // do not exist) -> Swift's `?? " "` answers " ". Rust's `from_u32` ACCEPTS
        // those, so the gap is spelled out:
        None => match byte {
            0x81 | 0x8D | 0x90 | 0x9D => ' ',
            _ => byte as char,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::text;

    /// The engine walks Unicode SCALARS (`rtf.unicodeScalars`), which in Rust is plain `char`.
    /// The `\'hh` window: Swift's `UInt8(two chars, radix: 16)` over exactly the
    /// TWO characters the reader slices (`chars[(i + 1)...(i + 2)]`). Measured
    /// exhaustively on swift-corelibs 6.4 (2026-11-15): a Swift oracle over all
    /// 1,089 windows of the window alphabet (hex, space, '+', '-', '_', tab, NBSP,
    /// 'x', 'z', quote, 'g' - `f7all.swift`) against `u8::from_str_radix`
    /// (`f7all.rs`): 1,088 of 1,089 windows agree - signs ("+4"->4, "+41"->65),
    /// spaces (" 4"), underscores ("4_", "_4", "1_", "+_"), '-', quote, NBSP, "0x"
    /// all behave identically. The one divergence is spelled out: Swift accepts
    /// "-0" (a negative zero fits UInt8) where from_str_radix refuses. A window
    /// needs its two characters (Swift's `i + 2 < count` gate); the CALLER moves
    /// the reader - two on success (Swift's `i += 3`), one on refusal (the window
    /// stays literal text).
    ///
    /// The staged-array shape the product code dropped in PA-21 — kept here as the
    /// measured gate's own helper; `hex_window_at` carries the same rules over the
    /// cursor walk.
    fn hex_window(chars: &[char], at: usize) -> Option<u8> {
        if at + 2 >= chars.len() {
            return None;
        }
        super::hex_pair(chars[at], chars[at + 1])
    }

    fn esc(w: &str) -> Option<u8> {
        let mut chars: Vec<char> = w.chars().collect();
        chars.push('Z'); // the tail Swift's `i + 2 < count` gate needs
        hex_window(&chars, 0)
    }

    #[test]
    fn the_hex_window_is_the_measured_radix_shape() {
        // Every assertion is a row of the 1,089-window Swift oracle of 2026-11-15.
        assert_eq!(esc("41"), Some(0x41));
        assert_eq!(esc("FF"), Some(0xFF));
        assert_eq!(esc("+4"), Some(4)); // the sign eats a window slot
        assert_eq!(esc("-0"), Some(0)); // Swift's only accepted negative
        assert_eq!(esc("4_"), None); // the reader's 2-char window: refused,
        assert_eq!(esc("_4"), None); // like the spot-probe's 3-char slices said
        assert_eq!(esc("1_"), None); // NOT (that was `Int` over 3 chars)
        assert_eq!(esc("+_"), None);
        assert_eq!(esc(" +"), None);
        assert_eq!(esc(" 4"), None);
        assert_eq!(esc("-4"), None); // underflow: -4 is not a UInt8
        assert_eq!(esc("0x"), None);
        assert_eq!(esc("1."), None);
        assert_eq!(esc("5'"), None);
        assert_eq!(esc("\u{a0}4"), None); // NBSP: Swift nil, Rust InvalidDigit
                                          // The gate: a window needs its two characters (Swift's `i + 2 < count`).
        let chars: Vec<char> = "'4".chars().collect();
        assert_eq!(hex_window(&chars, 1), None);
    }

    /// The OLD whole-file `Vec<char>` walk, kept as the differential oracle for PA-21's
    /// cursor walk: every shape and fuzz round below must answer the same. Test-only —
    /// the product code no longer stages the file.
    fn text_staged(rtf: &str) -> String {
        let chars: Vec<char> = rtf.chars().collect();
        let mut out = String::new();
        let mut i = 0usize;
        let mut skip_depth = 0i32;
        let mut unicode_skip: i64 = 1;
        let mut pending_skip = 0i64;
        let is_letter = |c: char| c.is_ascii_alphabetic();
        let is_digit = |c: char| c.is_ascii_digit();
        while i < chars.len() {
            let c = chars[i];
            if skip_depth > 0 {
                if c == '{' {
                    skip_depth += 1;
                } else if c == '}' {
                    skip_depth -= 1;
                } else if c == '\\' {
                    i += 1;
                }
                i += 1;
                continue;
            }
            match c {
                '{' => {
                    let mut j = i + 1;
                    if j < chars.len() && chars[j] == '\\' {
                        j += 1;
                        if j < chars.len() && chars[j] == '*' {
                            skip_depth = 1;
                            i = j + 1;
                            continue;
                        }
                        let mut word = String::new();
                        while j < chars.len() && is_letter(chars[j]) && word.chars().count() < 32 {
                            word.push(chars[j]);
                            j += 1;
                        }
                        if super::SKIPPED_GROUPS.contains(&word.as_str()) {
                            skip_depth = 1;
                            i = j;
                            continue;
                        }
                    }
                    i += 1;
                }
                '}' => i += 1,
                '\\' => {
                    i += 1;
                    if i >= chars.len() {
                        break;
                    }
                    let next = chars[i];
                    if next == '\'' {
                        if let Some(byte) = hex_window(&chars, i + 1) {
                            if pending_skip > 0 {
                                pending_skip -= 1;
                            } else {
                                out.push(super::windows1252(byte));
                            }
                            i += 3;
                            continue;
                        }
                        i += 1;
                    } else if is_letter(next) {
                        let mut word = String::new();
                        let mut number = String::new();
                        let mut j = i;
                        while j < chars.len() && is_letter(chars[j]) {
                            word.push(chars[j]);
                            j += 1;
                        }
                        if j < chars.len() && chars[j] == '-' {
                            number.push('-');
                            j += 1;
                        }
                        while j < chars.len() && is_digit(chars[j]) {
                            number.push(chars[j]);
                            j += 1;
                        }
                        if j < chars.len() && chars[j] == ' ' {
                            j += 1;
                        }
                        match word.as_str() {
                            "par" | "line" | "sect" | "page" | "row" => out.push('\n'),
                            "tab" | "cell" => out.push('\t'),
                            "emdash" => out.push('—'),
                            "endash" => out.push('–'),
                            "lquote" => out.push('‘'),
                            "rquote" => out.push('’'),
                            "ldblquote" => out.push('“'),
                            "rdblquote" => out.push('”'),
                            "bullet" => out.push('•'),
                            "uc" => unicode_skip = super::parse_int(&number).unwrap_or(1),
                            "u" => {
                                if let Some(value) = super::parse_int(&number) {
                                    if (-65536..65536).contains(&value) {
                                        let code = if value < 0 { value + 65536 } else { value };
                                        if let Some(scalar) = char::from_u32(code as u32) {
                                            out.push(scalar);
                                        }
                                    }
                                }
                                pending_skip = unicode_skip;
                            }
                            _ => {}
                        }
                        i = j;
                    } else {
                        match next {
                            '\\' | '{' | '}' => out.push(next),
                            '~' => out.push(' '),
                            '\n' | '\r' => out.push('\n'),
                            _ => {}
                        }
                        i += 1;
                    }
                }
                '\r' | '\n' => i += 1,
                _ => {
                    if pending_skip > 0 {
                        pending_skip -= 1;
                    } else {
                        out.push(c);
                    }
                    i += 1;
                }
            }
        }
        out
    }

    #[test]
    fn the_cursor_walk_matches_the_staged_walk() {
        let shapes = [
            "",
            "{",
            "}",
            "\\",
            "'",
            "{\\rtf1\\ansi}",
            "{\\rtf1\\ansi\\deff0\\uc2\\u233 \\u-9232 x\\par}",
            "{\\rtf1\\par\\line\\sect\\page\\row\\tab\\cell\\emdash\\endash\\bullet}",
            "{\\lquote l \\rquote r \\ldblquote l \\rdblquote r}",
            "{\\uc1\\u233 x}",
            "{\\u0\\u65535\\u65536\\u-65536\\u-65537}",
            "{\\u999999999999 x}",
            "{\\fonttbl{\\f0 Times}}visible",
            "{\\info{\\title skipped}\\author also}kept",
            "{\\*\\expanded hidden}",
            "{\\field{\\*\\fldinst{PAGE}}{\\fldrslt field result}}",
            "{\\pict invisible}\\pard last",
            "{\\pard nested {\\b bold} text}",
            "{{}}",
            "{\\abcdefghijklmnopqrstuvwxyz01234567890abcdefgh}",
            "{\\'41\\'FF\\'84\\'81\\'a0\\'e9\\'ff\\'80\\'92}",
            "{\\'0x\\'4_\\'_4\\'1_\\'+_\\' +\\' 4\\'-4\\'-0\\'+4}",
            "{\\'4\\'ZZ\\'5'\\'\\'4",
            "\\{\\}\\\\\\~\\-\\_\\:\\|\\?",
            "a\r\nb\rc\nd",
            "{\\rtf1 café 漢字 🎉 \u{200d}}",
            "{\\rtf1\\'e9 tail",
            "{\\par",
            "{\\",
            "{\\'",
            "{\\rtf1\\uc2\\u233 é tail\\uc0\\u106 x}",
        ];
        for shape in shapes {
            assert_eq!(text_staged(shape), text(shape), "shape diverged: {shape:?}");
        }
        // Deterministic fuzz over an RTF-relevant alphabet: braces, escapes, control-word
        // letters, digits, the sign characters, line controls, and multi-byte chars.
        let alphabet = [
            '{', '}', '\\', 'a', '1', '-', '+', ' ', '\'', 'x', 'u', 'c', '\n', '\r', '~', 'é',
            '漢', '*', 'p', 'r', ';', '.', '0', '9', '_',
        ];
        let mut state = 0x053C_9E77_u64;
        for round in 0..20_000 {
            let len = 1 + ((state >> 32) as usize) % 48;
            let mut s = String::with_capacity(len);
            for _ in 0..len {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                s.push(alphabet[((state >> 33) as usize) % alphabet.len()]);
            }
            assert_eq!(
                text_staged(&s),
                text(&s),
                "fuzz round {round} diverged: {s:?}"
            );
        }
    }
}
