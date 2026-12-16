//! Pictures of the paragraph widget (`naturae_app::wiki::flow`), drawn
//! without a window by the renderer the app uses:
//!
//! ```text
//! cargo run -p naturae-app --example paragraphs -- --out OUT.png
//!     [--sheet pages|edges] [--theme night|day] [--scale 1|2]
//!     [--width PX] [--zoom 1.0] [--scrolled]
//! ```
//!
//! `pages` draws paragraphs of the four fixture pages of the wiki (their
//! credits are beside them, in `crates/naturae-wiki/tests/fixtures`);
//! `edges` draws made-up paragraphs, one for each thing that is easy to get
//! wrong. `--width` is the column's width and `--zoom` the text size
//! setting. `--scrolled` moves every line that scrolls to its end first.
//! The hairlines left and right of a column are its edges: nothing may
//! cross them.
//!
//! The pictures in `docs/design/wiki-reader/` were made with it
//! (`PARAGRAPHS.txt` there says how). It can go when the reader screen has
//! pictures of its own.

use std::path::PathBuf;
use std::sync::Arc;
use std::task::{Context, Poll, Wake};

use iced::advanced::graphics::text as gtext;
use iced::advanced::renderer::{self, Headless};
use iced::advanced::{clipboard, mouse};
use iced::widget::{column, container, row, scrollable, text};
use iced::{Background, Element, Event, Length, Pixels, Point, Size, Theme};
use iced_runtime::user_interface::{Cache, UserInterface};
use naturae_app::style::{self, DAY, NIGHT, Tokens};
use naturae_app::wiki::flow::content::{Role, Run, runs};
use naturae_app::wiki::flow::{BODY, BODY_LINE, Content, Flow, Ink, Pictures};
use naturae_wiki::blocks::{self, Block, Inline, Script, Style};
use naturae_wiki::math::Macros;

const PAGES: [&str; 4] = [
    include_str!("../../naturae-wiki/tests/fixtures/page-clausius-statement.json"),
    include_str!("../../naturae-wiki/tests/fixtures/page-ideal-gas-processes.json"),
    include_str!("../../naturae-wiki/tests/fixtures/page-keplers-laws.json"),
    include_str!("../../naturae-wiki/tests/fixtures/pages/noethers-theorem-for-fields.json"),
];

/// Room around the sheet and between its columns.
const MARGIN: f32 = 32.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Sheet {
    Pages,
    Edges,
}

struct Args {
    sheet: Sheet,
    night: bool,
    scale: f32,
    width: f32,
    zoom: f32,
    scrolled: bool,
    out: PathBuf,
}

fn args() -> Result<Args, String> {
    let mut args = Args {
        sheet: Sheet::Pages,
        night: true,
        scale: 1.0,
        width: 756.0,
        zoom: 1.0,
        scrolled: false,
        out: PathBuf::new(),
    };
    let mut given = std::env::args().skip(1);
    while let Some(name) = given.next() {
        let mut value = || given.next().ok_or(format!("{name} needs a value"));
        match name.as_str() {
            "--sheet" => {
                args.sheet = match value()?.as_str() {
                    "pages" => Sheet::Pages,
                    "edges" => Sheet::Edges,
                    other => return Err(format!("no sheet {other}")),
                }
            }
            "--theme" => {
                args.night = match value()?.as_str() {
                    "night" => true,
                    "day" => false,
                    other => return Err(format!("no theme {other}")),
                }
            }
            "--scale" => args.scale = value()?.parse().map_err(|_| "bad --scale")?,
            "--width" => args.width = value()?.parse().map_err(|_| "bad --width")?,
            "--zoom" => args.zoom = value()?.parse().map_err(|_| "bad --zoom")?,
            "--scrolled" => args.scrolled = true,
            "--out" => args.out = value()?.into(),
            other => return Err(format!("unknown option {other}")),
        }
    }
    if args.out.as_os_str().is_empty() {
        return Err("--out FILE.png is needed".into());
    }
    Ok(args)
}

/// One thing of a sheet.
struct Entry {
    /// What to look at, in small letters above it.
    note: Option<String>,
    /// The paragraphs, side by side when more than one (a table's row).
    flows: Vec<Set>,
}

