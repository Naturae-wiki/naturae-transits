//! The wiki in the window: the Read screens beside the computing ones.
//!
//! This module holds where the person is: which of the two groups of the
//! side bar (reading or computing), and the place among the Read screens,
//! with a history to go back and forward in; and what the site said of
//! the lists those screens show. [`view`], [`home`] and [`search`] draw
//! the screens; [`page`] is a page of the wiki, read here.
//!
//! What is asked of the site, and when (plan, decision W11): the lists of
//! the screen the person is on, when they come to it, and again only when
//! they come back after [`FRESH_FOR`]; a search, 250 ms after the last
//! letter; a page and its figures, when the person opens it, and never
//! before ([`page`]).
//! [`explain`] is the one thing asked from the computing screens: the
//! titles of the pages of "How this works" on Now, from the same lists,
//! once a day.

pub mod explain;
pub mod figure;
pub mod fixtures;
pub mod flow;
pub mod home;
pub mod page;
pub mod saved;
pub mod search;
pub mod view;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use naturae_wiki::api::ApiError;
use naturae_wiki::types::{Popular, SearchHit, Status, Subject, SubjectOutline};

use search::Search;

/// A list is asked again when the person comes back to it after this
/// long (the site keeps its own answers that long).
pub const FRESH_FOR: Duration = Duration::from_secs(60);

/// The two groups of the side bar (plan, decision W12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// The wiki: Home, Search, Saved.
    Read,
    /// The volunteer computing: Now, My stars, Signals, This computer.
    Compute,
}

impl Group {
    /// The name the settings file keeps.
    pub fn key(self) -> &'static str {
        match self {
            Group::Read => "read",
            Group::Compute => "compute",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "read" => Some(Group::Read),
            "compute" => Some(Group::Compute),
            _ => None,
        }
    }
}

/// The group the window opens on: the one used last; at the first run,
/// reading if this computer is not connected and computing if it is.
pub fn opening_group(last: Option<Group>, linked: bool) -> Group {
    last.unwrap_or(if linked { Group::Compute } else { Group::Read })
}

/// A place among the Read screens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// The subjects and the most read pages.
    Home,
    /// One subject, by its slug: its areas and pages.
    Subject(String),
    Search,
    Saved,
    /// A page of the wiki, by its id, read in the window.
    Page(String),
}

impl Place {
    /// The entries of the side bar, in order.
    pub const LISTED: [Place; 3] = [Place::Home, Place::Search, Place::Saved];
}

/// The most places kept to go back to.
const HISTORY_CAP: usize = 100;

/// Where the person has been among the Read screens, to go back and
/// forward (the buttons, and Cmd/Ctrl-[ and ]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History {
    places: Vec<Place>,
    at: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            places: vec![Place::Home],
            at: 0,
        }
    }
}

impl History {
    pub fn current(&self) -> &Place {
        &self.places[self.at]
    }

    /// Goes to `place`; what was ahead is forgotten. Going where one
    /// already is adds nothing.
    pub fn go(&mut self, place: Place) {
        if *self.current() == place {
            return;
        }
        self.places.truncate(self.at + 1);
        self.places.push(place);
        if self.places.len() > HISTORY_CAP {
            let extra = self.places.len() - HISTORY_CAP;
            self.places.drain(..extra);
        }
        self.at = self.places.len() - 1;
    }

    /// The entry of the side bar to highlight: a subject is under Home; a
    /// page under Search or Saved when the person came to it from there
    /// (through other pages too), under nothing otherwise.
    pub fn entry(&self) -> Option<Place> {
        match self.current() {
            Place::Subject(_) => Some(Place::Home),
            Place::Page(_) => self.places[..self.at]
                .iter()
                .rev()
                .find(|place| !matches!(place, Place::Page(_)))
                .filter(|place| matches!(place, Place::Search | Place::Saved))
                .cloned(),
            other => Some(other.clone()),
        }
    }

