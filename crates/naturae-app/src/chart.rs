//! The charts, drawn with iced's canvas: the light curve of one sector
//! with the marks of a finished report, the fold of the strongest signal,
//! and the small glyphs of the legend. Paddings, dots and marks follow the
//! SVG of the mockup (`plot()` in docs/design/mockups/build.py); the y
//! range follows the data instead of the mockup's fixed one.
//!
//! There is no scan line (D4): the search tries periods, it does not move
//! through time.

use iced::alignment::Vertical;
use iced::widget::canvas::{self, Cache, Frame, Geometry, LineDash, Path, Stroke, Text};
use iced::widget::text::Alignment as TextAlign;
use iced::{Color, Pixels, Point, Rectangle, Renderer, Size, Theme, mouse};

use crate::style::{MONO, Tokens};

/// What the big chart draws: one sector.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plot {
    /// (day since the sector's first measurement, change in ppm)
    pub bins: Vec<(f32, f32)>,
    /// Days from the first measurement to the last.
    pub span: f32,
    /// Days where the sector's periodic signal would dip (from the report).
    pub dips: Vec<f32>,
    /// Days of single dips not on that pattern (from the report).
    pub single: Vec<f32>,
    /// The dotted guide below the usual brightness.
    pub guide: Guide,
}

/// A dotted line at a depth, with its label.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Guide {
    /// Below zero, in ppm.
    pub ppm: f32,
    pub label: String,
}

impl Guide {
    /// At the depth of the sector's pattern (relative depth).
    pub fn depth(depth: f64) -> Self {
        Self {
            ppm: -(depth * 1e6) as f32,
            label: format!("-{}", crate::text::percent(depth)),
        }
    }

    /// Without a pattern: a round level (1, 2 or 5 times a power of ten
    /// ppm) a little above the lowest bins, so the scale can be read.
    pub fn level(bins: &[(f32, f32)]) -> Self {
        let low = bins.iter().map(|b| b.1).fold(0.0f32, f32::min);
        let target = (-low * 0.6).max(10.0);
        let power = 10f32.powf(target.log10().floor());
        let step = [5.0, 2.0, 1.0]
            .into_iter()
            .map(|m| m * power)
            .find(|v| *v <= target)
            .unwrap_or(power);
        Self {
            ppm: -step,
            // A round number of ppm is a short percentage: 200 -> 0.02.
            label: format!("-{} %", f64::from(step) / 1e4),
        }
    }
}

/// The y range of a chart: the data, zero and `extra`, with a margin.
pub fn y_range(values: impl IntoIterator<Item = f32>, extra: f32) -> (f32, f32) {
    let (mut lo, mut hi) = (extra.min(0.0), extra.max(0.0));
    for v in values.into_iter().filter(|v| v.is_finite()) {
        lo = lo.min(v);
        hi = hi.max(v);
    }
    let pad = ((hi - lo) * 0.12).max(10.0);
    (lo - pad, hi + pad)
}

/// The day labels: every week on a long sector, closer on a short one,
/// and the last whole day at the end.
pub fn day_ticks(span: f32) -> Vec<u32> {
    if span.is_nan() || span <= 0.0 {
        return vec![0];
    }
    let step = if span >= 14.0 {
        7
    } else if span >= 6.0 {
        2
    } else {
        1
    };
    let end = span.floor() as u32;
    let mut ticks: Vec<u32> = (0..=end).step_by(step).collect();
    if let Some(&last) = ticks.last()
        && last != end
    {
        // Too close to the end label: the end wins.
        if (end - last) as f32 <= step as f32 * 0.5 {
            ticks.pop();
        }
        ticks.push(end);
    }
    ticks
}

/// The cache of the big chart and of the fold. Cleared when the star, the
/// sector or the palette changes.
#[derive(Default)]
pub struct Caches {
    pub chart: Cache,
    pub fold: Cache,
}

impl Caches {
    pub fn clear(&self) {
        self.chart.clear();
        self.fold.clear();
    }
}

struct Pad {
    l: f32,
    r: f32,
    t: f32,
    b: f32,
}

/// Maps data values to points inside the canvas.
struct Scale {
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    pad: Pad,
    size: Size,
}

