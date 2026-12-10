//! A page drawn natively: the website's page layout (`entry.html`,
//! `pages.css`) rebuilt with iced widgets and the [`Flow`] paragraph.

use iced::widget::{Space, column, container, mouse_area, row, rule, scrollable, svg, table, text};
use iced::{Background, Border, Color, Element, Font, Length, Padding};

use crate::blocks::{Block, Inline};
use crate::flow::{Flow, Metrics, Piece};
use crate::math::Cache;
use crate::page::{Page, PageRef};
use crate::style::{self, MONO, SANS, SANS_MEDIUM, SERIF, Tokens};

/// Body text, as on the website: 18 px, line height 1.7.
pub const BODY: f32 = 18.0;
pub const BODY_LH: f32 = BODY * 1.7;
/// KaTeX on the website is 1.1 em of the text (`.prose .katex`).
pub const MATH_SCALE: f32 = 1.1;
/// The website's reading column: `.page` is 820 px with 32 px padding.
pub const COLUMN: f32 = 756.0;
/// Paragraph spacing: 1.1 em.
const PARA_GAP: f32 = BODY * 1.1;

#[derive(Debug, Clone)]
pub enum Message {
    Link(String),
    Math(String),
    Open(String),
    Anchor(String),
    Theme,
    Frame,
    /// The screen's own scale (pixels per point).
    Dpi(f32),
    Shot(iced::window::Screenshot),
}

#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub cache: &'a Cache,
    pub t: &'static Tokens,
    /// The colour of body text (softer inside a quote).
    pub ink: Color,
}

/// How plain text of a run is set.
#[derive(Clone, Copy)]
struct Look {
    font: Font,
    metrics: Metrics,
    color: Color,
}

impl Ctx<'_> {
    fn body(&self) -> Look {
        Look {
            font: SANS,
            metrics: style::SANS_METRICS,
            color: self.ink,
        }
    }
}

/// Words and formulas of a run of inlines.
fn pieces<'a>(ctx: &Ctx<'a>, inlines: &'a [Inline], look: Look) -> Vec<Piece<'a>> {
    let mut out = Vec::new();
    let mut pending_space = false;
    for inline in inlines {
        match inline {
            Inline::Text { text, style: s } => {
                let (font, metrics, scale) = if s.code {
                    (MONO, style::MONO_METRICS, 0.9)
                } else if s.bold {
                    (
                        Font {
                            weight: SANS_MEDIUM.weight,
                            ..look.font
                        },
                        look.metrics,
                        1.0,
                    )
                } else if s.italic {
                    (
                        Font {
                            style: iced::font::Style::Italic,
                            ..look.font
                        },
                        look.metrics,
                        1.0,
                    )
                } else {
                    (look.font, look.metrics, 1.0)
                };
                let color = match (&s.link, s.missing) {
                    (Some(_), true) => ctx.t.missing,
                    (Some(_), false) => ctx.t.accent,
                    _ if s.bold => ctx.t.strong,
                    _ => look.color,
                };
                if text.starts_with(' ') {
                    pending_space = true;
                }
                for (n, word) in text.split(' ').filter(|w| !w.is_empty()).enumerate() {
                    out.push(Piece::Word {
                        text: word.to_string(),
                        font,
                        metrics,
                        scale,
                        color,
                        link: s.link.clone(),
                        underline: s.link.is_some(),
                        space_before: n > 0 || pending_space,
                    });
                    pending_space = false;
                }
                pending_space = text.ends_with(' ');
            }
            Inline::Math { tex } => {
                match ctx.cache.get(tex, false) {
                    Some(Ok(formula)) => out.push(Piece::Math {
                        formula,
                        tex,
                        space_before: pending_space,
                    }),
                    // Shown as its source, as the website shows a KaTeX error.
                    _ => out.push(Piece::Word {
                        text: tex.clone(),
                        font: MONO,
                        metrics: style::MONO_METRICS,
                        scale: 0.9,
                        color: ctx.t.missing,
                        link: None,
                        underline: false,
                        space_before: pending_space,
                    }),
                }
                pending_space = false;
            }
            Inline::Break => {
                out.push(Piece::Break);
                pending_space = false;
            }
        }
    }
    out
}

