//! Start at login (plan, Task 14; D14): asked for, read back, taken away.
//! Every case works in a home folder of its own under the temporary
//! folder: nothing here writes to this computer's real login items, and
//! nothing is asked of launchd or of the registry.

use std::path::{Path, PathBuf};

use naturae_app::login::{self, Kind, Login};

fn home(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("naturae-app-login-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const PROGRAM: &str = "/Applications/Naturae & co.app/Contents/MacOS/naturae-app";

#[test]
fn enable_then_read_back_then_disable() {
    for (kind, name, file) in [
        (
            Kind::LaunchAgent,
            "agent",
            "Library/LaunchAgents/wiki.naturae.desktop.plist",
        ),
        (
            Kind::Autostart,
            "autostart",
            ".config/autostart/wiki.naturae.desktop.desktop",
        ),
    ] {
        let home = home(name);
        let login = Login::at(kind, &home, Path::new(PROGRAM));
        let file = home.join(file);
        assert_eq!(login.file().as_deref(), Some(file.as_path()));
        assert!(login.can_change());
        assert!(!login.enabled(), "off until asked");
        assert!(!file.exists());

        login.set(true).unwrap();
        assert!(login.enabled());
        let written = std::fs::read_to_string(&file).unwrap();
        assert!(written.contains("--background"), "{written}");
        assert!(written.contains("naturae-app"), "{written}");
        // Asked twice: the same file.
        login.set(true).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), written);

        login.set(false).unwrap();
        assert!(!login.enabled());
        assert!(!file.exists());
        // Taken away twice: nothing to do, and no fault.
        login.set(false).unwrap();
        // The folder of the other programs' entries stays.
        assert!(file.parent().unwrap().is_dir());
    }
}

#[test]
fn the_launch_agent_names_the_program_found_at_run_time() {
    let plist = login::launch_agent(Path::new(PROGRAM));
    for key in ["Label", "ProgramArguments", "RunAtLoad", "ProcessType"] {
        assert!(plist.contains(&format!("<key>{key}</key>")), "{key}");
    }
    assert!(plist.contains("<string>wiki.naturae.desktop</string>"));
    // The path as XML, with its ampersand.
    assert!(
        plist.contains(
            "<string>/Applications/Naturae &amp; co.app/Contents/MacOS/naturae-app</string>"
        ),
        "{plist}"
    );
    assert!(plist.contains("<string>--background</string>"));
    // Started once at login, never restarted by launchd.
    assert!(!plist.contains("KeepAlive"));
}

/// The Desktop Entry Specification: inside the quotes `"`, `` ` ``, `$`
/// and `\` take a backslash, and each backslash of the value is written
/// twice; `%` is `%%`.
#[test]
fn the_autostart_entry_quotes_the_program() {
    let entry = login::autostart_entry(Path::new("/opt/My \"apps\"/50%/a\\b$c`d/naturae-app"))
        .expect("a path of plain text");
    assert!(entry.starts_with("[Desktop Entry]\n"));
    assert!(entry.contains("Type=Application\n"));
    let exec = r#"Exec="/opt/My \\"apps\\"/50%%/a\\\\b\\$c\\`d/naturae-app" --background"#;
    assert!(entry.contains(&format!("{exec}\n")), "{entry}");
    assert_eq!(entry.lines().count(), 5, "{entry}");
}

/// A line break in the path would add lines of its own to the entry (a
/// second `Exec`): no entry is made of such a path, on any system.
#[test]
fn a_path_with_control_characters_is_never_written() {
    for odd in [
        "/opt/a\nExec=/bin/sh/naturae-app",
        "/opt/a\r/b",
        "/opt/\u{1b}[0m/b",
        "/opt/a\tb",
    ] {
        assert!(login::autostart_entry(Path::new(odd)).is_none(), "{odd:?}");
        for kind in [Kind::Autostart, Kind::LaunchAgent] {
            let home = home("control");
            let login = Login::at(kind, &home, Path::new(odd));
            assert!(!login.can_change() && !login.may_turn_on());
            assert!(login.set(true).is_err());
            assert!(login.note().is_some());
            assert!(!home.join(".config").exists() && !home.join("Library").exists());
        }
    }
}

