//! Where the words and formulas of a paragraph go: lines, baselines and
//! boxes, worked out from sizes alone. Nothing here shapes text or draws;
//! the widget measures, calls [`lay_out`], and draws what comes back.
//!
//! The rules:
//!
//! - A line ends only where an item says a line may end before it
//!   ([`Item::breaks`]): at a space, after a hyphen. What lies between two
//!   such places is a *run* and stays on one line: a formula with the comma
//!   after it, a word with its bracket.
//! - Lines are filled greedily. A space at the start of a line is dropped.
//! - Every item of a line sits on the line's baseline. A line is at least
//!   as tall as the strut (a line of plain text); an item that
//!   [`Item::raises`] (a tall formula, a raised mark) pushes the line's top
//!   or bottom out, so it never reaches into the lines beside it.
//! - A run wider than the column is taken apart at its items; closing
//!   punctuation stays with what it follows and an opening bracket with
//!   what follows it. A word wider than the column is cut at characters
//!   ([`chop`]). A formula wider than the column cannot be cut: it gets a
//!   line of its own, and that line scrolls sideways ([`Line::scrolls`]).
//! - Whatever still does not fit (one character wider than the column)
//!   makes its line scroll too: nothing is ever placed outside the column
//!   without a way to reach it.

use std::ops::Range;

use iced::{Point, Rectangle, Size};

/// Sizes are compared with this much slack, for sums of fractions.
const SLACK: f32 = 0.01;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Word,
    Math,
    /// A forced end of line (`<br>`).
    Break,
}

/// One word, formula or break, as the layout sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub width: f32,
    /// How far its box reaches above the baseline, and below it.
    pub above: f32,
    pub below: f32,
    /// Whether that box can make its line taller than the strut. Plain
    /// words do not (the strut is their line); formulas and raised or
    /// lowered words do.
    pub raises: bool,
    /// Room kept between a box that raises and the next line.
    pub clearance: f32,
    /// The width of the space before it; 0 for none.
    pub gap: f32,
    /// Whether a line may end before it.
    pub breaks: bool,
    /// Starts with closing punctuation: never the first thing of a line.
    pub closes: bool,
    /// Only opening punctuation: never the last thing of a line.
    pub opens: bool,
}

impl Item {
    /// A forced end of line.
    pub const BREAK: Item = Item {
        kind: Kind::Break,
        width: 0.0,
        above: 0.0,
        below: 0.0,
        raises: false,
        clearance: 0.0,
        gap: 0.0,
        breaks: false,
        closes: false,
        opens: false,
    };
}

/// What the lines are laid into.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// The column's width; infinite when nothing bounds it.
    pub width: f32,
    /// Whether lines end where the column does. Without it the paragraph
    /// is one line (ended only by a forced break) as wide as its content,
    /// and a line wider than the column scrolls.
    pub wrap: bool,
    /// The box of a line of plain text: above the baseline, and below it.
    pub strut: (f32, f32),
    /// Lines centred in the column.
    pub center: bool,
    /// Room under a line that scrolls, for its thumb.
    pub scroll_room: f32,
}

/// A piece of a word that was cut at characters: bytes `range` of the text
/// of `item`.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub item: usize,
    pub range: Range<usize>,
    pub width: f32,
}

/// Where an item (or a part of one) went, from the paragraph's top left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub item: usize,
    /// The index in [`Laid::parts`] when this is a piece of a cut word.
    pub part: Option<usize>,
    pub rect: Rectangle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub top: f32,
    pub baseline: f32,
    pub bottom: f32,
    /// Its entries in [`Laid::placed`], left to right.
    pub placed: Range<usize>,
    /// Where its content starts and how wide it is.
    pub x: f32,
    pub width: f32,
    /// The content is wider than the column: the line scrolls sideways.
    pub scrolls: bool,
}

impl Line {
    /// How far a line that scrolls can be moved in a column this wide.
    pub fn reach(&self, column: f32) -> f32 {
        if self.scrolls {
            (self.width - column).max(0.0)
        } else {
            0.0
        }
    }
}

/// A paragraph laid out.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Laid {
    pub size: Size,
    pub lines: Vec<Line>,
    pub placed: Vec<Placed>,
    pub parts: Vec<Part>,
}

/// Something under a point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub item: usize,
    pub line: usize,
}

impl Laid {
    /// The line a height falls in.
    pub fn line_at(&self, y: f32) -> Option<usize> {
        let i = self.lines.partition_point(|l| l.bottom <= y);
        (i < self.lines.len() && self.lines[i].top <= y).then_some(i)
    }

    /// The lines that show between two heights, for drawing only those.
    pub fn lines_between(&self, top: f32, bottom: f32) -> Range<usize> {
        let first = self.lines.partition_point(|l| l.bottom < top);
        let end = self.lines.partition_point(|l| l.top <= bottom);
        first..end.max(first)
    }

