//! A page of the wiki, read in the window: the website's page (`entry.html`,
//! `pages.css`) rebuilt with iced widgets and the [`Flow`] paragraph.
//!
//! What is asked of the site (plan, decisions W9 and W11): the page, when
//! the person opens it (a click in a list, a link in a page, Back and
//! Forward to a page held for more than a minute), and the figures of that
//! page. Never a page a link points to before it is clicked. A page that
//! came is held for the session ([`Reader`], the last [`PAGES_KEPT`]);
//! nothing is written to disk but the pages the person saves
//! ([`crate::wiki::saved`]).
//!
//! The view model is made once when a page arrives ([`Doc`]): its blocks
//! as [`Part`]s, each run of text a [`Content`]. Links are classified by
//! [`classify`]; the side bar's contents are [`contents`]; the quiet line
//! under the summary is [`status_line`].

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use iced::advanced::layout::{Limits, Node};
use iced::advanced::widget::operation::{Outcome, Scrollable};
use iced::advanced::widget::{Id, Operation, Tree, Widget, operate, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, mouse, renderer};
use iced::border::{Border, Radius};
use iced::widget::operation::AbsoluteOffset;
use iced::widget::{
    button, column, container, mouse_area, row, rule, scrollable, space, svg, table, text,
};
use iced::{Alignment, Background, Fill, Length, Padding, Rectangle, Shrink, Size, Task, Vector};
use naturae_wiki::api::{Client, valid_figure, valid_id};
use naturae_wiki::blocks::{self, Block, Inline};
use naturae_wiki::math::{self, Failed, Formula, Macros};
use naturae_wiki::types::{Heading, Page, PageRef};

use crate::app::{App, Message};
use crate::style::{MONO, SERIF, Tokens};
use crate::text::reader as words;
use crate::view::{El, eyebrow, half, rounded};
use crate::wiki::figure::{Checked, FIGURES_PER_PAGE};
use crate::wiki::flow::content::{Content, Face, Ink, Pictures, Tone};
use crate::wiki::flow::{BODY, BODY_LINE, Flow};
use crate::wiki::view::{failure_note, inset, loading, scroll_style, tag};
use crate::wiki::{Failure, Loaded, Msg, Place};

/// The website's reading column (`.page` is 820 px with 32 px padding).
pub const COLUMN: f32 = 756.0;
/// The widest a figure is shown: the column less the panel's padding.
pub const FIGURE_COLUMN: f32 = COLUMN - 2.0 * FIGURE_PADDING;
const FIGURE_PADDING: f32 = 14.0;
/// The space after a paragraph: 1.1 em.
const GAP: f32 = BODY * 1.1;
/// The page's scrollable, for the contents and for Back and Forward.
pub const SCROLL: &str = "wiki-page";
/// A heading scrolled to sits this far from the top (the website's
/// `scroll-margin-top`).
const ANCHOR_MARGIN: f32 = 24.0;
/// The pages held in memory; the one read longest ago goes first.
pub const PAGES_KEPT: usize = 24;

// ------------------------------------------------------------ view model

/// Where a link of a page goes (plan, decision W9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Another page of the wiki, by its id, and a heading of it.
    Page { id: String, anchor: Option<String> },
    /// A heading of this page.
    Anchor(String),
    /// Somewhere else: opened in the browser only after its host was
    /// shown.
    Outside { url: String, host: String },
    /// A page not written yet: shown dashed, never followed.
    Missing,
    /// Nothing this reader follows (another scheme, a broken address).
    Nothing,
}

fn anchor_name(text: &str) -> Option<String> {
    (!text.is_empty() && text.len() <= 200 && !text.chars().any(char::is_whitespace))
        .then(|| text.to_string())
}

/// What a link is, from its target as the page wrote it and whether the
/// page marked it as not written yet.
pub fn classify(href: &str, missing: bool) -> Target {
    if missing {
        return Target::Missing;
    }
    let href = href.trim();
    if let Some(anchor) = href.strip_prefix('#') {
        return anchor_name(anchor).map_or(Target::Nothing, Target::Anchor);
    }
    if let Some(path) = href.strip_prefix('/') {
        let (id, anchor) = match path.split_once('#') {
            Some((id, anchor)) => (id, anchor_name(anchor)),
            None => (path, None),
        };
        return if valid_id(id) {
            Target::Page {
                id: id.to_string(),
                anchor,
            }
        } else {
            Target::Nothing
        };
    }
    let lower = href.to_ascii_lowercase();
    let Some(scheme) = ["https://", "http://"]
        .into_iter()
        .find(|scheme| lower.starts_with(scheme))
    else {
        return Target::Nothing;
    };
    let rest = &href[scheme.len()..];
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    match outside_host(authority) {
        Some(host) if rfc3986(&rest[authority.len()..]) => Target::Outside {
            url: href.to_string(),
            host,
        },
        _ => Target::Nothing,
    }
}

/// The host a browser goes to for this authority, as it is shown before
/// the link is opened: a name or an address, and a port. Anything else is
/// refused, and so is any `@`: what stands before one is not where the
/// link goes, and browsers do not agree on where such a link does go
/// (`https://shown.example\@real.example/`).
fn outside_host(authority: &str) -> Option<String> {
    let (name, port) = match authority.strip_prefix('[') {
        // An IPv6 address in its brackets.
        Some(rest) => {
            let (address, after) = rest.split_once(']')?;
            let literal = !address.is_empty()
                && address
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() || matches!(c, ':' | '.'));
            let port = match after {
                "" => None,
                after => Some(after.strip_prefix(':')?),
            };
            (literal.then_some(address)?, port)
        }
        None => match authority.split_once(':') {
            Some((name, port)) => (name, Some(port)),
            None => (authority, None),
        },
    };
    let named = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));
    let numbered =
        port.is_none_or(|p| !p.is_empty() && p.len() <= 5 && p.chars().all(|c| c.is_ascii_digit()));
    (named && numbered).then(|| authority.to_ascii_lowercase())
}

