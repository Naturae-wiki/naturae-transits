//! The simple view of the Now screen (mockup B, decision D8): the same
//! data in plain sentences, chosen in This computer.
//!
//! The heading follows the star in hand, because it is a sentence; the
//! figure is the last star whose report is finished, as on the full view,
//! and its caption says which one. Nothing here has a source the full view
//! does not have.

use iced::border::{Border, Radius};
use iced::widget::{button, column, container, responsive, rich_text, row, space, span, text};
use iced::{Alignment, Background, Fill, FillPortion, Length, Padding};

use crate::app::{App, Message};
use crate::history::{Outcome, Record};
use crate::model::{Count, Curves, Finished, Model};
use crate::report_view::Strongest;
use crate::screens::now;
use crate::screens::signals::rule;
use crate::style::{MONO, SANS_MEDIUM, SERIF, Tokens};
use crate::text::{self as words, simple as s};
use crate::view::{El, eyebrow, half, note, rounded};

/// The most stars under "Earlier today".
const EARLIER: usize = 5;
/// Below this width the two columns stand closer.
const NARROW: f32 = 880.0;
/// Below this height the heading is smaller and the list shorter, so the
/// figure keeps its room.
const SHORT: f32 = 620.0;

/// The heading: a sentence, and the star's name in it when it names one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub before: String,
    pub star: Option<String>,
}

/// What this computer is doing, in one sentence.
pub fn heading(model: &Model) -> Heading {
    match model.strip() {
        Some(star) if model.status.is_running() => Heading {
            before: s::LOOKING_AT.into(),
            star: Some(format!("TIC {}", star.tic)),
        },
        _ => Heading {
            before: s::heading(&model.status).into(),
            star: None,
        },
    }
}

/// Under the heading: what the search does with the star in hand (with the
/// days measured only once its curve is here), or why there is none.
pub fn explanation(model: &Model) -> String {
    match model.strip() {
        Some(star) if model.status.is_running() => {
            let days = match &star.curves {
                Curves::Ready(curves) => curves.previews().next().map(|p| p.span_days),
                _ => None,
            };
            s::reads(days)
        }
        _ => words::status_line(model),
    }
}

/// The caption of the figure: the star, the sector on screen, and the
/// strongest repeating signal only if the report has one in that sector.
pub fn caption(star: &Finished, sector: Option<u16>) -> String {
    let period = star
        .report
        .as_ref()
        .and_then(Strongest::from_report)
        .filter(|signal| Some(signal.sector) == sector)
        .map(|signal| signal.period_days);
    s::caption(star.tic, sector, period)
}

/// What became of an earlier star, in a few words.
pub fn earlier_result(record: &Record) -> String {
    match &record.outcome {
        Some(Outcome::GivenBack(_) | Outcome::Dropped(_)) => record
            .outcome
            .as_ref()
            .map(words::history::outcome)
            .unwrap_or_default(),
        _ => words::history::result(record),
    }
}

/// The stars finished today, newest first, at most `most`.
pub fn earlier(app: &App, most: usize) -> Vec<&Record> {
    let model = &app.model;
    app.history
        .records()
        .filter(|r| {
            r.finished_at()
                .is_some_and(|at| at.to_offset(model.offset).date() == model.today)
        })
        .take(most)
        .collect()
}

pub fn view<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    responsive(move |size| {
        let narrow = size.width < NARROW;
        let short = size.height < SHORT;
        column![
            row![
                space().width(Fill),
                now::pill(&app.model.status, t),
                now::action(&app.model.status, t)
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            row![
                story(app, short, t).width(FillPortion(5)),
                side(app, short, t).width(FillPortion(3)),
            ]
            .spacing(if narrow { 32 } else { 56 })
            .height(Fill),
            foot(app, t),
        ]
        .spacing(if short { 10 } else { 16 })
        .padding(Padding {
            top: 10.0,
            right: 34.0,
            bottom: if short { 18.0 } else { 28.0 },
            left: 34.0,
        })
        .into()
    })
    .into()
}

/// The sentence, what it means, and the figure.
fn story<'a>(app: &'a App, short: bool, t: &'static Tokens) -> iced::widget::Column<'a, Message> {
    let model = &app.model;
    let Heading { before, star } = heading(model);
    let mut spans = vec![span::<(), _>(before)];
    if let Some(star) = star {
        // The name never breaks between "TIC" and its number.
        spans.push(span(star.replace(' ', "\u{a0}")).color(t.accent));
        spans.push(span("."));
    }
    let title: text::Rich<'a, (), Message> = rich_text(spans)
        .font(SERIF)
        .size(if short { 30 } else { 40 })
        .line_height(1.12)
        .color(t.strong);
    let mut story = column![
        title,
        space().height(12),
        text(explanation(model))
            .size(16)
            .line_height(1.5)
            .color(t.soft),
    ];
    if model.in_hand.is_empty()
        && let Some(detail) = words::status_detail(model)
    {
        story = story.push(space().height(6)).push(note(detail, t));
    }
    let figure: El<'a> = match model.shown() {
        Some(star) => {
            let sector = model.sector_shown();
            column![
                container(now::chart_body(&app.caches, star, sector, t)).height(Fill),
                rule(t),
                text(caption(star, sector))
                    .font(SERIF)
                    .size(14.5)
                    .line_height(1.4)
                    .color(t.soft),
            ]
            .spacing(8)
            .into()
        }
        None => container(
            text(words::chart::NOTHING_YET)
                .size(15)
                .line_height(1.45)
                .color(t.soft),
        )
        .center(Fill)
        .into(),
    };
    story
        .push(space().height(if short { 12 } else { 22 }))
        .push(rule(t))
        .push(space().height(12))
        .push(container(figure).width(Fill).height(Fill))
        .height(Fill)
}

