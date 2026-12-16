//! The wiki in a terminal: `search`, `read`, `subjects` and `popular`.
//!
//! The reading client is the desktop app's (`naturae-wiki`), with its rules:
//! one site, a polite request rate, and a page asked for only when the
//! person opens it. Nothing here is downloaded unless the person asked for
//! it: figures are named with their address, not fetched.
//!
//! A page is drawn as wrapped text. Formulas are shown as their TeX source
//! (`$…$` inline, an indented line for a display formula): a terminal has
//! no way to typeset them, and TeX is what people who read the wiki can
//! read.

use std::io::{IsTerminal, Write};
use std::process::{Command, Stdio};

use anyhow::{Context, bail};
use naturae_wiki::api::{self, Client};
use naturae_wiki::blocks::{self, Block, Inline, Script, Style};
use naturae_wiki::types::{Page, PageRef};
use unicode_width::UnicodeWidthStr;

/// The narrowest and widest text drawn, in columns.
const MIN_WIDTH: usize = 30;
const MAX_WIDTH: usize = 100;

/// How the output looks.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    /// Columns of text, prefixes included.
    pub width: usize,
    /// ANSI bold, italic, underline and colour.
    pub color: bool,
}

impl Look {
    /// For standard output: the terminal's width (at most [`MAX_WIDTH`]) and
    /// colour when it is a terminal, `NO_COLOR` is unset and `plain` is not
    /// asked for. A pipe gets 80 columns and no colour.
    pub fn for_stdout(width: Option<usize>, plain: bool) -> Self {
        let tty = std::io::stdout().is_terminal();
        let width = width
            .or_else(|| {
                tty.then(|| terminal_size::terminal_size().map(|(w, _)| w.0 as usize))
                    .flatten()
            })
            .unwrap_or(80)
            .clamp(MIN_WIDTH, MAX_WIDTH.max(width.unwrap_or(0)));
        let color = tty && !plain && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty());
        Self { width, color }
    }
}

fn client() -> anyhow::Result<Client> {
    Ok(Client::new(api::SITE)?.named(api::CLI_USER_AGENT))
}

/// A page id from what the person typed: the id itself
/// (`physics/mechanics/keplers-laws`) or the page's address on the site,
/// with or without `https://`, a trailing `/` or a `#section`.
pub fn page_id(input: &str) -> anyhow::Result<String> {
    let site = api::SITE.trim_end_matches('/');
    let bare = site.trim_start_matches("https://");
    let mut id = input.trim();
    for prefix in [site, bare, "http://naturae.wiki", "www.naturae.wiki"] {
        if let Some(rest) = id.strip_prefix(prefix) {
            id = rest;
            break;
        }
    }
    let id = id.split(['#', '?']).next().unwrap_or("");
    let id = id.trim_matches('/');
    if !api::valid_id(id) {
        bail!(
            "`{input}` is not a page of the wiki: give its id (as `naturae search` prints it) \
             or its address on {site}"
        );
    }
    Ok(id.to_string())
}

// ---------------------------------------------------------------- commands

/// `naturae search`.
pub fn search(query: &str, limit: u32, look: Look) -> anyhow::Result<()> {
    let found = client()?.search(query, limit)?;
    let mut out = String::new();
    if found.results.is_empty() {
        out.push_str(&format!(
            "No page of the wiki matches “{}”.\n",
            query.trim()
        ));
    }
    for hit in &found.results {
        let status = hit.status.and_then(|s| s.words(hit.reviewed_by.as_deref()));
        entry(
            &mut out,
            look,
            &hit.title,
            &hit.slug,
            hit.summary.as_deref(),
            status.as_deref(),
        );
    }
    if !found.results.is_empty() {
        out.push_str(&format!(
            "{}\n",
            dim(look, "Read one with: naturae read <id>")
        ));
    }
    print!("{out}");
    Ok(())
}

/// `naturae read`.
pub fn read(input: &str, look: Look, links: bool, pager: bool) -> anyhow::Result<()> {
    let id = page_id(input)?;
    let client = client()?;
    let Some(fetched) = client.page(&id)? else {
        bail!("The wiki has no page `{id}`. Find one with `naturae search <words>`.");
    };
    let text = render_page(&fetched.page, &fetched.id, look, links);
    show(&text, pager && look.color)
}

