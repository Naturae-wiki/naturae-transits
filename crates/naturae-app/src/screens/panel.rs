//! The small panel under the menu-bar or tray icon (mockup C; plan,
//! "Menu-bar panel"). The state in a word; the star in hand, or the last
//! one searched; a small chart of the last finished star; three counts;
//! the sentence that goes with every star; Pause or Resume, "Open
//! window", Quit. Nothing else.
//!
//! Every line says no more than the model knows: the heading names the
//! step the star in hand is at ("Now downloading", "Now searching", "Now
//! sending"), the chart is always of a finished star and says which when
//! another one is in hand, a count that is not known is a dash, and each
//! count says whose it is.

use iced::border::{Border, Radius};
use iced::widget::{button, column, container, row, space, text};
use iced::{Alignment, Background, Fill, FillPortion, Padding};

use crate::app::{App, Message};
use crate::brand::PRODUCT_NAME;
use crate::mark::mark;
use crate::model::{Count, Model, Status, Step};
use crate::screens::now;
use crate::style::{SANS_MEDIUM, SERIF, Tokens};
use crate::text as words;
use crate::tray;
use crate::view::{El, card, eyebrow, fill};

/// The corners of the panel.
const RADIUS: f32 = 18.0;

/// What the app keeps saying after its window was closed the first time.
pub const NOTICE: &str = "Naturae keeps working in the menu bar. Quit from there.";
/// The same, where the icon is in a tray.
pub const NOTICE_TRAY: &str = "Naturae keeps working in the tray. Quit from there.";

/// The heading: what is said above the star's name, and the name.
pub fn heading(model: &Model) -> (String, String) {
    // A star in hand is named only while the loop that holds it runs.
    let in_hand = model
        .strip()
        .filter(|_| matches!(model.status, Status::Working | Status::Pausing));
    match (in_hand, model.shown()) {
        (Some(star), _) => (
            match star.step {
                Step::Download => "Now downloading",
                Step::Search => "Now searching",
                Step::Send => "Now sending",
            }
            .into(),
            format!("TIC {}", star.tic),
        ),
        (None, Some(star)) => ("Last searched".into(), format!("TIC {}", star.tic)),
        (None, None) => ("Since the app opened".into(), "No star searched yet".into()),
    }
}

/// The line over the chart when the chart is not of the star in the
/// heading: the chart is always of the last star searched to the end.
pub fn chart_caption(model: &Model) -> Option<String> {
    let shown = model.shown()?;
    let (_, name) = heading(model);
    (name != format!("TIC {}", shown.tic)).then(|| format!("Last searched: TIC {}", shown.tic))
}

