//! The window layout. Measures in logical pixels come from the mockup's CSS
//! (section "A" of build.py) unless a comment says otherwise.

use iced::border::{Border, Radius};
use iced::gradient::Linear;
use iced::widget::{button, canvas, column, container, rich_text, row, space, span, text};
use iced::{Alignment, Background, Color, Element, Fill, FillPortion, Length, Padding, Shadow};

use crate::chart::{FoldChart, LightChart, Tracked};
use crate::data::{PERIOD_DAYS, thousands};
use crate::mark::mark;
use crate::style::{
    AVATAR_FROM, AVATAR_TO, LIVE, LIVE_RING, Mode, NOW_RING, SANS_MEDIUM, SERIF, Tokens,
};
use crate::{App, Message};

type El<'a> = Element<'a, Message>;

/// Side of the brand mark in the sidebar, in logical pixels.
const SIDEBAR_MARK: f32 = 26.0;

pub fn view(app: &App) -> El<'_> {
    let t = app.mode.tokens();
    if app.mark_sheet {
        return mark_sheet(app);
    }

    let title = container(text("Naturae").size(13).font(SANS_MEDIUM).color(t.muted))
        .center_x(Fill)
        .center_y(44);

    let body = row![
        sidebar(app, t),
        container(space())
            .width(1)
            .height(Fill)
            .style(move |_| fill(t.rule)),
        main_area(app, t),
    ]
    .height(Fill);

    container(column![title, body])
        .width(Fill)
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(t.bg.into()),
            text_color: Some(t.text),
            ..container::Style::default()
        })
        .into()
}

pub fn theme(app: &App) -> iced::Theme {
    match app.mode {
        Mode::Night => iced::Theme::Dark,
        Mode::Day => iced::Theme::Light,
    }
}

// ---------------------------------------------------------------- sidebar

fn sidebar<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let brand = row![
        mark(SIDEBAR_MARK, t.strong, app.mark_clock),
        text("Naturae").font(SERIF).size(21).color(t.strong)
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let items = ["Tonight", "My stars", "Signals", "This computer"];
    let nav = column(items.iter().enumerate().map(|(i, name)| {
        let on = i == app.nav;
        button(
            text(*name)
                .size(14.5)
                .color(if on { t.strong } else { t.soft }),
        )
        .width(Fill)
        .padding([9, 12])
        .on_press(Message::Nav(i))
        .style(move |_, status| button::Style {
            background: (on || matches!(status, button::Status::Hovered))
                .then(|| Background::from(if on { t.pill } else { half(t.pill) })),
            text_color: t.strong,
            border: rounded(10.0),
            ..button::Style::default()
        })
        .into()
    }))
    .spacing(2);

    let campaign = card(
        t,
        column![
            eyebrow("Campaign", t.faint),
            space().height(6),
            text("Known planets, test 1").size(14.5).color(t.strong),
            space().height(4),
            note("Experimental. A signal here is not a planet.", t),
        ],
    )
    .padding([14, 16])
    .width(Fill);

    let account = row![
        container(space())
            .width(30)
            .height(30)
            .style(|_| container::Style {
                background: Some(
                    Linear::new(std::f32::consts::FRAC_PI_4 * 3.0)
                        .add_stop(0.0, AVATAR_FROM)
                        .add_stop(1.0, AVATAR_TO)
                        .into()
                ),
                border: rounded(15.0),
                ..container::Style::default()
            }),
        column![
            text("Your account").size(13.5).color(t.strong),
            text("MacBook · connected").size(12).color(t.faint),
        ]
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    container(
        column![
            column![brand, nav, campaign].spacing(26),
            space().height(Fill),
            mode_switch(app.mode, t),
            space().height(18),
            account,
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
    let option = |label: &'static str, this: Mode| {
        let on = mode == this;
        button(
            text(label)
                .size(12.5)
                .color(if on { t.strong } else { t.faint }),
        )
        .padding([4, 12])
        .on_press(Message::SetMode(this))
        .style(move |_, _| button::Style {
            background: on.then(|| Background::from(t.pill)),
            text_color: t.strong,
            border: rounded(999.0),
            ..button::Style::default()
        })
    };
    container(row![option("Night", Mode::Night), option("Day", Mode::Day)].spacing(2))
        .padding(3)
        .style(move |_| container::Style {
            border: Border {
                color: t.border,
                width: 1.0,
                radius: Radius::from(999.0),
            },
            ..container::Style::default()
        })
        .into()
}

// ---------------------------------------------------------------- main area

fn main_area<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let heading: text::Rich<'_, (), Message> = rich_text![
        span("π Mensae "),
        span("·").color(t.accent),
        span(" TIC 261136679"),
    ]
    .font(SERIF)
    .size(40)
    // The mockup's box is 44 px (1.1). The static Newsreader cut sits lower
    // in its box than the browser's variable font, so the box is made 10 px
    // shorter here and the 10 px go into the gap below.
    .line_height(iced::Pixels(34.0))
    .color(t.strong);

    let subtitle = text(format!(
        "TESS sector 1 · {} measurements over {:.1} days",
        thousands(app.curve.measurements),
        app.curve.span_days
    ))
    .size(15)
    .color(t.soft);

    let (status, dot, ring) = if app.working {
        ("Working", LIVE, LIVE_RING)
    } else {
        ("Paused", t.faint, Color::TRANSPARENT)
    };
    let live = row![
        ring_dot(8.0, 4.0, dot, ring),
        text(status).size(13).color(t.soft)
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    let pause = button(
        text(if app.working { "Pause" } else { "Resume" })
            .size(14)
            .font(SANS_MEDIUM)
            .color(t.strong),
    )
    .padding([9, 18])
    .on_press(Message::TogglePause)
    .style(move |_, status| button::Style {
        background: matches!(status, button::Status::Hovered | button::Status::Pressed)
            .then(|| Background::from(t.pill)),
        text_color: t.strong,
        border: Border {
            color: t.border,
            width: 1.0,
            radius: Radius::from(999.0),
        },
        ..button::Style::default()
    });

    let head = row![
        column![
            eyebrow("Now searching", t.faint),
            heading,
            space().height(16),
            subtitle
        ],
        space().width(Fill),
        row![live, pause].spacing(10).align_y(Alignment::Center),
    ]
    .align_y(Alignment::End);

    column![head, plot_card(app, t), bottom_row(app, t)]
        .spacing(18)
        .padding(Padding {
            top: 10.0,
            right: 34.0,
            bottom: 28.0,
            left: 34.0,
        })
        .width(Fill)
        .height(Fill)
        .into()
}

fn plot_card<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    // Step list: two done, one running, two waiting.
    let step = |name: &'static str, state: u8| -> El<'a> {
        let (dot, color): (El<'a>, Color) = match state {
            0 => (ring_dot(7.0, 0.0, t.blue, Color::TRANSPARENT), t.soft),
            1 => (ring_dot(7.0, 4.0, t.accent, NOW_RING), t.strong),
            _ => (ring_dot(7.0, 0.0, t.border, Color::TRANSPARENT), t.faint),
        };
        row![dot, text(name).size(12.5).color(color)]
            .spacing(if state == 1 { 3 } else { 7 })
            .align_y(Alignment::Center)
            .into()
    };
    let steps = row![
        step("Downloaded", 0),
        step("Cleaned", 0),
        step("Searching periods", 1),
        step("Checking", 2),
        step("Sent", 2),
    ]
    .spacing(18)
    .align_y(Alignment::Center);

    let chart = canvas(LightChart {
        curve: &app.curve,
        tokens: t,
        caches: &app.caches,
        scan: app.scan,
    })
    .width(Fill)
    .height(Fill);
    // The mockup's SVG keeps its aspect ratio and leaves about 6 px above
    // and below; the same space is kept here.
    let chart = container(chart).padding([6, 0]);

    card(
        t,
        column![
            row![
                eyebrow("Brightness of the star", t.faint),
                space().width(Fill),
                steps
            ]
            .align_y(Alignment::Center),
            space().height(6),
            chart,
        ],
    )
    .padding(Padding {
        top: 20.0,
        right: 22.0,
        bottom: 12.0,
        left: 22.0,
    })
    .width(Fill)
    .height(Fill)
    .into()
}