/// `naturae subjects`: every subject, or the outline of one.
pub fn subjects(slug: Option<&str>, look: Look) -> anyhow::Result<()> {
    let client = client()?;
    let mut out = String::new();
    match slug {
        None => {
            for s in client.subjects()?.subjects {
                out.push_str(&format!(
                    "{}  {}\n",
                    bold(look, &s.name),
                    dim(look, &format!("{} · {} pages", s.slug, s.page_count))
                ));
                if let Some(d) = s.description.as_deref().filter(|d| !d.trim().is_empty()) {
                    out.push_str(&wrap_plain(d, look.width, "    "));
                }
            }
            out.push_str(&format!(
                "{}\n",
                dim(look, "See a subject's pages with: naturae subjects <slug>")
            ));
        }
        Some(slug) => {
            let Some(outline) = client.subject(slug)? else {
                bail!("The wiki has no subject `{slug}`. See them all with `naturae subjects`.");
            };
            out.push_str(&format!("{}\n", heading(look, &outline.name)));
            if let Some(d) = outline
                .description
                .as_deref()
                .filter(|d| !d.trim().is_empty())
            {
                out.push_str(&wrap_plain(d, look.width, ""));
            }
            for area in &outline.areas {
                out.push_str(&format!("\n{}\n", bold(look, &area.name)));
                page_refs(&mut out, look, &area.pages, "  ");
                for group in &area.groups {
                    out.push_str(&format!("  {}\n", italic(look, &group.name)));
                    page_refs(&mut out, look, &group.pages, "    ");
                }
            }
        }
    }
    show(&out, look.color)
}

/// `naturae popular`: the most read pages of the last 30 days.
pub fn popular(subject: Option<&str>, look: Look) -> anyhow::Result<()> {
    let Some(list) = client()?.popular(subject)? else {
        bail!(
            "The wiki has no subject `{}`. See them all with `naturae subjects`.",
            subject.unwrap_or_default()
        );
    };
    let mut out = String::new();
    if list.is_empty() {
        out.push_str("No page has been read in the last 30 days.\n");
    }
    for p in &list {
        let status = p.status.and_then(|s| s.words(p.reviewed_by.as_deref()));
        let reads = format!("{} reads in 30 days", p.total);
        let status = match status {
            Some(s) => format!("{reads} · {s}"),
            None => reads,
        };
        entry(
            &mut out,
            look,
            &p.title,
            &p.id,
            p.summary.as_deref(),
            Some(&status),
        );
    }
    print!("{out}");
    Ok(())
}

/// Through a pager when asked and standard output is a terminal:
/// `NATURAE_PAGER`, else `PAGER`, else `less -FRX` (which quits at once
/// when the text fits the screen). Without a pager, printed.
fn show(text: &str, pager: bool) -> anyhow::Result<()> {
    if pager && std::io::stdout().is_terminal() {
        let command = std::env::var("NATURAE_PAGER")
            .or_else(|_| std::env::var("PAGER"))
            .unwrap_or_else(|_| "less -FRX".into());
        let mut words = command.split_whitespace();
        if let Some(program) = words.next() {
            let spawned = Command::new(program)
                .args(words)
                .env(
                    "LESS",
                    std::env::var("LESS").unwrap_or_else(|_| "FRX".into()),
                )
                .stdin(Stdio::piped())
                .spawn();
            if let Ok(mut child) = spawned {
                if let Some(mut stdin) = child.stdin.take() {
                    // A pager quit early closes the pipe: not an error.
                    let _ = stdin.write_all(text.as_bytes());
                }
                child.wait().context("waiting for the pager")?;
                return Ok(());
            }
        }
    }
    let mut stdout = std::io::stdout().lock();
    match stdout.write_all(text.as_bytes()) {
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        other => other.context("writing the page"),
    }
}

// ---------------------------------------------------------------- drawing

/// One found page: title, id, status, and the summary wrapped under it.
fn entry(
    out: &mut String,
    look: Look,
    title: &str,
    id: &str,
    summary: Option<&str>,
    status: Option<&str>,
) {
    out.push_str(&format!("{}\n", bold(look, title)));
    let mut line = id.to_string();
    if let Some(s) = status {
        line.push_str(" · ");
        line.push_str(s);
    }
    out.push_str(&dim_block(look, &line, "  "));
    if let Some(s) = summary.filter(|s| !s.trim().is_empty()) {
        out.push_str(&wrap_plain(s, look.width, "  "));
    }
    out.push('\n');
}

