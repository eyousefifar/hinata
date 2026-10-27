//! Append-only app log, shared by every thread (`/tmp/hinata-app.log`).
//! The handle stays open — open+close per line was syscall churn under
//! partial traffic — but each line is flushed so diagnostics survive a
//! hard kill. Frontend lines arrive through the `log_line` command; the
//! selftest hooks read this file when reproducing app bugs.

use std::io::Write as _;

static LOG: std::sync::OnceLock<Option<std::sync::Mutex<std::io::BufWriter<std::fs::File>>>> =
    std::sync::OnceLock::new();

pub(crate) fn app_log(msg: &str) {
    let log = LOG.get_or_init(|| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("/tmp/hinata-app.log")
            .ok()
            .map(|f| std::sync::Mutex::new(std::io::BufWriter::new(f)))
    });
    if let Some(f) = log.as_ref() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let mut f = f.lock().unwrap();
        let _ = writeln!(f, "[{now}] {msg}");
        let _ = f.flush();
    }
}
