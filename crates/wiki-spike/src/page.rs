//! `GET /api/v1/pages/{id}`, the fields this reader uses.

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct Page {
    pub id: String,
    pub title: String,
    pub summary: Option<String>,
    /// `ai_draft`, `in_review` or `reviewed`.
    pub status: String,
    pub reviewed_by: Option<String>,
    pub subject: Option<Named>,
    pub crumbs: Vec<Crumb>,
    pub html: String,
    pub headings: Vec<Heading>,
    pub prerequisites: Vec<PageRef>,
    pub leads_to: Vec<PageRef>,
    pub cited_by: Vec<PageRef>,
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Named {
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Crumb {
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Heading {
    pub level: u8,
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PageRef {
    pub id: String,
    pub title: String,
}

impl Page {
    /// The status line, worded as on the website's page.
    pub fn status_line(&self) -> String {
        match self.status.as_str() {
            "ai_draft" => "AI draft, not yet reviewed".into(),
            "in_review" => "In review".into(),
            "reviewed" => match &self.reviewed_by {
                Some(by) => format!("Reviewed by {by}"),
                None => "Reviewed".into(),
            },
            other => other.to_string(),
        }
    }
}
