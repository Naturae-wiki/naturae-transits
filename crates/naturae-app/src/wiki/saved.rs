//! The pages the person keeps to read with no network.
//!
//! "Save" on a page writes what is on screen, the page as the site sent it
//! and its figures, to one file of the `saved` folder in the app's own
//! folder. It asks the site for nothing. The page stays there until
//! "Remove"; each time it is read again with a network, the copy becomes
//! the page as it is now.
//!
//! A file is read back with the same care as an answer of the site: its
//! size is bounded, its id must be a page id, its text goes through the
//! same parser and its figures through [`figure::check`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use iced::widget::{column, container, row, space, text};
use iced::{Alignment, Fill};
use naturae_wiki::api::{valid_figure, valid_id};
use naturae_wiki::types::Page;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::app::{App, Message};
use crate::screens::stars::quiet_button;
use crate::style::Tokens;
use crate::text as words;
use crate::view::El;
use crate::wiki::page::{Arrived, FIGURE_COLUMN, Figure, Reader, prepare};
use crate::wiki::view::{inset, loading, page_row, scroll};
use crate::wiki::{Msg, figure};

const FOLDER: &str = "saved";
const VERSION: u64 = 1;
/// A file larger than this is neither written nor read.
const MAX_BYTES: u64 = 32 << 20;
/// The most pages kept, and the most files looked at.
pub const MAX_PAGES: usize = 1_000;
/// The widest the list gets.
const LIST: f32 = 784.0;

/// One page as its file holds it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    version: u64,
    #[serde(with = "time::serde::rfc3339")]
    pub saved_at: OffsetDateTime,
    pub page: Page,
    /// Its figures, by the address the page gives them: SVG texts.
    #[serde(default)]
    pub figures: BTreeMap<String, String>,
    /// The figures of the page that could not be had this time: they stay
    /// as the copy had them.
    #[serde(skip)]
    missing: Vec<String>,
}

impl Kept {
    /// The page `id` as it is in hand, with the figures that came; `None`
    /// when it is not there.
    pub fn of(reader: &Reader, id: &str, now: OffsetDateTime) -> Option<Self> {
        let doc = reader.doc(id)?;
        let mut figures = BTreeMap::new();
        let mut missing = Vec::new();
        for src in &doc.figures {
            let ready = match reader.figures.get(src) {
                Some(Figure::Ready(checked)) => checked.source(),
                _ => None,
            };
            match ready {
                Some(svg) => drop(figures.insert(src.clone(), svg.to_string())),
                None => missing.push(src.clone()),
            }
        }
        Some(Self {
            version: VERSION,
            saved_at: now,
            page: doc.page.clone(),
            figures,
            missing,
        })
    }

    pub fn entry(&self) -> Entry {
        Entry {
            id: self.page.id.clone(),
            title: self.page.title.clone(),
            summary: self.page.summary.clone(),
            status: self.page.status_words(),
            saved_at: self.saved_at,
        }
    }
}

/// A line of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub summary: Option<String>,
    /// Its status when it was saved, in the site's words.
    pub status: Option<String>,
    pub saved_at: OffsetDateTime,
}

/// A saved page made ready to draw.
#[derive(Debug, Clone)]
pub struct Opened {
    pub arrived: Arc<Arrived>,
    pub figures: Vec<(String, Figure)>,
}

/// What the app knows of the saved pages.
#[derive(Debug, Clone, Default)]
pub struct Saved {
    /// Newest first; `None` until the folder was read.
    pub entries: Option<Vec<Entry>>,
    /// The folder is being read.
    pub loading: bool,
    /// The last page could not be written or removed.
    pub failed: bool,
    /// Counts what was asked, so that of two writes of one page the later
    /// one stays, in whatever order their threads run.
    asked: u64,
    done: Arc<Mutex<BTreeMap<String, u64>>>,
}

/// A change of the folder, to be made off the window's thread.
#[derive(Debug)]
pub struct Change {
    id: String,
    /// `None`: the page is removed.
    kept: Option<Box<Kept>>,
    asked: u64,
    done: Arc<Mutex<BTreeMap<String, u64>>>,
}

impl Saved {
    pub fn has(&self, id: &str) -> bool {
        self.entries.iter().flatten().any(|e| e.id == id)
    }

    /// Whether another page can be kept.
    pub fn full(&self) -> bool {
        self.entries.as_ref().is_some_and(|e| e.len() >= MAX_PAGES)
    }

    /// The folder was read. What the person did meanwhile stays.
    pub fn listed(&mut self, entries: Vec<Entry>) {
        self.loading = false;
        self.entries = Some(entries);
    }