impl Scale {
    fn x(&self, v: f32) -> f32 {
        let w = (self.x1 - self.x0).max(f32::EPSILON);
        self.pad.l + (v - self.x0) / w * (self.size.width - self.pad.l - self.pad.r)
    }
    fn y(&self, v: f32) -> f32 {
        let h = (self.y1 - self.y0).max(f32::EPSILON);
        self.pad.t + (1.0 - (v - self.y0) / h) * (self.size.height - self.pad.t - self.pad.b)
    }
    fn top(&self) -> f32 {
        self.pad.t
    }
    fn bottom(&self) -> f32 {
        self.size.height - self.pad.b
    }
    fn left(&self) -> f32 {
        self.pad.l
    }
    fn right(&self) -> f32 {
        self.size.width - self.pad.r
    }
}

/// Puts a one-pixel line on whole logical pixels, so it stays sharp on a
/// Retina screen (two device pixels per logical pixel).
fn crisp(v: f32) -> f32 {
    v.round()
}

fn label(frame: &mut Frame, content: &str, at: Point, color: Color, align: TextAlign) {
    frame.fill_text(Text {
        content: content.to_string(),
        position: at,
        color,
        size: Pixels(10.0),
        font: MONO,
        align_x: align,
        align_y: Vertical::Bottom,
        ..Text::default()
    });
}

/// The card's colour as it shows over the page: what a label's backing
/// box is filled with, so the dots behind a label do not cross it.
fn card_colour(t: &Tokens) -> Color {
    let a = t.card.a;
    Color {
        r: t.bg.r * (1.0 - a) + t.card.r * a,
        g: t.bg.g * (1.0 - a) + t.card.g * a,
        b: t.bg.b * (1.0 - a) + t.card.b * a,
        a: 1.0,
    }
}

/// A label of the chart on a box of the card's colour, left-aligned at
/// `at` (the bottom of its line box).
fn boxed_label(frame: &mut Frame, content: &str, at: Point, t: &Tokens) {
    // JetBrains Mono at 10 px: 6 px a character.
    let width = content.chars().count() as f32 * 6.0 + 6.0;
    frame.fill_rectangle(
        Point::new(at.x - 3.0, at.y - 12.0),
        Size::new(width, 13.0),
        card_colour(t),
    );
    label(frame, content, at, t.faint, TextAlign::Left);
}

fn dotted(color: Color) -> Stroke<'static> {
    Stroke {
        line_dash: LineDash {
            segments: &[2.0, 5.0],
            offset: 0,
        },
        ..Stroke::default().with_color(color).with_width(1.0)
    }
}

fn triangle(x: f32, top: f32) -> Path {
    Path::new(|p| {
        p.move_to(Point::new(x - 5.0, top - 2.0));
        p.line_to(Point::new(x + 5.0, top - 2.0));
        p.line_to(Point::new(x, top + 5.0));
        p.close();
    })
}

/// The big chart: one sector, its usual brightness, a depth guide, and the
/// marks of the report.
pub struct LightChart<'a> {
    pub plot: Plot,
    pub tokens: &'a Tokens,
    pub caches: &'a Caches,
}

