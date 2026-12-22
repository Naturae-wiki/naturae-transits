use super::*;

/// A fresh app folder under the system's temporary folder.
fn app_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("naturae-mobile-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// A loopback address where nothing listens.
fn closed_port() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    format!("http://127.0.0.1:{port}/")
}

fn compute(name: &str, server: Option<String>) -> (Arc<Compute>, PathBuf) {
    let dir = app_dir(name);
    let compute = Compute::new(Config {
        app_dir: dir.display().to_string(),
        server,
        bucket: None,
    })
    .unwrap();
    (compute, dir)
}

fn share() -> Share {
    Share {
        jobs: 1,
        max_mbps: None,
        max_seconds: None,
        max_stars: None,
        daily_bytes: None,
        no_wait: false,
    }
}

/// Writes a token as linking would.
fn link_by_hand(dir: &Path) {
    TokenFile(dir.join("compute-token"))
        .save(Slot::Volunteer, &format!("nct_{}", "A".repeat(43)))
        .unwrap();
}

use std::path::Path;

#[test]
fn a_relative_folder_is_refused() {
    let err = Compute::new(Config {
        app_dir: "relative/dir".into(),
        server: None,
        bucket: None,
    })
    .err()
    .unwrap();
    assert!(matches!(err, MobileError::Failed { .. }));
}

