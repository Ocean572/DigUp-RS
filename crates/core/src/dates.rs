//! Capture dates — the arithmetic behind the Calendar filter (`docs/implementation/METADATA.md`).
//!
//! Every date the engine knows becomes ONE number: **seconds since 1970** (`files.info.taken_at`),
//! and the label naming where it came from (`info.taken_from`: `exif` | `gps` | `container` |
//! `name` | `file`). This module is that conversion, in plain Rust — no C library, no new
//! dependency — plus the query edge's spellings (`YYYY-MM-DD`, `YYYY-MM`, `YYYY`, or a bare epoch).
//!
//! The time-zone law, stated because it decides every number here: an EXIF date is a **wall clock**
//! with no zone (PhotoPrism parses it with the photo's zone when it has one, Immich treats a
//! zone-less string as local). We read no zone tags yet — the recorded gap — so a wall clock becomes
//! an epoch **in the indexing machine's local time zone**, DST-aware where the platform knows its
//! zone (`mktime` on unix; the UTC reading on Windows, where the CRT's `mktime` needs a `TZ` we do
//! not own). A window picked on the same machine is converted the same way, so a day's photos answer
//! a day's window; photos taken across zones land at their day's edge, and `taken_from` says the
//! source. Container stamps (`creation_time`) carry their own offset and are parsed with it.

/// The Calendar window's shape: seconds, **inclusive on both edges**; an absent edge is unbounded
/// (a "since" or an "until" search). Named because it rides four crates (the searcher's option,
/// the verb fields, the API's request models, the CLI's flags) and clippy is right that the bare
/// tuple is too dense to read.
pub type TakenWindow = (Option<i64>, Option<i64>);

/// Days from the civil calendar (Howard Hinnant's `days_from_civil`, the algorithm every
/// date library uses): `1970-01-01` is day 0. Validates, and refuses a shape it cannot name.
pub fn days_from_civil(year: i64, month: i64, day: i64) -> Option<i64> {
    let days_in_month = |month: i64| -> i64 {
        const LEN: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
        if month == 2 && leap {
            29
        } else {
            LEN[(month - 1) as usize]
        }
    };
    if !(0..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    if day > days_in_month(month) {
        return None;
    }
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = if shifted >= 0 { shifted } else { shifted - 399 } / 400;
    let yoe = shifted - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146097 + doe - 719_468)
}

/// A wall clock as an epoch (`days * 86_400 + seconds`). `nanos` is the sub-second part, kept as
/// the fraction of a second (PhotoPrism pads `SubSecTime` to nine digits; we keep the same fact).
fn epoch_at(days: i64, hour: u32, minute: u32, second: u32, nanos: f64) -> f64 {
    (days as f64) * 86_400.0
        + (hour as f64) * 3_600.0
        + (minute as f64) * 60.0
        + (second as f64)
        + nanos
}

/// A wall clock in **this machine's local time zone**, DST-aware (`mktime` with `tm_isdst = -1`
/// lets the platform's zone decide). Seconds are truncated: `files.info.taken_at` is an INTEGER,
/// and a search window is a day, not a millisecond.
#[cfg(unix)]
pub fn local_epoch(
    year: i64,
    month: i64,
    day: i64,
    hour: u32,
    minute: u32,
    second: u32,
) -> Option<i64> {
    let days = days_from_civil(year, month, day)?;
    // `tm` is a plain C struct with no invariants: zero it, then name the fields. The spelling
    // carries no platform fields (`tm_gmtoff`/`tm_zone` exist on unix `tm`s and not on the CRT's),
    // so this compiles on every target, and `mktime` fills what it needs.
    let mut when: libc::tm = unsafe { std::mem::zeroed() };
    when.tm_sec = second as i32;
    when.tm_min = minute as i32;
    when.tm_hour = hour as i32;
    when.tm_mday = day as i32;
    when.tm_mon = (month - 1) as i32;
    when.tm_year = (year - 1_900) as i32;
    when.tm_isdst = -1;
    // `mktime` normalizes in place; a value it cannot name answers -1.
    let seconds = unsafe { libc::mktime(&mut when) };
    if seconds < 0 {
        // The zone cannot say (a date outside the platform's range): the UTC reading.
        return Some(epoch_at(days, hour, minute, second, 0.0).floor() as i64);
    }
    Some(seconds as i64)
}

