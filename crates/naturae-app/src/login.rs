//! Start at login (plan, Task 14; D14): off until the person asks, read
//! back from the system each time, and taken away the same way.
//!
//! - **macOS:** a LaunchAgent of the person, one small file in
//!   `~/Library/LaunchAgents`. launchd reads that folder at the next log
//!   in; nothing is asked of `launchctl`. It is the way of a build without
//!   a signature; a signed build should move to `SMAppService`, which
//!   shows the app under "Login Items" by its name.
//! - **Linux:** an XDG autostart entry, `~/.config/autostart/*.desktop`.
//! - **Windows:** a value under the person's own `Run` key (`HKCU`, never
//!   `HKLM`), written by the system's `reg`.
//!
//! The entry names the program as it is found when the switch is turned
//! (`current_exe`), with `--background`: started at login, the app opens
//! no window, only its icon. The demo build never installs itself.

use std::path::{Path, PathBuf};

use crate::brand::{BUNDLE_ID, PRODUCT_NAME};
use crate::text::computer as words;

/// What the app is told when the system starts it at login.
pub const BACKGROUND_FLAG: &str = "--background";

/// Windows: the person's own key. Never the computer's.
pub const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// How a system starts a program at login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// macOS: `Library/LaunchAgents/<identifier>.plist` in the home folder.
    LaunchAgent,
    /// Linux: `.config/autostart/<identifier>.desktop` in the home folder.
    Autostart,
    /// Windows: a value named by the identifier under [`RUN_KEY`].
    RunKey,
}

#[derive(Debug, Clone)]
enum State {
    /// Nothing to change (pictures, tests, a system without a way).
    None,
    /// The demo build: never installed.
    Demo,
    /// macOS runs the program from a moved, read-only copy: its path
    /// does not last.
    Moved,
    /// One file, there when the app starts at login.
    File { file: PathBuf, contents: String },
    /// One value of the registry.
    RunKey { value: String },
}

/// This computer's "start at login" for this app.
#[derive(Debug, Clone)]
pub struct Login(State);

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The LaunchAgent: this program with `--background`, once, at log in.
pub fn launch_agent(program: &Path) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{BUNDLE_ID}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{}</string>
		<string>{BACKGROUND_FLAG}</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>ProcessType</key>
	<string>Interactive</string>
</dict>
</plist>
"#,
        xml(&program.to_string_lossy())
    )
}

/// The XDG autostart entry. `Exec` quotes the path as the Desktop Entry
/// Specification asks.
pub fn autostart_entry(program: &Path) -> String {
    let mut quoted = String::new();
    for c in program.to_string_lossy().chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                quoted.push('\\');
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    format!(
        "[Desktop Entry]\nType=Application\nName={PRODUCT_NAME}\nExec=\"{quoted}\" \
         {BACKGROUND_FLAG}\nX-GNOME-Autostart-enabled=true\n"
    )
}

/// The value under [`RUN_KEY`].
pub fn run_value(program: &Path) -> String {
    format!("\"{}\" {BACKGROUND_FLAG}", program.to_string_lossy())
}

impl Login {
    /// Nothing can be changed and nothing is read.
    pub fn none() -> Self {
        Self(State::None)
    }

    /// The demo build: the switch is off and stays off.
    pub fn demo() -> Self {
        Self(State::Demo)
    }

    /// The entry of `program` for a home folder. Tests hand in a
    /// temporary one.
    pub fn at(kind: Kind, home: &Path, program: &Path) -> Self {
        let config = home.join(".config");
        Self::in_folders(kind, home, &config, program)
    }

    fn in_folders(kind: Kind, home: &Path, config: &Path, program: &Path) -> Self {
        if program
            .components()
            .any(|c| c.as_os_str() == "AppTranslocation")
        {
            return Self(State::Moved);
        }
        Self(match kind {
            Kind::LaunchAgent => State::File {
                file: home
                    .join("Library/LaunchAgents")
                    .join(format!("{BUNDLE_ID}.plist")),
                contents: launch_agent(program),
            },
            Kind::Autostart => State::File {
                file: config
                    .join("autostart")
                    .join(format!("{BUNDLE_ID}.desktop")),
                contents: autostart_entry(program),
            },
            Kind::RunKey => State::RunKey {
                value: run_value(program),
            },
        })
    }

