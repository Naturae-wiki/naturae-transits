//! A paragraph of words and formulas, set on one baseline.
//!
//! iced 0.14's `rich_text` takes text spans only: it cannot hold a picture
//! inside a line. This widget lays out words (each one an iced text
//! paragraph, measured once and kept in the widget state) and formulas (SVG
//! drawn by iced's `svg` renderer) itself: greedy line breaking at spaces,
//! every line on a common baseline, lines made taller where a formula needs
//! it. Links and formulas react to clicks; nothing can be selected (iced 0.14
//! has no selection for static text).

use std::hash::{Hash, Hasher};

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::svg::{self as asvg, Svg};
use iced::advanced::text::{self, Paragraph as _, Text};
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{Clipboard, Shell, mouse};
use iced::alignment;
use iced::{Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Size};

use crate::math::Formula;

/// Ascent and descent of a text face, in em (the font's `hhea` values).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub ascent: f32,
    pub descent: f32,
}

pub enum Piece<'a> {
    Word {
        text: String,
        font: Font,
        metrics: Metrics,
        /// Size relative to the flow's size (inline code is smaller).
        scale: f32,
        color: Color,
        link: Option<String>,
        underline: bool,
        space_before: bool,
    },
    Math {
        formula: &'a Formula,
        tex: &'a str,
        space_before: bool,
    },
    /// A line break (`<br>`).
    Break,
}

impl Piece<'_> {
    fn space_before(&self) -> bool {
        match self {
            Piece::Word { space_before, .. } | Piece::Math { space_before, .. } => *space_before,
            Piece::Break => false,
        }
    }
}

pub struct Flow<'a, Message> {
    pieces: Vec<Piece<'a>>,
    size: f32,
    line_height: f32,
    /// Math em in px = `size * math_scale`.
    math_scale: f32,
    math_color: Color,
    wrap: bool,
    center: bool,
    /// Every line is at least as tall as a line of this face (CSS's strut),
    /// so a line of formulas only sits on the same baseline as text.
    strut: Metrics,
    on_link: Option<Box<dyn Fn(String) -> Message + 'a>>,
    on_math: Option<Box<dyn Fn(String) -> Message + 'a>>,
}

impl<'a, Message> Flow<'a, Message> {
    pub fn new(pieces: Vec<Piece<'a>>, size: f32, line_height: f32) -> Self {
        Self {
            pieces,
            size,
            line_height,
            math_scale: 1.1,
            math_color: Color::BLACK,
            wrap: true,
            center: false,
            strut: Metrics {
                ascent: 1.0,
                descent: 0.303,
            },
            on_link: None,
            on_math: None,
        }
    }

    pub fn math(mut self, scale: f32, color: Color) -> Self {
        self.math_scale = scale;
        self.math_color = color;
        self
    }

    /// One line, as wide as its content (table cells).
    pub fn no_wrap(mut self) -> Self {
        self.wrap = false;
        self
    }

    /// The face whose line box every line has at least.
    pub fn strut(mut self, metrics: Metrics) -> Self {
        self.strut = metrics;
        self
    }

    /// Lines centred (captions).
    pub fn centered(mut self) -> Self {
        self.center = true;
        self
    }

    pub fn on_link(mut self, f: impl Fn(String) -> Message + 'a) -> Self {
        self.on_link = Some(Box::new(f));
        self
    }

    pub fn on_math(mut self, f: impl Fn(String) -> Message + 'a) -> Self {
        self.on_math = Some(Box::new(f));
        self
    }

    fn key(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.size.to_bits().hash(&mut h);
        self.line_height.to_bits().hash(&mut h);
        self.math_scale.to_bits().hash(&mut h);
        for p in &self.pieces {
            match p {
                Piece::Word {
                    text, font, scale, ..
                } => {
                    text.hash(&mut h);
                    font.hash(&mut h);
                    scale.to_bits().hash(&mut h);
                }
                Piece::Math { tex, .. } => tex.hash(&mut h),
                Piece::Break => 0u8.hash(&mut h),
            }
        }
        h.finish()
    }
}