    /// The item under `point`. `offset` says how far a line that scrolls
    /// has been moved; `joined` whether two neighbours on a line are one
    /// thing (two words of one link), so that the space between them
    /// counts as the first.
    pub fn hit(
        &self,
        point: Point,
        offset: impl Fn(usize) -> f32,
        joined: impl Fn(usize, usize) -> bool,
    ) -> Option<Hit> {
        if point.x < 0.0 || point.x >= self.size.width {
            return None;
        }
        let n = self.line_at(point.y)?;
        let line = &self.lines[n];
        let x = point.x + if line.scrolls { offset(n) } else { 0.0 };
        let placed = &self.placed[line.placed.clone()];
        let within = |r: &Rectangle| point.y >= r.y && point.y < r.y + r.height;
        for (k, p) in placed.iter().enumerate() {
            if !within(&p.rect) {
                continue;
            }
            if x >= p.rect.x && x < p.rect.x + p.rect.width {
                return Some(Hit {
                    item: p.item,
                    line: n,
                });
            }
            if let Some(next) = placed.get(k + 1)
                && x >= p.rect.x + p.rect.width
                && x < next.rect.x
                && within(&next.rect)
                && joined(p.item, next.item)
            {
                return Some(Hit {
                    item: p.item,
                    line: n,
                });
            }
        }
        None
    }
}

/// An entry of the line being filled.
struct Entry {
    item: usize,
    part: Option<usize>,
    x: f32,
    width: f32,
}

struct Builder<'a> {
    items: &'a [Item],
    frame: Frame,
    laid: Laid,
    line: Vec<Entry>,
    x: f32,
    y: f32,
    used: f32,
}

impl Builder<'_> {
    fn run_width(&self, run: Range<usize>) -> f32 {
        let start = run.start;
        run.map(|k| self.items[k].width + if k > start { self.items[k].gap } else { 0.0 })
            .sum()
    }

    fn fits(&self, lead: f32, width: f32) -> bool {
        !self.frame.wrap || self.x + lead + width <= self.frame.width + SLACK
    }

    /// The space before item `k`, were it put on the line now.
    fn lead(&self, k: usize) -> f32 {
        if self.line.is_empty() {
            0.0
        } else {
            self.items[k].gap
        }
    }

    fn push(&mut self, item: usize, part: Option<usize>, width: f32) {
        self.x += self.lead(item);
        self.line.push(Entry {
            item,
            part,
            x: self.x,
            width,
        });
        self.x += width;
    }

    fn place(&mut self, run: Range<usize>) {
        for k in run {
            self.push(k, None, self.items[k].width);
        }
    }

    /// Ends the line being filled, empty or not.
    fn end_line(&mut self) {
        let (mut above, mut below) = self.frame.strut;
        for e in &self.line {
            let item = &self.items[e.item];
            if item.raises {
                above = above.max(item.above + item.clearance);
                below = below.max(item.below + item.clearance);
            }
        }
        let width = self.x;
        let scrolls = self.frame.width.is_finite() && width > self.frame.width + SLACK;
        let x0 = if self.frame.center && self.frame.wrap && self.frame.width.is_finite() && !scrolls
        {
            ((self.frame.width - width) / 2.0).max(0.0)
        } else {
            0.0
        };
        let baseline = self.y + above;
        let first = self.laid.placed.len();
        for e in self.line.drain(..) {
            let item = &self.items[e.item];
            self.laid.placed.push(Placed {
                item: e.item,
                part: e.part,
                rect: Rectangle::new(
                    Point::new(x0 + e.x, baseline - item.above),
                    Size::new(e.width, item.above + item.below),
                ),
            });
        }
        let bottom = baseline + below + if scrolls { self.frame.scroll_room } else { 0.0 };
        self.laid.lines.push(Line {
            top: self.y,
            baseline,
            bottom,
            placed: first..self.laid.placed.len(),
            x: x0,
            width,
            scrolls,
        });
        self.used = self.used.max(width);
        self.y = bottom;
        self.x = 0.0;
    }

    fn new_line_if_started(&mut self) {
        if !self.line.is_empty() {
            self.end_line();
        }
    }

    /// One word of a run that is wider than the column (`end` is where
    /// the run's unbreakable stretch ends): whole where it fits, else on a
    /// new line, else cut at characters.
    fn place_word(&mut self, k: usize, end: usize, chop: &mut dyn FnMut(usize, f32) -> Vec<Part>) {
        let item = self.items[k];
        // The marks that close the word must fit after its last piece.
        let closers: f32 = (k + 1..end)
            .take_while(|c| self.items[*c].closes)
            .map(|c| self.items[c].gap + self.items[c].width)
            .sum();
        let after_opener = self.line.last().is_some_and(|e| self.items[e.item].opens);
        if item.opens && k + 1 < end {
            // A bracket goes where what it opens starts: with the brackets
            // after it, if any, and the first thing that is not one.
            let mut next = 0.0;
            for c in k + 1..end {
                next += self.items[c].gap + self.items[c].width;
                if !self.items[c].opens {
                    break;
                }
            }
            if !after_opener && !self.fits(self.lead(k), item.width + next) {
                self.new_line_if_started();
            }
            self.push(k, None, item.width);
            return;
        }
        // A closing mark never starts a line: it stays, and if it does not
        // fit the line scrolls.
        let stays = item.closes && !self.line.is_empty();
        if stays || self.fits(self.lead(k), item.width + closers) {
            self.push(k, None, item.width);
            return;
        }
        if !after_opener {
            self.new_line_if_started();
        }
        let room = self.frame.width - self.x - self.lead(k) - closers;
        let parts = if item.width <= room + SLACK {
            Vec::new()
        } else {
            chop(k, room.max(1.0))
        };
        if parts.len() < 2 {
            self.push(k, None, item.width);
            return;
        }
        let last = parts.len() - 1;
        for (n, part) in parts.into_iter().enumerate() {
            let width = part.width;
            self.laid.parts.push(Part { item: k, ..part });
            self.push(k, Some(self.laid.parts.len() - 1), width);
            if n < last {
                self.end_line();
            }
        }
    }

    /// A run wider than the column, taken apart at its items.
    fn place_wide(&mut self, run: Range<usize>, chop: &mut dyn FnMut(usize, f32) -> Vec<Part>) {
        let mut a = run.start;
        while a < run.end {
            // Closing punctuation stays with what it follows, and an
            // opening bracket with what follows it.
            let mut b = a + 1;
            while b < run.end && (self.items[b].closes || self.items[b - 1].opens) {
                b += 1;
            }
            let width = self.run_width(a..b);
            if !self.line.is_empty() && !self.fits(self.lead(a), width) {
                self.end_line();
            }
            if self.fits(self.lead(a), width) {
                self.place(a..b);
            } else if (a..b).any(|k| self.items[k].kind == Kind::Math) {
                // A formula cannot be cut: a line of its own, which scrolls.
                self.new_line_if_started();
                self.place(a..b);
                self.end_line();
            } else {
                for k in a..b {
                    self.place_word(k, b, chop);
                }
            }
            a = b;
        }
    }
}

