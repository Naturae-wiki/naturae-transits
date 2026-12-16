//! The client of the site's reading API.
//!
//! Rules it keeps (plan, decision W11):
//!
//! - one site, [`SITE`] (tests and the demo build may name a site on this
//!   computer); no redirect is followed, except a page that moved, and then
//!   only to another page of the same site;
//! - one `User-Agent`, [`USER_AGENT`], with no crawler word and nothing
//!   about the person or the computer;
//! - at most [`FOREGROUND_AT_ONCE`] requests at once for what the person
//!   asked for, and one every [`BACKGROUND_EVERY`] for anything else;
//! - after a `429` or a `503` nothing is asked until the site's
//!   `Retry-After` has passed;
//! - every request has a timeout and every answer a size cap.
//!
//! Asking for a page can count as a reading of it on the site
//! (`GET /api/v1/pages/{id}`, once per reader, page and day). The client
//! never asks for a page by itself: callers ask only when the person opens
//! one.

use std::fmt;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;

use crate::types::{
    Page, PapersList, PapersLists, Popular, SearchResults, SubjectOutline, Subjects,
};

/// The site. Never taken from an answer.
pub const SITE: &str = "https://naturae.wiki/";

/// How the app names itself to the site when it reads the wiki.
pub const USER_AGENT: &str = concat!("Naturae-desktop/", env!("CARGO_PKG_VERSION"));

/// How the command-line program names itself to the site when it reads the
/// wiki (see [`Client::named`]).
pub const CLI_USER_AGENT: &str = concat!("Naturae-cli/", env!("CARGO_PKG_VERSION"));

/// Requests at once for what the person asked for.
pub const FOREGROUND_AT_ONCE: usize = 4;
/// The least time between two background requests.
pub const BACKGROUND_EVERY: Duration = Duration::from_secs(1);
/// The most results a search may ask for (the site's own cap).
pub const SEARCH_LIMIT: u32 = 20;

/// Overall time allowed for one request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// Largest answer read for a list, and for a page (its HTML is about
/// 65 kB today; the largest is far below this).
const MAX_LIST_BYTES: u64 = 1 << 20;
const MAX_PAGE_BYTES: u64 = 4 << 20;
/// The wait after a `429` or `503` that names none, and the longest wait
/// the site may ask for.
const DEFAULT_RETRY: Duration = Duration::from_secs(30);
const MAX_RETRY: Duration = Duration::from_secs(3600);
/// How often a moved page is followed.
const MAX_MOVES: usize = 3;
/// The longest page id and query accepted.
const MAX_ID_BYTES: usize = 300;
const MAX_QUERY_BYTES: usize = 200;

const PAGES: &str = "api/v1/pages/";
/// Where the site keeps the figures of its pages, and the most one weighs.
const FIGURES: &str = "figures/";
const MAX_FIGURE_BYTES: u64 = 2 << 20;

/// A request that gave no answer to use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiError {
    /// The request did not complete (connection, timeout, TLS).
    Network(String),
    /// The site asked to wait (`429` or `503`); nothing is asked of it
    /// before `retry_in` has passed.
    Busy { retry_in: Duration },
    /// The site answered with another error status.
    Http { status: u16 },
    /// The answer is not what the API promises (too large, not JSON, a
    /// redirect to somewhere else).
    Protocol(String),
    /// The id, slug or address given is not one the site can have.
    BadArgument(String),
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::Network(why) => write!(f, "the site could not be reached: {why}"),
            ApiError::Busy { retry_in } => write!(
                f,
                "the site asked to wait {} s before the next request",
                retry_in.as_secs().max(1)
            ),
            ApiError::Http { status } => write!(f, "the site answered {status}"),
            ApiError::Protocol(why) => write!(f, "unexpected answer from the site: {why}"),
            ApiError::BadArgument(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for ApiError {}

/// The clock and the wait of the client (tests hand in their own, so
/// nothing sleeps).
#[derive(Clone)]
pub struct Clock {
    pub now: Arc<dyn Fn() -> Instant + Send + Sync>,
    pub sleep: Arc<dyn Fn(Duration) + Send + Sync>,
}

impl Clock {
    pub fn real() -> Self {
        Self {
            now: Arc::new(Instant::now),
            sleep: Arc::new(std::thread::sleep),
        }
    }
}

/// Who asked: the person, just now, or the app by itself (a refresh of the
/// page on screen, a page being saved for offline reading).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lane {
    Foreground,
    Background,
}

