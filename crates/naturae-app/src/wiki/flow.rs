//! A paragraph of words and formulas, set on one baseline: the widget every
//! piece of running text of a wiki page is drawn with.
//!
//! iced 0.14's `rich_text` takes text spans only: it cannot hold a picture
//! inside a line. This widget lays out words (each shaped once for a text
//! size, [`shape`]) and formulas (SVG drawn by iced's renderer, tinted with
//! the text's colour) itself. The rules of the lines are in [`layout`];
//! what a paragraph holds is a [`Content`].
//!
//! What it does:
//!
//! - Lines end at spaces and after hyphens, never before closing
//!   punctuation; a formula keeps the comma after it. Every line is at
//!   least as tall as a line of text, and a tall formula makes its own
//!   line taller, never its neighbours'.
//! - A word wider than the column is cut at characters. A formula wider
//!   than the column gets a line of its own that scrolls sideways: a wheel
//!   or two fingers sideways over it, Shift and the wheel, or a drag. The
//!   thumb under the line shows where it is.
//! - Links and formulas answer a click (on release, where the press was),
//!   on every line a link wraps to. A link to a page not written yet is
//!   dashed and answers nothing.
//! - Bold is Hanken Grotesk Medium, the heaviest file the app carries;
//!   emphasis is the upright face slanted when drawn (no italic file);
//!   code is JetBrains Mono on a ground; `<sup>` and `<sub>` are smaller
//!   and moved off the baseline.
//! - Only the lines in view are drawn. The words are measured again only
//!   when the content or the text size changes, and the lines are broken
//!   again only when the width changes.
//!
//! Not done: text cannot be selected (plan, decision W5), right-to-left
//! text is not laid out, and a picture inside a line is shown as its
//! description ([`Content`]).
//!
//! # For the reader screen (task W10)
//!
//! 1. Keep one [`Pictures`] for the pages in hand. When a page arrives,
//!    typeset `naturae_wiki::blocks::formulas(&blocks)`: here with
//!    [`Pictures::typeset`] (a page takes a few milliseconds), or on
//!    another thread with `naturae_wiki::math::typeset` and
//!    [`Pictures::insert`]. Log [`Pictures::failures`] (decision W17).
//! 2. Make one [`Content`] per run of text, once, and keep it beside the
//!    page's blocks: [`Content::new`] for a paragraph, a heading
//!    ([`Face::Serif`]), a list item, a cell, a caption;
//!    [`Content::display`] for a display formula; [`Content::plain`] for a
//!    list's marker. [`content::runs`] names every run of a page in its
//!    order, with what it is ([`content::Role`]). A content made before
//!    its formulas were typeset [`Content::waits`]: make it again when
//!    they are in.
//! 3. In `view`, borrow it: `Flow::new(&content, Ink::of(tokens))` with
//!    `.size(…)`, `.line_height(…)`, `.on_link(…)`, `.on_math(…)`. The
//!    body is 18 px at line height 1.7 (the default); a heading wants
//!    `Ink::of(t).with_text(t.strong)`, a quote `t.soft`, a caption
//!    `t.muted` with `.centered()`; a table cell `.no_wrap()`; a display
//!    formula `.centered()`. The text size setting multiplies the sizes
//!    given here: nothing is typeset again for it, and nothing for a
//!    change of palette.
//! 4. `on_link` is given the target as the page wrote it (`/area/page`,
//!    `#id`, an address): classifying it is the reader's. `on_math` is
//!    given the TeX, to copy.
//! 5. Width: a paragraph fills the width it is given, so give it the
//!    column. A `.no_wrap()` one is as wide as its words, for a table that
//!    scrolls sideways as a whole; given less room than that, its line
//!    scrolls by itself. Cells of one row stand on their own first
//!    baselines: put side by side at their tops, a cell with a tall
//!    formula has its text lower than its neighbours'.
//! 6. The page scrolls up and down around these widgets: they take a
//!    wheel event only when it is more sideways than not and the pointer
//!    is over a line that scrolls.
//!
//! `examples/paragraphs.rs` draws paragraphs with this widget alone (the
//! pictures in `docs/design/wiki-reader/`, see `PARAGRAPHS.txt` there); it
//! can go when the reader has its own pictures.

pub mod content;
pub mod layout;
pub mod shape;