/// A wall clock in the machine's local time zone, Windows' shape: the CRT's `mktime` follows the
/// `TZ` environment, which a GUI process does not own, so the wall clock is read as UTC. The
/// window is converted the same way on the same machine, so a day answers a day.
#[cfg(windows)]
pub fn local_epoch(
    year: i64,
    month: i64,
    day: i64,
    hour: u32,
    minute: u32,
    second: u32,
) -> Option<i64> {
    let days = days_from_civil(year, month, day)?;
    Some(epoch_at(days, hour, minute, second, 0.0).floor() as i64)
}

/// `YYYY:MM:DD HH:MM:SS` — the EXIF form, as written (the tag's own bytes; PhotoPrism and Immich
/// parse it the same way). Accepts the `-`/`/` spellings other writers put in the same tag, a
/// missing time (midnight), a fraction after the seconds, and trailing junk the cameras leave.
/// `subsec` is a `SubSecTime*` string (`"123"` = 0.123 s); it joins only the date the chain chose,
/// exactly as PhotoPrism's `TakenNs` loop does.
pub fn exif_date(text: &str, subsec: Option<&str>) -> Option<i64> {
    let (date, time) = split_datetime(text)?;
    let (year, month, day) = civil(date)?;
    let (hour, minute, second) = clock(time)?;
    let _ = subsec; // the epoch is whole seconds; the fraction rides `taken_at_ms` (the recorded gap)
    from_epoch(local_epoch(year, month, day, hour, minute, second)?)
}

/// The engine's floor: a date the calendar names before 1970 is a camera's blank tag (`0000:00:00`),
/// not a day the Calendar filter can mean.
fn from_epoch(seconds: i64) -> Option<i64> {
    (seconds >= 0).then_some(seconds)
}

/// The container's own creation stamp: ffprobe's `creation_time`, ISO 8601 with its zone
/// (`2022-01-10T10:20:36Z`, `…T10:20:36.123456Z`, `…+02:00`). Parsed WITH the offset it carries —
/// unlike an EXIF wall clock, this one says where it was written.
pub fn container_date(text: &str) -> Option<i64> {
    let text = text.trim();
    // A stamp with no clock is that day's first second; a stamp with one carries its own offset.
    let (date, rest) = match (text.find('T'), text.find(' ')) {
        (Some(at), _) => text.split_at(at),
        (_, Some(at)) => text.split_at(at),
        (None, None) => (text, ""),
    };
    let (year, month, day) = civil(date)?;
    let time = rest.trim_start_matches(['T', ' ']);
    let (time, zone) = match (time.find('Z'), time.rfind(['+', '-'])) {
        (Some(z), _) if z == time.len() - 1 => (time.split_at(z).0, Some(0)),
        (_, Some(sign)) => {
            let (clock, offset) = time.split_at(sign);
            let (offset_hour, offset_minute) = match (offset.get(1..3), offset.get(4..6)) {
                (Some(h), Some(m)) => (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?),
                _ => return None,
            };
            let total = offset_hour * 3_600 + offset_minute * 60;
            (
                clock,
                if &offset[..1] == "-" {
                    Some(total)
                } else {
                    Some(-total)
                },
            )
        }
        (Some(z), _) => (time.split_at(z).0, Some(0)),
        (None, None) => (time, None),
    };
    let (hour, minute, second) = clock(time)?;
    let days = days_from_civil(year, month, day)?;
    let utc = epoch_at(days, hour, minute, second, 0.0).floor() as i64;
    from_epoch(utc + zone.unwrap_or(0))
}

/// A date in a file's own name — PhotoPrism ranks names above the file system, and scanners write
/// them. The shapes: `2024-03-05`, `2024_03_05`, `2024.03.05`, `2024-03-05 14.22.33`,
/// `2024-03-05T14:22:33`, `20240305142233`, `20240305`. Sane range only (1970 … tomorrow + 1), and
/// the first match wins, as the name's own prefix is where writers put it.
pub fn name_date(name: &str) -> Option<i64> {
    // The name only — the folders it sits in are not part of its date. The extension is left in
    // place: a scanner's `2024-03-05 14.22.33.jpg` spells its seconds in the same dots a name
    // ends with, and cutting at the first dot would eat them.
    let stem = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let sane = |epoch: i64| epoch >= 0 && epoch <= time::max_accepted();
    for at in 0..stem.len() {
        if !stem.as_bytes()[at].is_ascii_digit() {
            continue;
        }
        if let Some(epoch) = date_at(stem, at) {
            if sane(epoch) {
                return Some(epoch);
            }
        }
    }
    None
}

