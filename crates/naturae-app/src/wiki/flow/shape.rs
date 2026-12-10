//! Words, shaped: each word of a paragraph is one cosmic-text buffer, made
//! once for a text size and drawn as it is. The buffer says how wide the
//! word is and where its baseline lies, whatever font its letters came
//! from (a Greek letter the text face lacks comes from another font, with
//! another ascent), so every word can be set on the line's baseline
//! exactly.
//!
//! The words are shaped here, and not as iced paragraphs, for one reason:
//! emphasis. The app carries no italic file, and an iced font that asks for
//! italic gets the upright face unchanged. cosmic-text can slant the
//! upright outlines when it draws them (its `FAKE_ITALIC` flag, 14 degrees,
//! what a browser does without an italic face), and only a buffer made by
//! hand can carry that flag.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, RwLockWriteGuard};

use iced::Font;
use iced::advanced::graphics::text::{self as gtext, cosmic_text};

/// A word ready to draw.
#[derive(Debug, Clone)]
pub struct Shaped {
    pub buffer: Arc<cosmic_text::Buffer>,
    pub width: f32,
    /// From the top of the buffer down to the baseline of its letters.
    pub baseline: f32,
}

/// What is the same for every word of a font at a size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Facts {
    /// The font's own ascent and descent.
    pub ascent: f32,
    pub descent: f32,
    /// The width of a space.
    pub space: f32,
}

thread_local! {
    /// The facts found so far. The key holds the font system's version: a
    /// font loaded later makes every earlier answer stale.
    static FACTS: RefCell<HashMap<(Font, u32, gtext::Version), Facts>> =
        RefCell::new(HashMap::new());
}

/// Shapes words with the fonts the app loaded. Holds the font system while
/// it lives: make one, shape, and drop it.
pub struct Shaper {
    fonts: RwLockWriteGuard<'static, gtext::FontSystem>,
}

impl Shaper {
    /// Takes the font system for itself until it is dropped.
    pub fn lock() -> Self {
        Shaper {
            // A lock is poisoned only if drawing text panicked; the font
            // system itself is still whole.
            fonts: gtext::font_system()
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        }
    }

    /// One word (no line ends inside it) at `px`.
    pub fn shape(&mut self, text: &str, font: Font, slant: bool, px: f32) -> Shaped {
        let px = px.max(1.0);
        // The buffer's line is taller than any face's letters; where the
        // baseline falls in it is read back below.
        let metrics = cosmic_text::Metrics::new(px, px * 2.0);
        let mut buffer = cosmic_text::Buffer::new_empty(metrics);
        let fonts = self.fonts.raw();
        buffer.set_wrap(fonts, cosmic_text::Wrap::None);
        buffer.set_size(fonts, None, None);
        let mut attrs = gtext::to_attributes(font);
        if slant {
            attrs = attrs.cache_key_flags(cosmic_text::CacheKeyFlags::FAKE_ITALIC);
        }
        buffer.set_text(fonts, text, &attrs, cosmic_text::Shaping::Advanced, None);
        buffer.shape_until_scroll(fonts, false);
        let (width, baseline) = buffer
            .layout_runs()
            .next()
            .map_or((0.0, px), |run| (run.line_w, run.line_y));
        Shaped {
            buffer: Arc::new(buffer),
            width,
            baseline,
        }
    }

    /// The ascent, descent and space of a font at `px`.
    pub fn facts(&mut self, font: Font, px: f32) -> Facts {
        let px = px.max(1.0);
        let key = (font, px.to_bits(), self.fonts.version());
        if let Some(known) = FACTS.with_borrow(|f| f.get(&key).copied()) {
            return known;
        }
        let apart = self.shape("x x", font, false, px);
        let together = self.shape("xx", font, false, px);
        let line = apart
            .buffer
            .lines
            .first()
            .and_then(|l| l.layout_opt())
            .and_then(|l| l.first());
        let (ascent, descent) = line.map_or((px, px * 0.3), |l| (l.max_ascent, l.max_descent));
        let facts = Facts {
            ascent,
            descent,
            space: (apart.width - together.width).max(px * 0.2),
        };
        FACTS.with_borrow_mut(|f| {
            // Sizes are few (the text size and what derives from it); a
            // person dragging a size slider still must not grow this forever.
            if f.len() > 512 {
                f.clear();
            }
            f.insert(key, facts);
        });
        facts
    }
}

