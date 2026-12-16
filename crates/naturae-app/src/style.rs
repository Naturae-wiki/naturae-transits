//! Colours and fonts. The colour values are the `.night` and `.day` tokens
//! of the HTML mockup (docs/design/mockups/build.py), one for one.

use iced::font::{Family, Weight};
use iced::{Color, Font};

/// Which of the two palettes is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Night,
    Day,
}

/// The colour tokens of one palette. Names follow the CSS variables.
#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    pub bg: Color,
    pub text: Color,
    pub strong: Color,
    pub soft: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub blue: Color,
    pub card: Color,
    pub border: Color,
    pub rule: Color,
    pub btn: Color,
    pub btnt: Color,
    pub dot: Color,
    pub pill: Color,
    /// From the website's page styles (`pages.css`), for the reader: the
    /// light panel under a figure (figures are dark ink in both palettes),
    pub figure_bg: Color,
    /// the ground of code,
    pub code_bg: Color,
    /// and a link to a page not written yet. A formula that could not be
    /// typeset is shown as its source in this colour too.
    pub missing: Color,
    /// The "working" dot and its soft ring. The dot is a marker, never the
    /// only sign of the state: the word stands beside it.
    pub live: Color,
    pub live_ring: Color,
}

const fn hex(rgb: u32) -> Color {
    rgba(rgb, 1.0)
}

const fn rgba(rgb: u32, a: f32) -> Color {
    Color::from_rgba(
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
        a,
    )
}

pub const NIGHT: Tokens = Tokens {
    bg: hex(0x0a1626),
    text: hex(0xe9eef6),
    strong: hex(0xf3f6fb),
    soft: hex(0xaebdd3),
    muted: hex(0x9fb0c8),
    faint: hex(0x8fa3c2),
    accent: hex(0xF2B66D),
    blue: hex(0x5AA9FF),
    card: rgba(0xffffff, 0.04),
    border: rgba(0xffffff, 0.09),
    rule: rgba(0xe9eef6, 0.14),
    btn: hex(0xf8f4ec),
    btnt: hex(0x2b2724),
    dot: hex(0xc8d6ec),
    pill: rgba(0xffffff, 0.07),
    figure_bg: hex(0xf4f1ea),
    code_bg: rgba(0xffffff, 0.06),
    missing: hex(0xe9a9a0),
    live: hex(0x58d68d),
    live_ring: rgba(0x58d68d, 0.18),
};

pub const DAY: Tokens = Tokens {
    bg: hex(0xf8f4ec),
    text: hex(0x2b2724),
    strong: hex(0x2b2724),
    soft: hex(0x5d564f),
    muted: hex(0x6f675e),
    // The mockup's #8a8178 is 3.49:1 on the day ground: too little for the
    // small text it is used for (times, axis labels).
    faint: hex(0x756c63),
    accent: hex(0x8C3B2E),
    blue: hex(0x1D6FD8),
    card: rgba(0xffffff, 0.6),
    border: rgba(0x2b2724, 0.10),
    rule: rgba(0x2b2724, 0.16),
    btn: hex(0x2b2724),
    btnt: hex(0xf8f4ec),
    dot: hex(0x5d564f),
    pill: rgba(0x2b2724, 0.06),
    figure_bg: hex(0xfffdf8),
    code_bg: rgba(0x2b2724, 0.06),
    // Not the accent (the mockup's #8C3B2E is both): a link to a page not
    // written yet is told from a link by its colour as by its dashes.
    missing: hex(0x6e4a7e),
    // The night's green is 1.68:1 on the day ground.
    live: hex(0x23945a),
    live_ring: rgba(0x23945a, 0.18),
};

/// The ring around the "now" step dot (the mockup uses the night accent).
pub const NOW_RING: Color = rgba(0xF2B66D, 0.20);
/// The two ends of the account avatar gradient.
pub const AVATAR_FROM: Color = hex(0xF2B66D);
pub const AVATAR_TO: Color = hex(0x8C3B2E);

impl Mode {
    pub fn tokens(self) -> &'static Tokens {
        match self {
            Mode::Night => &NIGHT,
            Mode::Day => &DAY,
        }
    }
}

