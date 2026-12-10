//! The widget itself, driven without a window: laid out, drawn into a
//! renderer that only writes down what it is asked to draw, and sent the
//! events a pointer would send. Words are shaped with the app's real font
//! files and formulas typeset by mathra, so the sizes are the real ones.

use std::time::{Duration, Instant};

use iced::advanced::graphics::text as gtext;
use iced::advanced::layout::{Limits, Node};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::svg::{self, Svg};
use iced::advanced::widget::{Tree, Widget};
use iced::advanced::{Layout, Shell, clipboard, image, mouse};
use iced::{Background, Color, Event, Point, Rectangle, Size, Transformation, Vector, keyboard};
use naturae_wiki::blocks::{self, Block, Inline, Style};
use naturae_wiki::math::Macros;

use super::content::{Role, Run, runs};
use super::layout::tests::check_lines;
use super::layout::{Kind, Laid};
use super::*;
use crate::style::{DAY, NIGHT};

/// A drawing asked of the renderer, where it lands on the screen (the
/// translation it was drawn under already added).
#[derive(Debug, Clone, PartialEq)]
enum Drawn {
    Text {
        at: Point,
        color: Color,
        clip: Rectangle,
    },
    Formula {
        handle: u64,
        bounds: Rectangle,
        color: Option<Color>,
        clip: Rectangle,
    },
    Quad {
        bounds: Rectangle,
        color: Color,
    },
}

/// A renderer that draws nothing and remembers everything.
#[derive(Default)]
struct Recorder {
    drawn: Vec<Drawn>,
    /// The layers opened so far, and those still open.
    layers: Vec<Rectangle>,
    open: Vec<Rectangle>,
    shift: Vec<Vector>,
}

impl Recorder {
    fn moved(&self) -> Vector {
        self.shift
            .iter()
            .fold(Vector::new(0.0, 0.0), |sum, v| sum + *v)
    }

    fn texts(&self) -> Vec<(Point, Color)> {
        self.drawn
            .iter()
            .filter_map(|d| match d {
                Drawn::Text { at, color, .. } => Some((*at, *color)),
                _ => None,
            })
            .collect()
    }

    fn formulas(&self) -> Vec<(u64, Rectangle, Option<Color>)> {
        self.drawn
            .iter()
            .filter_map(|d| match d {
                Drawn::Formula {
                    handle,
                    bounds,
                    color,
                    ..
                } => Some((*handle, *bounds, *color)),
                _ => None,
            })
            .collect()
    }

    fn quads(&self) -> Vec<(Rectangle, Color)> {
        self.drawn
            .iter()
            .filter_map(|d| match d {
                Drawn::Quad { bounds, color } => Some((*bounds, *color)),
                _ => None,
            })
            .collect()
    }
}

impl iced::advanced::Renderer for Recorder {
    fn start_layer(&mut self, bounds: Rectangle) {
        self.layers.push(bounds);
        self.open.push(bounds);
    }

    fn end_layer(&mut self) {
        self.open.pop();
    }

    fn start_transformation(&mut self, transformation: Transformation) {
        self.shift.push(transformation.translation());
    }

    fn end_transformation(&mut self) {
        self.shift.pop();
    }

    fn fill_quad(&mut self, quad: Quad, background: impl Into<Background>) {
        let Background::Color(color) = background.into() else {
            panic!("only flat colours are drawn");
        };
        self.drawn.push(Drawn::Quad {
            bounds: quad.bounds + self.moved(),
            color,
        });
    }

    fn reset(&mut self, _new_bounds: Rectangle) {}

    fn allocate_image(
        &mut self,
        _handle: &image::Handle,
        _callback: impl FnOnce(Result<image::Allocation, image::Error>) + Send + 'static,
    ) {
    }
}

impl svg::Renderer for Recorder {
    fn measure_svg(&self, _handle: &svg::Handle) -> Size<u32> {
        Size::new(0, 0)
    }

    fn draw_svg(&mut self, svg: Svg, bounds: Rectangle, clip_bounds: Rectangle) {
        self.drawn.push(Drawn::Formula {
            handle: svg.handle.id(),
            bounds: bounds + self.moved(),
            color: svg.color,
            clip: clip_bounds + self.moved(),
        });
    }
}

impl gtext::Renderer for Recorder {
    fn fill_raw(&mut self, raw: gtext::Raw) {
        assert!(raw.buffer.upgrade().is_some(), "the word is kept alive");
        self.drawn.push(Drawn::Text {
            at: raw.position + self.moved(),
            color: raw.color,
            clip: raw.clip_bounds + self.moved(),
        });
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Said {
    Link(String),
    Math(String),
}

type Paragraph<'a> = Flow<'a, Said>;

/// A paragraph on a stage: the widget, its state, and where it was put.
struct Stage<'a> {
    flow: Paragraph<'a>,
    tree: Tree,
    node: Node,
    /// Where its top left is on the screen.
    at: Point,
}

fn widget<'s, 'a>(flow: &'s mut Paragraph<'a>) -> &'s mut dyn Widget<Said, (), Recorder> {
    flow
}

impl<'a> Stage<'a> {
    fn new(mut flow: Paragraph<'a>, width: f32) -> Self {
        shape::load_fonts();
        let mut tree = Tree::new(&*widget(&mut flow));
        let node = lay_node(&mut flow, &mut tree, width);
        Stage {
            flow,
            tree,
            node,
            at: Point::new(40.0, 100.0),
        }
    }

    fn of(content: &'a Content, width: f32) -> Self {
        Stage::new(
            Flow::new(content, Ink::of(&NIGHT))
                .on_link(Said::Link)
                .on_math(Said::Math),
            width,
        )
    }

    /// Lays the same widget out again, as iced does after every message.
    fn again(&mut self, width: f32) {
        self.node = lay_node(&mut self.flow, &mut self.tree, width);
    }

    fn state(&self) -> &State {
        self.tree.state.downcast_ref::<State>()
    }

    fn laid(&self) -> &Laid {
        &self.state().laid.as_ref().expect("laid out").laid
    }

    fn bounds(&self) -> Rectangle {
        Rectangle::new(self.at, self.node.size())
    }

    fn node(&self) -> Node {
        self.node.clone().move_to(self.at)
    }

    /// Draws what shows in `viewport` (all of it when `None`).
    fn draw(&self, viewport: Option<Rectangle>) -> Recorder {
        let mut renderer = Recorder::default();
        let node = self.node();
        Widget::<Said, (), Recorder>::draw(
            &self.flow,
            &self.tree,
            &mut renderer,
            &(),
            &renderer::Style::default(),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &viewport.unwrap_or(self.bounds()),
        );
        assert!(renderer.open.is_empty() && renderer.shift.is_empty());
        renderer
    }

