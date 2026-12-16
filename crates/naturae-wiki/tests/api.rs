//! The reading API's types against answers of the demo world's site
//! (`tests/fixtures/`, see its CREDITS.txt), and the client against an HTTP
//! stub on this computer. Nothing here asks anything of naturae.wiki.

#[path = "../../naturae-client/tests/support/http_stub.rs"]
mod http_stub;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use http_stub::{Reply, Stub};
use naturae_wiki::api::{self, ApiError, Client, Clock, Lane};
use naturae_wiki::types::{
    Page, PapersList, PapersLists, Popular, SearchResults, Status, SubjectOutline, Subjects,
};

fn fixture(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

const KEPLER: &str = "mechanics/gravitation-and-central-forces/keplers-laws";
const KEPLER_PATH: &str = "/api/v1/pages/mechanics/gravitation-and-central-forces/keplers-laws";

// ------------------------------------------------------------------ types

#[test]
fn page_fixture_parses() {
    let page: Page = serde_json::from_str(&fixture("page-keplers-laws.json")).unwrap();
    assert_eq!(page.id, KEPLER);
    assert_eq!(page.title, "Kepler's laws");
    assert!(
        page.summary
            .as_deref()
            .unwrap()
            .starts_with("Three empirical laws")
    );
    assert_eq!(page.status, Status::AiDraft);
    assert_eq!(page.reviewed_by, None);
    assert_eq!(page.subject.as_ref().unwrap().slug, "physics");
    assert_eq!(page.subject.as_ref().unwrap().name, "Physics");
    let area = page.area.as_ref().unwrap();
    assert_eq!(
        (area.id.as_str(), area.name.as_str()),
        ("mechanics", "Mechanics")
    );
    assert_eq!(page.crumbs.len(), 2);
    assert_eq!(
        page.crumbs[1].id,
        "mechanics/gravitation-and-central-forces"
    );
    assert_eq!(page.crumbs[1].name, "Gravitation and central forces");
    assert!(page.html.contains("<h2"));
    assert!(page.html.contains("application/x-tex"));
    assert_eq!(page.headings[0].id, "the-three-laws");
    assert_eq!(page.headings[0].level, 2);
    assert_eq!(page.headings[0].text, "The three laws");
    // The two pages Kepler's laws builds on are in the demo wiki.
    let builds_on: Vec<&str> = page.prerequisites.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        builds_on,
        [
            "mechanics/gravitation-and-central-forces/universal-gravitation",
            "mechanics/angular-momentum/conservation-of-angular-momentum"
        ]
    );
    assert_eq!(page.last_modified, None);
    let views = page.views.unwrap();
    assert!(views.total >= views.last_30_days && views.last_30_days > 0);
    assert!(page.url.as_deref().unwrap().ends_with(KEPLER));
    assert_eq!(
        page.status_words().as_deref(),
        Some("AI draft, not yet reviewed")
    );
}

#[test]
fn every_status_is_read_and_worded_as_the_site_does() {
    let reviewed: Page = serde_json::from_str(&fixture("page-clausius-statement.json")).unwrap();
    assert_eq!(reviewed.status, Status::Reviewed);
    assert_eq!(
        reviewed.status_words().as_deref(),
        Some("Reviewed by A. Reviewer on 2026-12-01")
    );
    assert_eq!(reviewed.cited_by.len(), 2);
    let in_review: Page = serde_json::from_str(&fixture("page-ideal-gas-processes.json")).unwrap();
    assert_eq!(in_review.status, Status::InReview);
    assert_eq!(in_review.status_words().as_deref(), Some("In review"));
    assert_eq!(Status::Reviewed.words(None).as_deref(), Some("Reviewed"));
    assert_eq!(
        Status::Reviewed.words(Some("  ")).as_deref(),
        Some("Reviewed")
    );
    assert_eq!(Status::Unknown.words(None), None);
}