/// A page, with the id the site has it under now: not the id asked for
/// when the page moved.
#[derive(Debug, Clone, PartialEq)]
pub struct Fetched {
    pub id: String,
    pub page: Page,
}

/// At most `free` holders at once.
struct Slots {
    free: Mutex<usize>,
    freed: Condvar,
}

struct Slot<'a>(&'a Slots);

impl Slots {
    fn new(n: usize) -> Self {
        Self {
            free: Mutex::new(n),
            freed: Condvar::new(),
        }
    }

    fn take(&self) -> Slot<'_> {
        let mut free = self.free.lock().unwrap_or_else(|e| e.into_inner());
        while *free == 0 {
            free = self.freed.wait(free).unwrap_or_else(|e| e.into_inner());
        }
        *free -= 1;
        Slot(self)
    }
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        *self.0.free.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        self.0.freed.notify_one();
    }
}

/// The reading API of one site.
pub struct Client {
    base: String,
    agent: ureq::Agent,
    clock: Clock,
    foreground: Slots,
    /// When the last background request started. Held while waiting, so
    /// background requests go one after the other.
    background: Mutex<Option<Instant>>,
    /// Until when the site asked not to be asked.
    busy_until: Mutex<Option<Instant>>,
    /// The `User-Agent` sent: [`USER_AGENT`] unless [`Client::named`].
    user_agent: &'static str,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

/// `http://127.0.0.1:<port>/`, the only plain-HTTP site ever accepted.
#[cfg(any(test, feature = "e2e", feature = "local-server"))]
fn is_loopback_base(base: &str) -> bool {
    base.strip_prefix("http://127.0.0.1:")
        .and_then(|rest| rest.strip_suffix('/'))
        .filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|p| p.parse::<u16>().ok())
        .is_some_and(|p| p != 0)
}

/// Settings of every agent: no redirects, timeouts, and every status
/// returned as an answer, so that each is checked here.
fn agent_config() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(REQUEST_TIMEOUT))
        .timeout_connect(Some(Duration::from_secs(15)))
}

#[cfg(any(test, feature = "e2e", feature = "local-server"))]
fn local_agent(base: &str) -> Result<ureq::Agent, ApiError> {
    if !is_loopback_base(base) {
        return Err(ApiError::BadArgument(format!(
            "the site must be {SITE} (or a test site on this computer)"
        )));
    }
    // Plain HTTP, never through a proxy.
    Ok(agent_config().proxy(None).build().into())
}

#[cfg(not(any(test, feature = "e2e", feature = "local-server")))]
fn local_agent(_base: &str) -> Result<ureq::Agent, ApiError> {
    Err(ApiError::BadArgument(format!("the site must be {SITE}")))
}

/// Whether `id` can be a page id, a folder id or a slug of the site:
/// lower-case words joined by `-`, in segments joined by `/` (the content
/// repository's own rule). Anything else never reaches an address.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_BYTES
        && id.split('/').all(|segment| {
            !segment.is_empty()
                && !segment.starts_with('-')
                && !segment.ends_with('-')
                && segment
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

/// Whether `src` can be the address of a figure of the site, as a page
/// writes it: `/figures/`, folders named as page ids are, and a file
/// ending in `.svg`. Anything else is never asked for.
pub fn valid_figure(src: &str) -> bool {
    src.strip_prefix('/')
        .and_then(|path| path.strip_prefix(FIGURES))
        .and_then(|path| path.strip_suffix(".svg"))
        .is_some_and(valid_id)
}

fn checked<'a>(what: &str, id: &'a str) -> Result<&'a str, ApiError> {
    if valid_id(id) {
        Ok(id)
    } else {
        Err(ApiError::BadArgument(format!("not a {what} of the site")))
    }
}

/// `text` for a query string: everything but letters, digits and `-._~`
/// as `%XX`.
fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The wait a `Retry-After` header asks for: a number of seconds. A date,
/// or nothing, is the default wait; no wait is longer than an hour.
fn retry_after(header: Option<&str>) -> Duration {
    header
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(DEFAULT_RETRY)
        .min(MAX_RETRY)
}