pub fn view<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let model = &app.model;
    let dot = match model.status {
        Status::Working => t.live,
        Status::Paused
        | Status::Rule(_)
        | Status::DailyLimit { .. }
        | Status::WaitingForStar { .. }
        | Status::Offline { .. }
        | Status::SlowedDown { .. }
        | Status::Held { .. }
        | Status::ComputeOff => t.faint,
        _ => t.accent,
    };
    let head = row![
        mark(22.0, t.strong, app.mark_clock),
        text(if model.demo {
            format!("{PRODUCT_NAME} · test site")
        } else {
            PRODUCT_NAME.to_string()
        })
        .font(SERIF)
        .size(18)
        .color(t.strong),
        space().width(Fill),
        container(space())
            .width(8)
            .height(8)
            .style(move |_| container::Style {
                background: Some(dot.into()),
                border: Border {
                    radius: Radius::from(4.0),
                    ..Border::default()
                },
                ..container::Style::default()
            }),
        text(words::pill(&model.status)).size(13).color(t.soft),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let (over, name) = heading(model);
    let mut body = column![head].spacing(0);
    if app.panel_notice() {
        let notice = if cfg!(target_os = "macos") {
            NOTICE
        } else {
            NOTICE_TRAY
        };
        body = body.push(space().height(12)).push(
            card(t, text(notice).size(13).line_height(1.4).color(t.strong))
                .padding([10, 12])
                .width(Fill),
        );
    }
    body = body
        .push(space().height(16))
        .push(eyebrow(&over, t.faint))
        .push(space().height(6))
        .push(
            text(name)
                .font(SERIF)
                .size(24)
                .line_height(iced::Pixels(26.0))
                .color(t.strong),
        )
        .push(space().height(12));

    // The chart of the last star searched to the end, if there is one.
    let chart: El<'a> = match model.shown() {
        Some(star) => {
            let chart = now::chart_body(&app.panel_caches, star, model.sector_shown(), t);
            match chart_caption(model) {
                Some(caption) => column![
                    container(text(caption).size(11.5).color(t.faint)).padding(Padding {
                        top: 8.0,
                        left: 12.0,
                        ..Padding::ZERO
                    }),
                    chart
                ]
                .into(),
                None => chart,
            }
        }
        None => container(
            text("The chart of a star comes here once one has been searched.")
                .size(13)
                .line_height(1.4)
                .color(t.soft),
        )
        .padding([0, 24])
        .center(Fill)
        .into(),
    };
    body = body.push(card(t, chart).width(Fill).height(Fill));

    let jobs = app.settings().jobs_on(app.cores);
    let today = model.today();
    let all = model.all_time();
    let stat = |count: Option<String>, caption: String| -> El<'a> {
        card(
            t,
            column![
                text(count.unwrap_or_else(|| "—".into()))
                    .font(SERIF)
                    .size(22)
                    .line_height(1.0)
                    .color(t.strong),
                space().height(5),
                text(caption).size(11).line_height(1.3).color(t.faint),
            ],
        )
        .padding([10, 12])
        .width(FillPortion(1))
        .height(Fill)
        .into()
    };
    let known = |count: Count| match count {
        Count::Known { value, .. } => Some(words::thousands(value)),
        Count::Unknown => None,
    };
    body = body.push(space().height(10)).push(
        row![
            stat(known(today), "today, this computer".into()),
            stat(
                known(all),
                match all {
                    Count::Unknown => "all time: not known yet".into(),
                    _ => words::count_caption(
                        all,
                        "all time, your account",
                        "all time, this computer"
                    ),
                },
            ),
            stat(
                Some(format!("{jobs} of {}", app.cores)),
                "cores at most".into(),
            ),
        ]
        .spacing(8)
        .height(74),
    );

    body = body
        .push(space().height(12))
        .push(
            text(words::not_a_planet(model.experimental()))
                .size(12.5)
                .color(t.soft),
        )
        .push(space().height(12))
        .push(
            container(space())
                .width(Fill)
                .height(1)
                .style(move |_| fill(t.rule)),
        )
        .push(space().height(12));

    let link = |label: &'static str, message: Message| {
        let link = button(text(label).size(13.5).color(t.soft))
            .padding([8, 4])
            .on_press(message.clone())
            .style(move |_, status| button::Style {
                text_color: if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    t.strong
                } else {
                    t.soft
                },
                ..button::Style::default()
            });
        crate::keys::focusable(message, 8.0, t, link)
    };
    let mut foot = row![].spacing(10).align_y(Alignment::Center);
    // Pause or Resume, when that is what the window's button would do.
    if let Some(label) = tray::lines(model).toggle {
        foot = foot.push(crate::keys::focusable(
            Message::TogglePause,
            999.0,
            t,
            button(text(label).size(13.5).font(SANS_MEDIUM).color(t.strong))
                .padding([8, 16])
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
                }),
        ));
    }
    foot = foot
        .push(space().width(Fill))
        .push(link("Quit", Message::Quit))
        .push(link("Open window ›", Message::Show));
    body = body.push(foot);

    container(body)
        .padding(Padding {
            top: 18.0,
            right: 20.0,
            bottom: 12.0,
            left: 20.0,
        })
        .width(Fill)
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(t.bg.into()),
            text_color: Some(t.text),
            border: Border {
                color: t.border,
                width: 1.0,
                radius: Radius::from(RADIUS),
            },
            ..container::Style::default()
        })
        .into()
}

/// What the window says when it is closed and cannot simply go: where no
/// icon can be shown, the question of D23; where there is an icon but no
/// panel can come down from it (Wayland), once, where the app goes.
pub fn leaving<'a>(has_tray: bool, t: &'static Tokens) -> El<'a> {
    let choice = |label: &'static str, message: Message, strong: bool| {
        let choice = button(text(label).size(13.5).font(SANS_MEDIUM).color(t.strong))
            .padding([7, 14])
            .on_press(message.clone())
            .style(move |_, status| button::Style {
                background: (strong
                    || matches!(status, button::Status::Hovered | button::Status::Pressed))
                .then(|| Background::from(t.pill)),
                text_color: t.strong,
                border: Border {
                    color: t.border,
                    width: 1.0,
                    radius: Radius::from(999.0),
                },
                ..button::Style::default()
            });
        crate::keys::focusable(message, 999.0, t, choice)
    };
    container(
        row![
            text(if has_tray { NOTICE_TRAY } else { LEAVING })
                .size(13.5)
                .line_height(1.4)
                .color(t.strong)
                .width(Fill),
            choice("Keep working", Message::KeepWorking, true),
            choice("Quit", Message::Quit, false),
            choice("Cancel", Message::StayOpen, false),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([10, 18])
    .width(Fill)
    .style(move |_| container::Style {
        background: Some(t.card.into()),
        border: Border {
            color: t.border,
            width: 1.0,
            radius: Radius::from(0.0),
        },
        ..container::Style::default()
    })
    .into()
}

/// The words of that question.
pub const LEAVING: &str = "This system shows no tray icon, so a closed Naturae cannot be seen. \
                           Keep working with no icon (open Naturae again to see this window), or quit?";