/// A content and how it is set.
struct Set {
    content: Content,
    role: Role,
    /// A display formula, or a caption: centred.
    centered: bool,
    no_wrap: bool,
}

impl Set {
    fn text(role: Role, inlines: &[Inline], pictures: &Pictures) -> Self {
        Set {
            content: Content::new(inlines, role.face(), pictures),
            role,
            centered: role == Role::Caption,
            no_wrap: matches!(role, Role::Cell | Role::HeadCell),
        }
    }

    fn display(tex: &str, pictures: &Pictures) -> Self {
        Set {
            content: Content::display(tex, pictures),
            role: Role::Text,
            centered: true,
            no_wrap: false,
        }
    }
}

/// The size and line height of a role, as the website's page styles.
fn set_in(role: Role) -> (f32, f32) {
    match role {
        Role::Heading(1) => (36.0, 36.0 * 1.2),
        Role::Heading(2) => (30.0, 30.0 * 1.2),
        Role::Heading(3) => (24.0, 24.0 * 1.2),
        Role::Heading(_) => (20.0, 20.0 * 1.2),
        Role::Text | Role::Quoted => (BODY, BODY * BODY_LINE),
        Role::Cell | Role::HeadCell => (16.0, 16.0 * BODY_LINE),
        Role::Caption => (15.0, 15.0 * 1.5),
    }
}

fn math_count(inlines: &[Inline]) -> usize {
    inlines
        .iter()
        .filter(|i| matches!(i, Inline::Math { .. }))
        .count()
}

fn has_link(inlines: &[Inline]) -> bool {
    inlines
        .iter()
        .any(|i| matches!(i, Inline::Text { style, .. } if style.link.is_some()))
}

