//! The small star beside each star of My stars: its size and glow follow
//! how bright TESS sees the star (its TESS magnitude), its colour the
//! star's temperature. Both come from the primary header of the
//! downloaded light-curve file (`TESSMAG`, `TEFF`), which the SPOC
//! pipeline copies from the TESS Input Catalog. Display only: nothing
//! here reaches the report.

use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke};
use iced::{Color, Element, Length, Point, Rectangle, Renderer, Theme, mouse};
use serde::{Deserialize, Serialize};

use crate::style::Tokens;

/// The icon's side, in points.
pub const SIZE: f32 = 40.0;

/// Magnitude drawn at full strength; brighter stars are drawn the same.
const BRIGHT: f32 = 5.0;
/// Magnitude drawn at the smallest size; fainter stars are drawn the same.
const FAINT: f32 = 14.0;
/// Rings of the glow: enough that it fades without steps.
const GLOW_RINGS: usize = 10;

/// How the star looks: what the file's header said.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Look {
    /// TESS magnitude: smaller is brighter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tmag: Option<f32>,
    /// Effective temperature, kelvin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub teff: Option<f32>,
}

impl Look {
    /// Whether the header gave anything.
    pub fn is_known(&self) -> bool {
        self.tmag.is_some() || self.teff.is_some()
    }

    /// From 0 (faint) to 1 (bright); `None` without a magnitude.
    pub fn strength(&self) -> Option<f32> {
        self.tmag
            .map(|m| ((FAINT - m) / (FAINT - BRIGHT)).clamp(0.0, 1.0))
    }
}

/// `TESSMAG` and `TEFF` of a FITS file's primary header. A value that is
/// missing, blank or out of any real star's range is left out.
pub fn look_of(bytes: &[u8]) -> Look {
    let mut look = Look::default();
    if !bytes.starts_with(b"SIMPLE  =") {
        return look;
    }
    // A primary header of a SPOC file is a few blocks; 40 blocks is far
    // more than any has, and keeps a broken file from being read to its end.
    for card in bytes.as_chunks::<80>().0.iter().take(36 * 40) {
        let key = &card[..8];
        if key == b"END     " {
            break;
        }
        let value = || number(card);
        match key {
            b"TESSMAG " => look.tmag = value().filter(|m| (-2.0..=25.0).contains(m)),
            b"TEFF    " => look.teff = value().filter(|t| (1_000.0..=60_000.0).contains(t)),
            _ => {}
        }
    }
    look
}

/// The number of a `KEY     = value / comment` card.
fn number(card: &[u8]) -> Option<f32> {
    if card.get(8..10)? != b"= " {
        return None;
    }
    let text = std::str::from_utf8(&card[10..]).ok()?;
    let value = text.split('/').next()?.trim();
    value.parse::<f32>().ok().filter(|v| v.is_finite())
}

/// Star colours by temperature (kelvin, sRGB 0–255): close to what a
/// black body of that temperature looks like, a little toward white so
/// the list stays calm.
const COLOURS: [(f32, [f32; 3]); 7] = [
    (3_000.0, [255.0, 168.0, 108.0]),
    (4_000.0, [255.0, 198.0, 142.0]),
    (5_000.0, [255.0, 226.0, 186.0]),
    (5_800.0, [255.0, 242.0, 222.0]),
    (6_600.0, [248.0, 247.0, 255.0]),
    (8_000.0, [216.0, 228.0, 255.0]),
    (11_000.0, [188.0, 208.0, 255.0]),
];

/// The colour of a star of temperature `teff`.
pub fn colour(teff: f32) -> Color {
    let rgb = |c: [f32; 3]| Color::from_rgb(c[0] / 255.0, c[1] / 255.0, c[2] / 255.0);
    let (first, last) = (COLOURS[0], COLOURS[COLOURS.len() - 1]);
    if teff <= first.0 {
        return rgb(first.1);
    }
    if teff >= last.0 {
        return rgb(last.1);
    }
    let i = COLOURS.iter().position(|(t, _)| *t > teff).unwrap_or(1);
    let ((t0, c0), (t1, c1)) = (COLOURS[i - 1], COLOURS[i]);
    let f = (teff - t0) / (t1 - t0);
    rgb([0, 1, 2].map(|k| c0[k] + (c1[k] - c0[k]) * f))
}

