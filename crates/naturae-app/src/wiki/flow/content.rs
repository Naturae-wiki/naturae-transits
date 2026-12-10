//! What a paragraph holds, before any size is known: the words of a run of
//! [`Inline`]s, each with its face and its part in the sentence, and the
//! formulas, each with its drawing. A [`Content`] is made once, when a page
//! is opened or its formulas arrive, and kept; the widget borrows it at
//! every frame. Neither a theme nor a text size is in it, so changing
//! either makes no new content and typesets nothing again.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use iced::advanced::svg;
use iced::{Color, Font};
use naturae_wiki::blocks::{Block, Inline, Script, Style};
use naturae_wiki::math::{self, Failed, Formula, Macros};

use super::layout::{is_closing, is_opening};
use crate::style::{self, Tokens};
use crate::text as words;

/// Inline code, and the source of a formula that could not be typeset, are
/// this much smaller than the text around them.
pub const CODE_SCALE: f32 = 0.9;
/// Raised and lowered text (`<sup>`, `<sub>`, the mark of a footnote): its
/// size, and how far its baseline moves, in em of the text around it.
pub const SCRIPT_SCALE: f32 = 0.75;
pub const SUP_RISE: f32 = 0.35;
pub const SUB_RISE: f32 = -0.2;
/// Room at each end of a run of inline code, inside its ground, in em.
pub const CODE_PAD: f32 = 0.25;

/// The faces of the reader: the font files the app carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    /// Hanken Grotesk: the text.
    Sans,
    /// Newsreader: headings.
    Serif,
    /// JetBrains Mono: code.
    Mono,
}

impl Face {
    /// The font of this face. `strong` is the Medium cut of Hanken Grotesk,
    /// the heaviest the app carries; the other two faces have one weight.
    /// (Asking cosmic-text for a weight no file has is not safe: for Bold
    /// it leaves the family and takes a system font.)
    pub fn font(self, strong: bool) -> Font {
        match (self, strong) {
            (Face::Sans, false) => style::SANS,
            (Face::Sans, true) => style::SANS_MEDIUM,
            (Face::Serif, _) => style::SERIF,
            (Face::Mono, _) => style::MONO,
        }
    }
}

/// The colour a word takes; which colour that is, the widget is told when
/// it draws ([`Ink`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tone {
    Text,
    Strong,
    Link,
    /// A link to a page not written yet.
    Missing,
    /// The source of a formula that could not be typeset.
    Error,
    Muted,
}

/// The colours of one paragraph.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ink {
    /// Text, and formulas: a formula is tinted with the colour of the text
    /// it stands in.
    pub text: Color,
    pub strong: Color,
    pub link: Color,
    pub missing: Color,
    pub error: Color,
    pub muted: Color,
    /// The ground of inline code.
    pub code: Color,
    /// The thumb of a line that scrolls, and a formula not typeset yet.
    pub rule: Color,
}

impl Ink {
    /// The colours of body text in a palette.
    pub fn of(t: &Tokens) -> Self {
        Ink {
            text: t.text,
            strong: t.strong,
            link: t.accent,
            missing: t.missing,
            error: t.missing,
            muted: t.muted,
            code: t.code_bg,
            rule: t.rule,
        }
    }

    /// The same with another colour for the text and its formulas: a
    /// heading (`strong`), a quote (`soft`), a caption (`muted`).
    pub fn with_text(self, text: Color) -> Self {
        Ink { text, ..self }
    }

    pub fn tone(&self, tone: Tone) -> Color {
        match tone {
            Tone::Text => self.text,
            Tone::Strong => self.strong,
            Tone::Link => self.link,
            Tone::Missing => self.missing,
            Tone::Error => self.error,
            Tone::Muted => self.muted,
        }
    }
}

/// A typeset formula, ready to draw. Sizes are in em of the math font.
#[derive(Debug, Clone)]
pub struct Picture {
    pub handle: svg::Handle,
    pub width: f32,
    pub height: f32,
    /// How far it goes below the baseline.
    pub depth: f32,
    /// What a screen reader would say (kept for an accessibility tree).
    pub speech: String,
}

impl Picture {
    pub fn new(formula: Formula) -> Self {
        Picture {
            handle: svg::Handle::from_memory(formula.svg),
            width: formula.width,
            height: formula.height,
            depth: formula.depth,
            speech: formula.speech,
        }
    }
}