/// A few runs of a page, in its order: its first heading, the first
/// paragraph with a link, the paragraph with the most formulas, and the
/// first of each other kind (a quote, a display formula, a caption, a row
/// of a table).
fn chosen(title: &str, blocks: &[Block], pictures: &mut Pictures) -> Vec<Entry> {
    pictures.typeset(&blocks::formulas(blocks), &Macros::built_in());
    let runs = runs(blocks);
    let mut take = vec![false; runs.len()];
    let first = |want: &dyn Fn(&Run<'_>) -> bool| runs.iter().position(want);
    let firsts: [&dyn Fn(&Run<'_>) -> bool; 6] = [
        &|r| matches!(r, Run::Text(Role::Heading(_), _)),
        &|r| matches!(r, Run::Text(Role::Text, i) if has_link(i) && math_count(i) > 0),
        &|r| matches!(r, Run::Text(Role::Text, i) if has_link(i)),
        &|r| matches!(r, Run::Text(Role::Quoted, _)),
        &|r| matches!(r, Run::Display(_)),
        &|r| matches!(r, Run::Text(Role::Caption, _)),
    ];
    for want in firsts {
        if let Some(n) = first(want) {
            take[n] = true;
        }
    }
    let mut by_formulas: Vec<(usize, usize)> = runs
        .iter()
        .enumerate()
        .filter_map(|(n, r)| match r {
            Run::Text(Role::Text, i) => Some((math_count(i), n)),
            _ => None,
        })
        .collect();
    by_formulas.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    if let Some((_, n)) = by_formulas.first() {
        take[*n] = true;
    }

    let title = [Inline::Text {
        text: title.to_string(),
        style: Style::default(),
    }];
    let mut entries = vec![Entry {
        note: None,
        flows: vec![Set::text(Role::Heading(1), &title, pictures)],
    }];
    for (n, run) in runs.iter().enumerate() {
        if !take[n] {
            continue;
        }
        let set = match run {
            Run::Text(role, inlines) => Set::text(*role, inlines, pictures),
            Run::Display(tex) => Set::display(tex, pictures),
        };
        entries.push(Entry {
            note: None,
            flows: vec![set],
        });
    }
    // The first four cells of the table's head and of its first row.
    for role in [Role::HeadCell, Role::Cell] {
        let cells: Vec<Set> = runs
            .iter()
            .filter_map(|r| match r {
                Run::Text(r, inlines) if *r == role => Some(Set::text(role, inlines, pictures)),
                _ => None,
            })
            .take(4)
            .collect();
        if !cells.is_empty() {
            entries.push(Entry {
                note: None,
                flows: cells,
            });
        }
    }
    entries
}

fn plain(text: &str) -> Inline {
    styled(text, |_| {})
}

fn styled(text: &str, change: impl FnOnce(&mut Style)) -> Inline {
    let mut style = Style::default();
    change(&mut style);
    Inline::Text {
        text: text.into(),
        style,
    }
}

fn link(text: &str) -> Inline {
    styled(text, |s| s.link = Some("/mechanics/keplers-laws".into()))
}

fn math(tex: &str) -> Inline {
    Inline::Math { tex: tex.into() }
}

const WIDE: &str = "a_1 + a_2 + a_3 + a_4 + a_5 + a_6 + a_7 + a_8 + a_9 + a_{10} + a_{11} \
                    + a_{12} + a_{13} + a_{14} + a_{15} + a_{16} + a_{17} + a_{18} + a_{19} \
                    + a_{20} + a_{21} + a_{22} + a_{23} + a_{24} = S_{24}";
const TALL: &str =
    "\\frac{\\displaystyle\\sum_{i=1}^{n} x_i^2}{\\displaystyle\\int_0^1 f(t)\\,\\mathrm{d}t}";
const BROKEN: &str = "\\frac{a}{";

/// Made-up paragraphs: what the fixture pages do not hold, and what is
/// easy to get wrong.
fn edges() -> Vec<Entry> {
    let mut all: Vec<(&str, Role, Vec<Inline>)> = vec![
        (
            "styles: bold is the Medium cut, emphasis the upright face slanted, code on a ground",
            Role::Text,
            vec![
                plain("Plain words, "),
                styled("bold words", |s| s.bold = true),
                plain(", "),
                styled("emphasised words", |s| s.italic = true),
                plain(", "),
                styled("bold and emphasised", |s| (s.bold, s.italic) = (true, true)),
                plain(", "),
                styled("inline code()", |s| s.code = true),
                plain(", "),
                styled("struck out", |s| s.struck = true),
                plain(", 10"),
                styled("−6", |s| s.script = Script::Sup),
                plain(" m and H"),
                styled("2", |s| s.script = Script::Sub),
                plain("O, x"),
                styled("i", |s| (s.script, s.italic) = (Script::Sub, true)),
                styled("2", |s| s.script = Script::Sup),
                plain(", a note"),
                Inline::NoteRef {
                    id: "fn-1".into(),
                    label: "1".into(),
                },
                plain(" and β-decay (a letter the text face lacks)."),
            ],
        ),
        (
            "links: one line under all the words of a link, on every line it wraps to; a missing page is dashed",
            Role::Text,
            vec![
                plain("The period follows from "),
                link("Kepler's third law of planetary motion, which is a long link"),
                plain(", from "),
                styled("a bold link", |s| {
                    s.bold = true;
                    s.link = Some("/x".into());
                }),
                plain(", from "),
                styled("a page that is not written yet", |s| {
                    s.link = Some("/later".into());
                    s.missing = true;
                }),
                plain(" and from "),
                link("a link with "),
                math("T^2 \\propto a^3"),
                link(" inside"),
                plain("."),
            ],
        ),
        (
            "baselines: words of the three faces, small and tall formulas on one line of text",
            Role::Text,
            vec![
                plain("With "),
                math("x"),
                plain(", "),
                math("E = mc^2"),
                plain(", "),
                styled("code", |s| s.code = true),
                plain(" and "),
                math("\\int_0^\\infty e^{-x^2}\\,\\mathrm{d}x = \\tfrac{\\sqrt{\\pi}}{2}"),
                plain(" the letters stand on one line; the mean "),
                math(TALL),
                plain(
                    " is taller than a line and pushes its own line apart, not its neighbours, so the text above and below keeps its rhythm.",
                ),
            ],
        ),
        (
            "punctuation: a mark never starts a line, a bracket never ends one",
            Role::Text,
            vec![
                plain("The values ( "),
                math("a"),
                plain(" ), ("),
                math("b_1"),
                plain("), "),
                math("c"),
                plain("; "),
                math("d"),
                plain(": «"),
                math("e"),
                plain("» and “"),
                math("f(x) = \\sin x"),
                plain("”, then "),
                math("g"),
                plain("! Is "),
                math("h > 0"),
                plain("? Yes — "),
                math("h = 3"),
                plain(" %, well-known, state-of-the-art, 10\u{a0}km (no break in it), and/or."),
            ],
        ),
        (
            "a formula wider than the column: a line of its own that scrolls sideways, with its comma",
            Role::Text,
            vec![
                plain("The partial sum "),
                math(WIDE),
                plain(", as said above, is finite."),
            ],
        ),
        (
            "a word wider than the column is cut at characters; so is code, with its ground",
            Role::Text,
            vec![
                plain(
                    "See https://naturae.wiki/mechanics/gravitation-and-central-forces/keplers-laws-of-planetary-motion-and-their-derivation-from-newtons-law or call ",
                ),
                styled(
                    "a_very_long_function_name_that_nobody_could_ever_fit_in_a_narrow_column_of_text()",
                    |s| s.code = true,
                ),
                plain("."),
            ],
        ),
        (
            "a formula that could not be typeset is its source in the code face; one not typeset yet holds its place",
            Role::Text,
            vec![
                plain("So "),
                math(BROKEN),
                plain(" is shown as written, and "),
                math("\\text{not typeset yet}"),
                plain(" waits."),
            ],
        ),
        (
            "a forced break, a picture in a line, something the reader cannot draw",
            Role::Text,
            vec![
                plain("First line,"),
                Inline::Break,
                plain("second line with "),
                Inline::Image {
                    src: "/f/ellipse.svg".into(),
                    alt: "an ellipse".into(),
                },
                plain(" and "),
                Inline::Unknown("video".into()),
                plain("."),
            ],
        ),
        (
            "a heading: the serif face, a tight line, a formula and a raised mark in it",
            Role::Heading(2),
            vec![
                plain("The energy "),
                math("E = \\tfrac{1}{2} m v^2"),
                plain(" of a body, in J·s"),
                styled("−1", |s| s.script = Script::Sup),
                plain(", and "),
                styled("emphasis", |s| s.italic = true),
            ],
        ),
        (
            "a quote: softer ink, and its formulas with it",
            Role::Quoted,
            vec![
                plain("Heat cannot of itself pass from a colder body at "),
                math("T_c"),
                plain(" to a hotter one at "),
                math("T_h > T_c"),
                plain("."),
            ],
        ),
        (
            "a caption: smaller, muted, centred",
            Role::Caption,
            vec![
                plain("Figure 1. The ellipse with semi-axes "),
                math("a"),
                plain(" and "),
                math("b"),
                plain(", its foci and the area "),
                math("\\pi a b"),
                plain(" swept in one period."),
            ],
        ),
    ];
    let mut pictures = Pictures::default();
    let mut list: Vec<(String, bool)> = all
        .iter()
        .flat_map(|(_, _, inlines)| inlines.iter())
        .filter_map(|i| match i {
            Inline::Math { tex } if !tex.contains("not typeset yet") => Some((tex.clone(), false)),
            _ => None,
        })
        .collect();
    let displays = ["\\oint \\frac{\\delta Q}{T} \\le 0", WIDE];
    list.extend(displays.iter().map(|tex| (tex.to_string(), true)));
    let in_cells = ["T = \\text{const}", "W = nRT \\ln \\frac{V_2}{V_1}"];
    list.extend(in_cells.iter().map(|tex| (tex.to_string(), false)));
    pictures.typeset(&list, &Macros::built_in());

    let mut entries: Vec<Entry> = all
        .drain(..)
        .map(|(note, role, inlines)| Entry {
            note: Some(note.to_string()),
            flows: vec![Set::text(role, &inlines, &pictures)],
        })
        .collect();
    entries.push(Entry {
        note: Some("a display formula: centred".into()),
        flows: vec![Set::display(displays[0], &pictures)],
    });
    entries.push(Entry {
        note: Some("a display formula wider than the column: from the left edge, scrolls".into()),
        flows: vec![Set::display(displays[1], &pictures)],
    });
    let cell = |role: Role, inlines: Vec<Inline>| Set::text(role, &inlines, &pictures);
    entries.push(Entry {
        note: Some("cells of a table: one line each, as wide as their words".into()),
        flows: vec![
            cell(Role::HeadCell, vec![plain("Process")]),
            cell(Role::Cell, vec![plain("Isothermal, "), math(in_cells[0])]),
            cell(Role::Cell, vec![math(in_cells[1])]),
            cell(Role::Cell, vec![link("see more")]),
        ],
    });
    entries
}

/// Nothing listens to the clicks here; the widget is still told that
/// someone does, so that it behaves as in the reader.
type Drawn<'a> = Element<'a, (), Theme, iced::Renderer>;

fn flow<'a>(set: &'a Set, t: &'static Tokens, zoom: f32) -> Drawn<'a> {
    let (size, line) = set_in(set.role);
    let ink = match set.role {
        Role::Heading(_) | Role::HeadCell => Ink::of(t).with_text(t.strong),
        Role::Quoted => Ink::of(t).with_text(t.soft),
        Role::Caption => Ink::of(t).with_text(t.muted),
        Role::Text | Role::Cell => Ink::of(t),
    };
    let mut flow = Flow::new(&set.content, ink)
        .size(size * zoom)
        .line_height(line * zoom)
        .on_link(|_| ())
        .on_math(|_| ());
    if set.centered {
        flow = flow.centered();
    }
    if set.no_wrap {
        flow = flow.no_wrap();
    }
    flow.into()
}

/// A column of entries, with a hairline at each of its edges.
fn column_of<'a>(entries: &'a [Entry], t: &'static Tokens, width: f32, zoom: f32) -> Drawn<'a> {
    let mut col = column![].width(width);
    for entry in entries {
        if let Some(note) = &entry.note {
            col = col.push(
                container(
                    text(note.as_str())
                        .font(style::MONO)
                        .size(11)
                        .color(t.faint),
                )
                .padding(iced::Padding::default().top(14.0)),
            );
        }
        let item: Drawn<'a> = match &entry.flows[..] {
            [one] => flow(one, t, zoom),
            // A table scrolls sideways as a whole: its cells are never
            // short of room.
            many => scrollable(row(many.iter().map(|set| flow(set, t, zoom))).spacing(28.0 * zoom))
                .horizontal()
                .spacing(4)
                .width(Length::Fill)
                .into(),
        };
        col = col.push(container(item).padding(iced::Padding::default().bottom(BODY * 1.1 * zoom)));
    }
    let edge = move || {
        container(text(""))
            .width(1)
            .height(Length::Fill)
            .style(move |_: &Theme| container::Style {
                background: Some(Background::Color(t.border)),
                ..container::Style::default()
            })
    };
    row![edge(), col, edge()].height(Length::Shrink).into()
}

/// Waits for a future on this thread.
fn wait<T>(future: impl Future<Output = T>) -> T {
    struct Unpark(std::thread::Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Arc::new(Unpark(std::thread::current())).into();
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::park(),
        }
    }
}

