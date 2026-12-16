//! `naturae service`: run `naturae work` in the background at every start.
//!
//! On Linux a systemd user unit, on macOS a launchd agent. Both run the
//! program that wrote them (its full path), at the lowest priority, and
//! restart it after a failure, except after exit code 3 ("update the
//! program"), where restarting would only fail again. Nothing runs as
//! root, and nothing is enabled behind the person's back: `install` writes
//! the file and says the one command that starts it.
//!
//! Windows has no such file: `install` prints the Task Scheduler command
//! instead.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use clap::{Args, Subcommand};

#[derive(Subcommand)]
pub enum ServiceCommand {
    /// Write the service file (systemd on Linux, launchd on macOS) and say how to start it.
    Install(InstallArgs),
    /// Print the service file instead of writing it.
    Show(InstallArgs),
    /// Delete the service file (stop the service first, as `install` said).
    Uninstall,
}

#[derive(Args, Clone)]
pub struct InstallArgs {
    /// Stars searched at the same time (as `work --jobs`).
    #[arg(long, default_value_t = 1)]
    jobs: usize,
    /// Cap the download rate, in megabits per second (as `work --max-mbps`).
    #[arg(long)]
    max_mbps: Option<f64>,
    /// The token file given to `naturae link --token-file` (as `work --token-file`).
    #[arg(long, env = "NATURAE_TOKEN_FILE")]
    token_file: Option<PathBuf>,
    /// The work folder (as `work --state-dir`).
    #[arg(long)]
    state_dir: Option<PathBuf>,
}

/// Where the service runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Systemd,
    Launchd,
    Windows,
}

impl Kind {
    fn here() -> anyhow::Result<Self> {
        if cfg!(target_os = "linux") {
            Ok(Kind::Systemd)
        } else if cfg!(target_os = "macos") {
            Ok(Kind::Launchd)
        } else if cfg!(windows) {
            Ok(Kind::Windows)
        } else {
            bail!("`naturae service` knows Linux (systemd), macOS and Windows only")
        }
    }
}

const SYSTEMD_NAME: &str = "naturae.service";
const LAUNCHD_LABEL: &str = "wiki.naturae.work";

pub fn run(command: &ServiceCommand) -> anyhow::Result<()> {
    let kind = Kind::here()?;
    match command {
        ServiceCommand::Show(a) => {
            print!("{}", file_text(kind, &program()?, &arguments(a)?)?);
            Ok(())
        }
        ServiceCommand::Install(a) => install(kind, a),
        ServiceCommand::Uninstall => uninstall(kind),
    }
}

/// The running program's full path: the service runs this very file.
fn program() -> anyhow::Result<PathBuf> {
    let exe = std::env::current_exe().context("finding this program's path")?;
    Ok(exe.canonicalize().unwrap_or(exe))
}

/// The arguments of `work`, with every path made absolute (a service does
/// not start in the folder `install` was run in).
fn arguments(a: &InstallArgs) -> anyhow::Result<Vec<String>> {
    if a.jobs == 0 {
        bail!("--jobs must be at least 1");
    }
    let mut args = vec!["work".to_string(), "--jobs".into(), a.jobs.to_string()];
    if let Some(mbps) = a.max_mbps {
        if !(mbps > 0.0 && mbps.is_finite()) {
            bail!("--max-mbps must be a positive number");
        }
        args.extend(["--max-mbps".into(), mbps.to_string()]);
    }
    for (flag, path) in [
        ("--token-file", &a.token_file),
        ("--state-dir", &a.state_dir),
    ] {
        if let Some(path) = path {
            args.extend([flag.to_string(), absolute(path)?.display().to_string()]);
        }
    }
    Ok(args)
}

fn absolute(path: &Path) -> anyhow::Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(std::env::current_dir()?.join(path))
    }
}

/// Where the service file goes.
fn file_path(kind: Kind) -> anyhow::Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .context("HOME is not set")?;
    match kind {
        Kind::Systemd => {
            let config = std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(".config"));
            Ok(config.join("systemd/user").join(SYSTEMD_NAME))
        }
        Kind::Launchd => Ok(home
            .join("Library/LaunchAgents")
            .join(format!("{LAUNCHD_LABEL}.plist"))),
        Kind::Windows => bail!("Windows has no service file: see `naturae service show`"),
    }
}

