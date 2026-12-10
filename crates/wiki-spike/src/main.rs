//! wiki-spike: wiki pages of naturae.wiki read and drawn natively with iced.
//!
//!   wiki-spike [--page ID] [--theme night|day] [--math stix|lm]
//!              [--screenshot OUT.png] [--scale 1|2] [--height PX] [--anchor ID]
//!
//! The pages are fixtures (answers of the page API, saved); nothing goes to
//! the network. Clicking a formula copies its TeX; a link to another fixture
//! opens it, an anchor scrolls to it, any other link is printed.

mod blocks;
mod fixtures;
mod flow;
mod math;
mod page;
mod style;
mod view;

use std::path::PathBuf;
use std::time::Instant;

use iced::Theme;
use iced::advanced::widget::{Id, Operation, operate, operation::Outcome};
use iced::widget::{container, operation::AbsoluteOffset, row, scrollable};
use iced::{Background, Element, Length, Rectangle, Size, Subscription, Task, Vector, window};

use crate::blocks::Block;
use crate::math::{Cache, Face};
use crate::page::Page;
use crate::style::Mode;
use crate::view::Message;

const SCROLL: &str = "page";
const WIDTH: f32 = 1180.0;
const HEIGHT: f32 = 760.0;

#[derive(Debug, Clone)]
struct Args {
    page: String,
    mode: Mode,
    face: Face,
    screenshot: Option<PathBuf>,
    /// Pixels per layout point in the picture; the screen's own by default.
    scale: Option<f32>,
    height: f32,
    anchor: Option<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        page: fixtures::ALL[0].0.to_string(),
        mode: Mode::Night,
        face: Face::Stix,
        screenshot: None,
        scale: None,
        height: HEIGHT,
        anchor: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut value = || it.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--page" => args.page = value()?,
            "--theme" => {
                args.mode = match value()?.as_str() {
                    "night" => Mode::Night,
                    "day" => Mode::Day,
                    v => return Err(format!("unknown theme {v}")),
                }
            }
            "--math" => {
                args.face = match value()?.as_str() {
                    "stix" => Face::Stix,
                    "lm" => Face::LatinModern,
                    v => return Err(format!("unknown math face {v}")),
                }
            }
            "--screenshot" => args.screenshot = Some(value()?.into()),
            "--scale" => args.scale = Some(value()?.parse().map_err(|_| "bad --scale")?),
            "--height" => args.height = value()?.parse().map_err(|_| "bad --height")?,
            "--anchor" => args.anchor = Some(value()?),
            "-h" | "--help" => return Err("usage: wiki-spike [--page ID] [--theme night|day] [--math stix|lm] [--screenshot OUT.png] [--scale 1|2] [--height PX] [--anchor ID]".into()),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(args)
}

struct App {
    pages: Vec<Page>,
    bodies: Vec<Vec<Block>>,
    current: usize,
    cache: Cache,
    face: Face,
    mode: Mode,
    screenshot: Option<PathBuf>,
    anchor: Option<String>,
    frames: u32,
    scale: Option<f32>,
    /// The screen's scale, once known.
    dpi: Option<f32>,
    height: f32,
    /// Parse and typeset time of the open page, for the side bar.
    timing: String,
}

impl App {
    fn new(args: Args) -> (Self, Task<Message>) {
        let pages: Vec<Page> = fixtures::ALL
            .iter()
            .map(|(_, json)| serde_json::from_str(json).expect("fixture page"))
            .collect();
        let current = pages
            .iter()
            .position(|p| p.id.ends_with(&args.page))
            .unwrap_or(0);
        let mut app = App {
            bodies: vec![Vec::new(); pages.len()],
            pages,
            current: 0,
            cache: Cache::default(),
            face: args.face,
            mode: args.mode,
            screenshot: args.screenshot,
            anchor: args.anchor,
            frames: 0,
            scale: args.scale,
            dpi: None,
            height: args.height,
            timing: String::new(),
        };
        app.open(current);
        let dpi = window::latest()
            .and_then(window::scale_factor)
            .map(Message::Dpi);
        (app, dpi)
    }