/// One candidate date in a name, starting at `at`. A candidate that does not spell a whole date
/// only declines: the scan moves to the next digit, so `IMG_2022 2024-03-05.jpg` still finds the
/// day the writers meant (a `?` here would end the scan at the camera's counter).
fn date_at(stem: &str, at: usize) -> Option<i64> {
    let bytes = stem.as_bytes();
    let run = |from: usize| -> usize {
        let mut n = from;
        while n < stem.len() && bytes[n].is_ascii_digit() {
            n += 1;
        }
        n - from
    };
    let number =
        |at: usize, len: usize| -> Option<i64> { stem.get(at..at + len)?.parse::<i64>().ok() };
    let clock_sep =
        |byte: Option<u8>| matches!(byte, Some(b':') | Some(b'.') | Some(b'_') | Some(b'-'));
    let len = run(at);
    // 8 and 14 digits: YYYYMMDD, YYYYMMDDHHMMSS — the forms cameras and scanners write.
    if len == 8 || len == 14 {
        let year = number(at, 4)?;
        let month = number(at + 4, 2)?;
        let day = number(at + 6, 2)?;
        let (hour, minute, second) = if len == 14 {
            (
                number(at + 8, 2)? as u32,
                number(at + 10, 2)? as u32,
                number(at + 12, 2)? as u32,
            )
        } else {
            (0, 0, 0)
        };
        return local_epoch(year, month, day, hour, minute, second);
    }
    if len != 4 {
        return None;
    }
    // YYYY then a separator: YYYY-MM-DD, YYYY_MM_DD, YYYY.MM.DD, with an optional clock after a
    // space, `T`, `_` or `-`, whose own separators are `:`, `.`, `_` or `-`.
    let sep = *bytes.get(at + 4)? as char;
    if !matches!(sep, '-' | '_' | '.') {
        return None;
    }
    let year = number(at, 4)?;
    let month = number(at + 5, 2)?;
    if bytes.get(at + 7) != bytes.get(at + 4) {
        return None;
    }
    let day = number(at + 8, 2)?;
    let mut pos = at + 10;
    if matches!(
        bytes.get(pos),
        Some(b' ') | Some(b'T') | Some(b'_') | Some(b'-')
    ) {
        pos += 1;
    }
    let (hour, minute, second) = match (
        number(pos, 2),
        bytes.get(pos + 2).copied(),
        number(pos + 3, 2),
        bytes.get(pos + 5).copied(),
        number(pos + 6, 2),
    ) {
        (Some(h), Some(sp1), Some(m), Some(sp2), Some(s))
            if clock_sep(Some(sp1)) && clock_sep(Some(sp2)) =>
        {
            (h as u32, m as u32, s as u32)
        }
        (Some(h), Some(sp1), Some(m), Some(sp2), _)
            if clock_sep(Some(sp1)) && clock_sep(Some(sp2)) =>
        {
            (h as u32, m as u32, 0)
        }
        (Some(h), Some(sp1), Some(m), _, _) if clock_sep(Some(sp1)) => (h as u32, m as u32, 0),
        _ => (0, 0, 0),
    };
    local_epoch(year, month, day, hour, minute, second)
}