fn file_text(kind: Kind, program: &Path, args: &[String]) -> anyhow::Result<String> {
    Ok(match kind {
        Kind::Systemd => systemd_unit(program, args),
        Kind::Launchd => launchd_plist(program, args)?,
        Kind::Windows => windows_task(program, args),
    })
}

fn install(kind: Kind, a: &InstallArgs) -> anyhow::Result<()> {
    let program = program()?;
    let args = arguments(a)?;
    let text = file_text(kind, &program, &args)?;
    if kind == Kind::Windows {
        println!(
            "Windows has no service file. To run `naturae work` at every logon, run this once in PowerShell:\n"
        );
        print!("{text}");
        return Ok(());
    }
    let path = file_path(kind)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    std::fs::write(&path, &text).with_context(|| format!("writing {}", path.display()))?;
    println!("Wrote {}.", path.display());
    println!("It runs: {} {}", program.display(), args.join(" "));
    println!();
    match kind {
        Kind::Systemd => {
            println!("Start it now and at every start of this computer:");
            println!("  systemctl --user daemon-reload");
            println!("  systemctl --user enable --now naturae");
            println!("On a server, let it run while you are logged out:");
            println!("  loginctl enable-linger $USER");
            println!("Follow it with: journalctl --user -u naturae -f");
        }
        Kind::Launchd => {
            println!("Start it now and at every login:");
            println!("  launchctl bootstrap gui/$(id -u) {}", path.display());
            println!("Its output goes to ~/Library/Logs/naturae.log.");
        }
        Kind::Windows => unreachable!(),
    }
    println!("See it with `naturae status`. Remove it with `naturae service uninstall`.");
    Ok(())
}

fn uninstall(kind: Kind) -> anyhow::Result<()> {
    if kind == Kind::Windows {
        println!(
            "Run this in PowerShell: Unregister-ScheduledTask -TaskName Naturae -Confirm:$false"
        );
        return Ok(());
    }
    let path = file_path(kind)?;
    match kind {
        Kind::Systemd => println!("First stop it: systemctl --user disable --now naturae"),
        Kind::Launchd => println!("First stop it: launchctl bootout gui/$(id -u)/{LAUNCHD_LABEL}"),
        Kind::Windows => unreachable!(),
    }
    match std::fs::remove_file(&path) {
        Ok(()) => println!("Deleted {}.", path.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            println!("There is no service file at {}.", path.display())
        }
        Err(e) => return Err(e).with_context(|| format!("deleting {}", path.display())),
    }
    Ok(())
}

/// A word for a systemd command line: quoted when it holds anything but
/// plain characters.
fn systemd_word(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+=:,@".contains(c));
    if plain {
        word.to_string()
    } else {
        let escaped = word
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
            .replace('$', "$$");
        format!("\"{escaped}\"")
    }
}

fn systemd_unit(program: &Path, args: &[String]) -> String {
    let mut line = systemd_word(&program.display().to_string());
    for a in args {
        line.push(' ');
        line.push_str(&systemd_word(a));
    }
    format!(
        "# Written by `naturae service install`. Remove it with `naturae service uninstall`.\n\
         [Unit]\n\
         Description=Naturae: search TESS stars for planets with naturae.wiki\n\
         Documentation=https://naturae.wiki/compute\n\
         Wants=network-online.target\n\
         After=network-online.target\n\
         \n\
         [Service]\n\
         ExecStart={line}\n\
         # SIGTERM: the program finishes its current step and stops.\n\
         TimeoutStopSec=120\n\
         Restart=on-failure\n\
         RestartSec=120\n\
         # 3: the site needs a newer program; restarting would not help.\n\
         RestartPreventExitStatus=3\n\
         Nice=19\n\
         IOSchedulingClass=idle\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n"
    )
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn launchd_plist(program: &Path, args: &[String]) -> anyhow::Result<String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .context("HOME is not set")?;
    let log = home.join("Library/Logs/naturae.log");
    let mut items = format!(
        "    <string>{}</string>\n",
        xml(&program.display().to_string())
    );
    for a in args {
        items.push_str(&format!("    <string>{}</string>\n", xml(a)));
    }
    let log = xml(&log.display().to_string());
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<!-- Written by `naturae service install`. Remove it with `naturae service uninstall`. -->
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LAUNCHD_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
{items}  </array>
  <key>RunAtLoad</key>
  <true/>
  <!-- Restart after a failure, not after a clean stop. -->
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
  <key>ThrottleInterval</key>
  <integer>120</integer>
  <key>ProcessType</key>
  <string>Background</string>
  <key>LowPriorityIO</key>
  <true/>
  <key>Nice</key>
  <integer>19</integer>
  <key>StandardOutPath</key>
  <string>{log}</string>
  <key>StandardErrorPath</key>
  <string>{log}</string>
</dict>
</plist>
"#
    ))
}

