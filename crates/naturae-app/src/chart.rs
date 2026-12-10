//! The two plots, drawn with iced's canvas. Sizes follow the SVG of the
//! mockup (`plot()` in build.py): same paddings, same y ranges, same marks.

use iced::alignment::Vertical;
use iced::widget::canvas::{self, Cache, Frame, Geometry, LineDash, Path, Stroke, Text, gradient};
use iced::widget::text::Alignment as TextAlign;
use iced::{Color, Pixels, Point, Rectangle, Renderer, Size, Theme, mouse};

use crate::data::Curve;
use crate::style::{MONO, Tokens};

/// Caches for the parts of the charts that do not move. They are cleared
/// when the palette changes.
#[derive(Default)]
pub struct Caches {
    pub back: Cache,
    pub front: Cache,
    pub fold: Cache,
}

impl Caches {
    pub fn clear(&self) {
        self.back.clear();
        self.front.clear();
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
    fn new(points: &[(f32, f32)], y0: f32, y1: f32, pad: Pad, size: Size) -> Self {
        let x0 = points.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
        let x1 = points.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
        Self {
            x0,
            x1,
            y0,
            y1,
            pad,
            size,
        }
    }
    fn x(&self, v: f32) -> f32 {
        self.pad.l
            + (v - self.x0) / (self.x1 - self.x0) * (self.size.width - self.pad.l - self.pad.r)
    }
    fn y(&self, v: f32) -> f32 {
        self.pad.t
            + (1.0 - (v - self.y0) / (self.y1 - self.y0))
                * (self.size.height - self.pad.t - self.pad.b)
    }
    fn top(&self) -> f32 {
        self.pad.t
    }
    fn bottom(&self) -> f32 {
        self.size.height - self.pad.b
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

/// The big chart: the whole sector, the dips, the scan line.
pub struct LightChart<'a> {
    pub curve: &'a Curve,
    pub tokens: &'a Tokens,
    pub caches: &'a Caches,
    /// Position of the scan line, 0 to 1 across the plot.
    pub scan: f32,
}

const FULL_Y: (f32, f32) = (-350.0, 210.0);

impl LightChart<'_> {
    fn scale(&self, size: Size) -> Scale {
        let pad = Pad {
            l: 6.0,
            r: 6.0,
            t: 14.0,
            b: 24.0,
        };
        Scale::new(&self.curve.full, FULL_Y.0, FULL_Y.1, pad, size)
    }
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
        let s = self.scale(bounds.size());

        // Behind: the two reference lines, their labels and the dip marks.
        let back = self.caches.back.draw(renderer, bounds.size(), |frame| {
            let (l, r) = (s.pad.l, s.size.width - s.pad.r);
            let y0 = crisp(s.y(0.0));
            frame.stroke(
                &Path::line(Point::new(l, y0), Point::new(r, y0)),
                Stroke::default().with_color(t.rule).with_width(1.0),
            );
            let y2 = crisp(s.y(-200.0));
            frame.stroke(
                &Path::line(Point::new(l, y2), Point::new(r, y2)),
                Stroke {
                    line_dash: LineDash {
                        segments: &[2.0, 5.0],
                        offset: 0,
                    },
                    ..Stroke::default().with_color(t.rule).with_width(1.0)
                },
            );
            // SVG puts text on its baseline; iced places the bottom of the
            // line box, so the labels move down by about a quarter of the size.
            label(
                frame,
                "usual brightness",
                Point::new(l + 2.0, y0 - 34.0 + 3.0),
                t.faint,
                TextAlign::Left,
            );
            label(
                frame,
                "-0.02 %",
                Point::new(l + 2.0, y2 + 14.0 + 3.0),
                t.faint,
                TextAlign::Left,
            );

            let mark = Color {
                a: 0.35,
                ..t.accent
            };
            for &d in &self.curve.transits {
                let x = crisp(s.x(d));
                frame.stroke(
                    &Path::line(Point::new(x, s.top()), Point::new(x, s.bottom())),
                    Stroke::default().with_color(mark).with_width(1.0),
                );
                let tri = Path::new(|p| {
                    p.move_to(Point::new(x - 5.0, s.top() - 2.0));
                    p.line_to(Point::new(x + 5.0, s.top() - 2.0));
                    p.line_to(Point::new(x, s.top() + 5.0));
                    p.close();
                });
                frame.fill(&tri, t.accent);
            }
        });

        // The scan line and its fading band; redrawn on every frame.
        let mut frame = Frame::new(renderer, bounds.size());
        let sx = crisp(s.pad.l + self.scan * (s.size.width - s.pad.l - s.pad.r));
        let band = 150.0;
        let fade = gradient::Linear::new(Point::new(sx - band, 0.0), Point::new(sx, 0.0))
            .add_stop(0.0, Color { a: 0.0, ..t.blue })
            .add_stop(1.0, Color { a: 0.16, ..t.blue });
        frame.fill_rectangle(
            Point::new(sx - band, s.top()),
            Size::new(band, s.bottom() - s.top()),
            fade,
        );
        frame.stroke(
            &Path::line(Point::new(sx, s.top()), Point::new(sx, s.bottom())),
            Stroke::default().with_color(t.blue).with_width(1.0),
        );
        let scan = frame.into_geometry();

        // In front: the measurements and the day labels.
        let front = self.caches.front.draw(renderer, bounds.size(), |frame| {
            let dot = Color { a: 0.8, ..t.dot };
            for &(x, y) in &self.curve.full {
                frame.fill(&Path::circle(Point::new(s.x(x), s.y(y)), 1.7), dot);
            }
            let days = [0.0, 7.0, 14.0, 21.0, 27.0];
            for (i, d) in days.iter().enumerate() {
                let align = match i {
                    0 => TextAlign::Left,
                    4 => TextAlign::Right,
                    _ => TextAlign::Center,
                };
                let at = Point::new(s.x(*d), s.size.height - 5.0 + 3.0);
                label(frame, &format!("day {d}"), at, t.faint, align);
            }
        });

        vec![back, scan, front]
    }
}

/// The small chart in the "best match" card: all dips folded on one period.
pub struct FoldChart<'a> {
    pub curve: &'a Curve,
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
        let pad = Pad {
            l: 4.0,
            r: 4.0,
            t: 8.0,
            b: 8.0,
        };
        let s = Scale::new(&self.curve.fold, -340.0, 120.0, pad, bounds.size());
        let geometry = self.caches.fold.draw(renderer, bounds.size(), |frame| {
            let line = Path::new(|p| {
                for (i, &(x, y)) in self.curve.fold.iter().enumerate() {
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
            for &(x, y) in &self.curve.fold {
                frame.fill(&Path::circle(Point::new(s.x(x), s.y(y)), 1.3), dot);
            }
        });
        vec![geometry]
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