/// The formulas of the pages in hand: each typeset once, each with one
/// drawing the renderer keeps by its handle.
#[derive(Debug, Clone, Default)]
pub struct Pictures {
    map: HashMap<(String, bool), Result<Picture, Failed>>,
}

impl Pictures {
    /// Typesets, here and now, every formula of `list` (`(tex, display)`,
    /// as [`naturae_wiki::blocks::formulas`] lists them) not typeset yet.
    pub fn typeset(&mut self, list: &[(String, bool)], macros: &Macros) {
        for (tex, display) in list {
            if !self.map.contains_key(&(tex.clone(), *display)) {
                self.insert(tex, *display, math::typeset(tex, *display, macros));
            }
        }
    }

    /// Keeps a formula typeset elsewhere (on another thread).
    pub fn insert(&mut self, tex: &str, display: bool, done: Result<Formula, Failed>) {
        self.map
            .insert((tex.to_string(), display), done.map(Picture::new));
    }

    /// A formula's drawing, or why there is none; `None` when it was never
    /// typeset.
    pub fn get(&self, tex: &str, display: bool) -> Option<&Result<Picture, Failed>> {
        self.map.get(&(tex.to_string(), display))
    }

    /// Lets go of every formula that is not in `list`.
    pub fn keep_only(&mut self, list: &[(String, bool)]) {
        let keep: std::collections::HashSet<&(String, bool)> = list.iter().collect();
        self.map.retain(|key, _| keep.contains(key));
    }

    /// The formulas shown as their source, for the debug log.
    pub fn failures(&self) -> impl Iterator<Item = &Failed> {
        self.map.values().filter_map(|r| r.as_ref().err())
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// The line under a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Under {
    None,
    /// A link.
    Line,
    /// A link to a page not written yet.
    Dashes,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub face: Face,
    pub strong: bool,
    /// Emphasis. No italic file is carried: the upright letters are slanted
    /// when drawn, as a browser does without an italic.
    pub slant: bool,
    /// Its size, in em of the paragraph's text.
    pub scale: f32,
    /// How far its baseline is above the line's, in em of the paragraph's
    /// text.
    pub rise: f32,
    pub tone: Tone,
    pub under: Under,
    pub struck: bool,
    /// Inline code: drawn on a ground.
    pub ground: bool,
    /// Room before and after the letters, in em of the word's own size.
    pub pad: (f32, f32),
    /// The link it is part of: an index in [`Content::links`].
    pub link: Option<usize>,
    /// The formula whose source it shows: an index in [`Content::sources`].
    pub source: Option<usize>,
    /// The run of text it came from: words of one run share their line
    /// under, through or behind them.
    pub run: usize,
    pub space_before: bool,
    /// Whether a line may end before it.
    pub breaks: bool,
}

#[derive(Debug, Clone)]
pub struct Math {
    /// `None` while the formula is not typeset: a blank of a guessed size.
    pub picture: Option<Picture>,
    /// An index in [`Content::sources`].
    pub source: usize,
    pub space_before: bool,
    pub breaks: bool,
}

#[derive(Debug, Clone)]
pub enum Piece {
    Word(Word),
    Math(Math),
    /// A forced end of line (`<br>`).
    Break,
}

/// Where a link goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The target as the page wrote it (`/area/page`, `#id`, `https://…`).
    pub href: String,
    /// A page not written yet: shown, never followed.
    pub missing: bool,
}

/// The words and formulas of one paragraph.
#[derive(Debug, Clone)]
pub struct Content {
    pub(super) pieces: Vec<Piece>,
    pub(super) links: Vec<Link>,
    /// The TeX of its formulas, as the page wrote it.
    pub(super) sources: Vec<String>,
    /// The face of its plain text: every line is at least as tall as a
    /// line of it.
    pub(super) face: Face,
    /// Stands for everything above: two contents with the same number are
    /// the same paragraph.
    pub(super) id: u64,
}

/// The state of a builder between two inlines.
struct Builder<'a> {
    pictures: &'a Pictures,
    face: Face,
    display: bool,
    pieces: Vec<Piece>,
    links: Vec<Link>,
    sources: Vec<String>,
    /// A space was read and not yet given to a piece.
    space: bool,
    run: usize,
}