fn flow<'a>(
    ctx: &Ctx<'a>,
    inlines: &'a [Inline],
    look: Look,
    size: f32,
    lh: f32,
) -> Flow<'a, Message> {
    Flow::new(pieces(ctx, inlines, look), size, lh)
        .strut(look.metrics)
        .math(MATH_SCALE, look.color)
        .on_link(Message::Link)
        .on_math(Message::Math)
}

/// Quiet scroll bars: a thin thumb in the rule colour, no rail.
pub fn scroll_style(
    t: &'static Tokens,
) -> impl Fn(&iced::Theme, scrollable::Status) -> scrollable::Style {
    move |theme, status| {
        let mut s = scrollable::default(theme, status);
        let rail = scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller {
                background: Background::Color(t.rule),
                border: Border {
                    radius: 3.0.into(),
                    ..Border::default()
                },
            },
        };
        s.vertical_rail = rail;
        s.horizontal_rail = rail;
        s
    }
}

fn label<'a>(s: &str, color: Color) -> Element<'a, Message> {
    text(s.to_uppercase())
        .font(MONO)
        .size(12)
        .color(color)
        .into()
}

/// A display formula, centred; a wide one scrolls sideways, as on the website.
fn display_math<'a>(ctx: &Ctx<'a>, tex: &'a str) -> Element<'a, Message> {
    let Some(Ok(f)) = ctx.cache.get(tex, true) else {
        return text(tex).font(MONO).size(15).color(ctx.t.missing).into();
    };
    let m = BODY * MATH_SCALE;
    let color = ctx.ink;
    let image = svg(f.handle.clone())
        .width(f.width * m)
        .height(f.height * m)
        .style(move |_, _| svg::Style { color: Some(color) });
    let image = mouse_area(image)
        .on_press(Message::Math(tex.to_string()))
        .interaction(iced::mouse::Interaction::Pointer);
    if f.width * m > COLUMN {
        scrollable(container(image).padding(Padding::default().bottom(10)))
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(4).scroller_width(4),
            ))
            .style(scroll_style(ctx.t))
            .width(Length::Fill)
            .into()
    } else {
        container(image).center_x(Length::Fill).into()
    }
}

fn figure<'a>(
    ctx: &Ctx<'a>,
    src: &'a str,
    alt: &'a str,
    caption: &'a [Inline],
) -> Element<'a, Message> {
    let t = ctx.t;
    let picture: Element<'a, Message> = match crate::fixtures::figure(src) {
        Some(bytes) => container(
            svg(svg::Handle::from_memory(bytes))
                .width(Length::Shrink)
                .height(Length::Shrink),
        )
        .padding(14)
        .style(move |_| container::Style {
            background: Some(Background::Color(t.figure_bg)),
            border: Border {
                color: t.border,
                width: 1.0,
                radius: 14.0.into(),
            },
            ..container::Style::default()
        })
        .into(),
        None => container(
            text(format!("Figure not available offline: {alt}"))
                .size(15)
                .color(t.muted),
        )
        .padding(14)
        .into(),
    };
    let look = Look {
        font: SANS,
        metrics: style::SANS_METRICS,
        color: t.muted,
    };
    let mut col = column![container(picture).center_x(Length::Fill)];
    if !caption.is_empty() {
        col = col
            .push(Space::new().height(10))
            .push(flow(ctx, caption, look, 15.0, 15.0 * 1.5).centered());
    }
    col.into()
}