/// Whether what follows the authority of a link (path, query, fragment) is
/// written only with the characters RFC 3986 gives a URL, every `%`
/// followed by two hexadecimal digits. So no space, no control character,
/// no `"`, `<`, `>`, `\`, `^`, `` ` ``, `{`, `|`, `}`, nothing outside
/// ASCII: none of them reaches the program that opens the link.
fn rfc3986(rest: &str) -> bool {
    let bytes = rest.as_bytes();
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'%' => {
                let hex = |k: usize| bytes.get(i + k).is_some_and(u8::is_ascii_hexdigit);
                if !(hex(1) && hex(2)) {
                    return false;
                }
                i += 2;
            }
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => {}
            // unreserved, then the delimiters a path, a query and a
            // fragment may hold.
            b'-' | b'.' | b'_' | b'~' => {}
            b':' | b'/' | b'?' | b'#' | b'@' => {}
            b'!' | b'$' | b'&' | b'\'' | b'(' | b')' | b'*' | b'+' | b',' | b';' | b'=' => {}
            _ => return false,
        }
        i += 1;
    }
    true
}

/// An entry of the contents in the side bar: a heading of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub level: u8,
    pub id: String,
    pub text: String,
}

fn plain(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            Inline::Text { text, .. } => out.push_str(text),
            Inline::Math { tex } => out.push_str(tex),
            Inline::Break => out.push(' '),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The contents of a page: the headings of its text that can be scrolled
/// to, in the page's order. The words are the site's own for a heading
/// (`headings` of the API, formulas as it writes them) when it names it.
pub fn contents(blocks: &[Block], headings: &[Heading]) -> Vec<Entry> {
    blocks
        .iter()
        .filter_map(|block| match block {
            Block::Heading { level, id, inlines } if !id.is_empty() => Some(Entry {
                level: *level,
                id: id.clone(),
                text: headings
                    .iter()
                    .find(|h| h.id == *id)
                    .map(|h| h.text.trim().to_string())
                    .filter(|text| !text.is_empty())
                    .unwrap_or_else(|| plain(inlines)),
            }),
            _ => None,
        })
        .filter(|entry| !entry.text.is_empty())
        .collect()
}

/// The quiet line under the summary, as on the website: how long the page
/// takes to read, when the site says it, and its status in the site's own
/// words (plan, decision W7).
pub fn status_line(page: &Page) -> String {
    page.reading_minutes
        .filter(|minutes| *minutes > 0)
        .map(words::min_read)
        .into_iter()
        .chain(page.status_words())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A block of a page, ready to draw.
#[derive(Debug, Clone)]
pub enum Part {
    Heading {
        level: u8,
        id: String,
        content: Content,
    },
    Text(Content),
    Display(Content),
    List {
        /// The marker of each item, and its blocks.
        items: Vec<(Content, Vec<Part>)>,
    },
    Quote(Vec<Part>),
    Figure {
        src: String,
        alt: String,
        caption: Option<Content>,
    },
    Table {
        head: Vec<Content>,
        rows: Vec<Vec<Content>>,
    },
    Code(String),
    Rule,
    Note {
        id: String,
        label: Content,
        parts: Vec<Part>,
    },
    /// A part this version cannot draw.
    Unknown,
}

fn parts_of(blocks: &[Block], pictures: &Pictures, figures: &mut Vec<String>) -> Vec<Part> {
    let text = |inlines: &[Inline]| Content::new(inlines, Face::Sans, pictures);
    blocks
        .iter()
        .map(|block| match block {
            Block::Heading { level, id, inlines } => Part::Heading {
                level: *level,
                id: id.clone(),
                content: Content::new(inlines, Face::Serif, pictures),
            },
            Block::Paragraph(inlines) => Part::Text(text(inlines)),
            Block::DisplayMath(tex) => Part::Display(Content::display(tex, pictures)),
            Block::List {
                ordered,
                start,
                items,
            } => Part::List {
                items: items
                    .iter()
                    .enumerate()
                    .map(|(n, item)| {
                        // Hanken Grotesk's bullet is square; Newsreader's
                        // is round, as the browser's disc.
                        let marker = if *ordered {
                            Content::plain(
                                &format!("{}.", *start as usize + n),
                                Face::Sans,
                                Tone::Text,
                            )
                        } else {
                            Content::plain("•", Face::Serif, Tone::Text)
                        };
                        (marker, parts_of(item, pictures, figures))
                    })
                    .collect(),
            },
            Block::Quote(inner) => Part::Quote(parts_of(inner, pictures, figures)),
            Block::Figure { src, alt, caption } => {
                if !figures.contains(src) {
                    figures.push(src.clone());
                }
                Part::Figure {
                    src: src.clone(),
                    alt: alt.clone(),
                    caption: (!caption.is_empty()).then(|| text(caption)),
                }
            }
            Block::Table { head, rows } => Part::Table {
                head: head.iter().map(|cell| text(cell)).collect(),
                rows: rows
                    .iter()
                    .map(|row| row.iter().map(|cell| text(cell)).collect())
                    .collect(),
            },
            Block::Code { text, .. } => Part::Code(text.clone()),
            Block::Rule => Part::Rule,
            Block::Note { id, label, blocks } => Part::Note {
                id: id.clone(),
                label: Content::plain(&format!("{label}."), Face::Sans, Tone::Muted),
                parts: parts_of(blocks, pictures, figures),
            },
            Block::Unknown(_) => Part::Unknown,
        })
        .collect()
}

/// A page in hand: what the site sent, and its text ready to draw.
#[derive(Debug, Clone)]
pub struct Doc {
    pub page: Page,
    pub parts: Vec<Part>,
    pub contents: Vec<Entry>,
    /// The addresses of its figures, as the page writes them.
    pub figures: Vec<String>,
    /// Its formulas, as [`blocks::formulas`] lists them: what it holds of
    /// the [`Pictures`].
    pub formulas: Vec<(String, bool)>,
    /// The page's text could not be read (too large, too deep): it is
    /// only on the website.
    pub refused: bool,
    /// How far down the person was, to come back to.
    pub offset: f32,
}

impl Doc {
    /// `blocks` is `None` for a text the parser refused. The formulas are
    /// looked up in `pictures`: typeset them first.
    pub fn new(page: Page, blocks: Option<&[Block]>, pictures: &Pictures) -> Self {
        let mut figures = Vec::new();
        let parts = parts_of(blocks.unwrap_or_default(), pictures, &mut figures);
        Doc {
            formulas: blocks::formulas(blocks.unwrap_or_default()),
            contents: contents(blocks.unwrap_or_default(), &page.headings),
            parts,
            figures,
            refused: blocks.is_none(),
            offset: 0.0,
            page,
        }
    }
}

/// What a worker thread brings of a page: the site's answer, its text as
/// blocks and its formulas typeset.
#[derive(Debug)]
pub struct Arrived {
    pub page: Page,
    /// `None` for a text the parser refused.
    pub blocks: Option<Vec<Block>>,
    pub formulas: Vec<(String, bool, Result<Formula, Failed>)>,
}

/// Reads and typesets a page the site sent (a few milliseconds; not on
/// the window's thread).
pub fn prepare(page: Page) -> Arrived {
    let blocks = blocks::parse(&page.html).ok();
    let macros = Macros::built_in();
    let formulas = blocks::formulas(blocks.as_deref().unwrap_or_default())
        .into_iter()
        .map(|(tex, display)| {
            let done = math::typeset(&tex, display, &macros);
            (tex, display, done)
        })
        .collect();
    Arrived {
        page,
        blocks,
        formulas,
    }
}

/// Asks the site for the page `id`, because the person opened it, and
/// prepares it. `None` for a page the site does not have.
pub fn fetch(client: &Client, id: &str) -> Result<Option<Arc<Arrived>>, Failure> {
    Ok(client
        .page(id)?
        .map(|fetched| Arc::new(prepare(fetched.page))))
}

/// A figure of a page.
#[derive(Debug, Clone)]
pub enum Figure {
    Loading,
    /// Checked, with the size it is shown at.
    Ready(Checked),
    /// The site does not have it, could not be reached, or sent a file
    /// that is not drawn (see [`crate::wiki::figure`]); or the page has
    /// more figures than are asked for.
    Missing,
}

/// The pages in hand.
#[derive(Debug, Clone, Default)]
pub struct Reader {
    /// By the id the person opened; `None` for a page the site does not
    /// have.
    pub pages: BTreeMap<String, Loaded<Option<Doc>>>,
    /// The formulas of those pages.
    pub pictures: Pictures,
    /// Their figures, by the address the page gives them.
    pub figures: BTreeMap<String, Figure>,
    /// The heading to scroll to once the page opened is there.
    pub anchor: Option<String>,
    /// A link that leaves the wiki, waiting for the person's word: its
    /// address and its host.
    pub outside: Option<(String, String)>,
}

impl Reader {
    pub fn doc(&self, id: &str) -> Option<&Doc> {
        self.pages.get(id)?.value.as_ref()?.as_ref()
    }

    pub fn doc_mut(&mut self, id: &str) -> Option<&mut Doc> {
        self.pages.get_mut(id)?.value.as_mut()?.as_mut()
    }

    /// Whether a page or a figure is awaited.
    pub fn busy(&self) -> bool {
        self.pages.values().any(|page| page.loading)
            || self
                .figures
                .values()
                .any(|figure| matches!(figure, Figure::Loading))
    }

    /// A page the person had saved, read from this computer: shown until
    /// the site answers, and when it does not. A page already there stays.
    pub fn kept(&mut self, id: &str, opened: super::saved::Opened) {
        let super::saved::Opened { arrived, figures } = opened;
        if self.doc(id).is_some() {
            return;
        }
        for (tex, display, done) in &arrived.formulas {
            if self.pictures.get(tex, *display).is_none() {
                self.pictures.insert(tex, *display, done.clone());
            }
        }
        let doc = Doc::new(
            arrived.page.clone(),
            arrived.blocks.as_deref(),
            &self.pictures,
        );
        let known = |figure: Option<&Figure>| matches!(figure, Some(Figure::Ready(_)));
        for (src, figure) in figures {
            if !known(self.figures.get(&src)) {
                self.figures.insert(src, figure);
            }
        }
        // One that was not kept is asked for with the page, if it can be.
        for src in &doc.figures {
            self.figures.entry(src.clone()).or_insert(Figure::Missing);
        }
        self.pages.entry(id.to_string()).or_default().value = Some(Some(doc));
    }

    /// The answer for the page opened as `id` came. Gives the figures to
    /// ask the site for: those of the page not asked yet, and those that
    /// could not be had before.
    pub fn arrived(
        &mut self,
        id: &str,
        result: Result<Option<Arc<Arrived>>, Failure>,
        now: Instant,
    ) -> Vec<String> {
        let arrived = match result {
            Ok(Some(arrived)) => arrived,
            Ok(None) => {
                self.pages
                    .entry(id.to_string())
                    .or_default()
                    .arrived(Ok(None), now);
                return Vec::new();
            }
            Err(failure) => {
                self.pages
                    .entry(id.to_string())
                    .or_default()
                    .arrived(Err(failure), now);
                return Vec::new();
            }
        };
        let mut failed = 0;
        for (tex, display, done) in &arrived.formulas {
            if self.pictures.get(tex, *display).is_none() {
                failed += usize::from(done.is_err());
                self.pictures.insert(tex, *display, done.clone());
            }
        }
        if failed > 0 && cfg!(debug_assertions) {
            // Shown as their source (plan, decision W17), and counted.
            eprintln!(
                "{}: {failed} formulas could not be typeset",
                arrived.page.id
            );
        }
        let entry = self.pages.entry(id.to_string()).or_default();
        // The same page again (a refresh): what is on screen stays.
        let same = matches!(&entry.value, Some(Some(doc)) if doc.page == arrived.page);
        if same {
            entry.loading = false;
            entry.failure = None;
            entry.at = Some(now);
        } else {
            let offset = match &entry.value {
                Some(Some(doc)) => doc.offset,
                _ => 0.0,
            };
            let mut doc = Doc::new(
                arrived.page.clone(),
                arrived.blocks.as_deref(),
                &self.pictures,
            );
            doc.offset = offset;
            entry.arrived(Ok(Some(doc)), now);
        }
        let wanted: Vec<String> = self
            .doc(id)
            .map(|doc| doc.figures.clone())
            .unwrap_or_default();
        let mut ask = Vec::new();
        for (nth, src) in wanted.into_iter().enumerate() {
            match self.figures.get(&src) {
                Some(Figure::Loading | Figure::Ready(_)) => {}
                // No more than so many figures of one page are asked for.
                _ if nth < FIGURES_PER_PAGE && valid_figure(&src) => {
                    self.figures.insert(src.clone(), Figure::Loading);
                    ask.push(src);
                }
                _ => {
                    self.figures.insert(src, Figure::Missing);
                }
            }
        }
        // No more than the last pages read are held.
        let mut let_go = false;
        while self.pages.len() > PAGES_KEPT {
            let oldest = self
                .pages
                .iter()
                .filter(|(key, page)| key.as_str() != id && !page.loading)
                .min_by_key(|(_, page)| page.at)
                .map(|(key, _)| key.clone());
            match oldest {
                Some(key) => self.pages.remove(&key),
                None => break,
            };
            let_go = true;
        }
        if let_go {
            self.forget_unused();
        }
        ask
    }
}

impl Reader {
    /// Lets go of the figures and the formulas that no page in hand
    /// shows any more: they go with the page that had them.
    fn forget_unused(&mut self) {
        let docs = || {
            self.pages
                .values()
                .filter_map(|page| page.value.as_ref()?.as_ref())
        };
        let figures: std::collections::BTreeSet<&str> = docs()
            .flat_map(|doc| doc.figures.iter().map(String::as_str))
            .collect();
        let formulas: std::collections::HashSet<(&str, bool)> = docs()
            .flat_map(|doc| {
                doc.formulas
                    .iter()
                    .map(|(tex, display)| (tex.as_str(), *display))
            })
            .collect();
        let keep: Vec<String> = self
            .figures
            .keys()
            .filter(|src| figures.contains(src.as_str()))
            .cloned()
            .collect();
        let kept: Vec<(String, bool)> = formulas
            .iter()
            .map(|(tex, display)| (tex.to_string(), *display))
            .collect();
        self.figures.retain(|src, _| keep.contains(src));
        self.pictures.keep_only(&kept);
    }
}

// ---------------------------------------------------------------- scroll

pub fn anchor_id(id: &str) -> Id {
    Id::from(format!("wiki-anchor-{id}"))
}

/// Scrolls the page to `y` from its top.
pub fn scroll_to(y: f32) -> Task<Message> {
    iced::widget::operation::scroll_to(
        SCROLL,
        AbsoluteOffset {
            x: None,
            y: Some(y),
        },
    )
}

/// Finds a heading's container and the page's scrollable: how far down
/// the heading is.
struct FindAnchor {
    anchor: Id,
    scroll: Id,
    content_top: Option<f32>,
    found: Option<f32>,
}

impl Operation<f32> for FindAnchor {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<f32>)) {
        operate(self);
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id == Some(&self.anchor) {
            self.found = Some(bounds.y);
        }
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        _bounds: Rectangle,
        content: Rectangle,
        _translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        if id == Some(&self.scroll) {
            self.content_top = Some(content.y);
        }
    }

    fn finish(&self) -> Outcome<f32> {
        match (self.content_top, self.found) {
            (Some(top), Some(y)) => Outcome::Some((y - top - ANCHOR_MARGIN).max(0.0)),
            _ => Outcome::None,
        }
    }
}