impl Builder<'_> {
    /// Whether the last piece is only opening punctuation: no line ends
    /// after it.
    fn after_opening(&self) -> bool {
        match self.pieces.last() {
            Some(Piece::Word(w)) => w.text.chars().all(is_opening) && !w.text.is_empty(),
            _ => false,
        }
    }

    /// The same link as the piece before, when that piece is a word of a
    /// link to the same place; else a new one.
    fn link(&mut self, href: &str, missing: bool) -> usize {
        if let Some(Piece::Word(Word { link: Some(n), .. })) = self.pieces.last()
            && self.links[*n].href == href
            && self.links[*n].missing == missing
        {
            return *n;
        }
        self.links.push(Link {
            href: href.to_string(),
            missing,
        });
        self.links.len() - 1
    }

    fn source(&mut self, tex: &str) -> usize {
        self.sources.push(tex.to_string());
        self.sources.len() - 1
    }

    /// The words of `text`, all in the look of `like`.
    fn words(&mut self, text: &str, like: &Word) {
        self.run += 1;
        let first = self.pieces.len();
        // The parser has made every stretch of white space one space; a
        // no-break space is a letter of its word.
        let blank = |c: char| c.is_ascii_whitespace();
        if text.starts_with(blank) {
            self.space = true;
        }
        for word in text.split(blank).filter(|w| !w.is_empty()) {
            for (n, part) in break_after_hyphens(word).into_iter().enumerate() {
                let space_before = n == 0 && self.space;
                let closes = part.chars().next().is_some_and(is_closing);
                // A line may end at a space, unless the word starts with
                // closing punctuation or follows an opening bracket; and
                // after a hyphen inside a word.
                let breaks = !self.pieces.is_empty()
                    && !matches!(self.pieces.last(), Some(Piece::Break))
                    && ((space_before && !closes && !self.after_opening()) || n > 0);
                self.pieces.push(Piece::Word(Word {
                    text: part.to_string(),
                    run: self.run,
                    space_before,
                    breaks,
                    ..like.clone()
                }));
            }
            // Another word of this text follows a space; so does what
            // comes after a text that ends with one.
            self.space = true;
        }
        if self.pieces.len() > first {
            self.space = text.ends_with(blank);
        }
        // The ground of code has room at both ends of the run.
        if like.ground && self.pieces.len() > first {
            if let Some(Piece::Word(w)) = self.pieces.get_mut(first) {
                w.pad.0 = CODE_PAD;
            }
            if let Some(Piece::Word(w)) = self.pieces.last_mut() {
                w.pad.1 = CODE_PAD;
            }
        }
    }

    fn plain(&self) -> Word {
        Word {
            text: String::new(),
            face: self.face,
            strong: false,
            slant: false,
            scale: 1.0,
            rise: 0.0,
            tone: Tone::Text,
            under: Under::None,
            struck: false,
            ground: false,
            pad: (0.0, 0.0),
            link: None,
            source: None,
            run: 0,
            space_before: false,
            breaks: false,
        }
    }

    fn text(&mut self, text: &str, style: &Style) {
        let mut look = self.plain();
        if style.code {
            look.face = Face::Mono;
            look.scale = CODE_SCALE;
            look.ground = true;
        }
        if style.bold {
            look.strong = true;
            look.tone = Tone::Strong;
        }
        look.slant = style.italic;
        look.struck = style.struck;
        match style.script {
            Script::None => {}
            Script::Sup => (look.scale, look.rise) = (look.scale * SCRIPT_SCALE, SUP_RISE),
            Script::Sub => (look.scale, look.rise) = (look.scale * SCRIPT_SCALE, SUB_RISE),
        }
        if let Some(href) = &style.link {
            look.link = Some(self.link(href, style.missing));
            (look.tone, look.under) = if style.missing {
                (Tone::Missing, Under::Dashes)
            } else {
                (Tone::Link, Under::Line)
            };
        }
        self.words(text, &look);
    }

    fn math(&mut self, tex: &str) {
        let source = self.source(tex);
        match self.pictures.get(tex, self.display) {
            // Shown as its source in the code face and the error colour,
            // as the website shows a formula KaTeX refuses (decision W17).
            Some(Err(_)) => {
                let look = Word {
                    face: Face::Mono,
                    scale: CODE_SCALE,
                    tone: Tone::Error,
                    source: Some(source),
                    ..self.plain()
                };
                let tex: Vec<&str> = tex.split_whitespace().collect();
                self.words(&tex.join(" "), &look);
            }
            done => {
                let breaks = self.space && !self.pieces.is_empty() && !self.after_opening();
                self.pieces.push(Piece::Math(Math {
                    picture: done.and_then(|d| d.as_ref().ok()).cloned(),
                    source,
                    space_before: self.space,
                    breaks,
                }));
                self.space = false;
            }
        }
    }

    fn inline(&mut self, inline: &Inline) {
        match inline {
            Inline::Text { text, style } => self.text(text, style),
            Inline::Math { tex } => self.math(tex),
            Inline::NoteRef { id, label } => {
                let look = Word {
                    scale: SCRIPT_SCALE,
                    rise: SUP_RISE,
                    tone: Tone::Link,
                    under: Under::Line,
                    link: Some(self.link(&format!("#{id}"), false)),
                    ..self.plain()
                };
                self.words(label, &look);
            }
            Inline::Image { alt, .. } => {
                let look = Word {
                    tone: Tone::Muted,
                    ..self.plain()
                };
                self.words(&words::reader::picture(alt), &look);
            }
            Inline::Unknown(_) => {
                let look = Word {
                    tone: Tone::Muted,
                    ..self.plain()
                };
                self.words(&format!("[{}]", words::reader::ONLY_ON_WEBSITE), &look);
            }
            Inline::Break => {
                self.pieces.push(Piece::Break);
                self.space = false;
            }
        }
    }

    fn finish(self) -> Content {
        let mut content = Content {
            pieces: self.pieces,
            links: self.links,
            sources: self.sources,
            face: self.face,
            id: 0,
        };
        content.id = content.number();
        content
    }
}

