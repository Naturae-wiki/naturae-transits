//! "How this works": the few wiki pages offered beside the star in hand
//! (plan, decision W13).
//!
//! The list is written here by hand and is the same for every star and
//! every result: the app never chooses a page from what a search found,
//! so the card cannot suggest a discovery. Each entry has one sentence of
//! why it is there; the sentences describe the method, never a star.
//!
//! The titles are the site's. They are read from its lists
//! (`/api/v1/subjects` and the outlines of the subjects the pages are
//! in), never from the pages themselves: asking for a page counts as a
//! reading of it on the site (decision W11), and a card nobody clicked
//! must not change what the wiki shows as most read. A page the lists do
//! not have is left out. What came is kept in a small file of the app's
//! folder, so the card is there at the next start, and offline.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use naturae_wiki::api::Client;
use naturae_wiki::types::{PageRef, Status, SubjectOutline};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::Failure;
use crate::settings::{make_private_dir, private_file};

/// One page of the card: its id on the wiki, and why it is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub id: &'static str,
    pub sentence: &'static str,
}

/// At most this many links are shown.
pub const SHOWN: usize = 3;

/// The pages, in the order they are offered. When
/// `astrophysics/planetary-systems-and-exoplanets/exoplanet-detection-methods`
/// and `astrophysics/observational-foundations/magnitudes` are written,
/// they take the first places (plan, decision W13).
pub const LIST: [Entry; 3] = [
    Entry {
        id: "astrophysics/observational-foundations/celestial-coordinates",
        sentence: "Where a star is in the sky.",
    },
    Entry {
        id: "mechanics/gravitation-and-central-forces/keplers-laws",
        sentence: "Why a transit repeats.",
    },
    Entry {
        id: "mechanics/gravitation-and-central-forces/reduced-mass",
        sentence: "How two bodies orbit each other.",
    },
];

/// The card's title.
pub const TITLE: &str = "How this works";

/// The titles are asked again after this long.
pub const REFRESH: Duration = Duration::from_secs(24 * 3600);
/// After a failure, not before this long.
pub const RETRY: Duration = Duration::from_secs(600);

const FILE: &str = "explain.json";
const VERSION: u64 = 1;
/// A file larger than this is not ours.
const MAX_BYTES: u64 = 64 * 1024;

/// What the site's lists say of one page of [`LIST`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    pub id: String,
    pub title: String,
    /// The status as the site writes it (`ai_draft`, …), when its lists
    /// say it. They do not today.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed_by: Option<String>,
}

impl Known {
    fn of(page: &PageRef) -> Self {
        let status = page.status.and_then(|status| match status {
            Status::AiDraft => Some("ai_draft"),
            Status::InReview => Some("in_review"),
            Status::Reviewed => Some("reviewed"),
            Status::Unknown => None,
        });
        Self {
            id: page.id.clone(),
            title: page.title.clone(),
            status: status.map(str::to_string),
            reviewed_by: page.reviewed_by.clone(),
        }
    }

    /// The status in the site's own words, when it is known.
    pub fn status_words(&self) -> Option<String> {
        let status: Status =
            serde_json::from_value(serde_json::Value::String(self.status.clone()?)).ok()?;
        super::status_tag(Some(status), self.reviewed_by.as_deref())
    }
}

/// One link of the card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub id: String,
    /// The page's title, the site's.
    pub title: String,
    /// "AI draft, not yet reviewed", …; `None` when the site did not say.
    pub status: Option<String>,
    /// Why the page is there: the app's own sentence.
    pub sentence: &'static str,
}

/// The card: the pages of [`LIST`] the site has, in the list's order. It
/// takes nothing else: not the star, not its report.
pub fn card(known: &[Known]) -> Vec<Link> {
    LIST.iter()
        .filter_map(|entry| {
            let page = known.iter().find(|page| page.id == entry.id)?;
            let title = page.title.trim();
            (!title.is_empty()).then(|| Link {
                id: entry.id.to_string(),
                title: title.to_string(),
                status: page.status_words(),
                sentence: entry.sentence,
            })
        })
        .take(SHOWN)
        .collect()
}

fn find<'a>(outline: &'a SubjectOutline, id: &str) -> Option<&'a PageRef> {
    outline.areas.iter().find_map(|area| {
        area.pages
            .iter()
            .chain(area.groups.iter().flat_map(|group| group.pages.iter()))
            .find(|page| page.id == id)
    })
}

