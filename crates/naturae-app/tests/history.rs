//! What this computer remembers of the stars it searched: the file is
//! bounded, survives a bad line, is never inside the work folder, and the
//! My stars and Signals screens say only what it holds.

#[path = "../../naturae-client/tests/support/http_stub.rs"]
mod http_stub;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use http_stub::{Reply, Stub};
use naturae_app::app::{App, Message, Options, Start};
use naturae_app::fixtures::Recording;
use naturae_app::history::{self, History, Kind, Outcome};
use naturae_app::preview;
use naturae_app::runner::{FromLoop, Outside, Setup};
use naturae_app::screens::{signals, stars};
use naturae_app::text::history as words;
use naturae_client::events::Event;
use naturae_client::token::{Slot, TokenStore};
use time::{OffsetDateTime, UtcOffset};

/// A fresh folder of this test; removed by [`Folder`]'s drop.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("naturae-app-history-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn app(&self) -> PathBuf {
        self.0.join("app")
    }
    fn work(&self) -> PathBuf {
        self.0.join("work")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The recorded run of the repository: three stars searched and sent,
/// the first with a repeating signal.
fn recorded() -> Vec<(OffsetDateTime, Event)> {
    Recording::repository().unwrap().events()
}

/// Tells `history` the events, and the curves of each download.
fn tell(history: &mut History, events: &[(OffsetDateTime, Event)]) {
    for (at, event) in events {
        history.note(event, *at);
        if let Event::Downloaded { id, files, .. } = event {
            history.curves(*id, &preview::star_curves(files));
        }
    }
}

/// Every file under `dir`.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_under(&path));
        } else {
            found.push(path);
        }
    }
    found
}

#[test]
fn history_bounds_hold() {
    let events = recorded();

    // In memory: the oldest star goes, and only the newest keeps a curve.
    let mut history = History::with_bounds(2, 1);
    tell(&mut history, &events);
    assert_eq!(history.len(), 2);
    let kept: Vec<bool> = history.records().map(|r| r.preview.is_some()).collect();
    assert_eq!(kept, [true, false], "newest first");
    assert!(
        history.records().all(|r| r.tic != 261136679),
        "the first star of the run is the one that went"
    );

    // On disk: the same after a restart, and the file holds no more lines
    // than records once it is tidied.
    let folder = Folder::new("bounds");
    let mut history =
        History::open_with_bounds(&folder.app(), &folder.work(), 2, 1).expect("opens");
    tell(&mut history, &events);
    assert_eq!(history.len(), 2);
    assert_eq!(history.failure(), None);
    drop(history);
    let again = History::open_with_bounds(&folder.app(), &folder.work(), 2, 1).expect("reopens");
    assert_eq!(again.len(), 2);
    assert_eq!(
        again.records().filter(|r| r.preview.is_some()).count(),
        1,
        "one curve kept"
    );
    let text = std::fs::read_to_string(folder.app().join(history::FILE)).unwrap();
    assert_eq!(text.lines().count(), 2, "tidied to one line a star");

    // The bounds of the real file.
    assert_eq!(history::MAX_RECORDS, 10_000);
    assert_eq!(history::MAX_PREVIEWS, 200);
}

#[test]
fn corrupt_line_is_skipped_not_fatal() {
    let folder = Folder::new("corrupt");
    let mut history = History::open(&folder.app(), &folder.work()).expect("opens");
    tell(&mut history, &recorded());
    assert_eq!(history.len(), 3);
    drop(history);

    // A torn line, bytes that are no text, and a line of another shape,
    // in the middle and at the end.
    let path = folder.app().join(history::FILE);
    let text = std::fs::read(&path).unwrap();
    let mut lines: Vec<&[u8]> = text.split(|b| *b == b'\n').collect();
    lines.insert(1, b"{\"id\":\"not finished");
    lines.insert(2, &[0xff, 0xfe, 0x00, b'{']);
    lines.push(b"[1, 2, 3]");
    std::fs::write(&path, lines.join(&b'\n')).unwrap();

    let history = History::open(&folder.app(), &folder.work()).expect("still opens");
    assert_eq!(history.len(), 3, "every good record is still there");
    assert_eq!(history.failure(), None);
    let signals: usize = history.sent_signals().count();
    assert!(signals > 0, "and so are its signals");

    // The bad lines are gone from the file after the start.
    let text = std::fs::read_to_string(&path).expect("text again");
    assert!(text.lines().all(|l| l.starts_with('{') && l.ends_with('}')));
    assert!(!text.contains("not finished"));
}