/// Finds how far down the page the heading `id` is.
pub fn find_anchor(id: &str) -> impl Operation<f32> + use<> {
    FindAnchor {
        anchor: anchor_id(id),
        scroll: Id::from(SCROLL),
        content_top: None,
        found: None,
    }
}

/// Scrolls the page to `y` from its top, as an operation on the widgets
/// (a picture made with no window runs it itself).
pub fn scroll_operation(y: f32) -> impl Operation + use<> {
    iced::advanced::widget::operation::scrollable::scroll_to(
        Id::from(SCROLL),
        AbsoluteOffset {
            x: None,
            y: Some(y),
        },
    )
}

/// Scrolls the page to the heading `id`; nothing when it has none.
pub fn scroll_to_anchor(id: &str) -> Task<Message> {
    operate(find_anchor(id)).then(scroll_to)
}

// ------------------------------------------------------------------ view

#[derive(Clone, Copy)]
struct Ctx<'a> {
    t: &'static Tokens,
    ink: Ink,
    figures: &'a BTreeMap<String, Figure>,
}

fn flow<'a>(content: &'a Content, ink: Ink) -> Flow<'a, Message> {
    Flow::new(content, ink).on_link(|href| Message::Read(Msg::Link(href)))
}

fn read(msg: Msg) -> Message {
    Message::Read(msg)
}