/// A PowerShell word in single quotes.
fn ps_word(word: &str) -> String {
    format!("'{}'", word.replace('\'', "''"))
}

fn windows_task(program: &Path, args: &[String]) -> String {
    let argument = args
        .iter()
        .map(|a| {
            if a.contains(' ') {
                format!("\"{a}\"")
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "$action = New-ScheduledTaskAction -Execute {} -Argument {}\n\
         $trigger = New-ScheduledTaskTrigger -AtLogOn -User $env:USERNAME\n\
         $settings = New-ScheduledTaskSettingsSet -Priority 7 -ExecutionTimeLimit 0 -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 2)\n\
         Register-ScheduledTask -TaskName Naturae -Action $action -Trigger $trigger -Settings $settings\n\
         Start-ScheduledTask -TaskName Naturae\n",
        ps_word(&program.display().to_string()),
        ps_word(&argument)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(token: Option<&str>) -> InstallArgs {
        InstallArgs {
            jobs: 2,
            max_mbps: Some(5.0),
            token_file: token.map(PathBuf::from),
            state_dir: None,
        }
    }

    // Units and agents are written on Unix, with its paths and HOME.
    #[cfg(unix)]
    #[test]
    fn the_unit_runs_work_with_absolute_paths() {
        let a = arguments(&args(Some("token"))).unwrap();
        assert_eq!(&a[..5], ["work", "--jobs", "2", "--max-mbps", "5"]);
        assert_eq!(a[5], "--token-file");
        assert!(Path::new(&a[6]).is_absolute(), "{a:?}");
        let unit = systemd_unit(Path::new("/opt/naturae/naturae"), &a);
        assert!(
            unit.contains(
                "ExecStart=/opt/naturae/naturae work --jobs 2 --max-mbps 5 --token-file /"
            )
        );
        assert!(unit.contains("RestartPreventExitStatus=3"));
    }

    #[cfg(unix)]
    #[test]
    fn odd_paths_are_quoted() {
        let unit = systemd_unit(
            Path::new("/home/a b/naturae"),
            &["work".into(), "--state-dir".into(), "/x/100%".into()],
        );
        assert!(
            unit.contains(r#"ExecStart="/home/a b/naturae" work --state-dir "/x/100%%""#),
            "{unit}"
        );
        let plist = launchd_plist(Path::new("/Users/a&b/naturae"), &["work".into()]).unwrap();
        assert!(plist.contains("<string>/Users/a&amp;b/naturae</string>"));
    }

    #[test]
    fn odd_paths_are_quoted_for_powershell() {
        let ps = windows_task(Path::new(r"C:\It's\naturae.exe"), &["work".into()]);
        assert!(
            ps.contains(r"-Execute 'C:\It''s\naturae.exe' -Argument 'work'"),
            "{ps}"
        );
    }

    #[test]
    fn nonsense_is_refused() {
        let mut a = args(None);
        a.jobs = 0;
        assert!(arguments(&a).is_err());
        let mut a = args(None);
        a.max_mbps = Some(-1.0);
        assert!(arguments(&a).is_err());
    }
}