/// The window's edges from the query's spelling: `YYYY-MM-DD` is **that day, whole** (its first
/// second to its last), `YYYY-MM` its month, `YYYY` its year, `N` (a bare integer, 10⁹ ≤ N) is
/// taken as an epoch itself. A `YYYY-MM-DD` on both edges is inclusive on both days — the calendar
/// the user picks is the calendar the search answers.
pub fn window_edge(text: &str, last: bool) -> Option<i64> {
    let text = text.trim();
    if text.len() == 10
        && bytes_are_date(text.as_bytes())
        && (text.as_bytes()[4] == b'-' || text.as_bytes()[4] == b'_' || text.as_bytes()[4] == b'.')
    {
        let (year, month, day) = civil(&text.replace(['_', '.'], "-"))?;
        return from_epoch(if last {
            local_epoch(year, month, day, 23, 59, 59)?
        } else {
            local_epoch(year, month, day, 0, 0, 0)?
        });
    }
    if text.len() == 7 && text.as_bytes().get(4) == Some(&b'-') {
        let year = text.get(..4)?.parse::<i64>().ok()?;
        let month = text.get(5..)?.parse::<i64>().ok()?;
        if !(1..=12).contains(&month) {
            return None;
        }
        let (next_year, next_month) = if month == 12 {
            (year + 1, 1)
        } else {
            (year, month + 1)
        };
        return from_epoch(if last {
            // The month's last second: the day before the next month's first, 23:59:59.
            let days = days_from_civil(next_year, next_month, 1)? - 1;
            let (y, m, d) = civil_from_days(days);
            local_epoch(y, m, d, 23, 59, 59)?
        } else {
            local_epoch(year, month, 1, 0, 0, 0)?
        });
    }
    if text.len() == 4 && text.bytes().all(|b| b.is_ascii_digit()) {
        let year = text.parse::<i64>().ok()?;
        return from_epoch(if last {
            local_epoch(year, 12, 31, 23, 59, 59)?
        } else {
            local_epoch(year, 1, 1, 0, 0, 0)?
        });
    }
    if text.bytes().all(|b| b.is_ascii_digit()) && text.len() >= 10 {
        return from_epoch(text.parse::<i64>().ok()?);
    }
    None
}

/// The civil date **in the machine's local zone** — the spelling a user picked a window with, and
/// the spelling `taken_from` labels it back in. unix asks its zone; Windows reads UTC, where its
/// wall clock and its window are converted the same way (`local_epoch`'s rule).
pub fn local_date(epoch: i64) -> Option<(i64, i64, i64)> {
    #[cfg(unix)]
    {
        let when = unsafe {
            let at = epoch as libc::time_t;
            let mut broken: libc::tm = std::mem::zeroed();
            if libc::localtime_r(&at, &mut broken).is_null() {
                return None;
            }
            broken
        };
        Some((
            i64::from(when.tm_year) + 1_900,
            i64::from(when.tm_mon) + 1,
            i64::from(when.tm_mday),
        ))
    }
    #[cfg(windows)]
    {
        let (year, month, day) = civil_from_days(epoch.div_euclid(86_400));
        Some((year, month, day))
    }
}

/// The days a window spans, human-spelled for the reply's label (`taken_from`): the engine's own
/// epochs, spelled back as `YYYY-MM-DD` in the machine's zone, both edges inclusive.
pub fn window_label(from: Option<i64>, to: Option<i64>) -> (String, String) {
    let day = |epoch: i64| match local_date(epoch) {
        Some((y, m, d)) => format!("{y:04}-{m:02}-{d:02}"),
        None => format!("{epoch}"),
    };
    (
        from.map(day).unwrap_or_else(|| "earliest".to_string()),
        to.map(day).unwrap_or_else(|| "latest".to_string()),
    )
}

/// Days from the epoch to a civil date, the inverse (the label spelling): `1970-01-01` is day 0.
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The range a `name_date` may answer: 1970 on, and one day past the clock the engine runs on.
/// A name like `20380119` is a future the calendar cannot mean; a name like `19991231` is fine.
mod time {
    /// Computed lazily and cheaply: the engine asks once per file, and a monotone clock is enough.
    fn now() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|since| since.as_secs() as i64)
            .unwrap_or(0)
    }
    /// The name parser's ceiling: today + one day (a scanner naming a file ahead of the clock).
    const DAY: i64 = 86_400;
    pub fn max_accepted() -> i64 {
        now() + DAY
    }
}

fn civil(date: &str) -> Option<(i64, i64, i64)> {
    let parts: Vec<&str> = date.split(['-', '/', ':']).collect();
    if parts.len() != 3 {
        return None;
    }
    Some((
        parts[0].parse::<i64>().ok()?,
        parts[1].parse::<i64>().ok()?,
        parts[2].parse::<i64>().ok()?,
    ))
}

