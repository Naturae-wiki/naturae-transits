//! The page API's HTML, turned into blocks the app can draw.
//!
//! The site renders a page with pulldown-cmark, so the HTML uses a small set
//! of tags: headings with ids, paragraphs, lists, block quotes, tables,
//! `<figure>` with one image and a caption, code, rules, footnotes, links,
//! emphasis, and KaTeX spans. A KaTeX span is not drawn from its HTML: its
//! TeX source sits in `<annotation encoding="application/x-tex">`, and
//! [`crate::math`] typesets that source.
//!
//! Nothing is dropped silently. A tag this reader does not draw becomes
//! [`Block::Unknown`] or [`Inline::Unknown`] with its name, and the app says
//! "This part is only on the website" in its place. No tag is ever run or
//! loaded: the HTML is read as tokens, and only the kinds below come out.
//!
//! A page too large or nested too deep is refused ([`Refused`]); the app
//! opens such a page in the browser.

use html5gum::{Token, Tokenizer};

/// The most HTML [`parse`] reads: 2 MB. The largest page of the wiki is
/// about a tenth of that.
pub const MAX_HTML_BYTES: usize = 2 * 1024 * 1024;

/// The deepest nesting of tags [`parse`] follows. KaTeX's own markup stays
/// under 40.
pub const MAX_DEPTH: usize = 256;

/// Why [`parse`] did not read a page. The page is then one for the browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// More than [`MAX_HTML_BYTES`] of HTML.
    TooLarge { bytes: usize },
    /// Tags nested deeper than [`MAX_DEPTH`].
    TooDeep,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::TooLarge { bytes } => {
                write!(f, "the page is too large to read here ({bytes} bytes)")
            }
            Refused::TooDeep => write!(f, "the page is nested too deep to read here"),
        }
    }
}

impl std::error::Error for Refused {}

/// A piece of a paragraph.
#[derive(Debug, Clone, PartialEq)]
pub enum Inline {
    Text {
        text: String,
        style: Style,
    },
    /// An inline formula: its TeX source, with the wiki's macros unexpanded.
    Math {
        tex: String,
    },
    /// An image set inside text (a figure of its own is [`Block::Figure`]).
    Image {
        src: String,
        alt: String,
    },
    /// The mark of a footnote: the id of its [`Block::Note`] and what the
    /// mark shows.
    NoteRef {
        id: String,
        label: String,
    },
    Break,
    /// A tag inside text this reader does not draw (its name).
    Unknown(String),
}

/// How a run of text is set.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub struck: bool,
    pub script: Script,
    /// The link's target as the site wrote it (`/area/page`, `#id`, `https://…`).
    pub link: Option<String>,
    /// A link to a page that is not written yet (`class="missing"`).
    pub missing: bool,
}

/// Text raised or lowered (`<sup>`, `<sub>`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Script {
    #[default]
    None,
    Sup,
    Sub,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Heading {
        level: u8,
        id: String,
        inlines: Vec<Inline>,
    },
    Paragraph(Vec<Inline>),
    /// A display formula: its TeX source.
    DisplayMath(String),
    List {
        ordered: bool,
        /// The number of the first item of an ordered list.
        start: u32,
        items: Vec<Vec<Block>>,
    },
    Quote(Vec<Block>),
    Figure {
        src: String,
        alt: String,
        caption: Vec<Inline>,
    },
    Table {
        head: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    /// A block of code, its lines kept, and its language when the page
    /// names one.
    Code {
        lang: Option<String>,
        text: String,
    },
    Rule,
    /// The text of a footnote; [`Inline::NoteRef`] points to its id.
    Note {
        id: String,
        label: String,
        blocks: Vec<Block>,
    },
    /// A tag this reader does not draw (its name).
    Unknown(String),
}

/// A minimal element tree: enough for the site's narrow HTML.
#[derive(Debug, Clone)]
enum Node {
    El {
        name: String,
        attrs: Vec<(String, String)>,
        children: Vec<Node>,
    },
    Text(String),
}