#[test]
fn list_fixtures_parse() {
    let subjects: Subjects = serde_json::from_str(&fixture("subjects.json")).unwrap();
    let names: Vec<&str> = subjects.subjects.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Mathematics",
            "Physics",
            "Chemistry",
            "Biology",
            "Astronomy",
            "Earth Science",
            "Medicine"
        ]
    );
    let physics = &subjects.subjects[1];
    assert_eq!(physics.slug, "physics");
    assert_eq!(physics.page_count, 10);
    assert_eq!(physics.areas[0].id, "mechanics");
    assert_eq!(physics.areas[0].page_count, 6);
    assert_eq!(subjects.subjects[2].page_count, 0);

    let outline: SubjectOutline = serde_json::from_str(&fixture("subject-physics.json")).unwrap();
    assert_eq!(outline.slug, "physics");
    let mechanics = &outline.areas[0];
    assert_eq!(mechanics.name, "Mechanics");
    assert!(mechanics.pages.is_empty());
    let group = &mechanics.groups[2];
    assert_eq!(group.name, "Gravitation and central forces");
    assert_eq!(group.pages[0].id, KEPLER);
    assert_eq!(group.pages[0].title, "Kepler's laws");
    // The site sends no status in lists today.
    assert_eq!(group.pages[0].status, None);
    let pages: usize = outline
        .areas
        .iter()
        .map(|a| a.pages.len() + a.groups.iter().map(|g| g.pages.len()).sum::<usize>())
        .sum();
    assert_eq!(pages, 10);

    let lists: PapersLists = serde_json::from_str(&fixture("papers.json")).unwrap();
    assert!(lists.loaded);
    assert_eq!(lists.lists[0].slug, "mathematics");
    assert_eq!(lists.lists[0].kind.as_deref(), Some("subject"));
    assert_eq!(lists.lists[1].kind.as_deref(), Some("area"));
    assert_eq!(lists.lists[1].subject.as_deref(), Some("mathematics"));
    let empty: PapersList = serde_json::from_str(&fixture("papers-mechanics.json")).unwrap();
    assert_eq!((empty.total, empty.per_page, empty.page), (0, 50, 1));
    assert!(empty.papers.is_empty());
    let list: PapersList = serde_json::from_str(&fixture("papers-example.json")).unwrap();
    assert_eq!(list.papers[0].id, "2611.00001");
    assert_eq!(list.papers[0].authors.len(), 2);
    assert_eq!(list.papers[0].author_count, 12);

    let found: SearchResults = serde_json::from_str(&fixture("search-kepler.json")).unwrap();
    assert_eq!(found.results[0].slug, KEPLER);
    assert_eq!(found.results[0].subject.as_deref(), Some("physics"));
    assert_eq!(found.results[0].status, None);
    let none: SearchResults = serde_json::from_str(&fixture("search-none.json")).unwrap();
    assert!(none.results.is_empty());

    let popular: Vec<Popular> = serde_json::from_str(&fixture("popular.json")).unwrap();
    assert_eq!(popular[0].id, KEPLER);
    assert!(popular[0].last_30_days >= popular[1].last_30_days);
    assert_eq!(popular[0].subject.as_ref().unwrap().name, "Physics");
}

#[test]
fn unknown_fields_are_ignored() {
    // A field the app has never heard of, at every level, and a status
    // from the future: the answer still reads.
    let mut page: serde_json::Value =
        serde_json::from_str(&fixture("page-keplers-laws.json")).unwrap();
    page["reading_minutes"] = 3.into();
    page["tags"] = serde_json::json!(["gravitation"]);
    page["subject"]["colour"] = "blue".into();
    page["headings"][0]["extra"] = true.into();
    page["prerequisites"][0]["minutes"] = 2.into();
    page["status"] = "archived".into();
    let page: Page = serde_json::from_value(page).unwrap();
    assert_eq!(page.status, Status::Unknown);
    assert_eq!(page.status_words(), None);
    assert_eq!(page.headings[0].id, "the-three-laws");

    // Optional fields may be missing altogether.
    let bare: Page =
        serde_json::from_str(r#"{"id":"a/b","title":"B","status":"ai_draft","html":"<p>b</p>"}"#)
            .unwrap();
    assert_eq!(bare.summary, None);
    assert!(bare.crumbs.is_empty() && bare.headings.is_empty());
    assert_eq!(bare.views, None);

    // When the site starts sending a status in lists, it is read.
    let hit: SearchResults = serde_json::from_str(
        r#"{"results":[{"slug":"a/b","title":"B","status":"reviewed",
            "reviewed_by":"A. Reviewer on 2026-12-01","score":0.4}],"took_ms":2}"#,
    )
    .unwrap();
    assert_eq!(hit.results[0].status, Some(Status::Reviewed));
}

// ----------------------------------------------------------------- client