/// Loads the app's font files into the font system, for tests: a window
/// does this itself when it starts.
#[cfg(test)]
pub(crate) fn load_fonts() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let mut fonts = gtext::font_system().write().expect("font system");
        for file in crate::style::FONT_FILES {
            fonts.load_font(std::borrow::Cow::Borrowed(file));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style;

    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 0.01, "{a} is not {b}");
    }

    #[test]
    fn the_faces_are_the_files_the_app_carries() {
        load_fonts();
        let mut shaper = Shaper::lock();
        // Their ascents and descents, in em: the numbers the spike kept by
        // hand, read from the fonts.
        let sans = shaper.facts(style::SANS, 100.0);
        near(sans.ascent, 100.0);
        near(sans.descent, 30.3);
        let serif = shaper.facts(style::SERIF, 100.0);
        near(serif.ascent, 73.5);
        near(serif.descent, 26.5);
        let mono = shaper.facts(style::MONO, 100.0);
        near(mono.ascent, 102.0);
        near(mono.descent, 30.0);
        // A mono space is as wide as a letter.
        near(
            mono.space,
            shaper.shape("x", style::MONO, false, 100.0).width,
        );
        assert!(sans.space > 15.0 && sans.space < 40.0, "{}", sans.space);
        // Asked again, the same.
        assert_eq!(shaper.facts(style::SANS, 100.0), sans);
    }

    #[test]
    fn sizes_scale_with_the_text_size() {
        load_fonts();
        let mut shaper = Shaper::lock();
        let small = shaper.shape("Kepler", style::SANS, false, 18.0);
        let large = shaper.shape("Kepler", style::SANS, false, 27.0);
        near(large.width, small.width * 1.5);
        assert!(small.width > 30.0);
        // The baseline is where the font's ascent puts it in a line twice
        // the size: half the room left over, then the ascent.
        let facts = shaper.facts(style::SANS, 18.0);
        near(
            small.baseline,
            (36.0 - facts.ascent - facts.descent) / 2.0 + facts.ascent,
        );
    }

    #[test]
    fn the_medium_cut_is_wider_and_a_slant_changes_no_width() {
        load_fonts();
        let mut shaper = Shaper::lock();
        let regular = shaper.shape("Emphasis", style::SANS, false, 18.0);
        let medium = shaper.shape("Emphasis", style::SANS_MEDIUM, false, 18.0);
        let slanted = shaper.shape("Emphasis", style::SANS, true, 18.0);
        assert!(medium.width > regular.width);
        // The slant is put on when the letters are drawn: the line keeps
        // its breaks.
        assert_eq!(slanted.width, regular.width);
    }

    #[test]
    fn a_letter_the_face_lacks_keeps_the_word_on_its_baseline() {
        load_fonts();
        let mut shaper = Shaper::lock();
        // Hanken Grotesk has no Greek: the letter comes from a font of
        // this computer, with its own ascent. The baseline the buffer
        // reports is still the baseline of what is drawn.
        let word = shaper.shape("β-decay", style::SANS, false, 18.0);
        let run = word.buffer.layout_runs().next().expect("one line");
        assert_eq!(word.baseline, run.line_y);
        assert!(word.width > 0.0);
        // An empty word is no trouble.
        let empty = shaper.shape("", style::SANS, false, 18.0);
        assert_eq!(empty.width, 0.0);
    }
}