/// What one request gave.
enum Answer {
    Ok(Vec<u8>),
    NotFound,
    /// `308`, with its `Location`.
    Moved(String),
}

impl Client {
    /// A client for `base`, which must be [`SITE`] (or, in tests and the
    /// demo build, `http://127.0.0.1:<port>/`).
    pub fn new(base: &str) -> Result<Self, ApiError> {
        Self::with_clock(base, Clock::real())
    }

    /// The same, with the clock and the wait handed in.
    pub fn with_clock(base: &str, clock: Clock) -> Result<Self, ApiError> {
        let agent = if base == SITE {
            agent_config().https_only(true).build().into()
        } else {
            local_agent(base)?
        };
        Ok(Self {
            base: base.to_string(),
            agent,
            clock,
            foreground: Slots::new(FOREGROUND_AT_ONCE),
            background: Mutex::new(None),
            busy_until: Mutex::new(None),
            user_agent: USER_AGENT,
        })
    }

    /// The same client, naming itself `user_agent` instead of
    /// [`USER_AGENT`]: one of this crate's constants, never anything about
    /// the person or the computer.
    pub fn named(mut self, user_agent: &'static str) -> Self {
        self.user_agent = user_agent;
        self
    }

    /// The site this client reads, with its trailing slash.
    pub fn base(&self) -> &str {
        &self.base
    }

    /// The address of a page on the website, for the browser: the site's
    /// base and the page's id, never an address from an answer. `None` for
    /// an id the site cannot have.
    pub fn page_url(&self, id: &str) -> Option<String> {
        page_url(&self.base, id)
    }

    /// How long the site still asks to be left alone, if it does.
    pub fn busy_for(&self) -> Option<Duration> {
        let until = (*self.busy_until.lock().unwrap_or_else(|e| e.into_inner()))?;
        let left = until.saturating_duration_since((self.clock.now)());
        (!left.is_zero()).then_some(left)
    }

    /// One GET of `path` (under the base).
    fn get(&self, path: &str, lane: Lane, cap: u64) -> Result<Answer, ApiError> {
        if let Some(retry_in) = self.busy_for() {
            return Err(ApiError::Busy { retry_in });
        }
        let _slot;
        let _turn;
        match lane {
            Lane::Foreground => _slot = self.foreground.take(),
            Lane::Background => {
                // One after the other, a second apart from start to start.
                let mut last = self.background.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(at) = *last {
                    let since = (self.clock.now)().saturating_duration_since(at);
                    if since < BACKGROUND_EVERY {
                        (self.clock.sleep)(BACKGROUND_EVERY - since);
                    }
                }
                *last = Some((self.clock.now)());
                _turn = last;
            }
        }
        let url = format!("{}{path}", self.base);
        let mut response = self
            .agent
            .get(&url)
            .header("User-Agent", self.user_agent)
            .header(
                "Accept",
                if path.starts_with(FIGURES) {
                    "image/svg+xml"
                } else {
                    "application/json"
                },
            )
            .call()
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let status = response.status().as_u16();
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        match status {
            200 => {}
            404 => return Ok(Answer::NotFound),
            308 => {
                return header("location")
                    .map(Answer::Moved)
                    .ok_or_else(|| ApiError::Protocol("a move with no new address".into()));
            }
            429 | 503 => {
                let retry_in = retry_after(header("retry-after").as_deref());
                *self.busy_until.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some((self.clock.now)() + retry_in);
                return Err(ApiError::Busy { retry_in });
            }
            300..400 => {
                return Err(ApiError::Protocol(
                    "the site answered with a redirect, which is not followed".into(),
                ));
            }
            _ => return Err(ApiError::Http { status }),
        }
        let bytes = response
            .body_mut()
            .with_config()
            .limit(cap)
            .read_to_vec()
            .map_err(|e| match e {
                ureq::Error::BodyExceedsLimit(_) => {
                    ApiError::Protocol(format!("an answer larger than {cap} bytes"))
                }
                other => ApiError::Network(other.to_string()),
            })?;
        Ok(Answer::Ok(bytes))
    }