    /// Puts the page in the list, and gives what is to be written.
    pub fn keep(&mut self, mut kept: Kept) -> Change {
        let entries = self.entries.get_or_insert_default();
        // A page read again keeps its place and its date in the list.
        match entries.iter_mut().find(|e| e.id == kept.page.id) {
            Some(old) => {
                kept.saved_at = old.saved_at;
                *old = kept.entry();
            }
            None => entries.insert(0, kept.entry()),
        }
        self.change(kept.page.id.clone(), Some(Box::new(kept)))
    }

    pub fn remove(&mut self, id: &str) -> Change {
        self.entries
            .iter_mut()
            .for_each(|e| e.retain(|e| e.id != id));
        self.change(id.to_string(), None)
    }

    fn change(&mut self, id: String, kept: Option<Box<Kept>>) -> Change {
        self.asked += 1;
        self.failed = false;
        Change {
            id,
            kept,
            asked: self.asked,
            done: Arc::clone(&self.done),
        }
    }
}

/// The file of a page: a digest of its id, so that no id is ever a path.
fn file_name(id: &str) -> String {
    format!("{}.json", transit_protocol::sha256_hex(id.as_bytes()))
}

fn folder(app_dir: &Path) -> PathBuf {
    app_dir.join(FOLDER)
}

impl Change {
    /// Writes or removes the file, unless a later change of the same page
    /// was made already.
    pub fn apply(mut self, app_dir: &Path) -> std::io::Result<()> {
        let mut done = self.done.lock().unwrap_or_else(|e| e.into_inner());
        if done.get(&self.id).is_some_and(|at| *at > self.asked) {
            return Ok(());
        }
        let (dir, name) = (folder(app_dir), file_name(&self.id));
        match &mut self.kept {
            Some(kept) => {
                if !kept.missing.is_empty()
                    && let Some(mut old) = read(&dir.join(&name))
                {
                    for src in std::mem::take(&mut kept.missing) {
                        if let Some(svg) = old.figures.remove(&src) {
                            kept.figures.insert(src, svg);
                        }
                    }
                }
                let bytes = serde_json::to_vec(kept).map_err(std::io::Error::other)?;
                if bytes.len() as u64 > MAX_BYTES {
                    return Err(std::io::Error::other("the page is too large to keep"));
                }
                crate::settings::make_private_dir(&dir)?;
                crate::settings::write_private(&dir, &name, &bytes)?;
            }
            None => match std::fs::remove_file(dir.join(name)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            },
        }
        done.insert(self.id, self.asked);
        Ok(())
    }
}

fn read(path: &Path) -> Option<Kept> {
    let bytes = naturae_client::fetch::read_regular_file(path, MAX_BYTES).ok()?;
    let kept: Kept = serde_json::from_slice(&bytes).ok()?;
    (kept.version == VERSION && valid_id(&kept.page.id)).then_some(kept)
}

