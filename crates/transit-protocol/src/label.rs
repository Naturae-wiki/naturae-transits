//! Computer names, and text from one party made safe to show to another.

use crate::MAX_LABEL_CHARS;

/// Name used when nothing usable is left.
const DEFAULT_LABEL: &str = "Computer";

/// Most combining marks kept after one base character.
pub const MAX_COMBINING_MARKS: usize = 3;

/// Characters that are invisible or reorder text: control characters, the
/// bidirectional controls (U+061C, U+200E, U+200F, U+202A-U+202E,
/// U+2066-U+2069), zero-width characters (U+200B-U+200D, U+2060-U+2064,
/// U+FEFF), the line and paragraph separators U+2028 and U+2029, tag
/// characters U+E0000-U+E007F and the Hangul fillers U+115F, U+1160, U+3164
/// and U+FFA0.
pub(crate) fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061C}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{2069}'
                | '\u{3164}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{E0000}'..='\u{E007F}'
        )
}

/// Combining marks of the blocks used to stack marks on a letter: Combining
/// Diacritical Marks (and their Extended and Supplement blocks), the
/// Cyrillic combining marks, the marks for symbols and the half marks.
pub(crate) fn is_combining(c: char) -> bool {
    matches!(
        c,
        '\u{0300}'..='\u{036F}'
            | '\u{0483}'..='\u{0489}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}

/// Whether `text` holds a character [`visible_text`] would remove or a run
/// of more than [`MAX_COMBINING_MARKS`] combining marks.
pub(crate) fn has_hidden(text: &str) -> bool {
    visible_text(text) != text
}

/// `raw` without the characters of [`is_hidden`] and with at most
/// [`MAX_COMBINING_MARKS`] combining marks in a row.
pub fn visible_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut marks = 0;
    for c in raw.chars().filter(|&c| !is_hidden(c)) {
        if is_combining(c) {
            marks += 1;
            if marks > MAX_COMBINING_MARKS {
                continue;
            }
        } else {
            marks = 0;
        }
        out.push(c);
    }
    out
}

/// A computer name made safe to store and show: [`visible_text`], trimmed,
/// at most [`MAX_LABEL_CHARS`] characters, and `"Computer"` if nothing
/// visible is left.
pub fn clean_label(raw: &str) -> String {
    let cleaned = visible_text(raw);
    let cut: String = cleaned.trim().chars().take(MAX_LABEL_CHARS).collect();
    let label = cut.trim_end();
    if label.chars().all(|c| c.is_whitespace() || is_combining(c)) {
        DEFAULT_LABEL.to_string()
    } else {
        label.to_string()
    }
}