fn count<'a>(value: Count, unit: String, t: &'static Tokens) -> El<'a> {
    let number = match value {
        Count::Known { value, .. } => words::thousands(value),
        Count::Unknown => "—".into(),
    };
    column![
        text(number)
            .font(SERIF)
            .size(32)
            .line_height(1.1)
            .color(t.strong),
        text(unit).size(13).line_height(1.35).color(t.soft),
    ]
    .spacing(2)
    .width(FillPortion(1))
    .into()
}

/// The counts, and the stars finished earlier today.
fn side<'a>(app: &'a App, short: bool, t: &'static Tokens) -> iced::widget::Column<'a, Message> {
    let model = &app.model;
    let all = model.all_time();
    let mut side = column![
        eyebrow(s::CONTRIBUTION, t.faint),
        space().height(10),
        row![
            count(model.today(), s::TODAY.into(), t),
            count(
                all,
                words::count_caption(all, s::ALL_ACCOUNT, s::ALL_HERE),
                t
            ),
        ]
        .spacing(16),
        space().height(if short { 16 } else { 28 }),
        eyebrow(s::EARLIER, t.faint),
        space().height(6),
    ];
    let stars = earlier(app, if short { 3 } else { EARLIER });
    if stars.is_empty() {
        side = side.push(space().height(4)).push(
            text(s::EARLIER_NONE)
                .size(14)
                .line_height(1.45)
                .color(t.soft),
        );
    }
    for record in stars {
        side = side.push(earlier_row(record, model, t)).push(rule(t));
    }
    side
}

fn earlier_row<'a>(record: &'a Record, model: &Model, t: &'static Tokens) -> El<'a> {
    let at = record
        .finished_at()
        .map(|at| words::clock(at, model.offset))
        .unwrap_or_default();
    let open = Message::OpenStar(record.id);
    crate::keys::focusable(
        open.clone(),
        8.0,
        t,
        button(
            row![
                column![
                    text(format!("TIC {}", record.tic))
                        .size(14.5)
                        .font(SANS_MEDIUM)
                        .color(t.strong),
                    text(earlier_result(record))
                        .size(13)
                        .line_height(1.35)
                        .color(t.soft),
                ]
                .spacing(2)
                .width(Fill),
                text(at).size(12.5).font(MONO).color(t.faint),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .width(Fill)
        .padding([8, 4])
        .on_press(open)
        .style(move |_, status| button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then(|| Background::from(half(t.pill))),
            text_color: t.strong,
            border: rounded(8.0),
            ..button::Style::default()
        }),
    )
}

/// That a signal is not a planet, and the way to the account's page.
fn foot<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let model = &app.model;
    row![
        container(note(words::not_a_planet(model.experimental()), t)).width(Fill),
        crate::keys::focusable(
            Message::OpenAccountPage,
            999.0,
            t,
            button(
                text(s::open_on(model.demo))
                    .size(14)
                    .font(SANS_MEDIUM)
                    .wrapping(text::Wrapping::None)
                    .color(t.btnt)
            )
            .width(Length::Shrink)
            .padding([9, 18])
            .on_press(Message::OpenAccountPage)
            .style(move |_, _| button::Style {
                background: Some(Background::from(t.btn)),
                text_color: t.btnt,
                border: Border {
                    radius: Radius::from(999.0),
                    ..Border::default()
                },
                ..button::Style::default()
            }),
        ),
    ]
    .spacing(20)
    .align_y(Alignment::Center)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{self, Recording};

    fn model(state: &str) -> Model {
        fixtures::model(state, &Recording::repository().unwrap()).unwrap()
    }

    #[test]
    fn the_heading_names_the_star_only_while_it_is_searched() {
        let searching = model("simple");
        let tic = searching.strip().expect("a star in hand").tic;
        assert_eq!(heading(&searching).star, Some(format!("TIC {tic}")));
        assert_eq!(heading(&model("simple-paused")).star, None);
        // Every state has a sentence, and what it means under it.
        for (state, _) in fixtures::STATES {
            let model = model(state);
            assert!(!heading(&model).before.is_empty(), "{state}");
            assert!(!explanation(&model).is_empty(), "{state}");
        }
    }

    /// Whose star it is and whose signal, whatever sector is on screen.
    #[test]
    fn the_caption_gives_a_period_only_for_the_sector_it_is_in() {
        let model = model("signals");
        let star = model.shown().expect("a finished star");
        let strongest = star
            .report
            .as_ref()
            .and_then(Strongest::from_report)
            .expect("a repeating signal");
        let here = caption(star, Some(strongest.sector));
        let elsewhere = caption(star, Some(strongest.sector + 1));
        assert!(here.contains(&format!("TIC {}", star.tic)), "{here}");
        assert!(here.contains("-day"), "{here}");
        assert!(!elsewhere.contains("-day"), "{elsewhere}");
    }
}
