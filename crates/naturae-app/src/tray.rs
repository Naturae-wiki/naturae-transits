//! The icon in the menu bar (macOS) or the tray (Windows, Linux): what it
//! shows for each state of the work, its native menu, and where the small
//! panel goes when it is clicked (plan, "Background, menu bar, tray"; D19,
//! D23).
//!
//! # Where the icon is made in iced's start-up
//!
//! Checked on macOS with iced 0.14.0, iced_winit 0.14.1, winit 0.30.13 and
//! tray-icon 0.28.0 (a throwaway program, 2026-12-10):
//!
//! - `boot` runs on the main thread but **before** winit's event loop: at
//!   that point `NSApp` is not running. tray-icon asks for an icon made
//!   on the main thread while the loop runs, so the icon is not made
//!   there.
//! - `update` runs on the main thread with the loop running, for every
//!   message. So `boot` returns `Task::done(Message::Started)`, and the
//!   icon is made when that message arrives, the first the app handles.
//!   The handle is kept in the app's state and only touched from `update`,
//!   so it never leaves the main thread.
//! - The icon's rectangle is not known in the call that makes it
//!   (`TrayIcon::rect` gives a height of zero until the menu bar has laid
//!   it out, one turn of the loop later). It is asked for when the icon
//!   is clicked: `TrayIconEvent::Click` carries it (`rect`, in physical
//!   pixels from the top left of the main screen), with the cursor's
//!   position beside it.
//! - winit 0.30 does not pass macOS's "reopen" (the app launched again,
//!   or its Dock icon clicked) to the program, and it installs its own
//!   application delegate and refuses another. [`crate::platform`] adds
//!   the two methods it lacks to that delegate: reopen, and the question
//!   asked before the app is terminated.
//!
//! On Windows the icon needs the event loop of its thread, which is the
//! same place. On Linux the icon is a StatusNotifierItem served from a
//! thread of its own (tray-icon's `ksni` backend, no GTK). **The Windows
//! and Linux halves of this file were written without those systems and
//! have never been compiled or run.**
//!
//! # What the icon says
//!
//! Never more than the model knows ([`look`]): it pulses only while the
//! loop is working on stars, is still in every other state, and carries a
//! dot when the app cannot go on without the person.

use iced::{Point, Size};

use crate::model::{Model, Status};
use crate::text;

/// The size of the panel under the icon, in logical pixels (mockup C).
pub const PANEL: Size = Size::new(380.0, 430.0);
/// How much taller the panel is the first time the window is closed,
/// when it also says where the app went.
const NOTICE: f32 = 78.0;

/// The panel's size; `notice` for the one that says where the app went.
pub fn panel_size(notice: bool) -> Size {
    Size::new(
        PANEL.width,
        PANEL.height + if notice { NOTICE } else { 0.0 },
    )
}

/// The gap between the icon and the panel, and the least distance of the
/// panel from the side of the screen.
const GAP: f32 = 6.0;
const EDGE: f32 = 8.0;

/// Frames of the pulse in a second: at most four (D19).
pub const PULSE_FPS: u32 = 4;
const _: () = assert!(PULSE_FPS <= 4, "D19: at most four frames a second");
/// Frames in one pulse: two seconds from full to faint and back.
pub const PULSE_FRAMES: u8 = 8;

/// What the icon shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The mark, still: nothing is being searched.
    Still,
    /// The mark, pulsing slowly: stars are being searched.
    Working,
    /// The mark with a dot: the app needs the person.
    Attention,
}

/// The icon of a state. The pulse is for the two states in which this
/// computer is searching: working, and finishing the star in hand before
/// a pause. Starting, waiting for a star, offline, held, paused by the
/// site, paused by the person, by a rule or by a limit: all still, because no star
/// is known to be searched. The dot is for the two states the plan names:
/// an update is needed, or the site no longer knows this computer.
pub fn look(status: &Status) -> Look {
    match status {
        Status::Working | Status::Pausing => Look::Working,
        Status::UpdateNeeded(_) | Status::Disconnected => Look::Attention,
        _ => Look::Still,
    }
}

/// The lines of the native menu that change with the state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lines {
    /// The first line, not to be pressed: the state in a word or two.
    pub status: String,
    /// "Pause", "Resume" or "Try again": what the window's own button
    /// would say, when that button pauses or resumes. `None` when there
    /// is nothing to pause or resume (the line is shown greyed).
    pub toggle: Option<&'static str>,
}