    fn open(&mut self, i: usize) {
        self.current = i;
        let t = Instant::now();
        if self.bodies[i].is_empty() {
            self.bodies[i] = blocks::parse(&self.pages[i].html);
        }
        let parsed = t.elapsed();
        let formulas = blocks::formulas(&self.bodies[i]);
        let before = self.cache.spent;
        self.cache.fill(&formulas, self.face);
        let typeset = self.cache.spent - before;
        self.timing = format!(
            "{} formulas\nparse {:.1} ms\ntypeset {:.1} ms\nfailed {}",
            formulas.len(),
            parsed.as_secs_f64() * 1e3,
            typeset.as_secs_f64() * 1e3,
            self.cache.failures()
        );
        eprintln!("{}: {}", self.pages[i].id, self.timing.replace('\n', ", "));
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Link(href) => {
                if let Some(id) = href.strip_prefix('#') {
                    return scroll_to_anchor(id);
                }
                let path = href
                    .trim_start_matches("https://naturae.wiki")
                    .trim_start_matches('/');
                if let Some(i) = self.pages.iter().position(|p| p.id == path) {
                    self.open(i);
                    return iced::widget::operation::scroll_to(
                        SCROLL,
                        AbsoluteOffset {
                            x: None,
                            y: Some(0.0),
                        },
                    );
                }
                // The app would open the browser here.
                eprintln!("open in the browser: {href}");
            }
            Message::Open(id) => {
                if let Some(i) = self.pages.iter().position(|p| p.id == id) {
                    self.open(i);
                    return iced::widget::operation::scroll_to(
                        SCROLL,
                        AbsoluteOffset {
                            x: None,
                            y: Some(0.0),
                        },
                    );
                }
                eprintln!("open in the browser: https://naturae.wiki/{id}");
            }
            Message::Math(tex) => {
                eprintln!("copied: {tex}");
                return iced::clipboard::write(tex);
            }
            Message::Anchor(id) => return scroll_to_anchor(&id),
            Message::Theme => {
                self.mode = match self.mode {
                    Mode::Night => Mode::Day,
                    Mode::Day => Mode::Night,
                };
            }
            Message::Dpi(dpi) => {
                self.dpi = Some(dpi);
                self.frames = 0;
                if self.scale.is_some() {
                    // iced sizes windows in its own points (screen scale
                    // times the app's): the same size again, now that the
                    // scale changed, keeps WIDTH x height layout points.
                    let size = Size::new(WIDTH, self.height);
                    return window::latest().and_then(move |id| window::resize(id, size));
                }
            }
            Message::Frame => {
                if self.screenshot.is_some() && self.dpi.is_some() {
                    self.frames += 1;
                    if self.frames == 3
                        && let Some(id) = self.anchor.clone()
                    {
                        return scroll_to_anchor(&id);
                    }
                    if self.frames == 10 {
                        return window::latest()
                            .and_then(window::screenshot)
                            .map(Message::Shot);
                    }
                }
            }
            Message::Shot(shot) => {
                if let Some(path) = &self.screenshot {
                    match save_png(path, &shot) {
                        Ok(()) => eprintln!(
                            "saved {} ({}x{})",
                            path.display(),
                            shot.size.width,
                            shot.size.height
                        ),
                        Err(e) => eprintln!("could not save {}: {e}", path.display()),
                    }
                }
                return iced::exit();
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let t = self.mode.tokens();
        let ctx = view::Ctx {
            cache: &self.cache,
            t,
            ink: t.text,
        };
        let i = self.current;
        let reader = scrollable(
            container(view::page(&ctx, &self.pages[i], &self.bodies[i]))
                .center_x(Length::Fill)
                .padding([0, 32]),
        )
        .id(SCROLL)
        .style(view::scroll_style(t))
        .height(Length::Fill)
        .width(Length::Fill);
        container(row![
            view::sidebar(t, &self.pages, i, self.timing.clone()),
            reader
        ])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(t.bg)),
            ..container::Style::default()
        })
        .into()
    }

    fn scale_factor(&self) -> f32 {
        match (self.scale, self.dpi) {
            (Some(s), Some(d)) => s / d,
            _ => 1.0,
        }
    }

    fn theme(&self) -> Theme {
        let t = self.mode.tokens();
        Theme::custom(
            "wiki",
            iced::theme::Palette {
                background: t.bg,
                text: t.text,
                primary: t.accent,
                success: t.accent,
                warning: t.accent,
                danger: t.missing,
            },
        )
    }

    fn subscription(&self) -> Subscription<Message> {
        if self.screenshot.is_some() {
            window::frames().map(|_| Message::Frame)
        } else {
            Subscription::none()
        }
    }
}

/// Finds the heading's container and the page's scrollable, and scrolls so
/// the heading sits 24 px from the top (the website's `scroll-margin-top`).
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
        _state: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        if id == Some(&self.scroll) {
            self.content_top = Some(content.y);
        }
    }

    fn finish(&self) -> Outcome<f32> {
        match (self.content_top, self.found) {
            (Some(top), Some(y)) => Outcome::Some((y - top - 24.0).max(0.0)),
            _ => Outcome::None,
        }
    }
}

fn scroll_to_anchor(id: &str) -> Task<Message> {
    operate(FindAnchor {
        anchor: view::anchor_id(id),
        scroll: Id::from(SCROLL),
        content_top: None,
        found: None,
    })
    .then(|y| {
        iced::widget::operation::scroll_to(
            SCROLL,
            AbsoluteOffset {
                x: None,
                y: Some(y),
            },
        )
    })
}

fn save_png(
    path: &std::path::Path,
    shot: &window::Screenshot,
) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, shot.size.width, shot.size.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&shot.rgba)?;
    writer.finish()?;
    Ok(())
}

fn main() -> iced::Result {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let size = Size::new(WIDTH, args.height);
    let mut app = iced::application(move || App::new(args.clone()), App::update, App::view)
        .title("wiki-spike")
        .subscription(App::subscription)
        .theme(App::theme)
        .window_size(size)
        .scale_factor(App::scale_factor)
        .antialiasing(true)
        .default_font(style::SANS);
    for f in style::FONT_FILES {
        app = app.font(f);
    }
    app.run()
}