fn clock(time: &str) -> Option<(u32, u32, u32)> {
    if time.is_empty() {
        return Some((0, 0, 0));
    }
    let parts: Vec<&str> = time.split(':').collect();
    match parts.len() {
        1 => parts[0].parse::<u32>().ok().map(|h| (h, 0, 0)),
        2 => Some((
            parts[0].parse::<u32>().ok()?,
            parts[1].parse::<u32>().ok()?,
            0,
        )),
        _ => {
            let seconds = parts[2].split(['.', ',']).next()?.parse::<u32>().ok()?;
            Some((
                parts[0].parse::<u32>().ok()?,
                parts[1].parse::<u32>().ok()?,
                seconds,
            ))
        }
    }
}

/// `2022:01:10 10:20:36` → the two halves. A date with no time is midnight; a tag with a trailing
/// NUL keeps its first token (`DateTime` strings are 19 bytes, cameras write more).
fn split_datetime(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_end_matches('\0').trim();
    let head = text.get(..10)?;
    let rest = text.get(10..).unwrap_or("");
    if rest.trim().is_empty() {
        return Some((head, ""));
    }
    let rest = rest.trim_start_matches([' ', 'T']);
    Some((head, rest.split([' ', '\0']).next()?))
}

fn bytes_are_date(bytes: &[u8]) -> bool {
    bytes.len() == 10
        && bytes[..4].iter().all(|b| b.is_ascii_digit())
        && bytes[5..7].iter().all(|b| b.is_ascii_digit())
        && bytes[8..].iter().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wall clock an epoch spells **in the machine's zone** — the tests read dates the way the
    /// engine writes them, so no assertion depends on the box being UTC. The box this gate is
    /// measured on is `America/Chicago` (CST −0600, with DST), and the same gate must pass on a UTC
    /// runner and on a Mac.
    fn wall(epoch: i64) -> ((i64, i64, i64), (u32, u32, u32)) {
        #[cfg(unix)]
        {
            let when = unsafe {
                let at = epoch as libc::time_t;
                let mut broken: libc::tm = std::mem::zeroed();
                assert!(!libc::localtime_r(&at, &mut broken).is_null());
                broken
            };
            (
                (
                    i64::from(when.tm_year) + 1_900,
                    i64::from(when.tm_mon) + 1,
                    i64::from(when.tm_mday),
                ),
                (when.tm_hour as u32, when.tm_min as u32, when.tm_sec as u32),
            )
        }
        #[cfg(windows)]
        {
            let (y, m, d) = civil_from_days(epoch.div_euclid(86_400));
            let seconds = epoch.rem_euclid(86_400);
            (
                (y, m, d),
                (
                    (seconds / 3_600) as u32,
                    (seconds % 3_600 / 60) as u32,
                    (seconds % 60) as u32,
                ),
            )
        }
    }

    #[test]
    fn the_day_numbers_are_the_calendar_the_engine_writes() {
        assert_eq!(days_from_civil(1970, 1, 1), Some(0));
        assert_eq!(days_from_civil(2000, 3, 1), Some(11_017));
        assert_eq!(days_from_civil(2024, 2, 29), Some(19_782)); // a leap day exists
        assert_eq!(
            days_from_civil(2023, 2, 29),
            None,
            "the non-leap year has no 29 February"
        );
        assert_eq!(days_from_civil(2024, 13, 1), None);
        assert_eq!(days_from_civil(2024, 4, 31), None, "April has 30 days");
        assert_eq!(
            days_from_civil(1969, 12, 31),
            Some(-1),
            "before the epoch, refused by callers"
        );
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        for (days, want) in [
            (0, (1970, 1, 1)),
            (59, (1970, 3, 1)),
            (19_782, (2024, 2, 29)),
        ] {
            assert_eq!(civil_from_days(days), want);
        }
    }

    #[test]
    fn an_exif_wall_clock_becomes_one_number() {
        let taken = exif_date("2022:01:10 10:20:36", None).expect("the EXIF form");
        assert_eq!(
            wall(taken),
            ((2022, 1, 10), (10, 20, 36)),
            "the epoch spells the wall clock the tag names, in this machine's zone"
        );
        // The spellings other writers put in the same tag.
        assert_eq!(exif_date("2022-01-10 10:20:36", None), Some(taken));
        assert_eq!(exif_date("2022/01/10 10:20:36", None), Some(taken));
        assert_eq!(
            exif_date("2022:01:10 10:20:36\0", None),
            Some(taken),
            "the cameras' NUL"
        );
        let midnight = exif_date("2022:01:10", None).expect("a date with no time");
        assert_eq!(
            wall(midnight),
            ((2022, 1, 10), (0, 0, 0)),
            "midnight of that day, in the machine's zone"
        );
        assert_eq!(exif_date("", None), None);
        assert_eq!(exif_date("2022:13:01 00:00:00", None), None, "a month 13");
        assert_eq!(
            exif_date("0000:00:00 00:00:00", None),
            None,
            "a camera's blank tag"
        );
    }

    #[test]
    fn a_container_stamp_is_read_with_the_zone_it_carries() {
        let utc = container_date("2022-01-10T10:20:36Z").expect("the ffprobe form");
        assert_eq!(container_date("2022-01-10T10:20:36.123456Z"), Some(utc));
        assert_eq!(
            container_date("2022-01-10T12:20:36+02:00"),
            Some(utc),
            "the same instant, spelled from its own zone"
        );
        assert_eq!(container_date("2022-01-10T08:20:36-02:00"), Some(utc));
        assert_eq!(
            container_date("2022-01-10 10:20:36"),
            Some(utc),
            "no zone spelled: UTC"
        );
        assert_eq!(container_date("not a date"), None);
    }

    #[test]
    fn a_name_says_its_day_and_a_sane_day_only() {
        let day = name_date("2024-03-05 14.22.33").expect("a scanner's name");
        assert_eq!(
            wall(day),
            ((2024, 3, 5), (14, 22, 33)),
            "the name's wall clock, in the machine's zone"
        );
        assert_eq!(name_date("IMG_2024_03_05"), name_date("2024-03-05"));
        assert_eq!(name_date("20240305"), name_date("2024-03-05"));
        assert_eq!(name_date("20240305142233").expect("14 digits"), day);
        assert_eq!(
            name_date("Screenshot 2024-03-05 at 14.22.33"),
            name_date("2024-03-05"),
            "the name's first date wins"
        );
        assert_eq!(
            name_date("IMG_4820"),
            None,
            "a camera counter is not a date"
        );
        assert_eq!(
            name_date("IMG_2022 2024-03-05.jpg"),
            name_date("2024-03-05"),
            "a candidate that names no day declines and the scan moves on"
        );
        assert_eq!(
            name_date("IMG_2022.jpg"),
            None,
            "the year alone is not a date"
        );
        assert_eq!(name_date("2024-13-05"), None, "month 13");
        assert_eq!(name_date("19691231"), None, "before the epoch");
        assert_eq!(name_date("2024-02-30"), None, "February 30");
        assert_eq!(name_date("Scan_0004.pdf"), None);
    }

    #[test]
    fn a_picked_day_is_that_day_whole() {
        let start = window_edge("2024-03-05", false).expect("the day's first second");
        let end = window_edge("2024-03-05", true).expect("the day's last second");
        assert_eq!(
            wall(start).1,
            (0, 0, 0),
            "the edge is the day's first second"
        );
        assert_eq!(wall(end).1, (23, 59, 59), "and its last");
        assert_eq!((wall(start).0, wall(end).0), ((2024, 3, 5), (2024, 3, 5)));
        // A local day is 23, 24 or 25 hours long where the zone changes its clock (DST), so the
        // span is pinned as a range, not as 86 400 seconds.
        assert!(
            (86_400 - 3_600 - 1..=86_400 + 3_600 - 1).contains(&(end - start)),
            "one day, inclusive on both edges: {}",
            end - start
        );
        assert!(window_edge("2024-03", true).expect("a month") > end);
        assert!(
            window_edge("2024", true).expect("a year")
                > window_edge("2024-03", true).expect("a month")
        );
        assert_eq!(
            window_edge("1704067200", false),
            Some(1704067200),
            "a bare epoch rides"
        );
        assert_eq!(window_edge("nonsense", true), None);
        assert_eq!(window_edge("", true), None);
    }

    #[test]
    fn the_window_labels_the_window_it_ran_on() {
        let from = window_edge("2024-03-05", false).expect("a day");
        let to = window_edge("2024-03-26", true).expect("a later day");
        assert_eq!(window_label(Some(from), Some(to)).0, "2024-03-05");
        assert_eq!(window_label(Some(from), Some(to)).1, "2024-03-26");
        assert_eq!(window_label(None, Some(to)).0, "earliest");
        assert_eq!(window_label(Some(from), None).1, "latest");
    }
}