fn page_refs(out: &mut String, look: Look, pages: &[PageRef], indent: &str) {
    for p in pages {
        out.push_str(&format!(
            "{indent}{}\n{indent}  {}\n",
            p.title,
            dim(look, &p.id)
        ));
    }
}

/// The whole page as text: a header (title, where it sits, status, address),
/// the body, then the pages before and after it, and the links when asked.
pub fn render_page(page: &Page, id: &str, look: Look, links: bool) -> String {
    let mut out = String::new();
    out.push_str(&format!("{}\n", heading(look, &page.title)));
    let mut place: Vec<&str> = Vec::new();
    if let Some(s) = &page.subject {
        place.push(&s.name);
    }
    for c in &page.crumbs {
        if place.last() != Some(&c.name.as_str()) {
            place.push(&c.name);
        }
    }
    let mut facts = Vec::new();
    if !place.is_empty() {
        facts.push(place.join(" › "));
    }
    if let Some(s) = page.status_words() {
        facts.push(s);
    }
    if let Some(m) = page.reading_minutes {
        facts.push(format!("{m} min"));
    }
    if !facts.is_empty() {
        out.push_str(&dim_block(look, &facts.join(" · "), ""));
    }
    if let Some(url) = api::page_url(api::SITE, id) {
        out.push_str(&format!("{}\n", dim(look, &url)));
    }
    if let Some(s) = page.summary.as_deref().filter(|s| !s.trim().is_empty()) {
        out.push('\n');
        out.push_str(&italic_block(look, s));
    }

    let mut drawer = Drawer {
        look,
        links: links.then(Vec::new),
        out: String::new(),
    };
    match blocks::parse(&page.html) {
        Ok(body) => drawer.blocks(&body, "", ""),
        Err(why) => drawer
            .out
            .push_str(&format!("\n({why}: open it on the website.)\n")),
    }
    out.push_str(&drawer.out);

    for (title, refs) in [
        ("Read first", &page.prerequisites),
        ("Leads to", &page.leads_to),
    ] {
        if !refs.is_empty() {
            out.push_str(&format!("\n{}\n", bold(look, title)));
            page_refs(&mut out, look, refs, "  ");
        }
    }
    if let Some(list) = drawer.links.filter(|l| !l.is_empty()) {
        out.push_str(&format!("\n{}\n", bold(look, "Links")));
        for (n, target) in list.iter().enumerate() {
            out.push_str(&format!("  [{}] {}\n", n + 1, absolute(target)));
        }
    }
    out
}

/// A link as the site wrote it, made absolute for the terminal.
fn absolute(target: &str) -> String {
    if let Some(path) = target.strip_prefix('/') {
        format!("{}{path}", api::SITE)
    } else {
        target.to_string()
    }
}

/// A run of text with one look, before wrapping.
struct Piece {
    text: String,
    /// The ANSI codes that start it (empty for none).
    sgr: String,
    /// Glued to the piece before it (no break allowed between them).
    glued: bool,
    /// Never broken across lines (a formula).
    whole: bool,
}

struct Drawer {
    look: Look,
    /// The links met so far, numbered from 1 (only with `--links`).
    links: Option<Vec<String>>,
    out: String,
}

impl Drawer {
    /// Blocks, the first line of the first block after `first`, every other
    /// line after `rest`.
    fn blocks(&mut self, blocks: &[Block], first: &str, rest: &str) {
        for (i, block) in blocks.iter().enumerate() {
            let lead = if i == 0 { first } else { rest };
            self.block(block, lead, rest, i == 0 && !first.trim().is_empty());
        }
    }