    /// The place one step back, if there is one.
    pub fn previous(&self) -> Option<&Place> {
        self.at.checked_sub(1).map(|i| &self.places[i])
    }

    pub fn can_back(&self) -> bool {
        self.at > 0
    }

    pub fn can_forward(&self) -> bool {
        self.at + 1 < self.places.len()
    }

    /// One place back; `false` when there is none.
    pub fn back(&mut self) -> bool {
        let can = self.can_back();
        if can {
            self.at -= 1;
        }
        can
    }

    /// One place forward; `false` when there is none.
    pub fn forward(&mut self) -> bool {
        let can = self.can_forward();
        if can {
            self.at += 1;
        }
        can
    }
}

/// Why a list could not be had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The site could not be reached.
    Offline,
    /// The site asked to wait.
    Busy,
    /// The site answered something this version cannot use.
    Other,
}

impl From<ApiError> for Failure {
    fn from(error: ApiError) -> Self {
        match error {
            ApiError::Network(_) => Failure::Offline,
            ApiError::Busy { .. } => Failure::Busy,
            ApiError::Http { .. } | ApiError::Protocol(_) | ApiError::BadArgument(_) => {
                Failure::Other
            }
        }
    }
}

/// A list of the site: what came last, when, and whether it is being
/// asked for. A failed refresh keeps what came before.
#[derive(Debug, Clone)]
pub struct Loaded<T> {
    pub value: Option<T>,
    /// When `value` came.
    pub at: Option<Instant>,
    pub loading: bool,
    /// Why the last request gave nothing.
    pub failure: Option<Failure>,
}

impl<T> Default for Loaded<T> {
    fn default() -> Self {
        Self {
            value: None,
            at: None,
            loading: false,
            failure: None,
        }
    }
}

impl<T> Loaded<T> {
    /// A list that came at `at`.
    pub fn ready(value: T, at: Instant) -> Self {
        Self {
            value: Some(value),
            at: Some(at),
            loading: false,
            failure: None,
        }
    }

    /// Marks the list as being asked for, when it should be: never had,
    /// failed, or older than [`FRESH_FOR`]. `false` when there is nothing
    /// to ask.
    pub fn start(&mut self, now: Instant) -> bool {
        let old = self
            .at
            .is_none_or(|at| now.saturating_duration_since(at) >= FRESH_FOR);
        let wanted = !self.loading && (old || self.failure.is_some());
        if wanted {
            self.loading = true;
        }
        wanted
    }

    pub fn arrived(&mut self, result: Result<T, Failure>, now: Instant) {
        self.loading = false;
        match result {
            Ok(value) => {
                self.value = Some(value);
                self.at = Some(now);
                self.failure = None;
            }
            Err(failure) => self.failure = Some(failure),
        }
    }
}

/// What the Read screens hold.
#[derive(Debug, Clone, Default)]
pub struct Reading {
    pub history: History,
    /// The subjects, in the site's order.
    pub subjects: Loaded<Vec<Subject>>,
    /// The most read pages, in the site's order.
    pub popular: Loaded<Vec<Popular>>,
    /// The subjects opened, by slug; `None` for one the site does not have.
    pub outlines: BTreeMap<String, Loaded<Option<SubjectOutline>>>,
    pub search: Search,
    /// The pages opened, their formulas and figures.
    pub reader: page::Reader,
    /// The pages kept on this computer.
    pub saved: saved::Saved,
    /// The address of a page the browser could not be opened on.
    pub unopened: Option<String>,
}

impl Reading {
    /// Whether an answer of the site is awaited.
    pub fn busy(&self) -> bool {
        self.subjects.loading
            || self.popular.loading
            || self.outlines.values().any(|outline| outline.loading)
            || self.search.waiting()
            || self.search.searching
            || self.reader.busy()
    }