/// Lays `items` out in `frame`. `chop` is asked to cut the text of an item
/// that is a word wider than the column into parts at most that wide (see
/// [`chop`]); fewer than two parts leave the word whole.
pub fn lay_out(
    items: &[Item],
    frame: Frame,
    chop: &mut dyn FnMut(usize, f32) -> Vec<Part>,
) -> Laid {
    let mut b = Builder {
        items,
        frame,
        laid: Laid::default(),
        line: Vec::new(),
        x: 0.0,
        y: 0.0,
        used: 0.0,
    };
    let mut i = 0;
    while i < items.len() {
        if items[i].kind == Kind::Break {
            b.end_line();
            i += 1;
            continue;
        }
        // The run: this item and those after it no line may end before.
        let mut j = i + 1;
        while j < items.len() && items[j].kind != Kind::Break && !items[j].breaks {
            j += 1;
        }
        let width = b.run_width(i..j);
        if !b.line.is_empty() && !b.fits(b.lead(i), width) {
            b.end_line();
        }
        if b.fits(0.0, width) {
            b.place(i..j);
        } else {
            b.place_wide(i..j, chop);
        }
        i = j;
    }
    // A break at the very end adds no empty line.
    b.new_line_if_started();
    // A column is filled; without one, or in one line, the paragraph is
    // as wide as its content, and never wider than the column.
    let width = if frame.wrap && frame.width.is_finite() {
        frame.width
    } else {
        b.used.min(frame.width)
    };
    b.laid.size = Size::new(width, b.y);
    b.laid
}

/// Closing punctuation: a line never starts with it.
pub fn is_closing(c: char) -> bool {
    matches!(
        c,
        ',' | '.'
            | ';'
            | ':'
            | '!'
            | '?'
            | ')'
            | ']'
            | '}'
            | '»'
            | '”'
            | '’'
            | '…'
            | '%'
            | '‰'
            | '°'
            | '′'
            | '″'
            | '›'
    )
}

/// Opening punctuation: a line never ends with it.
pub fn is_opening(c: char) -> bool {
    matches!(c, '(' | '[' | '{' | '«' | '“' | '‘' | '‹' | '¿' | '¡')
}

/// A character that belongs to the one before it: a combining mark, a
/// joiner, a variation selector.
fn continues(c: char) -> bool {
    matches!(
        c,
        '\u{300}'..='\u{36f}'
            | '\u{1ab0}'..='\u{1aff}'
            | '\u{1dc0}'..='\u{1dff}'
            | '\u{20d0}'..='\u{20ff}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{fe20}'..='\u{fe2f}'
            | '\u{200d}'
    )
}

