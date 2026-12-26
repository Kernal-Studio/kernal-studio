//! Log of the crashes, `crash.log` next to `c64.toml` (decision 0050): the message of a crash
//! is lost when the IDE does not run in a terminal, always so on Windows.

use std::backtrace::Backtrace;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Beyond this size, the log starts afresh.
const MAX_SIZE: u64 = 256 * 1024;
/// First line of each report.
const HEADER: &str = "==== Kernal Studio ";

/// The crash of any thread is written to the log, and still to the terminal.
pub fn install(log: Option<PathBuf>) {
    let Some(log) = log else {
        return;
    };
    let former = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        former(info);
        if let Err(e) = append(&log, &report(info)) {
            eprintln!("{}: {e}", log.display());
        } else {
            eprintln!("Crash report written to {}", log.display());
        }
    }));
}

fn report(info: &PanicHookInfo) -> String {
    let thread = std::thread::current();
    format!(
        "{HEADER}{} ({} {}), {}\n{info}\nthread: {}\n{}\n",
        crate::version::text(),
        std::env::consts::OS,
        std::env::consts::ARCH,
        utc(SystemTime::now()),
        thread.name().unwrap_or("?"),
        Backtrace::force_capture(),
    )
}

fn append(log: &Path, report: &str) -> std::io::Result<()> {
    if let Some(dir) = log.parent() {
        fs::create_dir_all(dir)?;
    }
    let full = fs::metadata(log).is_ok_and(|m| m.len() > MAX_SIZE);
    let mut file = OpenOptions::new()
        .create(true)
        .append(!full)
        .write(true)
        .truncate(full)
        .open(log)?;
    file.write_all(report.as_bytes())?;
    file.sync_all()
}

/// Last report of the log.
pub fn last(log: &Path) -> Option<String> {
    let bytes = fs::read(log).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    text.rfind(HEADER).map(|at| text[at..].to_owned())
}

/// `2026-12-26 14:05 UTC`.
fn utc(time: SystemTime) -> String {
    let seconds = time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (mut days, minutes) = (seconds / 86400, seconds % 86400 / 60);
    let leap = |y: u64| y.is_multiple_of(4) && !y.is_multiple_of(100) || y.is_multiple_of(400);
    let mut year = 1970;
    while days >= 365 + u64::from(leap(year)) {
        days -= 365 + u64::from(leap(year));
        year += 1;
    }
    let february = 28 + u64::from(leap(year));
    let mut month = 1;
    for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30] {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    format!(
        "{year}-{month:02}-{:02} {:02}:{:02} UTC",
        days + 1,
        minutes / 60,
        minutes % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::TempDir;
    use std::time::Duration;

    #[test]
    fn dates() {
        for (seconds, text) in [
            (0, "1970-01-01 00:00 UTC"),
            (951_782_400, "2000-02-29 00:00 UTC"),
            (1_735_689_599, "2024-12-31 23:59 UTC"),
            (1_798_293_900, "2026-12-26 14:05 UTC"),
        ] {
            assert_eq!(utc(UNIX_EPOCH + Duration::from_secs(seconds)), text);
        }
    }

    #[test]
    fn the_log_grows_up_to_a_limit() {
        let tmp = TempDir::new();
        let log = tmp.0.join("new").join("crash.log");
        assert_eq!(last(&log), None);
        append(&log, &format!("{HEADER}1\nfirst\n")).unwrap();
        append(&log, &format!("{HEADER}2\nsecond\n")).unwrap();
        assert!(fs::read_to_string(&log).unwrap().contains("first"));
        assert_eq!(last(&log), Some(format!("{HEADER}2\nsecond\n")));
        append(&log, &"x".repeat(MAX_SIZE as usize)).unwrap();
        append(&log, &format!("{HEADER}3\n")).unwrap();
        assert_eq!(fs::read_to_string(&log).unwrap(), format!("{HEADER}3\n"));
    }
}