impl Node {
    fn attr(&self, key: &str) -> Option<&str> {
        match self {
            Node::El { attrs, .. } => attrs
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str()),
            Node::Text(_) => None,
        }
    }

    fn has_class(&self, class: &str) -> bool {
        self.attr("class")
            .is_some_and(|c| c.split_whitespace().any(|x| x == class))
    }

    /// The TeX source of a KaTeX span: the text of its `x-tex` annotation.
    fn tex(&self) -> Option<String> {
        match self {
            Node::El { name, children, .. } => {
                if name == "annotation" && self.attr("encoding") == Some("application/x-tex") {
                    return Some(text_of(children));
                }
                children.iter().find_map(Node::tex)
            }
            Node::Text(_) => None,
        }
    }
}

fn text_of(nodes: &[Node]) -> String {
    let mut s = String::new();
    for n in nodes {
        match n {
            Node::Text(t) => s.push_str(t),
            Node::El { children, .. } => s.push_str(&text_of(children)),
        }
    }
    s
}

const VOID: [&str; 7] = ["img", "br", "hr", "meta", "input", "col", "wbr"];

/// Tags that hold words of a sentence and nothing to load: their text is
/// kept, in the style of the tags this reader knows.
const PHRASE: [&str; 23] = [
    "a", "strong", "b", "em", "i", "code", "del", "s", "sup", "sub", "span", "u", "mark", "small",
    "kbd", "abbr", "cite", "q", "var", "samp", "time", "dfn", "ins",
];

const BLOCK: [&str; 15] = [
    "p",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "ul",
    "ol",
    "blockquote",
    "figure",
    "table",
    "pre",
    "hr",
    "div",
];

fn tree(html: &str) -> Result<Vec<Node>, Refused> {
    // A stack of open elements; the bottom one is a document root.
    let mut stack: Vec<Node> = vec![Node::El {
        name: String::new(),
        attrs: vec![],
        children: vec![],
    }];
    let push = |stack: &mut Vec<Node>, n: Node| {
        if let Some(Node::El { children, .. }) = stack.last_mut() {
            children.push(n);
        }
    };
    for token in Tokenizer::new(html).flatten() {
        match token {
            Token::StartTag(tag) => {
                let name = String::from_utf8_lossy(&tag.name).to_ascii_lowercase();
                let attrs = tag
                    .attributes
                    .iter()
                    .map(|(k, v)| {
                        (
                            String::from_utf8_lossy(k).into_owned(),
                            String::from_utf8_lossy(v).into_owned(),
                        )
                    })
                    .collect();
                let el = Node::El {
                    name: name.clone(),
                    attrs,
                    children: vec![],
                };
                if tag.self_closing || VOID.contains(&name.as_str()) {
                    push(&mut stack, el);
                } else {
                    if stack.len() > MAX_DEPTH {
                        return Err(Refused::TooDeep);
                    }
                    stack.push(el);
                }
            }
            Token::EndTag(tag) => {
                let name = String::from_utf8_lossy(&tag.name).to_ascii_lowercase();
                // Close up to the matching element; a stray end tag is ignored.
                if let Some(pos) = stack
                    .iter()
                    .rposition(|n| matches!(n, Node::El { name: n2, .. } if *n2 == name))
                    && pos > 0
                {
                    while stack.len() > pos {
                        let done = stack.pop().expect("non-empty");
                        push(&mut stack, done);
                    }
                }
            }
            Token::String(s) => push(
                &mut stack,
                Node::Text(String::from_utf8_lossy(&s).into_owned()),
            ),
            _ => {}
        }
    }
    while stack.len() > 1 {
        let done = stack.pop().expect("non-empty");
        push(&mut stack, done);
    }
    match stack.pop() {
        Some(Node::El { children, .. }) => Ok(children),
        _ => Ok(vec![]),
    }
}