fn bottom_row<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let fold = card(
        t,
        row![
            column![
                eyebrow("Best match", t.faint),
                space().height(6),
                text(format!("{PERIOD_DAYS:.2} days"))
                    .font(SERIF)
                    .size(24)
                    .line_height(1.0)
                    .color(t.strong),
                note("dips line up", t),
            ]
            .width(150),
            canvas(FoldChart {
                curve: &app.curve,
                tokens: t,
                caches: &app.caches
            })
            .width(Fill)
            .height(96),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding(Padding {
        top: 12.0,
        right: 16.0,
        bottom: 8.0,
        left: 16.0,
    })
    .width(FillPortion(308))
    .height(Fill);

    // PLACEHOLDERS: 12, 348 and 100 % are invented numbers from the mockup.
    // Nothing in this prototype counts stars or checks agreement yet.
    row![
        fold,
        stat(t, "Stars tonight", "12", None),
        stat(t, "All time", "348", Some("stars")),
        stat(t, "Agreement", "100", Some("%")),
    ]
    .spacing(14)
    .height(118)
    .into()
}

fn stat<'a>(t: &'static Tokens, label: &str, value: &str, unit: Option<&str>) -> El<'a> {
    let mut number = row![
        text(value.to_string())
            .font(SERIF)
            .size(30)
            .line_height(1.0)
            .color(t.strong)
    ]
    .spacing(6)
    .align_y(Alignment::End);
    if let Some(unit) = unit {
        // Lifted a little so it sits on the number's baseline.
        number = number.push(
            container(text(unit.to_string()).size(13).color(t.faint)).padding(Padding {
                bottom: 4.0,
                ..Padding::ZERO
            }),
        );
    }
    card(
        t,
        column![eyebrow_wrapping(label, t.faint), space().height(6), number],
    )
    .padding([16, 18])
    .width(FillPortion(100))
    .height(Fill)
    .into()
}

// ---------------------------------------------------------------- pieces

fn card<'a>(t: &'static Tokens, content: impl Into<El<'a>>) -> container::Container<'a, Message> {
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

fn note<'a>(s: &'a str, t: &'static Tokens) -> El<'a> {
    text(s).size(12.5).line_height(1.45).color(t.faint).into()
}

/// Small upper-case label with letter spacing, on one line.
fn eyebrow<'a>(label: &str, color: Color) -> El<'a> {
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
fn eyebrow_wrapping<'a>(label: &str, color: Color) -> El<'a> {
    let space_width = 11.0 * (0.6 + 0.14);
    row(label.split(' ').map(|w| eyebrow(w, color)))
        .spacing(space_width)
        .wrap()
        .vertical_spacing(0)
        .into()
}

/// A round dot with an optional soft ring around it (CSS box-shadow ring).
fn ring_dot<'a>(size: f32, ring: f32, dot: Color, ring_color: Color) -> El<'a> {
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

fn rounded(r: f32) -> Border {
    Border {
        radius: Radius::from(r),
        ..Border::default()
    }
}

fn fill(c: Color) -> container::Style {
    container::Style {
        background: Some(c.into()),
        ..container::Style::default()
    }
}

fn half(c: Color) -> Color {
    Color { a: c.a * 0.6, ..c }
}