/// Asks the site's lists for the pages of [`LIST`]: the subjects, then
/// the outline of each subject one of the pages is in. Never a page.
pub fn fetch(client: &Client) -> Result<Vec<Known>, Failure> {
    let subjects = client.subjects().map_err(Failure::from)?.subjects;
    let mut outlines: BTreeMap<String, Option<SubjectOutline>> = BTreeMap::new();
    let mut known = Vec::new();
    for entry in LIST {
        let area = entry.id.split('/').next().unwrap_or_default();
        let Some(subject) = subjects
            .iter()
            .find(|subject| subject.areas.iter().any(|a| a.id == area))
        else {
            continue;
        };
        if !outlines.contains_key(&subject.slug) {
            let outline = client.subject(&subject.slug).map_err(Failure::from)?;
            outlines.insert(subject.slug.clone(), outline);
        }
        if let Some(Some(outline)) = outlines.get(&subject.slug)
            && let Some(page) = find(outline, entry.id)
        {
            known.push(Known::of(page));
        }
    }
    Ok(known)
}

#[derive(Serialize, Deserialize)]
struct Kept {
    version: u64,
    /// When the site answered, in seconds since 1970.
    fetched_at: i64,
    pages: Vec<Known>,
}

/// Writes what the site said to the app's folder, for this user only.
pub fn save(dir: &Path, pages: &[Known], at: OffsetDateTime) -> std::io::Result<()> {
    let kept = Kept {
        version: VERSION,
        fetched_at: at.unix_timestamp(),
        pages: pages.to_vec(),
    };
    let text = serde_json::to_vec_pretty(&kept).map_err(std::io::Error::other)?;
    make_private_dir(dir)?;
    let part = dir.join(format!("{FILE}.part"));
    let mut file = private_file(&part)?;
    file.write_all(&text)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&part, dir.join(FILE))
}

fn load(dir: &Path) -> Option<Kept> {
    let path = dir.join(FILE);
    let small = std::fs::metadata(&path).is_ok_and(|m| m.len() <= MAX_BYTES);
    let bytes = small.then(|| std::fs::read(&path).ok()).flatten()?;
    let kept: Kept = serde_json::from_slice(&bytes).ok()?;
    (kept.version == VERSION).then_some(kept)
}

/// What the app holds of the card.
#[derive(Debug, Clone, Default)]
pub struct Explain {
    /// What the site's lists said; `None` until they did once.
    pages: Option<Vec<Known>>,
    /// Not asked again before this; `None`: when the card is next shown.
    next: Option<Instant>,
    loading: bool,
}

impl Explain {
    /// The card with `pages`, never asked again (a screenshot).
    pub fn fixed(pages: Vec<Known>) -> Self {
        Self {
            pages: Some(pages),
            next: None,
            loading: true,
        }
    }

    /// What an earlier run kept in `dir`, if it did. `now` and `wall` are
    /// the same moment on the app's clock and on the calendar.
    pub fn kept(dir: &Path, now: Instant, wall: OffsetDateTime) -> Self {
        let Some(kept) = load(dir) else {
            return Self::default();
        };
        let age = wall.unix_timestamp().saturating_sub(kept.fetched_at);
        let left = u64::try_from(age)
            .ok()
            .and_then(|age| REFRESH.as_secs().checked_sub(age));
        Self {
            pages: Some(kept.pages),
            // A file from the future is as good as an old one.
            next: left.map(|left| now + Duration::from_secs(left)),
            loading: false,
        }
    }

    /// Marks the titles as being asked for, when they should be.
    pub fn start(&mut self, now: Instant) -> bool {
        let due = !self.loading && self.next.is_none_or(|next| now >= next);
        if due {
            self.loading = true;
        }
        due
    }

    /// The site answered, or did not. A failure keeps what was there.
    /// Returns what is to be written to the app's folder.
    pub fn arrived(
        &mut self,
        result: Result<Vec<Known>, Failure>,
        now: Instant,
    ) -> Option<&[Known]> {
        self.loading = false;
        match result {
            Ok(pages) => {
                self.pages = Some(pages);
                self.next = Some(now + REFRESH);
                self.pages.as_deref()
            }
            Err(_) => {
                self.next = Some(now + RETRY);
                None
            }
        }
    }

    /// The links to show: none while nothing is known.
    pub fn links(&self) -> Vec<Link> {
        self.pages.as_deref().map(card).unwrap_or_default()
    }
}

/// The card as the demo world's site would fill it, for screenshots: the
/// titles of its three pages (pages of the wiki, CC BY-SA 4.0).
pub fn fixture() -> Vec<Known> {
    let page = |id: &str, title: &str| Known {
        id: id.to_string(),
        title: title.to_string(),
        status: None,
        reviewed_by: None,
    };
    vec![
        page(LIST[0].id, "Celestial coordinates"),
        page(LIST[1].id, "Kepler's laws"),
        page(LIST[2].id, "Reduced mass"),
    ]
}
