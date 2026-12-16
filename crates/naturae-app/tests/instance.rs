//! One app at a time: the lock, and the channel a second launch says
//! `show` on. Every folder is a temporary one of the test; the app's real
//! folder and its socket are never touched.
#![cfg(unix)]

use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use naturae_app::instance::{self, Claim, Instance};

/// A fresh app folder of one test; `deep` makes its path longer than a
/// socket's may be.
fn folder(name: &str, deep: bool) -> PathBuf {
    let mut dir =
        std::env::temp_dir().join(format!("naturae-app-inst-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    if deep {
        dir = dir.join("a-folder-with-a-long-name-".repeat(4));
    }
    dir.join("app")
}

fn remove(dir: &std::path::Path) {
    let top = std::env::temp_dir();
    let mut dir = dir.to_path_buf();
    while dir.parent().is_some_and(|p| p != top) {
        dir.pop();
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// The first app in `dir`, counting the times it is told to show.
fn first(dir: &std::path::Path) -> (Instance, Arc<AtomicUsize>) {
    let shows = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&shows);
    let claim = instance::claim(dir, move || {
        count.fetch_add(1, Ordering::SeqCst);
    })
    .unwrap();
    let Claim::First(instance) = claim else {
        panic!("the folder was free");
    };
    assert!(instance.listening());
    (instance, shows)
}

/// Waits until `shows` is `n`, then a little longer to see it stay.
#[track_caller]
fn settles_at(shows: &AtomicUsize, n: usize) {
    let end = Instant::now() + Duration::from_secs(5);
    while shows.load(Ordering::SeqCst) < n && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(shows.load(Ordering::SeqCst), n);
}

fn say(dir: &std::path::Path, bytes: &[u8]) {
    let mut caller = instance::connect(dir).unwrap();
    // A listener that stopped reading is no error of the caller's.
    let _ = caller.write_all(bytes);
}

#[test]
fn instance_channel_accepts_only_show() {
    assert!(instance::accepts(b"show"));
    assert!(instance::accepts(b"show\n"));
    for other in [
        &b""[..],
        b"\n",
        b"show\n\n",
        b"show\r\n",
        b"show ",
        b" show",
        b"SHOW",
        b"shows",
        b"show\nshow\n",
        b"quit",
        b"show\0",
    ] {
        assert!(!instance::accepts(other), "{other:?}");
    }

    for deep in [false, true] {
        let dir = folder(if deep { "only-show-deep" } else { "only-show" }, deep);
        let (_first, shows) = first(&dir);

        // Garbage, other words, the word with more after it.
        for other in [
            &b"quit\n"[..],
            b"open https://example.org/\n",
            b"\xff\xfe\x00\x01",
            b"show\nshow\n",
            b"show me\n",
            b"",
        ] {
            say(&dir, other);
        }
        // A long input: a megabyte, none of it kept.
        say(&dir, &vec![b's'; 1 << 20]);
        // A megabyte that starts with the word.
        let mut long = b"show\n".to_vec();
        long.resize(1 << 20, b'\n');
        say(&dir, &long);
        // A caller that says nothing and stays: not waited for long.
        let silent = instance::connect(&dir).unwrap();
        settles_at(&shows, 0);

        // The word, twice, each from a caller of its own.
        say(&dir, b"show\n");
        say(&dir, b"show\n");
        settles_at(&shows, 2);
        // Without a line end it is the word all the same.
        say(&dir, b"show");
        settles_at(&shows, 3);
        drop(silent);
        remove(&dir);
    }
}

#[test]
fn instance_socket_is_private() {
    for deep in [false, true] {
        let dir = folder(if deep { "private-deep" } else { "private" }, deep);
        let (_first, _) = first(&dir);
        let socket = instance::socket_path(&dir);
        assert_eq!(
            socket.as_os_str().len() > 100,
            deep,
            "the test means both a short path and a long one: {socket:?}"
        );
        // The socket is in the app folder itself, whatever its depth.
        let meta = std::fs::symlink_metadata(&socket).unwrap();
        assert!(std::os::unix::fs::FileTypeExt::is_socket(&meta.file_type()));
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        // Owned by this user: as a file made here and now.
        let mine = dir.join("mine");
        std::fs::write(&mine, b"").unwrap();
        let me = std::fs::metadata(&mine).unwrap().uid();
        assert_eq!(meta.uid(), me);
        let folder = std::fs::metadata(&dir).unwrap();
        assert_eq!(folder.permissions().mode() & 0o777, 0o700);
        assert_eq!(folder.uid(), me);
        let lock = std::fs::metadata(dir.join("instance.lock")).unwrap();
        assert_eq!(lock.permissions().mode() & 0o777, 0o600);
        // The link a long path is reached through did not stay.
        let links = std::fs::read_dir("/tmp")
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(&format!("naturae-{}-", std::process::id()))
            })
            .count();
        assert_eq!(links, 0);
        remove(&dir);
    }
}

#[test]
fn second_launch_shows_and_exits() {
    for deep in [false, true] {
        let dir = folder(if deep { "second-deep" } else { "second" }, deep);
        // A socket a dead app left behind does not stop the first launch.
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(instance::socket_path(&dir), b"").unwrap();
        let (first_app, shows) = first(&dir);

        // The second launch: told that it is the second, and the first
        // was told to show its window. It makes nothing of its own.
        for n in 1..=2 {
            let second = instance::claim(&dir, || panic!("the second app is never shown")).unwrap();
            assert!(matches!(second, Claim::Second { shown: true }));
            settles_at(&shows, n);
        }

        // Once the first app is gone, the folder is free again.
        drop(first_app);
        assert!(!instance::socket_path(&dir).exists());
        let (_again, again) = first(&dir);
        settles_at(&again, 0);
        settles_at(&shows, 2);
        remove(&dir);
    }
}