#[cfg(test)]
mod tests;

use iced::advanced::graphics::text as gtext;
use iced::advanced::layout::{Limits, Node};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::svg::{self, Svg};
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{Clipboard, Layout, Shell, mouse};
use iced::border::Border;
use iced::{Color, Element, Event, Length, Point, Rectangle, Size, Vector, keyboard};

pub use content::{Content, Face, Ink, Link, Picture, Pictures, Tone};
use content::{Piece, Under, Word};
use layout::{Frame, Item, Kind, Laid, Line, Part, Placed};
use shape::{Shaped, Shaper};

/// Body text, as on the website: 18 px at line height 1.7.
pub const BODY: f32 = 18.0;
pub const BODY_LINE: f32 = 1.7;
/// A formula's em is this many of the text's (the website's `.prose .katex`).
pub const MATH_SCALE: f32 = 1.1;
/// Room kept between a formula and the lines above and below its own.
const MATH_CLEARANCE: f32 = 2.0;
/// Room under a line that scrolls, and the thumb that sits in it.
const SCROLL_ROOM: f32 = 8.0;
const THUMB: f32 = 4.0;
/// A press that moves this far before its release is a drag, not a click.
const DRAG_STARTS: f32 = 3.0;
/// One notch of a wheel moves a line this far, as iced's own scrollable.
const WHEEL_LINE: f32 = 60.0;
/// A formula not typeset yet holds this much room, in em of the math font.
const WAITING: (f32, f32) = (1.6, 0.7);

/// The widget: a [`Content`] at a size, in the colours of [`Ink`].
pub struct Flow<'a, Message> {
    content: &'a Content,
    ink: Ink,
    size: f32,
    line_height: f32,
    math_scale: f32,
    wrap: bool,
    center: bool,
    on_link: Option<Box<dyn Fn(String) -> Message + 'a>>,
    on_math: Option<Box<dyn Fn(String) -> Message + 'a>>,
}

impl<'a, Message> Flow<'a, Message> {
    pub fn new(content: &'a Content, ink: Ink) -> Self {
        Self {
            content,
            ink,
            size: BODY,
            line_height: BODY * BODY_LINE,
            math_scale: MATH_SCALE,
            wrap: true,
            center: false,
            on_link: None,
            on_math: None,
        }
    }

    /// The size of the plain text, in px.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// The height of a line of plain text, in px (not a ratio).
    pub fn line_height(mut self, line_height: f32) -> Self {
        self.line_height = line_height;
        self
    }

    /// One line, as wide as its content (a table cell, a list's marker).
    /// Where there is less room than that, the line scrolls.
    pub fn no_wrap(mut self) -> Self {
        self.wrap = false;
        self
    }

    /// Lines centred in the column (a caption, a display formula).
    pub fn centered(mut self) -> Self {
        self.center = true;
        self
    }

    /// A click on a link: its target as the page wrote it.
    pub fn on_link(mut self, f: impl Fn(String) -> Message + 'a) -> Self {
        self.on_link = Some(Box::new(f));
        self
    }

    /// A click on a formula: its TeX.
    pub fn on_math(mut self, f: impl Fn(String) -> Message + 'a) -> Self {
        self.on_math = Some(Box::new(f));
        self
    }

    fn math_em(&self) -> f32 {
        self.size * self.math_scale
    }

    fn key(&self) -> Key {
        Key {
            content: self.content.id,
            size: self.size.to_bits(),
            line_height: self.line_height.to_bits(),
            math: self.math_scale.to_bits(),
        }
    }

    /// What a click on `target` says, if anything.
    fn message(&self, target: Target) -> Option<Message> {
        match target {
            Target::Link(n) => {
                let link = self.content.links.get(n)?;
                (!link.missing).then(|| self.on_link.as_ref().map(|f| f(link.href.clone())))?
            }
            Target::Source(n) => {
                let tex = self.content.sources.get(n)?;
                self.on_math.as_ref().map(|f| f(tex.clone()))
            }
        }
    }

    /// Whether a click on `target` does anything.
    fn answers(&self, target: Target) -> bool {
        match target {
            Target::Link(n) => {
                self.on_link.is_some() && self.content.links.get(n).is_some_and(|l| !l.missing)
            }
            Target::Source(_) => self.on_math.is_some(),
        }
    }