fn stub(routes: Vec<(&str, Vec<Reply>)>) -> Stub {
    Stub::start_sequences(
        routes
            .into_iter()
            .map(|(path, replies)| (path.to_string(), replies))
            .collect::<HashMap<_, _>>(),
    )
}

fn with_header(mut reply: Reply, name: &str, value: &str) -> Reply {
    reply.headers.push((name.into(), value.into()));
    reply
}

/// A clock that only moves when the client waits or the test says so.
#[derive(Clone)]
struct FakeClock {
    start: Instant,
    passed: Arc<Mutex<Duration>>,
    sleeps: Arc<Mutex<Vec<Duration>>>,
}

impl FakeClock {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            passed: Arc::default(),
            sleeps: Arc::default(),
        }
    }

    fn clock(&self) -> Clock {
        let (start, passed) = (self.start, Arc::clone(&self.passed));
        let (moved, sleeps) = (Arc::clone(&self.passed), Arc::clone(&self.sleeps));
        Clock {
            now: Arc::new(move || start + *passed.lock().unwrap()),
            sleep: Arc::new(move |wait| {
                sleeps.lock().unwrap().push(wait);
                *moved.lock().unwrap() += wait;
            }),
        }
    }

    fn advance(&self, by: Duration) {
        *self.passed.lock().unwrap() += by;
    }

    fn sleeps(&self) -> Vec<Duration> {
        self.sleeps.lock().unwrap().clone()
    }
}

#[test]
fn lists_and_pages_are_asked_at_their_addresses() {
    let site = stub(vec![
        (
            "/api/v1/subjects",
            vec![Reply::ok(fixture("subjects.json"))],
        ),
        (
            "/api/v1/subjects/physics",
            vec![Reply::ok(fixture("subject-physics.json"))],
        ),
        ("/api/v1/popular", vec![Reply::ok(fixture("popular.json"))]),
        (
            "/api/v1/popular?subject=physics",
            vec![Reply::ok(fixture("popular-physics.json"))],
        ),
        ("/api/v1/papers", vec![Reply::ok(fixture("papers.json"))]),
        (
            "/api/v1/papers/mechanics?page=2",
            vec![Reply::ok(fixture("papers-example.json"))],
        ),
        (
            "/api/search?q=kepler%27s%20laws&limit=20",
            vec![Reply::ok(fixture("search-kepler.json"))],
        ),
        (
            KEPLER_PATH,
            vec![Reply::ok(fixture("page-keplers-laws.json"))],
        ),
    ]);
    let client = Client::new(&site.base()).unwrap();
    assert_eq!(client.subjects().unwrap().subjects.len(), 7);
    assert_eq!(client.subject("physics").unwrap().unwrap().areas.len(), 2);
    assert_eq!(client.subject("alchemy").unwrap(), None);
    assert_eq!(client.popular(None).unwrap().unwrap()[0].id, KEPLER);
    assert!(client.popular(Some("physics")).unwrap().is_some());
    assert_eq!(client.popular(Some("alchemy")).unwrap(), None);
    assert!(client.papers().unwrap().loaded);
    assert_eq!(
        client.papers_list("mechanics", 2).unwrap().unwrap().total,
        1
    );
    // The limit is the site's cap at most, and the query is encoded.
    let found = client.search(" kepler's laws ", 500).unwrap();
    assert_eq!(found.results.len(), 3);
    let fetched = client.page(KEPLER).unwrap().unwrap();
    assert_eq!(fetched.id, KEPLER);
    assert_eq!(fetched.page.title, "Kepler's laws");
    assert_eq!(client.page("mechanics/no-such-page").unwrap(), None);

    // An empty search and an id the site cannot have ask nothing.
    let before = site.seen().len();
    assert!(client.search("   ", 20).unwrap().results.is_empty());
    for bad in ["../secret", "a b", "A", "x?y=1", "https://example.org/x"] {
        assert!(
            matches!(client.page(bad), Err(ApiError::BadArgument(_))),
            "{bad}"
        );
        assert!(
            matches!(client.subject(bad), Err(ApiError::BadArgument(_))),
            "{bad}"
        );
        assert!(
            matches!(client.popular(Some(bad)), Err(ApiError::BadArgument(_))),
            "{bad}"
        );
    }
    assert_eq!(site.seen().len(), before);

    // Every request names the app the same way, and nothing else about it.
    for request in site.requests() {
        assert_eq!(request.method, "GET");
        assert_eq!(request.header("user-agent"), Some(api::USER_AGENT));
        assert_eq!(request.header("authorization"), None);
        assert_eq!(request.header("cookie"), None);
        assert_eq!(request.header("sec-purpose"), None);
    }
}

