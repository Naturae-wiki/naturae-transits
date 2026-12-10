//! Naturae desktop window, look-and-feel prototype.
//!
//! It copies mockup "A — Observatory" (docs/design/mockups/) with iced:
//! no web view, the charts are drawn on a canvas. Nothing here talks to
//! the coordinator; the numbers in the bottom row are placeholders.
//!
//! Usage:
//!   naturae-app [--theme night|day] [--fits FILE] [--screenshot OUT.png [--at SECONDS]]
//!               [--mark-sheet]
//!
//! `--screenshot` draws the window, saves a PNG made by iced itself, and quits.
//! `--at` sets the time of the brand mark's animation in that picture
//! (0 if not given). `--mark-sheet` shows only the brand mark, at several
//! sizes in both palettes, to check how it is drawn.

mod chart;
mod data;
mod mark;
mod style;
mod view;

use std::path::PathBuf;
use std::time::Instant;

use iced::window::{self, Screenshot};
use iced::{Size, Subscription, Task, system, theme};

use data::Curve;
use style::Mode;

/// Seconds the scan line takes to cross the chart once.
const SCAN_SECONDS: f32 = 40.0;
/// Where the scan line stands at start, as in the mockup.
const SCAN_START: f32 = 0.72;
/// Time between two steps of the scan line.
const SCAN_TICK: std::time::Duration = std::time::Duration::from_millis(33);
/// Frames to wait before taking a screenshot, so fonts and layout settle.
const SCREENSHOT_AFTER_FRAMES: u32 = 8;

const USAGE: &str = "usage: naturae-app [--theme night|day] [--fits FILE] \
                     [--screenshot OUT.png [--at SECONDS]] [--mark-sheet]";

#[derive(Clone)]
struct Args {
    mode: Option<Mode>,
    fits: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    at: Option<f32>,
    mark_sheet: bool,
    launched: Instant,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        mode: None,
        fits: None,
        screenshot: None,
        at: None,
        mark_sheet: false,
        launched: Instant::now(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--theme" => {
                args.mode = match it.next().as_deref() {
                    Some("night") => Some(Mode::Night),
                    Some("day") => Some(Mode::Day),
                    _ => return Err("--theme takes night or day".into()),
                }
            }
            "--fits" => args.fits = Some(it.next().ok_or("--fits takes a file")?.into()),
            "--screenshot" => {
                args.screenshot = Some(it.next().ok_or("--screenshot takes a file")?.into())
            }
            "--at" => {
                let at = it.next().and_then(|v| v.parse::<f32>().ok());
                args.at = Some(at.filter(|v| *v >= 0.0).ok_or("--at takes seconds")?);
            }
            "--mark-sheet" => args.mark_sheet = true,
            "-h" | "--help" => return Err(USAGE.into()),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if args.at.is_some() && args.screenshot.is_none() {
        return Err("--at only works with --screenshot".into());
    }
    Ok(args)
}

pub struct App {
    mode: Mode,
    /// True once the person picked a palette; then the system setting is ignored.
    mode_chosen: bool,
    working: bool,
    nav: usize,
    scan: f32,
    last_frame: Option<Instant>,
    curve: Curve,
    caches: chart::Caches,
    /// The time the brand mark shows: running, or still for screenshots
    /// and when the system asks for less motion.
    mark_clock: mark::Clock,
    mark_sheet: bool,
    screenshot: Option<PathBuf>,
    frames: u32,
    /// When `main` started, to report the time to the first frame.
    launched: Instant,
    first_frame_seen: bool,
}

#[derive(Debug, Clone)]
pub enum Message {
    TogglePause,
    Nav(usize),
    SetMode(Mode),
    SystemMode(theme::Mode),
    Frame(Instant),
    Shot(Screenshot),
}