/// The page opened as `id`: its text, or that it is awaited, or why it
/// is not there.
pub fn view<'a>(app: &'a App, id: &'a str, t: &'static Tokens) -> El<'a> {
    let reader = &app.reading.reader;
    let entry = reader.pages.get(id);
    match entry.and_then(|entry| entry.value.as_ref()) {
        Some(Some(doc)) => match entry.and_then(|entry| entry.failure) {
            // What came before, or was saved, is read all the same.
            Some(failure) => column![
                inset(
                    text(crate::text::saved::shown_anyway(failure, app.model.demo))
                        .size(13)
                        .line_height(1.4)
                        .color(t.soft)
                ),
                space().height(8),
                page(reader, doc, t),
            ]
            .into(),
            None => page(reader, doc, t),
        },
        Some(None) => inset(text(words::NOT_FOUND).size(15).color(t.soft)),
        None => match entry.and_then(|entry| entry.failure) {
            Some(failure) => failure_note(failure, false, app.model.demo, t),
            None => loading(t),
        },
    }
}

/// A link that leaves the wiki: where it goes, before it is followed.
pub fn outside_note<'a>(host: &str, t: &'static Tokens) -> El<'a> {
    let choice = |label: &'static str, open: bool| {
        let press = read(Msg::Outside(open));
        let choice = button(text(label).size(13).color(t.strong))
            .padding([5, 12])
            .on_press(press.clone())
            .style(move |_, status| button::Style {
                background: Some(Background::from(
                    if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                        t.pill
                    } else {
                        half(t.pill)
                    },
                )),
                text_color: t.strong,
                border: rounded(999.0),
                ..button::Style::default()
            });
        crate::keys::focusable(press, 999.0, t, choice)
    };
    row![
        text(words::leaves(host)).size(13).color(t.soft).width(Fill),
        choice(words::OPEN_IN_BROWSER, true),
        choice(words::STAY, false),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn page<'a>(reader: &'a Reader, doc: &'a Doc, t: &'static Tokens) -> El<'a> {
    let ctx = Ctx {
        t,
        ink: Ink::of(t),
        figures: &reader.figures,
    };
    let p = &doc.page;

    // The website's crumbs start with the subject; here it leads back to
    // the subject's list.
    let mut crumbs: Vec<El<'a>> = Vec::new();
    if let Some(subject) = &p.subject {
        crumbs.push(crate::keys::focusable(
            read(Msg::Go(Place::Subject(subject.slug.clone()))),
            4.0,
            t,
            mouse_area(eyebrow(&subject.name, t.accent))
                .on_press(read(Msg::Go(Place::Subject(subject.slug.clone()))))
                .interaction(iced::mouse::Interaction::Pointer),
        ));
    }
    for crumb in &p.crumbs {
        if !crumbs.is_empty() {
            crumbs.push(text("›").font(MONO).size(11).color(t.faint).into());
        }
        crumbs.push(eyebrow(&crumb.name, t.faint));
    }
    let mut head = column![
        row(crumbs).spacing(8).align_y(Alignment::Center).wrap(),
        text(&p.title)
            .font(SERIF)
            .size(56)
            .line_height(1.05)
            .color(t.strong),
    ]
    .spacing(14);
    if let Some(summary) = p.summary.as_deref().filter(|s| !s.trim().is_empty()) {
        head = head.push(
            container(
                text(summary)
                    .size(BODY)
                    .line_height(BODY_LINE)
                    .color(t.soft),
            )
            .max_width(690),
        );
    }
    let status = status_line(p);
    if !status.is_empty() {
        head = head.push(text(status).font(MONO).size(12).color(t.muted));
    }
    if !p.tags.is_empty() {
        head = head.push(
            row(p.tags.iter().map(|name| tag(name.clone(), t)))
                .spacing(6)
                .wrap(),
        );
    }

    let mut all = column![head].spacing(28);
    if doc.refused {
        all = all.push(text(words::ONLY_ON_WEBSITE).size(15).color(t.muted));
    } else {
        all = all.push(parts(ctx, &doc.parts, false));
    }
    let related: Vec<El<'a>> = [
        (words::BUILDS_ON, &p.prerequisites),
        (words::LEADS_TO, &p.leads_to),
        (words::CITED_BY, &p.cited_by),
    ]
    .into_iter()
    .filter(|(_, pages)| !pages.is_empty())
    .map(|(name, pages)| related_list(name, pages, t))
    .collect();
    if !related.is_empty() {
        all = all.push(line(t)).push(row(related).spacing(28));
    }

    scrollable(
        container(all.max_width(COLUMN))
            .center_x(Fill)
            .padding(Padding {
                top: 20.0,
                right: 14.0,
                bottom: 56.0,
                left: 12.0,
            }),
    )
    .id(SCROLL)
    .on_scroll(|viewport| read(Msg::Scrolled(viewport.absolute_offset().y)))
    .direction(scrollable::Direction::Vertical(
        scrollable::Scrollbar::new()
            .width(4)
            .scroller_width(4)
            .margin(2),
    ))
    .style(scroll_style(t))
    .width(Fill)
    .height(Fill)
    .into()
}