fn table_block<'a>(
    ctx: &Ctx<'a>,
    head: &'a [Vec<Inline>],
    rows: &'a [Vec<Vec<Inline>>],
) -> Element<'a, Message> {
    let t = ctx.t;
    let size = 16.0;
    let lh = size * 1.7;
    let head_look = Look {
        font: SANS_MEDIUM,
        metrics: style::SANS_METRICS,
        color: t.strong,
    };
    let cell_look = ctx.body();
    let ctx = *ctx;
    let columns = (0..head.len()).map(move |c| {
        let header = flow(&ctx, &head[c], head_look, size, lh).no_wrap();
        table::column(header, move |r: usize| -> Element<'a, Message> {
            match rows[r].get(c) {
                Some(cell) => flow(&ctx, cell, cell_look, size, lh).no_wrap().into(),
                None => Space::new().into(),
            }
        })
    });
    let grid = table(columns, 0..rows.len())
        .padding_x(14)
        .padding_y(8)
        // iced 0.14.2's table takes its line colour from the theme only
        // (no style method): rules between rows, none between columns.
        .separator_x(0)
        .separator_y(1);
    scrollable(grid)
        .direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::new().width(4).scroller_width(4),
        ))
        .style(scroll_style(t))
        .width(Length::Fill)
        .into()
}

fn list<'a>(
    ctx: &Ctx<'a>,
    ordered: bool,
    start: u32,
    items: &'a [Vec<Block>],
) -> Element<'a, Message> {
    let mut col = column![].spacing(BODY * 0.25);
    for (n, item) in items.iter().enumerate() {
        // Hanken Grotesk's bullet is square; Newsreader's is round, as the
        // browser's disc.
        let (marker, font, metrics) = if ordered {
            (
                format!("{}.", start as usize + n),
                SANS,
                style::SANS_METRICS,
            )
        } else {
            ("•".to_string(), SERIF, style::SERIF_METRICS)
        };
        let marker = Flow::new(
            vec![Piece::Word {
                text: marker,
                font,
                metrics,
                scale: 1.0,
                color: ctx.ink,
                link: None,
                underline: false,
                space_before: false,
            }],
            BODY,
            BODY_LH,
        )
        .no_wrap();
        col = col.push(row![
            container(marker)
                .width(BODY * 1.4)
                .align_right(BODY * 1.4)
                .padding(Padding::default().right(8)),
            blocks(ctx, item, true),
        ]);
    }
    col.into()
}

fn quote<'a>(ctx: &Ctx<'a>, inner: &'a [Block]) -> Element<'a, Message> {
    let t = ctx.t;
    let soft = Ctx {
        ink: t.soft,
        ..*ctx
    };
    let bar = container(Space::new())
        .width(3)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(t.accent)),
            ..container::Style::default()
        });
    row![
        bar,
        container(blocks(&soft, inner, true)).padding([BODY * 0.2, BODY * 1.2])
    ]
    .height(Length::Shrink)
    .into()
}

fn code_block<'a>(ctx: &Ctx<'a>, code: &'a str) -> Element<'a, Message> {
    let t = ctx.t;
    container(
        scrollable(
            text(code)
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
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(Background::Color(t.code_bg)),
        border: Border {
            radius: 14.0.into(),
            ..Border::default()
        },
        ..container::Style::default()
    })
    .into()
}