/// macOS: only a program inside an Applications folder is written into a
/// LaunchAgent; anywhere else the switch says to move it first. An entry
/// already there can still be taken away.
#[test]
fn only_a_program_in_applications_can_be_switched_on() {
    let home = home("outside");
    for outside in [
        home.join("Downloads/Naturae.app/Contents/MacOS/naturae-app"),
        "/Applications/../tmp/Naturae.app/Contents/MacOS/naturae-app".into(),
        "/tmp/Applications/Naturae.app/Contents/MacOS/naturae-app".into(),
    ] {
        let login = Login::at(Kind::LaunchAgent, &home, &outside);
        assert!(!login.may_turn_on(), "{outside:?}");
        let why = login.set(true).unwrap_err();
        assert!(why.contains("Applications folder"), "{why}");
        assert!(login.note().unwrap().contains("Applications folder"));
        assert!(!login.enabled() && !home.join("Library").exists());
    }
    // The person's own Applications folder counts.
    let own = home.join("Applications/Naturae.app/Contents/MacOS/naturae-app");
    let login = Login::at(Kind::LaunchAgent, &home, &own);
    assert!(login.may_turn_on() && login.note().is_none());
    login.set(true).unwrap();
    // The same entry, seen by a copy that is somewhere else: shown, and
    // it can be taken away but not rewritten.
    let elsewhere = home.join("Downloads/Naturae.app/Contents/MacOS/naturae-app");
    let other = Login::at(Kind::LaunchAgent, &home, &elsewhere);
    assert!(other.enabled() && other.can_change() && !other.may_turn_on());
    assert_eq!(other.names_other().as_deref(), own.to_str());
    assert!(other.set(true).is_err());
    other.set(false).unwrap();
    assert!(!other.enabled());
}

/// An entry that names another place is told, and is left exactly as it
/// is until the person turns the switch.
#[test]
fn an_entry_of_another_place_is_shown_and_not_rewritten() {
    let home = home("stale");
    let login = Login::at(Kind::LaunchAgent, &home, Path::new(PROGRAM));
    let file = login.file().unwrap();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let old = login::launch_agent(Path::new("/Applications/Old & gone.app/Contents/MacOS/x"));
    std::fs::write(&file, &old).unwrap();
    assert!(login.enabled() && login.stale());
    assert_eq!(
        login.names_other().as_deref(),
        Some("/Applications/Old & gone.app/Contents/MacOS/x")
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), old, "read only");
    login.set(true).unwrap();
    assert!(!login.stale() && login.names_other().is_none());
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("Naturae &amp; co.app")
    );
}

/// A link or a FIFO where the entry goes is never read through, written
/// through or waited on.
#[cfg(unix)]
#[test]
fn a_link_or_a_fifo_in_place_of_the_entry_is_not_followed() {
    use std::os::unix::fs::PermissionsExt;
    let home = home("link");
    let login = Login::at(Kind::LaunchAgent, &home, Path::new(PROGRAM));
    let file = login.file().unwrap();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let target = home.join("target");
    std::fs::write(&target, "someone else's file").unwrap();
    std::os::unix::fs::symlink(&target, &file).unwrap();
    assert!(!login.enabled(), "a link is not an entry");
    login.set(true).unwrap();
    assert_eq!(
        std::fs::read_to_string(&target).unwrap(),
        "someone else's file"
    );
    let meta = std::fs::symlink_metadata(&file).unwrap();
    assert!(meta.file_type().is_file());
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    // No part file is left beside it.
    assert_eq!(
        std::fs::read_dir(file.parent().unwrap()).unwrap().count(),
        1
    );

    std::fs::remove_file(&file).unwrap();
    let made = std::process::Command::new("/usr/bin/mkfifo")
        .arg(&file)
        .status();
    if made.is_ok_and(|s| s.success()) {
        let started = std::time::Instant::now();
        assert!(!login.enabled() && !login.stale() && login.names_other().is_none());
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }
}

/// Windows: the user's own key, never the computer's (auto-launch tries
/// HKEY_LOCAL_MACHINE first; this code names its key itself).
#[test]
fn the_run_key_is_under_hkcu() {
    assert!(login::RUN_KEY.starts_with("HKCU\\"));
    assert!(!login::RUN_KEY.contains("HKLM"));
    assert!(!login::RUN_KEY.contains("LOCAL_MACHINE"));
    assert_eq!(
        login::run_value(Path::new("C:\\Program Files\\Naturae\\naturae-app.exe")),
        "\"C:\\Program Files\\Naturae\\naturae-app.exe\" --background"
    );
}

/// A test build must never install itself at login.
#[test]
fn the_demo_build_cannot_be_started_at_login() {
    let login = Login::demo();
    assert!(!login.can_change());
    assert!(!login.enabled());
    assert!(login.file().is_none());
    assert!(login.set(true).is_err());
    assert!(login.note().unwrap().contains("demo"));
}

/// A program macOS runs from a moved, read-only copy (an app opened where
/// it was downloaded) has no lasting path to give launchd.
#[test]
fn a_translocated_program_is_not_installed() {
    let home = home("translocated");
    let program = Path::new(
        "/private/var/folders/ab/T/AppTranslocation/1234/d/Naturae.app/Contents/MacOS/naturae-app",
    );
    let login = Login::at(Kind::LaunchAgent, &home, program);
    assert!(!login.can_change());
    assert!(login.set(true).is_err());
    assert!(!home.join("Library").exists());
    assert!(login.note().unwrap().contains("Applications"));
}

#[test]
fn nothing_to_change_changes_nothing() {
    let login = Login::none();
    assert!(!login.can_change());
    assert!(!login.enabled());
    assert!(login.set(true).is_err());
    assert!(login.note().is_none());
}