fn save_png(
    path: &std::path::Path,
    size: Size<u32>,
    rgba: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    // The sheet is opaque: three bytes a pixel.
    let (pixels, _) = rgba.as_chunks::<4>();
    let rgb: Vec<u8> = pixels.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, size.width, size.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::High);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&rgb)?;
    writer.finish()?;
    Ok(())
}

fn main() {
    let args = match args() {
        Ok(args) => args,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let t: &'static Tokens = if args.night { &NIGHT } else { &DAY };
    {
        let mut fonts = gtext::font_system().write().expect("the font system");
        for file in style::FONT_FILES {
            fonts.load_font(std::borrow::Cow::Borrowed(file));
        }
    }

    // What is drawn, in columns.
    let columns: Vec<Vec<Entry>> = match args.sheet {
        Sheet::Pages => {
            let mut pictures = Pictures::default();
            let mut pages: Vec<Vec<Entry>> = PAGES
                .iter()
                .map(|json| {
                    let page: serde_json::Value = serde_json::from_str(json).expect("a page");
                    let blocks = blocks::parse(page["html"].as_str().expect("its html"))
                        .expect("the page's blocks");
                    chosen(page["title"].as_str().unwrap_or(""), &blocks, &mut pictures)
                })
                .collect();
            assert_eq!(pictures.failures().count(), 0, "every formula is typeset");
            // Two columns: the first two pages, and the last two.
            let right: Vec<Entry> = pages.drain(2..).flatten().collect();
            vec![pages.into_iter().flatten().collect(), right]
        }
        Sheet::Edges => vec![edges()],
    };

    let said = format!(
        "{} · {} · column {} px · text {:.0} % · {}x{}",
        if args.sheet == Sheet::Pages {
            "paragraphs of the fixture pages"
        } else {
            "edge cases"
        },
        if args.night { "night" } else { "day" },
        args.width,
        args.zoom * 100.0,
        args.scale,
        if args.scrolled {
            " · lines that scroll moved to their end"
        } else {
            ""
        },
    );
    let sheet = || -> Drawn<'_> {
        let columns = row(columns
            .iter()
            .map(|c| column_of(c, t, args.width, args.zoom)))
        .spacing(MARGIN);
        container(
            column![
                text(said.clone()).font(style::MONO).size(12).color(t.muted),
                columns
            ]
            .spacing(20),
        )
        .padding(MARGIN)
        .into()
    };

    let mut renderer: iced::Renderer = wait(<iced::Renderer as Headless>::new(
        style::SANS,
        Pixels(16.0),
        None,
    ))
    .expect("a renderer");
    // How large the sheet is: laid out with all the room it wants.
    let wanted = {
        let mut probe = UserInterface::build(
            container(sheet())
                .width(Length::Shrink)
                .height(Length::Shrink),
            Size::new(100_000.0, 100_000.0),
            Cache::default(),
            &mut renderer,
        );
        let mut size = Size::ZERO;
        probe.operate(&renderer, &mut Measure(&mut size));
        size
    };
    let size = Size::new(wanted.width.ceil(), wanted.height.ceil());
    let mut ui = UserInterface::build(sheet(), size, Cache::default(), &mut renderer);
    if args.scrolled {
        // A wheel turned sideways over every line of the sheet.
        let mut messages = Vec::new();
        let mut y = MARGIN;
        while y < size.height {
            for x in [MARGIN + 40.0, MARGIN * 2.0 + args.width + 40.0] {
                let cursor = mouse::Cursor::Available(Point::new(x, y));
                let wheel = Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Pixels {
                        x: -100_000.0,
                        y: 0.0,
                    },
                });
                let _ = ui.update(
                    &[wheel],
                    cursor,
                    &mut renderer,
                    &mut clipboard::Null,
                    &mut messages,
                );
            }
            y += 6.0;
        }
    }
    let theme = if args.night {
        Theme::Dark
    } else {
        Theme::Light
    };
    ui.draw(
        &mut renderer,
        &theme,
        &renderer::Style { text_color: t.text },
        mouse::Cursor::Unavailable,
    );
    let pixels = Size::new(
        (size.width * args.scale).round() as u32,
        (size.height * args.scale).round() as u32,
    );
    // The renderer draws into one texture, and a texture has a largest size.
    if pixels.width.max(pixels.height) > 8192 {
        eprintln!(
            "the sheet is {}x{} pixels, more than one picture holds: \
             a wider column, a smaller text or a smaller scale",
            pixels.width, pixels.height
        );
        std::process::exit(1);
    }
    let rgba = renderer.screenshot(pixels, args.scale, t.bg);
    match save_png(&args.out, pixels, &rgba) {
        Ok(()) => eprintln!(
            "saved {} ({}x{} pixels, {}x{} points)",
            args.out.display(),
            pixels.width,
            pixels.height,
            size.width,
            size.height
        ),
        Err(e) => {
            eprintln!("could not save {}: {e}", args.out.display());
            std::process::exit(1);
        }
    }
}

/// Reads the size of the outermost container.
struct Measure<'a>(&'a mut Size);

impl iced::advanced::widget::Operation for Measure<'_> {
    fn container(&mut self, _id: Option<&iced::advanced::widget::Id>, bounds: iced::Rectangle) {
        if *self.0 == Size::ZERO {
            *self.0 = bounds.size();
        }
    }

    fn traverse(&mut self, _operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation)) {}
}