    fn block(&mut self, block: &Block, first: &str, rest: &str, tight: bool) {
        let look = self.look;
        if !tight && !matches!(block, Block::Note { .. }) {
            self.out.push('\n');
        }
        match block {
            Block::Heading { level, inlines, .. } => {
                let marks = "#".repeat((*level).clamp(2, 6) as usize);
                let text = self.plain(inlines);
                let line = format!("{marks} {text}");
                self.out.push_str(first);
                self.out.push_str(&if *level <= 2 {
                    heading(look, &line)
                } else {
                    bold(look, &line)
                });
                self.out.push('\n');
            }
            Block::Paragraph(inlines) => {
                let pieces = self.pieces(inlines, &Style::default());
                self.out.push_str(&wrap(&pieces, look, first, rest));
            }
            Block::DisplayMath(tex) => {
                for (i, line) in tex.trim().lines().enumerate() {
                    let lead = if i == 0 { first } else { rest };
                    self.out
                        .push_str(&format!("{lead}    {}\n", math(look, line.trim_end())));
                }
            }
            Block::List {
                ordered,
                start,
                items,
            } => {
                for (n, item) in items.iter().enumerate() {
                    let mark = if *ordered {
                        format!("{}. ", *start as usize + n)
                    } else {
                        "• ".to_string()
                    };
                    let lead = if n == 0 { first } else { rest };
                    let item_first = format!("{lead}{mark}");
                    let item_rest = format!("{rest}{}", " ".repeat(mark.width()));
                    // Items follow each other without a blank line.
                    self.blocks_tight(item, &item_first, &item_rest);
                }
            }
            Block::Quote(inner) => {
                let bar = format!("{rest}{} ", dim(look, "│"));
                let lead = format!("{first}{} ", dim(look, "│"));
                self.blocks_tight(inner, &lead, &bar);
            }
            Block::Figure { src, alt, caption } => {
                let what = if alt.trim().is_empty() {
                    "Figure"
                } else {
                    alt.trim()
                };
                self.out.push_str(&format!(
                    "{first}{} {}\n",
                    bold(look, &format!("[{what}]")),
                    dim(look, &absolute(src))
                ));
                if !caption.is_empty() {
                    let italic_style = Style {
                        italic: true,
                        ..Style::default()
                    };
                    let pieces = self.pieces(caption, &italic_style);
                    self.out.push_str(&wrap(&pieces, look, rest, rest));
                }
            }
            Block::Table { head, rows } => self.table(head, rows, first, rest),
            Block::Code { text, .. } => {
                for (i, line) in text.trim_end_matches('\n').lines().enumerate() {
                    let lead = if i == 0 { first } else { rest };
                    self.out
                        .push_str(&format!("{lead}    {}\n", code(look, line)));
                }
            }
            Block::Rule => {
                let n = look.width.saturating_sub(rest.width()).min(40);
                self.out
                    .push_str(&format!("{first}{}\n", dim(look, &"─".repeat(n))));
            }
            Block::Note { label, blocks, .. } => {
                let mark = format!("[{label}] ");
                let inner_rest = format!("{rest}{}", " ".repeat(mark.width()));
                self.out.push('\n');
                self.blocks_tight(blocks, &format!("{first}{mark}"), &inner_rest);
            }
            Block::Unknown(_) => {
                self.out.push_str(&format!(
                    "{first}{}\n",
                    dim(look, "[This part is only on the website.]")
                ));
            }
        }
    }

    /// Blocks inside a list item or quote: the first starts on the mark's line.
    fn blocks_tight(&mut self, blocks: &[Block], first: &str, rest: &str) {
        for (i, block) in blocks.iter().enumerate() {
            let lead = if i == 0 { first } else { rest };
            self.block(block, lead, rest, i == 0);
        }
    }

    fn table(&mut self, head: &[Vec<Inline>], rows: &[Vec<Vec<Inline>>], first: &str, rest: &str) {
        let look = self.look;
        let head: Vec<String> = head.iter().map(|c| self.plain(c)).collect();
        let rows: Vec<Vec<String>> = rows
            .iter()
            .map(|r| r.iter().map(|c| self.plain(c)).collect())
            .collect();
        let columns = rows
            .iter()
            .map(Vec::len)
            .chain(std::iter::once(head.len()))
            .max()
            .unwrap_or(0);
        let mut widths = vec![0usize; columns];
        for row in rows.iter().chain(std::iter::once(&head)) {
            for (i, cell) in row.iter().enumerate() {
                widths[i] = widths[i].max(cell.width());
            }
        }
        let total = widths.iter().sum::<usize>() + 3 * columns.saturating_sub(1) + rest.width();
        let line = |row: &[String]| -> String {
            (0..columns)
                .map(|i| {
                    let cell = row.get(i).map(String::as_str).unwrap_or("");
                    let pad = widths[i].saturating_sub(cell.width());
                    format!("{cell}{}", " ".repeat(pad))
                })
                .collect::<Vec<_>>()
                .join(" │ ")
                .trim_end()
                .to_string()
        };
        if total <= look.width {
            if !head.is_empty() {
                self.out
                    .push_str(&format!("{first}{}\n", bold(look, &line(&head))));
                let rule: Vec<String> = widths.iter().map(|w| "─".repeat(*w)).collect();
                self.out
                    .push_str(&format!("{rest}{}\n", dim(look, &rule.join("─┼─"))));
            }
            for (i, row) in rows.iter().enumerate() {
                let lead = if i == 0 && head.is_empty() {
                    first
                } else {
                    rest
                };
                self.out.push_str(&format!("{lead}{}\n", line(row)));
            }
        } else {
            // Too wide: each row as "column: value" lines.
            for (i, row) in rows.iter().enumerate() {
                let lead = if i == 0 { first } else { rest };
                if i > 0 {
                    self.out.push('\n');
                }
                for (j, cell) in row.iter().enumerate() {
                    let name = head.get(j).map(String::as_str).unwrap_or("");
                    let text = if name.is_empty() {
                        cell.clone()
                    } else {
                        format!("{}: {cell}", bold(look, name))
                    };
                    let l = if j == 0 { lead } else { rest };
                    self.out.push_str(&format!("{l}{text}\n"));
                }
            }
        }
    }

