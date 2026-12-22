//! The Read screens, drawn. Each has the same head: where the person is,
//! and the way back and forward. The pieces the screens share are here:
//! the row of a page in a list, its status tag, and the words of a list
//! that could not be had.

use iced::border::{Border, Radius};
use iced::widget::{button, column, container, row, scrollable, space, text};
use iced::{Alignment, Background, Fill, Padding, Shadow};

use crate::app::{App, Message};
use crate::style::{SERIF, Tokens};
use crate::text as words;
use crate::view::{El, eyebrow, half, rounded};
use crate::wiki::{Failure, Msg, Place, home, page, saved, search};

/// Text of the Read screens starts this far inside their column, so that
/// the rows of a list, which light up under the pointer, line up with it.
const INSET: f32 = 12.0;

pub fn view<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let place = app.reading.history.current();
    let body: El<'a> = match place {
        Place::Home => home::view(app, t),
        Place::Subject(slug) => home::subject(app, slug, t),
        Place::Search => search::view(app, t),
        Place::Saved => saved::view(app, t),
        Place::Page(id) => page::view(app, id, t),
    };
    let mut screen = column![inset(head(app, place, t)), space().height(12)].width(Fill);
    if let Some(address) = &app.reading.unopened {
        screen = screen
            .push(inset(
                text(words::read::not_opened(address))
                    .size(13)
                    .color(t.accent),
            ))
            .push(space().height(10));
    }
    if app.reading.saved.failed {
        screen = screen
            .push(inset(
                text(words::saved::FAILED)
                    .size(13)
                    .line_height(1.4)
                    .color(t.accent),
            ))
            .push(space().height(10));
    }
    if let Some((_, host)) = &app.reading.reader.outside {
        screen = screen
            .push(inset(page::outside_note(host, t)))
            .push(space().height(10));
    }
    container(screen.push(body))
        .padding(Padding {
            top: 10.0,
            right: 22.0,
            bottom: 0.0,
            left: 22.0,
        })
        .width(Fill)
        .height(Fill)
        .into()
}

/// The head of a Read screen. A nested one (a page, a subject) has its
/// way back at the left, named after where it goes; the others their
/// name. At the right: Forward, and for a page the way to it on the
/// website.
pub fn head<'a>(app: &'a App, place: &Place, t: &'static Tokens) -> El<'a> {
    let history = &app.reading.history;
    let browser: El<'a> = match place {
        Place::Page(id) => {
            let mut steps = row![].spacing(4);
            // The page itself, once it is there: under its own id, which
            // an old address may not be.
            if let Some(doc) = app.reading.reader.doc(id) {
                let kept = &app.reading.saved;
                steps = steps.push(if kept.has(&doc.page.id) {
                    step(
                        words::saved::UNSAVE,
                        Some(Msg::Unsave(doc.page.id.clone())),
                        t,
                    )
                } else {
                    let can = kept.entries.is_some() && !kept.full();
                    step(words::saved::SAVE, can.then_some(Msg::Save), t)
                });
            }
            steps
                .push(step(words::reader::COPY_LINK, Some(Msg::CopyLink), t))
                .push(step(words::reader::OPEN_IN_BROWSER, Some(Msg::Browse), t))
                .into()
        }
        _ => space().into(),
    };
    let nested = matches!(place, Place::Page(_) | Place::Subject(_));
    let left: El<'a> = match (nested, app.page_from(place), history.previous()) {
        // Opened from a screen of the planet search ("How this works").
        (true, Some(screen), _) => {
            crate::view::back_link(screen.name().to_string(), Message::Nav(screen), t)
        }
        (true, None, Some(previous)) => crate::view::back_link(
            app.reading.back_label(previous),
            Message::Read(Msg::Back),
            t,
        ),
        _ => eyebrow(app.reading.head_label(place), t.faint),
    };
    row![
        left,
        space().width(Fill),
        browser,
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
    let press = msg.clone().map(Message::Read);
    let step = button(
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
    });
    match press {
        Some(message) => crate::keys::focusable(message, 999.0, t, step),
        None => step.into(),
    }
}

