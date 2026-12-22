//! What the site's reading API sends, field for field. Unknown fields are
//! ignored and optional ones may be missing, so a site that adds a field
//! does not break an installed app. A page can be written too: the app keeps
//! those the person saves.
//!
//! Sources (the site, `src/web/reader_api.rs` and `src/web/api.rs`):
//! `/api/v1/subjects`, `/api/v1/subjects/{slug}`, `/api/v1/pages/{id}`,
//! `/api/v1/popular?subject=`, `/api/v1/papers`,
//! `/api/v1/papers/{slug}?page=` and `/api/search?q=&limit=`.

use serde::{Deserialize, Serialize};

/// Where a page stands with its reviewers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    AiDraft,
    InReview,
    Reviewed,
    /// A status this version of the app does not know.
    #[serde(other)]
    Unknown,
}

impl Status {
    /// The status in the site's own words (its page template): "AI draft,
    /// not yet reviewed", "In review", "Reviewed by … on …". `reviewed_by`
    /// is the API's field of that name ("A. Reviewer on 2026-12-01").
    /// `None` for a status this version does not know: nothing is said
    /// rather than something guessed.
    pub fn words(self, reviewed_by: Option<&str>) -> Option<String> {
        match self {
            Status::AiDraft => Some("AI draft, not yet reviewed".into()),
            Status::InReview => Some("In review".into()),
            Status::Reviewed => Some(
                match reviewed_by.map(str::trim).filter(|by| !by.is_empty()) {
                    Some(by) => format!("Reviewed by {by}"),
                    None => "Reviewed".into(),
                },
            ),
            Status::Unknown => None,
        }
    }
}

/// `GET /api/v1/subjects`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Subjects {
    pub subjects: Vec<Subject>,
}

/// A subject with the sizes of its areas.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Subject {
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub page_count: u64,
    #[serde(default)]
    pub areas: Vec<AreaCount>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AreaCount {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub page_count: u64,
}

/// `GET /api/v1/subjects/{slug}`: a subject's areas and pages, in the
/// site's reading order.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SubjectOutline {
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub areas: Vec<AreaOutline>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AreaOutline {
    pub id: String,
    pub name: String,
    /// Pages directly in the area.
    #[serde(default)]
    pub pages: Vec<PageRef>,
    /// One group per sub-folder.
    #[serde(default)]
    pub groups: Vec<GroupOutline>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct GroupOutline {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub pages: Vec<PageRef>,
}

/// A page as lists name it. The site sends no status here today; the two
/// last fields are read when it does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageRef {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub status: Option<Status>,
    #[serde(default)]
    pub reviewed_by: Option<String>,
}

/// `GET /api/v1/pages/{id}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub summary: Option<String>,
    pub status: Status,
    /// "A. Reviewer on 2026-12-01", for a reviewed page.
    #[serde(default)]
    pub reviewed_by: Option<String>,
    #[serde(default)]
    pub subject: Option<SubjectRef>,
    #[serde(default)]
    pub area: Option<Named>,
    #[serde(default)]
    pub crumbs: Vec<Named>,
    pub html: String,
    #[serde(default)]
    pub headings: Vec<Heading>,
    #[serde(default)]
    pub prerequisites: Vec<PageRef>,
    #[serde(default)]
    pub leads_to: Vec<PageRef>,
    #[serde(default)]
    pub cited_by: Vec<PageRef>,
    /// The day the page last changed, when the site knows it.
    #[serde(default)]
    pub last_modified: Option<String>,
    /// How often the page was read, when the site knows it.
    #[serde(default)]
    pub views: Option<Views>,
    /// The page's address on the website, as the site says it. Shown at
    /// most; the app opens addresses it builds itself
    /// ([`crate::api::Client::page_url`]).
    #[serde(default)]
    pub url: Option<String>,
    /// How long the page takes to read, in minutes, when the site says it.
    #[serde(default)]
    pub reading_minutes: Option<u32>,
    /// The page's tags, when the site sends them.
    #[serde(default)]
    pub tags: Vec<String>,
}

impl Page {
    /// The status line of the page, in the site's words.
    pub fn status_words(&self) -> Option<String> {
        self.status.words(self.reviewed_by.as_deref())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubjectRef {
    pub slug: String,
    pub name: String,
}

/// A folder of the wiki: an area or a group under it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heading {
    pub level: u8,
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Views {
    #[serde(default)]
    pub total: u64,
    #[serde(default)]
    pub last_30_days: u64,
}

/// One row of `GET /api/v1/popular`: a page among the most read of the
/// last 30 days. The answer is a list of these, in the site's order.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Popular {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub subject: Option<SubjectRef>,
    #[serde(default)]
    pub last_30_days: u64,
    #[serde(default)]
    pub total: u64,
    #[serde(default)]
    pub status: Option<Status>,
    #[serde(default)]
    pub reviewed_by: Option<String>,
}

/// `GET /api/v1/papers`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PapersLists {
    #[serde(default)]
    pub lists: Vec<PapersListInfo>,
    /// False until the site has loaded its papers.
    #[serde(default)]
    pub loaded: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PapersListInfo {
    pub slug: String,
    pub name: String,
    /// `subject` or `area`.
    #[serde(default)]
    pub kind: Option<String>,
    /// The slug of the subject the list belongs to.
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub count: u64,
}

/// `GET /api/v1/papers/{slug}?page=`: one page of a list, newest first.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PapersList {
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub loaded: bool,
    #[serde(default)]
    pub page: u64,
    #[serde(default)]
    pub per_page: u64,
    #[serde(default)]
    pub total: u64,
    #[serde(default)]
    pub papers: Vec<Paper>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Paper {
    /// The arXiv id without a version.
    pub id: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub pdf: Option<String>,
    /// Escaped HTML, formulas as MathML.
    #[serde(default)]
    pub title_html: String,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub author_count: u64,
    #[serde(default)]
    pub abstract_html: String,
    #[serde(default)]
    pub primary: Option<String>,
    #[serde(default)]
    pub categories: Vec<String>,
    /// When the first version was submitted, RFC 3339.
    #[serde(default)]
    pub submitted: Option<String>,
}

/// `GET /api/search?q=&limit=`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SearchResults {
    #[serde(default)]
    pub results: Vec<SearchHit>,
}

/// A page found by a search. `slug` is the page's id.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SearchHit {
    pub slug: String,
    pub title: String,
    #[serde(default)]
    pub summary: Option<String>,
    /// The slug of the page's subject.
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub status: Option<Status>,
    #[serde(default)]
    pub reviewed_by: Option<String>,
}