/// Blocks with the website's vertical rhythm: `tight` for list items and
/// quotes (no space after the last block).
pub fn blocks<'a>(ctx: &Ctx<'a>, blocks: &'a [Block], tight: bool) -> Element<'a, Message> {
    let mut col = column![];
    let last = blocks.len().saturating_sub(1);
    for (i, b) in blocks.iter().enumerate() {
        let (el, above, below): (Element<'a, Message>, f32, f32) = match b {
            Block::Heading { level, id, inlines } => {
                let size = match level {
                    1 => 36.0,
                    2 => 30.0,
                    3 => 24.0,
                    _ => 20.0,
                };
                let look = Look {
                    font: SERIF,
                    metrics: style::SERIF_METRICS,
                    color: ctx.t.strong,
                };
                let el = container(flow(ctx, inlines, look, size, size * 1.2))
                    .id(anchor_id(id))
                    .into();
                // 1.8 em above, collapsing with the paragraph's 1.1 em.
                (
                    el,
                    if i == 0 {
                        0.0
                    } else {
                        (size * 1.8 - PARA_GAP).max(0.0)
                    },
                    size * 0.6,
                )
            }
            Block::Paragraph(inlines) => (
                flow(ctx, inlines, ctx.body(), BODY, BODY_LH).into(),
                0.0,
                PARA_GAP,
            ),
            Block::DisplayMath(tex) => (display_math(ctx, tex), 4.0, PARA_GAP + 4.0),
            Block::List {
                ordered,
                start,
                items,
            } => (list(ctx, *ordered, *start, items), 0.0, PARA_GAP),
            Block::Quote(inner) => (quote(ctx, inner), BODY * 1.2 - PARA_GAP, BODY * 1.2),
            Block::Figure { src, alt, caption } => (
                figure(ctx, src, alt, caption),
                BODY * 1.6 - PARA_GAP,
                BODY * 1.6,
            ),
            Block::Table { head, rows } => (table_block(ctx, head, rows), 0.0, 16.0 * 1.2),
            Block::Code(code) => (code_block(ctx, code), 0.0, PARA_GAP),
            Block::Rule => {
                let c = ctx.t.rule;
                (
                    rule::horizontal(1)
                        .style(move |_| rule::Style {
                            color: c,
                            radius: 0.0.into(),
                            fill_mode: rule::FillMode::Full,
                            snap: true,
                        })
                        .into(),
                    BODY * 2.0 - PARA_GAP,
                    BODY * 2.0,
                )
            }
            Block::Unknown(tag) => (
                text(format!("This part ({tag}) is only on the website."))
                    .size(15)
                    .color(ctx.t.muted)
                    .into(),
                0.0,
                PARA_GAP,
            ),
        };
        let below = if tight && i == last { 0.0 } else { below };
        let above = if i == 0 { 0.0 } else { above };
        col = col.push(container(el).padding(Padding::default().top(above).bottom(below)));
    }
    col.into()
}

pub fn anchor_id(id: &str) -> iced::widget::Id {
    iced::widget::Id::from(format!("h-{id}"))
}

fn related<'a>(
    t: &'static Tokens,
    name: &str,
    refs: &'a [PageRef],
) -> Option<Element<'a, Message>> {
    if refs.is_empty() {
        return None;
    }
    let mut col = column![label(name, t.muted), Space::new().height(4)].spacing(8);
    for r in refs {
        col = col.push(
            mouse_area(text(&r.title).font(SERIF).size(20).color(t.accent))
                .on_press(Message::Open(r.id.clone()))
                .interaction(iced::mouse::Interaction::Pointer),
        );
    }
    Some(container(col).width(Length::Fill).into())
}

/// The whole page: crumbs, title, summary, status, prose, related pages.
pub fn page<'a>(ctx: &Ctx<'a>, page: &'a Page, body: &'a [Block]) -> Element<'a, Message> {
    let t = ctx.t;
    // The website's crumbs start with the subject.
    let names: Vec<&'a str> = page
        .subject
        .iter()
        .map(|s| s.name.as_str())
        .chain(page.crumbs.iter().map(|c| c.name.as_str()))
        .collect();
    let crumbs = row(names.into_iter().enumerate().flat_map(|(i, name)| {
        let mut v: Vec<Element<'a, Message>> = Vec::new();
        if i > 0 {
            v.push(text("›").font(MONO).size(12).color(t.muted).into());
        }
        v.push(label(name, t.accent));
        v
    }))
    .spacing(10)
    .wrap();
    let title = text(&page.title)
        .font(SERIF)
        .size(56)
        .line_height(1.05)
        .color(t.strong);
    let mut head = column![crumbs, title].spacing(14);
    if let Some(s) = &page.summary {
        head =
            head.push(container(text(s).size(BODY).line_height(1.7).color(t.soft)).max_width(690));
    }
    // The status, worded and placed as on the website: quiet, in the meta line.
    head = head.push(text(page.status_line()).font(MONO).size(12).color(t.muted));

    let mut related_row = row![].spacing(28);
    let mut any = false;
    for (name, refs) in [
        ("Builds on", &page.prerequisites),
        ("Leads to", &page.leads_to),
        ("Cited by", &page.cited_by),
    ] {
        if let Some(el) = related(t, name, refs) {
            related_row = related_row.push(el);
            any = true;
        }
    }

    let mut col = column![head, blocks(ctx, body, false)].spacing(28);
    if any {
        let c = t.rule;
        col = col
            .push(rule::horizontal(1).style(move |_| rule::Style {
                color: c,
                radius: 0.0.into(),
                fill_mode: rule::FillMode::Full,
                snap: true,
            }))
            .push(related_row);
    }
    col = col.push(
        mouse_area(text("Open on naturae.wiki").size(15).color(t.accent))
            .on_press(Message::Link(page.url.clone()))
            .interaction(iced::mouse::Interaction::Pointer),
    );
    container(col).max_width(COLUMN).padding([48, 0]).into()
}

