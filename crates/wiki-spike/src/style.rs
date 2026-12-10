//! Colours and fonts: the app's tokens (`naturae-app/src/style.rs`) and the
//! few the website's page styles add (`assets/css/pages.css`).

use iced::font::{Family, Weight};
use iced::{Color, Font};

use crate::flow::Metrics;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Night,
    Day,
}

#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    pub bg: Color,
    pub text: Color,
    pub strong: Color,
    pub soft: Color,
    pub muted: Color,
    pub accent: Color,
    pub card: Color,
    pub border: Color,
    pub rule: Color,
    /// Website only: the light panel under figures (dark ink in both themes).
    pub figure_bg: Color,
    /// Website only: the ground of code.
    pub code_bg: Color,
    /// Website only: links to pages not written yet.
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
    accent: hex(0xF2B66D),
    card: rgba(0xffffff, 0.04),
    border: rgba(0xffffff, 0.09),
    rule: rgba(0xe9eef6, 0.14),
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
    accent: hex(0x8C3B2E),
    card: rgba(0xffffff, 0.6),
    border: rgba(0x2b2724, 0.10),
    rule: rgba(0x2b2724, 0.16),
    figure_bg: hex(0xfffdf8),
    code_bg: rgba(0x2b2724, 0.06),
    missing: hex(0x8C3B2E),
};

impl Mode {
    pub fn tokens(self) -> &'static Tokens {
        match self {
            Mode::Night => &NIGHT,
            Mode::Day => &DAY,
        }
    }
}

/// The app's font files, shared, not copied.
pub const FONT_FILES: [&[u8]; 4] = [
    include_bytes!("../../naturae-app/assets/fonts/Newsreader16pt-Regular.ttf"),
    include_bytes!("../../naturae-app/assets/fonts/HankenGrotesk-Regular.ttf"),
    include_bytes!("../../naturae-app/assets/fonts/HankenGrotesk-Medium.ttf"),
    include_bytes!("../../naturae-app/assets/fonts/JetBrainsMono-Regular.ttf"),
];

pub const SERIF: Font = Font::with_name("Newsreader 16pt");
pub const SANS: Font = Font::with_name("Hanken Grotesk");
/// The app bundles no bold cut: `<strong>` is set in Medium.
pub const SANS_MEDIUM: Font = Font {
    family: Family::Name("Hanken Grotesk"),
    weight: Weight::Medium,
    ..Font::DEFAULT
};
pub const MONO: Font = Font::with_name("JetBrains Mono");

/// `hhea` ascent and descent of the faces, in em, for setting words and
/// formulas on one baseline.
pub const SANS_METRICS: Metrics = Metrics {
    ascent: 1.0,
    descent: 0.303,
};
pub const SERIF_METRICS: Metrics = Metrics {
    ascent: 0.735,
    descent: 0.265,
};
pub const MONO_METRICS: Metrics = Metrics {
    ascent: 1.02,
    descent: 0.30,
};
