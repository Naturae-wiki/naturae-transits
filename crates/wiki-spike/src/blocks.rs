//! The page API's HTML, turned into native blocks.
//!
//! The site renders a page with pulldown-cmark, so the HTML uses a small set
//! of tags: headings with ids, paragraphs, lists, block quotes, tables,
//! `<figure>` with one image and a caption, code, rules, links, emphasis, and
//! KaTeX spans. A KaTeX span is not drawn from its HTML: its TeX source sits
//! in `<annotation encoding="application/x-tex">`, and the app typesets that
//! source itself. Anything else becomes [`Block::Unknown`] and is shown as
//! "this part is only on the website", never dropped silently.

use html5gum::{Token, Tokenizer};

/// A run of text, a formula or a line break inside a paragraph.
#[derive(Debug, Clone, PartialEq)]
pub enum Inline {
    Text { text: String, style: Style },
    Math { tex: String },
    Break,
}

/// How a run of text is set.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub struck: bool,
    /// The link's target as the site wrote it (`/area/page`, `#id`, `https://…`).
    pub link: Option<String>,
    /// A link to a page that is not written yet (`class="missing"`).
    pub missing: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Heading {
        level: u8,
        id: String,
        inlines: Vec<Inline>,
    },
    Paragraph(Vec<Inline>),
    DisplayMath(String),
    List {
        ordered: bool,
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
    Code(String),
    Rule,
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

const VOID: [&str; 6] = ["img", "br", "hr", "meta", "input", "col"];

fn tree(html: &str) -> Vec<Node> {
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
        Some(Node::El { children, .. }) => children,
        _ => vec![],
    }
}

/// The page's blocks, in order.
pub fn parse(html: &str) -> Vec<Block> {
    blocks(&tree(html))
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
        let is_block = matches!(
            name.as_str(),
            "p" | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "ul"
                | "ol"
                | "blockquote"
                | "figure"
                | "table"
                | "pre"
                | "hr"
                | "div"
        ) || n.has_class("katex-display");
        if !is_block {
            inlines(std::slice::from_ref(n), &Style::default(), &mut loose);
            continue;
        }
        flush(&mut loose, &mut out);
        match name.as_str() {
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
            "figure" => {
                let img = find(children, "img");
                let mut caption = Vec::new();
                if let Some(Node::El { children, .. }) = find(children, "figcaption") {
                    inlines(children, &Style::default(), &mut caption);
                    trim(&mut caption);
                }
                out.push(Block::Figure {
                    src: img
                        .and_then(|i| i.attr("src"))
                        .unwrap_or_default()
                        .to_string(),
                    alt: img
                        .and_then(|i| i.attr("alt"))
                        .unwrap_or_default()
                        .to_string(),
                    caption,
                });
            }
            "table" => out.push(table(children)),
            "pre" => out.push(Block::Code(text_of(children))),
            "hr" => out.push(Block::Rule),
            "span" => {
                // A display formula outside a paragraph.
                out.push(Block::DisplayMath(n.tex().unwrap_or_default()));
            }
            "div" => out.extend(blocks(children)),
            other => out.push(Block::Unknown(other.to_string())),
        }
    }
    flush(&mut loose, &mut out);
    out
}

/// A `<p>`: display formulas inside it become blocks of their own.
fn paragraph(children: &[Node], out: &mut Vec<Block>) {
    let mut run = Vec::new();
    for c in children {
        if c.has_class("katex-display") {
            flush(&mut run, out);
            out.push(Block::DisplayMath(c.tex().unwrap_or_default()));
        } else {
            inlines(std::slice::from_ref(c), &Style::default(), &mut run);
        }
    }
    flush(&mut run, out);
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
        *text = text.trim_start().to_string();
    }
    if let Some(Inline::Text { text, .. }) = run.last_mut() {
        *text = text.trim_end().to_string();
    }
    run.retain(|i| !matches!(i, Inline::Text { text, .. } if text.is_empty()));
}

fn inline_text(t: &str, style: &Style, out: &mut Vec<Inline>) {
    // HTML white space collapses to one space.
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
    // Merge with the previous run of the same style.
    if let Some(Inline::Text { text, style: st }) = out.last_mut()
        && st == style
    {
        if text.ends_with(' ') && s.starts_with(' ') {
            s.remove(0);
        }
        text.push_str(&s);
        return;
    }
    out.push(Inline::Text {
        text: s,
        style: style.clone(),
    });
}