#[test]
fn moved_page_returns_its_new_id() {
    let moved = |to: &str| with_header(Reply::new(308, Vec::new()), "Location", to);
    let site = stub(vec![
        ("/api/v1/pages/mechanics/old-name", vec![moved(KEPLER_PATH)]),
        (
            KEPLER_PATH,
            vec![Reply::ok(fixture("page-keplers-laws.json"))],
        ),
        // Moves that are refused: another host, another part of the site,
        // a page that moves to itself.
        (
            "/api/v1/pages/mechanics/elsewhere",
            vec![moved("https://example.org/api/v1/pages/mechanics/x")],
        ),
        ("/api/v1/pages/mechanics/account", vec![moved("/account")]),
        (
            "/api/v1/pages/mechanics/loop",
            vec![moved("/api/v1/pages/mechanics/loop")],
        ),
        // A list never moves.
        ("/api/v1/subjects", vec![moved("/api/v1/subjects/")]),
    ]);
    let client = Client::new(&site.base()).unwrap();
    let fetched = client.page("mechanics/old-name").unwrap().unwrap();
    assert_eq!(fetched.id, KEPLER);
    assert_eq!(fetched.page.id, KEPLER);
    assert_eq!(
        site.seen(),
        [
            "GET /api/v1/pages/mechanics/old-name".to_string(),
            format!("GET {KEPLER_PATH}")
        ]
    );
    for refused in ["mechanics/elsewhere", "mechanics/account", "mechanics/loop"] {
        assert!(
            matches!(client.page(refused), Err(ApiError::Protocol(_))),
            "{refused}"
        );
    }
    assert!(matches!(client.subjects(), Err(ApiError::Protocol(_))));
    // Each refused move cost one request, and none went anywhere else.
    assert_eq!(site.seen().len(), 6);
}

/// The site's crawler markers, copied from the site's `src/views/mod.rs`
/// (`CRAWLERS`): a `User-Agent` holding one of them is not counted as a
/// reader, and may be treated as a robot elsewhere. Compared in lower
/// case, anywhere in the text, as the site does.
const SITE_CRAWLER_WORDS: [&str; 18] = [
    "bot",
    "crawler",
    "spider",
    "slurp",
    "preview",
    "fetcher",
    "headless",
    "ccbot",
    "bytespider",
    "google-extended",
    "googleother",
    "inspectiontool",
    "externalhit",
    "externalagent",
    "anthropic-ai",
    "cohere-ai",
    "ia_archiver",
    "whatsapp",
];