impl App {
    fn boot(args: Args) -> (Self, Task<Message>) {
        let started = Instant::now();
        let curve = data::load(args.fits.as_deref());
        eprintln!(
            "light curve: {} points, {} ({} ms)",
            curve.full.len(),
            curve.source,
            started.elapsed().as_millis()
        );
        let mark_clock = match args.at {
            Some(t) => mark::Clock::Still(t),
            None if args.screenshot.is_some() => mark::Clock::Still(0.0),
            None if mark::reduce_motion() => {
                eprintln!("reduce motion is on: the mark stands still");
                mark::Clock::Still(0.0)
            }
            None => mark::Clock::Running {
                start: args.launched,
            },
        };
        let app = App {
            mode: args.mode.unwrap_or(Mode::Night),
            mode_chosen: args.mode.is_some(),
            working: true,
            nav: 0,
            scan: SCAN_START,
            last_frame: None,
            curve,
            caches: chart::Caches::default(),
            mark_clock,
            mark_sheet: args.mark_sheet,
            screenshot: args.screenshot,
            frames: 0,
            launched: args.launched,
            first_frame_seen: false,
        };
        // Follow the system appearance unless a palette was asked for.
        let task = if app.mode_chosen {
            Task::none()
        } else {
            system::theme().map(Message::SystemMode)
        };
        (app, task)
    }

    fn set_mode(&mut self, mode: Mode) {
        if self.mode != mode {
            self.mode = mode;
            self.caches.clear();
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::TogglePause => {
                self.working = !self.working;
                self.last_frame = None;
            }
            Message::Nav(i) => self.nav = i,
            Message::SetMode(mode) => {
                self.mode_chosen = true;
                self.set_mode(mode);
            }
            Message::SystemMode(m) => {
                if !self.mode_chosen {
                    self.set_mode(if m == theme::Mode::Light {
                        Mode::Day
                    } else {
                        Mode::Night
                    });
                }
            }
            Message::Frame(now) => {
                if !self.first_frame_seen && self.screenshot.is_some() {
                    self.first_frame_seen = true;
                    eprintln!(
                        "first frame after {} ms",
                        self.launched.elapsed().as_millis()
                    );
                }
                if self.screenshot.is_some() {
                    // Keep the picture still: no scan movement in screenshots.
                    self.frames += 1;
                    if self.frames == SCREENSHOT_AFTER_FRAMES {
                        return window::latest()
                            .and_then(window::screenshot)
                            .map(Message::Shot);
                    }
                    return Task::none();
                }
                if let Some(last) = self.last_frame {
                    let dt = now.duration_since(last).as_secs_f32().min(0.1);
                    self.scan = (self.scan + dt / SCAN_SECONDS) % 1.0;
                }
                self.last_frame = Some(now);
            }
            Message::Shot(shot) => {
                if let Some(path) = &self.screenshot {
                    match save_png(path, &shot) {
                        Ok(()) => eprintln!(
                            "saved {} ({}x{} pixels, scale {})",
                            path.display(),
                            shot.size.width,
                            shot.size.height,
                            shot.scale_factor
                        ),
                        Err(e) => eprintln!("could not save {}: {e}", path.display()),
                    }
                }
                return iced::exit();
            }
        }
        Task::none()
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = Vec::new();
        if self.screenshot.is_some() {
            // Count real frames before taking the picture.
            subs.push(window::frames().map(Message::Frame));
        } else if self.working {
            // The scan line moves about 20 pixels a second, so 30 steps a
            // second look smooth and cost far less than redrawing every
            // display frame.
            subs.push(iced::time::every(SCAN_TICK).map(Message::Frame));
        }
        if !self.mode_chosen {
            subs.push(system::theme_changes().map(Message::SystemMode));
        }
        Subscription::batch(subs)
    }
}

fn save_png(path: &std::path::Path, shot: &Screenshot) -> Result<(), Box<dyn std::error::Error>> {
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

    let window = window::Settings {
        size: Size::new(1180.0, 760.0),
        min_size: Some(Size::new(980.0, 640.0)),
        #[cfg(target_os = "macos")]
        platform_specific: window::settings::PlatformSpecific {
            title_hidden: true,
            titlebar_transparent: true,
            fullsize_content_view: true,
        },
        ..window::Settings::default()
    };

    let mut app = iced::application(move || App::boot(args.clone()), App::update, view::view)
        .title("Naturae")
        .subscription(App::subscription)
        .theme(view::theme)
        .window(window)
        .antialiasing(true)
        .default_font(style::SANS);
    for font in style::FONT_FILES {
        app = app.font(font);
    }
    app.run()
}