    /// The name of the area a page is in, for the line under its title:
    /// from the subjects when they are known, from the id otherwise.
    pub fn area_name(&self, page_id: &str) -> String {
        let area = page_id.split('/').next().unwrap_or_default();
        self.subjects
            .value
            .iter()
            .flatten()
            .flat_map(|subject| &subject.areas)
            .find(|a| a.id == area)
            .map(|a| a.name.clone())
            .unwrap_or_else(|| humanise(area))
    }

    /// The label at the head of a Read screen: for a page, its subject
    /// when the site said it.
    pub fn head_label(&self, place: &Place) -> &str {
        if let Place::Page(id) = place
            && let Some(subject) = self.reader.doc(id).and_then(|d| d.page.subject.as_ref())
        {
            return &subject.name;
        }
        crate::text::place(place)
    }

    /// The name a back link gives `place`: a page's title, a subject's
    /// name, else the side bar's name.
    pub fn back_label(&self, place: &Place) -> String {
        match place {
            Place::Page(id) => self
                .reader
                .doc(id)
                .map_or_else(|| crate::text::BACK.to_string(), |d| d.page.title.clone()),
            Place::Subject(slug) => self.subject_name(slug),
            other => crate::text::place(other).to_string(),
        }
    }

    /// The name of a subject, by its slug.
    pub fn subject_name(&self, slug: &str) -> String {
        self.subjects
            .value
            .iter()
            .flatten()
            .find(|subject| subject.slug == slug)
            .map(|subject| subject.name.clone())
            .unwrap_or_else(|| humanise(slug))
    }
}

/// A slug as a name: "classical-field-theory" is "Classical field theory".
pub fn humanise(slug: &str) -> String {
    let words = slug.replace('-', " ");
    let mut letters = words.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    }
}

/// The small tag of a page in a list: its status in the site's own words
/// (plan, decision W7). `None` when the list does not say the status, or
/// says one this version does not know: no tag rather than a guess.
pub fn status_tag(status: Option<Status>, reviewed_by: Option<&str>) -> Option<String> {
    status?.words(reviewed_by)
}

/// What happens on the Read screens.
#[derive(Debug, Clone)]
pub enum Msg {
    /// A click on an entry of the side bar or on a subject.
    Go(Place),
    Back,
    Forward,
    /// The person typed in the search field.
    Typed(String),
    /// The clock of the search field: a search starts 250 ms after the
    /// last letter.
    SearchTick,
    /// Enter in the search field: the first result is opened.
    Submit,
    /// A click on a page, by its id: it opens in the window.
    Open(String),
    /// A click on a link of the page on screen: its target as the page
    /// wrote it.
    Link(String),
    /// A click on a heading in the contents: the page scrolls to it.
    Anchor(String),
    /// The page was scrolled: how far down it is now.
    Scrolled(f32),
    /// The person's word on a link that leaves the wiki: open it in the
    /// browser, or not.
    Outside(bool),
    /// "Open in browser": the page on screen, on the website.
    Browse,
    /// "Copy link": the address of the page on screen, on the website.
    CopyLink,
    /// "Save": the page on screen is kept on this computer.
    Save,
    /// "Remove": the page of this id is kept no longer.
    Unsave(String),
    /// The saved pages, as the folder has them.
    SavedList(Vec<saved::Entry>),
    /// A page or its removal was written, or could not be.
    SavedWritten(bool),
    /// The page of this id, from this computer.
    Kept(String, Option<saved::Opened>),
    /// The site's answer for the page opened as this id.
    Page(String, Result<Option<Arc<page::Arrived>>, Failure>),
    /// A figure came (its address in the page), or could not be had.
    Figure(String, Option<figure::Checked>),
    /// "Try again", after a list could not be had.
    Again,
    Subjects(Result<Vec<Subject>, Failure>),
    Popular(Result<Vec<Popular>, Failure>),
    Outline(String, Result<Option<SubjectOutline>, Failure>),
    /// The answer to the search of this number.
    Found(u64, Result<Vec<SearchHit>, Failure>),
    /// The browser was asked for a page: `None` when it opened, the
    /// address when it could not.
    Browser(Option<String>),
}