// A token store in memory: no test touches the OS keychain.
#[derive(Default)]
struct MemoryStore(Mutex<HashMap<bool, String>>);

impl TokenStore for MemoryStore {
    fn load(&self, slot: Slot) -> anyhow::Result<Option<String>> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .get(&(slot == Slot::Verifier))
            .cloned())
    }
    fn save(&self, slot: Slot, token: &str) -> anyhow::Result<()> {
        self.0
            .lock()
            .unwrap()
            .insert(slot == Slot::Verifier, token.to_string());
        Ok(())
    }
    fn delete(&self, slot: Slot) -> anyhow::Result<()> {
        self.0.lock().unwrap().remove(&(slot == Slot::Verifier));
        Ok(())
    }
}

#[test]
fn history_never_written_inside_the_state_folder() {
    // A history asked to live in the work folder, or under it, is refused
    // and writes nothing.
    let folder = Folder::new("inside");
    let work = folder.work();
    std::fs::create_dir_all(&work).unwrap();
    for bad in [work.clone(), work.join("app"), work.join("a").join("b")] {
        assert!(history::inside(&bad, &work), "{}", bad.display());
        assert!(History::open(&bad, &work).is_err(), "{}", bad.display());
    }
    assert!(!history::inside(&folder.app(), &work));
    assert_eq!(files_under(&work), Vec::<PathBuf>::new());

    // The app itself: after a whole recorded run, the history is beside
    // the settings and the work folder holds nothing of it.
    let mut routes = HashMap::new();
    routes.insert(
        "/api/v1/compute/tasks/claim".to_string(),
        vec![Reply::ok(r#"{"task":null,"retry_after":900}"#)],
    );
    let stub = Stub::start_sequences(routes);
    let start = Instant::now();
    let options = Options {
        start: Start::Live(Setup {
            server: stub.base(),
            bucket: None,
            store: Arc::new(MemoryStore::default()) as Arc<dyn TokenStore + Send + Sync>,
            state_dir: work.clone(),
        }),
        mode: None,
        at: None,
        size: None,
        launched: start,
        offset: UtcOffset::UTC,
        demo: false,
        outside: Outside {
            opener: Arc::new(|_: &str| Ok(())),
            pace: Arc::new(|_: Duration, _: &AtomicBool| {}),
            now: Arc::new(move || start),
            machine: Arc::new(naturae_app::rules::Machine::default),
        },
        computer_name: Some("Test laptop".into()),
        background: naturae_app::app::Background::Off,
        rehearsal: Vec::new(),
        login: naturae_app::login::Login::none(),
        hidden: false,
    };
    let (mut app, _task) = App::boot(options);
    for (_, event) in recorded() {
        // The run the app starts with is run 0: no loop was started yet.
        let _ = app.update(Message::Loop(0, FromLoop::Event(event)));
    }
    assert_eq!(app.history.len(), 3);
    assert_eq!(app.history.failure(), None);
    let _ = app.update(Message::Quit);

    let kept = folder.app().join(history::FILE);
    let text = std::fs::read_to_string(&kept).expect("the history is in the app folder");
    assert!(text.lines().count() >= 3);
    let in_work: Vec<PathBuf> = files_under(&work)
        .into_iter()
        .filter(|p| {
            p.file_name().is_some_and(|n| n == history::FILE)
                || std::fs::read(p).is_ok_and(|bytes| {
                    bytes
                        .windows(b"\"outcome\"".len())
                        .any(|w| w == b"\"outcome\"")
                })
        })
        .collect();
    assert_eq!(in_work, Vec::<PathBuf>::new());
}

#[test]
fn signals_list_only_sent_reports() {
    let events = recorded();
    let signal_star = 261136679;

    // The star with a signal is analysed but its report is not sent.
    let mut history = History::memory();
    let unsent: Vec<_> = events
        .iter()
        .filter(|(_, e)| !matches!(e, Event::Sent { tic, .. } if *tic == signal_star))
        .cloned()
        .collect();
    tell(&mut history, &unsent);
    let record = history
        .records()
        .find(|r| r.tic == signal_star)
        .expect("recorded");
    assert_eq!(record.outcome, Some(Outcome::Analysed));
    assert!(record.periodic().count() > 0, "its report has a signal");
    let content = signals::content(&history, None, UtcOffset::UTC, false, usize::MAX);
    assert_eq!(content.rows, Vec::new(), "not sent, not listed");
    assert_eq!(content.empty, Some(words::SIGNALS_EMPTY));

    // Sent: every signal and single dip of the report, and nothing else.
    let mut history = History::memory();
    tell(&mut history, &events);
    let content = signals::content(&history, None, UtcOffset::UTC, false, usize::MAX);
    let record = history.records().find(|r| r.tic == signal_star).unwrap();
    let in_report = record.signals.as_ref().unwrap();
    assert_eq!(content.rows.len(), in_report.len());
    assert!(content.rows.iter().all(|row| row.tic == signal_star));
    assert_eq!(content.empty, None);
    let periodic: Vec<_> = in_report
        .iter()
        .filter(|s| s.kind == Kind::Periodic)
        .collect();
    assert_eq!(periodic.len(), 1);
    assert_eq!(content.rows[0].kind, "every 6.27 days");
    assert_eq!(content.rows[0].numbers, signals::numbers(periodic[0]));

    // A star given back or dropped lists nothing either.
    let scene = naturae_app::fixtures::scene("my-stars", &Recording::repository().unwrap())
        .expect("the fixture");
    let history = History::of(scene.records);
    let sent: Vec<u64> = history
        .records()
        .filter(|r| r.is_sent())
        .map(|r| r.tic)
        .collect();
    let content = signals::content(&history, None, UtcOffset::UTC, false, usize::MAX);
    assert!(history.records().any(|r| !r.is_sent()));
    assert!(content.rows.iter().all(|row| sent.contains(&row.tic)));
}

#[test]
fn signals_screen_always_has_the_paragraph() {
    const PARAGRAPH: &str = "A signal is a pattern the search flagged. It is not a planet: most \
        are stars eclipsing each other, spots, or noise of the telescope.";
    let recording = Recording::repository().unwrap();
    let mut full = History::memory();
    tell(&mut full, &recording.events());
    for history in [History::memory(), full] {
        for me in [None, Some(&recording.me)] {
            for demo in [false, true] {
                let content = signals::content(&history, me, UtcOffset::UTC, demo, usize::MAX);
                assert_eq!(content.about, PARAGRAPH);
                assert!(!content.confirmed.to_lowercase().contains("planet found"));
                // The count is the account's, or words when it is not known.
                match me {
                    Some(me) => {
                        assert!(
                            content
                                .confirmed
                                .contains(&format!("confirmed: {}.", me.signals)),
                            "{}",
                            content.confirmed
                        );
                    }
                    None => assert!(
                        !content.confirmed.chars().any(|c| c.is_ascii_digit()),
                        "{}",
                        content.confirmed
                    ),
                }
            }
        }
    }
}

#[test]
fn my_stars_empty_text() {
    let recording = Recording::repository().unwrap();
    let content = stars::content(
        &History::memory(),
        None,
        None,
        UtcOffset::UTC,
        false,
        usize::MAX,
    );
    assert_eq!(content.rows, Vec::new());
    assert_eq!(
        content.empty,
        Some("No star yet. When this computer has searched one, it appears here.")
    );
    // Without the account's count the header gives no number.
    assert!(!content.header.chars().any(|c| c.is_ascii_digit()));
    // With it, the header says whose count it is.
    let content = stars::content(
        &History::memory(),
        Some(&recording.me),
        Some(recording.me.stars_analysed),
        UtcOffset::UTC,
        false,
        usize::MAX,
    );
    assert_eq!(
        content.header,
        format!(
            "Stars this app has searched on this computer. Your account has searched {} in all.",
            recording.me.stars_analysed
        )
    );

    // Not empty once a star is searched: newest first, no empty text.
    let mut history = History::memory();
    tell(&mut history, &recording.events());
    let content = stars::content(
        &history,
        Some(&recording.me),
        Some(3),
        UtcOffset::UTC,
        false,
        usize::MAX,
    );
    assert_eq!(content.empty, None);
    assert!(
        content
            .header
            .ends_with("Your account has searched 3 in all.")
    );
    assert_eq!(content.rows.len(), 3);
    assert_eq!(content.rows.last().unwrap().tic, 261136679);
}

#[test]
fn my_stars_counts_the_account_as_now_does() {
    // The site said 0 as the app opened; one star was sent since. The
    // header must not say 0 over a list of one star.
    let recording = Recording::repository().unwrap();
    let model = naturae_app::fixtures::model("signals", &recording).unwrap();
    assert_eq!(model.me.as_ref().map(|me| me.stars_analysed), Some(0));
    assert_eq!(model.account_stars(), Some(1));
    // Without an answer of the site there is no count of the account.
    let model = naturae_app::fixtures::model("not-connected", &recording).unwrap();
    assert_eq!(model.account_stars(), None);
}

#[test]
fn older_stars_get_their_look_filled() {
    use naturae_app::star_icon::Look;
    let mut history = History::memory();
    tell(&mut history, &recorded());
    // A star whose file was read keeps the look of its header.
    assert!(
        history
            .records()
            .any(|r| r.look.is_some_and(|l| l.is_known()))
    );
    // The others are listed, newest first, each with a sector to read.
    let missing = history.missing_looks();
    assert!(!missing.is_empty());
    let order: Vec<_> = history
        .records()
        .filter(|r| r.look.is_none() && !r.sectors.is_empty())
        .map(|r| r.id)
        .collect();
    assert_eq!(missing.iter().map(|m| m.0).collect::<Vec<_>>(), order);
    let (first, tic, _) = missing[0];
    let look = Look {
        tmag: Some(9.5),
        teff: Some(5800.0),
    };
    history.set_look(first, look);
    assert_eq!(history.get(first).unwrap().look, Some(look));
    assert_eq!(history.get(first).unwrap().tic, tic);
    assert!(history.missing_looks().iter().all(|(id, ..)| *id != first));
}

#[test]
fn sent_stars_are_asked_about_until_their_standing_is_final() {
    use transit_protocol::{Standing, StandingState};
    let mut history = History::memory();
    tell(&mut history, &recorded());
    let now = OffsetDateTime::now_utc();
    // Every sent star is asked about, newest first; no other.
    let sent: Vec<_> = history
        .records()
        .filter(|r| r.is_sent())
        .map(|r| r.id)
        .collect();
    assert!(sent.len() >= 2);
    assert_eq!(history.standings_due(now), sent);
    let standing = |id, state, others, checked| Standing {
        id,
        state,
        others,
        checked,
    };
    let (a, b) = (sent[0], sent[1]);
    history.set_standings(&[
        standing(a, StandingState::Agreed, 1, false),
        standing(b, StandingState::Pending, 0, false),
        // A star this computer never had is left alone.
        standing(uuid::Uuid::from_u128(7), StandingState::Agreed, 1, true),
    ]);
    assert!(history.get(uuid::Uuid::from_u128(7)).is_none());
    let row = |history: &History, id| {
        stars::content(history, None, None, UtcOffset::UTC, false, usize::MAX)
            .rows
            .into_iter()
            .find(|r| r.id == id)
            .unwrap()
    };
    assert_eq!(row(&history, a).fate, "confirmed by 1 other volunteer");
    assert_eq!(row(&history, b).fate, "sent · waiting for a second search");
    let due = history.standings_due(now);
    assert!(due.contains(&b), "a waiting star is asked again");
    let a_signals = history
        .get(a)
        .unwrap()
        .signals
        .as_ref()
        .is_some_and(|s| !s.is_empty());
    assert_eq!(
        due.contains(&a),
        a_signals,
        "an agreed star is asked again only while its signals wait for a verifier"
    );
    // A week later only the waiting one is.
    let later = now + time::Duration::days(history::CHECK_DAYS + 1);
    assert!(!history.standings_due(later).contains(&a));
    // Final once checked.
    history.set_standings(&[standing(a, StandingState::Agreed, 1, true)]);
    assert!(!history.standings_due(now).contains(&a));
    assert_eq!(
        row(&history, a).fate,
        "confirmed by 1 other volunteer and a verifier"
    );
}

#[test]
fn standings_are_kept_across_a_restart() {
    use transit_protocol::{Standing, StandingState};
    let folder = Folder::new("standings");
    let id = {
        let mut history = History::open(&folder.app(), &folder.work()).unwrap();
        tell(&mut history, &recorded());
        let id = history.records().find(|r| r.is_sent()).unwrap().id;
        history.set_standings(&[Standing {
            id,
            state: StandingState::Outvoted,
            others: 0,
            checked: false,
        }]);
        id
    };
    let history = History::open(&folder.app(), &folder.work()).unwrap();
    let kept = history.get(id).unwrap().standing.clone().unwrap();
    assert_eq!(kept.state, StandingState::Outvoted);
    assert!(
        !history
            .standings_due(OffsetDateTime::now_utc())
            .contains(&id)
    );
}

#[test]
fn standings_come_from_the_site_and_an_older_site_is_left_alone() {
    use naturae_app::runner::{CallFailure, Token, fetch_standings};
    use transit_protocol::StandingState;
    const TOKEN: &str = "nct_ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnop0";
    const PATH: &str = "/api/v1/compute/standings";
    let id = uuid::Uuid::from_u128(5);
    let ask = |stub: &Stub| {
        iced::futures::executor::block_on(fetch_standings(
            stub.base(),
            Token::new(TOKEN.into()),
            vec![id],
        ))
    };
    let answer =
        format!(r#"{{"results":[{{"id":"{id}","state":"agreed","others":1,"checked":false}}]}}"#);
    let stub = Stub::start(HashMap::from([(PATH.to_string(), Reply::ok(answer))]));
    let got = ask(&stub).unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].id, got[0].state), (id, StandingState::Agreed));
    let sent = &stub.requests()[0];
    assert_eq!(sent.method, "POST");
    assert!(String::from_utf8_lossy(&sent.body).contains(&id.to_string()));
    let old = Stub::start(HashMap::from([(PATH.to_string(), Reply::new(404, ""))]));
    assert_eq!(ask(&old), Err(CallFailure::Unsupported));
}