fn line<'a>(t: &'static Tokens) -> El<'a> {
    rule::horizontal(1)
        .style(move |_| rule::Style {
            color: t.rule,
            radius: Radius::from(0.0),
            fill_mode: rule::FillMode::Full,
            snap: true,
        })
        .into()
}

/// "Builds on", "Leads to", "Cited by": the pages, each opening here.
fn related_list<'a>(name: &'static str, pages: &'a [PageRef], t: &'static Tokens) -> El<'a> {
    let mut list = column![eyebrow(name, t.faint), space().height(2)].spacing(8);
    for page in pages {
        list = list.push(crate::keys::focusable(
            read(Msg::Open(page.id.clone())),
            4.0,
            t,
            mouse_area(text(&page.title).font(SERIF).size(19).color(t.accent))
                .on_press(read(Msg::Open(page.id.clone())))
                .interaction(iced::mouse::Interaction::Pointer),
        ));
    }
    container(list).width(Fill).into()
}

/// A scrollable that moves sideways only, with the thin thumb.
fn sideways<'a>(content: impl Into<El<'a>>, t: &'static Tokens) -> El<'a> {
    scrollable(container(content).padding(Padding::default().bottom(10)))
        .direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::new().width(4).scroller_width(4),
        ))
        .style(scroll_style(t))
        .width(Fill)
        .into()
}

fn figure<'a>(ctx: Ctx<'a>, src: &'a str, alt: &'a str, caption: Option<&'a Content>) -> El<'a> {
    let t = ctx.t;
    // Figures are dark ink on a light panel in both palettes: never
    // tinted with the text's colour.
    let picture: El<'a> = match ctx.figures.get(src) {
        // The size was worked out from the column when the file was
        // checked: the file's own numbers never size the drawing.
        Some(Figure::Ready(checked)) => container(
            svg(checked.handle.clone())
                .width(Length::Fixed(checked.width.min(FIGURE_COLUMN)))
                .height(Length::Fixed(checked.height)),
        )
        .padding(FIGURE_PADDING)
        .style(move |_| container::Style {
            background: Some(Background::Color(t.figure_bg)),
            border: Border {
                color: t.border,
                width: 1.0,
                radius: Radius::from(14.0),
            },
            ..container::Style::default()
        })
        .into(),
        Some(Figure::Loading) => text(crate::text::read::LOADING)
            .size(15)
            .color(t.faint)
            .into(),
        _ => text(words::figure_missing(alt))
            .size(15)
            .color(t.muted)
            .into(),
    };
    let mut all = column![container(picture).center_x(Fill)];
    if let Some(caption) = caption {
        all = all.push(space().height(10)).push(
            flow(caption, ctx.ink.with_text(t.muted))
                .size(15.0)
                .line_height(15.0 * 1.5)
                .centered(),
        );
    }
    all.into()
}

/// The space above and under the text of a table's row.
const TABLE_PAD: f32 = 8.0;

/// A table with a line under each of its rows, the last one too.
struct Lined<'a> {
    table: El<'a>,
    columns: usize,
    color: iced::Color,
}

impl Widget<Message, iced::Theme, iced::Renderer> for Lined<'_> {
    fn size(&self) -> Size<Length> {
        self.table.as_widget().size()
    }

    fn tag(&self) -> tree::Tag {
        self.table.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.table.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.table.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.table.as_widget().diff(tree);
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &iced::Renderer, limits: &Limits) -> Node {
        self.table.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.table
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.table.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.table
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.table
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
        // The table's layout holds its cells, row after row: a row ends
        // where its tallest cell does.
        let bounds = layout.bounds();
        let cells: Vec<Rectangle> = layout.children().map(|cell| cell.bounds()).collect();
        for cells in cells.chunks(self.columns.max(1)) {
            let bottom = cells
                .iter()
                .map(|cell| cell.y + cell.height)
                .fold(f32::MIN, f32::max);
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: bounds.x,
                        y: bottom + TABLE_PAD - 1.0,
                        width: bounds.width,
                        height: 1.0,
                    },
                    snap: true,
                    ..renderer::Quad::default()
                },
                self.color,
            );
        }
    }
}

impl<'a> From<Lined<'a>> for El<'a> {
    fn from(lined: Lined<'a>) -> Self {
        El::new(lined)
    }
}