    /// Sends an event with the pointer at a point of the paragraph (from
    /// its top left); says what it published and whether it took the event.
    fn send(&mut self, event: Event, pointer: Option<Point>) -> (Vec<Said>, bool) {
        let cursor = match pointer {
            Some(p) => mouse::Cursor::Available(self.at + Vector::new(p.x, p.y)),
            None => mouse::Cursor::Unavailable,
        };
        let node = self.node();
        let mut said = Vec::new();
        let mut shell = Shell::new(&mut said);
        widget(&mut self.flow).update(
            &mut self.tree,
            &event,
            Layout::new(&node),
            cursor,
            &Recorder::default(),
            &mut clipboard::Null,
            &mut shell,
            &Rectangle::new(self.at, self.node.size()),
        );
        let taken = shell.is_event_captured();
        (said, taken)
    }

    fn click(&mut self, at: Point) -> Vec<Said> {
        let (down, _) = self.send(press(), Some(at));
        let (up, _) = self.send(release(), Some(at));
        assert!(down.is_empty(), "a press alone says nothing");
        up
    }

    fn pointer(&self, at: Point) -> mouse::Interaction {
        let node = self.node();
        Widget::<Said, (), Recorder>::mouse_interaction(
            &self.flow,
            &self.tree,
            Layout::new(&node),
            mouse::Cursor::Available(self.at + Vector::new(at.x, at.y)),
            &self.bounds(),
            &Recorder::default(),
        )
    }

    /// The middle of the box of the `n`th placed entry of `item`.
    fn middle(&self, item: usize, n: usize) -> Point {
        let laid = self.laid();
        let placed = laid
            .placed
            .iter()
            .filter(|p| p.item == item)
            .nth(n)
            .unwrap_or_else(|| panic!("item {item} is placed {n} times"));
        placed.rect.center()
    }
}

fn lay_node(flow: &mut Paragraph<'_>, tree: &mut Tree, width: f32) -> Node {
    let limits = Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
    widget(flow).layout(tree, &Recorder::default(), &limits)
}

fn press() -> Event {
    Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
}

fn release() -> Event {
    Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
}

fn moved() -> Event {
    Event::Mouse(mouse::Event::CursorMoved {
        position: Point::ORIGIN,
    })
}

fn wheel(x: f32, y: f32) -> Event {
    Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Pixels { x, y },
    })
}

fn run(text: &str) -> Inline {
    styled(text, Style::default())
}

fn styled(text: &str, style: Style) -> Inline {
    Inline::Text {
        text: text.into(),
        style,
    }
}

fn link(text: &str, href: &str) -> Inline {
    styled(
        text,
        Style {
            link: Some(href.into()),
            ..Style::default()
        },
    )
}

fn formula(tex: &str) -> Inline {
    Inline::Math { tex: tex.into() }
}

/// The formulas of `inlines`, typeset.
fn typeset(inlines: &[Inline]) -> Pictures {
    let list: Vec<_> = inlines
        .iter()
        .filter_map(|i| match i {
            Inline::Math { tex } => Some((tex.clone(), false)),
            _ => None,
        })
        .collect();
    let mut pictures = Pictures::default();
    pictures.typeset(&list, &Macros::built_in());
    pictures
}

fn body(inlines: &[Inline]) -> Content {
    Content::new(inlines, Face::Sans, &typeset(inlines))
}

/// A formula much wider than any column of these tests.
const WIDE: &str = "a_1 + a_2 + a_3 + a_4 + a_5 + a_6 + a_7 + a_8 + a_9 + a_{10} + a_{11} \
                    + a_{12} + a_{13} + a_{14} + a_{15} + a_{16} + a_{17} + a_{18} = S";
/// A formula taller than a line of text.
const TALL: &str =
    "\\frac{\\displaystyle\\sum_{i=1}^{n} x_i^2}{\\displaystyle\\int_0^1 f(t)\\,\\mathrm{d}t}";

#[track_caller]
fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.01, "{a} is not {b}");
}

/// The index of the first piece that is the word `text`.
fn word_at(content: &Content, text: &str) -> usize {
    content
        .pieces()
        .iter()
        .position(|p| matches!(p, Piece::Word(w) if w.text == text))
        .unwrap_or_else(|| panic!("no word {text}"))
}

fn math_at(content: &Content, n: usize) -> usize {
    content
        .pieces()
        .iter()
        .enumerate()
        .filter(|(_, p)| matches!(p, Piece::Math(_)))
        .nth(n)
        .map(|(k, _)| k)
        .expect("a formula")
}

#[test]
fn words_of_every_face_and_formulas_stand_on_one_baseline() {
    let code = Style {
        code: true,
        ..Style::default()
    };
    let bold = Style {
        bold: true,
        ..Style::default()
    };
    let inlines = [
        run("The orbit "),
        styled("is", bold),
        run(" an "),
        styled("ellipse", code),
        run(" of area "),
        formula("\\pi a b"),
        run(" and β."),
    ];
    let content = body(&inlines);
    let stage = Stage::of(&content, 2000.0);
    let laid = stage.laid();
    assert_eq!(laid.lines.len(), 1);
    let baseline = stage.at.y + laid.lines[0].baseline;
    let state = stage.state();
    let drawn = stage.draw(None);
    // Every word is drawn with the baseline of its own letters on the
    // line's: sans, medium, mono, and the word with a letter from another
    // font.
    let words: Vec<&Shaped> = state.measured.words.iter().flatten().collect();
    let texts = drawn.texts();
    assert_eq!(texts.len(), words.len());
    for ((at, _), shaped) in texts.iter().zip(&words) {
        near(at.y + shaped.baseline, baseline);
    }
    // The formula's own baseline is its depth above its bottom edge.
    let (_, bounds, _) = drawn.formulas()[0];
    let Piece::Math(m) = &content.pieces()[math_at(&content, 0)] else {
        unreachable!()
    };
    let picture = m.picture.as_ref().unwrap();
    let em = BODY * MATH_SCALE;
    near(bounds.y + bounds.height - picture.depth * em, baseline);
    near(bounds.width, picture.width * em);
    near(bounds.height, picture.height * em);
    // The line is the body's: 18 px at 1.7.
    near(
        laid.size.height,
        (BODY * BODY_LINE).ceil().min(laid.size.height),
    );
    near(laid.lines[0].bottom - laid.lines[0].top, BODY * BODY_LINE);
}

#[test]
fn a_tall_formula_makes_room_and_touches_no_neighbour() {
    let inlines = [
        run("One line of words before the formula, long enough to wrap. The mean is "),
        formula(TALL),
        run(" and after it the text goes on for another line or two of plain words."),
    ];
    let content = body(&inlines);
    let stage = Stage::of(&content, 300.0);
    let laid = stage.laid();
    let k = math_at(&content, 0);
    let (n, line) = laid
        .lines
        .iter()
        .enumerate()
        .find(|(_, l)| laid.placed[l.placed.clone()].iter().any(|p| p.item == k))
        .expect("the formula's line");
    assert!(n > 0 && n + 1 < laid.lines.len(), "lines before and after");
    let plain = BODY * BODY_LINE;
    assert!(line.bottom - line.top > plain + 10.0, "the line grew");
    for (m, other) in laid.lines.iter().enumerate() {
        if m != n {
            near(other.bottom - other.top, plain);
        }
    }
    // Drawn inside its own line, with room to the lines beside it.
    let drawn = stage.draw(None);
    let (_, bounds, _) = drawn.formulas()[0];
    let top = stage.at.y + line.top;
    let bottom = stage.at.y + line.bottom;
    assert!(bounds.y >= top + 2.0 - 0.01 && bounds.y + bounds.height <= bottom - 2.0 + 0.01);
    check_lines(&stage.state().measured.items, laid, 300.0, BODY * BODY_LINE);
}

