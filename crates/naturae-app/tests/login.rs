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

#[test]
fn the_autostart_entry_quotes_the_program() {
    let entry = login::autostart_entry(Path::new("/opt/My \"apps\"/50%/naturae-app"));
    assert!(entry.starts_with("[Desktop Entry]\n"));
    assert!(entry.contains("Type=Application\n"));
    assert!(
        entry.contains("Exec=\"/opt/My \\\"apps\\\"/50%%/naturae-app\" --background\n"),
        "{entry}"
    );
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
