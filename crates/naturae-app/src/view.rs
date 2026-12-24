//! The window's frame: the title, the sidebar and the shared pieces the
//! screens are made of. Measures in logical pixels come from the mockup's
//! CSS (section "A" of docs/design/mockups/build.py) unless a comment says
//! otherwise.

use iced::border::{Border, Radius};
use iced::gradient::Linear;
use iced::widget::{button, canvas, column, container, row, scrollable, space, text};
use iced::{Alignment, Background, Color, Element, Fill, Length, Padding, Shadow, window};

use crate::app::{App, Message, Screen};
use crate::brand::PRODUCT_NAME;
use crate::chart::Tracked;
use crate::icons::{Icon, icon};
use crate::mark::mark;
use crate::style::{AVATAR_FROM, AVATAR_TO, Mode, SANS_MEDIUM, SERIF, Tokens};
use crate::text as words;
use crate::wiki::{Group, Place};

pub type El<'a> = Element<'a, Message>;

/// Side of the brand mark in the sidebar, in logical pixels.
const SIDEBAR_MARK: f32 = 26.0;

pub fn view(app: &App, window: window::Id) -> El<'_> {
    let t = app.mode.tokens();
    if app.mark_sheet {
        return mark_sheet(app);
    }
    if app.is_panel(window) {
        crate::keys::begin(true, app.panel_ring);
        return crate::screens::panel::view(app, t);
    }
    crate::keys::begin(false, app.ring);

    let title = container(
        text(if app.model.demo {
            format!("{PRODUCT_NAME} · test site on this computer")
        } else {
            PRODUCT_NAME.to_string()
        })
        .size(13)
        .font(SANS_MEDIUM)
        .color(t.muted),
    )
    .center_x(Fill)
    .center_y(44);

    // Reading, or computing. While this computer is not connected, the
    // computing screens are the first run: there is no account, no
    // campaign and no star to show yet.
    let main: El<'_> = match (app.group(), &app.model.connecting) {
        (Group::Read, _) => crate::wiki::view::view(app, t),
        (Group::Compute, Some(connecting)) => crate::screens::first_run::view(app, connecting, t),
        (Group::Compute, None) => match app.screen {
            Screen::Now => crate::screens::now::view(app, t),
            Screen::Stars => crate::screens::stars::view(app, t),
            Screen::Signals => crate::screens::signals::view(app, t),
            Screen::Computer => crate::screens::computer::view(app, t),
        },
    };
    let body: El<'_> = row![
        sidebar(app, t),
        container(space())
            .width(1)
            .height(Fill)
            .style(move |_| fill(t.rule)),
        main,
    ]
    .height(Fill)
    .into();

    // Closed where no icon can be shown: the window asks first (D23).
    let asking = app
        .leaving()
        .then(|| crate::screens::panel::leaving(app.has_tray(), t));
    container(column![title].push(asking).push(body))
        .width(Fill)
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(t.bg.into()),
            text_color: Some(t.text),
            ..container::Style::default()
        })
        .into()
}

// ---------------------------------------------------------------- sidebar