/// The menu's changing lines for the state of `model`.
pub fn lines(model: &Model) -> Lines {
    let status = &model.status;
    Lines {
        status: text::pill(status).to_string(),
        toggle: toggles(status).then(|| text::action(status)).flatten(),
    }
}

/// Whether the button of this state pauses or resumes the work (and is
/// not "Connect again", "Open account page" or "Open This computer",
/// which need the window).
pub fn toggles(status: &Status) -> bool {
    text::action(status).is_some()
        && *status != Status::Disconnected
        && !matches!(status, Status::DailyLimit { .. })
        && !text::opens_account_page(status)
}

/// What the person did on the icon or in its menu.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// The icon was clicked.
    Click(Click),
    /// "Pause" or "Resume" in the menu.
    Toggle,
    /// "Open window".
    Open,
    /// "Quit".
    Quit,
}

/// A click on the icon, as the system tells it: the icon's rectangle and
/// the cursor, in physical pixels from the top left of the main screen.
/// A system that does not know the rectangle gives one of no size.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Click {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub cursor: (f64, f64),
}

/// Where the icon is, in the logical pixels windows are placed in, and
/// the screen it is on, where known (its left and right sides).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub screen: Option<(f32, f32)>,
}

impl Click {
    /// The icon's place for a screen of `scale` physical pixels a point;
    /// the cursor's when the system gave no rectangle.
    pub fn spot(&self, scale: f64, screen: Option<(f32, f32)>) -> Spot {
        let scale = if scale > 0.0 { scale } else { 1.0 };
        let known = self.width > 0.0 && self.height > 0.0;
        let (x, y) = if known { (self.x, self.y) } else { self.cursor };
        Spot {
            x: (x / scale) as f32,
            y: (y / scale) as f32,
            width: if known {
                (self.width / scale) as f32
            } else {
                0.0
            },
            height: if known {
                (self.height / scale) as f32
            } else {
                0.0
            },
            screen,
        }
    }
}

/// The top left corner of a panel of size `panel` for an icon at `spot`:
/// centred on the icon, under it when the icon is in the upper part of
/// the screen (a menu bar) and above it otherwise (a taskbar at the
/// bottom), and never past the sides of the screen where they are known.
pub fn place(spot: Spot, panel: Size) -> Point {
    let centre = spot.x + spot.width / 2.0;
    let mut x = centre - panel.width / 2.0;
    if let Some((left, right)) = spot.screen {
        x = x.min(right - panel.width - EDGE).max(left + EDGE);
    }
    let below = spot.y + spot.height + GAP;
    let above = spot.y - panel.height - GAP;
    // A taskbar at the bottom leaves room for the panel above the icon; a
    // menu bar at the top does not.
    let y = if above >= EDGE { above } else { below };
    Point::new(x, y)
}

/// One picture of the icon: `width` by `height` pixels of red, green,
/// blue and opacity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The mark for the menu bar, 36 pixels (18 points on a dense screen):
/// black with an opacity, which macOS draws in the menu bar's own colour.
const TEMPLATE: &[u8] = include_bytes!("../assets/icon/tray-template@2x.png");

/// The faintest the pulse gets, as a share of the mark's own opacity.
const FAINTEST: f32 = 0.35;

/// The mark as it is in the file.
pub fn template() -> Picture {
    let mut reader = png::Decoder::new(std::io::Cursor::new(TEMPLATE))
        .read_info()
        .expect("the icon in the program is a PNG");
    let mut rgba = vec![0; reader.output_buffer_size().expect("a small picture")];
    let info = reader.next_frame(&mut rgba).expect("the icon decodes");
    assert_eq!(
        (info.color_type, info.bit_depth),
        (png::ColorType::Rgba, png::BitDepth::Eight),
        "the icon is kept as 8-bit RGBA"
    );
    rgba.truncate(info.buffer_size());
    Picture {
        width: info.width,
        height: info.height,
        rgba,
    }
}