    /// This computer's own, for the program that is running. Only
    /// `main.rs` asks for it, and never in the demo build.
    pub fn real() -> Self {
        let kind = if cfg!(target_os = "macos") {
            Kind::LaunchAgent
        } else if cfg!(windows) {
            Kind::RunKey
        } else if cfg!(target_os = "linux") {
            Kind::Autostart
        } else {
            return Self::none();
        };
        let Ok(program) = std::env::current_exe() else {
            return Self::none();
        };
        let home = std::env::home_dir().filter(|home| home.is_absolute());
        let Some(home) = home.or_else(|| (kind == Kind::RunKey).then(PathBuf::new)) else {
            return Self::none();
        };
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .unwrap_or_else(|| home.join(".config"));
        Self::in_folders(kind, &home, &config, &program)
    }

    /// Whether the switch does anything here.
    pub fn can_change(&self) -> bool {
        matches!(self.0, State::File { .. } | State::RunKey { .. })
    }

    /// Why the switch does nothing, when that is worth a sentence.
    pub fn note(&self) -> Option<String> {
        match self.0 {
            State::Demo => Some(words::LOGIN_DEMO.into()),
            State::Moved => Some(words::login_moved()),
            _ => None,
        }
    }

    /// The file that starts the app at login, where there is one.
    pub fn file(&self) -> Option<PathBuf> {
        match &self.0 {
            State::File { file, .. } => Some(file.clone()),
            _ => None,
        }
    }

    /// Read back from the system: does this app start at login?
    pub fn enabled(&self) -> bool {
        match &self.0 {
            State::File { file, .. } => file.is_file(),
            State::RunKey { .. } => run_key::read().is_some(),
            _ => false,
        }
    }

    /// Whether the entry is there and names another program (the app was
    /// moved since the switch was turned).
    pub fn stale(&self) -> bool {
        match &self.0 {
            State::File { file, contents } => {
                std::fs::read_to_string(file).is_ok_and(|there| there != *contents)
            }
            State::RunKey { value } => run_key::read().is_some_and(|there| there != *value),
            _ => false,
        }
    }

    /// Starts the app at login, or no longer.
    pub fn set(&self, on: bool) -> Result<(), String> {
        match &self.0 {
            State::File { file, contents } => {
                let done = if on {
                    file.parent()
                        .map_or(Ok(()), std::fs::create_dir_all)
                        .and_then(|()| std::fs::write(file, contents))
                } else {
                    match std::fs::remove_file(file) {
                        Err(why) if why.kind() != std::io::ErrorKind::NotFound => Err(why),
                        _ => Ok(()),
                    }
                };
                done.map_err(|why| why.to_string())
            }
            State::RunKey { value } => run_key::write(on.then_some(value.as_str())),
            State::None | State::Demo | State::Moved => Err(self
                .note()
                .unwrap_or_else(|| words::LOGIN_NO_WAY.to_string())),
        }
    }
}

/// The value of this app under [`RUN_KEY`], through the system's `reg`.
#[cfg(windows)]
mod run_key {
    use std::process::Command;

    use super::{BUNDLE_ID, RUN_KEY};

    pub fn read() -> Option<String> {
        let output = Command::new("reg")
            .args(["query", RUN_KEY, "/v", BUNDLE_ID])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        // "    <name>    REG_SZ    <value>"
        let text = String::from_utf8_lossy(&output.stdout);
        let (_, value) = text.split_once("REG_SZ")?;
        Some(value.lines().next()?.trim().to_string())
    }

    pub fn write(value: Option<&str>) -> Result<(), String> {
        let mut reg = Command::new("reg");
        match value {
            Some(value) => reg.args([
                "add", RUN_KEY, "/v", BUNDLE_ID, "/t", "REG_SZ", "/d", value, "/f",
            ]),
            None if read().is_none() => return Ok(()),
            None => reg.args(["delete", RUN_KEY, "/v", BUNDLE_ID, "/f"]),
        };
        match reg.output() {
            Ok(output) if output.status.success() => Ok(()),
            Ok(output) => Err(String::from_utf8_lossy(&output.stderr).trim().to_string()),
            Err(why) => Err(why.to_string()),
        }
    }
}

#[cfg(not(windows))]
mod run_key {
    pub fn read() -> Option<String> {
        None
    }

    pub fn write(_value: Option<&str>) -> Result<(), String> {
        Err(super::words::LOGIN_NO_WAY.to_string())
    }
}