/// The page's blocks, in order.
pub fn parse(html: &str) -> Result<Vec<Block>, Refused> {
    if html.len() > MAX_HTML_BYTES {
        return Err(Refused::TooLarge { bytes: html.len() });
    }
    Ok(blocks(&tree(html)?))
}

fn blocks(nodes: &[Node]) -> Vec<Block> {
    let mut out = Vec::new();
    // Loose inline content directly inside a block container (a tight list
    // item holds its text without a `<p>`).
    let mut loose: Vec<Inline> = Vec::new();
    for n in nodes {
        let Node::El { name, children, .. } = n else {
            if let Node::Text(t) = n {
                inline_text(t, &Style::default(), &mut loose);
            }
            continue;
        };
        let name = name.as_str();
        if n.has_class("katex-display") {
            // A display formula outside a paragraph.
            flush(&mut loose, &mut out);
            out.push(display_math(n));
            continue;
        }
        if !BLOCK.contains(&name) {
            if PHRASE.contains(&name) || name == "br" || name == "img" {
                inlines(std::slice::from_ref(n), &Style::default(), &mut loose);
            } else {
                // Not text and not a block this reader draws: named, and
                // whatever it holds is left on the website.
                flush(&mut loose, &mut out);
                out.push(Block::Unknown(name.to_string()));
            }
            continue;
        }
        flush(&mut loose, &mut out);
        match name {
            "p" => paragraph(children, &mut out),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let mut v = Vec::new();
                inlines(children, &Style::default(), &mut v);
                trim(&mut v);
                out.push(Block::Heading {
                    level: name[1..].parse().unwrap_or(2),
                    id: n.attr("id").unwrap_or_default().to_string(),
                    inlines: v,
                });
            }
            "ul" | "ol" => {
                let items = children
                    .iter()
                    .filter_map(|c| match c {
                        Node::El { name, children, .. } if name == "li" => Some(blocks(children)),
                        _ => None,
                    })
                    .collect();
                out.push(Block::List {
                    ordered: name == "ol",
                    start: n.attr("start").and_then(|s| s.parse().ok()).unwrap_or(1),
                    items,
                });
            }
            "blockquote" => out.push(Block::Quote(blocks(children))),
            "figure" => out.push(figure(children)),
            "table" => out.push(table(children)),
            "pre" => out.push(code(children)),
            "hr" => out.push(Block::Rule),
            "div" => match n.attr("class").and_then(|c| c.split_whitespace().next()) {
                Some("footnote-definition") => out.push(note(n, children)),
                Some(class) => out.push(Block::Unknown(format!("div.{class}"))),
                None => out.extend(blocks(children)),
            },
            other => out.push(Block::Unknown(other.to_string())),
        }
    }
    flush(&mut loose, &mut out);
    out
}

fn display_math(n: &Node) -> Block {
    match n.tex() {
        Some(tex) => Block::DisplayMath(tex),
        None => Block::Unknown("katex-display".into()),
    }
}

/// A `<p>`: display formulas inside it become blocks of their own.
fn paragraph(children: &[Node], out: &mut Vec<Block>) {
    let mut run = Vec::new();
    for c in children {
        if c.has_class("katex-display") {
            flush(&mut run, out);
            out.push(display_math(c));
        } else {
            inlines(std::slice::from_ref(c), &Style::default(), &mut run);
        }
    }
    flush(&mut run, out);
}

fn figure(children: &[Node]) -> Block {
    let Some(img) = find(children, "img") else {
        return Block::Unknown("figure".into());
    };
    let mut caption = Vec::new();
    if let Some(Node::El { children, .. }) = find(children, "figcaption") {
        inlines(children, &Style::default(), &mut caption);
        trim(&mut caption);
    }
    Block::Figure {
        src: img.attr("src").unwrap_or_default().to_string(),
        alt: img.attr("alt").unwrap_or_default().to_string(),
        caption,
    }
}