#[test]
fn a_word_wider_than_the_column_is_cut_and_every_piece_is_drawn() {
    let address = "https://naturae.wiki/mechanics/gravitation-and-central-forces/keplers_laws_of_planetary_motion";
    let code = Style {
        code: true,
        ..Style::default()
    };
    let inlines = [
        run("See "),
        styled(
            "averyveryverylongidentifierthatnobodycouldeverfitinacolumn",
            code,
        ),
        run(" or "),
        run(address),
        run("."),
    ];
    let content = body(&inlines);
    let stage = Stage::of(&content, 180.0);
    let laid = stage.laid();
    assert!(laid.lines.iter().all(|l| !l.scrolls));
    assert!(laid.parts.len() >= 4, "{} pieces", laid.parts.len());
    // The pieces of each word are its text, whole and in order.
    for k in 0..content.pieces().len() {
        let Piece::Word(w) = &content.pieces()[k] else {
            continue;
        };
        let pieces: String = laid
            .parts
            .iter()
            .filter(|p| p.item == k)
            .map(|p| &w.text[p.range.clone()])
            .collect();
        assert!(pieces.is_empty() || pieces == w.text, "{pieces}");
    }
    for placed in &laid.placed {
        assert!(placed.rect.x + placed.rect.width <= 180.01);
    }
    let drawn = stage.draw(None);
    assert_eq!(drawn.texts().len(), laid.placed.len());
    // The ground of the code runs behind every piece of it.
    let grounds: Vec<_> = drawn
        .quads()
        .into_iter()
        .filter(|(_, color)| *color == NIGHT.code_bg)
        .collect();
    let cut = laid.parts.iter().filter(|p| p.item == 1).count();
    assert_eq!(grounds.len(), cut);
    check_lines(&stage.state().measured.items, laid, 180.0, BODY * BODY_LINE);
}

#[test]
fn a_formula_wider_than_the_column_scrolls_in_a_line_of_its_own() {
    let inlines = [run("The sum "), formula(WIDE), run(", as said, is finite.")];
    let content = body(&inlines);
    let mut stage = Stage::of(&content, 320.0);
    let k = math_at(&content, 0);
    let (lines, reach, top, bottom) = {
        let laid = stage.laid();
        let n = laid
            .lines
            .iter()
            .position(|l| l.scrolls)
            .expect("it scrolls");
        let line = &laid.lines[n];
        let on_line: Vec<usize> = laid.placed[line.placed.clone()]
            .iter()
            .map(|p| p.item)
            .collect();
        // The formula and its comma, nothing else.
        assert_eq!(on_line, vec![k, k + 1]);
        assert_eq!(laid.lines.iter().filter(|l| l.scrolls).count(), 1);
        assert_eq!(laid.size.width, 320.0);
        (laid.lines.len(), line.reach(320.0), line.top, line.bottom)
    };
    assert!(lines >= 3 && reach > 100.0);
    assert_eq!(stage.bounds().width, 320.0);

    // Drawn in a layer no wider than the column: what is outside is cut.
    let drawn = stage.draw(None);
    assert_eq!(drawn.layers.len(), 1);
    let layer = drawn.layers[0];
    assert_eq!((layer.x, layer.width), (stage.at.x, 320.0));
    let (_, bounds, _) = drawn.formulas()[0];
    near(bounds.x, stage.at.x);
    assert!(bounds.width > 320.0);
    // The thumb, in the room under the line, at the left.
    let thumb = |r: &Recorder| {
        r.quads()
            .into_iter()
            .find(|(_, color)| *color == NIGHT.rule)
            .expect("a thumb")
            .0
    };
    let before = thumb(&drawn);
    near(before.x, stage.at.x);
    assert!(before.width < 320.0);
    assert!(before.y + before.height <= stage.at.y + bottom);

    let over = Point::new(100.0, (top + bottom) / 2.0);
    // Up and down is left to the page.
    let (_, taken) = stage.send(wheel(0.0, -30.0), Some(over));
    assert!(!taken);
    near(stage.draw(None).formulas()[0].1.x, stage.at.x);
    // Sideways moves the line, and the page does not get the event.
    let (_, taken) = stage.send(wheel(-80.0, 5.0), Some(over));
    assert!(taken);
    let drawn = stage.draw(None);
    near(drawn.formulas()[0].1.x, stage.at.x - 80.0);
    assert!(thumb(&drawn).x > before.x);
    // Never past the end, nor back past the start.
    stage.send(wheel(-10_000.0, 0.0), Some(over));
    let drawn = stage.draw(None);
    near(drawn.formulas()[0].1.x, stage.at.x - reach);
    near(thumb(&drawn).x + thumb(&drawn).width, stage.at.x + 320.0);
    // At its end the comma after the formula is in view.
    let comma = drawn
        .texts()
        .into_iter()
        .map(|(at, _)| at.x)
        .fold(0.0, f32::max);
    assert!(comma < stage.at.x + 320.0);
    stage.send(wheel(10_000.0, 0.0), Some(over));
    near(stage.draw(None).formulas()[0].1.x, stage.at.x);
    // A wheel over another line of the paragraph is not taken.
    let (_, taken) = stage.send(wheel(-80.0, 0.0), Some(Point::new(100.0, 5.0)));
    assert!(!taken);
    // With Shift, a mouse wheel's notches go sideways (on macOS the
    // system has turned them already).
    stage.send(
        Event::Keyboard(keyboard::Event::ModifiersChanged(
            keyboard::Modifiers::SHIFT,
        )),
        None,
    );
    let notch = Event::Mouse(mouse::Event::WheelScrolled {
        delta: if cfg!(target_os = "macos") {
            mouse::ScrollDelta::Lines { x: -1.0, y: 0.0 }
        } else {
            mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 }
        },
    });
    let (_, taken) = stage.send(notch, Some(over));
    assert!(taken);
    near(stage.draw(None).formulas()[0].1.x, stage.at.x - 60.0);
}