    /// A list: JSON, or `None` for `404`.
    fn list<T: DeserializeOwned>(&self, path: &str) -> Result<Option<T>, ApiError> {
        match self.get(path, Lane::Foreground, MAX_LIST_BYTES)? {
            Answer::Ok(bytes) => parse(&bytes).map(Some),
            Answer::NotFound => Ok(None),
            Answer::Moved(_) => Err(ApiError::Protocol(
                "the site answered with a redirect, which is not followed".into(),
            )),
        }
    }

    /// `GET /api/v1/subjects`: every subject, in the site's order.
    pub fn subjects(&self) -> Result<Subjects, ApiError> {
        self.list("api/v1/subjects")?
            .ok_or(ApiError::Http { status: 404 })
    }

    /// `GET /api/v1/subjects/{slug}`: a subject's areas and pages; `None`
    /// for a subject the site does not have.
    pub fn subject(&self, slug: &str) -> Result<Option<SubjectOutline>, ApiError> {
        let slug = checked("subject", slug)?;
        self.list(&format!("api/v1/subjects/{slug}"))
    }

    /// `GET /api/v1/popular?subject=`: the most read pages of the last 30
    /// days, in the site's order; `None` for a subject the site does not
    /// have.
    pub fn popular(&self, subject: Option<&str>) -> Result<Option<Vec<Popular>>, ApiError> {
        match subject {
            None => self.list("api/v1/popular"),
            Some(slug) => {
                let slug = checked("subject", slug)?;
                self.list(&format!("api/v1/popular?subject={slug}"))
            }
        }
    }

    /// `GET /api/v1/papers`: the lists of papers.
    pub fn papers(&self) -> Result<PapersLists, ApiError> {
        self.list("api/v1/papers")?
            .ok_or(ApiError::Http { status: 404 })
    }

    /// `GET /api/v1/papers/{slug}?page=`: one page of a list (from 1);
    /// `None` for a list the site does not have.
    pub fn papers_list(&self, slug: &str, page: u32) -> Result<Option<PapersList>, ApiError> {
        let slug = checked("list of papers", slug)?;
        self.list(&format!("api/v1/papers/{slug}?page={}", page.max(1)))
    }

    /// `GET /api/search?q=&limit=`: pages matching `query`, best first.
    /// An empty query asks nothing and finds nothing.
    pub fn search(&self, query: &str, limit: u32) -> Result<SearchResults, ApiError> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(SearchResults {
                results: Vec::new(),
            });
        }
        if query.len() > MAX_QUERY_BYTES {
            return Err(ApiError::BadArgument("the search is too long".into()));
        }
        let limit = limit.clamp(1, SEARCH_LIMIT);
        self.list(&format!(
            "api/search?q={}&limit={limit}",
            percent_encode(query)
        ))?
        .ok_or(ApiError::Http { status: 404 })
    }

    /// `GET /api/v1/pages/{id}`, because the person opened the page: the
    /// site may count it as a reading. `None` for a page the site does not
    /// have. A page that moved is followed to its new id, which comes back
    /// with it.
    pub fn page(&self, id: &str) -> Result<Option<Fetched>, ApiError> {
        self.page_in(id, Lane::Foreground)
    }

    /// The same, in the lane given. The background lane is for a refresh
    /// of the page on screen and for pages being saved; it is never a way
    /// to fetch pages the person did not ask for.
    pub fn page_in(&self, id: &str, lane: Lane) -> Result<Option<Fetched>, ApiError> {
        let mut id = checked("page", id)?.to_string();
        for _ in 0..=MAX_MOVES {
            match self.get(&format!("{PAGES}{id}"), lane, MAX_PAGE_BYTES)? {
                Answer::Ok(bytes) => {
                    let page: Page = parse(&bytes)?;
                    return Ok(Some(Fetched { id, page }));
                }
                Answer::NotFound => return Ok(None),
                Answer::Moved(location) => {
                    // Only to another page of this site, as a plain path.
                    let to = location
                        .strip_prefix('/')
                        .and_then(|l| l.strip_prefix(PAGES))
                        .filter(|to| valid_id(to) && *to != id)
                        .ok_or_else(|| {
                            ApiError::Protocol("a page moved to somewhere that is no page".into())
                        })?;
                    id = to.to_string();
                }
            }
        }
        Err(ApiError::Protocol("a page moved too many times".into()))
    }

    /// A figure of a page the person opened, by the address the page
    /// gives it (`/figures/….svg`): its SVG. `None` for a figure the site
    /// does not have. The site counts no reading for it.
    pub fn figure(&self, src: &str) -> Result<Option<Vec<u8>>, ApiError> {
        if !valid_figure(src) {
            return Err(ApiError::BadArgument("not a figure of the site".into()));
        }
        match self.get(&src[1..], Lane::Foreground, MAX_FIGURE_BYTES)? {
            Answer::Ok(bytes) => Ok(Some(bytes)),
            Answer::NotFound => Ok(None),
            Answer::Moved(_) => Err(ApiError::Protocol(
                "the site answered with a redirect, which is not followed".into(),
            )),
        }
    }
}

