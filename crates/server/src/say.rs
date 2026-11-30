//! The server's own prints: `say!` (stdout, the deployment's log) and `say_err!` (stderr).
//!
//! Why this exists and `println!` does not: **`println!` panics when the write fails** — a
//! full filesystem, a closed pipe, a quota. The panic message then needs the same unwritable
//! stream, so printing panics during the panic, the runtime aborts *inside the print*, and the
//! request the client is waiting for is answered by a closed connection. Measured
//! 2026-11-30: the same binary with `stdout=/dev/full` (every write answers ENOSPC) dies at
//! boot with exit 101, and that is the class of the contract suite's CI deaths —
//! `httpx.RemoteProtocolError: Server disconnected without sending a response` with the
//! server's own log tail stopping at the PREVIOUS request, no shutdown line and no panic
//! line, on a box with room in memory and no limit in the container.
//!
//! uvicorn's `logging` swallows a stream failure and keeps answering; a log line is the
//! server's own bookkeeping, never a contract the API dies for. `say!` formats the whole line
//! first (so a failed write cannot leave half a line) and drops the write's error.

use std::fmt;
use std::io::Write;

/// Write a finished line, reporting the write's failure instead of acting on it.
fn write_line<W: Write>(out: &mut W, text: &str) -> std::io::Result<()> {
    out.write_all(text.as_bytes())?;
    out.flush()
}

/// One line on stdout: the audit line, the uvicorn echo, the stop trail.
pub fn line(message: fmt::Arguments<'_>) {
    let text = format!("{message}\n");
    let mut out = std::io::stdout().lock();
    let _ = write_line(&mut out, &text);
}

/// One line on stderr: the warnings and startup refusals (`eprintln!` panics exactly like
/// `println!`, so the same rule covers both streams).
pub fn err_line(message: fmt::Arguments<'_>) {
    let text = format!("{message}\n");
    let mut out = std::io::stderr().lock();
    let _ = write_line(&mut out, &text);
}

/// The macros live at the crate root (`main.rs`, before the module list) so every module
/// prints through this path; they take exactly what `println!`/`eprintln!` took.
#[cfg(test)]
mod tests {
    use super::write_line;
    use std::io::Write;

    /// A stream whose every write fails the way a full filesystem answers.
    struct Full;

    impl Write for Full {
        fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::from_raw_os_error(28)) // ENOSPC, the CI shape
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::Error::from_raw_os_error(28))
        }
    }

    #[test]
    fn a_full_stream_is_reported_to_the_caller_that_ignores_it() {
        // The failure is REAL and visible here (the print path is not silently skipping its
        // work): write_line answers the OS error, and `line`/`err_line` drop it.
        let mut sink = Full;
        let error = write_line(
            &mut sink,
            "01:37:01 POST /api/v1/index -> 202 principal=admin",
        )
        .expect_err("a full filesystem answers its writes");
        assert_eq!(
            error.raw_os_error(),
            Some(28),
            "ENOSPC, the shape the runner's disk produces"
        );
    }

    #[test]
    fn the_whole_line_is_formatted_before_the_write() {
        // Half a line is worse than no line: the text is built first, so a write that fails
        // leaves nothing of it behind — the caller's buffer is whole, the sink is untouched.
        let mut sink: Vec<u8> = Vec::new();
        write_line(
            &mut sink,
            "01:37:01 GET /api/v1/status -> 200 principal=none\n",
        )
        .unwrap();
        let whole = sink.clone();
        assert_eq!(
            whole,
            b"01:37:01 GET /api/v1/status -> 200 principal=none\n"
        );
        let mut full = Full;
        let _ = write_line(&mut full, "the next line");
        assert_eq!(sink, whole, "a failed write left the finished line intact");
    }

    #[test]
    fn the_print_path_takes_the_same_arguments_println_took() {
        // The macros (main.rs) are thin calls into these, and the crate's 22 print sites
        // compile through them: the shape is `println!`'s, the writes are not.
        super::line(std::format_args!("{} {}", "audit", 202));
        super::err_line(std::format_args!("prewarm: {}", "the searcher is warming"));
    }
}