/// A `<pre>`: the text as written, and the language of `class="language-…"`.
fn code(children: &[Node]) -> Block {
    let lang = find(children, "code")
        .and_then(|c| c.attr("class"))
        .and_then(|c| {
            c.split_whitespace()
                .find_map(|x| x.strip_prefix("language-"))
        })
        .filter(|l| !l.is_empty())
        .map(str::to_string);
    let text = text_of(children);
    Block::Code {
        lang,
        text: text.strip_suffix('\n').unwrap_or(&text).to_string(),
    }
}

/// pulldown-cmark's footnote: `<div class="footnote-definition" id="…">`
/// with its mark in `<sup class="footnote-definition-label">`.
fn note(n: &Node, children: &[Node]) -> Block {
    let is_label = |c: &Node| c.has_class("footnote-definition-label");
    let label = children
        .iter()
        .find(|c| is_label(c))
        .map(|c| match c {
            Node::El { children, .. } => text_of(children).trim().to_string(),
            Node::Text(_) => String::new(),
        })
        .unwrap_or_default();
    let rest: Vec<Node> = children.iter().filter(|c| !is_label(c)).cloned().collect();
    Block::Note {
        id: n.attr("id").unwrap_or_default().to_string(),
        label,
        blocks: blocks(&rest),
    }
}

fn flush(run: &mut Vec<Inline>, out: &mut Vec<Block>) {
    trim(run);
    if !run.is_empty() {
        out.push(Block::Paragraph(std::mem::take(run)));
    }
    run.clear();
}

/// Drops leading and trailing white space of a run of inlines.
fn trim(run: &mut Vec<Inline>) {
    if let Some(Inline::Text { text, .. }) = run.first_mut() {
        *text = text
            .trim_start_matches(|c: char| c.is_ascii_whitespace())
            .to_string();
    }
    if let Some(Inline::Text { text, .. }) = run.last_mut() {
        *text = text
            .trim_end_matches(|c: char| c.is_ascii_whitespace())
            .to_string();
    }
    run.retain(|i| !matches!(i, Inline::Text { text, .. } if text.is_empty()));
}

fn inline_text(t: &str, style: &Style, out: &mut Vec<Inline>) {
    // HTML white space collapses to one space (a no-break space is not
    // white space here: it stays).
    let mut s = String::with_capacity(t.len());
    let mut space = false;
    for c in t.chars() {
        if c.is_ascii_whitespace() {
            space = true;
        } else {
            if space {
                s.push(' ');
                space = false;
            }
            s.push(c);
        }
    }
    if space {
        s.push(' ');
    }
    if s.is_empty() {
        return;
    }
    match out.last_mut() {
        // Merge with the previous run of the same style.
        Some(Inline::Text { text, style: st }) if st == style => {
            if text.ends_with(' ') && s.starts_with(' ') {
                s.remove(0);
            }
            text.push_str(&s);
        }
        // No space at the start of a line.
        Some(Inline::Break) if s.starts_with(' ') => {
            s.remove(0);
            if !s.is_empty() {
                out.push(Inline::Text {
                    text: s,
                    style: style.clone(),
                });
            }
        }
        _ => out.push(Inline::Text {
            text: s,
            style: style.clone(),
        }),
    }
}