/// The icon of a star; `None` (a star searched before the app kept this)
/// gives a plain small dot.
pub fn icon<'a, Message: 'a>(look: Option<Look>, t: &'static Tokens) -> Element<'a, Message> {
    canvas::Canvas::new(Icon { look, t })
        .width(Length::Fixed(SIZE))
        .height(Length::Fixed(SIZE))
        .into()
}

struct Icon {
    look: Option<Look>,
    t: &'static Tokens,
}

/// Whether the palette is a dark one.
fn dark(t: &Tokens) -> bool {
    0.2126 * t.bg.r + 0.7152 * t.bg.g + 0.0722 * t.bg.b < 0.5
}

/// `a` moved toward `b` by `f`.
fn mix(a: Color, b: Color, f: f32) -> Color {
    Color::from_rgb(
        a.r + (b.r - a.r) * f,
        a.g + (b.g - a.g) * f,
        a.b + (b.b - a.b) * f,
    )
}

impl<Message> canvas::Program<Message> for Icon {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let c = Point::new(bounds.width / 2.0, bounds.height / 2.0);
        let Some(look) = self.look.filter(Look::is_known) else {
            frame.fill(&Path::circle(c, 2.5), self.t.faint);
            return vec![frame.into_geometry()];
        };
        let k = look.strength().unwrap_or(0.35);
        let hue = look.teff.map_or(self.t.strong, colour);
        // On the light palette a pale star would vanish: its glow and rays
        // are drawn deeper, toward the text colour, and its centre keeps
        // its own colour inside a thin ring.
        let day = !dark(self.t);
        let halo = if day {
            mix(hue, self.t.strong, 0.45)
        } else {
            hue
        };
        // Every part grows with `k` without a threshold, so two stars of
        // nearly the same brightness look nearly the same.
        let core = 2.2 + 4.6 * k;
        let glow = core + 2.0 + 9.0 * k;
        // The glow: rings from the edge inward, each faint, so together
        // they fade smoothly from the centre out.
        for i in 0..GLOW_RINGS {
            let f = i as f32 / GLOW_RINGS as f32;
            let r = glow - (glow - core) * f;
            frame.fill(
                &Path::circle(c, r),
                Color {
                    a: 0.025 + 0.045 * k,
                    ..halo
                },
            );
        }
        // Four tapering rays, from barely past the centre (a faint star)
        // to well out (a bright one).
        let ray = core + 1.0 + 12.0 * k;
        let w = 0.7 + 0.6 * k;
        let rays = Path::new(|p| {
            p.move_to(Point::new(c.x, c.y - ray));
            p.line_to(Point::new(c.x + w, c.y - w));
            p.line_to(Point::new(c.x + ray, c.y));
            p.line_to(Point::new(c.x + w, c.y + w));
            p.line_to(Point::new(c.x, c.y + ray));
            p.line_to(Point::new(c.x - w, c.y + w));
            p.line_to(Point::new(c.x - ray, c.y));
            p.line_to(Point::new(c.x - w, c.y - w));
            p.close();
        });
        frame.fill(
            &rays,
            Color {
                a: 0.15 + 0.6 * k,
                ..halo
            },
        );
        frame.fill(&Path::circle(c, core), hue);
        if day {
            frame.stroke(
                &Path::circle(c, core),
                Stroke::default().with_width(0.8).with_color(self.t.muted),
            );
        }
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(cards: &[&str]) -> Vec<u8> {
        let mut v = Vec::new();
        for c in cards {
            v.extend(format!("{c:<80}").bytes());
        }
        v.extend(format!("{:<80}", "END").bytes());
        v
    }

    #[test]
    fn reads_magnitude_and_temperature() {
        let h = header(&[
            "SIMPLE  =                    T / conforms to FITS standards",
            "TESSMAG =            9.4210000 / [mag] TESS magnitude",
            "TEFF    =               5712.0 / [K] Effective temperature",
        ]);
        assert_eq!(
            look_of(&h),
            Look {
                tmag: Some(9.421),
                teff: Some(5712.0)
            }
        );
    }

    #[test]
    fn a_blank_or_absurd_value_is_left_out() {
        let h = header(&[
            "SIMPLE  =                    T",
            "TESSMAG =                  99. / out of range",
            "TEFF    =                      / blank in the catalog",
        ]);
        assert_eq!(look_of(&h), Look::default());
        assert!(!look_of(b"not a fits file").is_known());
    }

    #[test]
    fn nothing_after_end_is_read() {
        let mut h = header(&["SIMPLE  =                    T"]);
        h.extend(format!("{:<80}", "TESSMAG =                  8.0").bytes());
        assert_eq!(look_of(&h).tmag, None);
    }

    #[test]
    fn brighter_is_stronger() {
        let s = |m| {
            Look {
                tmag: Some(m),
                teff: None,
            }
            .strength()
            .unwrap()
        };
        assert_eq!(s(5.0), 1.0);
        assert_eq!(s(14.0), 0.0);
        assert!(s(8.0) > s(10.0));
        assert_eq!(Look::default().strength(), None);
        // No step anywhere in between: a tenth of a magnitude moves it
        // by little.
        for m in 50..140 {
            let m = m as f32 / 10.0;
            assert!((s(m) - s(m + 0.1)).abs() < 0.02, "{m}");
        }
    }

    #[test]
    fn cool_stars_are_red_and_hot_ones_blue() {
        let cool = colour(3_200.0);
        let sun = colour(5_800.0);
        let hot = colour(15_000.0);
        assert!(cool.r > cool.b);
        assert!(hot.b > hot.r);
        assert!(sun.g > cool.g);
    }
}