#[test]
fn a_line_that_scrolls_can_be_dragged_and_a_drag_is_no_click() {
    let inlines = [run("The sum "), formula(WIDE), run(".")];
    let content = body(&inlines);
    let mut stage = Stage::of(&content, 320.0);
    let k = math_at(&content, 0);
    let on = stage.middle(k, 0);
    let on = Point::new(200.0, on.y);
    // A click copies the formula's source.
    assert_eq!(stage.click(on), [Said::Math(WIDE.into())]);
    // Press, move 120 to the left, release: the line moved, nothing said.
    let (_, taken) = stage.send(press(), Some(on));
    assert!(taken);
    let to = Point::new(80.0, on.y + 3.0);
    let (_, taken) = stage.send(moved(), Some(to));
    assert!(taken);
    assert_eq!(stage.pointer(to), mouse::Interaction::Grabbing);
    let (said, _) = stage.send(release(), Some(to));
    assert!(said.is_empty());
    near(stage.draw(None).formulas()[0].1.x, stage.at.x - 120.0);
    assert_eq!(stage.pointer(to), mouse::Interaction::Pointer);
    // Where it was dragged to, the formula still answers under the pointer.
    assert_eq!(stage.click(to), [Said::Math(WIDE.into())]);
    // A wider window: the formula fits, nothing scrolls, nothing is kept.
    stage.again(4000.0);
    assert!(stage.laid().lines.iter().all(|l| !l.scrolls));
    assert!(stage.state().offsets.is_empty());
    assert!(stage.draw(None).layers.is_empty());
}

#[test]
fn a_link_answers_on_every_line_it_wraps_to() {
    let inlines = [
        run("Read about "),
        link("the laws of planetary motion", "/mechanics/keplers-laws"),
        run(" and "),
        link("anchors", "#area"),
        run(" first."),
    ];
    let content = body(&inlines);
    let mut stage = Stage::of(&content, 150.0);
    let (first, last) = (word_at(&content, "the"), word_at(&content, "motion"));
    let line_of = |stage: &Stage<'_>, item: usize| {
        let laid = stage.laid();
        laid.lines
            .iter()
            .position(|l| laid.placed[l.placed.clone()].iter().any(|p| p.item == item))
            .unwrap()
    };
    assert!(
        line_of(&stage, last) > line_of(&stage, first),
        "the link wraps"
    );
    for item in first..=last {
        let at = stage.middle(item, 0);
        assert_eq!(
            stage.click(at),
            [Said::Link("/mechanics/keplers-laws".into())]
        );
        assert_eq!(stage.pointer(at), mouse::Interaction::Pointer);
    }
    // The other link says its own target, as the page wrote it.
    let at = stage.middle(word_at(&content, "anchors"), 0);
    assert_eq!(stage.click(at), [Said::Link("#area".into())]);
    // Plain words answer nothing.
    let plain = stage.middle(word_at(&content, "Read"), 0);
    assert!(stage.click(plain).is_empty());
    assert_eq!(stage.pointer(plain), mouse::Interaction::None);
    // Pressed on the link and released elsewhere: no click.
    let on = stage.middle(first, 0);
    stage.send(press(), Some(on));
    let (said, _) = stage.send(release(), Some(plain));
    assert!(said.is_empty());
    // Pressed elsewhere and released on the link: none either.
    stage.send(press(), Some(plain));
    let (said, _) = stage.send(release(), Some(on));
    assert!(said.is_empty());

    // Under the pointer the whole link is underlined in full colour, on
    // both of its lines; away from it, lighter.
    let full = |r: &Recorder| {
        r.quads()
            .iter()
            .filter(|(b, c)| *c == NIGHT.accent && b.height == 1.0)
            .count()
    };
    let light = Color {
        a: 0.7,
        ..NIGHT.accent
    };
    let resting = stage.draw(None);
    assert_eq!(full(&resting), 0);
    let lines = resting.quads().iter().filter(|(_, c)| *c == light).count();
    assert!(lines >= 3, "one line under each stretch of a link: {lines}");
    stage.send(moved(), Some(on));
    let hovered = stage.draw(None);
    assert_eq!(
        full(&hovered),
        lines - 1,
        "every stretch of this link, not the other's"
    );
    stage.send(Event::Mouse(mouse::Event::CursorLeft), None);
    assert_eq!(full(&stage.draw(None)), 0);
}

#[test]
fn a_link_is_one_line_under_its_words_and_their_spaces() {
    let inlines = [run("See "), link("these three words", "/x"), run(" now.")];
    let content = body(&inlines);
    let stage = Stage::of(&content, 2000.0);
    let drawn = stage.draw(None);
    let light = Color {
        a: 0.7,
        ..NIGHT.accent
    };
    let under: Vec<_> = drawn
        .quads()
        .into_iter()
        .filter(|(_, c)| *c == light)
        .collect();
    assert_eq!(under.len(), 1);
    let laid = stage.laid();
    let (first, last) = (word_at(&content, "these"), word_at(&content, "words"));
    let left = laid.placed[first].rect.x;
    let right = laid.placed[last].rect.x + laid.placed[last].rect.width;
    near(under[0].0.x, stage.at.x + left);
    near(under[0].0.width, right - left);
    // Just under the baseline.
    let baseline = stage.at.y + laid.lines[0].baseline;
    assert!(under[0].0.y > baseline && under[0].0.y < baseline + 4.0);
    // The space between two words of the link is the link too.
    let gap = Point::new(
        (laid.placed[first].rect.x + laid.placed[first].rect.width + laid.placed[first + 1].rect.x)
            / 2.0,
        laid.placed[first].rect.center_y(),
    );
    let mut stage = stage;
    assert_eq!(stage.click(gap), [Said::Link("/x".into())]);
}

#[test]
fn a_link_to_a_page_not_written_is_dashed_and_answers_nothing() {
    let missing = Style {
        link: Some("/not-yet".into()),
        missing: true,
        ..Style::default()
    };
    let inlines = [run("See "), styled("a page to come", missing), run(".")];
    let content = body(&inlines);
    let mut stage = Stage::of(&content, 2000.0);
    let at = stage.middle(word_at(&content, "page"), 0);
    assert!(stage.click(at).is_empty());
    assert_eq!(stage.pointer(at), mouse::Interaction::None);
    let drawn = stage.draw(None);
    let dashes: Vec<Rectangle> = drawn
        .quads()
        .into_iter()
        .filter(|(b, c)| c.r == NIGHT.missing.r && b.height == 1.0)
        .map(|(b, _)| b)
        .collect();
    assert!(dashes.len() > 5, "{} dashes", dashes.len());
    // All of one length, about 4 with 3 between; the first starts where
    // the words do and the last ends where they end.
    let laid = stage.laid();
    let (first, last) = (word_at(&content, "a"), word_at(&content, "come"));
    let left = stage.at.x + laid.placed[first].rect.x;
    let right = stage.at.x + laid.placed[last].rect.x + laid.placed[last].rect.width;
    for dash in &dashes {
        near(dash.width, dashes[0].width);
        assert!(dash.width > 3.0 && dash.width < 5.0, "{}", dash.width);
    }
    near(dashes[0].x, left);
    let end = dashes.last().unwrap();
    assert!((end.x + end.width - right).abs() < 0.05);
    // Its words are in the colour of a missing page.
    assert!(drawn.texts().iter().any(|(_, c)| *c == NIGHT.missing));
}