fn sidebar<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let brand = row![
        mark(SIDEBAR_MARK, t.strong, app.mark_clock),
        text(PRODUCT_NAME).font(SERIF).size(21).color(t.strong)
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    // One entry of the side bar: its icon, its name, and a word at the
    // right when there is one (the state of the work, beside "Now").
    let entry = |name: &'static str,
                 glyph: Icon,
                 on: bool,
                 message: Message,
                 word: Option<(&'static str, Color)>|
     -> El<'a> {
        let mut line = row![
            icon(glyph, 16.0, if on { t.accent } else { t.faint }),
            text(name)
                .size(14.5)
                .line_height(1.2)
                .color(if on { t.strong } else { t.soft }),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if let Some((word, colour)) = word {
            line = line
                .push(space().width(Fill))
                .push(text(word).size(11.5).color(colour));
        }
        // Seven entries and the campaign must fit the side bar of the
        // usual window: each is lower than the four of before were.
        crate::keys::focusable(
            message.clone(),
            10.0,
            t,
            button(line)
                .width(Fill)
                .padding([5, 10])
                .on_press(message)
                .style(move |_, status| button::Style {
                    background: (on || matches!(status, button::Status::Hovered))
                        .then(|| Background::from(if on { t.pill } else { half(t.pill) })),
                    text_color: t.strong,
                    border: rounded(10.0),
                    ..button::Style::default()
                }),
        )
    };
    // The name of a group, above its entries.
    let group_name = |name: &'static str| -> El<'a> {
        container(eyebrow(name, t.faint))
            .padding(Padding {
                top: 0.0,
                right: 12.0,
                bottom: 3.0,
                left: 12.0,
            })
            .into()
    };

    let reading = app.group() == Group::Read;
    let here = app.reading.history.entry();
    let read = column![group_name(words::GROUP_READ)]
        .extend(Place::LISTED.iter().map(|place| {
            let glyph = match place {
                Place::Search => Icon::Search,
                Place::Saved => Icon::Saved,
                _ => Icon::Home,
            };
            entry(
                words::place(place),
                glyph,
                reading && here.as_ref() == Some(place),
                Message::Read(crate::wiki::Msg::Go(place.clone())),
                None,
            )
        }))
        .spacing(1);
    let compute = column![group_name(words::GROUP_COMPUTE)]
        .extend(Screen::ALL.iter().map(|&screen| {
            let glyph = match screen {
                Screen::Now => Icon::Now,
                Screen::Stars => Icon::Stars,
                Screen::Signals => Icon::Signals,
                Screen::Computer => Icon::Computer,
            };
            // The state of the work, seen from every screen.
            let word = (screen == Screen::Now && app.model.connecting.is_none())
                .then(|| words::side_status(&app.model.status))
                .flatten()
                .map(|w| (w, if w == "working" { t.live } else { t.faint }));
            entry(
                screen.name(),
                glyph,
                !reading && screen == app.screen,
                Message::Nav(screen),
                word,
            )
        }))
        .spacing(1);

    let mut top = column![brand, column![read, compute].spacing(10)].spacing(14);
    // The contents of the page being read: a click scrolls to a heading.
    if reading
        && let Place::Page(id) = app.reading.history.current()
        && let Some(doc) = app.reading.reader.doc(id)
        && let Some(contents) = crate::wiki::page::contents_list(doc, t)
    {
        top = top.push(contents);
    }
    // The campaign belongs to computing, once this computer is connected.
    if !reading && app.model.connecting.is_none() {
        top = top.push(campaign_card(app, t));
    }
    if app.model.demo {
        top = top.push(demo_badge(t));
    }

    container(
        column![
            // In a short window the top part scrolls (a thin bar shows
            // it); the palette switch and the account stay in place.
            scrollable(top)
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new()
                        .width(3)
                        .scroller_width(3)
                        .margin(0),
                ))
                .style(move |_, _| {
                    let rail = scrollable::Rail {
                        background: None,
                        border: Border::default(),
                        scroller: scrollable::Scroller {
                            background: t.border.into(),
                            border: rounded(2.0),
                        },
                    };
                    scrollable::Style {
                        container: container::Style::default(),
                        vertical_rail: rail,
                        horizontal_rail: rail,
                        gap: None,
                        auto_scroll: scrollable::AutoScroll {
                            background: t.card.into(),
                            border: Border::default(),
                            shadow: Shadow::default(),
                            icon: t.faint,
                        },
                    }
                })
                .id(crate::keys::SIDE)
                .height(Fill),
            space().height(14),
            row![account(app, t), mode_switch(app.mode, t)].align_y(Alignment::Center),
        ]
        .height(Fill),
    )
    .width(249)
    .height(Fill)
    .padding(Padding {
        top: 14.0,
        right: 22.0,
        bottom: 22.0,
        left: 22.0,
    })
    .into()
}