    /// Inlines as one line of plain text (headings and table cells), with
    /// formulas as `$TeX$`.
    fn plain(&mut self, inlines: &[Inline]) -> String {
        let mut s = String::new();
        for inline in inlines {
            match inline {
                Inline::Text { text, style } => {
                    s.push_str(&script_text(text, style.script));
                    self.note_link(style);
                }
                Inline::Math { tex } => s.push_str(&format!("${}$", tex.trim())),
                Inline::Image { alt, .. } => s.push_str(&format!("[{alt}]")),
                Inline::NoteRef { label, .. } => s.push_str(&format!("[{label}]")),
                Inline::Break => s.push(' '),
                Inline::Unknown(_) => s.push('…'),
            }
        }
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// Numbers a link the first time it is met, with `--links`; `None` without.
    fn note_link(&mut self, style: &Style) -> Option<usize> {
        let target = style.link.as_ref()?;
        // A page not written yet has no address worth listing.
        if target.starts_with('#') || style.missing {
            return None;
        }
        let links = self.links.as_mut()?;
        Some(match links.iter().position(|l| l == target) {
            Some(i) => i + 1,
            None => {
                links.push(target.clone());
                links.len()
            }
        })
    }

    fn pieces(&mut self, inlines: &[Inline], base: &Style) -> Vec<Piece> {
        let look = self.look;
        let mut out: Vec<Piece> = Vec::new();
        for inline in inlines {
            match inline {
                Inline::Text { text, style } => {
                    let style = Style {
                        bold: style.bold || base.bold,
                        italic: style.italic || base.italic,
                        ..style.clone()
                    };
                    let shown = script_text(text, style.script);
                    out.push(Piece {
                        text: shown,
                        sgr: sgr(look, &style),
                        glued: false,
                        whole: false,
                    });
                    if let Some(n) = self.note_link(&style) {
                        out.push(Piece {
                            text: format!("[{n}]"),
                            sgr: if look.color {
                                "\x1b[2m".into()
                            } else {
                                String::new()
                            },
                            glued: true,
                            whole: false,
                        });
                    }
                }
                Inline::Math { tex } => out.push(Piece {
                    text: format!("${}$", tex.split_whitespace().collect::<Vec<_>>().join(" ")),
                    sgr: if look.color {
                        "\x1b[36m".into()
                    } else {
                        String::new()
                    },
                    glued: false,
                    whole: true,
                }),
                Inline::Image { alt, .. } => out.push(Piece {
                    text: format!("[{}]", if alt.is_empty() { "image" } else { alt }),
                    sgr: String::new(),
                    glued: false,
                    whole: false,
                }),
                Inline::NoteRef { label, .. } => out.push(Piece {
                    text: format!("[{label}]"),
                    sgr: if look.color {
                        "\x1b[2m".into()
                    } else {
                        String::new()
                    },
                    glued: true,
                    whole: false,
                }),
                Inline::Break => out.push(Piece {
                    text: "\n".into(),
                    sgr: String::new(),
                    glued: false,
                    whole: false,
                }),
                Inline::Unknown(_) => out.push(Piece {
                    text: "…".into(),
                    sgr: String::new(),
                    glued: false,
                    whole: false,
                }),
            }
        }
        out
    }
}

/// Raised and lowered text, as `^x` and `_x`.
fn script_text(text: &str, script: Script) -> String {
    match script {
        Script::None => text.to_string(),
        Script::Sup => format!("^{text}"),
        Script::Sub => format!("_{text}"),
    }
}

fn sgr(look: Look, style: &Style) -> String {
    if !look.color {
        return String::new();
    }
    let mut codes = Vec::new();
    if style.bold {
        codes.push("1");
    }
    if style.italic {
        codes.push("3");
    }
    if style.code {
        codes.push("33");
    }
    if style.struck {
        codes.push("9");
    }
    if style.link.is_some() {
        codes.push("4");
    }
    if codes.is_empty() {
        String::new()
    } else {
        format!("\x1b[{}m", codes.join(";"))
    }
}

/// A word with its look, for wrapping.
struct Word {
    text: String,
    sgr: String,
    /// A space comes before it (else it is glued to the word before).
    space_before: bool,
}

/// Pieces wrapped to the look's width: the first line after `first`, the
/// others after `rest`. A word longer than a line gets a line of its own.
fn wrap(pieces: &[Piece], look: Look, first: &str, rest: &str) -> String {
    // Split into words, remembering where spaces were.
    let mut lines_of_words: Vec<Vec<Word>> = vec![Vec::new()];
    let mut pending_space = false;
    for piece in pieces {
        if piece.text == "\n" {
            lines_of_words.push(Vec::new());
            pending_space = false;
            continue;
        }
        if piece.whole {
            let words = lines_of_words.last_mut().expect("a line");
            words.push(Word {
                text: piece.text.clone(),
                sgr: piece.sgr.clone(),
                space_before: pending_space && !piece.glued,
            });
            pending_space = false;
            continue;
        }
        let mut chars = piece.text.as_str();
        let mut first_word = true;
        loop {
            let trimmed = chars.trim_start();
            if trimmed.len() != chars.len() {
                pending_space = true;
            }
            chars = trimmed;
            if chars.is_empty() {
                break;
            }
            let end = chars.find(char::is_whitespace).unwrap_or(chars.len());
            let words = lines_of_words.last_mut().expect("a line");
            let glued = first_word && piece.glued;
            words.push(Word {
                text: chars[..end].to_string(),
                sgr: piece.sgr.clone(),
                space_before: pending_space && !glued,
            });
            chars = &chars[end..];
            pending_space = false;
            first_word = false;
        }
    }

    let mut out = String::new();
    let mut lead = first;
    for words in lines_of_words {
        let mut line = String::from(lead);
        let mut used = lead.width();
        let mut empty = true;
        for word in &words {
            let w = word.text.width();
            let gap = usize::from(word.space_before && !empty);
            if !empty && word.space_before && used + gap + w > look.width {
                out.push_str(line.trim_end());
                out.push('\n');
                lead = rest;
                line = String::from(lead);
                used = lead.width();
                empty = true;
            }
            if word.space_before && !empty {
                line.push(' ');
                used += 1;
            }
            if word.sgr.is_empty() {
                line.push_str(&word.text);
            } else {
                line.push_str(&format!("{}{}\x1b[0m", word.sgr, word.text));
            }
            used += w;
            empty = false;
        }
        if !empty {
            out.push_str(line.trim_end());
            out.push('\n');
            lead = rest;
        }
    }
    out
}

/// Plain text wrapped after `indent`.
fn wrap_plain(text: &str, width: usize, indent: &str) -> String {
    let pieces = [Piece {
        text: text.to_string(),
        sgr: String::new(),
        glued: false,
        whole: false,
    }];
    wrap(
        &pieces,
        Look {
            width,
            color: false,
        },
        indent,
        indent,
    )
}

fn dim_block(look: Look, text: &str, indent: &str) -> String {
    let pieces = [Piece {
        text: text.to_string(),
        sgr: if look.color {
            "\x1b[2m".into()
        } else {
            String::new()
        },
        glued: false,
        whole: false,
    }];
    wrap(&pieces, look, indent, indent)
}

fn italic_block(look: Look, text: &str) -> String {
    let pieces = [Piece {
        text: text.to_string(),
        sgr: if look.color {
            "\x1b[3m".into()
        } else {
            String::new()
        },
        glued: false,
        whole: false,
    }];
    wrap(&pieces, look, "", "")
}

fn styled(look: Look, codes: &str, text: &str) -> String {
    if look.color {
        format!("\x1b[{codes}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

fn heading(look: Look, text: &str) -> String {
    styled(look, "1;4", text)
}
fn bold(look: Look, text: &str) -> String {
    styled(look, "1", text)
}
fn italic(look: Look, text: &str) -> String {
    styled(look, "3", text)
}
fn dim(look: Look, text: &str) -> String {
    styled(look, "2", text)
}
fn math(look: Look, text: &str) -> String {
    styled(look, "36", text)
}
fn code(look: Look, text: &str) -> String {
    styled(look, "33", text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Look = Look {
        width: 72,
        color: false,
    };

    fn fixture(name: &str) -> Page {
        let path = format!(
            "{}/../naturae-wiki/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    #[test]
    fn page_ids_come_from_ids_and_addresses() {
        for input in [
            "physics/mechanics/keplers-laws",
            "https://naturae.wiki/physics/mechanics/keplers-laws",
            "naturae.wiki/physics/mechanics/keplers-laws/",
            "https://naturae.wiki/physics/mechanics/keplers-laws#first-law",
            "  /physics/mechanics/keplers-laws  ",
        ] {
            assert_eq!(
                page_id(input).unwrap(),
                "physics/mechanics/keplers-laws",
                "{input}"
            );
        }
        for bad in [
            "",
            "Physics/Mechanics",
            "https://example.com/x/../y",
            "a//b",
        ] {
            assert!(page_id(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_page_is_drawn_within_the_width_with_its_formulas_as_tex() {
        for name in [
            "page-keplers-laws.json",
            "page-clausius-statement.json",
            "page-ideal-gas-processes.json",
            "pages/noethers-theorem-for-fields.json",
        ] {
            let page = fixture(name);
            let text = render_page(&page, &page.id, PLAIN, true);
            assert!(text.starts_with(&page.title), "{name}");
            if std::env::var_os("NATURAE_SHOW_PAGES").is_some() {
                println!("{text}");
            }
            assert!(!text.contains('\x1b'), "{name}: colour in plain output");
            assert!(!text.contains('<'), "{name}: HTML left in the text");
            for line in text.lines() {
                // A line may pass the width only with one long word (an address,
                // a formula without spaces).
                if line.width() > PLAIN.width {
                    assert!(
                        !line.trim().contains(' ')
                            || line.contains("https://")
                            || line.contains('$')
                            || line.contains('\\')
                            || line.contains('│'),
                        "{name}: line too wide: {line:?}"
                    );
                }
            }
            if page.html.contains("application/x-tex") {
                assert!(text.contains('$'), "{name}: no formula drawn");
            }
        }
    }

    #[test]
    fn colour_is_only_added_when_asked() {
        let page = fixture("page-keplers-laws.json");
        let look = Look {
            width: 72,
            color: true,
        };
        let text = render_page(&page, &page.id, look, false);
        assert!(text.contains("\x1b[1;4m"));
    }

    #[test]
    fn wrapping_keeps_glued_marks_and_breaks_lines() {
        let pieces = vec![
            Piece {
                text: "The quick brown fox jumps over the lazy dog".into(),
                sgr: String::new(),
                glued: false,
                whole: false,
            },
            Piece {
                text: "[1]".into(),
                sgr: String::new(),
                glued: true,
                whole: false,
            },
            Piece {
                text: " and runs.".into(),
                sgr: String::new(),
                glued: false,
                whole: false,
            },
        ];
        let look = Look {
            width: 20,
            color: false,
        };
        let text = wrap(&pieces, look, "", "  ");
        assert!(text.contains("dog[1]"), "{text}");
        for line in text.lines() {
            assert!(line.width() <= 20, "{line:?}");
        }
        assert!(text.lines().skip(1).all(|l| l.starts_with("  ")), "{text}");
    }

    #[test]
    fn text_split_inside_a_word_is_joined_again() {
        // "Kepler" in bold, then "'s" plain: one word.
        let pieces = vec![
            Piece {
                text: "Kepler".into(),
                sgr: String::new(),
                glued: false,
                whole: false,
            },
            Piece {
                text: "'s laws".into(),
                sgr: String::new(),
                glued: false,
                whole: false,
            },
        ];
        let text = wrap(&pieces, PLAIN, "", "");
        assert_eq!(text, "Kepler's laws\n");
    }
}
