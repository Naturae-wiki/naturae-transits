//! Pictures of the app's states made with no window: the same views,
//! drawn by iced's software renderer into memory. The golden tests
//! (tests/screens.rs) and `--screenshot … --headless` both call
//! [`render_fixture`].
//!
//! What makes a picture the same every time: the fonts are the bundled
//! ones, the size is given, the mark stands still at a given time, the
//! palette is given (the system's is not asked), the clock is the one in
//! the fixture, and the renderer is tiny-skia on the processor (no GPU).
//! iced_test would do the same but always at twice the size and with no
//! way to scroll a page to a heading; this goes one level below it.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Once;
use std::time::Instant;

use iced::advanced::renderer::{Headless, Style};
use iced::advanced::widget::operation::{self, Outcome};
use iced::advanced::{clipboard, mouse};
use iced::{Event, Pixels, Size, window};
use iced_runtime::user_interface::{Cache, UserInterface};
use time::UtcOffset;

use crate::app::{App, Background, Message, Options, SIZE, Start};
use crate::fixtures::{self, Recording};
use crate::login::Login;
use crate::style::{self, Mode};
use crate::{tray, view, wiki};

/// The time of the mark in a picture, in seconds: a moment of its wave.
pub const MARK_AT: f32 = 0.35;

/// A picture: 8-bit RGBA, row by row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    /// The picture as a PNG file's bytes, nothing lost: without the alpha
    /// channel when every pixel is opaque.
    pub fn png(&self) -> Result<Vec<u8>, String> {
        let opaque = self
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == 255);
        let (colour, data) = if opaque {
            let rgb = self
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
                .collect();
            (png::ColorType::Rgb, rgb)
        } else {
            (png::ColorType::Rgba, self.rgba.clone())
        };
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, self.width, self.height);
        encoder.set_color(colour);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::High);
        // Flat grounds and text: the plain rows compress better than
        // filtered ones.
        encoder.set_filter(png::Filter::NoFilter);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&data).map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
        Ok(bytes)
    }

    /// Reads a PNG file's bytes written by [`Picture::png`].
    pub fn from_png(bytes: &[u8]) -> Result<Self, String> {
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .map_err(|e| e.to_string())?;
        let info = reader.info();
        let (width, height, colour, depth) =
            (info.width, info.height, info.color_type, info.bit_depth);
        let channels = match (colour, depth) {
            (png::ColorType::Rgba, png::BitDepth::Eight) => 4,
            (png::ColorType::Rgb, png::BitDepth::Eight) => 3,
            _ => return Err("not an 8-bit RGB or RGBA picture".into()),
        };
        let mut data = vec![0; width as usize * height as usize * channels];
        reader.next_frame(&mut data).map_err(|e| e.to_string())?;
        let rgba = match channels {
            4 => data,
            _ => data
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|pixel| [pixel[0], pixel[1], pixel[2], 255])
                .collect(),
        };
        Ok(Picture {
            width,
            height,
            rgba,
        })
    }
}

/// How a named state starts the app: the state of [`fixtures::STATES`] or
/// of [`wiki::fixtures::STATES`], `panel-STATE` for that state in the
/// panel under the icon, `panel-notice-STATE` for the panel as it comes
/// down the first time the window is closed. `path` is where a window's
/// picture would be saved.
pub fn start(state: &str, recording: &Recording, path: PathBuf) -> Result<Start, String> {
    let (state, panel) = match state.strip_prefix("panel-") {
        Some(of) => match of.strip_prefix("notice-") {
            Some(of) => (of, Some(true)),
            None => (of, Some(false)),
        },
        None => (state, None),
    };
    // A Read screen is drawn over the computing state it would sit
    // beside most often: a star being searched.
    let read = wiki::fixtures::reading(state).transpose()?;
    let scene = fixtures::scene(if read.is_some() { "searching" } else { state }, recording)?;
    Ok(Start::Screenshot {
        model: Box::new(scene.model),
        path,
        read: read.map(Box::new),
        site: None,
        screen: scene.screen,
        records: scene.records,
        open: scene.open,
        layout: scene.layout,
        panel,
    })
}

/// The size of the picture of a state, in points: the panel's or the
/// window's usual one.
pub fn size_of(state: &str) -> Size {
    match state.strip_prefix("panel-") {
        Some(of) => tray::panel_size(of.starts_with("notice-")),
        None => SIZE,
    }
}