/// The campaign of the star on screen (or in hand), from the task and the
/// account's counts.
fn campaign_card<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let model = &app.model;
    let mut body = column![eyebrow("Campaign", t.faint), space().height(6)];
    match model.campaign() {
        Some((name, progress)) => {
            let title = progress.map_or(name.clone(), |p| p.title.clone());
            body = body.push(text(title).size(14).line_height(1.3).color(t.strong));
            if let Some(p) = progress {
                let (line, _) = words::campaign_progress(p);
                body = body
                    .push(space().height(9))
                    .push(progress_bar(p.done, p.tasks, t))
                    .push(space().height(6))
                    .push(text(line).size(12.5).color(t.soft));
            }
        }
        None => {
            let line = if model.me.is_some() {
                "No campaign is open right now.".to_string()
            } else {
                format!("Shown once {} answers.", words::site(model.demo))
            };
            body = body.push(text(line).size(14.5).color(t.strong));
        }
    }
    body = body.push(space().height(4)).push(
        text(words::campaign_kind(model.experimental()))
            .size(11.5)
            .line_height(1.35)
            .color(t.faint),
    );
    container(body)
        .padding([12, 14])
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(half(t.pill).into()),
            border: rounded(12.0),
            ..container::Style::default()
        })
        .into()
}

/// A thin bar: `done` of `total`, in the accent colour.
fn progress_bar<'a>(done: u64, total: u64, t: &'static Tokens) -> El<'a> {
    let share = if total == 0 {
        0.0
    } else {
        (done as f32 / total as f32).clamp(0.0, 1.0)
    };
    let filled = (share * 1000.0).round() as u16;
    let bar = |portion: u16, colour: Color| -> El<'a> {
        container(space())
            .width(Length::FillPortion(portion))
            .height(4)
            .style(move |_| container::Style {
                background: Some(colour.into()),
                border: rounded(2.0),
                ..container::Style::default()
            })
            .into()
    };
    let mut line = row![];
    if filled > 0 {
        line = line.push(bar(filled, t.accent));
    }
    if filled < 1000 {
        line = line.push(bar(1000 - filled, t.border));
    }
    container(line.spacing(0))
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(t.border.into()),
            border: rounded(2.0),
            ..container::Style::default()
        })
        .into()
}

/// Says plainly that this window works against a test site.
fn demo_badge<'a>(t: &'static Tokens) -> El<'a> {
    container(
        column![
            eyebrow("Test site", t.accent),
            space().height(4),
            note(
                "A site and a bucket on this computer, never naturae.wiki.",
                t
            ),
        ]
        .width(Fill),
    )
    .padding([10, 14])
    .width(Fill)
    .style(move |_| container::Style {
        border: Border {
            color: Color { a: 0.5, ..t.accent },
            width: 1.0,
            radius: Radius::from(12.0),
        },
        ..container::Style::default()
    })
    .into()
}

/// The account and this computer, from `me`; the initial in a circle.
fn account<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let model = &app.model;
    let name = model
        .me
        .as_ref()
        .map(|me| me.account.name.clone())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| "Your account".into());
    let initial: String = name
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    let avatar = container(text(initial).size(14).font(SANS_MEDIUM).color(Color::WHITE))
        .center(30)
        .style(|_| container::Style {
            background: Some(
                Linear::new(std::f32::consts::FRAC_PI_4 * 3.0)
                    .add_stop(0.0, AVATAR_FROM)
                    .add_stop(1.0, AVATAR_TO)
                    .into(),
            ),
            border: rounded(15.0),
            ..container::Style::default()
        });
    row![
        avatar,
        column![
            text(name).size(13.5).color(t.strong),
            text(words::link_line(model)).size(12).color(t.faint),
        ]
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .width(Fill)
    .into()
}

/// Only the brand mark, at several sizes in both palettes, to check it.
/// The smallest is the sidebar size seen on a screen with one pixel per point.
/// The marks sit on whole points, so frames can be compared pixel for pixel.
fn mark_sheet(app: &App) -> El<'_> {
    let half = |mode: Mode| {
        let t = mode.tokens();
        let sizes = [SIDEBAR_MARK / 2.0, SIDEBAR_MARK, 64.0, 160.0];
        container(row(sizes.map(|size| mark(size, t.strong, app.mark_clock))).spacing(40))
            .padding(40)
            .width(Fill)
            .height(Fill)
            .style(move |_| fill(t.bg))
    };
    column![half(Mode::Night), half(Mode::Day)].into()
}

