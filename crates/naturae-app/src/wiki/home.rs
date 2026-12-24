//! Home: the subjects of the wiki with their page counts and the pages
//! read most; and a subject: its areas and pages, in the site's order.

use iced::widget::{button, column, container, row, space, text};
use iced::{Background, Fill};
use naturae_wiki::types::{PageRef, Subject, SubjectOutline};

use crate::app::{App, Message};
use crate::style::{SANS_MEDIUM, SERIF, Tokens};
use crate::text as words;
use crate::view::{El, eyebrow, fill, rounded};
use crate::wiki::view::{failure_note, inset, loading, page_row, quiet, scroll, section};
use crate::wiki::{Msg, Place, status_tag};

/// The width of a subject's card: four fit the usual window, three the
/// smallest.
const SUBJECT_CARD: f32 = 204.0;
/// The widest a list of pages gets.
const LIST: f32 = 784.0;

pub fn view<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let reading = &app.reading;
    let demo = app.model.demo;

    let mut body = column![inset(section(words::read::SUBJECTS, t)), space().height(10)];
    if let Some(subjects) = &reading.subjects.value {
        body = body.push(inset(
            row(subjects.iter().map(|subject| subject_card(subject, t)))
                .spacing(12)
                .wrap()
                .vertical_spacing(12),
        ));
    } else if reading.subjects.failure.is_none() {
        body = body.push(loading(t));
    }
    if let Some(failure) = reading.subjects.failure {
        body = body.push(failure_note(
            failure,
            reading.subjects.value.is_some(),
            demo,
            t,
        ));
    }

    body = body
        .push(space().height(26))
        .push(inset(section(words::read::MOST_READ, t)))
        .push(space().height(4))
        .push(inset(quiet(words::read::most_read_about(demo), t)))
        .push(space().height(8));
    match &reading.popular.value {
        Some(pages) if pages.is_empty() => {
            body = body.push(inset(
                text(words::read::MOST_READ_NONE).size(14).color(t.soft),
            ));
        }
        Some(pages) => {
            // The site's order, as it came.
            let rows = pages.iter().map(|page| {
                let area = reading.area_name(&page.id);
                let place = match &page.subject {
                    Some(subject) => format!("{area} · {}", subject.name),
                    None => area,
                };
                page_row(
                    &page.id,
                    &page.title,
                    Some(place),
                    page.summary.as_deref(),
                    status_tag(page.status, page.reviewed_by.as_deref()),
                    t,
                )
            });
            body = body.push(column(rows).spacing(2).max_width(LIST));
        }
        None if reading.popular.failure.is_none() => body = body.push(loading(t)),
        None => {}
    }
    // One failure of both lists is said once, above.
    if let Some(failure) = reading
        .popular
        .failure
        .filter(|f| reading.subjects.failure != Some(*f))
    {
        body = body.push(failure_note(
            failure,
            reading.popular.value.is_some(),
            demo,
            t,
        ));
    }
    scroll(body, t)
}

/// A subject: its name, what it covers and how many pages it has. One
/// without pages is shown and leads nowhere.
fn subject_card<'a>(subject: &Subject, t: &'static Tokens) -> El<'a> {
    let empty = subject.page_count == 0;
    let mut content = column![
        text(subject.name.clone())
            .size(15.5)
            .font(SANS_MEDIUM)
            .color(if empty { t.muted } else { t.strong }),
    ]
    .spacing(3);
    if let Some(description) = subject.description.as_deref().filter(|d| !d.is_empty()) {
        content = content.push(
            text(description.to_string())
                .size(12.5)
                .line_height(1.4)
                .color(t.faint),
        );
    }
    content = content.push(space().height(3)).push(
        text(words::read::pages(subject.page_count))
            .size(12.5)
            .color(if empty { t.faint } else { t.soft }),
    );
    let open = (!empty).then(|| Message::Read(Msg::Go(Place::Subject(subject.slug.clone()))));
    let card = button(content.width(Fill))
        .width(SUBJECT_CARD)
        .padding([12, 14])
        .on_press_maybe(open.clone())
        .style(move |_, status| button::Style {
            background: Some(Background::from(
                if !empty && matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    t.pill
                } else {
                    t.card
                },
            )),
            text_color: t.strong,
            border: iced::Border {
                color: t.border,
                width: 1.0,
                ..rounded(14.0)
            },
            ..button::Style::default()
        });
    match open {
        Some(message) => crate::keys::focusable(message, 14.0, t, card),
        None => card.into(),
    }
}

/// One subject: its areas, their groups and their pages.
pub fn subject<'a>(app: &'a App, slug: &str, t: &'static Tokens) -> El<'a> {
    let reading = &app.reading;
    let demo = app.model.demo;
    let state = reading.outlines.get(slug);
    let outline: Option<&Option<SubjectOutline>> = state.and_then(|s| s.value.as_ref());
    let failure = state.and_then(|s| s.failure);

    let name = match outline {
        Some(Some(outline)) => outline.name.clone(),
        _ => reading.subject_name(slug),
    };
    let mut body = column![inset(text(name).font(SERIF).size(30).color(t.strong))];
    match outline {
        Some(Some(outline)) => {
            if let Some(about) = outline.description.as_deref().filter(|d| !d.is_empty()) {
                body = body
                    .push(space().height(2))
                    .push(inset(text(about.to_string()).size(14).color(t.soft)));
            }
            if outline.areas.is_empty() {
                body = body.push(space().height(14)).push(inset(
                    text(words::read::SUBJECT_EMPTY).size(14).color(t.soft),
                ));
            }
            for area in &outline.areas {
                body = body
                    .push(space().height(22))
                    .push(inset(eyebrow(&area.name, t.accent)))
                    .push(space().height(6))
                    .push(inset(
                        container(space())
                            .width(Fill)
                            .height(1)
                            .style(move |_| fill(t.rule)),
                    ))
                    .push(space().height(6));
                if !area.pages.is_empty() {
                    body = body.push(pages(&area.pages, t));
                }
                for group in &area.groups {
                    body = body
                        .push(space().height(8))
                        .push(inset(
                            text(group.name.clone())
                                .size(13)
                                .font(SANS_MEDIUM)
                                .color(t.muted),
                        ))
                        .push(space().height(2))
                        .push(pages(&group.pages, t));
                }
            }
        }
        Some(None) => {
            body = body.push(space().height(14)).push(inset(
                text(words::read::no_subject(demo)).size(14).color(t.soft),
            ));
        }
        None if failure.is_none() => body = body.push(space().height(14)).push(loading(t)),
        None => {}
    }
    if let Some(failure) = failure {
        body =
            body.push(space().height(10))
                .push(failure_note(failure, outline.is_some(), demo, t));
    }
    scroll(body.max_width(LIST), t)
}

/// The pages of an area or of a group: the title, the summary, the tag.
fn pages<'a>(pages: &[PageRef], t: &'static Tokens) -> El<'a> {
    column(pages.iter().map(|page| {
        page_row(
            &page.id,
            &page.title,
            None,
            page.summary.as_deref(),
            status_tag(page.status, page.reviewed_by.as_deref()),
            t,
        )
    }))
    .spacing(2)
    .into()
}