/// The side bar: the fixture pages and this page's contents.
pub fn sidebar<'a>(
    t: &'static Tokens,
    pages: &'a [Page],
    current: usize,
    extra: String,
) -> Element<'a, Message> {
    let mut col = column![label("Pages", t.muted)].spacing(10);
    for (i, p) in pages.iter().enumerate() {
        let color = if i == current { t.accent } else { t.soft };
        col = col.push(
            mouse_area(text(&p.title).font(SERIF).size(18).color(color))
                .on_press(Message::Open(p.id.clone()))
                .interaction(iced::mouse::Interaction::Pointer),
        );
    }
    col = col
        .push(Space::new().height(18))
        .push(label("Contents", t.muted));
    for h in &pages[current].headings {
        col = col.push(
            mouse_area(
                container(text(&h.text).size(15).color(t.soft))
                    .padding(Padding::default().left(if h.level > 2 { 14.0 } else { 0.0 })),
            )
            .on_press(Message::Anchor(h.id.clone()))
            .interaction(iced::mouse::Interaction::Pointer),
        );
    }
    col = col
        .push(Space::new().height(Length::Fill))
        .push(
            mouse_area(text("Night / day").size(14).color(t.accent))
                .on_press(Message::Theme)
                .interaction(iced::mouse::Interaction::Pointer),
        )
        .push(text(extra).font(MONO).size(11).color(t.muted));
    container(
        scrollable(col.height(Length::Shrink))
            .height(Length::Fill)
            .style(scroll_style(t)),
    )
    .width(249)
    .height(Length::Fill)
    .padding([28, 22])
    .style(move |_| container::Style {
        background: Some(Background::Color(t.card)),
        border: Border {
            color: t.border,
            width: 0.0,
            radius: 0.0.into(),
        },
        ..container::Style::default()
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::Style;

    fn run(s: &str) -> Inline {
        Inline::Text {
            text: s.into(),
            style: Style::default(),
        }
    }

    #[test]
    fn spaces_between_runs_and_formulas_are_kept() {
        let mut cache = Cache::default();
        cache.fill(&[("x".into(), false)], crate::math::Face::Stix);
        let ctx = Ctx {
            cache: &cache,
            t: &style::NIGHT,
            ink: style::NIGHT.text,
        };
        let inl = vec![run("a b "), Inline::Math { tex: "x".into() }, run(", c")];
        let p = pieces(&ctx, &inl, ctx.body());
        let spaces: Vec<bool> = p
            .iter()
            .map(|p| match p {
                Piece::Word { space_before, .. } | Piece::Math { space_before, .. } => {
                    *space_before
                }
                Piece::Break => false,
            })
            .collect();
        // a, b, x, ",", c: the comma sticks to the formula.
        assert_eq!(spaces, vec![false, true, true, false, true]);
    }
}