/// How opaque the mark is at `step` of the pulse: full at step 0, faintest
/// half way, and back.
pub fn pulse(step: u8) -> f32 {
    let turn = f32::from(step % PULSE_FRAMES) / f32::from(PULSE_FRAMES);
    let wave = (1.0 + (turn * std::f32::consts::TAU).cos()) / 2.0;
    FAINTEST + (1.0 - FAINTEST) * wave
}

/// The icon for `look`; `step` counts the frames of the pulse and matters
/// only while working. Nothing moves: the pulse is a change of opacity,
/// which is also what Reduce Motion asks of the mark (D19).
pub fn picture(look: Look, step: u8) -> Picture {
    let mut picture = template();
    match look {
        Look::Still => {}
        Look::Working => {
            let share = pulse(step);
            for pixel in picture.rgba.as_chunks_mut::<4>().0 {
                // Rounded up: what the mark shows faintly is never lost.
                pixel[3] = (f32::from(pixel[3]) * share).ceil() as u8;
            }
        }
        Look::Attention => badge(&mut picture),
    }
    // Only macOS colours a black picture itself. Elsewhere the mark is
    // made light, for the dark bars that are usual there.
    if !cfg!(target_os = "macos") {
        for pixel in picture.rgba.as_chunks_mut::<4>().0 {
            pixel[..3].copy_from_slice(&[232, 236, 244]);
        }
    }
    picture
}

/// A full dot in the lower right corner, with a clear ring around it so
/// it stands apart from the mark.
fn badge(picture: &mut Picture) {
    let (w, h) = (picture.width as f32, picture.height as f32);
    let radius = w * 0.17;
    let (cx, cy) = (w - radius - 0.5, h - radius - 0.5);
    let ring = radius + w * 0.07;
    for (i, pixel) in picture.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (i as u32 % picture.width) as f32 + 0.5;
        let y = (i as u32 / picture.width) as f32 + 0.5;
        let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
        if d <= radius {
            pixel.copy_from_slice(&[0, 0, 0, 255]);
        } else if d <= ring {
            pixel[3] = 0;
        }
    }
}

/// Whether a panel can be put under the icon. Wayland does not let a
/// program place its own windows: there a click opens the main window.
pub fn can_place_panel() -> bool {
    !(cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some())
}

pub use native::{Handle, create};

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
mod native {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    use super::{Click, Event, Lines, Look, Spot, picture};
    use crate::brand::PRODUCT_NAME;
    use crate::platform::background::{Wake, send};

    const TOGGLE: &str = "toggle";
    const OPEN: &str = "open";
    const QUIT: &str = "quit";

    /// The icon and its menu. Made, changed and dropped on the main
    /// thread only (it is kept in the app's state).
    pub struct Handle {
        icon: TrayIcon,
        status: MenuItem,
        toggle: MenuItem,
        shown: Option<(Look, u8)>,
        lines: Option<Lines>,
    }

    fn icon_of(look: Look, step: u8) -> Option<tray_icon::Icon> {
        let p = picture(look, step);
        tray_icon::Icon::from_rgba(p.rgba, p.width, p.height).ok()
    }

