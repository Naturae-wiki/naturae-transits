//! The app's own files (settings, history, the lock): read as regular
//! files only, without following a link or waiting on a FIFO, and written
//! through a new file of a random name that is renamed into place. Every
//! folder is a temporary one of the test.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use naturae_app::history::History;
use naturae_app::settings::{self, Settings};
use naturae_app::{instance, settings::DEFAULT_JOBS};

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("naturae-app-files-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A FIFO at `path`; `false` where this computer cannot make one.
fn fifo(path: &Path) -> bool {
    std::process::Command::new("/usr/bin/mkfifo")
        .arg(path)
        .status()
        .is_ok_and(|s| s.success())
}

/// Runs `work` and fails if it takes long: a read that waits on a FIFO
/// would never come back.
fn at_once<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(work()));
    let started = Instant::now();
    let out = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the read waited instead of failing");
    assert!(started.elapsed() < Duration::from_secs(5));
    out
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_fifo_or_a_link_in_place_of_the_settings_is_the_defaults_at_once() {
    let dir = folder("settings-fifo");
    if fifo(&dir.join("settings.json")) {
        let at = dir.clone();
        let read = at_once(move || settings::load(&at));
        assert_eq!(read.jobs, DEFAULT_JOBS);
    }
    let dir = folder("settings-link");
    std::fs::write(dir.join("elsewhere.json"), r#"{"jobs": 3}"#).unwrap();
    std::os::unix::fs::symlink(dir.join("elsewhere.json"), dir.join("settings.json")).unwrap();
    assert_eq!(
        settings::load(&dir).jobs,
        DEFAULT_JOBS,
        "a link is not read"
    );
}

#[test]
fn settings_are_written_new_and_never_through_a_link() {
    let dir = folder("settings-write");
    let target = dir.join("target");
    std::fs::write(&target, "someone else's file").unwrap();
    std::os::unix::fs::symlink(&target, dir.join("settings.json")).unwrap();
    // The old fixed name of the part file, as a link: not written through.
    std::os::unix::fs::symlink(&target, dir.join("settings.json.part")).unwrap();
    settings::save(&dir, &Settings::default()).unwrap();
    assert_eq!(
        std::fs::read_to_string(&target).unwrap(),
        "someone else's file"
    );
    let meta = std::fs::symlink_metadata(dir.join("settings.json")).unwrap();
    assert!(meta.file_type().is_file());
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    assert_eq!(
        names(&dir),
        ["settings.json", "settings.json.part", "target"],
        "no part file of ours is left"
    );
    assert_eq!(settings::load(&dir).jobs, DEFAULT_JOBS);
}

/// The app's folder gets the check the work folder gets.
#[test]
fn an_app_folder_that_is_a_link_or_open_to_others_is_refused() {
    let top = folder("dir-check");
    let real = top.join("real");
    std::fs::create_dir(&real).unwrap();
    let link = top.join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    assert!(settings::save(&link, &Settings::default()).is_err());
    assert!(names(&real).is_empty());

    let open = top.join("open");
    std::fs::create_dir(&open).unwrap();
    std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).unwrap();
    let why = settings::save(&open, &Settings::default()).unwrap_err();
    assert!(why.to_string().contains("other users"), "{why}");
    assert!(names(&open).is_empty());
    assert!(matches!(instance::claim(&open, || {}), Err(_)));

    // One of ours that others could only read is made private.
    let ours = top.join("ours");
    std::fs::create_dir(&ours).unwrap();
    std::fs::set_permissions(&ours, std::fs::Permissions::from_mode(0o755)).unwrap();
    settings::save(&ours, &Settings::default()).unwrap();
    let mode = std::fs::metadata(&ours).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    // A new one is private from the start.
    let new = top.join("new/deeper");
    settings::save(&new, &Settings::default()).unwrap();
    let mode = std::fs::metadata(&new).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
fn a_fifo_or_a_link_in_place_of_the_history_fails_at_once() {
    let dir = folder("history-fifo");
    let state = folder("history-fifo-state");
    if fifo(&dir.join("history.jsonl")) {
        let (at, work) = (dir.clone(), state.clone());
        assert!(at_once(move || History::open(&at, &work).is_err()));
    }
    let dir = folder("history-link");
    std::fs::write(dir.join("elsewhere"), "").unwrap();
    std::os::unix::fs::symlink(dir.join("elsewhere"), dir.join("history.jsonl")).unwrap();
    assert!(History::open(&dir, &state).is_err());
}

#[test]
fn the_lock_is_never_opened_through_a_link() {
    let dir = folder("lock-link");
    let target = dir.join("target");
    std::fs::write(&target, "kept").unwrap();
    std::os::unix::fs::symlink(&target, dir.join("instance.lock")).unwrap();
    assert!(matches!(instance::claim(&dir, || {}), Err(_)));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "kept");
}