/// The pages kept in `app_dir`, newest first. A file that is not one of
/// ours, or cannot be read, is left out and left alone.
pub fn list(app_dir: &Path) -> Vec<Entry> {
    let mut entries: Vec<Entry> = std::fs::read_dir(folder(app_dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|file| file.path().extension().is_some_and(|e| e == "json"))
        .take(MAX_PAGES)
        .filter_map(|file| {
            let kept = read(&file.path())?;
            (*file.file_name() == *file_name(&kept.page.id)).then(|| kept.entry())
        })
        .collect();
    entries.sort_by(|a, b| b.saved_at.cmp(&a.saved_at).then(a.title.cmp(&b.title)));
    entries
}

/// The page `id` as it was kept, ready to draw (a few milliseconds: not on
/// the window's thread).
pub fn open(app_dir: &Path, id: &str) -> Option<Opened> {
    let kept = read(&folder(app_dir).join(file_name(id))).filter(|k| k.page.id == id)?;
    let figures = kept
        .figures
        .into_iter()
        .filter(|(src, _)| valid_figure(src))
        .filter_map(|(src, svg)| {
            let checked = figure::check(svg.into_bytes(), FIGURE_COLUMN).ok()?;
            Some((src, Figure::Ready(checked)))
        })
        .collect();
    Some(Opened {
        arrived: Arc::new(prepare(kept.page)),
        figures,
    })
}

/// The Saved screen.
pub fn view<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let saved = &app.reading.saved;
    let mut body = column![
        inset(
            text(words::saved::ABOUT)
                .size(15)
                .line_height(1.5)
                .color(t.strong)
        ),
        space().height(16),
    ];
    let Some(entries) = &saved.entries else {
        return scroll(body.push(loading(t)), t);
    };
    if entries.is_empty() {
        body = body.push(inset(
            text(words::saved::EMPTY)
                .size(15)
                .line_height(1.5)
                .color(t.soft),
        ));
    }
    let rows = entries.iter().map(|entry| {
        let place = format!(
            "{} · {}",
            app.reading.area_name(&entry.id),
            words::saved::on(entry.saved_at, app.model.offset)
        );
        row![
            container(page_row(
                &entry.id,
                &entry.title,
                Some(place),
                entry.summary.as_deref(),
                entry.status.clone(),
                t,
            ))
            .width(Fill),
            quiet_button(
                words::saved::REMOVE.into(),
                false,
                Message::Read(Msg::Unsave(entry.id.clone())),
                t
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    });
    body = body.push(column(rows).spacing(2).max_width(LIST));
    scroll(body, t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use time::macros::datetime;

    const AT: OffsetDateTime = datetime!(2026-12-22 10:00 UTC);

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("naturae-saved-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The page with a figure, in hand.
    fn gas() -> (Reader, String) {
        let reading = crate::wiki::fixtures::reading("page-ideal-gas")
            .unwrap()
            .unwrap();
        let crate::wiki::Place::Page(id) = reading.history.current().clone() else {
            panic!("not on a page");
        };
        (reading.reader, id)
    }

    #[test]
    fn a_kept_page_comes_back_whole_with_its_figure() {
        let dir = Dir::new("whole");
        let (reader, id) = gas();
        let mut saved = Saved::default();
        assert!(list(&dir.0).is_empty());
        let kept = Kept::of(&reader, &id, AT).unwrap();
        assert_eq!(kept.figures.len(), 1);
        saved.keep(kept).apply(&dir.0).unwrap();
        assert!(saved.has(&id));
        assert_eq!(Some(list(&dir.0)), saved.entries);

        let opened = open(&dir.0, &id).expect("the page");
        assert_eq!(opened.arrived.page, reader.doc(&id).unwrap().page);
        let mut fresh = Reader::default();
        fresh.kept(&id, opened);
        let doc = fresh.doc(&id).expect("drawn with no site");
        assert!(!doc.refused && !doc.parts.is_empty());
        assert!(matches!(fresh.figures[&doc.figures[0]], Figure::Ready(_)));
        // It does not count as an answer of the site: that is still due.
        assert!(fresh.pages.get_mut(&id).unwrap().start(Instant::now()));

        // Read again a day later: the day it was saved stays.
        let again = Kept::of(&reader, &id, AT + time::Duration::DAY).unwrap();
        saved.keep(again).apply(&dir.0).unwrap();
        let kept = list(&dir.0);
        assert_eq!((kept.len(), kept[0].saved_at), (1, AT));

        // Read again when its figure could not be had: the copy's stays.
        let mut without = reader.clone();
        for figure in without.figures.values_mut() {
            *figure = Figure::Missing;
        }
        let again = Kept::of(&without, &id, AT).unwrap();
        assert!(again.figures.is_empty());
        saved.keep(again).apply(&dir.0).unwrap();
        assert_eq!(open(&dir.0, &id).unwrap().figures.len(), 1);

        saved.remove(&id).apply(&dir.0).unwrap();
        assert!(!saved.has(&id));
        assert!(list(&dir.0).is_empty() && open(&dir.0, &id).is_none());
    }

    /// The threads of two changes may run in either order.
    #[test]
    fn the_later_change_of_a_page_stays() {
        let dir = Dir::new("order");
        let (reader, id) = gas();
        let mut saved = Saved::default();
        let keep = saved.keep(Kept::of(&reader, &id, AT).unwrap());
        let remove = saved.remove(&id);
        remove.apply(&dir.0).unwrap();
        keep.apply(&dir.0).unwrap();
        assert!(list(&dir.0).is_empty());
    }

    #[test]
    fn files_that_are_not_ours_are_left_alone() {
        let dir = Dir::new("foreign");
        let (reader, id) = gas();
        let folder = folder(&dir.0);
        std::fs::create_dir_all(&folder).unwrap();
        let mut kept = Kept::of(&reader, &id, AT).unwrap();
        // A good page under another page's name.
        std::fs::write(
            folder.join("other.json"),
            serde_json::to_vec(&kept).unwrap(),
        )
        .unwrap();
        // An id that is no page id.
        kept.page.id = "../../settings".into();
        let name = file_name(&kept.page.id);
        std::fs::write(folder.join(name), serde_json::to_vec(&kept).unwrap()).unwrap();
        std::fs::write(folder.join("broken.json"), b"{").unwrap();
        assert!(list(&dir.0).is_empty());
        assert!(open(&dir.0, "../../settings").is_none());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 3);
    }
}