#[test]
fn a_click_without_a_listener_does_nothing() {
    let inlines = [link("a link", "/x"), run(" and "), formula("x")];
    let content = body(&inlines);
    let mut stage = Stage::new(Flow::new(&content, Ink::of(&NIGHT)), 2000.0);
    for item in [0, math_at(&content, 0)] {
        let at = stage.middle(item, 0);
        let (said, taken) = stage.send(press(), Some(at));
        assert!(said.is_empty() && !taken);
        assert!(stage.send(release(), Some(at)).0.is_empty());
        assert_eq!(stage.pointer(at), mouse::Interaction::None);
    }
}

#[test]
fn a_formula_that_failed_is_drawn_as_its_source_and_copies_it() {
    let bad = "\\frac{a}{";
    let inlines = [run("so "), formula(bad), run(" holds.")];
    let content = body(&inlines);
    let mut stage = Stage::of(&content, 2000.0);
    let drawn = stage.draw(None);
    assert!(drawn.formulas().is_empty());
    assert_eq!(
        drawn
            .texts()
            .iter()
            .filter(|(_, c)| *c == NIGHT.missing)
            .count(),
        1
    );
    let at = stage.middle(word_at(&content, bad), 0);
    assert_eq!(stage.click(at), [Said::Math(bad.into())]);
}

#[test]
fn a_formula_not_typeset_yet_holds_its_place() {
    let inlines = [run("so "), formula("x^2"), run(" holds.")];
    let waiting = Content::new(&inlines, Face::Sans, &Pictures::default());
    let stage = Stage::of(&waiting, 2000.0);
    let drawn = stage.draw(None);
    assert!(drawn.formulas().is_empty());
    let (blank, _) = drawn
        .quads()
        .into_iter()
        .find(|(_, c)| *c == NIGHT.rule)
        .expect("its room");
    assert!(blank.width > 10.0 && blank.height > 5.0);
    // The words on both sides of it.
    assert_eq!(drawn.texts().len(), 2);
}

#[test]
fn night_and_day_change_colours_and_nothing_else() {
    let inlines = [
        run("The area "),
        formula("\\pi a b"),
        run(" follows from "),
        link("Kepler", "/k"),
        run("."),
    ];
    let content = body(&inlines);
    let mut stage = Stage::new(Flow::new(&content, Ink::of(&NIGHT)), 400.0);
    let night = stage.draw(None);
    let words_before: Vec<_> = stage
        .state()
        .measured
        .words
        .iter()
        .flatten()
        .map(|w| w.buffer.clone())
        .collect();
    // The same content in the day's colours, in the same place of the tree.
    stage.flow = Flow::new(&content, Ink::of(&DAY));
    stage.again(400.0);
    let day = stage.draw(None);
    // A formula takes the colour of the text of its palette.
    assert_eq!(night.formulas()[0].2, Some(NIGHT.text));
    assert_eq!(day.formulas()[0].2, Some(DAY.text));
    assert_ne!(NIGHT.text, DAY.text);
    // The same drawing, in the same place.
    assert_eq!(night.formulas()[0].0, day.formulas()[0].0);
    assert_eq!(night.formulas()[0].1, day.formulas()[0].1);
    let places = |r: &Recorder| r.texts().into_iter().map(|(at, _)| at).collect::<Vec<_>>();
    assert_eq!(places(&night), places(&day));
    assert!(night.texts().iter().any(|(_, c)| *c == NIGHT.accent));
    assert!(day.texts().iter().any(|(_, c)| *c == DAY.accent));
    assert!(
        day.texts()
            .iter()
            .all(|(_, c)| *c == DAY.text || *c == DAY.accent)
    );
    // Nothing was measured again for it.
    let words_after: Vec<_> = stage
        .state()
        .measured
        .words
        .iter()
        .flatten()
        .map(|w| w.buffer.clone())
        .collect();
    assert!(
        words_before
            .iter()
            .zip(&words_after)
            .all(|(a, b)| std::sync::Arc::ptr_eq(a, b))
    );
    // A quote's ink: softer text, and its formulas with it.
    stage.flow = Flow::new(&content, Ink::of(&DAY).with_text(DAY.soft));
    stage.again(400.0);
    assert_eq!(stage.draw(None).formulas()[0].2, Some(DAY.soft));
}

#[test]
fn a_text_size_lays_the_paragraph_out_again_and_typesets_nothing() {
    let inlines = [
        run("For an ellipse of semi-axes a and b the area is "),
        formula("\\pi a b"),
        run(", and the period follows from "),
        formula("T^2 \\propto a^3"),
        run("."),
    ];
    let pictures = typeset(&inlines);
    let content = Content::new(&inlines, Face::Sans, &pictures);
    let mut stage = Stage::new(Flow::new(&content, Ink::of(&NIGHT)), 420.0);
    let small = stage.draw(None);
    let (small_lines, small_height) = (stage.laid().lines.len(), stage.bounds().height);
    // The reader's text size at 150 %: the same content, a larger size.
    stage.flow = Flow::new(&content, Ink::of(&NIGHT))
        .size(BODY * 1.5)
        .line_height(BODY * 1.5 * BODY_LINE);
    stage.again(420.0);
    let large = stage.draw(None);
    assert!(stage.laid().lines.len() > small_lines);
    assert!(stage.bounds().height > small_height * 1.5);
    // The formulas are the drawings made once, one and a half times the
    // size; the store was not touched.
    assert_eq!(pictures.len(), 2);
    for (a, b) in small.formulas().iter().zip(large.formulas()) {
        assert_eq!(a.0, b.0);
        near(b.1.width, a.1.width * 1.5);
        near(b.1.height, a.1.height * 1.5);
    }
    check_lines(
        &stage.state().measured.items,
        stage.laid(),
        420.0,
        BODY * 1.5 * BODY_LINE,
    );
    // Back at the first size the first layout comes back.
    stage.flow = Flow::new(&content, Ink::of(&NIGHT));
    stage.again(420.0);
    assert_eq!(stage.laid().lines.len(), small_lines);
    assert_eq!(stage.draw(None).drawn, small.drawn);
}

