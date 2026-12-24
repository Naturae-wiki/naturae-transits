//! `usage.json`: the bytes downloaded today (UTC day), shared by every run
//! of the app, so the screen and the background job keep one budget.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// `YYYY-MM-DD`, UTC.
    pub day: String,
    pub bytes: u64,
}

fn day_now() -> String {
    let date = time::OffsetDateTime::now_utc().date();
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    )
}

/// Today's count; zero when the file is missing, unreadable or of another day.
pub fn today(path: &Path) -> Usage {
    today_on(path, &day_now())
}

fn today_on(path: &Path, day: &str) -> Usage {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Usage>(&bytes).ok())
        .filter(|usage| usage.day == day)
        .unwrap_or_else(|| Usage {
            day: day.to_string(),
            bytes: 0,
        })
}

/// Adds `bytes` to today's count and gives the new count. A failure to
/// write is ignored: the budget is a courtesy, not a guarantee.
pub fn add(path: &Path, bytes: u64) -> u64 {
    add_on(path, bytes, &day_now())
}

fn add_on(path: &Path, bytes: u64, day: &str) -> u64 {
    let mut usage = today_on(path, day);
    usage.bytes = usage.bytes.saturating_add(bytes);
    if let (Some(dir), Some(name), Ok(json)) = (
        path.parent(),
        path.file_name().and_then(|n| n.to_str()),
        serde_json::to_vec(&usage),
    ) {
        let _ = naturae_client::work::write_atomic(dir, name, &json);
    }
    usage.bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_add_up_within_a_day_and_start_again_the_next() {
        let dir = std::env::temp_dir().join(format!("naturae-usage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("usage.json");
        let _ = std::fs::remove_file(&path);
        assert_eq!(today_on(&path, "2026-12-22").bytes, 0);
        assert_eq!(add_on(&path, 2_000_000, "2026-12-22"), 2_000_000);
        assert_eq!(add_on(&path, 500, "2026-12-22"), 2_000_500);
        assert_eq!(today_on(&path, "2026-12-22").bytes, 2_000_500);
        assert_eq!(today_on(&path, "2026-12-23").bytes, 0);
        assert_eq!(add_on(&path, 7, "2026-12-23"), 7);
        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(today_on(&path, "2026-12-23").bytes, 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_day_is_an_iso_date() {
        let day = day_now();
        assert_eq!(day.len(), 10);
        assert_eq!(&day[4..5], "-");
    }
}