/// A word in the pieces a line may end between: after a hyphen or a slash
/// that a letter follows, after a dash, at a zero-width space (which is
/// dropped). "well-known" is "well-" and "known"; "-5" and "3/4" are whole.
fn break_after_hyphens(word: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut before: Option<char> = None;
    let mut chars = word.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let after = chars.peek().map(|(_, n)| *n);
        let end = at + c.len_utf8();
        let cut = match c {
            '\u{200b}' => {
                if at > start {
                    parts.push(&word[start..at]);
                }
                start = end;
                false
            }
            '-' | '\u{2010}' | '/' => {
                before.is_some_and(char::is_alphanumeric) && after.is_some_and(char::is_alphabetic)
            }
            '\u{2013}' | '\u{2014}' => before.is_some() && after.is_some_and(|n| !is_closing(n)),
            _ => false,
        };
        if cut {
            parts.push(&word[start..end]);
            start = end;
        }
        before = Some(c);
    }
    if start < word.len() {
        parts.push(&word[start..]);
    }
    parts
}

/// What a run of a page's text is, for the size and colour it is set in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Heading(u8),
    /// A paragraph, a list item, the text of a footnote.
    Text,
    /// The same inside a block quote.
    Quoted,
    /// A cell of a table, and one of its head.
    Cell,
    HeadCell,
    /// The caption of a figure.
    Caption,
}

impl Role {
    /// Headings are set in the serif face, everything else in the sans.
    pub fn face(self) -> Face {
        match self {
            Role::Heading(_) => Face::Serif,
            _ => Face::Sans,
        }
    }
}