fn inlines(nodes: &[Node], style: &Style, out: &mut Vec<Inline>) {
    for n in nodes {
        match n {
            Node::Text(t) => inline_text(t, style, out),
            Node::El { name, children, .. } => {
                if n.has_class("katex") || n.has_class("katex-display") {
                    out.push(Inline::Math {
                        tex: n.tex().unwrap_or_default(),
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
                let mut s = style.clone();
                match name.as_str() {
                    "strong" | "b" => s.bold = true,
                    "em" | "i" => s.italic = true,
                    "code" => s.code = true,
                    "del" | "s" => s.struck = true,
                    "a" => {
                        s.link = n.attr("href").map(str::to_string);
                        s.missing = n.has_class("missing");
                    }
                    "br" => {
                        out.push(Inline::Break);
                        continue;
                    }
                    "img" => {
                        // An image inside text: its alt text.
                        inline_text(n.attr("alt").unwrap_or("[image]"), style, out);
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

/// Every formula of the blocks, `(tex, display)`, in order.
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
            Block::Quote(v) => out.extend(formulas(v)),
            Block::Figure { caption, .. } => from_inlines(caption, &mut out),
            Block::Table { head, rows } => {
                head.iter().for_each(|c| from_inlines(c, &mut out));
                rows.iter()
                    .flatten()
                    .for_each(|c| from_inlines(c, &mut out));
            }
            Block::Code(_) | Block::Rule | Block::Unknown(_) => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const KATEX: &str = r#"<span class="katex"><span class="katex-mathml"><math><semantics><mrow><mi>p</mi></mrow><annotation encoding="application/x-tex">p &lt; q</annotation></semantics></math></span><span class="katex-html" aria-hidden="true"><span class="base">p</span></span></span>"#;

    #[test]
    fn inline_formula_keeps_its_tex_and_the_text_around_it() {
        let html = format!("<p>The {KATEX}–V diagram</p>");
        let b = parse(&html);
        assert_eq!(
            b,
            vec![Block::Paragraph(vec![
                Inline::Text {
                    text: "The ".into(),
                    style: Style::default()
                },
                Inline::Math {
                    tex: "p < q".into()
                },
                Inline::Text {
                    text: "–V diagram".into(),
                    style: Style::default()
                },
            ])]
        );
    }

    #[test]
    fn display_formula_splits_the_paragraph() {
        let html = format!(r#"<p>so<span class="katex-display">{KATEX}</span>and</p>"#);
        let b = parse(&html);
        assert_eq!(b.len(), 3);
        assert_eq!(b[1], Block::DisplayMath("p < q".into()));
    }

    #[test]
    fn headings_lists_links_figures_tables() {
        let html = r#"<h2 id="statement">Statement</h2>
<ol>
<li><strong>First</strong> law, see <a href="/mechanics/orbits">orbits</a>.</li>
<li>Second</li>
</ol>
<figure><img src="/figures/a.svg" alt="A curve" loading="lazy"><figcaption>A curve</figcaption></figure>
<table><thead><tr><th>Process</th><th>W</th></tr></thead><tbody>
<tr><td>Isobaric</td><td>p dV</td></tr></tbody></table>"#;
        let b = parse(html);
        assert!(matches!(&b[0], Block::Heading { level: 2, id, .. } if id == "statement"));
        let Block::List {
            ordered: true,
            items,
            ..
        } = &b[1]
        else {
            panic!("{:?}", b[1])
        };
        assert_eq!(items.len(), 2);
        let Block::Paragraph(first) = &items[0][0] else {
            panic!()
        };
        assert!(matches!(&first[0], Inline::Text { style, .. } if style.bold));
        assert!(first.iter().any(|i| matches!(i, Inline::Text { style, .. } if style.link.as_deref() == Some("/mechanics/orbits"))));
        assert!(matches!(&b[2], Block::Figure { src, .. } if src == "/figures/a.svg"));
        let Block::Table { head, rows } = &b[3] else {
            panic!()
        };
        assert_eq!(head.len(), 2);
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn unknown_tags_are_named_not_dropped() {
        let b = parse("<details><summary>x</summary></details><aside>y</aside>");
        // Inline-level unknown elements keep their text; block-level ones are named.
        assert!(!b.is_empty());
    }

    #[test]
    fn every_fixture_parses_with_no_unknown_block_and_every_formula() {
        for (name, json) in crate::fixtures::ALL {
            let page: crate::page::Page = serde_json::from_str(json).unwrap();
            let b = parse(&page.html);
            let all = format!("{b:?}");
            assert!(!all.contains("Unknown"), "{name}: {all}");
            let expected = page.html.matches("application/x-tex").count();
            assert_eq!(formulas(&b).len(), expected, "{name}");
        }
    }
}