#[test]
fn the_words_are_measured_once_and_the_lines_broken_once_a_width() {
    let inlines = [
        run("A paragraph of plain words with "),
        formula("x"),
        run(" in it, long enough for a few lines at any width tried here."),
    ];
    let content = body(&inlines);
    let mut stage = Stage::of(&content, 300.0);
    let words = |s: &Stage<'_>| -> Vec<_> {
        s.state()
            .measured
            .words
            .iter()
            .flatten()
            .map(|w| w.buffer.clone())
            .collect()
    };
    let same = |a: &[std::sync::Arc<_>], b: &[std::sync::Arc<_>]| {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| std::sync::Arc::ptr_eq(a, b))
    };
    let first = words(&stage);
    let lines = stage.laid() as *const Laid;
    let rows = stage.laid().lines.len();
    // The same width again (iced asks after every message): nothing is
    // measured, nothing is broken again.
    stage.again(300.0);
    assert!(same(&first, &words(&stage)));
    assert!(std::ptr::eq(lines, stage.laid()));
    // Another width: the same words, broken into other lines.
    stage.again(200.0);
    assert!(same(&first, &words(&stage)));
    assert!(stage.laid().lines.len() > rows);
    assert_eq!(stage.bounds().width, 200.0);
    // Another size: measured again.
    stage.flow = Flow::new(&content, Ink::of(&NIGHT))
        .size(20.0)
        .line_height(34.0);
    stage.again(200.0);
    assert!(!same(&first, &words(&stage)));
    // Another paragraph in the same place: nothing of the old one is kept.
    let other = body(&[run("Other words.")]);
    let mut stage = Stage::of(&content, 300.0);
    stage.send(moved(), Some(Point::new(5.0, 5.0)));
    let mut tree = std::mem::replace(&mut stage.tree, Tree::empty());
    let mut flow: Paragraph<'_> = Flow::new(&other, Ink::of(&NIGHT));
    let node = lay_node(&mut flow, &mut tree, 300.0);
    assert_eq!(
        tree.state.downcast_ref::<State>().measured.words.len(),
        other.pieces().len()
    );
    assert_eq!(node.size().height, (BODY * BODY_LINE).ceil());
}

#[test]
fn only_the_lines_in_view_are_drawn() {
    let text = "word ".repeat(600);
    let inlines = [run(&text), formula("x"), run(" end.")];
    let content = body(&inlines);
    let stage = Stage::of(&content, 300.0);
    let rows = stage.laid().lines.len();
    assert!(rows > 80, "{rows} lines");
    let all = stage.draw(None);
    assert_eq!(all.texts().len(), 601);
    assert_eq!(all.formulas().len(), 1);
    // A window three lines tall in the middle of the paragraph.
    let plain = BODY * BODY_LINE;
    let window = Rectangle::new(
        Point::new(stage.at.x, stage.at.y + 40.0 * plain),
        Size::new(300.0, 3.0 * plain),
    );
    let some = stage.draw(Some(window));
    let per_line = 601 / rows + 1;
    assert!(
        some.texts().len() <= 6 * per_line,
        "{} words drawn",
        some.texts().len()
    );
    assert!(!some.texts().is_empty());
    assert!(some.formulas().is_empty());
    for (at, _) in some.texts() {
        assert!(at.y > window.y - 2.0 * plain && at.y < window.y + window.height + plain);
    }
    // Scrolled away entirely: nothing.
    let away = Rectangle::new(Point::new(stage.at.x, -5000.0), Size::new(300.0, 500.0));
    assert!(stage.draw(Some(away)).drawn.is_empty());
}

#[test]
fn one_line_as_wide_as_its_words_and_lines_centred() {
    let inlines = [run("Semi-major axis "), formula("a")];
    let content = body(&inlines);
    // A cell of a table: one line, as wide as what it holds.
    let cell = Stage::new(Flow::new(&content, Ink::of(&NIGHT)).no_wrap(), 2000.0);
    assert_eq!(cell.laid().lines.len(), 1);
    let width = cell.laid().lines[0].width;
    assert!(width > 100.0);
    assert_eq!(cell.bounds().width, width.ceil());
    assert!(cell.draw(None).layers.is_empty());
    // So is a paragraph with no end to its room (in a table that scrolls
    // sideways): no column to fill, no width without end.
    let free = Stage::new(Flow::new(&content, Ink::of(&NIGHT)), f32::INFINITY);
    assert_eq!(free.laid().lines.len(), 1);
    assert_eq!(free.bounds().width, width.ceil());
    // With less room than that it is still one line: it scrolls.
    let tight = Stage::new(Flow::new(&content, Ink::of(&NIGHT)).no_wrap(), 50.0);
    assert_eq!(tight.laid().lines.len(), 1);
    assert_eq!(tight.bounds().width, 50.0);
    assert_eq!(tight.draw(None).layers.len(), 1);
    // A caption: centred in its column.
    let caption = Stage::new(Flow::new(&content, Ink::of(&NIGHT)).centered(), 400.0);
    let laid = caption.laid();
    near(laid.lines[0].x, (400.0 - width) / 2.0);
    near(laid.placed[0].rect.x, (400.0 - width) / 2.0);
    // A display formula wider than the column starts at its left edge and
    // scrolls; a small one sits in the middle.
    let mut pictures = Pictures::default();
    pictures.typeset(
        &[(WIDE.into(), true), ("x".into(), true)],
        &Macros::built_in(),
    );
    let wide = Content::display(WIDE, &pictures);
    let wide = Stage::new(Flow::new(&wide, Ink::of(&NIGHT)).centered(), 400.0);
    assert!(wide.laid().lines[0].scrolls);
    assert_eq!(wide.laid().placed[0].rect.x, 0.0);
    let small = Content::display("x", &pictures);
    let small = Stage::new(Flow::new(&small, Ink::of(&NIGHT)).centered(), 400.0);
    let rect = small.laid().placed[0].rect;
    near(rect.x + rect.width / 2.0, 200.0);
}

#[test]
fn marks_stand_off_the_baseline_and_struck_text_is_struck() {
    let sup = Style {
        script: blocks::Script::Sup,
        ..Style::default()
    };
    let sub = Style {
        script: blocks::Script::Sub,
        ..Style::default()
    };
    let struck = Style {
        struck: true,
        ..Style::default()
    };
    let inlines = [
        run("10"),
        styled("6", sup),
        run(" and H"),
        styled("2", sub),
        run("O, "),
        styled("two words", struck),
        run("."),
    ];
    let content = body(&inlines);
    let stage = Stage::of(&content, 2000.0);
    let laid = stage.laid();
    let state = stage.state();
    let baseline = stage.at.y + laid.lines[0].baseline;
    let drawn = stage.draw(None);
    let texts = drawn.texts();
    let own = |text: &str| {
        let k = word_at(&content, text);
        texts[k].0.y + state.measured.words[k].as_ref().unwrap().baseline
    };
    // The raised 6 stands 0.35 em above the baseline, the lowered 2 0.2 em
    // below; both are smaller.
    near(own("6"), baseline - 0.35 * BODY);
    near(own("2"), baseline + 0.2 * BODY);
    near(own("10"), baseline);
    near(own("O,"), baseline);
    let six = state.measured.words[word_at(&content, "6")]
        .as_ref()
        .unwrap()
        .width;
    let mut shaper = Shaper::lock();
    near(
        six,
        shaper
            .shape("6", Face::Sans.font(false), false, BODY * 0.75)
            .width,
    );
    drop(shaper);
    // At line height 1.7 neither makes the line taller.
    near(laid.lines[0].bottom - laid.lines[0].top, BODY * BODY_LINE);
    // One line through both struck words, above the baseline.
    let through: Vec<_> = drawn
        .quads()
        .into_iter()
        .filter(|(b, c)| *c == NIGHT.text && b.height == 1.0)
        .collect();
    assert_eq!(through.len(), 1);
    let (two, words) = (word_at(&content, "two"), word_at(&content, "words"));
    let left = laid.placed[two].rect.x;
    let right = laid.placed[words].rect.x + laid.placed[words].rect.width;
    near(through[0].0.width, right - left);
    assert!(through[0].0.y < baseline - 3.0 && through[0].0.y > baseline - 9.0);
}

