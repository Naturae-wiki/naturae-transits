//! Signals: every repeating signal and single dip in the reports this
//! computer sent, from the app's history, under a paragraph that is always
//! there: a signal is not a planet (plan, "Honest content").

use iced::widget::{button, column, container, row, space, text};
use iced::{Alignment, Fill};
use time::UtcOffset;
use transit_protocol::MeResponse;

use crate::app::{App, Message};
use crate::history::{History, Kind, Record, Signal};
use crate::report_view;
use crate::style::{SERIF, Tokens};
use crate::text as words;
use crate::view::{El, card, eyebrow, fill};
use crate::wiki::view::{scroll, tag};

/// The widest the text and the list get.
const WIDTH: f32 = 784.0;

/// One signal of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The star the signal is of: a click opens it.
    pub id: uuid::Uuid,
    pub tic: u64,
    pub sector: u16,
    /// "every 6.27 days", or "single dip".
    pub kind: String,
    /// "0.0248 % deep · 5 dips · SNR 26.8".
    pub numbers: String,
    /// The flags, in words.
    pub flags: Vec<&'static str>,
    /// When the report was sent.
    pub date: String,
    pub experimental: bool,
}

/// What the screen says: the same whether the list is empty or not.
#[derive(Debug, Clone, PartialEq)]
pub struct Content {
    /// The paragraph at the top, always.
    pub about: &'static str,
    /// The account's confirmed signals, from the site.
    pub confirmed: String,
    /// In place of the list, when it is empty.
    pub empty: Option<&'static str>,
    pub rows: Vec<Row>,
}

/// "0.0248 % deep · 5 dips · SNR 26.8".
pub fn numbers(signal: &Signal) -> String {
    let mut parts = vec![format!("{} deep", words::percent(signal.depth))];
    if let (Kind::Periodic, Some(n)) = (signal.kind, signal.n_transits) {
        parts.push(words::plural(u64::from(n), "dip", "dips"));
    }
    parts.push(format!("SNR {:.1}", signal.snr));
    parts.join(" · ")
}

fn row_of(record: &Record, signal: &Signal, offset: UtcOffset) -> Row {
    Row {
        id: record.id,
        tic: record.tic,
        sector: signal.sector,
        kind: words::history::signal_kind(signal),
        numbers: numbers(signal),
        flags: report_view::describe_flags(&signal.flags),
        date: record
            .sent_at
            .or(record.analysed_at)
            .map(|at| words::day_time(at, offset))
            .unwrap_or_default(),
        experimental: record.experimental != Some(false),
    }
}

pub fn content(
    history: &History,
    me: Option<&MeResponse>,
    offset: UtcOffset,
    demo: bool,
) -> Content {
    let rows: Vec<Row> = history
        .sent_signals()
        .map(|(record, signal)| row_of(record, signal, offset))
        .collect();
    Content {
        about: words::history::SIGNALS_ABOUT,
        confirmed: words::history::confirmed(me.map(|me| me.signals), demo),
        empty: rows.is_empty().then_some(words::history::SIGNALS_EMPTY),
        rows,
    }
}

pub fn view<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let model = &app.model;
    let content = content(&app.history, model.me.as_ref(), model.offset, model.demo);
    let mut body = column![
        eyebrow("Signals", t.faint),
        space().height(10),
        text(content.about)
            .size(15)
            .line_height(1.5)
            .color(t.strong),
        space().height(8),
        text(content.confirmed)
            .size(13)
            .line_height(1.45)
            .color(t.soft),
        space().height(22),
    ]
    .max_width(WIDTH);
    match content.empty {
        Some(empty) => body = body.push(text(empty).size(15).color(t.soft)),
        None => {
            body = body
                .push(text(words::history::SIGNALS_LIST).size(12.5).color(t.faint))
                .push(space().height(10));
            let mut list = column![];
            for (i, signal) in content.rows.into_iter().enumerate() {
                if i > 0 {
                    list = list.push(rule(t));
                }
                // A click opens the star, with a way back here.
                let open = Message::OpenStarFrom(signal.id, crate::app::Screen::Signals);
                let line = signal_row(Some(format!("TIC {}", signal.tic)), signal, t);
                list = list.push(
                    button(line)
                        .width(Fill)
                        .padding([0, 10])
                        .on_press(open)
                        .style(move |_, status| button::Style {
                            background: matches!(
                                status,
                                button::Status::Hovered | button::Status::Pressed
                            )
                            .then(|| iced::Background::from(crate::view::half(t.pill))),
                            text_color: t.strong,
                            border: crate::view::rounded(10.0),
                            ..button::Style::default()
                        }),
                );
            }
            body = body.push(card(t, list).padding([6, 8]).width(Fill));
        }
    }
    container(scroll(super::stars::clear(body), t))
        .padding(iced::Padding {
            top: 10.0,
            right: 30.0,
            bottom: 0.0,
            left: 34.0,
        })
        .width(Fill)
        .height(Fill)
        .into()
}

pub(crate) fn rule<'a>(t: &'static Tokens) -> El<'a> {
    container(space())
        .width(Fill)
        .height(1)
        .style(move |_| fill(t.rule))
        .into()
}

/// One signal: what it is, its numbers, its flags in words. With `star`,
/// the star is named first (the list of every star's signals).
pub(crate) fn signal_row<'a>(star: Option<String>, signal: Row, t: &'static Tokens) -> El<'a> {
    let sector = format!("sector {}", signal.sector);
    let mut top = row![].spacing(10).align_y(Alignment::Center);
    match star {
        Some(star) => {
            top = top
                .push(text(star).font(SERIF).size(19).color(t.strong))
                .push(text(sector).size(12.5).color(t.faint));
        }
        None => top = top.push(text(sector).size(12.5).color(t.faint)),
    }
    top = top.push(space().width(Fill));
    if signal.experimental {
        top = top.push(tag("experimental".into(), t));
    }
    if !signal.date.is_empty() {
        top = top.push(text(signal.date).size(12.5).color(t.faint));
    }
    let mut lines = column![
        top,
        row![
            text(signal.kind).size(14.5).color(t.strong),
            text(signal.numbers).size(13.5).color(t.soft),
        ]
        .spacing(14)
        .align_y(Alignment::Center)
        .wrap(),
    ]
    .spacing(4);
    for flag in signal.flags {
        lines = lines.push(text(flag).size(12.5).line_height(1.4).color(t.faint));
    }
    container(lines).padding([12, 0]).width(Fill).into()
}
