//! The first run: connecting this computer to a naturae.wiki account with
//! a short code, in the window (plan, "First run"). It takes the whole
//! window, in place of the sidebar and the screens, until the person says
//! "Start working". Also what "Connect again" opens.
//!
//! The screen only draws [`Connecting`]: the link itself is
//! `naturae_client::link`, run by [`crate::runner::spawn_link`].

use iced::border::{Border, Radius};
use iced::widget::{button, column, container, row, space, text, text_input};
use iced::{Alignment, Background, Color, Fill, Padding};

use crate::app::{App, Message};
use crate::login::Login;
use crate::mark::mark;
use crate::model::{CodeShown, Connecting, FirstRun, LinkFailure};
use crate::style::{MONO, SANS_MEDIUM, SERIF, Tokens};
use crate::text::first_run as words;
use crate::view::{El, card, eyebrow, note, ring_dot, rounded};

/// The widest the column of text gets, in logical pixels.
const WIDTH: f32 = 560.0;
/// Side of the brand mark over the text.
const MARK: f32 = 44.0;

pub fn view<'a>(app: &'a App, connecting: &'a Connecting, t: &'static Tokens) -> El<'a> {
    let demo = app.model.demo;
    let body: El<'a> = match &connecting.stage {
        FirstRun::Welcome => welcome(connecting, demo, t),
        FirstRun::Asking => column![
            heading(words::WELCOME.into(), t),
            space().height(14),
            text(words::asking(demo)).size(15).color(t.soft),
        ]
        .into(),
        FirstRun::Code(code) => code_shown(app, connecting, code, t),
        FirstRun::Done { label } => done(connecting, label.as_deref(), app.login(), t),
        FirstRun::Failed(failure) => failed(failure, demo, t),
    };
    container(
        column![
            mark(MARK, t.strong, app.mark_clock),
            space().height(18),
            body
        ]
        .width(Fill)
        .max_width(WIDTH),
    )
    .center_x(Fill)
    .center_y(Fill)
    .padding(Padding {
        top: 8.0,
        right: 34.0,
        bottom: 36.0,
        left: 34.0,
    })
    .into()
}

fn heading<'a>(words: String, t: &'static Tokens) -> El<'a> {
    text(words)
        .font(SERIF)
        .size(34)
        .line_height(1.15)
        .color(t.strong)
        .into()
}

/// What this version uses of the computer, one line each.
fn uses<'a>(t: &'static Tokens) -> El<'a> {
    column(words::WHAT_IT_USES.iter().map(|line| {
        row![
            ring_dot(5.0, 0.0, t.blue, Color::TRANSPARENT),
            text(*line).size(13.5).color(t.soft)
        ]
        .spacing(9)
        .align_y(Alignment::Center)
        .into()
    }))
    .spacing(5)
    .into()
}

fn welcome<'a>(connecting: &'a Connecting, demo: bool, t: &'static Tokens) -> El<'a> {
    let [first, second, third] = words::what_it_does(demo);
    let field = text_input(words::NAME_HINT, &connecting.name)
        .on_input(Message::NameChanged)
        .on_submit(Message::Connect)
        .size(15)
        .padding([10, 14])
        .width(Fill)
        .style(move |_, status| text_input::Style {
            background: Background::from(t.card),
            border: Border {
                color: if matches!(status, text_input::Status::Focused { .. }) {
                    t.blue
                } else {
                    t.border
                },
                width: 1.0,
                radius: Radius::from(10.0),
            },
            icon: t.faint,
            placeholder: t.faint,
            value: t.strong,
            selection: Color { a: 0.35, ..t.blue },
        });
    column![
        heading(words::WELCOME.into(), t),
        space().height(14),
        text(format!("{first} {second} {third}"))
            .size(15)
            .line_height(1.5)
            .color(t.soft),
        space().height(8),
        note(words::NOT_A_PLANET, t),
        space().height(18),
        uses(t),
        space().height(22),
        eyebrow(words::NAME_LABEL, t.faint),
        space().height(7),
        field,
        space().height(18),
        row![
            primary(words::CONNECT, Message::Connect, t),
            text(words::connect_note(demo))
                .size(12.5)
                .line_height(1.4)
                .color(t.faint)
                .width(Fill),
        ]
        .spacing(16)
        .align_y(Alignment::Center),
    ]
    .into()
}