fn inlines(nodes: &[Node], style: &Style, out: &mut Vec<Inline>) {
    for n in nodes {
        match n {
            Node::Text(t) => inline_text(t, style, out),
            Node::El { name, children, .. } => {
                if n.has_class("katex") || n.has_class("katex-display") {
                    out.push(match n.tex() {
                        Some(tex) => Inline::Math { tex },
                        None => Inline::Unknown("katex".into()),
                    });
                    continue;
                }
                if n.has_class("katex-error") {
                    // The site could not typeset it either: show the source.
                    let s = Style {
                        code: true,
                        ..style.clone()
                    };
                    inline_text(&text_of(children), &s, out);
                    continue;
                }
                if n.has_class("footnote-reference") {
                    let id = find(children, "a")
                        .and_then(|a| a.attr("href"))
                        .map(|h| h.trim_start_matches('#').to_string())
                        .unwrap_or_default();
                    out.push(Inline::NoteRef {
                        id,
                        label: text_of(children).trim().to_string(),
                    });
                    continue;
                }
                let mut s = style.clone();
                match name.as_str() {
                    "strong" | "b" => s.bold = true,
                    "em" | "i" => s.italic = true,
                    "code" => s.code = true,
                    "del" | "s" => s.struck = true,
                    "sup" => s.script = Script::Sup,
                    "sub" => s.script = Script::Sub,
                    "a" => {
                        s.link = n.attr("href").map(str::to_string);
                        s.missing = n.has_class("missing");
                    }
                    "br" => {
                        out.push(Inline::Break);
                        continue;
                    }
                    "img" => {
                        out.push(Inline::Image {
                            src: n.attr("src").unwrap_or_default().to_string(),
                            alt: n.attr("alt").unwrap_or_default().to_string(),
                        });
                        continue;
                    }
                    other if !PHRASE.contains(&other) => {
                        out.push(Inline::Unknown(other.to_string()));
                        continue;
                    }
                    _ => {}
                }
                inlines(children, &s, out);
            }
        }
    }
}

fn find<'a>(nodes: &'a [Node], tag: &str) -> Option<&'a Node> {
    nodes.iter().find_map(|n| match n {
        Node::El { name, children, .. } => {
            if name == tag {
                Some(n)
            } else {
                find(children, tag)
            }
        }
        Node::Text(_) => None,
    })
}

fn table(children: &[Node]) -> Block {
    let mut head = Vec::new();
    let mut rows = Vec::new();
    let row_cells = |tr: &Node| -> Vec<Vec<Inline>> {
        match tr {
            Node::El { children, .. } => children
                .iter()
                .filter_map(|c| match c {
                    Node::El { name, children, .. } if name == "td" || name == "th" => {
                        let mut v = Vec::new();
                        inlines(children, &Style::default(), &mut v);
                        trim(&mut v);
                        Some(v)
                    }
                    _ => None,
                })
                .collect(),
            Node::Text(_) => vec![],
        }
    };
    for part in children {
        if let Node::El { name, children, .. } = part {
            for tr in children
                .iter()
                .filter(|c| matches!(c, Node::El { name, .. } if name == "tr"))
            {
                if name == "thead" {
                    head = row_cells(tr);
                } else {
                    rows.push(row_cells(tr));
                }
            }
        }
    }
    Block::Table { head, rows }
}

/// Every formula of the blocks, `(tex, display)`, in the order of the page.
pub fn formulas(blocks: &[Block]) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    fn from_inlines(v: &[Inline], out: &mut Vec<(String, bool)>) {
        for i in v {
            if let Inline::Math { tex } = i {
                out.push((tex.clone(), false));
            }
        }
    }
    for b in blocks {
        match b {
            Block::Heading { inlines, .. } | Block::Paragraph(inlines) => {
                from_inlines(inlines, &mut out)
            }
            Block::DisplayMath(t) => out.push((t.clone(), true)),
            Block::List { items, .. } => items.iter().for_each(|i| out.extend(formulas(i))),
            Block::Quote(v) | Block::Note { blocks: v, .. } => out.extend(formulas(v)),
            Block::Figure { caption, .. } => from_inlines(caption, &mut out),
            Block::Table { head, rows } => {
                head.iter().for_each(|c| from_inlines(c, &mut out));
                rows.iter()
                    .flatten()
                    .for_each(|c| from_inlines(c, &mut out));
            }
            Block::Code { .. } | Block::Rule | Block::Unknown(_) => {}
        }
    }
    out
}