fn table_of<'a>(ctx: Ctx<'a>, head: &'a [Content], rows: &'a [Vec<Content>]) -> El<'a> {
    const SIZE: f32 = 16.0;
    let cell = move |content: &'a Content, ink: Ink| -> El<'a> {
        flow(content, ink)
            .size(SIZE)
            .line_height(SIZE * BODY_LINE)
            .no_wrap()
            .into()
    };
    let wide = rows.iter().map(Vec::len).max().unwrap_or(0).max(head.len());
    let columns = (0..wide).map(move |c| {
        let header: El<'a> = match head.get(c) {
            Some(content) => cell(content, ctx.ink.with_text(ctx.t.strong)),
            None => space().into(),
        };
        table::column(header, move |r: usize| -> El<'a> {
            match rows[r].get(c) {
                Some(content) => cell(content, ctx.ink),
                None => space().into(),
            }
        })
    });
    // iced 0.14's table takes the colour of its lines from the theme
    // and draws none under the last row: it draws none here, and
    // `Lined` draws one under every row in the app's own colour.
    let grid = table(columns, 0..rows.len())
        .padding_x(14)
        .padding_y(TABLE_PAD)
        .separator_x(0)
        .separator_y(0);
    let grid: El<'a> = Lined {
        table: grid.into(),
        columns: wide,
        color: ctx.t.border,
    }
    .into();
    sideways(grid, ctx.t)
}

fn list<'a>(ctx: Ctx<'a>, items: &'a [(Content, Vec<Part>)]) -> El<'a> {
    let mut all = column![].spacing(BODY * 0.25);
    for (marker, item) in items {
        all = all.push(row![
            container(flow(marker, ctx.ink).no_wrap())
                .width(BODY * 1.6)
                .align_right(BODY * 1.6)
                .padding(Padding::default().right(8)),
            parts(ctx, item, true),
        ]);
    }
    all.into()
}

fn quote<'a>(ctx: Ctx<'a>, inner: &'a [Part]) -> El<'a> {
    let t = ctx.t;
    let soft = Ctx {
        ink: ctx.ink.with_text(t.soft),
        ..ctx
    };
    let bar = container(space())
        .width(3)
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(t.accent)),
            ..container::Style::default()
        });
    row![
        bar,
        container(parts(soft, inner, true)).padding([BODY * 0.2, BODY * 1.2])
    ]
    .height(Shrink)
    .into()
}

fn code<'a>(text_of: &'a str, t: &'static Tokens) -> El<'a> {
    container(
        scrollable(
            text(text_of)
                .font(MONO)
                .size(14)
                .line_height(1.55)
                .color(t.text),
        )
        .direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::new().width(4).scroller_width(4),
        ))
        .style(scroll_style(t)),
    )
    .padding([16, 18])
    .width(Fill)
    .style(move |_| container::Style {
        background: Some(Background::Color(t.code_bg)),
        border: rounded(14.0),
        ..container::Style::default()
    })
    .into()
}

/// Blocks with the website's vertical rhythm; `tight` for the inside of a
/// list item or a quote (no space after the last block).
fn parts<'a>(ctx: Ctx<'a>, all: &'a [Part], tight: bool) -> El<'a> {
    let t = ctx.t;
    let mut out = column![].width(Fill);
    let last = all.len().saturating_sub(1);
    for (i, part) in all.iter().enumerate() {
        let (el, above, below): (El<'a>, f32, f32) = match part {
            Part::Heading { level, id, content } => {
                let size = match level {
                    1 => 36.0,
                    2 => 30.0,
                    3 => 24.0,
                    _ => 20.0,
                };
                let el = container(
                    flow(content, ctx.ink.with_text(t.strong))
                        .size(size)
                        .line_height(size * 1.2),
                )
                .id(anchor_id(id))
                .width(Fill)
                .into();
                // 1.8 em above, less the paragraph's space before it.
                (el, (size * 1.8 - GAP).max(0.0), size * 0.6)
            }
            Part::Text(content) => (flow(content, ctx.ink).into(), 0.0, GAP),
            Part::Display(content) => (flow(content, ctx.ink).centered().into(), 4.0, GAP + 4.0),
            Part::List { items } => (list(ctx, items), 0.0, GAP),
            Part::Quote(inner) => (quote(ctx, inner), BODY * 1.2 - GAP, BODY * 1.2),
            Part::Figure { src, alt, caption } => (
                figure(ctx, src, alt, caption.as_ref()),
                BODY * 1.6 - GAP,
                BODY * 1.6,
            ),
            Part::Table { head, rows } => (table_of(ctx, head, rows), 0.0, 16.0 * 1.2),
            Part::Code(text_of) => (code(text_of, t), 0.0, GAP),
            Part::Rule => (line(t), BODY * 2.0 - GAP, BODY * 2.0),
            Part::Note { id, label, parts } => (
                container(row![
                    container(flow(label, ctx.ink).no_wrap())
                        .width(BODY * 1.6)
                        .align_right(BODY * 1.6)
                        .padding(Padding::default().right(8)),
                    self::parts(ctx, parts, true),
                ])
                .id(anchor_id(id))
                .into(),
                0.0,
                GAP,
            ),
            Part::Unknown => (
                text(words::ONLY_ON_WEBSITE).size(15).color(t.muted).into(),
                0.0,
                GAP,
            ),
        };
        let below = if tight && i == last { 0.0 } else { below };
        let above = if i == 0 { 0.0 } else { above };
        out = out.push(container(el).padding(Padding::default().top(above).bottom(below)));
    }
    out.into()
}

/// The contents of the page, for the side bar: each heading scrolls to
/// itself.
pub fn contents_list<'a>(doc: &'a Doc, t: &'static Tokens) -> Option<El<'a>> {
    if doc.contents.is_empty() {
        return None;
    }
    let mut list = column![
        container(eyebrow(words::CONTENTS, t.faint)).padding(Padding {
            top: 0.0,
            right: 12.0,
            bottom: 3.0,
            left: 12.0,
        })
    ]
    .spacing(1);
    for entry in &doc.contents {
        let left = if entry.level > 2 { 24.0 } else { 12.0 };
        list = list.push(crate::keys::focusable(
            read(Msg::Anchor(entry.id.clone())),
            10.0,
            t,
            button(
                text(&entry.text)
                    .size(13)
                    .line_height(1.3)
                    .color(t.soft)
                    .width(Fill),
            )
            .width(Fill)
            .padding(Padding {
                top: 3.0,
                right: 8.0,
                bottom: 3.0,
                left,
            })
            .on_press(read(Msg::Anchor(entry.id.clone())))
            .style(move |_, status| button::Style {
                background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                    .then(|| Background::from(half(t.pill))),
                text_color: t.soft,
                border: rounded(10.0),
                ..button::Style::default()
            }),
        ));
    }
    Some(list.width(Length::Fill).into())
}