    fn target(&self, item: usize) -> Option<Target> {
        match self.content.pieces.get(item)? {
            Piece::Word(w) => w.link.map(Target::Link).or(w.source.map(Target::Source)),
            Piece::Math(m) => Some(Target::Source(m.source)),
            Piece::Break => None,
        }
    }

    /// The link or formula under a point of the paragraph, and its line.
    fn target_at(&self, state: &State, point: Point) -> Option<(Target, usize)> {
        let laid = &state.laid.as_ref()?.laid;
        let link = |k: usize| match self.content.pieces.get(k) {
            Some(Piece::Word(w)) => w.link,
            _ => None,
        };
        let hit = laid.hit(
            point,
            |line| state.offset(laid, line),
            |a, b| link(a).is_some() && link(a) == link(b),
        )?;
        Some((self.target(hit.item)?, hit.line))
    }
}

/// What a click can land on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// A link: its index in the content's links.
    Link(usize),
    /// A formula, or the source shown in its place: its index in the
    /// content's sources.
    Source(usize),
}

/// What the measures of a paragraph depend on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Key {
    content: u64,
    size: u32,
    line_height: u32,
    math: u32,
}

/// The pieces of a content at a text size: what [`layout::lay_out`] needs,
/// and the words ready to draw.
#[derive(Debug, Default)]
struct Measured {
    items: Vec<Item>,
    words: Vec<Option<Shaped>>,
    strut: (f32, f32),
}

/// The lines for one width.
#[derive(Debug)]
struct LaidFor {
    width: u32,
    center: bool,
    laid: Laid,
    /// The pieces of the words that were cut, as [`Laid::parts`].
    parts: Vec<Shaped>,
}

/// A line being dragged sideways.
#[derive(Debug, Clone, Copy)]
struct Drag {
    /// The first item of the line: what its offset is kept by.
    line: usize,
    from: f32,
    offset: f32,
    moved: bool,
}

#[derive(Debug, Default)]
struct State {
    key: Option<Key>,
    measured: Measured,
    laid: Option<LaidFor>,
    /// How far the lines that scroll were moved, by their first item, so
    /// that a formula keeps its place when the width changes.
    offsets: Vec<(usize, f32)>,
    hover: Option<Target>,
    pressed: Option<Target>,
    drag: Option<Drag>,
    modifiers: keyboard::Modifiers,
}

impl State {
    fn first_item(laid: &Laid, line: usize) -> Option<usize> {
        let line = laid.lines.get(line)?;
        laid.placed.get(line.placed.start).map(|p| p.item)
    }

    /// How far a line is moved: never past its end.
    fn offset(&self, laid: &Laid, line: usize) -> f32 {
        let Some(first) = Self::first_item(laid, line) else {
            return 0.0;
        };
        let reach = laid.lines[line].reach(laid.size.width);
        self.offsets
            .iter()
            .find(|(k, _)| *k == first)
            .map_or(0.0, |(_, o)| o.clamp(0.0, reach))
    }

    fn set_offset(&mut self, first: usize, offset: f32) {
        match self.offsets.iter_mut().find(|(k, _)| *k == first) {
            Some(kept) => kept.1 = offset,
            None => self.offsets.push((first, offset)),
        }
    }
}