impl<Message> canvas::Program<Message> for LightChart<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let t = self.tokens;
        let plot = &self.plot;
        let (y0, y1) = y_range(plot.bins.iter().map(|b| b.1), plot.guide.ppm);
        let s = Scale {
            x0: 0.0,
            x1: plot.span.max(f32::EPSILON),
            y0,
            y1,
            pad: Pad {
                l: 6.0,
                r: 6.0,
                t: 14.0,
                b: 24.0,
            },
            size: bounds.size(),
        };
        let geometry = self.caches.chart.draw(renderer, bounds.size(), |frame| {
            // Behind: the usual brightness, the guide, their labels.
            let (l, r) = (s.left(), s.right());
            let zero = crisp(s.y(0.0));
            frame.stroke(
                &Path::line(Point::new(l, zero), Point::new(r, zero)),
                Stroke::default().with_color(t.rule).with_width(1.0),
            );
            let guide = crisp(s.y(plot.guide.ppm));
            frame.stroke(
                &Path::line(Point::new(l, guide), Point::new(r, guide)),
                dotted(t.rule),
            );
            // The marks of the report.
            let line = Color {
                a: 0.35,
                ..t.accent
            };
            for &d in &plot.dips {
                let x = crisp(s.x(d));
                frame.stroke(
                    &Path::line(Point::new(x, s.top()), Point::new(x, s.bottom())),
                    Stroke::default().with_color(line).with_width(1.0),
                );
                frame.fill(&triangle(x, s.top()), t.accent);
            }
            for &d in &plot.single {
                let x = crisp(s.x(d));
                frame.stroke(
                    &Path::line(Point::new(x, s.top() + 6.0), Point::new(x, s.bottom())),
                    dotted(t.blue),
                );
                frame.stroke(
                    &Path::circle(Point::new(x, s.top()), 4.0),
                    Stroke::default().with_color(t.blue).with_width(1.5),
                );
            }

            // In front: the measurements, the labels of the two lines (on
            // boxes, so dots do not cross them) and the day labels. SVG puts
            // text on its baseline; iced places the bottom of the line box,
            // so the labels move down by about a quarter of the size.
            let dot = Color { a: 0.8, ..t.dot };
            for &(x, y) in &plot.bins {
                frame.fill(&Path::circle(Point::new(s.x(x), s.y(y)), 1.7), dot);
            }
            boxed_label(
                frame,
                "usual brightness",
                Point::new(l + 12.0, zero - 6.0 + 3.0),
                t,
            );
            boxed_label(
                frame,
                &plot.guide.label,
                Point::new(l + 12.0, guide + 14.0 + 3.0),
                t,
            );
            let ticks = day_ticks(plot.span);
            let last = ticks.len().saturating_sub(1);
            for (i, d) in ticks.iter().enumerate() {
                let align = match i {
                    0 => TextAlign::Left,
                    i if i == last => TextAlign::Right,
                    _ => TextAlign::Center,
                };
                let x = if i == last && i > 0 {
                    s.right()
                } else {
                    s.x(*d as f32)
                };
                let at = Point::new(x, s.size.height - 5.0 + 3.0);
                label(frame, &format!("day {d}"), at, t.faint, align);
            }
        });
        vec![geometry]
    }
}

/// The small chart of the strongest signal: every dip folded on its period.
pub struct FoldChart<'a> {
    /// (hours from the dip's centre, change in ppm)
    pub points: Vec<(f32, f32)>,
    pub half_hours: f32,
    /// Depth of the signal, in ppm below zero.
    pub depth_ppm: f32,
    pub tokens: &'a Tokens,
    pub caches: &'a Caches,
}

impl<Message> canvas::Program<Message> for FoldChart<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let t = self.tokens;
        let (y0, y1) = y_range(self.points.iter().map(|p| p.1), -self.depth_ppm);
        let s = Scale {
            x0: -self.half_hours,
            x1: self.half_hours,
            y0,
            y1,
            pad: Pad {
                l: 4.0,
                r: 4.0,
                t: 6.0,
                b: 6.0,
            },
            size: bounds.size(),
        };
        let geometry = self.caches.fold.draw(renderer, bounds.size(), |frame| {
            let zero = crisp(s.y(0.0));
            frame.stroke(
                &Path::line(Point::new(s.left(), zero), Point::new(s.right(), zero)),
                Stroke::default().with_color(t.rule).with_width(1.0),
            );
            let line = Path::new(|p| {
                for (i, &(x, y)) in self.points.iter().enumerate() {
                    let pt = Point::new(s.x(x), s.y(y));
                    if i == 0 {
                        p.move_to(pt);
                    } else {
                        p.line_to(pt);
                    }
                }
            });
            frame.stroke(
                &line,
                Stroke {
                    line_join: canvas::LineJoin::Round,
                    ..Stroke::default().with_color(t.accent).with_width(1.6)
                },
            );
            let dot = Color { a: 0.55, ..t.dot };
            for &(x, y) in &self.points {
                frame.fill(&Path::circle(Point::new(s.x(x), s.y(y)), 1.3), dot);
            }
        });
        vec![geometry]
    }
}