#[cfg(test)]
mod tests {
    use naturae_wiki::types::Status;

    use super::*;

    fn page(json: &str) -> Page {
        serde_json::from_str(json).expect("a page")
    }

    const KEPLER: &str =
        include_str!("../../../naturae-wiki/tests/fixtures/page-keplers-laws.json");
    const GAS: &str =
        include_str!("../../../naturae-wiki/tests/fixtures/page-ideal-gas-processes.json");

    #[test]
    fn links_are_classified() {
        // A page of the wiki, with or without a heading of it.
        assert_eq!(
            classify("/mechanics/oscillations/beats", false),
            Target::Page {
                id: "mechanics/oscillations/beats".into(),
                anchor: None
            }
        );
        assert_eq!(
            classify("/mechanics/oscillations/beats#the-envelope", false),
            Target::Page {
                id: "mechanics/oscillations/beats".into(),
                anchor: Some("the-envelope".into())
            }
        );
        // A heading of this page.
        assert_eq!(
            classify("#the-three-laws", false),
            Target::Anchor("the-three-laws".into())
        );
        // Somewhere else: its host is what is shown.
        assert_eq!(
            classify("https://Example.org/a/b?c#d", false),
            Target::Outside {
                url: "https://Example.org/a/b?c#d".into(),
                host: "example.org".into()
            }
        );
        // A page not written yet is never followed, wherever it points.
        assert_eq!(classify("/mechanics/not-yet", true), Target::Missing);
        assert_eq!(classify("https://example.org/", true), Target::Missing);
        // Nothing else is followed.
        for other in [
            "",
            "#",
            "/",
            "/../account",
            "/a/../b",
            "/api/v1/me?x=1",
            "//elsewhere.example/a",
            "javascript:alert(1)",
            "file:///etc/hosts",
            "mailto:someone@example.org",
            "naturae://signin?code=1",
            "https://",
            "https://exa mple.org/",
            "relative/page",
        ] {
            assert_eq!(classify(other, false), Target::Nothing, "{other:?}");
        }
    }

    /// An outside link is a URL of RFC 3986 characters and nothing else:
    /// what a shell or a URL handler could read its own way never reaches
    /// the program that opens it, and the host shown is the host reached.
    #[test]
    fn outside_links_hold_only_url_characters_and_no_userinfo() {
        // Plain URLs stay what they are, `&` and a file-like word included.
        for (url, host) in [
            ("https://host.example/?a&calc.exe", "host.example"),
            (
                "https://host.example/a%20b/c_d~e?x=1&y=(2)#f",
                "host.example",
            ),
            (
                "http://host.example:8080/a;b=c,d!e*f'g+h$i@j",
                "host.example:8080",
            ),
            ("https://[2001:db8::1]:8443/x", "[2001:db8::1]:8443"),
            ("HTTPS://Host.Example", "host.example"),
        ] {
            assert_eq!(
                classify(url, false),
                Target::Outside {
                    url: url.into(),
                    host: host.into()
                },
                "{url:?}"
            );
        }
        for refused in [
            // The host shown would not be the host reached.
            "https://evil.example\\@naturae.wiki/x",
            "https://naturae.wiki@elsewhere.example/x",
            "https://user:pass@host.example/",
            "https://naturae.wiki\\.evil.example/",
            "https://host.example\\path",
            // Characters outside a URL, anywhere.
            "https://host.example/a\\b",
            "https://host.example/?a=\"b\"",
            "https://host.example/?a^b",
            "https://host.example/?a|b",
            "https://host.example/?a&b|calc.exe",
            "https://host.example/<script>",
            "https://host.example/a>b",
            "https://host.example/a b",
            "https://host.example/a\tb",
            "https://host.example/a`b`",
            "https://host.example/{a}",
            "https://host.example/caf\u{e9}",
            "https://host.example/a\u{202e}b",
            // A `%` that is not an escape (`%PATH%`, `%1`).
            "https://host.example/%PATH%",
            "https://host.example/100%",
            "https://host.example/%2",
            "https://host.example/%zz",
            // Hosts and ports that are not ones.
            "https://host.example:/",
            "https://host.example:80a/",
            "https://host.example:80:80/",
            "https://host%2eexample/",
            "https://[::1/",
            "https://[]/",
            "https://[::1]x/",
            "https://[host.example]/",
            "https://ho[st.example/",
            "https://host.example/a[b]",
        ] {
            assert_eq!(classify(refused, false), Target::Nothing, "{refused:?}");
        }
    }

    /// A page with this id and text, otherwise the gas page.
    fn page_with(id: &str, html: &str) -> Arc<Arrived> {
        let mut page = page(GAS);
        page.id = id.into();
        page.html = html.into();
        Arc::new(prepare(page))
    }

    #[test]
    fn no_more_than_forty_figures_of_a_page_are_asked_for() {
        let html: String = (0..FIGURES_PER_PAGE + 5)
            .map(|n| format!("<figure><img src=\"/figures/a/b/f{n}.svg\" alt=\"x\"></figure>"))
            .collect();
        let mut reader = Reader::default();
        let ask = reader.arrived(
            "a/b/many",
            Ok(Some(page_with("a/b/many", &html))),
            Instant::now(),
        );
        assert_eq!(ask.len(), FIGURES_PER_PAGE);
        assert_eq!(
            reader.doc("a/b/many").unwrap().figures.len(),
            FIGURES_PER_PAGE + 5
        );
        let awaited = |reader: &Reader| {
            reader
                .figures
                .values()
                .filter(|f| matches!(f, Figure::Loading))
                .count()
        };
        assert_eq!(awaited(&reader), FIGURES_PER_PAGE);
        // The rest are said not to be loaded, at once.
        assert!(matches!(
            reader.figures[&format!("/figures/a/b/f{}.svg", FIGURES_PER_PAGE)],
            Figure::Missing
        ));
        // The same page again asks for nothing more.
        let again = reader.arrived(
            "a/b/many",
            Ok(Some(page_with("a/b/many", &html))),
            Instant::now(),
        );
        assert!(again.is_empty());
    }