#[test]
fn user_agent_has_no_crawler_word() {
    let agent = api::USER_AGENT.to_ascii_lowercase();
    assert!(!agent.trim().is_empty());
    for word in SITE_CRAWLER_WORDS {
        assert!(!agent.contains(word), "the User-Agent holds '{word}'");
    }
    // The name and the version, nothing about the person or the computer.
    assert_eq!(
        api::USER_AGENT,
        format!("Naturae-desktop/{}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn background_requests_are_one_a_second() {
    let site = stub(vec![(
        KEPLER_PATH,
        vec![Reply::ok(fixture("page-keplers-laws.json"))],
    )]);
    let time = FakeClock::new();
    let client = Client::with_clock(&site.base(), time.clock()).unwrap();
    assert_eq!(api::BACKGROUND_EVERY, Duration::from_secs(1));

    // The first goes at once; each next one waits out the second.
    for _ in 0..3 {
        assert!(client.page_in(KEPLER, Lane::Background).unwrap().is_some());
    }
    assert_eq!(time.sleeps(), [Duration::from_secs(1); 2]);
    // After a pause longer than a second, no wait.
    time.advance(Duration::from_millis(1500));
    assert!(client.page_in(KEPLER, Lane::Background).unwrap().is_some());
    // 400 ms later, the rest of the second.
    time.advance(Duration::from_millis(400));
    assert!(client.page_in(KEPLER, Lane::Background).unwrap().is_some());
    assert_eq!(
        time.sleeps(),
        [
            Duration::from_secs(1),
            Duration::from_secs(1),
            Duration::from_millis(600)
        ]
    );
    // What the person asks for never waits for the background's turn.
    assert!(client.page(KEPLER).unwrap().is_some());
    assert_eq!(time.sleeps().len(), 3);
    assert_eq!(site.seen().len(), 6);
}

#[test]
fn retry_after_is_honoured() {
    let busy = |status: u16, wait: Option<&str>| {
        let reply = Reply::new(status, br#"{"error":"busy"}"#.to_vec());
        match wait {
            Some(wait) => with_header(reply, "Retry-After", wait),
            None => reply,
        }
    };
    let site = stub(vec![
        (
            "/api/v1/subjects",
            vec![
                busy(429, Some("120")),
                Reply::ok(fixture("subjects.json")),
                busy(503, None),
                Reply::ok(fixture("subjects.json")),
            ],
        ),
        ("/api/v1/popular", vec![Reply::ok(fixture("popular.json"))]),
    ]);
    let time = FakeClock::new();
    let client = Client::with_clock(&site.base(), time.clock()).unwrap();

    assert_eq!(
        client.subjects(),
        Err(ApiError::Busy {
            retry_in: Duration::from_secs(120)
        })
    );
    // Until the two minutes have passed nothing is asked, of any address,
    // in any lane.
    time.advance(Duration::from_secs(119));
    assert_eq!(
        client.popular(None),
        Err(ApiError::Busy {
            retry_in: Duration::from_secs(1)
        })
    );
    assert!(matches!(
        client.page_in(KEPLER, Lane::Background),
        Err(ApiError::Busy { .. })
    ));
    assert_eq!(client.busy_for(), Some(Duration::from_secs(1)));
    assert_eq!(site.seen().len(), 1);
    // Then it is asked again.
    time.advance(Duration::from_secs(1));
    assert_eq!(client.busy_for(), None);
    assert!(client.subjects().is_ok());
    assert_eq!(site.seen().len(), 2);

    // A 503 that names no wait gets the default one.
    let Err(ApiError::Busy { retry_in }) = client.subjects() else {
        panic!("a 503 is a wait");
    };
    assert_eq!(retry_in, Duration::from_secs(30));
    assert!(matches!(client.subjects(), Err(ApiError::Busy { .. })));
    assert_eq!(site.seen().len(), 3);
    time.advance(retry_in);
    assert!(client.subjects().is_ok());
    // The client itself never slept: waiting is the caller's choice.
    assert!(time.sleeps().is_empty());
}

#[test]
fn errors_and_wrong_answers_are_told_apart() {
    let site = stub(vec![
        ("/api/v1/subjects", vec![Reply::new(500, b"oops".to_vec())]),
        (
            "/api/v1/popular",
            vec![Reply::ok(b"<html>not json</html>".to_vec())],
        ),
        ("/api/v1/papers", vec![Reply::ok(vec![b' '; (1 << 20) + 1])]),
        ("/api/v1/subjects/physics", vec![Reply::redirect("/signin")]),
    ]);
    let client = Client::new(&site.base()).unwrap();
    assert_eq!(client.subjects(), Err(ApiError::Http { status: 500 }));
    assert!(matches!(client.popular(None), Err(ApiError::Protocol(_))));
    assert!(matches!(client.papers(), Err(ApiError::Protocol(_))));
    assert!(matches!(
        client.subject("physics"),
        Err(ApiError::Protocol(_))
    ));

    // A site that is not there.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let gone = Client::new(&format!("http://127.0.0.1:{port}/")).unwrap();
    assert!(matches!(gone.subjects(), Err(ApiError::Network(_))));
}

#[test]
fn page_addresses_come_from_the_base() {
    let client = Client::new("http://127.0.0.1:8080/").unwrap();
    assert_eq!(
        client.page_url(KEPLER).as_deref(),
        Some("http://127.0.0.1:8080/mechanics/gravitation-and-central-forces/keplers-laws")
    );
    assert_eq!(
        api::page_url(api::SITE, KEPLER).as_deref(),
        Some("https://naturae.wiki/mechanics/gravitation-and-central-forces/keplers-laws")
    );
    for bad in [
        "",
        "//example.org/x",
        "a/../../b",
        "x@example.org",
        "a\\b",
        "account?x",
    ] {
        assert_eq!(client.page_url(bad), None, "{bad}");
    }
}