    /// Whether something on this system shows tray icons. Only Linux can
    /// lack it (GNOME without an extension, D23): the session bus is
    /// asked who owns the tray's name. No answer counts as no tray, so
    /// the person is asked rather than left with an app they cannot see.
    fn host_present() -> bool {
        if !cfg!(target_os = "linux") {
            return true;
        }
        // Linux only: `gdbus` has no fixed place, so it is looked up in
        // `PATH`. Its answer only chooses between an icon and a question.
        std::process::Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.DBus",
                "--object-path",
                "/org/freedesktop/DBus",
                "--method",
                "org.freedesktop.DBus.NameHasOwner",
                "org.kde.StatusNotifierWatcher",
            ])
            .output()
            .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains("true"))
    }

    /// Makes the icon. Call it from `update`, never from `boot` (see the
    /// top of this file).
    pub fn create() -> Result<Handle, String> {
        if !host_present() {
            return Err("nothing on this system shows tray icons".into());
        }
        let status = MenuItem::new("", false, None);
        let toggle = MenuItem::with_id(TOGGLE, "Pause", false, None);
        let open = MenuItem::with_id(OPEN, "Open window", true, None);
        let quit = MenuItem::with_id(QUIT, format!("Quit {PRODUCT_NAME}"), true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &status,
            &PredefinedMenuItem::separator(),
            &toggle,
            &open,
            &PredefinedMenuItem::separator(),
            &quit,
        ])
        .map_err(|e| e.to_string())?;

        let chosen: std::sync::Arc<dyn Fn(MenuEvent) + Send + Sync> =
            std::sync::Arc::new(|event: MenuEvent| {
                let event = match event.id.as_ref() {
                    TOGGLE => Event::Toggle,
                    OPEN => Event::Open,
                    QUIT => Event::Quit,
                    _ => return,
                };
                send(Wake::Tray(event));
            });
        MenuEvent::set_event_handler(Some(chosen));
        TrayIconEvent::set_event_handler(Some(|event: TrayIconEvent| {
            // A left click, when the button comes up: the panel. The
            // right click is the menu, which the system shows itself.
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                position,
                ..
            } = event
            {
                send(Wake::Tray(Event::Click(Click {
                    x: rect.position.x,
                    y: rect.position.y,
                    width: f64::from(rect.size.width),
                    height: f64::from(rect.size.height),
                    cursor: (position.x, position.y),
                })));
            }
        }));

        let builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(PRODUCT_NAME);
        let icon = icon_of(Look::Still, 0).ok_or("the icon could not be drawn")?;
        #[cfg(target_os = "macos")]
        let builder = builder.with_icon_templated(icon);
        #[cfg(not(target_os = "macos"))]
        let builder = builder.with_icon(icon);
        let icon = builder.build().map_err(|e| e.to_string())?;
        Ok(Handle {
            icon,
            status,
            toggle,
            shown: Some((Look::Still, 0)),
            lines: None,
        })
    }

    impl Handle {
        /// Shows `look` at `step` of the pulse, and the menu's lines.
        /// Nothing is asked of the system when nothing changed.
        pub fn show(&mut self, look: Look, step: u8, lines: &Lines) {
            let step = if look == Look::Working { step } else { 0 };
            if self.shown != Some((look, step)) {
                self.shown = Some((look, step));
                let icon = icon_of(look, step);
                #[cfg(target_os = "macos")]
                let _ = self.icon.set_icon_templated(icon);
                #[cfg(not(target_os = "macos"))]
                let _ = self.icon.set_icon(icon);
            }
            if self.lines.as_ref() != Some(lines) {
                self.status.set_text(&lines.status);
                self.toggle.set_text(lines.toggle.unwrap_or("Pause"));
                self.toggle.set_enabled(lines.toggle.is_some());
                let _ = self
                    .icon
                    .set_tooltip(Some(format!("{PRODUCT_NAME}: {}", lines.status)));
                self.lines = Some(lines.clone());
            }
        }

        /// The icon's rectangle as the system gives it now; none before
        /// the bar has laid it out, or where the system does not say.
        pub fn where_now(&self) -> Option<Click> {
            let rect = self.icon.rect()?;
            Some(Click {
                x: rect.position.x,
                y: rect.position.y,
                width: f64::from(rect.size.width),
                height: f64::from(rect.size.height),
                cursor: (rect.position.x, rect.position.y),
            })
            .filter(|click| click.width > 0.0 && click.height > 0.0)
        }

        /// Where the icon is, in the pixels windows are placed in: for a
        /// click, or as the system gives it now.
        pub fn spot(&self, click: Option<&Click>) -> Option<Spot> {
            let click = click.copied().or_else(|| self.where_now())?;
            #[cfg(target_os = "macos")]
            let (scale, screen) = self
                .icon
                .ns_status_item()
                .and_then(|item| crate::platform::background::status_item_screen((*item).as_ref()))
                .map_or((1.0, None), |(scale, sides)| (scale, Some(sides)));
            #[cfg(not(target_os = "macos"))]
            let (scale, screen) = (crate::platform::background::screen_scale(), None);
            Some(click.spot(scale, screen))
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod native {
    use super::{Click, Lines, Look, Spot};

    pub struct Handle;

    pub fn create() -> Result<Handle, String> {
        Err("this system has no tray this app knows".into())
    }

    impl Handle {
        pub fn show(&mut self, _: Look, _: u8, _: &Lines) {}

        pub fn where_now(&self) -> Option<Click> {
            None
        }

        pub fn spot(&self, click: Option<&Click>) -> Option<Spot> {
            click.map(|click| click.spot(1.0, None))
        }
    }
}