/// Cuts a word that is wider than the column into pieces at most `limit`
/// wide, as measured by `width`: at characters, never before a mark that
/// belongs to the character before it or before closing punctuation, never
/// after an opening bracket. Every piece has at least one character, so a
/// piece is wider than `limit` only when one character is. The ranges are
/// bytes of `text`; `item` of each part is 0 for the caller to set.
pub fn chop(text: &str, limit: f32, mut width: impl FnMut(&str) -> f32) -> Vec<Part> {
    // The places a piece may end: byte offsets, the end of the text last.
    let mut cuts: Vec<usize> = Vec::new();
    let mut before: Option<char> = None;
    for (at, c) in text.char_indices() {
        if let Some(b) = before
            && !continues(c)
            && !is_closing(c)
            && !is_opening(b)
            && b != '\u{200d}'
        {
            cuts.push(at);
        }
        before = Some(c);
    }
    if text.is_empty() {
        return Vec::new();
    }
    cuts.push(text.len());
    let mut parts = Vec::new();
    let mut start = 0;
    let mut next = 0; // index in `cuts` of the first cut after `start`
    while start < text.len() {
        // The last cut whose piece still fits; widths grow with length.
        let (mut lo, mut hi) = (next, cuts.len() - 1);
        let mut best = (cuts[lo], width(&text[start..cuts[lo]]));
        if best.1 <= limit {
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                let w = width(&text[start..cuts[mid]]);
                if w <= limit {
                    lo = mid;
                    best = (cuts[mid], w);
                } else {
                    hi = mid - 1;
                }
            }
        }
        parts.push(Part {
            item: 0,
            range: start..best.0,
            width: best.1,
        });
        start = best.0;
        next = lo + 1;
    }
    parts
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A line of 18 px text at line height 1.7, as the reader's body: the
    /// baseline 21.6 px under the top of the line, 9 px above its bottom.
    pub(crate) const STRUT: (f32, f32) = (21.6, 9.0);
    pub(crate) const SPACE: f32 = 5.0;

    pub(crate) fn frame(width: f32) -> Frame {
        Frame {
            width,
            wrap: true,
            strut: STRUT,
            center: false,
            scroll_room: 8.0,
        }
    }

    /// A word after a space: a line may end before it.
    pub(crate) fn word(width: f32) -> Item {
        Item {
            kind: Kind::Word,
            width,
            above: 18.0,
            below: 5.4,
            raises: false,
            clearance: 0.0,
            gap: SPACE,
            breaks: true,
            closes: false,
            opens: false,
        }
    }

    /// A formula after a space, `above` over the baseline and `below` under.
    pub(crate) fn math(width: f32, above: f32, below: f32) -> Item {
        Item {
            kind: Kind::Math,
            width,
            above,
            below,
            raises: true,
            clearance: 2.0,
            gap: SPACE,
            breaks: true,
            closes: false,
            opens: false,
        }
    }

    /// The same item right after the one before: no space, no line end.
    pub(crate) fn stuck(item: Item) -> Item {
        Item {
            gap: 0.0,
            breaks: false,
            ..item
        }
    }

    /// A comma, a full stop: stuck to what it follows.
    pub(crate) fn mark(width: f32) -> Item {
        Item {
            closes: true,
            ..stuck(word(width))
        }
    }

    fn whole(_: usize, _: f32) -> Vec<Part> {
        Vec::new()
    }

    #[track_caller]
    pub(crate) fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-3, "{a} is not {b}");
    }

    pub(crate) fn lay(items: &[Item], width: f32) -> Laid {
        lay_out(items, frame(width), &mut whole)
    }

    /// The items of each line.
    pub(crate) fn rows(laid: &Laid) -> Vec<Vec<usize>> {
        laid.lines
            .iter()
            .map(|l| {
                laid.placed[l.placed.clone()]
                    .iter()
                    .map(|p| p.item)
                    .collect()
            })
            .collect()
    }

    /// What must hold for any paragraph: every item placed once and in
    /// order, boxes side by side without overlap, every box inside its own
    /// line when it raises, lines one under the other, and nothing outside
    /// the column unless its line scrolls.
    pub(crate) fn check(items: &[Item], laid: &Laid, width: f32) {
        check_lines(items, laid, width, STRUT.0 + STRUT.1);
    }

    /// The same for lines of plain text `plain` tall.
    pub(crate) fn check_lines(items: &[Item], laid: &Laid, width: f32, plain: f32) {
        let mut seen = Vec::new();
        let mut y = 0.0f32;
        for (n, line) in laid.lines.iter().enumerate() {
            assert!(
                (line.top - y).abs() < 0.01,
                "line {n} starts where the last ended"
            );
            assert!(line.top <= line.baseline && line.baseline <= line.bottom);
            y = line.bottom;
            let placed = &laid.placed[line.placed.clone()];
            let mut right = f32::NEG_INFINITY;
            for p in placed {
                assert!(p.rect.x >= right - 0.01, "line {n}: boxes overlap");
                right = p.rect.x + p.rect.width;
                let item = &items[p.item];
                let base = p.rect.y + item.above;
                assert!(
                    (base - line.baseline).abs() < 0.01,
                    "line {n}: off the baseline"
                );
                if item.raises {
                    assert!(p.rect.y >= line.top - 0.01, "line {n}: reaches above");
                    assert!(
                        p.rect.y + p.rect.height <= line.bottom + 0.01,
                        "line {n}: below"
                    );
                }
                if p.part.is_none() || seen.last() != Some(&p.item) {
                    seen.push(p.item);
                }
            }
            if let Some(last) = placed.last() {
                // Nor does a line end with an opening bracket that is
                // stuck to what follows it.
                let next = items.get(last.item + 1);
                let stuck = next.is_some_and(|n| n.kind != Kind::Break && !n.breaks);
                assert!(
                    !(items[last.item].opens && stuck),
                    "line {n} ends with an opening bracket"
                );
            }
            if let Some(first) = placed.first() {
                // A line starts with closing punctuation only when the
                // paragraph does, or after a forced break.
                let forced = first.item == 0 || items[first.item - 1].kind == Kind::Break;
                let cut = first
                    .part
                    .is_some_and(|part| laid.parts[part].range.start > 0);
                assert!(
                    forced || cut || !items[first.item].closes,
                    "line {n} starts with closing punctuation"
                );
            }
            if width.is_finite() && !line.scrolls {
                assert!(right <= width + 0.02, "line {n} leaves the column");
            }
            assert!(
                line.bottom - line.top >= plain - 0.01,
                "line {n} is too short"
            );
        }
        let wanted: Vec<usize> = (0..items.len())
            .filter(|k| items[*k].kind != Kind::Break)
            .collect();
        assert_eq!(seen, wanted, "every item once, in order");
        assert!((laid.size.height - y).abs() < 0.01);
    }

    #[test]
    fn words_fill_lines_and_break_at_spaces() {
        // Five words of 40 with spaces of 5: two fit in 100 (85), three do not (130).
        let items = vec![word(40.0); 5];
        let laid = lay(&items, 100.0);
        assert_eq!(rows(&laid), vec![vec![0, 1], vec![2, 3], vec![4]]);
        // No space at the start of a line; one between words.
        assert_eq!(laid.placed[2].rect.x, 0.0);
        assert_eq!(laid.placed[3].rect.x, 45.0);
        assert_eq!(laid.size.width, 100.0);
        near(laid.size.height, 3.0 * (STRUT.0 + STRUT.1));
        check(&items, &laid, 100.0);
    }

    #[test]
    fn text_and_formulas_share_the_baseline() {
        // A word, a formula taller than text, a word; then a line of text.
        let items = vec![word(40.0), math(30.0, 30.0, 12.0), word(40.0), word(90.0)];
        let laid = lay(&items, 130.0);
        assert_eq!(rows(&laid), vec![vec![0, 1, 2], vec![3]]);
        let base = laid.lines[0].baseline;
        for p in &laid.placed[0..3] {
            near(p.rect.y + items[p.item].above, base);
        }
        // The formula's own box: 30 above the baseline, 12 below.
        near(laid.placed[1].rect.y, base - 30.0);
        near(laid.placed[1].rect.height, 42.0);
        check(&items, &laid, 130.0);
    }

    #[test]
    fn a_tall_formula_raises_its_line_and_no_other() {
        let plain = STRUT.0 + STRUT.1;
        let items = vec![word(90.0), word(40.0), math(30.0, 40.0, 20.0), word(90.0)];
        let laid = lay(&items, 100.0);
        assert_eq!(rows(&laid), vec![vec![0], vec![1, 2], vec![3]]);
        let [first, tall, last] = &laid.lines[..] else {
            panic!("three lines")
        };
        near(first.bottom - first.top, plain);
        near(last.bottom - last.top, plain);
        // 40 + 2 above the baseline, 20 + 2 below: the formula and its
        // clearance, clear of both neighbours.
        near(tall.baseline - tall.top, 42.0);
        near(tall.bottom - tall.baseline, 22.0);
        let formula = laid.placed[2].rect;
        assert!(formula.y >= first.bottom + 2.0 - 0.01);
        assert!(formula.y + formula.height <= last.top - 2.0 + 0.01);
        // The word beside it stays on the baseline, not at the line's top.
        near(laid.placed[1].rect.y, tall.baseline - 18.0);
        check(&items, &laid, 100.0);
    }

    #[test]
    fn a_line_of_formulas_is_as_tall_as_a_line_of_text() {
        // A small formula (x) alone on a line: the strut keeps the rhythm.
        let items = vec![word(90.0), math(10.0, 8.0, 0.0), word(90.0)];
        let laid = lay(&items, 95.0);
        assert_eq!(laid.lines.len(), 3);
        for line in &laid.lines {
            near(line.baseline - line.top, STRUT.0);
            near(line.bottom - line.baseline, STRUT.1);
        }
        check(&items, &laid, 95.0);
    }

    #[test]
    fn a_plain_word_never_makes_a_line_taller() {
        // A fallback glyph with a tall box: the line keeps the strut.
        let tall = Item {
            above: 30.0,
            below: 14.0,
            ..word(40.0)
        };
        let laid = lay(&[tall], 100.0);
        near(laid.size.height, STRUT.0 + STRUT.1);
        // A raised mark does.
        let raised = Item {
            raises: true,
            ..tall
        };
        let laid = lay(&[raised], 100.0);
        near(laid.size.height, 30.0 + 14.0);
    }

    #[test]
    fn punctuation_stays_with_its_formula() {
        // "word word x," is 104 wide. In 100 the "x" alone would still fit
        // on the first line, but not with its comma: both go down.
        let items = vec![word(40.0), word(40.0), math(10.0, 8.0, 0.0), mark(4.0)];
        let laid = lay(&items, 100.0);
        assert_eq!(rows(&laid), vec![vec![0, 1], vec![2, 3]]);
        // The comma touches the formula.
        assert_eq!(laid.placed[3].rect.x, laid.placed[2].rect.x + 10.0);
        check(&items, &laid, 100.0);
        assert_eq!(rows(&lay(&items, 104.0)), vec![vec![0, 1, 2, 3]]);
    }

    #[test]
    fn no_line_starts_with_closing_punctuation() {
        // "word )" written with a space before the bracket: the space is
        // kept, the line does not end there.
        let closer = Item {
            gap: SPACE,
            breaks: false,
            ..mark(6.0)
        };
        let items = vec![word(50.0), word(40.0), closer, word(30.0)];
        // 50 + 5 + 40 = 95 fits in 100, the bracket after it does not.
        let laid = lay(&items, 100.0);
        assert_eq!(rows(&laid), vec![vec![0], vec![1, 2, 3]]);
        assert_eq!(laid.placed[2].rect.x, 45.0);
        check(&items, &laid, 100.0);
    }

    #[test]
    fn a_run_wider_than_the_column_comes_apart_at_its_items() {
        // "(" formula ")" formula "." stuck together, 150 wide in all.
        let open = Item {
            opens: true,
            ..stuck(word(6.0))
        };
        let items = vec![
            word(30.0),
            Item {
                breaks: true,
                gap: SPACE,
                ..open
            },
            stuck(math(60.0, 10.0, 3.0)),
            mark(6.0),
            stuck(math(70.0, 10.0, 3.0)),
            mark(4.0),
        ];
        let laid = lay(&items, 100.0);
        // The bracket stays with the first formula, the full stop with the
        // second; the line ends between the two formulas.
        assert_eq!(rows(&laid), vec![vec![0], vec![1, 2, 3], vec![4, 5]]);
        assert!(laid.lines.iter().all(|l| !l.scrolls));
        check(&items, &laid, 100.0);
    }

    #[test]
    fn a_wide_formula_gets_a_line_of_its_own_that_scrolls() {
        let items = vec![
            word(40.0),
            math(260.0, 12.0, 4.0),
            mark(4.0),
            word(40.0),
            word(40.0),
        ];
        let laid = lay(&items, 100.0);
        assert_eq!(rows(&laid), vec![vec![0], vec![1, 2], vec![3, 4]]);
        let line = &laid.lines[1];
        assert!(line.scrolls);
        assert_eq!(line.width, 264.0);
        assert_eq!(line.reach(100.0), 164.0);
        // Room for the thumb under it; the paragraph is no wider for it.
        near(line.bottom - line.baseline, STRUT.1 + 8.0);
        assert_eq!(laid.size.width, 100.0);
        assert!(!laid.lines[0].scrolls && !laid.lines[2].scrolls);
        assert_eq!(laid.lines[0].reach(100.0), 0.0);
        check(&items, &laid, 100.0);
    }

    #[test]
    fn a_wide_formula_is_whole_when_the_column_is_wide_enough() {
        let items = vec![word(40.0), math(260.0, 12.0, 4.0), mark(4.0)];
        let laid = lay(&items, 320.0);
        assert_eq!(rows(&laid), vec![vec![0, 1, 2]]);
        assert!(!laid.lines[0].scrolls);
    }

    /// Cuts as if every byte were 10 wide.
    fn tens(items: &[Item]) -> impl FnMut(usize, f32) -> Vec<Part> + '_ {
        |k, limit| {
            let text = "x".repeat((items[k].width / 10.0) as usize);
            chop(&text, limit, |s| s.len() as f32 * 10.0)
        }
    }

    #[test]
    fn a_word_wider_than_the_column_is_cut_at_characters() {
        // 23 characters of 10 in a column of 100: 10, 10 and 3.
        let items = vec![word(40.0), word(230.0), word(40.0)];
        let laid = lay_out(&items, frame(100.0), &mut tens(&items));
        assert_eq!(rows(&laid), vec![vec![0], vec![1], vec![1], vec![1, 2]]);
        let ranges: Vec<_> = laid.parts.iter().map(|p| p.range.clone()).collect();
        assert_eq!(ranges, vec![0..10, 10..20, 20..23]);
        assert!(laid.parts.iter().all(|p| p.item == 1));
        // The word after it goes on after the last piece.
        let last = laid.placed.last().unwrap();
        assert_eq!((last.item, last.rect.x), (2, 35.0));
        assert!(laid.lines.iter().all(|l| !l.scrolls));
        check(&items, &laid, 100.0);
    }

    #[test]
    fn the_mark_after_a_cut_word_fits_on_its_last_line() {
        // 20 characters and a full stop: without care the stop would start
        // a line of its own.
        let items = vec![word(200.0), mark(4.0)];
        let laid = lay_out(&items, frame(100.0), &mut tens(&items));
        let ranges: Vec<_> = laid.parts.iter().map(|p| p.range.clone()).collect();
        assert_eq!(ranges, vec![0..9, 9..18, 18..20]);
        assert_eq!(rows(&laid), vec![vec![0], vec![0], vec![0, 1]]);
        check(&items, &laid, 100.0);
    }

    #[test]
    fn what_cannot_be_cut_scrolls() {
        // A word nothing can cut (one glyph wider than the column).
        let items = vec![word(40.0), word(150.0)];
        let laid = lay(&items, 100.0);
        assert_eq!(rows(&laid), vec![vec![0], vec![1]]);
        assert!(laid.lines[1].scrolls);
        check(&items, &laid, 100.0);
    }

    #[test]
    fn an_empty_paragraph_has_no_height() {
        let laid = lay(&[], 100.0);
        assert_eq!(laid.size, Size::new(100.0, 0.0));
        assert!(laid.lines.is_empty());
        assert_eq!(laid.hit(Point::new(5.0, 5.0), |_| 0.0, |_, _| false), None);
        // Without a column to fill it has no width either.
        assert_eq!(lay(&[], f32::INFINITY).size, Size::ZERO);
    }

    #[test]
    fn a_break_ends_the_line() {
        let plain = STRUT.0 + STRUT.1;
        // a <br> b
        let items = vec![word(10.0), Item::BREAK, stuck(word(10.0))];
        let laid = lay(&items, 100.0);
        assert_eq!(rows(&laid), vec![vec![0], vec![2]]);
        assert_eq!(laid.placed[1].rect.x, 0.0);
        check(&items, &laid, 100.0);
        // A break at the end adds no line.
        let laid = lay(&[word(10.0), Item::BREAK], 100.0);
        near(laid.size.height, plain);
        // Two breaks leave an empty line, as tall as a line of text.
        let laid = lay(&[word(10.0), Item::BREAK, Item::BREAK, word(10.0)], 100.0);
        assert_eq!(rows(&laid), vec![vec![0], vec![], vec![3]]);
        near(laid.size.height, 3.0 * plain);
        // A break first leaves the first line empty.
        let laid = lay(&[Item::BREAK, word(10.0)], 100.0);
        assert_eq!(rows(&laid), vec![vec![], vec![1]]);
    }

    #[test]
    fn without_a_column_everything_is_one_line() {
        let items = vec![word(40.0); 20];
        let laid = lay(&items, f32::INFINITY);
        assert_eq!(laid.lines.len(), 1);
        assert_eq!(laid.size.width, 20.0 * 40.0 + 19.0 * SPACE);
        assert!(!laid.lines[0].scrolls);
        check(&items, &laid, f32::INFINITY);
    }

    #[test]
    fn one_line_in_a_column_too_narrow_for_it_scrolls() {
        // A cell of a table: never broken.
        let items = vec![word(40.0); 4];
        let cell = |width: f32| Frame {
            wrap: false,
            center: true,
            ..frame(width)
        };
        // 175 wide. In a wider column it is as wide as its words, and
        // starts at its left edge even when lines are centred.
        let laid = lay_out(&items, cell(300.0), &mut whole);
        assert_eq!(rows(&laid), vec![vec![0, 1, 2, 3]]);
        assert_eq!(laid.size.width, 175.0);
        assert_eq!(laid.placed[0].rect.x, 0.0);
        assert!(!laid.lines[0].scrolls);
        // In a narrower one it is the column's width, and scrolls.
        let laid = lay_out(&items, cell(100.0), &mut whole);
        assert_eq!(rows(&laid), vec![vec![0, 1, 2, 3]]);
        assert_eq!(laid.size.width, 100.0);
        assert!(laid.lines[0].scrolls);
        assert_eq!(laid.lines[0].reach(laid.size.width), 75.0);
        // A forced break still ends its line.
        let items = vec![word(40.0), Item::BREAK, word(40.0)];
        assert_eq!(lay_out(&items, cell(300.0), &mut whole).lines.len(), 2);
    }

    #[test]
    fn centred_lines_sit_in_the_middle() {
        let items = vec![word(40.0), word(40.0), word(40.0)];
        let centred = Frame {
            center: true,
            ..frame(100.0)
        };
        let laid = lay_out(&items, centred, &mut whole);
        // 85 wide in 100, then 40 in 100.
        assert_eq!(laid.lines[0].x, 7.5);
        assert_eq!(laid.placed[0].rect.x, 7.5);
        assert_eq!(laid.placed[2].rect.x, 30.0);
        // A line that scrolls starts at the left.
        let wide = lay_out(&[math(300.0, 10.0, 3.0)], centred, &mut whole);
        assert_eq!(wide.placed[0].rect.x, 0.0);
    }

    /// A link of three words (items 1 to 3) that wraps after its second.
    fn wrapped_link() -> (Vec<Item>, Laid) {
        let items = vec![word(30.0), word(30.0), word(30.0), word(30.0), word(30.0)];
        let laid = lay(&items, 100.0);
        assert_eq!(rows(&laid), vec![vec![0, 1, 2], vec![3, 4]]);
        (items, laid)
    }

    #[test]
    fn a_link_is_hit_on_every_line_it_wraps_to() {
        let (_, laid) = wrapped_link();
        let link = |a: usize, b: usize| (1..=3).contains(&a) && (1..=3).contains(&b);
        let at = |x: f32, y: f32| laid.hit(Point::new(x, y), |_| 0.0, link).map(|h| h.item);
        let first = laid.lines[0].baseline - 5.0;
        let second = laid.lines[1].baseline - 5.0;
        // Its two words on the first line, and the space between them.
        assert_eq!(at(40.0, first), Some(1));
        assert_eq!(at(75.0, first), Some(2));
        assert_eq!(at(67.0, first), Some(1));
        // Its last word, on the second line.
        assert_eq!(at(10.0, second), Some(3));
        assert_eq!(
            laid.hit(Point::new(10.0, second), |_| 0.0, link)
                .unwrap()
                .line,
            1
        );
        // The space before the link is not the link, nor the space after.
        assert_eq!(at(32.0, first), None);
        assert_eq!(at(32.0, second), None);
        // The word before and the word after are themselves.
        assert_eq!(at(10.0, first), Some(0));
        assert_eq!(at(40.0, second), Some(4));
        // The blank at the end of the second line, and outside the paragraph.
        assert_eq!(at(80.0, second), None);
        assert_eq!(at(-1.0, first), None);
        assert_eq!(at(100.0, first), None);
        assert_eq!(at(10.0, laid.size.height), None);
        assert_eq!(at(10.0, -0.5), None);
        // Above the letters of a word (the leading of the line) is no hit.
        assert_eq!(at(40.0, laid.lines[0].top + 1.0), None);
    }

    #[test]
    fn a_formula_is_hit_in_its_box_wherever_its_line_scrolled_to() {
        let items = vec![word(40.0), math(260.0, 12.0, 4.0), mark(4.0), word(40.0)];
        let laid = lay(&items, 100.0);
        let y = laid.lines[1].baseline - 2.0;
        let none = |_: usize, _: usize| false;
        let at = |x: f32, off: f32| laid.hit(Point::new(x, y), |_| off, none).map(|h| h.item);
        assert_eq!(at(50.0, 0.0), Some(1));
        // Scrolled to its end, the comma is under the pointer at the right.
        assert_eq!(at(98.0, 164.0), Some(2));
        assert_eq!(at(50.0, 164.0), Some(1));
        // What scrolled out of the column cannot be hit there.
        assert_eq!(at(150.0, 0.0), None);
        // The offset of one line does not move another.
        let first = laid.lines[0].baseline - 2.0;
        assert_eq!(
            laid.hit(Point::new(10.0, first), |_| 164.0, none)
                .map(|h| h.item),
            Some(0)
        );
    }

    #[test]
    fn only_the_lines_in_view_are_named() {
        let items = vec![word(90.0); 50];
        let laid = lay(&items, 100.0);
        let plain = STRUT.0 + STRUT.1;
        assert_eq!(laid.lines.len(), 50);
        // A window from the middle of line 10 to the middle of line 12.
        assert_eq!(laid.lines_between(10.5 * plain, 12.5 * plain), 10..13);
        assert_eq!(laid.lines_between(-50.0, -1.0), 0..0);
        assert_eq!(laid.lines_between(60.0 * plain, 70.0 * plain), 50..50);
        assert_eq!(laid.lines_between(f32::NEG_INFINITY, f32::INFINITY), 0..50);
        assert_eq!(laid.line_at(10.5 * plain), Some(10));
        assert_eq!(laid.line_at(50.0 * plain), None);
    }

    #[test]
    fn chop_cuts_at_characters_never_inside_one() {
        let ten = |s: &str| s.chars().count() as f32 * 10.0;
        let cut = |text: &str, limit: f32| -> Vec<String> {
            chop(text, limit, ten)
                .into_iter()
                .map(|p| text[p.range].to_string())
                .collect()
        };
        assert_eq!(cut("abcdefgh", 30.0), ["abc", "def", "gh"]);
        // Letters of more than one byte.
        assert_eq!(cut("àèìòùé", 20.0), ["àè", "ìò", "ùé"]);
        // A combining accent stays with its letter (e + U+0301).
        assert_eq!(cut("ae\u{301}b", 20.0), ["a", "e\u{301}", "b"]);
        // No piece starts with closing punctuation or ends with an opening
        // bracket, even when that makes a piece too wide.
        assert_eq!(cut("ab).cd", 20.0), ["a", "b).", "cd"]);
        assert_eq!(cut("ab(cd", 30.0), ["ab", "(cd"]);
        // Narrower than one character: one character each.
        assert_eq!(cut("abc", 1.0), ["a", "b", "c"]);
        assert_eq!(cut("", 10.0), Vec::<String>::new());
        assert_eq!(cut("abc", 100.0), ["abc"]);
        // The widths are those measured.
        let parts = chop("abcde", 20.0, ten);
        assert_eq!(
            parts.iter().map(|p| p.width).collect::<Vec<_>>(),
            [20.0, 20.0, 10.0]
        );
    }

    /// A small generator of numbers that are the same on every run.
    pub(crate) struct Dice(pub u64);

    impl Dice {
        pub(crate) fn roll(&mut self, sides: u64) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.0 >> 33) % sides
        }
    }

    #[test]
    fn any_mix_of_text_formulas_and_marks_keeps_the_rules() {
        let mut dice = Dice(7);
        for round in 0..400 {
            let n = dice.roll(60) as usize;
            let mut items = Vec::with_capacity(n);
            for k in 0..n {
                let mut item = match dice.roll(10) {
                    0..=5 => word(8.0 + dice.roll(90) as f32),
                    6 | 7 => math(
                        6.0 + dice.roll(if round % 5 == 0 { 400 } else { 80 }) as f32,
                        6.0 + dice.roll(40) as f32,
                        dice.roll(20) as f32,
                    ),
                    8 => mark(4.0),
                    _ => Item::BREAK,
                };
                if item.kind != Kind::Break && (k == 0 || dice.roll(4) == 0) {
                    item = stuck(item);
                }
                if item.kind == Kind::Word && !item.closes && dice.roll(15) == 0 {
                    item.opens = true;
                }
                items.push(item);
            }
            for width in [30.0, 100.0, 240.0, 756.0, f32::INFINITY] {
                let laid = lay_out(&items, frame(width), &mut tens(&items));
                check(&items, &laid, width);
            }
        }
    }
}
