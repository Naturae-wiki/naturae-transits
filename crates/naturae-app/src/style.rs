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
};

pub const DAY: Tokens = Tokens {
    bg: hex(0xf8f4ec),
    text: hex(0x2b2724),
    strong: hex(0x2b2724),
    soft: hex(0x5d564f),
    muted: hex(0x6f675e),
    faint: hex(0x8a8178),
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
    missing: hex(0x8C3B2E),
};

/// The green "working" dot and its soft ring (same in both palettes).
pub const LIVE: Color = hex(0x58d68d);
pub const LIVE_RING: Color = rgba(0x58d68d, 0.18);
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
