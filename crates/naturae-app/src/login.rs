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
    /// One file, there when the app starts at login. `may_turn_on` is
    /// false for a program that is not where it will stay (macOS: outside
    /// the Applications folders): an entry can then be taken away, not
    /// written.
    File {
        file: PathBuf,
        contents: String,
        may_turn_on: bool,
    },
    /// The program's path cannot be written into an entry safely.
    Unwritable,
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

/// Whether `program` can be named in an entry at all: text, with no
/// control character (a line break would add lines of its own to the
/// entry).
pub fn writable(program: &Path) -> bool {
    program
        .to_str()
        .is_some_and(|p| !p.chars().any(char::is_control))
}

/// The XDG autostart entry, or `None` for a path with a control character
/// in it. `Exec` quotes the path as the Desktop Entry Specification asks:
/// inside the double quotes `"`, `` ` ``, `$` and `\` take a backslash,
/// and every backslash of the value is then written twice (the rule of
/// string values, applied first by whoever reads the file). So a backslash
/// of the path is four, and a quote is `\\"`.
pub fn autostart_entry(program: &Path) -> Option<String> {
    if !writable(program) {
        return None;
    }
    let mut quoted = String::new();
    for c in program.to_str()?.chars() {
        match c {
            '\\' => quoted.push_str(r"\\\\"),
            '"' | '`' | '$' => {
                quoted.push_str(r"\\");
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    Some(format!(
        "[Desktop Entry]\nType=Application\nName={PRODUCT_NAME}\nExec=\"{quoted}\" \
         {BACKGROUND_FLAG}\nX-GNOME-Autostart-enabled=true\n"
    ))
}

/// An entry larger than this is not ours and is not read.
const MOST_ENTRY_BYTES: u64 = 64 * 1024;

/// The program an entry of ours names, as far as it can be read out of
/// it: the first argument of a LaunchAgent, the `Exec` line of an
/// autostart entry. Shown to the person, never run.
fn named_in(entry: &str) -> Option<String> {
    let found = if let Some((_, rest)) = entry.split_once("<key>ProgramArguments</key>") {
        let (_, rest) = rest.split_once("<string>")?;
        let (path, _) = rest.split_once("</string>")?;
        path.replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&")
    } else {
        let line = entry.lines().find_map(|l| l.strip_prefix("Exec="))?;
        line.strip_suffix(BACKGROUND_FLAG)
            .unwrap_or(line)
            .trim()
            .to_string()
    };
    let shown: String = found
        .chars()
        .filter(|c| !c.is_control())
        .take(300)
        .collect();
    (!shown.is_empty()).then_some(shown)
}

/// macOS: whether `program` is inside `/Applications` or the person's own
/// `Applications`, by its name alone (no `..` in it).
fn in_applications(home: &Path, program: &Path) -> bool {
    let plain = program
        .components()
        .all(|c| !matches!(c, std::path::Component::ParentDir));
    plain
        && (program.starts_with("/Applications") || program.starts_with(home.join("Applications")))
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
        if !writable(program) {
            return Self(State::Unwritable);
        }
        Self(match kind {
            Kind::LaunchAgent => State::File {
                file: home
                    .join("Library/LaunchAgents")
                    .join(format!("{BUNDLE_ID}.plist")),
                contents: launch_agent(program),
                may_turn_on: in_applications(home, program),
            },
            Kind::Autostart => match autostart_entry(program) {
                Some(contents) => State::File {
                    file: config
                        .join("autostart")
                        .join(format!("{BUNDLE_ID}.desktop")),
                    contents,
                    may_turn_on: true,
                },
                None => State::Unwritable,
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

    /// Whether the switch does anything here (it may only take away).
    pub fn can_change(&self) -> bool {
        matches!(self.0, State::File { .. } | State::RunKey { .. })
    }

    /// Whether the app can be made to start at login from where it is.
    pub fn may_turn_on(&self) -> bool {
        matches!(
            self.0,
            State::File {
                may_turn_on: true,
                ..
            } | State::RunKey { .. }
        )
    }

    /// Why the switch does nothing, or cannot be turned on, when that is
    /// worth a sentence.
    pub fn note(&self) -> Option<String> {
        match self.0 {
            State::Demo => Some(words::LOGIN_DEMO.into()),
            State::Moved
            | State::File {
                may_turn_on: false, ..
            } => Some(words::login_moved()),
            State::Unwritable => Some(words::LOGIN_ODD_PATH.into()),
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

    /// The entry as it is on this computer: a regular file of a size an
    /// entry has, read without following a link or waiting on a FIFO.
    fn there(file: &Path) -> Option<String> {
        let bytes = naturae_client::fetch::read_regular_file(file, MOST_ENTRY_BYTES).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Read back from the system: does this app start at login?
    pub fn enabled(&self) -> bool {
        match &self.0 {
            State::File { file, .. } => {
                std::fs::symlink_metadata(file).is_ok_and(|m| m.file_type().is_file())
            }
            State::RunKey { .. } => run_key::read().is_some(),
            _ => false,
        }
    }

    /// Whether the entry is there and names another program (the app was
    /// moved since the switch was turned). It is never rewritten unasked:
    /// see [`Login::names_other`].
    pub fn stale(&self) -> bool {
        match &self.0 {
            State::File { file, contents, .. } => {
                self.enabled() && Self::there(file).is_none_or(|there| there != *contents)
            }
            State::RunKey { value } => run_key::read().is_some_and(|there| there != *value),
            _ => false,
        }
    }

    /// What the entry names when it is not this program, to show: the
    /// path read out of it, or the whole value. `None` when there is no
    /// entry or it names this program.
    pub fn names_other(&self) -> Option<String> {
        if !self.stale() {
            return None;
        }
        let named = match &self.0 {
            State::File { file, .. } => Self::there(file).and_then(|there| named_in(&there)),
            State::RunKey { .. } => run_key::read(),
            _ => None,
        };
        Some(named.unwrap_or_else(|| words::LOGIN_UNREADABLE.to_string()))
    }

    /// Starts the app at login, or no longer. Only ever on the person's
    /// own word: the switch of "This computer", or the first run's choice.
    pub fn set(&self, on: bool) -> Result<(), String> {
        match &self.0 {
            State::File {
                may_turn_on: false, ..
            } if on => Err(words::login_moved()),
            State::File { file, contents, .. } => {
                let done = if on {
                    write_entry(file, contents)
                } else {
                    match std::fs::remove_file(file) {
                        Err(why) if why.kind() != std::io::ErrorKind::NotFound => Err(why),
                        _ => Ok(()),
                    }
                };
                done.map_err(|why| why.to_string())
            }
            State::RunKey { value } => run_key::write(on.then_some(value.as_str())),
            State::None | State::Demo | State::Moved | State::Unwritable => Err(self
                .note()
                .unwrap_or_else(|| words::LOGIN_NO_WAY.to_string())),
        }
    }
}

/// Writes the entry whole: its folder must be a real one (not a link), and
/// the file is made new under a random name, never through a link, for
/// this user only, then renamed into place.
fn write_entry(file: &Path, contents: &str) -> std::io::Result<()> {
    let (Some(dir), Some(name)) = (file.parent(), file.file_name().and_then(|n| n.to_str())) else {
        return Err(std::io::Error::other("the entry has no folder"));
    };
    std::fs::create_dir_all(dir)?;
    if !std::fs::symlink_metadata(dir)?.file_type().is_dir() {
        return Err(std::io::Error::other(format!(
            "{} is not a folder (a link?)",
            dir.display()
        )));
    }
    crate::settings::write_private(dir, name, contents.as_bytes())
}

/// The value of this app under [`RUN_KEY`], through the system's `reg`,
/// which is looked up in `PATH` (Windows has no build or test here; a
/// full path under `%SystemRoot%` is for the Windows work to settle).
#[cfg(windows)]
mod run_key {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    use super::{BUNDLE_ID, RUN_KEY};

    /// The app has no console, so `reg` would open one of its own, seen
    /// for a moment, without this.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn reg() -> Command {
        let mut reg = Command::new("reg");
        reg.creation_flags(CREATE_NO_WINDOW);
        reg
    }

    pub fn read() -> Option<String> {
        let output = reg()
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
        let mut reg = reg();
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