/// The address of the page `id` on the website at `base`.
pub fn page_url(base: &str, id: &str) -> Option<String> {
    valid_id(id).then(|| format!("{base}{id}"))
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, ApiError> {
    serde_json::from_slice(bytes)
        .map_err(|e| ApiError::Protocol(format!("not the JSON expected ({e})")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_figures_of_the_site_are_asked_for() {
        assert!(valid_figure(
            "/figures/thermodynamics/first-law/four-processes.svg"
        ));
        for other in [
            "figures/a/b.svg",
            "/figures/a/b.png",
            "/figures/../account.svg",
            "/figures/a/b.svg?x=1",
            "/figures/.svg",
            "//elsewhere.example/figures/a.svg",
            "https://elsewhere.example/figures/a.svg",
            "/api/v1/pages/a.svg",
            "",
        ] {
            assert!(!valid_figure(other), "{other}");
        }
        let client = Client::new("http://127.0.0.1:9/").unwrap();
        assert!(matches!(
            client.figure("/account.svg"),
            Err(ApiError::BadArgument(_))
        ));
    }

    #[test]
    fn only_the_site_or_a_loopback_site() {
        assert!(Client::new(SITE).is_ok());
        assert!(Client::new("http://127.0.0.1:8080/").is_ok());
        for other in [
            "http://naturae.wiki/",
            "https://naturae.wiki",
            "https://example.org/",
            "http://localhost:8080/",
            "http://127.0.0.1:8080",
            "http://127.0.0.1:0/",
            "http://127.0.0.1:8080/x/",
            "http://127.0.0.1.example.org:80/",
        ] {
            assert!(Client::new(other).is_err(), "{other}");
        }
    }

    #[test]
    fn ids_are_plain_paths() {
        for good in ["physics", "mechanics/kinematics/velocity", "a1/b-2"] {
            assert!(valid_id(good), "{good}");
        }
        for bad in [
            "",
            "/a",
            "a/",
            "a//b",
            "A",
            "a b",
            "..",
            "a/../b",
            "a?b",
            "a#b",
            "a%2fb",
            "-a",
            "a-",
            "https://example.org",
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
        assert!(!valid_id(&"a/".repeat(200)));
    }

    #[test]
    fn queries_are_encoded() {
        assert_eq!(percent_encode("kepler's laws"), "kepler%27s%20laws");
        assert_eq!(percent_encode("a&limit=99#x"), "a%26limit%3D99%23x");
        assert_eq!(percent_encode("è"), "%C3%A8");
    }

    #[test]
    fn retry_after_is_seconds_with_bounds() {
        assert_eq!(retry_after(Some("7")), Duration::from_secs(7));
        assert_eq!(retry_after(Some(" 120 ")), Duration::from_secs(120));
        assert_eq!(retry_after(Some("999999")), MAX_RETRY);
        assert_eq!(retry_after(None), DEFAULT_RETRY);
        assert_eq!(
            retry_after(Some("Wed, 21 Oct 2026 07:28:00 GMT")),
            DEFAULT_RETRY
        );
    }

    #[test]
    fn four_at_once_and_no_more() {
        let slots = Arc::new(Slots::new(FOREGROUND_AT_ONCE));
        let held: Vec<_> = (0..FOREGROUND_AT_ONCE).map(|_| slots.take()).collect();
        let (tx, rx) = std::sync::mpsc::channel();
        let other = Arc::clone(&slots);
        std::thread::spawn(move || {
            let _slot = other.take();
            let _ = tx.send(());
        });
        // The fifth waits while four are held.
        assert!(rx.recv_timeout(Duration::from_millis(150)).is_err());
        drop(held);
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
    }
}