/// Measures every piece of `content` at a text size.
fn measure(content: &Content, size: f32, line_height: f32, math_em: f32) -> Measured {
    let mut shaper = Shaper::lock();
    let base = shaper.facts(content.face.font(false), size);
    // The line of plain text: the font's letters in the middle of the line
    // height, as cosmic-text and CSS both place them.
    let above = (line_height - base.ascent - base.descent) / 2.0 + base.ascent;
    let mut measured = Measured {
        items: Vec::with_capacity(content.pieces.len()),
        words: Vec::with_capacity(content.pieces.len()),
        strut: (above, line_height - above),
    };
    let mut run = None;
    for piece in &content.pieces {
        let (item, word) = match piece {
            Piece::Word(w) => {
                let font = w.face.font(w.strong);
                let px = size * w.scale;
                let shaped = shaper.shape(&w.text, font, w.slant, px);
                let facts = shaper.facts(font, px);
                let rise = w.rise * size;
                // The space before the first word of a run (of code, of
                // bold) is the paragraph's; the spaces inside it are its
                // own. A space of the code face is twice the text's.
                let space = if run == Some(w.run) {
                    facts.space
                } else {
                    base.space
                };
                run = Some(w.run);
                let item = Item {
                    kind: Kind::Word,
                    width: shaped.width + (w.pad.0 + w.pad.1) * px,
                    above: facts.ascent + rise,
                    below: facts.descent - rise,
                    // A plain word lives in the strut; one moved off the
                    // baseline may reach out of it.
                    raises: w.rise != 0.0,
                    clearance: 0.0,
                    gap: if w.space_before { space } else { 0.0 },
                    breaks: w.breaks,
                    closes: w.text.chars().next().is_some_and(layout::is_closing),
                    opens: !w.text.is_empty() && w.text.chars().all(layout::is_opening),
                };
                (item, Some(shaped))
            }
            Piece::Math(m) => {
                run = None;
                let (width, above, below) = match &m.picture {
                    Some(p) => (
                        p.width * math_em,
                        (p.height - p.depth) * math_em,
                        p.depth * math_em,
                    ),
                    None => (WAITING.0 * math_em, WAITING.1 * math_em, 0.0),
                };
                let item = Item {
                    kind: Kind::Math,
                    width,
                    above,
                    below,
                    raises: true,
                    clearance: MATH_CLEARANCE,
                    gap: if m.space_before { base.space } else { 0.0 },
                    breaks: m.breaks,
                    closes: false,
                    opens: false,
                };
                (item, None)
            }
            Piece::Break => {
                run = None;
                (Item::BREAK, None)
            }
        };
        measured.items.push(item);
        measured.words.push(word);
    }
    measured
}