#[test]
fn the_accounts_computers_come_from_the_site() {
    use naturae_app::runner::{CallFailure, Token, fetch_devices};
    const TOKEN: &str = "nct_ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnop0";
    const PATH: &str = "/api/v1/compute/devices";
    let ask = |stub: &Stub| {
        iced::futures::executor::block_on(fetch_devices(stub.base(), Token::new(TOKEN.into())))
    };
    let answer = r#"{"devices":[{"id":"8d2f6a52-4b0e-4f3c-9a51-2c7e1d9b0a11","label":"Studio",
        "scope":"volunteer","platform":"macos-aarch64","client":"naturae-desktop 0.1.0",
        "linked_at":"2026-12-10T09:00:00Z","last_used_at":"2026-12-13T13:08:00Z",
        "this":true,"stars_sent":200,"holding":2}]}"#;
    let stub = Stub::start(HashMap::from([(PATH.to_string(), Reply::ok(answer))]));
    let got = ask(&stub).unwrap();
    assert_eq!(got.len(), 1);
    assert!(got[0].this);
    assert_eq!((got[0].stars_sent, got[0].holding), (200, 2));
    assert_eq!(stub.requests()[0].method, "GET");
    let old = Stub::start(HashMap::from([(PATH.to_string(), Reply::new(404, ""))]));
    assert_eq!(ask(&old), Err(CallFailure::Unsupported));
}

#[test]
fn a_long_list_is_drawn_in_parts() {
    let mut history = History::memory();
    tell(&mut history, &Recording::repository().unwrap().events());
    let all = history.len();
    assert!(all >= 2);
    let list = |most| stars::content(&history, None, None, UtcOffset::UTC, false, most);
    assert_eq!((list(1).rows.len(), list(1).left), (1, all - 1));
    assert_eq!((list(all).rows.len(), list(all).left), (all, 0));
    // The first ones shown are the newest, as in the whole list.
    assert_eq!(list(1).rows[0].id, list(all).rows[0].id);
}
