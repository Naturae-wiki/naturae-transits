//! The Read screens, drawn. Each has the same head: where the person is,
//! and the way back and forward.

use iced::widget::{button, column, container, row, space, text};
use iced::{Alignment, Background, Fill, Padding};

use crate::app::{App, Message};
use crate::style::Tokens;
use crate::text as words;
use crate::view::{El, eyebrow, rounded};
use crate::wiki::{Msg, Place};

pub fn view<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let place = app.reading.history.current();
    container(column![head(app, place, t), space().height(14), later(place, t),].width(Fill))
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

/// The name of the screen, and Back and Forward at the right.
pub fn head<'a>(app: &'a App, place: &Place, t: &'static Tokens) -> El<'a> {
    let history = &app.reading.history;
    row![
        eyebrow(words::place(place), t.faint),
        space().width(Fill),
        step(words::BACK, history.can_back().then_some(Msg::Back), t),
        step(
            words::FORWARD,
            history.can_forward().then_some(Msg::Forward),
            t
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .into()
}

/// Back or Forward: words only, faint when there is nowhere to go.
fn step<'a>(label: &'static str, msg: Option<Msg>, t: &'static Tokens) -> El<'a> {
    let can = msg.is_some();
    button(
        text(label)
            .size(13)
            .color(if can { t.soft } else { t.faint }),
    )
    .padding([5, 10])
    .on_press_maybe(msg.map(Message::Read))
    .style(move |_, status| button::Style {
        background: (can && matches!(status, button::Status::Hovered | button::Status::Pressed))
            .then(|| Background::from(t.pill)),
        text_color: t.soft,
        border: rounded(999.0),
        ..button::Style::default()
    })
    .into()
}

/// A screen that a later version of the app fills.
fn later<'a>(place: &Place, t: &'static Tokens) -> El<'a> {
    column![
        text(words::read_later(place)).size(15).color(t.soft),
        space().height(4),
        text(words::LATER).size(13).color(t.faint),
    ]
    .max_width(520)
    .into()
}