#[test]
fn a_raised_mark_in_a_tight_line_makes_room_for_itself() {
    let sup = Style {
        script: blocks::Script::Sup,
        ..Style::default()
    };
    let inlines = [run("E = mc"), styled("2", sup)];
    let content = Content::new(&inlines, Face::Serif, &Pictures::default());
    // A heading's line: 30 px at 1.2, tighter than the raised 2 needs?
    let tight = Stage::new(
        Flow::new(&content, Ink::of(&NIGHT))
            .size(30.0)
            .line_height(30.0),
        2000.0,
    );
    let laid = tight.laid();
    let mark = laid.placed[word_at(&content, "2")].rect;
    assert!(
        mark.y >= laid.lines[0].top - 0.01,
        "the mark is inside its line"
    );
    check_lines(&tight.state().measured.items, laid, 2000.0, 30.0);
}

/// The fixture pages of the wiki (credits beside them).
const PAGES: [(&str, &str); 4] = [
    (
        "clausius-statement",
        include_str!("../../../../naturae-wiki/tests/fixtures/page-clausius-statement.json"),
    ),
    (
        "ideal-gas-processes",
        include_str!("../../../../naturae-wiki/tests/fixtures/page-ideal-gas-processes.json"),
    ),
    (
        "keplers-laws",
        include_str!("../../../../naturae-wiki/tests/fixtures/page-keplers-laws.json"),
    ),
    (
        "noethers-theorem-for-fields",
        include_str!(
            "../../../../naturae-wiki/tests/fixtures/pages/noethers-theorem-for-fields.json"
        ),
    ),
];

fn page_blocks(json: &str) -> Vec<Block> {
    let page: serde_json::Value = serde_json::from_str(json).expect("a page");
    blocks::parse(page["html"].as_str().expect("its html")).expect("blocks")
}

/// The size and line height a run is set in, as the website's page styles.
fn set(role: Role) -> (f32, f32) {
    match role {
        Role::Heading(_) => (30.0, 36.0),
        Role::Text | Role::Quoted => (BODY, BODY * BODY_LINE),
        Role::Cell | Role::HeadCell => (16.0, 16.0 * BODY_LINE),
        Role::Caption => (15.0, 22.5),
    }
}

/// Every content of a page, typeset, with the size it is set in.
fn contents(blocks: &[Block], pictures: &mut Pictures) -> Vec<(Content, f32, f32)> {
    pictures.typeset(&blocks::formulas(blocks), &Macros::built_in());
    runs(blocks)
        .into_iter()
        .map(|run| match run {
            Run::Text(role, inlines) => {
                let (size, line) = set(role);
                (Content::new(inlines, role.face(), pictures), size, line)
            }
            Run::Display(tex) => (Content::display(tex, pictures), BODY, BODY * BODY_LINE),
        })
        .collect()
}

#[test]
fn every_fixture_page_lays_out_at_any_width_and_size() {
    for (name, json) in PAGES {
        let blocks = page_blocks(json);
        let wanted = blocks::formulas(&blocks).len();
        let mut pictures = Pictures::default();
        let contents = contents(&blocks, &mut pictures);
        assert_eq!(pictures.failures().count(), 0, "{name}");
        for zoom in [0.9, 1.0, 1.5] {
            for width in [240.0, 420.0, 756.0] {
                let mut formulas = 0;
                for (content, size, line) in &contents {
                    assert!(!content.waits());
                    let flow = Flow::new(content, Ink::of(&NIGHT))
                        .size(size * zoom)
                        .line_height(line * zoom);
                    let stage = Stage::new(flow, width);
                    let (laid, items) = (stage.laid(), &stage.state().measured.items);
                    check_lines(items, laid, width, line * zoom);
                    formulas += items.iter().filter(|i| i.kind == Kind::Math).count();
                    // Everything in the column is drawn, and nothing
                    // outside it unless inside a layer that cuts it off.
                    let drawn = stage.draw(None);
                    let scrolled = laid.lines.iter().filter(|l| l.scrolls).count();
                    assert_eq!(drawn.layers.len(), scrolled, "{name}");
                    // What a line that scrolls holds past the column's edge
                    // is not drawn until it is scrolled to.
                    let in_view = laid
                        .lines
                        .iter()
                        .flat_map(|l| laid.placed[l.placed.clone()].iter().map(move |p| (l, p)))
                        .filter(|(l, p)| !l.scrolls || p.rect.x < width)
                        .count();
                    assert_eq!(drawn.texts().len() + drawn.formulas().len(), in_view);
                    for layer in &drawn.layers {
                        assert!(layer.x >= stage.at.x && layer.width <= width + 0.01);
                    }
                    if scrolled == 0 {
                        for (_, bounds, _) in drawn.formulas() {
                            assert!(bounds.x + bounds.width <= stage.at.x + width + 0.02);
                        }
                    }
                }
                // No formula of the page is lost on the way.
                assert_eq!(formulas, wanted, "{name} at {width}");
            }
        }
    }
}

/// Lays out every content of a page as iced would at a width: the time it
/// takes, and the page's height.
fn lay_page(contents: &[(Content, f32, f32)], trees: &mut [Tree], width: f32) -> (Duration, f32) {
    let renderer = Recorder::default();
    let limits = Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
    let mut height = 0.0;
    let started = Instant::now();
    for ((content, size, line), tree) in contents.iter().zip(trees.iter_mut()) {
        let mut flow: Paragraph<'_> = Flow::new(content, Ink::of(&NIGHT))
            .size(*size)
            .line_height(*line);
        height += widget(&mut flow)
            .layout(tree, &renderer, &limits)
            .size()
            .height;
    }
    (started.elapsed(), height)
}

fn fresh_trees(contents: &[(Content, f32, f32)]) -> Vec<Tree> {
    contents
        .iter()
        .map(|(content, ..)| {
            let mut flow: Paragraph<'_> = Flow::new(content, Ink::of(&NIGHT));
            Tree::new(&*widget(&mut flow))
        })
        .collect()
}

fn median(mut times: Vec<Duration>) -> Duration {
    times.sort();
    times[times.len() / 2]
}