/// The small glyphs of the chart's legend, drawn as the chart draws them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    /// The mark of a periodic signal's dip.
    Dip,
    /// The mark of a single dip.
    Single,
    /// The dotted depth guide.
    Guide,
}

/// A legend glyph in a 14 x 12 box.
pub struct GlyphMark<'a> {
    pub glyph: Glyph,
    pub tokens: &'a Tokens,
}

impl<Message> canvas::Program<Message> for GlyphMark<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let t = self.tokens;
        let mut frame = Frame::new(renderer, bounds.size());
        let (cx, cy) = (bounds.width / 2.0, bounds.height / 2.0);
        match self.glyph {
            Glyph::Dip => frame.fill(&triangle(cx, cy - 2.0), t.accent),
            Glyph::Single => frame.stroke(
                &Path::circle(Point::new(cx, cy), 4.0),
                Stroke::default().with_color(t.blue).with_width(1.5),
            ),
            Glyph::Guide => frame.stroke(
                &Path::line(
                    Point::new(0.0, crisp(cy)),
                    Point::new(bounds.width, crisp(cy)),
                ),
                dotted(t.soft),
            ),
        }
        vec![frame.into_geometry()]
    }
}

/// A short upper-case label in JetBrains Mono with the mockup's letter
/// spacing (0.14 em). iced text has no letter spacing, so each letter is
/// placed by hand on a small canvas.
pub struct Tracked {
    pub text: String,
    pub size: f32,
    pub color: Color,
}

/// JetBrains Mono advance is 600 units per 1000 em.
const MONO_ADVANCE: f32 = 0.6;
const TRACKING: f32 = 0.14;

impl Tracked {
    pub fn width(&self) -> f32 {
        let n = self.text.chars().count() as f32;
        (n * (MONO_ADVANCE + TRACKING) - TRACKING) * self.size
    }
    pub fn height(&self) -> f32 {
        self.size * 1.3
    }
}

impl<Message> canvas::Program<Message> for Tracked {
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
        let step = (MONO_ADVANCE + TRACKING) * self.size;
        for (i, c) in self.text.chars().enumerate() {
            frame.fill_text(Text {
                content: c.to_string(),
                position: Point::new(i as f32 * step, bounds.height / 2.0),
                color: self.color,
                size: Pixels(self.size),
                font: MONO,
                align_y: Vertical::Center,
                ..Text::default()
            });
        }
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_week_labels_end_on_the_last_day() {
        assert_eq!(day_ticks(27.88), vec![0, 7, 14, 21, 27]);
        assert_eq!(day_ticks(26.99), vec![0, 7, 14, 21, 26]);
        assert_eq!(day_ticks(22.5), vec![0, 7, 14, 22]);
        assert_eq!(day_ticks(12.5), vec![0, 2, 4, 6, 8, 10, 12]);
        assert_eq!(day_ticks(3.2), vec![0, 1, 2, 3]);
        assert_eq!(day_ticks(0.0), vec![0]);
    }

    #[test]
    fn the_range_holds_zero_the_data_and_the_guide() {
        let (lo, hi) = y_range([-250.0, 80.0], -248.0);
        assert!(lo < -250.0 && hi > 80.0);
        let (lo, hi) = y_range([10.0, 20.0], -300.0);
        assert!(lo < -300.0 && hi > 20.0);
        let (lo, hi) = y_range([], 0.0);
        assert!(lo < 0.0 && hi > 0.0);
    }

    #[test]
    fn the_guide_is_a_round_level_or_the_depth() {
        let g = Guide::level(&[(0.0, -130.0), (1.0, 40.0)]);
        assert_eq!(g.ppm, -50.0);
        assert_eq!(g.label, "-0.005 %");
        assert_eq!(Guide::level(&[(0.0, -400.0)]).label, "-0.02 %");
        let g = Guide::level(&[(0.0, -400.0)]);
        assert_eq!(g.ppm, -200.0);
        assert_eq!(Guide::level(&[]).ppm, -10.0);
        let d = Guide::depth(0.000248);
        assert!((d.ppm + 248.0).abs() < 1e-3);
        assert_eq!(d.label, "-0.0248 %");
    }
}