#[test]
fn the_folder_is_made_and_nothing_is_linked_or_running() {
    let (compute, dir) = compute("fresh", None);
    assert!(dir.is_dir());
    assert!(!compute.is_linked().unwrap());
    let status = compute.status();
    assert!(!status.running);
    assert_eq!(status.phase, Phase::Idle);
    assert_eq!(status.ended, None);
    assert_eq!(compute.link_state(), LinkState::Idle);
    assert!(compute.log_since(0).is_empty());
    assert_eq!(compute.results_waiting(), 0);
    assert!(compute.wait(0));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn starting_needs_a_token() {
    let (compute, dir) = compute("unlinked", None);
    assert_eq!(compute.start(share()), Err(MobileError::NotLinked));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_spent_budget_starts_nothing() {
    let (compute, dir) = compute("budget", None);
    link_by_hand(&dir);
    assert!(compute.is_linked().unwrap());
    usage::add(&dir.join("usage.json"), 1_000);
    let err = compute.start(Share {
        daily_bytes: Some(1_000),
        ..share()
    });
    assert_eq!(err, Err(MobileError::BudgetSpent));
    assert!(!compute.status().running);
    assert_eq!(compute.status().today_bytes, 1_000);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_run_against_an_unreachable_site_waits_and_stops_when_asked() {
    let (compute, dir) = compute("offline", Some(closed_port()));
    link_by_hand(&dir);
    compute.start(share()).unwrap();
    assert_eq!(compute.start(share()), Err(MobileError::AlreadyRunning));
    assert!(compute.status().running);
    // The claim fails at once (nothing listens): the loop says it waits.
    let deadline = Instant::now() + Duration::from_secs(20);
    while !matches!(compute.status().phase, Phase::Waiting { .. }) {
        assert!(
            Instant::now() < deadline,
            "never waited: {:?}",
            compute.status()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(compute.forget(), Err(MobileError::AlreadyRunning));
    compute.stop();
    assert!(compute.wait(10_000), "the run did not end");
    let status = compute.status();
    assert!(!status.running);
    assert_eq!(status.ended, Some(Ended::Stopped));
    assert!(!compute.log_since(0).is_empty());
    // The token is kept: the site did not refuse it.
    assert!(compute.is_linked().unwrap());
    compute.forget().unwrap();
    assert!(!compute.is_linked().unwrap());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_run_with_a_time_limit_ends_by_itself() {
    let (compute, dir) = compute("timer", Some(closed_port()));
    link_by_hand(&dir);
    compute
        .start(Share {
            max_seconds: Some(1),
            ..share()
        })
        .unwrap();
    assert!(compute.wait(15_000), "the run did not end");
    assert_eq!(compute.status().ended, Some(Ended::Stopped));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn linking_with_an_unreachable_site_fails_with_words() {
    let (compute, dir) = compute("link", Some(closed_port()));
    compute.link_begin("Test phone".into());
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match compute.link_state() {
            LinkState::Failed { message } => {
                assert!(!message.is_empty());
                break;
            }
            LinkState::Asking | LinkState::Idle => {}
            other => panic!("unexpected {other:?}"),
        }
        assert!(Instant::now() < deadline, "the link never ended");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_linked_phone_is_not_linked_again() {
    let (compute, dir) = compute("relink", Some(closed_port()));
    link_by_hand(&dir);
    compute.link_begin("Test phone".into());
    let deadline = Instant::now() + Duration::from_secs(20);
    while compute.link_state() != LinkState::AlreadyLinked {
        assert!(Instant::now() < deadline, "{:?}", compute.link_state());
        std::thread::sleep(Duration::from_millis(20));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn events_move_the_status() {
    let mut status = Compute::new(Config {
        app_dir: app_dir("events").display().to_string(),
        server: None,
        bucket: None,
    })
    .unwrap()
    .status();
    let id = uuid_zero();
    observe(
        &mut status,
        &Event::Downloading {
            id,
            tic: 150428135,
            sectors: vec![1, 2],
        },
    );
    assert_eq!(status.tic, Some(150428135));
    assert_eq!(status.phase, Phase::Downloading);
    observe(
        &mut status,
        &Event::Downloaded {
            id,
            tic: 150428135,
            files: vec![],
            bytes: 4_000_000,
            missing: vec![],
        },
    );
    assert_eq!(status.run_bytes, 4_000_000);
    observe(
        &mut status,
        &Event::Searching {
            id,
            tic: 150428135,
            attempt: 1,
        },
    );
    assert_eq!(status.phase, Phase::Searching);
    observe(
        &mut status,
        &Event::Analysed {
            id,
            tic: 150428135,
            wall_seconds: 3.5,
            signals: 2,
            report: Arc::from("{}"),
            experimental: true,
        },
    );
    assert_eq!((status.analysed, status.signals), (1, 2));
    assert_eq!(status.last_seconds, Some(3.5));
    observe(
        &mut status,
        &Event::Stopping {
            after_current: false,
        },
    );
    assert_eq!(status.phase, Phase::Stopping);
    let _ = std::fs::remove_dir_all(app_dir("events"));
}

fn uuid_zero() -> uuid::Uuid {
    uuid::Uuid::nil()
}

#[test]
fn the_end_of_a_run_is_named() {
    let summary = |stopped| {
        Ok(Summary {
            stopped,
            ..Summary::default()
        })
    };
    assert_eq!(
        ended_of(&summary(Stopped::Interrupted), false),
        Ended::Stopped
    );
    assert_eq!(
        ended_of(&summary(Stopped::Interrupted), true),
        Ended::BudgetSpent
    );
    assert_eq!(ended_of(&summary(Stopped::NoWork), false), Ended::NoWork);
    assert_eq!(
        ended_of(&summary(Stopped::ComputeOff), false),
        Ended::ComputeOff
    );
    assert_eq!(
        ended_of(&Err(LoopError::Disconnected), false),
        Ended::Disconnected
    );
    assert_eq!(
        ended_of(&Err(LoopError::NotInTest), false),
        Ended::NotInTest
    );
    assert!(matches!(
        ended_of(&Err(LoopError::Other(anyhow::anyhow!("boom"))), false),
        Ended::Failed { message } if message == "boom"
    ));
}

#[test]
fn the_log_keeps_the_last_lines() {
    let (compute, dir) = compute("log", None);
    for n in 0..(LOG_LINES + 5) {
        compute.inner.log(format!("line {n}"));
    }
    let all = compute.log_since(0);
    assert_eq!(all.len(), LOG_LINES);
    assert_eq!(all[0].text, "line 5");
    let last = all.last().unwrap().seq;
    assert!(compute.log_since(last).is_empty());
    assert_eq!(compute.log_since(last - 1).len(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_site_hears_the_phone_s_name() {
    assert_eq!(CLIENT_NAME.name, "naturae-mobile");
    assert_eq!(engine(), transit_core::ALGORITHM);
    assert!(max_jobs(8) >= 1 && max_jobs(1) == 1);
}

#[test]
fn the_json_calls_speak_camel_case_with_kinds() {
    let (compute, dir) = compute("json", None);
    let status: serde_json::Value = serde_json::from_str(&compute.status_json()).unwrap();
    assert_eq!(status["phase"]["kind"], "idle");
    assert_eq!(status["todayBytes"], 0);
    assert!(status["ended"].is_null());
    let link: serde_json::Value = serde_json::from_str(&compute.link_state_json()).unwrap();
    assert_eq!(link["kind"], "idle");
    assert_eq!(compute.log_since_json(0), "[]");
    let code = serde_json::to_value(LinkState::Code {
        user_code: "ABCD-1234".into(),
        page: "p".into(),
        page_with_code: "q".into(),
        expires_in_seconds: 600,
    })
    .unwrap();
    assert_eq!(code["kind"], "code");
    assert_eq!(code["userCode"], "ABCD-1234");
    assert_eq!(code["expiresInSeconds"], 600);
    let ended = serde_json::to_value(Ended::UpdateRequired {
        message: "m".into(),
    })
    .unwrap();
    assert_eq!(ended["kind"], "updateRequired");
    let waiting = serde_json::to_value(Phase::Waiting { seconds: 30 }).unwrap();
    assert_eq!(
        waiting,
        serde_json::json!({"kind": "waiting", "seconds": 30})
    );
    compute
        .set_background_json(r#"{"enabled":true,"jobs":2,"maxMbps":null,"dailyBytes":5}"#.into())
        .unwrap();
    let prefs: serde_json::Value = serde_json::from_str(&compute.background_json()).unwrap();
    assert_eq!(prefs["enabled"], true);
    assert_eq!(prefs["dailyBytes"], 5);
    assert!(matches!(
        compute.start_json("{not json".into()),
        Err(MobileError::Failed { .. })
    ));
    assert_eq!(
        compute.start_json(
            r#"{"jobs":1,"maxMbps":null,"maxSeconds":null,"maxStars":null,"dailyBytes":null,"noWait":false}"#
                .into()
        ),
        Err(MobileError::NotLinked)
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_log_speaks_to_a_phone_not_a_terminal() {
    let events = [
        Event::Stopping {
            after_current: true,
        },
        Event::Stopping {
            after_current: false,
        },
        Event::NoStar {
            retry_in: Duration::from_secs(60),
            ending: true,
        },
        Event::NoStar {
            retry_in: Duration::from_secs(60),
            ending: false,
        },
    ];
    let ends = [
        Ok(Summary {
            analysed: 3,
            sent: 2,
            waiting: 1,
            ..Summary::default()
        }),
        Ok(Summary::default()),
        Err(LoopError::Disconnected),
        Err(LoopError::Busy),
        Err(LoopError::NotInTest),
    ];
    let lines: Vec<String> = events
        .iter()
        .filter_map(log_line)
        .chain(ends.iter().map(closing_line))
        .collect();
    assert_eq!(lines.len(), events.len() + ends.len());
    for line in &lines {
        for word in ["Ctrl-C", "--", "`", "directory"] {
            assert!(!line.contains(word), "{line}");
        }
    }
    assert_eq!(
        closing_line(&ends[0]),
        "this run: 3 stars searched, 2 results sent; 1 waits for the next search"
    );
    assert_eq!(
        closing_line(&ends[1]),
        "this run: 0 stars searched, 0 results sent"
    );
}