/// How long a page takes to lay out, printed. Run in a release build:
///
/// ```text
/// cargo test --release -p naturae-app --lib -- --ignored --nocapture layout_time
/// ```
///
/// The plan asks for a page of 180 formulas in under 8 ms. The page of the
/// wiki with the most formulas that this repository holds has 74, and the
/// four fixture pages have 148 between them; so three things are measured:
/// that page, the four as one page, and the four with two of them again
/// (181 formulas). Each at three widths: first with nothing measured
/// before (every word shaped, the lines broken), then with only the width
/// changed (what a window being resized asks for at every step), then
/// with nothing changed (what iced asks for after every message).
#[test]
#[ignore = "a measurement: run it in a release build"]
fn layout_time_of_the_heaviest_pages() {
    shape::load_fonts();
    let noether = page_blocks(PAGES[3].1);
    let all: Vec<Block> = PAGES
        .iter()
        .flat_map(|(_, json)| page_blocks(json))
        .collect();
    let more: Vec<Block> = PAGES
        .iter()
        .chain([&PAGES[0], &PAGES[2]])
        .flat_map(|(_, json)| page_blocks(json))
        .collect();
    let mut cold = true;
    for (name, blocks) in [
        ("the heaviest page", &noether),
        ("the four pages as one", &all),
        ("the four pages and two again", &more),
    ] {
        let mut pictures = Pictures::default();
        let started = Instant::now();
        let contents = contents(blocks, &mut pictures);
        let made = started.elapsed();
        let formulas = blocks::formulas(blocks).len();
        let pieces: usize = contents.iter().map(|(c, ..)| c.pieces().len()).sum();
        println!(
            "{name}: {formulas} formulas ({} distinct), {} paragraphs, {pieces} words and formulas; \
             typeset and made into contents once in {made:.2?}",
            pictures.len(),
            contents.len(),
        );
        if std::mem::take(&mut cold) {
            // The first layout of the process: the font system has looked
            // nothing up yet.
            let (first, _) = lay_page(&contents, &mut fresh_trees(&contents), 756.0);
            println!("  the first layout of all, nothing looked up before: {first:.2?}");
            assert!(first < Duration::from_millis(8), "{first:?}");
        }
        for width in [420.0, 756.0, 1100.0] {
            let mut first = Vec::new();
            let mut resized = Vec::new();
            let mut unchanged = Vec::new();
            let mut height = 0.0;
            for _ in 0..25 {
                let mut trees = fresh_trees(&contents);
                let (time, tall) = lay_page(&contents, &mut trees, width);
                first.push(time);
                height = tall;
                // A resize: one pixel narrower, then back.
                let (narrower, _) = lay_page(&contents, &mut trees, width - 1.0);
                let (back, _) = lay_page(&contents, &mut trees, width);
                resized.push(narrower.max(back));
                unchanged.push(lay_page(&contents, &mut trees, width).0);
            }
            let (first, resized, unchanged) = (median(first), median(resized), median(unchanged));
            println!(
                "  width {width:>6}: first layout {first:>9.2?}, after a resize {resized:>9.2?}, \
                 unchanged {unchanged:>9.2?}; the page is {height:.0} px tall"
            );
            assert!(
                first < Duration::from_millis(8),
                "{name} at {width}: {first:?}"
            );
            assert!(
                resized < Duration::from_millis(8),
                "{name} at {width}: {resized:?}"
            );
        }
    }
}

/// Every distinct formula of the wiki, in running text, laid out and drawn
/// (into the recorder) at three widths. The list is not in the repository:
/// its path is given in `NATURAE_FORMULA_CENSUS`, one JSON string a line.
///
/// ```text
/// NATURAE_FORMULA_CENSUS=/path/to/list.txt cargo test --release -p naturae-app --lib \
///     -- --ignored --nocapture every_formula_of_the_wiki
/// ```
#[test]
#[ignore = "needs the list of the wiki's formulas, which is not in the repository"]
fn every_formula_of_the_wiki_in_running_text() {
    let path = std::env::var("NATURAE_FORMULA_CENSUS")
        .expect("NATURAE_FORMULA_CENSUS names the list of formulas");
    let list = std::fs::read_to_string(path).expect("the list");
    let formulas: Vec<String> = list
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str::<String>(l).expect("a JSON string a line"))
        .collect();
    shape::load_fonts();
    let mut pictures = Pictures::default();
    let started = Instant::now();
    let inline: Vec<_> = formulas.iter().map(|f| (f.clone(), false)).collect();
    pictures.typeset(&inline, &Macros::built_in());
    println!(
        "{} formulas typeset as inline formulas in {:.2?}, {} failed",
        pictures.len(),
        started.elapsed(),
        pictures.failures().count()
    );
    assert_eq!(pictures.failures().count(), 0);
    // How many are wider than the reading column, at the text sizes of the
    // setting: those scroll.
    let em = BODY * MATH_SCALE;
    for (zoom, column) in [(0.9, 756.0), (1.0, 756.0), (1.5, 756.0), (1.0, 420.0)] {
        let wider = formulas
            .iter()
            .filter(|f| match pictures.get(f, false) {
                Some(Ok(p)) => p.width * em * zoom > column,
                _ => false,
            })
            .count();
        println!(
            "  wider than a {column} px column at {:.0} % text: {wider}",
            zoom * 100.0
        );
    }
    // Paragraphs of twelve formulas with words between them.
    let paragraphs: Vec<Vec<Inline>> = formulas
        .chunks(12)
        .map(|chunk| {
            let mut inlines = vec![run("Consider the following, in order: ")];
            for (n, tex) in chunk.iter().enumerate() {
                inlines.push(formula(tex));
                inlines.push(run(if n % 3 == 0 {
                    ", which gives "
                } else {
                    "; then ("
                }));
                if n % 3 != 0 {
                    inlines.push(formula(tex));
                    inlines.push(run(") and "));
                }
            }
            inlines.push(run("nothing more."));
            inlines
        })
        .collect();
    let contents: Vec<(Content, f32, f32)> = paragraphs
        .iter()
        .map(|inlines| {
            (
                Content::new(inlines, Face::Sans, &pictures),
                BODY,
                BODY * BODY_LINE,
            )
        })
        .collect();
    for width in [420.0, 756.0, 1100.0] {
        let mut trees = fresh_trees(&contents);
        let (first, height) = lay_page(&contents, &mut trees, width);
        let (resized, _) = lay_page(&contents, &mut trees, width - 1.0);
        let mut scrolled = 0;
        let mut placed = 0;
        let started = Instant::now();
        for ((content, ..), tree) in contents.iter().zip(&trees) {
            let state = tree.state.downcast_ref::<State>();
            let laid = &state.laid.as_ref().unwrap().laid;
            check_lines(&state.measured.items, laid, width - 1.0, BODY * BODY_LINE);
            scrolled += laid.lines.iter().filter(|l| l.scrolls).count();
            placed += laid.placed.len();
            assert!(!content.waits());
        }
        println!(
            "  width {width:>6}: {} paragraphs, {placed} boxes, {scrolled} lines that scroll, \
             {height:.0} px tall; first layout {first:.2?}, after a resize {resized:.2?}, \
             rules checked in {:.2?}",
            contents.len(),
            started.elapsed()
        );
    }
}
