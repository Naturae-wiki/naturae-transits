//! Computer names.

use crate::MAX_LABEL_CHARS;

/// Name used when nothing usable is left.
const DEFAULT_LABEL: &str = "Computer";

/// A computer name made safe to store and show: control characters and the
/// bidirectional controls U+202A-U+202E, U+2066-U+2069, U+200E and U+200F
/// removed, trimmed, at most [`MAX_LABEL_CHARS`] characters, and
/// `"Computer"` if nothing is left.
pub fn clean_label(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(
                    c,
                    '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}'
                )
        })
        .collect();
    let cut: String = cleaned.trim().chars().take(MAX_LABEL_CHARS).collect();
    let label = cut.trim_end();
    if label.is_empty() {
        DEFAULT_LABEL.to_string()
    } else {
        label.to_string()
    }
}