/// Where a piece went, relative to the widget's top left.
#[derive(Debug, Clone, Copy)]
struct Placed {
    piece: usize,
    rect: Rectangle,
}

struct State<P> {
    key: u64,
    /// One text paragraph per piece (`None` for formulas and breaks).
    paragraphs: Vec<Option<P>>,
    /// Width of a space per font.
    spaces: Vec<(Font, u32, f32)>,
    placed: Vec<Placed>,
    /// Baselines of the lines, for underlines.
    baselines: Vec<f32>,
    laid_for: Option<(u32, u32)>,
    size: Size,
}

impl<'a, Message, Theme, Renderer> Widget<Message, Theme, Renderer> for Flow<'a, Message>
where
    Renderer: text::Renderer<Font = Font> + asvg::Renderer,
{
    fn size(&self) -> Size<Length> {
        Size::new(
            if self.wrap {
                Length::Fill
            } else {
                Length::Shrink
            },
            Length::Shrink,
        )
    }

    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<State<Renderer::Paragraph>>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(State::<Renderer::Paragraph> {
            key: 0,
            paragraphs: Vec::new(),
            spaces: Vec::new(),
            placed: Vec::new(),
            baselines: Vec::new(),
            laid_for: None,
            size: Size::ZERO,
        })
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<State<Renderer::Paragraph>>();
        let key = self.key();
        let max_width = if self.wrap {
            limits.max().width
        } else {
            f32::INFINITY
        };
        if state.key != key {
            state.key = key;
            state.laid_for = None;
            state.spaces.clear();
            state.paragraphs = self
                .pieces
                .iter()
                .map(|p| match p {
                    Piece::Word {
                        text, font, scale, ..
                    } => Some(measure(
                        text,
                        *font,
                        self.size * scale,
                        self.line_height * scale,
                    )),
                    _ => None,
                })
                .collect();
        }
        let width_key = (max_width.to_bits(), 0);
        if state.laid_for == Some(width_key) {
            return layout::Node::new(limits.resolve(self.size_of(), Length::Shrink, state.size));
        }

        // Widths of pieces, and the space before each.
        let m = self.size * self.math_scale;
        let mut widths = Vec::with_capacity(self.pieces.len());
        let mut gaps = Vec::with_capacity(self.pieces.len());
        for (i, p) in self.pieces.iter().enumerate() {
            let (w, font, scale) = match p {
                Piece::Word { font, scale, .. } => (
                    state.paragraphs[i]
                        .as_ref()
                        .map_or(0.0, |q| q.min_bounds().width),
                    *font,
                    *scale,
                ),
                Piece::Math { formula, .. } => (formula.width * m, Font::DEFAULT, 1.0),
                Piece::Break => (0.0, Font::DEFAULT, 1.0),
            };
            widths.push(w);
            let gap = if p.space_before() {
                let size = (self.size * scale).to_bits();
                match state
                    .spaces
                    .iter()
                    .find(|(f, s, _)| *f == font && *s == size)
                {
                    Some((_, _, g)) => *g,
                    None => {
                        let g = space_width::<Renderer::Paragraph>(font, self.size * scale);
                        state.spaces.push((font, size, g));
                        g
                    }
                }
            } else {
                0.0
            };
            gaps.push(gap);
        }

        // Lines: indices of pieces; break only where a space is.
        let mut lines: Vec<Vec<usize>> = vec![vec![]];
        let mut x = 0.0f32;
        let mut i = 0;
        while i < self.pieces.len() {
            if matches!(self.pieces[i], Piece::Break) {
                lines.push(vec![]);
                x = 0.0;
                i += 1;
                continue;
            }
            // The cluster: this piece and every following piece with no space before it.
            let mut j = i + 1;
            while j < self.pieces.len()
                && !self.pieces[j].space_before()
                && !matches!(self.pieces[j], Piece::Break)
            {
                j += 1;
            }
            let cluster: f32 = (i..j)
                .map(|k| widths[k] + if k > i { gaps[k] } else { 0.0 })
                .sum();
            let line = lines.last_mut().expect("one line");
            let gap = if line.is_empty() { 0.0 } else { gaps[i] };
            if !line.is_empty() && x + gap + cluster > max_width {
                lines.push(vec![]);
                x = 0.0;
            } else {
                x += gap;
            }
            let line = lines.last_mut().expect("one line");
            line.extend(i..j);
            x += cluster;
            i = j;
        }

        // Place them on baselines.
        state.placed.clear();
        state.baselines.clear();
        let mut y = 0.0f32;
        let mut used = 0.0f32;
        let lh = self.line_height;
        for line in &lines {
            let (mut above, mut below) = text_box(self.strut, self.size, lh);
            for &k in line {
                match &self.pieces[k] {
                    Piece::Word { metrics, scale, .. } => {
                        let (a, b) = text_box(*metrics, self.size * scale, lh * scale);
                        above = above.max(a);
                        below = below.max(b);
                    }
                    Piece::Math { formula, .. } => {
                        above = above.max((formula.height - formula.depth) * m + 2.0);
                        below = below.max(formula.depth * m + 2.0);
                    }
                    Piece::Break => {}
                }
            }
            let baseline = y + above;
            let line_width: f32 = line
                .iter()
                .enumerate()
                .map(|(n, &k)| widths[k] + if n > 0 { gaps[k] } else { 0.0 })
                .sum();
            let mut x = if self.center && max_width.is_finite() {
                ((max_width - line_width) / 2.0).max(0.0)
            } else {
                0.0
            };
            for (n, &k) in line.iter().enumerate() {
                if n > 0 {
                    x += gaps[k];
                }
                let rect = match &self.pieces[k] {
                    Piece::Word { metrics, scale, .. } => {
                        let (a, _) = text_box(*metrics, self.size * scale, lh * scale);
                        Rectangle::new(
                            Point::new(x, baseline - a),
                            Size::new(widths[k], lh * scale),
                        )
                    }
                    Piece::Math { formula, .. } => Rectangle::new(
                        Point::new(x, baseline - (formula.height - formula.depth) * m),
                        Size::new(widths[k], formula.height * m),
                    ),
                    Piece::Break => Rectangle::new(Point::new(x, baseline), Size::ZERO),
                };
                state.placed.push(Placed { piece: k, rect });
                x += widths[k];
            }
            used = used.max(x);
            state.baselines.push(baseline);
            y = baseline + below;
        }
        let width = if self.wrap { max_width } else { used };
        state.size = Size::new(width.ceil(), y.ceil());
        state.laid_for = Some(width_key);
        layout::Node::new(limits.resolve(self.size_of(), Length::Shrink, state.size))
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State<Renderer::Paragraph>>();
        let origin = layout.bounds().position();
        let m = self.size * self.math_scale;
        for (n, p) in state.placed.iter().enumerate() {
            let rect = Rectangle::new(
                origin + iced::Vector::new(p.rect.x, p.rect.y),
                p.rect.size(),
            );
            if !rect.intersects(viewport) {
                continue;
            }
            match &self.pieces[p.piece] {
                Piece::Word {
                    color,
                    underline,
                    scale,
                    metrics,
                    link,
                    ..
                } => {
                    if let Some(q) = &state.paragraphs[p.piece] {
                        renderer.fill_paragraph(q, rect.position(), *color, *viewport);
                    }
                    if *underline {
                        let (a, _) =
                            text_box(*metrics, self.size * scale, self.line_height * scale);
                        let y = rect.y + a + (self.size * scale * 0.14).max(2.0);
                        // One line under the whole link: through the space
                        // to the next word of the same link on this line.
                        let width = match state.placed.get(n + 1) {
                            Some(next)
                                if (next.rect.y - p.rect.y).abs() < 0.5
                                    && matches!(&self.pieces[next.piece], Piece::Word { link: l, .. } if l == link) =>
                            {
                                next.rect.x - p.rect.x
                            }
                            _ => rect.width,
                        };
                        renderer.fill_quad(
                            Quad {
                                bounds: Rectangle::new(
                                    Point::new(rect.x, y.round()),
                                    Size::new(width, 1.0),
                                ),
                                ..Quad::default()
                            },
                            Color { a: 0.7, ..*color },
                        );
                    }
                }
                Piece::Math { formula, .. } => {
                    let r = Rectangle::new(
                        rect.position(),
                        Size::new(formula.width * m, formula.height * m),
                    );
                    renderer.draw_svg(
                        Svg::new(formula.handle.clone()).color(self.math_color),
                        r,
                        *viewport,
                    );
                }
                Piece::Break => {}
            }
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event {
            let state = tree.state.downcast_ref::<State<Renderer::Paragraph>>();
            let Some(k) = hit(state, layout, cursor) else {
                return;
            };
            match &self.pieces[k] {
                Piece::Word {
                    link: Some(href), ..
                } => {
                    if let Some(f) = &self.on_link {
                        shell.publish(f(href.clone()));
                        shell.capture_event();
                    }
                }
                Piece::Math { tex, .. } => {
                    if let Some(f) = &self.on_math {
                        shell.publish(f((*tex).to_string()));
                        shell.capture_event();
                    }
                }
                _ => {}
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State<Renderer::Paragraph>>();
        match hit(state, layout, cursor).map(|k| &self.pieces[k]) {
            Some(Piece::Word { link: Some(_), .. }) if self.on_link.is_some() => {
                mouse::Interaction::Pointer
            }
            Some(Piece::Math { .. }) if self.on_math.is_some() => mouse::Interaction::Pointer,
            _ => mouse::Interaction::None,
        }
    }
}

impl<Message> Flow<'_, Message> {
    fn size_of(&self) -> Length {
        if self.wrap {
            Length::Fill
        } else {
            Length::Shrink
        }
    }
}

fn hit<P>(state: &State<P>, layout: Layout<'_>, cursor: mouse::Cursor) -> Option<usize> {
    let pos = cursor.position_in(layout.bounds())?;
    state
        .placed
        .iter()
        .find(|p| p.rect.contains(pos))
        .map(|p| p.piece)
}

/// Distance from the top of a text line box to its baseline, and from the
/// baseline to the bottom. cosmic-text (under iced) centres the font's
/// ascent + descent inside the line height.
fn text_box(m: Metrics, size: f32, line_height: f32) -> (f32, f32) {
    let glyphs = (m.ascent + m.descent) * size;
    let top = (line_height - glyphs) / 2.0 + m.ascent * size;
    (top, line_height - top)
}

fn measure<P: text::Paragraph<Font = Font>>(
    content: &str,
    font: Font,
    size: f32,
    line_height: f32,
) -> P {
    P::with_text(Text {
        content,
        bounds: Size::INFINITE,
        size: Pixels(size),
        line_height: text::LineHeight::Absolute(Pixels(line_height)),
        font,
        align_x: text::Alignment::Left,
        align_y: alignment::Vertical::Top,
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::None,
    })
}

fn space_width<P: text::Paragraph<Font = Font>>(font: Font, size: f32) -> f32 {
    let two: P = measure("x x", font, size, size * 1.5);
    let one: P = measure("xx", font, size, size * 1.5);
    (two.min_bounds().width - one.min_bounds().width).max(size * 0.2)
}

impl<'a, Message, Theme, Renderer> From<Flow<'a, Message>> for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: text::Renderer<Font = Font> + asvg::Renderer + 'a,
{
    fn from(flow: Flow<'a, Message>) -> Self {
        Element::new(flow)
    }
}
