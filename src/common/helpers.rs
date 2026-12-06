//! Helper functions.

/// Format bytes as colon separated hex numbers.
///
/// ```
/// assert_eq!(secsgem::common::format_hex(b"asdfg"), "61:73:64:66:67");
/// ```
pub fn format_hex(data: &[u8]) -> String {
    data.iter()
        .map(|c| format!("{c:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// Check if running on windows.
pub fn is_windows() -> bool {
    cfg!(windows)
}

/// Indent a line by a number of spaces.
pub fn indent_line(line: &str, spaces: usize) -> String {
    format!("{}{line}", " ".repeat(spaces))
}

/// Indent each non-empty line of a multiline text by a number of spaces. Empty lines are removed.
///
/// ```
/// assert_eq!(secsgem::common::indent_block("a\n\nb", 2), "  a\n  b");
/// ```
pub fn indent_block(block: &str, spaces: usize) -> String {
    block
        .split('\n')
        .filter(|line| !line.is_empty())
        .map(|line| indent_line(line, spaces))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Call a function, logging (and swallowing) panics.
pub(crate) fn call_guarded<R>(name: &str, function: impl FnOnce() -> R) -> Option<R> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(function)) {
        Ok(result) => Some(result),
        Err(err) => {
            let message = err
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| err.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "unknown panic".to_string());
            log::error!("ignoring panic in {name} handler: {message}");
            None
        }
    }
}

/// Join a thread, unless it is the current thread.
pub(crate) fn join_thread(handle: std::thread::JoinHandle<()>) {
    if handle.thread().id() == std::thread::current().id() {
        return;
    }
    if handle.join().is_err() {
        log::error!("joined thread panicked");
    }
}