fn code_shown<'a>(
    app: &'a App,
    connecting: &'a Connecting,
    code: &'a CodeShown,
    t: &'static Tokens,
) -> El<'a> {
    let demo = app.model.demo;
    let left = app.model.code_time_left().unwrap_or(time::Duration::ZERO);
    let name = transit_protocol::clean_label(&connecting.name);
    column![
        heading(words::CONFIRM.into(), t),
        space().height(10),
        text(words::confirm(demo)).size(15).color(t.soft),
        space().height(18),
        card(
            t,
            column![
                eyebrow(words::CODE_LABEL, t.faint),
                space().height(6),
                text(&code.user_code)
                    .font(MONO)
                    .size(46)
                    .line_height(1.15)
                    .color(t.strong),
                space().height(8),
                text(words::code_works_for(left)).size(14).color(t.soft),
            ]
        )
        .padding([18, 22])
        .width(Fill),
        space().height(14),
        note(words::browser(code.browser_failed, &code.page), t),
        space().height(3),
        note(words::listed_as(&name), t),
        space().height(20),
        row![
            outline(words::OPEN_AGAIN, Message::OpenLinkPage, t),
            quiet(words::CANCEL, Message::CancelLink, t),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    ]
    .into()
}

fn done<'a>(
    connecting: &'a Connecting,
    label: Option<&str>,
    login: &Login,
    t: &'static Tokens,
) -> El<'a> {
    let on = connecting.start_at_login;
    // A build that cannot start at login says why, and its box is still.
    let refused = login.note();
    // A box drawn here, in the app's own colours: a square, filled when
    // ticked. The whole line is the button.
    let tick =
        container(
            container(space())
                .width(10)
                .height(10)
                .style(move |_| container::Style {
                    background: on.then(|| Background::from(t.strong)),
                    border: rounded(2.0),
                    ..container::Style::default()
                }),
        )
        .center(18)
        .style(move |_| container::Style {
            border: Border {
                color: t.soft,
                width: 1.0,
                radius: Radius::from(4.0),
            },
            ..container::Style::default()
        });
    let turn = refused.is_none().then_some(Message::StartAtLogin(!on));
    let login = button(
        row![
            tick,
            text(words::start_at_login())
                .size(14)
                .color(if refused.is_some() { t.soft } else { t.strong })
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding(0)
    .on_press_maybe(turn.clone())
    .style(|_, _| button::Style::default());
    let login: El<'a> = match turn {
        Some(message) => crate::keys::focusable(message, 4.0, t, login),
        None => login.into(),
    };
    let mut body = column![
        heading(words::connected(label), t),
        space().height(14),
        text(words::NOTHING_YET).size(15).color(t.soft),
        space().height(18),
        uses(t),
        space().height(22),
        login,
    ];
    if let Some(why) = refused {
        body = body
            .push(space().height(5))
            .push(container(note(why, t)).padding(Padding {
                left: 28.0,
                ..Padding::ZERO
            }));
    }
    body.push(space().height(24))
        .push(primary(words::START, Message::StartWorking, t))
        .into()
}

fn failed<'a>(failure: &LinkFailure, demo: bool, t: &'static Tokens) -> El<'a> {
    let mut body = column![
        text(words::failure(failure, demo))
            .font(SERIF)
            .size(32)
            .line_height(1.18)
            .color(t.strong)
    ];
    if let Some(detail) = words::failure_detail(failure, demo) {
        body = body
            .push(space().height(12))
            .push(text(detail).size(15).line_height(1.5).color(t.soft));
    }
    let action = words::failure_action(failure);
    let buttons = if words::opens_account_page(failure) {
        row![
            primary(action, Message::OpenAccountPage, t),
            outline(words::TRY_AGAIN, Message::Connect, t),
        ]
    } else {
        row![primary(action, Message::Connect, t)]
    };
    body.push(space().height(24))
        .push(buttons.spacing(10).align_y(Alignment::Center))
        .into()
}

// ---------------------------------------------------------------- buttons

/// The one thing to do next: filled.
fn primary<'a>(label: &'a str, message: Message, t: &'static Tokens) -> El<'a> {
    crate::keys::focusable(
        message.clone(),
        999.0,
        t,
        button(text(label).size(14.5).font(SANS_MEDIUM).color(t.btnt))
            .padding([10, 22])
            .on_press(message)
            .style(move |_, status| button::Style {
                background: Some(Background::from(
                    if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                        Color { a: 0.86, ..t.btn }
                    } else {
                        t.btn
                    },
                )),
                text_color: t.btnt,
                border: rounded(999.0),
                ..button::Style::default()
            }),
    )
}

/// A second thing that can be done: an outline, as the Now screen's.
fn outline<'a>(label: &'a str, message: Message, t: &'static Tokens) -> El<'a> {
    crate::keys::focusable(
        message.clone(),
        999.0,
        t,
        button(text(label).size(14).font(SANS_MEDIUM).color(t.strong))
            .padding([9, 18])
            .on_press(message)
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
    )
}

/// A way out: words only.
fn quiet<'a>(label: &'a str, message: Message, t: &'static Tokens) -> El<'a> {
    crate::keys::focusable(
        message.clone(),
        999.0,
        t,
        button(text(label).size(14).color(t.soft))
            .padding([9, 14])
            .on_press(message)
            .style(move |_, status| button::Style {
                background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                    .then(|| Background::from(t.pill)),
                text_color: t.soft,
                border: rounded(999.0),
                ..button::Style::default()
            }),
    )
}