/// One thing of a page this widget draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Run<'a> {
    Text(Role, &'a [Inline]),
    /// A display formula: its TeX.
    Display(&'a str),
}

/// Everything of a page's blocks that is drawn as a [`Content`], in the
/// order of the page: every run of text and every display formula. (Code
/// blocks, figures' pictures and rules are not.)
pub fn runs(blocks: &[Block]) -> Vec<Run<'_>> {
    fn walk<'a>(blocks: &'a [Block], quoted: bool, out: &mut Vec<Run<'a>>) {
        let text = if quoted { Role::Quoted } else { Role::Text };
        for block in blocks {
            match block {
                Block::Heading { level, inlines, .. } => {
                    out.push(Run::Text(Role::Heading(*level), inlines))
                }
                Block::Paragraph(inlines) => out.push(Run::Text(text, inlines)),
                Block::DisplayMath(tex) => out.push(Run::Display(tex)),
                Block::List { items, .. } => items.iter().for_each(|i| walk(i, quoted, out)),
                Block::Quote(inner) => walk(inner, true, out),
                Block::Note { blocks, .. } => walk(blocks, quoted, out),
                Block::Figure { caption, .. } => out.push(Run::Text(Role::Caption, caption)),
                Block::Table { head, rows } => {
                    out.extend(head.iter().map(|c| Run::Text(Role::HeadCell, c)));
                    out.extend(rows.iter().flatten().map(|c| Run::Text(Role::Cell, c)));
                }
                Block::Code { .. } | Block::Rule | Block::Unknown(_) => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(blocks, false, &mut out);
    out
}

impl Content {
    /// The words and formulas of a run of inlines, the plain text set in
    /// `face`. Formulas are looked up in `pictures` as inline formulas.
    pub fn new(inlines: &[Inline], face: Face, pictures: &Pictures) -> Self {
        let mut b = Builder {
            pictures,
            face,
            display: false,
            pieces: Vec::new(),
            links: Vec::new(),
            sources: Vec::new(),
            space: false,
            run: 0,
        };
        for inline in inlines {
            b.inline(inline);
        }
        b.finish()
    }

    /// One display formula (a block of its own). Set centred, it sits in
    /// the middle of the column; wider than the column, its line scrolls.
    pub fn display(tex: &str, pictures: &Pictures) -> Self {
        let mut b = Builder {
            pictures,
            face: Face::Sans,
            display: true,
            pieces: Vec::new(),
            links: Vec::new(),
            sources: Vec::new(),
            space: false,
            run: 0,
        };
        b.math(tex);
        b.finish()
    }

    /// Plain words in one face and tone (a list's marker, a label).
    pub fn plain(text: &str, face: Face, tone: Tone) -> Self {
        let pictures = Pictures::default();
        let mut b = Builder {
            pictures: &pictures,
            face,
            display: false,
            pieces: Vec::new(),
            links: Vec::new(),
            sources: Vec::new(),
            space: false,
            run: 0,
        };
        let look = Word { tone, ..b.plain() };
        b.words(text, &look);
        b.finish()
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    pub fn pieces(&self) -> &[Piece] {
        &self.pieces
    }

    /// Its links, in order.
    pub fn links(&self) -> &[Link] {
        &self.links
    }

    /// The TeX of its formulas, in order.
    pub fn sources(&self) -> &[String] {
        &self.sources
    }

    /// Whether a formula of it is not typeset yet: the content is to be
    /// made again when the formulas arrive.
    pub fn waits(&self) -> bool {
        self.pieces
            .iter()
            .any(|p| matches!(p, Piece::Math(m) if m.picture.is_none()))
    }

    fn number(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.face.hash(&mut h);
        self.links.len().hash(&mut h);
        for link in &self.links {
            link.href.hash(&mut h);
            link.missing.hash(&mut h);
        }
        self.sources.hash(&mut h);
        for piece in &self.pieces {
            match piece {
                Piece::Word(w) => {
                    0u8.hash(&mut h);
                    w.text.hash(&mut h);
                    (w.face, w.strong, w.slant, w.tone, w.under).hash(&mut h);
                    (w.struck, w.ground, w.link, w.source, w.run).hash(&mut h);
                    (w.space_before, w.breaks).hash(&mut h);
                    for v in [w.scale, w.rise, w.pad.0, w.pad.1] {
                        v.to_bits().hash(&mut h);
                    }
                }
                Piece::Math(m) => {
                    1u8.hash(&mut h);
                    (m.source, m.space_before, m.breaks).hash(&mut h);
                    match &m.picture {
                        Some(p) => {
                            for v in [p.width, p.height, p.depth] {
                                v.to_bits().hash(&mut h);
                            }
                        }
                        None => 2u8.hash(&mut h),
                    }
                }
                Piece::Break => 3u8.hash(&mut h),
            }
        }
        h.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> Inline {
        styled(text, Style::default())
    }

    fn styled(text: &str, style: Style) -> Inline {
        Inline::Text {
            text: text.into(),
            style,
        }
    }

    fn formula(tex: &str) -> Inline {
        Inline::Math { tex: tex.into() }
    }

    fn pictures(list: &[&str]) -> Pictures {
        let mut pictures = Pictures::default();
        let list: Vec<_> = list.iter().map(|t| (t.to_string(), false)).collect();
        pictures.typeset(&list, &Macros::built_in());
        pictures
    }

    fn content(inlines: &[Inline], pictures: &Pictures) -> Content {
        Content::new(inlines, Face::Sans, pictures)
    }

    fn word(content: &Content, n: usize) -> &Word {
        match &content.pieces[n] {
            Piece::Word(w) => w,
            other => panic!("piece {n} is {other:?}"),
        }
    }

    /// What each piece says of the space before it and of ending a line.
    fn joints(content: &Content) -> Vec<(bool, bool)> {
        content
            .pieces
            .iter()
            .map(|p| match p {
                Piece::Word(w) => (w.space_before, w.breaks),
                Piece::Math(m) => (m.space_before, m.breaks),
                Piece::Break => (false, false),
            })
            .collect()
    }

    #[test]
    fn spaces_between_text_and_formulas_are_kept() {
        let p = pictures(&["x"]);
        let c = content(&[run("a b "), formula("x"), run(", c")], &p);
        // a, b, x, ",", c: a line may end at each space, and the comma
        // sticks to the formula.
        assert_eq!(
            joints(&c),
            [
                (false, false),
                (true, true),
                (true, true),
                (false, false),
                (true, true)
            ]
        );
        assert_eq!(c.sources(), ["x"]);
        assert!(!c.waits());
    }

    #[test]
    fn a_formula_in_brackets_keeps_its_brackets() {
        let p = pictures(&["x"]);
        let c = content(&[run("see ( "), formula("x"), run(" ) now")], &p);
        // see, (, x, ), now: no line ends after "(" nor before ")", though
        // the page put spaces there.
        assert_eq!(
            joints(&c),
            [
                (false, false),
                (true, true),
                (true, false),
                (true, false),
                (true, true)
            ]
        );
    }

    #[test]
    fn a_line_may_end_after_a_hyphen_inside_a_word() {
        assert_eq!(break_after_hyphens("well-known"), ["well-", "known"]);
        assert_eq!(break_after_hyphens("and/or"), ["and/", "or"]);
        assert_eq!(break_after_hyphens("one—two"), ["one—", "two"]);
        assert_eq!(break_after_hyphens("a\u{200b}b"), ["a", "b"]);
        // Not before a digit, not at either end, not before a full stop.
        for whole in ["-5", "3/4", "x-", "-", "1–2.", "word—.", "10\u{a0}km"] {
            let cut = break_after_hyphens(whole);
            assert!(cut.len() <= 2, "{whole}: {cut:?}");
        }
        assert_eq!(break_after_hyphens("-5"), ["-5"]);
        assert_eq!(break_after_hyphens("3/4"), ["3/4"]);
        assert_eq!(break_after_hyphens("word—."), ["word—."]);
        let p = Pictures::default();
        let c = content(&[run("a well-known fact")], &p);
        assert_eq!(
            joints(&c),
            [(false, false), (true, true), (false, true), (true, true)]
        );
    }

    #[test]
    fn a_no_break_space_keeps_its_words_together() {
        let p = Pictures::default();
        let c = content(&[run("about 10\u{a0}km away")], &p);
        let texts: Vec<_> = (0..3).map(|n| word(&c, n).text.as_str()).collect();
        assert_eq!(texts, ["about", "10\u{a0}km", "away"]);
    }

    #[test]
    fn styles_choose_the_face_the_app_carries() {
        let p = Pictures::default();
        let style = |f: fn(&mut Style)| {
            let mut s = Style::default();
            f(&mut s);
            s
        };
        let c = content(
            &[
                run("plain "),
                styled("bold ", style(|s| s.bold = true)),
                styled("slanted ", style(|s| s.italic = true)),
                styled("code ", style(|s| s.code = true)),
                styled("gone ", style(|s| s.struck = true)),
                styled("2", style(|s| s.script = Script::Sup)),
                styled("i", style(|s| s.script = Script::Sub)),
            ],
            &p,
        );
        let plain = word(&c, 0);
        assert_eq!(
            (plain.face, plain.strong, plain.slant),
            (Face::Sans, false, false)
        );
        assert_eq!(
            (plain.scale, plain.rise, plain.tone),
            (1.0, 0.0, Tone::Text)
        );
        // Bold is the Medium cut, in the strong colour: never a request for
        // a weight no file has.
        let bold = word(&c, 1);
        assert_eq!((bold.strong, bold.tone), (true, Tone::Strong));
        assert_eq!(Face::Sans.font(true), style::SANS_MEDIUM);
        assert_eq!(Face::Sans.font(false), style::SANS);
        assert_eq!(Face::Serif.font(true), style::SERIF);
        assert_eq!(Face::Mono.font(true), style::MONO);
        // Emphasis is the upright face, slanted when drawn.
        let slanted = word(&c, 2);
        assert_eq!((slanted.face, slanted.slant), (Face::Sans, true));
        let code = word(&c, 3);
        assert_eq!(
            (code.face, code.scale, code.ground),
            (Face::Mono, CODE_SCALE, true)
        );
        assert_eq!(code.pad, (CODE_PAD, CODE_PAD));
        assert!(word(&c, 4).struck);
        let (sup, sub) = (word(&c, 5), word(&c, 6));
        assert_eq!((sup.scale, sup.rise), (SCRIPT_SCALE, SUP_RISE));
        assert_eq!((sub.scale, sub.rise), (SCRIPT_SCALE, SUB_RISE));
        // The 2 follows a space, the i follows the 2 with none.
        assert!(sup.space_before && !sub.space_before && !sub.breaks);
    }

    #[test]
    fn the_ground_of_code_has_room_at_the_ends_of_the_run_only() {
        let p = Pictures::default();
        let code = Style {
            code: true,
            ..Style::default()
        };
        let c = content(&[run("run "), styled("cargo test now", code), run(".")], &p);
        assert_eq!(word(&c, 1).pad, (CODE_PAD, 0.0));
        assert_eq!(word(&c, 2).pad, (0.0, 0.0));
        assert_eq!(word(&c, 3).pad, (0.0, CODE_PAD));
        assert_eq!(word(&c, 4).pad, (0.0, 0.0));
        // One run: one ground behind the three words.
        assert!(word(&c, 1).run == word(&c, 3).run && word(&c, 0).run != word(&c, 1).run);
    }

    #[test]
    fn links_keep_their_target_and_missing_ones_are_marked() {
        let p = Pictures::default();
        let to = |href: &str, missing: bool| Style {
            link: Some(href.into()),
            missing,
            ..Style::default()
        };
        let bold_link = Style {
            bold: true,
            ..to("/mechanics/keplers-laws", false)
        };
        let c = content(
            &[
                run("See "),
                styled("Kepler's ", to("/mechanics/keplers-laws", false)),
                styled("laws", bold_link),
                run(" and "),
                styled("a page to come", to("/later", true)),
                run(", then "),
                styled("Kepler", to("/mechanics/keplers-laws", false)),
            ],
            &p,
        );
        assert_eq!(
            c.links(),
            [
                Link {
                    href: "/mechanics/keplers-laws".into(),
                    missing: false
                },
                Link {
                    href: "/later".into(),
                    missing: true
                },
                Link {
                    href: "/mechanics/keplers-laws".into(),
                    missing: false
                },
            ]
        );
        // "Kepler's laws" is one link though its second word is bold; the
        // later link to the same page is another.
        assert_eq!((word(&c, 1).link, word(&c, 2).link), (Some(0), Some(0)));
        assert_eq!(word(&c, 1).tone, Tone::Link);
        assert_eq!(word(&c, 2).tone, Tone::Link);
        assert_eq!(word(&c, 1).under, Under::Line);
        let missing = word(&c, 4);
        assert_eq!(
            (missing.link, missing.tone, missing.under),
            (Some(1), Tone::Missing, Under::Dashes)
        );
        assert_eq!(word(&c, 3).link, None);
        assert_eq!(word(&c, c.pieces.len() - 1).link, Some(2));
    }

    #[test]
    fn the_mark_of_a_footnote_is_a_raised_link_to_it() {
        let p = Pictures::default();
        let c = content(
            &[
                run("As shown"),
                Inline::NoteRef {
                    id: "fn-1".into(),
                    label: "1".into(),
                },
                run("."),
            ],
            &p,
        );
        let mark = word(&c, 2);
        assert_eq!(
            (mark.text.as_str(), mark.rise, mark.scale),
            ("1", SUP_RISE, SCRIPT_SCALE)
        );
        assert_eq!(c.links()[mark.link.unwrap()].href, "#fn-1");
        // Stuck to the word before and the full stop after.
        assert_eq!(joints(&c)[2..], [(false, false), (false, false)]);
    }

    #[test]
    fn a_formula_that_fails_is_shown_as_its_source() {
        let p = pictures(&["\\frac{a}{", "x"]);
        assert_eq!(p.failures().count(), 1);
        let c = content(&[run("so "), formula("\\frac{a}{"), run(".")], &p);
        let source = word(&c, 1);
        assert_eq!(source.text, "\\frac{a}{");
        assert_eq!((source.face, source.tone), (Face::Mono, Tone::Error));
        assert!(!source.ground && source.space_before);
        // A click on it copies the source, as on a formula.
        assert_eq!(c.sources()[source.source.unwrap()], "\\frac{a}{");
        // Nothing is left out, nothing waits.
        assert_eq!(c.pieces.len(), 3);
        assert!(!c.waits());
        // A source with spaces is words a line may end between.
        let long = "\\nosuchcommand{x} + 1";
        let p = pictures(&[long]);
        let c = content(&[formula(long)], &p);
        assert_eq!(joints(&c), [(false, false), (true, true), (true, true)]);
        assert_eq!(c.sources(), [long]);
    }

    #[test]
    fn a_formula_not_typeset_yet_waits_and_is_not_dropped() {
        let none = Pictures::default();
        let before = content(&[run("so "), formula("x^2")], &none);
        assert!(before.waits());
        assert!(matches!(&before.pieces[1], Piece::Math(m) if m.picture.is_none()));
        let after = content(&[run("so "), formula("x^2")], &pictures(&["x^2"]));
        assert!(!after.waits());
        // The widget lays the paragraph out again: it is another content.
        assert_ne!(before.id, after.id);
    }

    #[test]
    fn what_the_reader_cannot_draw_is_said_in_its_place() {
        let p = Pictures::default();
        let c = content(
            &[
                run("a "),
                Inline::Image {
                    src: "/f/x.svg".into(),
                    alt: "an ellipse".into(),
                },
                run(" b "),
                Inline::Unknown("video".into()),
            ],
            &p,
        );
        let said: Vec<_> = c
            .pieces
            .iter()
            .filter_map(|p| match p {
                Piece::Word(w) if w.tone == Tone::Muted => Some(w.text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            said.join(" "),
            "[picture: an ellipse] [This part is only on the website]"
        );
    }

    #[test]
    fn the_same_paragraph_has_the_same_number() {
        let p = pictures(&["x"]);
        let inlines = [run("a "), formula("x"), run(".")];
        let (one, two) = (content(&inlines, &p), content(&inlines, &p));
        assert_eq!(one.id, two.id);
        assert_ne!(one.id, content(&[run("a "), formula("x"), run("!")], &p).id);
        assert_ne!(one.id, Content::new(&inlines, Face::Serif, &p).id);
        // The same formula as a display formula is another drawing.
        let mut both = Pictures::default();
        both.typeset(
            &[("x".into(), false), ("x".into(), true)],
            &Macros::built_in(),
        );
        assert_eq!(both.len(), 2);
        let display = Content::display("x", &both);
        assert!(matches!(&display.pieces[..], [Piece::Math(m)] if m.picture.is_some()));
    }

    #[test]
    fn the_runs_of_a_page_are_all_it_draws_as_text() {
        let html = "<h2 id=\"a\">Title</h2><p>One</p><ul><li>item</li></ul>\
                    <blockquote><p>said</p></blockquote>\
                    <table><thead><tr><th>h</th></tr></thead><tbody><tr><td>c</td></tr></tbody></table>\
                    <figure><img src=\"/f.svg\" alt=\"f\"><figcaption>cap</figcaption></figure><hr>";
        let blocks = naturae_wiki::blocks::parse(html).unwrap();
        let roles: Vec<Role> = runs(&blocks)
            .into_iter()
            .map(|run| match run {
                Run::Text(role, _) => role,
                Run::Display(_) => panic!("no display formula here"),
            })
            .collect();
        assert_eq!(
            roles,
            [
                Role::Heading(2),
                Role::Text,
                Role::Text,
                Role::Quoted,
                Role::HeadCell,
                Role::Cell,
                Role::Caption
            ]
        );
        assert_eq!(Role::Heading(2).face(), Face::Serif);
        assert_eq!(Role::Quoted.face(), Face::Sans);
    }

    #[test]
    fn an_empty_run_is_an_empty_content() {
        let p = Pictures::default();
        assert!(content(&[], &p).is_empty());
        assert!(content(&[run("")], &p).is_empty());
        assert!(content(&[run(" ")], &p).is_empty());
        let marker = Content::plain("•", Face::Serif, Tone::Text);
        assert_eq!(word(&marker, 0).face, Face::Serif);
    }
}