/// Font files, bundled in the binary.
pub const FONT_FILES: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/Newsreader16pt-Regular.ttf"),
    include_bytes!("../assets/fonts/HankenGrotesk-Regular.ttf"),
    include_bytes!("../assets/fonts/HankenGrotesk-Medium.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
];

/// Newsreader, optical size 16 pt. The mockup uses the variable font with
/// automatic optical size; iced cannot set font axes, so one static cut is
/// used for every size. At 40 px the 16 pt cut matches the mockup's widths;
/// the 72 pt cut came out about 7 % wider and taller.
pub const SERIF: Font = Font::with_name("Newsreader 16pt");
/// Hanken Grotesk, the text face.
pub const SANS: Font = Font::with_name("Hanken Grotesk");
pub const SANS_MEDIUM: Font = Font {
    family: Family::Name("Hanken Grotesk"),
    weight: Weight::Medium,
    ..Font::DEFAULT
};
/// JetBrains Mono, for small upper-case labels and axis text.
pub const MONO: Font = Font::with_name("JetBrains Mono");

/// `over` painted on `ground` (which is opaque).
pub fn painted(over: Color, ground: Color) -> Color {
    let mix = |o: f32, g: f32| o * over.a + g * (1.0 - over.a);
    Color::from_rgb(
        mix(over.r, ground.r),
        mix(over.g, ground.g),
        mix(over.b, ground.b),
    )
}

/// The WCAG 2 contrast ratio of two opaque colours, from 1 to 21.
pub fn contrast(a: Color, b: Color) -> f32 {
    fn luminance(c: Color) -> f32 {
        let lin = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    }
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Small text needs 4.5:1 (WCAG AA); large text and markers 3:1.
    const SMALL: f32 = 4.5;
    const MARKER: f32 = 3.0;

    #[test]
    fn contrast_is_the_wcag_ratio() {
        assert!((contrast(Color::WHITE, Color::BLACK) - 21.0).abs() < 0.01);
        assert!((contrast(Color::WHITE, Color::WHITE) - 1.0).abs() < 0.001);
        // The value the plan measured for the mockup's day `faint`.
        let was = contrast(hex(0x8a8178), DAY.bg);
        assert!((was - 3.49).abs() < 0.01, "{was}");
    }

    #[test]
    fn text_tokens_meet_aa() {
        for (name, t) in [("night", &NIGHT), ("day", &DAY)] {
            let card = painted(t.card, t.bg);
            let pill = painted(t.pill, t.bg);
            let code = painted(t.code_bg, t.bg);
            // Every text colour, on the grounds the views put it on: the
            // window, a card; the chips' and the code's grounds for the
            // colours written on them.
            let mut pairs = Vec::new();
            for (token, colour) in [
                ("text", t.text),
                ("strong", t.strong),
                ("soft", t.soft),
                ("muted", t.muted),
                ("faint", t.faint),
                ("accent", t.accent),
                ("missing", t.missing),
            ] {
                pairs.push((token, "bg", colour, t.bg, SMALL));
                pairs.push((token, "card", colour, card, SMALL));
            }
            for (token, colour) in [("text", t.text), ("strong", t.strong), ("soft", t.soft)] {
                pairs.push((token, "pill", colour, pill, SMALL));
            }
            for (token, colour) in [
                ("text", t.text),
                ("accent", t.accent),
                ("missing", t.missing),
            ] {
                pairs.push((token, "code", colour, code, SMALL));
            }
            pairs.push(("btnt", "btn", t.btnt, t.btn, SMALL));
            // Markers: dots, the lines of the chart, a field's border.
            for (token, colour) in [("dot", t.dot), ("live", t.live), ("blue", t.blue)] {
                pairs.push((token, "bg", colour, t.bg, MARKER));
                pairs.push((token, "card", colour, card, MARKER));
            }
            for (token, ground, colour, on, least) in pairs {
                let ratio = contrast(colour, on);
                assert!(
                    ratio >= least,
                    "{name}: {token} on {ground} is {ratio:.2}:1, below {least}:1"
                );
            }
        }
    }

    #[test]
    fn a_missing_link_is_not_the_colour_of_a_link() {
        for t in [&NIGHT, &DAY] {
            assert_ne!(t.missing.into_rgba8(), t.accent.into_rgba8());
        }
    }
}