/// Breaks the measured pieces into lines for a width, and shapes the
/// pieces of the words that had to be cut.
fn lay(
    content: &Content,
    measured: &Measured,
    size: f32,
    width: f32,
    wrap: bool,
    center: bool,
) -> LaidFor {
    let frame = Frame {
        width,
        wrap,
        strut: measured.strut,
        center,
        scroll_room: SCROLL_ROOM,
    };
    let word = |k: usize| match &content.pieces[k] {
        Piece::Word(w) => Some(w),
        _ => None,
    };
    let mut shaper = None;
    let mut chop = |k: usize, limit: f32| -> Vec<Part> {
        let Some(w) = word(k) else {
            return Vec::new();
        };
        let shaper = shaper.get_or_insert_with(Shaper::lock);
        let (font, px) = (w.face.font(w.strong), size * w.scale);
        // The ground of code keeps its room at both ends of the word.
        let pad = (w.pad.0 * px, w.pad.1 * px);
        let mut parts = layout::chop(&w.text, (limit - pad.0 - pad.1).max(1.0), |s| {
            shaper.shape(s, font, w.slant, px).width
        });
        if let Some(first) = parts.first_mut() {
            first.width += pad.0;
        }
        if let Some(last) = parts.last_mut() {
            last.width += pad.1;
        }
        parts
    };
    let laid = layout::lay_out(&measured.items, frame, &mut chop);
    let shaper = shaper.get_or_insert_with(Shaper::lock);
    let parts = laid
        .parts
        .iter()
        .filter_map(|part| {
            let w = word(part.item)?;
            let text = w.text.get(part.range.clone())?;
            Some(shaper.shape(text, w.face.font(w.strong), w.slant, size * w.scale))
        })
        .collect();
    LaidFor {
        width: width.to_bits(),
        center,
        laid,
        parts,
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer> for Flow<'_, Message>
where
    Renderer: iced::advanced::Renderer + svg::Renderer + gtext::Renderer,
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
        widget::tree::Tag::of::<State>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(State::default())
    }

    fn layout(&mut self, tree: &mut Tree, _renderer: &Renderer, limits: &Limits) -> Node {
        let state = tree.state.downcast_mut::<State>();
        let key = self.key();
        if state.key != Some(key) {
            // Another paragraph, or another text size: measure again.
            if state.key.map(|k| k.content) != Some(key.content) {
                *state = State::default();
            }
            state.key = Some(key);
            state.laid = None;
            state.measured = measure(self.content, self.size, self.line_height, self.math_em());
        }
        let width = limits.max().width;
        let fresh = state
            .laid
            .as_ref()
            .is_some_and(|l| l.width == width.to_bits() && l.center == self.center);
        if !fresh {
            let laid = lay(
                self.content,
                &state.measured,
                self.size,
                width,
                self.wrap,
                self.center,
            );
            // Offsets of lines that no longer scroll are forgotten.
            state.offsets.retain(|(first, _)| {
                laid.laid.lines.iter().any(|l| {
                    l.scrolls
                        && laid.laid.placed.get(l.placed.start).map(|p| p.item) == Some(*first)
                })
            });
            state.laid = Some(laid);
        }
        let size = state.laid.as_ref().map_or(Size::ZERO, |l| l.laid.size);
        // With no end to the room (inside something that scrolls sideways)
        // there is no column to fill: as wide as the words.
        let length = if self.wrap && width.is_finite() {
            Length::Fill
        } else {
            Length::Shrink
        };
        Node::new(limits.resolve(
            length,
            Length::Shrink,
            Size::new(size.width.ceil(), size.height.ceil()),
        ))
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
        let state = tree.state.downcast_ref::<State>();
        let Some(for_width) = &state.laid else {
            return;
        };
        let laid = &for_width.laid;
        let bounds = layout.bounds();
        let origin = bounds.position();
        // Letters may reach a little out of their line: one more line each
        // way is drawn.
        let margin = self.line_height;
        let visible = laid.lines_between(
            viewport.y - origin.y - margin,
            viewport.y + viewport.height - origin.y + margin,
        );
        for n in visible {
            let line = &laid.lines[n];
            let scene = Scene {
                flow: self,
                state,
                for_width,
                line,
                origin,
            };
            if !line.scrolls {
                scene.draw(renderer, *viewport);
                continue;
            }
            // A line wider than the column: what is outside is cut off,
            // and the thumb under it shows there is more.
            let offset = state.offset(laid, n);
            let window = Rectangle {
                x: bounds.x,
                y: bounds.y + line.top - margin,
                width: laid.size.width,
                height: line.bottom - line.top + 2.0 * margin,
            };
            let Some(clip) = window.intersection(viewport) else {
                continue;
            };
            renderer.with_layer(clip, |renderer| {
                renderer.with_translation(Vector::new(-offset, 0.0), |renderer| {
                    scene.draw(renderer, clip + Vector::new(offset, 0.0));
                });
            });
            let column = laid.size.width;
            let reach = line.reach(column);
            if reach > 0.0 {
                let thumb = (column * column / line.width).max(THUMB * 4.0).min(column);
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle {
                            x: origin.x + (column - thumb) * offset / reach,
                            y: origin.y + line.bottom - THUMB - 1.0,
                            width: thumb,
                            height: THUMB,
                        },
                        border: Border {
                            radius: (THUMB / 2.0).into(),
                            ..Border::default()
                        },
                        ..Quad::default()
                    },
                    self.ink.rule,
                );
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
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let inside = cursor.position_in(bounds);
        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let (Some(mut drag), Some(at)) = (state.drag, cursor.position()) {
                    let moved = at.x - drag.from;
                    drag.moved |= moved.abs() > DRAG_STARTS;
                    state.drag = Some(drag);
                    if drag.moved {
                        state.set_offset(drag.line, drag.offset - moved);
                        shell.capture_event();
                        shell.request_redraw();
                    }
                    return;
                }
                let hover = inside
                    .and_then(|p| self.target_at(state, p))
                    .map(|(target, _)| target)
                    .filter(|target| self.answers(*target));
                if hover != state.hover {
                    state.hover = hover;
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                if state.hover.take().is_some() {
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                state.pressed = None;
                state.drag = None;
                let (Some(point), Some(at)) = (inside, cursor.position()) else {
                    return;
                };
                // A line that scrolls can be dragged from anywhere on it.
                state.drag = state.laid.as_ref().and_then(|l| {
                    let n = l.laid.line_at(point.y)?;
                    let first = State::first_item(&l.laid, n)?;
                    (l.laid.lines[n].reach(l.laid.size.width) > 0.0).then(|| Drag {
                        line: first,
                        from: at.x,
                        offset: state.offset(&l.laid, n),
                        moved: false,
                    })
                });
                state.pressed = self
                    .target_at(state, point)
                    .map(|(target, _)| target)
                    .filter(|target| self.answers(*target));
                if state.pressed.is_some() || state.drag.is_some() {
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let dragged = state.drag.take().is_some_and(|d| d.moved);
                let Some(pressed) = state.pressed.take() else {
                    return;
                };
                if dragged {
                    shell.request_redraw();
                    return;
                }
                // A click: released on what was pressed.
                let over = inside
                    .and_then(|p| self.target_at(state, p))
                    .map(|(target, _)| target);
                if over == Some(pressed)
                    && let Some(message) = self.message(pressed)
                {
                    shell.publish(message);
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                // The line under the pointer: its first item, how far it
                // can go and where it is.
                let line = inside.zip(state.laid.as_ref()).and_then(|(point, l)| {
                    let n = l.laid.line_at(point.y)?;
                    Some((
                        State::first_item(&l.laid, n)?,
                        l.laid.lines[n].reach(l.laid.size.width),
                        state.offset(&l.laid, n),
                    ))
                });
                let Some((first, reach, now)) = line else {
                    return;
                };
                let (x, y) = match *delta {
                    mouse::ScrollDelta::Lines { x, y } => {
                        // Shift turns the wheel sideways; macOS has done
                        // it already when the event arrives.
                        if state.modifiers.shift() && !cfg!(target_os = "macos") {
                            (y * WHEEL_LINE, x * WHEEL_LINE)
                        } else {
                            (x * WHEEL_LINE, y * WHEEL_LINE)
                        }
                    }
                    mouse::ScrollDelta::Pixels { x, y } => (x, y),
                };
                // Up and down is the page's; sideways is this line's.
                if reach <= 0.0 || x.abs() <= y.abs() {
                    return;
                }
                state.set_offset(first, (now - x).clamp(0.0, reach));
                shell.capture_event();
                shell.request_redraw();
            }
            _ => {}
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
        let state = tree.state.downcast_ref::<State>();
        if state.drag.is_some_and(|d| d.moved) {
            return mouse::Interaction::Grabbing;
        }
        let over = cursor
            .position_in(layout.bounds())
            .and_then(|p| self.target_at(state, p))
            .is_some_and(|(target, _)| self.answers(target));
        if over {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }
}

/// One line being drawn.
struct Scene<'a, 'b, Message> {
    flow: &'a Flow<'b, Message>,
    state: &'a State,
    for_width: &'a LaidFor,
    line: &'a Line,
    origin: Point,
}

impl<Message> Scene<'_, '_, Message> {
    fn placed(&self) -> &[Placed] {
        &self.for_width.laid.placed[self.line.placed.clone()]
    }

    fn word(&self, placed: &Placed) -> Option<&Word> {
        match &self.flow.content.pieces[placed.item] {
            Piece::Word(w) => Some(w),
            _ => None,
        }
    }

    /// The stretches of neighbours on this line that `same` holds
    /// together, as a rectangle from the first to the last and the word
    /// they start with: what one underline, one ground, runs along.
    fn stretches(
        &self,
        wanted: impl Fn(&Word) -> bool,
        same: impl Fn(&Word, &Word) -> bool,
    ) -> Vec<(Rectangle, &Word)> {
        let mut found: Vec<(Rectangle, &Word)> = Vec::new();
        let mut open = false;
        for p in self.placed() {
            let Some(w) = self.word(p).filter(|w| wanted(w)) else {
                open = false;
                continue;
            };
            match found.last_mut() {
                Some((rect, first)) if open && same(first, w) => {
                    rect.width = p.rect.x + p.rect.width - rect.x;
                }
                _ => found.push((p.rect, w)),
            }
            open = true;
        }
        found
    }

    fn draw<Renderer>(&self, renderer: &mut Renderer, clip: Rectangle)
    where
        Renderer: iced::advanced::Renderer + svg::Renderer + gtext::Renderer,
    {
        let flow = self.flow;
        let ink = &flow.ink;
        let at = |rect: Rectangle| rect + Vector::new(self.origin.x, self.origin.y);
        let baseline = self.origin.y + self.line.baseline;
        // The size of a word, and the baseline it stands on.
        let px = |w: &Word| flow.size * w.scale;
        let base = |w: &Word| baseline - w.rise * flow.size;
        let stroke = |w: &Word| (px(w) / BODY).round().max(1.0);

        // The ground of code, under its letters.
        for (rect, w) in self.stretches(|w| w.ground, |a, b| a.run == b.run) {
            let rect = at(rect);
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle {
                        y: rect.y + 0.12 * px(w),
                        height: rect.height - 0.14 * px(w),
                        ..rect
                    },
                    border: Border {
                        radius: (0.2 * px(w)).into(),
                        ..Border::default()
                    },
                    ..Quad::default()
                },
                ink.code,
            );
        }

        for p in self.placed() {
            let rect = at(p.rect);
            if !rect.intersects(&clip) {
                continue;
            }
            match &flow.content.pieces[p.item] {
                Piece::Word(w) => {
                    let shaped = match p.part {
                        Some(part) => self.for_width.parts.get(part),
                        None => self.state.measured.words[p.item].as_ref(),
                    };
                    let Some(shaped) = shaped else {
                        continue;
                    };
                    // Only the first piece of a cut word has the room
                    // before its letters.
                    let first = p
                        .part
                        .is_none_or(|part| self.for_width.laid.parts[part].range.start == 0);
                    let pad = if first { w.pad.0 * px(w) } else { 0.0 };
                    renderer.fill_raw(gtext::Raw {
                        buffer: std::sync::Arc::downgrade(&shaped.buffer),
                        position: Point::new(rect.x + pad, base(w) - shaped.baseline),
                        color: ink.tone(w.tone),
                        clip_bounds: clip,
                    });
                }
                Piece::Math(m) => match &m.picture {
                    Some(picture) => renderer.draw_svg(
                        Svg::new(picture.handle.clone()).color(ink.text),
                        rect,
                        clip,
                    ),
                    // Not typeset yet: its room, lightly marked.
                    None => renderer.fill_quad(
                        Quad {
                            bounds: rect,
                            border: Border {
                                radius: 3.0.into(),
                                ..Border::default()
                            },
                            ..Quad::default()
                        },
                        ink.rule,
                    ),
                },
                Piece::Break => {}
            }
        }

        // One line under the whole of a link on this line, through its
        // spaces; whole under the pointer, lighter otherwise.
        let lined = |a: &Word, b: &Word| {
            a.link == b.link && a.under == b.under && a.rise == b.rise && a.scale == b.scale
        };
        for (rect, w) in self.stretches(|w| w.under != Under::None, lined) {
            let rect = at(rect);
            let hovered = w.link.is_some() && self.state.hover == w.link.map(Target::Link);
            let color = Color {
                a: if hovered { 1.0 } else { 0.7 },
                ..ink.tone(w.tone)
            };
            let y = (base(w) + (px(w) * 0.14).max(2.0)).round();
            // One stroke, or dashes of about 4 with 3 between, as many as
            // end where the words do.
            let (step, on) = match w.under {
                Under::Dashes => {
                    let (on, off) = (4.0 * stroke(w), 3.0 * stroke(w));
                    let dashes = ((rect.width + off) / (on + off)).round().max(1.0);
                    let step = (rect.width + off) / dashes;
                    (step, (step - off).max(1.0))
                }
                _ => (rect.width.max(1.0), rect.width),
            };
            let mut x = rect.x;
            while x < rect.x + rect.width - 0.01 {
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle::new(Point::new(x, y), Size::new(on, stroke(w))),
                        ..Quad::default()
                    },
                    color,
                );
                x += step;
            }
        }

        // Struck text: a line through the middle of its small letters.
        let struck = |a: &Word, b: &Word| a.run == b.run;
        for (rect, w) in self.stretches(|w| w.struck, struck) {
            let rect = at(rect);
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle::new(
                        Point::new(rect.x, (base(w) - px(w) * 0.27).round()),
                        Size::new(rect.width, stroke(w)),
                    ),
                    ..Quad::default()
                },
                ink.tone(w.tone),
            );
        }
    }
}

impl<'a, Message, Theme, Renderer> From<Flow<'a, Message>> for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + svg::Renderer + gtext::Renderer + 'a,
{
    fn from(flow: Flow<'a, Message>) -> Self {
        Element::new(flow)
    }
}