// ----------------------------------------------------------------- pieces

/// `content`, as far inside the column as the text of a row.
pub fn inset<'a>(content: impl Into<El<'a>>) -> El<'a> {
    container(content)
        .padding(Padding {
            top: 0.0,
            right: INSET,
            bottom: 0.0,
            left: INSET,
        })
        .into()
}

/// The title of a part of a screen.
pub fn section<'a>(title: &'static str, t: &'static Tokens) -> El<'a> {
    text(title).font(SERIF).size(22).color(t.strong).into()
}

/// A quiet line under a title.
pub fn quiet<'a>(line: String, t: &'static Tokens) -> El<'a> {
    text(line).size(12.5).color(t.faint).into()
}

pub fn loading<'a>(t: &'static Tokens) -> El<'a> {
    inset(text(words::read::LOADING).size(14).color(t.faint))
}

/// The rest of a screen, scrolling under its head, with room at the end.
pub fn scroll<'a>(content: impl Into<El<'a>>, t: &'static Tokens) -> El<'a> {
    scrollable(column![content.into(), space().height(28)].width(Fill))
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new()
                .width(4)
                .scroller_width(4)
                .margin(2),
        ))
        .style(scroll_style(t))
        .id(crate::keys::MAIN)
        .width(Fill)
        .height(Fill)
        .into()
}

/// The scroll bars of the Read screens: a thin thumb, no rail.
pub fn scroll_style(
    t: &'static Tokens,
) -> impl Fn(&iced::Theme, scrollable::Status) -> scrollable::Style {
    move |_, _| {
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
    }
}

/// A page in a list: its title, where it is, its summary, and its status
/// as a small tag when the list says it. A click opens the page.
pub fn page_row<'a>(
    id: &str,
    title: &str,
    place: Option<String>,
    summary: Option<&str>,
    status: Option<String>,
    t: &'static Tokens,
) -> El<'a> {
    let mut top = row![
        text(title.to_string())
            .size(15.5)
            .color(t.strong)
            .width(Fill)
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    if let Some(status) = status {
        top = top.push(tag(status, t));
    }
    let mut content = column![top].spacing(2);
    if let Some(place) = place {
        content = content.push(text(place).size(12).color(t.faint));
    }
    if let Some(summary) = summary.filter(|s| !s.is_empty()) {
        content = content.push(
            text(summary.to_string())
                .size(13)
                .line_height(1.4)
                .color(t.soft),
        );
    }
    let open = Message::Read(Msg::Open(id.to_string()));
    let page = button(content.width(Fill))
        .width(Fill)
        .padding([8.0, INSET])
        .on_press(open.clone())
        .style(move |_, status| button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then(|| Background::from(half(t.pill))),
            text_color: t.strong,
            border: rounded(10.0),
            ..button::Style::default()
        });
    crate::keys::focusable(open, 10.0, t, page)
}

/// The status of a page, in the site's words, as a small tag.
pub fn tag<'a>(words: String, t: &'static Tokens) -> El<'a> {
    container(text(words).size(11.5).color(t.soft))
        .padding([2, 8])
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

/// A list that could not be had, or not refreshed, and the way to ask
/// again.
pub fn failure_note<'a>(failure: Failure, stale: bool, demo: bool, t: &'static Tokens) -> El<'a> {
    let again = button(text(words::read::AGAIN).size(13).color(t.strong))
        .padding([5, 12])
        .on_press(Message::Read(Msg::Again))
        .style(move |_, status| button::Style {
            background: Some(Background::from(
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    t.pill
                } else {
                    half(t.pill)
                },
            )),
            text_color: t.strong,
            border: rounded(999.0),
            ..button::Style::default()
        });
    let again = crate::keys::focusable(Message::Read(Msg::Again), 999.0, t, again);
    inset(
        column![
            space().height(6),
            text(words::read::failed(failure, stale, demo))
                .size(14)
                .line_height(1.4)
                .color(t.soft),
            space().height(8),
            again,
        ]
        .max_width(560),
    )
}