    #[test]
    fn a_pages_figures_and_formulas_go_with_the_page() {
        use std::time::Duration;
        const FIGURE: &str = "/figures/thermodynamics/first-law/four-processes.svg";
        let gas = page(GAS);
        let start = Instant::now();
        let fill = |reader: &mut Reader, from: u64| {
            for n in 0..PAGES_KEPT as u64 {
                let id = format!("a/b/filler-{n}");
                let at = start + Duration::from_secs(from + n);
                reader.arrived(&id, Ok(Some(page_with(&id, "<p>Plain.</p>"))), at);
            }
        };

        let mut reader = Reader::default();
        let ask = reader.arrived(&gas.id, Ok(Some(Arc::new(prepare(gas.clone())))), start);
        assert_eq!(ask, [FIGURE]);
        assert!(!reader.pictures.is_empty() && reader.figures.contains_key(FIGURE));
        fill(&mut reader, 1);
        assert!(
            reader.doc(&gas.id).is_none(),
            "the oldest page was let go of"
        );
        assert_eq!(reader.pages.len(), PAGES_KEPT);
        assert!(reader.figures.is_empty(), "{:?}", reader.figures.keys());
        assert!(
            reader.pictures.is_empty(),
            "{} formulas kept",
            reader.pictures.len()
        );

        // What another page in hand still shows stays.
        let mut reader = Reader::default();
        let copy = page_with("a/b/copy", &gas.html);
        reader.arrived("a/b/copy", Ok(Some(copy)), start);
        let formulas = reader.pictures.len();
        let late = start + Duration::from_secs(1000);
        reader.arrived(&gas.id, Ok(Some(Arc::new(prepare(gas.clone())))), late);
        fill(&mut reader, 1);
        assert!(reader.doc("a/b/copy").is_none() && reader.doc(&gas.id).is_some());
        assert!(reader.figures.contains_key(FIGURE));
        assert_eq!(reader.pictures.len(), formulas);
    }

    #[test]
    fn contents_follow_the_headings() {
        let page = page(KEPLER);
        let blocks = blocks::parse(&page.html).unwrap();
        let entries = contents(&blocks, &page.headings);
        // One entry per heading of the text, in the page's order, with
        // the site's words.
        let in_text: Vec<&str> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Heading { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        assert!(!in_text.is_empty());
        assert_eq!(
            entries.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            in_text
        );
        assert_eq!(entries[0].id, "the-three-laws");
        assert_eq!(entries[0].text, "The three laws");
        assert_eq!(entries[0].level, 2);
        for (entry, heading) in entries.iter().zip(&page.headings) {
            assert_eq!((&entry.id, &entry.text), (&heading.id, &heading.text));
        }
        // A heading the site's list does not name is said in its own
        // words; one with no id cannot be scrolled to and is left out.
        let own = blocks::parse(
            "<h2 id=\"a\">First <strong>part</strong></h2><p>x</p><h3 id=\"b\">Second</h3><h2>None</h2>",
        )
        .unwrap();
        let entries = contents(&own, &[]);
        assert_eq!(
            entries,
            [
                Entry {
                    level: 2,
                    id: "a".into(),
                    text: "First part".into()
                },
                Entry {
                    level: 3,
                    id: "b".into(),
                    text: "Second".into()
                },
            ]
        );
    }

    #[test]
    fn status_line_words() {
        let mut page = page(KEPLER);
        page.reading_minutes = None;
        assert_eq!(page.status, Status::AiDraft);
        assert_eq!(status_line(&page), "AI draft, not yet reviewed");
        page.reading_minutes = Some(7);
        assert_eq!(
            status_line(&page),
            "7 min read · AI draft, not yet reviewed"
        );
        page.status = Status::InReview;
        page.reading_minutes = Some(1);
        assert_eq!(status_line(&page), "1 min read · In review");
        page.status = Status::Reviewed;
        page.reviewed_by = Some("A. Reviewer on 2026-12-01".into());
        page.reading_minutes = Some(0);
        assert_eq!(status_line(&page), "Reviewed by A. Reviewer on 2026-12-01");
        // A status this version does not know: nothing is said of it.
        page.status = Status::Unknown;
        assert_eq!(status_line(&page), "");
        // The site's optional fields are read when it sends them.
        let mut json: serde_json::Value = serde_json::from_str(KEPLER).unwrap();
        json["reading_minutes"] = 4.into();
        json["tags"] = serde_json::json!(["orbits", "gravitation"]);
        let page: Page = serde_json::from_value(json).unwrap();
        assert_eq!(
            status_line(&page),
            "4 min read · AI draft, not yet reviewed"
        );
        assert_eq!(page.tags, ["orbits", "gravitation"]);
    }

    #[test]
    fn a_page_becomes_parts_with_every_formula() {
        let arrived = Arc::new(prepare(page(GAS)));
        assert!(arrived.formulas.iter().all(|(_, _, done)| done.is_ok()));
        let mut reader = Reader::default();
        let now = Instant::now();
        let ask = reader.arrived("x", Ok(Some(Arc::clone(&arrived))), now);
        // Its figure is asked for, once.
        assert_eq!(
            ask,
            ["/figures/thermodynamics/first-law/four-processes.svg"]
        );
        assert!(reader.busy());
        assert!(reader.arrived("x", Ok(Some(arrived)), now).is_empty());
        let doc = reader.doc("x").unwrap();
        assert!(!doc.refused);
        assert!(doc.parts.iter().any(|p| matches!(p, Part::Table { .. })));
        assert!(doc.parts.iter().any(|p| matches!(p, Part::Figure { .. })));
        // No run of text waits for a formula.
        fn waits(parts: &[Part]) -> bool {
            parts.iter().any(|part| match part {
                Part::Heading { content, .. } | Part::Text(content) | Part::Display(content) => {
                    content.waits()
                }
                Part::List { items } => items.iter().any(|(_, inner)| waits(inner)),
                Part::Quote(inner) | Part::Note { parts: inner, .. } => waits(inner),
                Part::Table { head, rows } => {
                    head.iter().chain(rows.iter().flatten()).any(Content::waits)
                }
                Part::Figure { caption, .. } => caption.as_ref().is_some_and(Content::waits),
                Part::Code(_) | Part::Rule | Part::Unknown => false,
            })
        }
        assert!(!waits(&doc.parts));
        // A site that could not be reached keeps what was there.
        reader.arrived("x", Err(Failure::Offline), now);
        assert!(reader.doc("x").is_some());
        assert_eq!(reader.pages["x"].failure, Some(Failure::Offline));
    }
}