/// Night / Day switch at the foot of the sidebar.
fn mode_switch<'a>(mode: Mode, t: &'static Tokens) -> El<'a> {
    // One button: the moon in the night palette, the sun in the day one;
    // a press changes to the other.
    let (glyph, other) = match mode {
        Mode::Night => (Icon::Moon, Mode::Day),
        Mode::Day => (Icon::Sun, Mode::Night),
    };
    let switch = button(icon(glyph, 17.0, t.soft))
        .padding(7)
        .on_press(Message::SetMode(other))
        .style(move |_, status| button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then(|| Background::from(t.pill)),
            text_color: t.strong,
            border: rounded(999.0),
            ..button::Style::default()
        });
    crate::keys::focusable(Message::SetMode(other), 999.0, t, switch)
}

// ---------------------------------------------------------------- pieces

/// The way back from a nested page, at its top left: an arrow and the
/// name of where it goes, the same on every such page.
pub fn back_link<'a>(to: String, message: Message, t: &'static Tokens) -> El<'a> {
    let link = button(
        row![
            icon(Icon::Back, 15.0, t.soft),
            text(to).size(13).color(t.soft)
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([4, 8])
    .on_press(message.clone())
    .style(move |_, status| button::Style {
        background: matches!(status, button::Status::Hovered | button::Status::Pressed)
            .then(|| Background::from(t.pill)),
        text_color: t.strong,
        border: rounded(8.0),
        ..button::Style::default()
    });
    // Flush with the page's left edge: the padding is the hover's room.
    container(crate::keys::focusable(message, 8.0, t, link))
        .padding(Padding {
            left: 0.0,
            ..Padding::ZERO
        })
        .into()
}

pub fn card<'a>(
    t: &'static Tokens,
    content: impl Into<El<'a>>,
) -> container::Container<'a, Message> {
    container(content).style(move |_| container::Style {
        background: Some(t.card.into()),
        border: Border {
            color: t.border,
            width: 1.0,
            radius: Radius::from(16.0),
        },
        shadow: Shadow::default(),
        ..container::Style::default()
    })
}

pub fn note<'a>(s: impl text::IntoFragment<'a>, t: &'static Tokens) -> El<'a> {
    text(s).size(12.5).line_height(1.45).color(t.faint).into()
}

/// Small upper-case label with letter spacing, on one line.
pub fn eyebrow<'a>(label: &str, color: Color) -> El<'a> {
    let tracked = Tracked {
        text: label.to_uppercase(),
        size: 11.0,
        color,
    };
    let (w, h) = (tracked.width(), tracked.height());
    canvas(tracked)
        .width(Length::Fixed(w))
        .height(Length::Fixed(h))
        .into()
}

/// The same label, wrapping between words when the card is narrow.
pub fn eyebrow_wrapping<'a>(label: &str, color: Color) -> El<'a> {
    let space_width = 11.0 * (0.6 + 0.14);
    row(label.split(' ').map(|w| eyebrow(w, color)))
        .spacing(space_width)
        .wrap()
        .vertical_spacing(0)
        .into()
}

/// A round dot with an optional soft ring around it (CSS box-shadow ring).
pub fn ring_dot<'a>(size: f32, ring: f32, dot: Color, ring_color: Color) -> El<'a> {
    let outer = size + 2.0 * ring;
    container(
        container(space())
            .width(size)
            .height(size)
            .style(move |_| container::Style {
                background: Some(dot.into()),
                border: rounded(size / 2.0),
                ..container::Style::default()
            }),
    )
    .center(outer)
    .style(move |_| container::Style {
        background: Some(ring_color.into()),
        border: rounded(outer / 2.0),
        ..container::Style::default()
    })
    .into()
}

pub fn rounded(r: f32) -> Border {
    Border {
        radius: Radius::from(r),
        ..Border::default()
    }
}

pub fn fill(c: Color) -> container::Style {
    container::Style {
        background: Some(c.into()),
        ..container::Style::default()
    }
}

pub fn half(c: Color) -> Color {
    Color { a: c.a * 0.6, ..c }
}