/// The app in a named state, as [`start`] reads it, with the palette
/// `mode` and the mark at [`MARK_AT`]. Nothing is asked of a site, of the
/// keychain or of the system.
pub fn fixture_app(state: &str, mode: Mode) -> Result<App, String> {
    let recording = Recording::repository().map_err(|e| format!("{e:#}"))?;
    let options = Options {
        start: start(state, &recording, PathBuf::new())?,
        mode: Some(mode),
        at: Some(MARK_AT),
        size: None,
        launched: Instant::now(),
        offset: UtcOffset::UTC,
        demo: false,
        outside: crate::runner::Outside::real(),
        computer_name: Some("this-computer".into()),
        background: Background::Off,
        rehearsal: Vec::new(),
        login: Login::none(),
        hidden: false,
    };
    // The tasks of the start are for a window: none is run.
    let (mut app, _) = App::boot(options);
    if let Some(window) = app.main_window() {
        let _ = app.update(Message::Opened(window));
    }
    Ok(app)
}

/// Draws a named state (see [`start`]) with the palette `mode`, `scale`
/// pixels to a point. The same picture every time on one platform.
pub fn render_fixture(state: &str, mode: Mode, scale: f32) -> Result<Picture, String> {
    let mut app = fixture_app(state, mode)?;
    // A page of the reader at one of its headings scrolls there.
    let anchor = app.reading.reader.anchor.take();
    render(&app, size_of(state), scale, anchor.as_deref())
}

/// Draws the app's main window (or its panel, in a panel's picture) at
/// `size` points, `scale` pixels to a point; with `anchor`, the page
/// being read is first scrolled to that heading.
pub fn render(app: &App, size: Size, scale: f32, anchor: Option<&str>) -> Result<Picture, String> {
    static FONTS: Once = Once::new();
    FONTS.call_once(|| {
        let mut fonts = iced::advanced::graphics::text::font_system()
            .write()
            .expect("the font system");
        for font in style::FONT_FILES {
            fonts.load_font(Cow::Borrowed(font));
        }
    });
    let window = app.main_window().ok_or("the app has no window")?;
    let mut renderer = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(
        style::SANS,
        Pixels(16.0),
        Some("tiny-skia"),
    ))
    .ok_or("no software renderer in this build")?;
    let redraw = [Event::Window(
        window::Event::RedrawRequested(Instant::now()),
    )];
    let cursor = mouse::Cursor::Unavailable;
    let mut messages = Vec::new();
    let mut ui = UserInterface::build(
        view::view(app, window),
        size,
        Cache::default(),
        &mut renderer,
    );
    let _ = ui.update(
        &redraw,
        cursor,
        &mut renderer,
        &mut clipboard::Null,
        &mut messages,
    );
    if let Some(anchor) = anchor {
        let mut find = wiki::page::find_anchor(anchor);
        ui.operate(&renderer, &mut operation::black_box(&mut find));
        if let Outcome::Some(y) = operation::Operation::finish(&find) {
            let mut scroll = wiki::page::scroll_operation(y);
            ui.operate(&renderer, &mut operation::black_box(&mut scroll));
            let cache = ui.into_cache();
            ui = UserInterface::build(view::view(app, window), size, cache, &mut renderer);
            let _ = ui.update(
                &redraw,
                cursor,
                &mut renderer,
                &mut clipboard::Null,
                &mut messages,
            );
        } else {
            return Err(format!("the page has no heading '{anchor}'"));
        }
    }
    if app.ring.is_some() {
        // As after Tab: what the ring is on is brought into sight.
        let mut find = crate::keys::find_ring();
        ui.operate(&renderer, &mut operation::black_box(&mut find));
        if let Outcome::Some((part, y)) = operation::Operation::finish(&find) {
            let to = operation::scrollable::AbsoluteOffset {
                x: None,
                y: Some(y),
            };
            let mut scroll = operation::scrollable::scroll_to::<()>(part, to);
            ui.operate(&renderer, &mut operation::black_box(&mut scroll));
        }
    }
    let theme = app.theme(window);
    let look = app.style(&theme);
    ui.draw(
        &mut renderer,
        &theme,
        &Style {
            text_color: look.text_color,
        },
        cursor,
    );
    let (width, height) = (
        (size.width * scale).round() as u32,
        (size.height * scale).round() as u32,
    );
    let rgba = renderer.screenshot(Size::new(width, height), scale, look.background_color);
    Ok(Picture {
        width,
        height,
        rgba,
    })
}
