//! The `link`, `unlink` and `status` commands, and linking as two steps
//! ([`start`], then [`Pending::poll_once`] until it is done) for a window
//! that shows the code and waits.

use std::fmt;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use transit_protocol::{ErrorCode, LinkRequest, Scope, clean_label};

use crate::api::{ApiError, Coordinator, Secret, client_info, plain, user_error};
use crate::token::{Slot, TokenStore};

/// Longest a link may stay open, whatever the server says.
const MAX_LINK_SECONDS: u32 = 1800;
/// Bounds of the polling interval, whatever the server says.
const MIN_INTERVAL: u32 = 1;
const MAX_INTERVAL: u32 = 60;
/// Added to the interval each time the server says `slow_down` (RFC 8628).
const SLOW_DOWN_STEP: u32 = 5;
/// Consecutive failed polls (network, busy server) before giving up.
const MAX_POLL_FAILURES: u32 = 5;
/// Most campaigns `status` lists.
const MAX_CAMPAIGNS_SHOWN: usize = 50;

/// Added to every refusal after the site may have created the device.
const LISTED_HINT: &str = "The computer may now appear on your account page on naturae.wiki: \
                           remove it there, then link again";

/// What the volunteer asked for.
pub struct LinkOptions {
    pub verifier: bool,
    /// The computer's name, already chosen (the host name by default).
    pub label: String,
    /// Whether the volunteer chose the name (`--name`).
    pub named: bool,
    pub no_browser: bool,
}

/// What `link` needs from the outside, so tests need neither a clock nor a
/// browser.
pub struct Env<'a> {
    pub sleeper: &'a dyn Fn(Duration),
    pub now: &'a dyn Fn() -> Instant,
    pub opener: &'a dyn Fn(&str) -> Result<()>,
}

/// A user code as the site issues it: capitals, digits and dashes.
fn plausible_user_code(code: &str) -> bool {
    (4..=16).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
}

/// This computer already has a token in the slot asked for. Its text is the
/// command line's; a window can tell it apart and skip to "connected".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlreadyLinked {
    pub verifier: bool,
}

impl fmt::Display for AlreadyLinked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "This computer is already linked. Run `naturae-transits unlink{}` first.",
            if self.verifier { " --verifier" } else { "" }
        )
    }
}

impl std::error::Error for AlreadyLinked {}

/// The device code of a link in progress: sent only with the polls. Its
/// `Debug` is redacted and it has no `Display`.
struct DeviceCode(String);

impl fmt::Debug for DeviceCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DeviceCode(<redacted>)")
    }
}

/// A link started on the site and not yet confirmed: the code to show and
/// the page to open. Poll it with [`Pending::poll_once`] every
/// [`Pending::interval`] until it is linked, refused or expired.
#[derive(Debug)]
pub struct Pending {
    /// The code the owner enters on the site.
    pub user_code: String,
    /// `<base>link`, built from the coordinator's address, never taken from
    /// the site's answer.
    pub page: String,
    /// `<base>link?code=<user code>`: the page to open in the browser.
    pub page_with_code: String,
    expires_at: Instant,
    interval: u32,
    device_code: DeviceCode,
    slot: Slot,
    scope: Scope,
    label: String,
    /// Failed polls in a row (network, busy site).
    failures: u32,
}

/// What one poll found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PollOutcome {
    /// Not confirmed yet: poll again after `next_in`.
    Waiting { next_in: Duration },
    /// Confirmed: the token is saved. `label` is the computer's name on the
    /// account.
    Linked { label: String },
    /// The owner refused the link on the site.
    Refused,
    /// The code expired (its time is over, or the site says so). Nothing is
    /// asked of the site once its time is over.
    Expired,
}

/// Starts a link: asks the site for a code for this computer, named
/// `label` (cleaned as the site cleans it). `base` is the coordinator's
/// address with its trailing slash; the pages are built from it, and an
/// answer naming a page elsewhere is refused. `now` starts the code's time.
/// A slot that already holds a token gives [`AlreadyLinked`] and asks
/// nothing of the site.
pub fn start(
    api: &dyn Coordinator,
    base: &str,
    store: &dyn TokenStore,
    slot: Slot,
    label: &str,
    now: Instant,
) -> Result<Pending> {
    if store.load(slot)?.is_some() {
        return Err(AlreadyLinked {
            verifier: slot == Slot::Verifier,
        }
        .into());
    }
    let scope = match slot {
        Slot::Volunteer => Scope::Volunteer,
        Slot::Verifier => Scope::Verifier,
    };
    let label = clean_label(label);
    let start = api
        .link_start(&LinkRequest {
            device: label.clone(),
            scope,
            client: client_info(),
        })
        .map_err(user_error)?;
    if !start.verification_uri.starts_with(base)
        || !start.verification_uri_complete.starts_with(base)
    {
        bail!("The server named a link page outside {base}: stopping.");
    }
    if !plausible_user_code(&start.user_code) {
        bail!("The server sent a code in a form this program does not accept: stopping.");
    }
    if start.device_code.is_empty() || start.device_code.len() > 256 {
        bail!("The server sent a device code in a form this program does not accept: stopping.");
    }
    if start.expires_in == 0 {
        bail!("The server sent a code that is already expired: stopping.");
    }
    let expires = start.expires_in.min(MAX_LINK_SECONDS);
    let page = format!("{base}link");
    Ok(Pending {
        page_with_code: format!("{page}?code={}", start.user_code),
        page,
        user_code: start.user_code,
        // Measured on the clock, not by counting polls: a computer that
        // sleeps through the wait must not poll with an expired code.
        expires_at: now + Duration::from_secs(u64::from(expires)),
        interval: start.interval.clamp(MIN_INTERVAL, MAX_INTERVAL),
        device_code: DeviceCode(start.device_code),
        slot,
        scope,
        label,
        failures: 0,
    })
}

impl Pending {
    /// How long the code still works at `now`.
    pub fn expires_in(&self, now: Instant) -> Duration {
        self.expires_at.saturating_duration_since(now)
    }

    /// How long to wait before the next poll (it grows when the site says
    /// `slow_down`).
    pub fn interval(&self) -> Duration {
        Duration::from_secs(u64::from(self.interval))
    }

    /// Asks the site once whether the link is confirmed, at `now`. A token
    /// the site grants is checked for its scope and shape and saved in the
    /// store, and nowhere else. A few failed polls in a row (network, busy
    /// site) are waited out; more are an error, as is any other refusal.
    pub fn poll_once(
        &mut self,
        api: &dyn Coordinator,
        store: &dyn TokenStore,
        now: Instant,
    ) -> Result<PollOutcome> {
        if now >= self.expires_at {
            return Ok(PollOutcome::Expired);
        }
        let waiting = |p: &Self| PollOutcome::Waiting {
            next_in: p.interval(),
        };
        match api.link_poll(&self.device_code.0) {
            Ok(granted) => {
                if granted.scope != self.scope {
                    bail!(
                        "The server granted a different kind of access than asked: stopping. \
                         {LISTED_HINT}."
                    );
                }
                Secret::parse(&granted.token).map_err(|e| {
                    e.context(format!(
                        "The server sent a token in a form this program does not accept. \
                         {LISTED_HINT}."
                    ))
                })?;
                store.save(self.slot, &granted.token).map_err(|e| {
                    e.context(format!(
                        "The computer is linked on the site but its token could not be saved. \
                         {LISTED_HINT}."
                    ))
                })?;
                Ok(PollOutcome::Linked {
                    label: self.label.clone(),
                })
            }
            Err(ApiError::Http { body, .. }) if body.error == ErrorCode::AuthorizationPending => {
                self.failures = 0;
                Ok(waiting(self))
            }
            Err(ApiError::Http { body, .. }) if body.error == ErrorCode::SlowDown => {
                self.failures = 0;
                self.interval = (self.interval + SLOW_DOWN_STEP).min(MAX_INTERVAL);
                Ok(waiting(self))
            }
            Err(ApiError::Http { body, .. }) if body.error == ErrorCode::AccessDenied => {
                Ok(PollOutcome::Refused)
            }
            Err(ApiError::Http { body, .. }) if body.error == ErrorCode::ExpiredToken => {
                Ok(PollOutcome::Expired)
            }
            Err(
                err @ (ApiError::Network(_)
                | ApiError::Http {
                    status: 429 | 503, ..
                }),
            ) => {
                self.failures += 1;
                if self.failures >= MAX_POLL_FAILURES {
                    return Err(user_error(err));
                }
                Ok(waiting(self))
            }
            Err(err) => Err(user_error(err)),
        }
    }
}

/// Links this computer: shows the code, waits for the owner to confirm on
/// the site and stores the token, through [`start`] and
/// [`Pending::poll_once`]. `base` is the coordinator's address with its
/// trailing slash; every URL shown or opened is built from it, never taken
/// from the response.
pub fn link(
    api: &dyn Coordinator,
    base: &str,
    store: &dyn TokenStore,
    opts: &LinkOptions,
    env: &Env<'_>,
    out: &mut dyn Write,
) -> Result<()> {
    let slot = Slot::from_flag(opts.verifier);
    // Before the name is shown: an already linked computer is told only that.
    if store.load(slot)?.is_some() {
        return Err(AlreadyLinked {
            verifier: opts.verifier,
        }
        .into());
    }
    let label = clean_label(&opts.label);
    if opts.named {
        writeln!(
            out,
            "This computer will be listed on your account as \"{label}\"."
        )?;
    } else {
        writeln!(
            out,
            "This computer will be listed on your account as \"{label}\" (choose another \
             name with `naturae-transits link --name <name>`)."
        )?;
    }
    let mut pending = start(api, base, store, slot, &label, (env.now)())?;
    writeln!(out, "Open {} and enter {}", pending.page, pending.user_code)?;
    if !opts.no_browser && (env.opener)(&pending.page_with_code).is_err() {
        writeln!(out, "(Could not open a browser: open the page yourself.)")?;
    }
    let mut next = pending.interval();
    while !pending.expires_in((env.now)()).is_zero() {
        (env.sleeper)(next);
        let now = (env.now)();
        match pending.poll_once(api, store, now)? {
            PollOutcome::Waiting { next_in } => next = next_in,
            PollOutcome::Linked { label } => {
                writeln!(
                    out,
                    "Connected as {label}. Run `naturae-transits work{}` to start.",
                    if opts.verifier { " --verifier" } else { "" }
                )?;
                return Ok(());
            }
            PollOutcome::Refused => bail!("The link was refused on the site."),
            // Its time is over: said below.
            PollOutcome::Expired if pending.expires_in(now).is_zero() => break,
            PollOutcome::Expired => {
                bail!("The code expired. Run `naturae-transits link` again.")
            }
        }
    }
    bail!("The code expired before it was confirmed. Run `naturae-transits link` again.")
}

/// What `unlink` was asked.
pub struct UnlinkOptions {
    pub verifier: bool,
    /// Delete the token here without telling the site.
    pub local: bool,
    /// The work loop's state directory, to say what it still holds.
    pub state_dir: Option<PathBuf>,
}

/// Makes a client of the coordinator holding `token`.
pub type Connect<'a> = &'a dyn Fn(String) -> Result<Box<dyn Coordinator>>;

/// `unlink`: the server forgets this computer, then the token is deleted,
/// also when the server says the token is no longer valid. Any other failure
/// keeps the token so the volunteer can try again.
pub fn unlink(
    connect: Connect<'_>,
    store: &dyn TokenStore,
    opts: &UnlinkOptions,
    out: &mut dyn Write,
) -> Result<()> {
    let slot = Slot::from_flag(opts.verifier);
    let Some(token) = store.load(slot)? else {
        writeln!(out, "This computer is not linked.")?;
        return Ok(());
    };
    let local = if opts.verifier {
        "naturae-transits unlink --verifier --local"
    } else {
        "naturae-transits unlink --local"
    };
    if Secret::parse(&token).is_err() {
        // Nothing can be sent with it: delete it here.
        store.delete(slot)?;
        writeln!(
            out,
            "The stored token was damaged and is deleted from this computer. If the computer \
             is still listed on your account page on naturae.wiki, remove it there."
        )?;
    } else if opts.local {
        store.delete(slot)?;
        writeln!(
            out,
            "The token is deleted from this computer. The site was not told: the computer \
             stays listed on your account page on naturae.wiki until you remove it there."
        )?;
    } else {
        let api = connect(token)?;
        match api.unlink() {
            Ok(()) => {
                store.delete(slot)?;
                writeln!(
                    out,
                    "Disconnected. This computer is no longer linked to your account."
                )?;
            }
            Err(ApiError::Http { status: 401, .. }) => {
                store.delete(slot)?;
                writeln!(
                    out,
                    "The site no longer knew this computer. The stored token is deleted."
                )?;
            }
            Err(ApiError::Http { status: 404, .. }) => bail!(
                "The site did not take the request: volunteer computing may be switched off \
                 there. The token is kept. To delete it from this computer only, run `{local}` \
                 (the computer then stays listed on your account page until you remove it \
                 there)."
            ),
            Err(err) => {
                return Err(user_error(err).context(format!(
                    "The computer was not unlinked; the token is kept. To delete it from this \
                     computer only, run `{local}`"
                )));
            }
        }
    }
    if let Some(dir) = &opts.state_dir {
        let waiting = unsent_results(dir);
        if waiting > 0 {
            writeln!(
                out,
                "{waiting} result{} not sent remain in {}. They will not be sent with another \
                 link; you can delete that folder.",
                if waiting == 1 { "" } else { "s" },
                dir.display()
            )?;
        }
    }
    Ok(())
}

/// Result files waiting in a work state directory.
pub fn unsent_results(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir.join("results")).map_or(0, |entries| {
        entries
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".json"))
            .count()
    })
}

/// `status`: what is waiting in the work folder `local` (said first, so it
/// shows also when the site cannot be asked), then what the site knows
/// about this computer and its results.
pub fn status(
    api: &dyn Coordinator,
    local: Option<&std::path::Path>,
    out: &mut dyn Write,
) -> Result<()> {
    if let Some(dir) = local {
        let waiting = unsent_results(dir);
        if waiting > 0 {
            writeln!(
                out,
                "Waiting on this computer: {waiting} result{} not sent yet (in {}); they go \
                 out at the next start of `naturae-transits work`",
                if waiting == 1 { "" } else { "s" },
                dir.display()
            )?;
        }
    }
    let me = api.me().map_err(user_error)?;
    let kind = match me.device.scope {
        Scope::Volunteer => "volunteer",
        Scope::Verifier => "verifier",
    };
    writeln!(out, "Computer: {} ({kind})", plain(&me.device.label))?;
    writeln!(out, "Account: {}", plain(&me.account.name))?;
    writeln!(out, "Stars analysed: {}", me.stars_analysed)?;
    writeln!(
        out,
        "Results waiting for comparison: {}",
        me.results_pending
    )?;
    writeln!(out, "Results agreed: {}", me.results_agreed)?;
    writeln!(out, "Results outvoted: {}", me.results_outvoted)?;
    if me.experimental {
        writeln!(
            out,
            "Signals found: {} (experimental engine: these are not candidates)",
            me.signals
        )?;
    } else {
        writeln!(out, "Signals found: {}", me.signals)?;
    }
    for campaign in me.campaigns.iter().take(MAX_CAMPAIGNS_SHOWN) {
        writeln!(
            out,
            "Campaign {} ({}): {} of {} stars done{}",
            plain(&campaign.title),
            plain(&campaign.name),
            campaign.done,
            campaign.tasks,
            if campaign.experimental {
                " (experimental)"
            } else {
                ""
            }
        )?;
    }
    if me.campaigns.len() > MAX_CAMPAIGNS_SHOWN {
        writeln!(
            out,
            "and {} more campaigns",
            me.campaigns.len() - MAX_CAMPAIGNS_SHOWN
        )?;
    }
    if !me.live.is_empty() {
        writeln!(
            out,
            "Held by this computer on the site: {} star{}",
            me.live.len(),
            if me.live.len() == 1 { "" } else { "s" }
        )?;
        for live in me.live.iter().take(MAX_CAMPAIGNS_SHOWN) {
            let d = live.deadline.to_offset(time::UtcOffset::UTC);
            writeln!(
                out,
                "  TIC {} ({}), until {}-{:02}-{:02} {:02}:{:02} UTC",
                live.tic,
                plain(&live.campaign),
                d.year(),
                u8::from(d.month()),
                d.day(),
                d.hour(),
                d.minute()
            )?;
        }
    }
    Ok(())
}

/// The program that opens a URL, and the arguments before the URL. macOS:
/// the system's own `open`, by its full path, never whatever `PATH` finds
/// first. Windows: the system's URL handler, not `cmd /c start`, which is
/// a shell and reads `&`, `|`, `^` and `%` in the URL its own way (this
/// branch is not compiled or run on the computers the tests run on). Linux
/// has no fixed place for `xdg-open`: it is looked up in `PATH`, as
/// `rundll32` is on Windows.
fn browser_command() -> (&'static str, &'static [&'static str]) {
    if cfg!(target_os = "macos") {
        ("/usr/bin/open", &[])
    } else if cfg!(windows) {
        ("rundll32", &["url.dll,FileProtocolHandler"])
    } else {
        ("xdg-open", &[])
    }
}

/// Opens `url` in the default browser. The URL is passed as one argument,
/// never through a shell.
pub fn open_in_browser(url: &str) -> Result<()> {
    let (program, before) = browser_command();
    let status = std::process::Command::new(program)
        .args(before)
        .arg(url)
        .status()?;
    if !status.success() {
        bail!("the browser command failed");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use transit_protocol::{CampaignProgress, LiveAssignment, MeAccount, MeDevice, MeResponse};
    use uuid::Uuid;

    use super::*;
    use crate::api::{HttpCoordinator, UpdateRequired};
    use crate::http_stub::{Reply, Stub};
    use crate::token::fake::MemoryStore;

    const TOKEN: &str = "nct_ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnop0";
    const DEVICE_CODE: &str = "dc_abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOP";

    fn start_reply(uri: &str) -> Reply {
        Reply::ok(format!(
            r#"{{"device_code":"{DEVICE_CODE}","user_code":"WDJB-MJHT",
               "verification_uri":"{uri}",
               "verification_uri_complete":"{uri}?code=WDJB-MJHT",
               "expires_in":600,"interval":5,"future_field":true}}"#
        ))
    }

    fn pending() -> Reply {
        Reply::new(400, r#"{"error":"authorization_pending"}"#)
    }

    fn granted() -> Reply {
        Reply::ok(format!(
            r#"{{"token":"{TOKEN}","device_id":"{}","scope":"volunteer"}}"#,
            Uuid::nil()
        ))
    }

    /// A stub whose `link` answer names `uri` (`{base}link` by default) and
    /// whose polls answer `polls` in order.
    fn linking(polls: Vec<Reply>, uri: &str) -> (Stub, HttpCoordinator) {
        let mut routes = HashMap::new();
        routes.insert("/api/v1/compute/link".to_string(), vec![start_reply(uri)]);
        routes.insert("/api/v1/compute/link/poll".to_string(), polls);
        let stub = Stub::start_sequences(routes);
        let api = HttpCoordinator::new(&stub.base(), None).unwrap();
        (stub, api)
    }

    struct Harness {
        sleeps: RefCell<Vec<u64>>,
        opened: RefCell<Vec<String>>,
        /// Each sleep moves the clock this many times its length (a computer
        /// that sleeps, or a busy one).
        stretch: u32,
        start: Instant,
        elapsed: std::cell::Cell<Duration>,
    }

    impl Harness {
        fn new() -> Self {
            Self {
                sleeps: RefCell::new(Vec::new()),
                opened: RefCell::new(Vec::new()),
                stretch: 1,
                start: Instant::now(),
                elapsed: std::cell::Cell::new(Duration::ZERO),
            }
        }

        fn run(
            &self,
            api: &HttpCoordinator,
            store: &dyn TokenStore,
            opts: &LinkOptions,
        ) -> (Result<()>, String) {
            let sleeper = |d: Duration| {
                self.sleeps.borrow_mut().push(d.as_secs());
                self.elapsed.set(self.elapsed.get() + d * self.stretch);
            };
            let now = || self.start + self.elapsed.get();
            let opener = |url: &str| {
                self.opened.borrow_mut().push(url.to_string());
                Ok(())
            };
            let env = Env {
                sleeper: &sleeper,
                now: &now,
                opener: &opener,
            };
            let mut out = Vec::new();
            let result = link(api, api.base(), store, opts, &env, &mut out);
            (result, String::from_utf8(out).unwrap())
        }
    }

    fn options() -> LinkOptions {
        LinkOptions {
            verifier: false,
            label: "Test laptop".into(),
            named: false,
            no_browser: false,
        }
    }

    /// The URL is handed to a program that opens it, never to a shell
    /// (`cmd`, `sh`), and on macOS that program is named by its full path.
    #[test]
    fn the_browser_is_never_asked_through_a_shell() {
        let (program, before) = browser_command();
        for shell in ["cmd", "cmd.exe", "sh", "bash", "powershell"] {
            assert_ne!(program, shell);
        }
        assert!(!before.iter().any(|a| a.contains("/c") || *a == "start"));
        if cfg!(target_os = "macos") {
            assert_eq!((program, before.len()), ("/usr/bin/open", 0));
        } else if cfg!(windows) {
            assert_eq!(program, "rundll32");
            assert_eq!(before, ["url.dll,FileProtocolHandler"]);
        }
    }

    #[test]
    fn user_code_shape() {
        assert!(plausible_user_code("WDJB-MJHT"));
        for bad in [
            "",
            "abc",
            "wdjb-mjht",
            "WDJB MJHT",
            "WDJB-MJHT\n",
            "A".repeat(17).as_str(),
        ] {
            assert!(!plausible_user_code(bad), "{bad:?}");
        }
    }

    #[test]
    fn link_flow_pending_then_token() {
        let (stub, api) = linking(vec![pending(), pending(), granted()], "{base}link");
        let store = MemoryStore::default();
        let harness = Harness::new();
        let (result, out) = harness.run(&api, &store, &options());
        result.unwrap();
        assert_eq!(store.load(Slot::Volunteer).unwrap().as_deref(), Some(TOKEN));
        assert_eq!(store.load(Slot::Verifier).unwrap(), None);
        let base = stub.base();
        assert!(
            out.contains(&format!("Open {base}link and enter WDJB-MJHT")),
            "{out}"
        );
        assert!(out.contains("Connected as Test laptop. Run `naturae-transits work` to start."));
        assert!(!out.contains(TOKEN) && !out.contains(DEVICE_CODE));
        // The page opened is built here, from the base and the code.
        assert_eq!(
            *harness.opened.borrow(),
            vec![format!("{base}link?code=WDJB-MJHT")]
        );
        assert_eq!(*harness.sleeps.borrow(), vec![5, 5, 5]);
        // The label and the scope went to the server; the device code to the poll.
        let seen = stub.requests();
        let body = String::from_utf8_lossy(&seen[0].body).to_string();
        assert!(
            body.contains("Test laptop") && body.contains("\"volunteer\""),
            "{body}"
        );
        assert!(String::from_utf8_lossy(&seen[1].body).contains(DEVICE_CODE));
    }

    #[test]
    fn no_browser_opens_nothing() {
        let (_stub, api) = linking(vec![granted()], "{base}link");
        let harness = Harness::new();
        let opts = LinkOptions {
            no_browser: true,
            ..options()
        };
        harness.run(&api, &MemoryStore::default(), &opts).0.unwrap();
        assert!(harness.opened.borrow().is_empty());
    }

    #[test]
    fn link_slow_down_widens_interval() {
        let slow = Reply::new(400, r#"{"error":"slow_down"}"#);
        let (_stub, api) = linking(vec![slow, pending(), granted()], "{base}link");
        let harness = Harness::new();
        harness
            .run(&api, &MemoryStore::default(), &options())
            .0
            .unwrap();
        assert_eq!(*harness.sleeps.borrow(), vec![5, 10, 10]);
    }

    #[test]
    fn link_refuses_foreign_verification_uri() {
        for uri in [
            "https://evil.example/link",
            // Looks like the base but is another host.
            "http://127.0.0.1:1/link",
        ] {
            let (stub, api) = linking(vec![granted()], uri);
            let store = MemoryStore::default();
            let harness = Harness::new();
            let (result, out) = harness.run(&api, &store, &options());
            assert!(result.is_err(), "{uri}");
            assert!(harness.opened.borrow().is_empty());
            assert!(!out.contains("evil"), "{out}");
            assert_eq!(store.load(Slot::Volunteer).unwrap(), None);
            // Only the start was requested: no poll went out.
            assert_eq!(stub.seen(), vec!["POST /api/v1/compute/link".to_string()]);
        }
    }

    #[test]
    fn link_refuses_a_token_of_another_scope_or_shape() {
        let verifier = Reply::ok(format!(
            r#"{{"token":"{TOKEN}","device_id":"{}","scope":"verifier"}}"#,
            Uuid::nil()
        ));
        let junk = Reply::ok(format!(
            r#"{{"token":"not a token","device_id":"{}","scope":"volunteer"}}"#,
            Uuid::nil()
        ));
        for reply in [verifier, junk] {
            let (_stub, api) = linking(vec![reply], "{base}link");
            let store = MemoryStore::default();
            let (result, _) = Harness::new().run(&api, &store, &options());
            assert!(result.is_err());
            assert_eq!(store.load(Slot::Volunteer).unwrap(), None);
        }
    }

    #[test]
    fn link_stops_when_denied_or_expired() {
        for (reply, text) in [
            (r#"{"error":"access_denied"}"#, "refused"),
            (r#"{"error":"expired_token"}"#, "expired"),
        ] {
            let (_stub, api) = linking(vec![Reply::new(400, reply)], "{base}link");
            let (result, _) = Harness::new().run(&api, &MemoryStore::default(), &options());
            assert!(result.unwrap_err().to_string().contains(text));
        }
    }

    #[test]
    fn link_gives_up_at_expiry() {
        let (_stub, api) = linking(vec![pending()], "{base}link");
        let harness = Harness::new();
        let (result, _) = harness.run(&api, &MemoryStore::default(), &options());
        assert!(result.unwrap_err().to_string().contains("expired"));
        // 600 s at 5 s each.
        assert_eq!(harness.sleeps.borrow().len(), 120);
    }

    #[test]
    fn link_survives_a_few_failed_polls_but_not_many() {
        let busy = Reply::new(503, r#"{"error":"unavailable"}"#);
        let (_stub, api) = linking(vec![busy.clone(), busy.clone(), granted()], "{base}link");
        Harness::new()
            .run(&api, &MemoryStore::default(), &options())
            .0
            .unwrap();
        let (_stub, api) = linking(vec![busy], "{base}link");
        let harness = Harness::new();
        assert!(
            harness
                .run(&api, &MemoryStore::default(), &options())
                .0
                .is_err()
        );
        assert_eq!(harness.sleeps.borrow().len(), 5);
    }

    #[test]
    fn link_refuses_when_already_linked() {
        let (stub, api) = linking(vec![granted()], "{base}link");
        let store = MemoryStore::with(Slot::Volunteer, TOKEN);
        let (result, _) = Harness::new().run(&api, &store, &options());
        assert!(result.unwrap_err().to_string().contains("already linked"));
        assert!(stub.seen().is_empty());
    }

    #[test]
    fn upgrade_required_on_link_is_an_update_error() {
        let mut routes = HashMap::new();
        routes.insert(
            "/api/v1/compute/link".to_string(),
            vec![Reply::new(
                426,
                r#"{"error":"upgrade_required","min_protocol":2,"max_protocol":2}"#,
            )],
        );
        let stub = Stub::start_sequences(routes);
        let api = HttpCoordinator::new(&stub.base(), None).unwrap();
        let err = Harness::new()
            .run(&api, &MemoryStore::default(), &options())
            .0
            .unwrap_err();
        assert!(err.downcast_ref::<UpdateRequired>().is_some());
    }

    #[test]
    fn link_expiry_is_measured_by_the_clock() {
        // Each 5 s sleep takes 100 s (the computer slept): the 600 s code
        // expires after six polls, not after 120 sleeps.
        let (_stub, api) = linking(vec![pending()], "{base}link");
        let mut harness = Harness::new();
        harness.stretch = 20;
        let (result, _) = harness.run(&api, &MemoryStore::default(), &options());
        assert!(result.unwrap_err().to_string().contains("expired"));
        assert_eq!(harness.sleeps.borrow().len(), 6);
    }

    #[test]
    fn link_names_the_computer_before_asking_the_site() {
        let mut routes = HashMap::new();
        routes.insert(
            "/api/v1/compute/link".to_string(),
            vec![Reply::new(
                426,
                r#"{"error":"upgrade_required","min_protocol":2,"max_protocol":2}"#,
            )],
        );
        let stub = Stub::start_sequences(routes);
        let api = HttpCoordinator::new(&stub.base(), None).unwrap();
        let (result, out) = Harness::new().run(&api, &MemoryStore::default(), &options());
        assert!(result.is_err());
        assert!(out.contains("\"Test laptop\""), "{out}");
        assert!(out.contains("--name"), "{out}");
        // A name the volunteer chose needs no hint.
        let named = LinkOptions {
            named: true,
            ..options()
        };
        let (_, out) = Harness::new().run(&api, &MemoryStore::default(), &named);
        assert!(
            out.contains("\"Test laptop\"") && !out.contains("--name"),
            "{out}"
        );
    }

    #[test]
    fn a_grant_refused_here_says_where_to_remove_the_computer() {
        let junk = Reply::ok(format!(
            r#"{{"token":"not a token","device_id":"{}","scope":"volunteer"}}"#,
            Uuid::nil()
        ));
        let (_stub, api) = linking(vec![junk], "{base}link");
        let (result, _) = Harness::new().run(&api, &MemoryStore::default(), &options());
        let message = format!("{:#}", result.unwrap_err());
        assert!(message.contains("account page"), "{message}");
    }

    // -- linking in two steps -------------------------------------------------

    fn start_reply_with(code: &str, expires_in: u32) -> Reply {
        Reply::ok(format!(
            r#"{{"device_code":"{DEVICE_CODE}","user_code":"{code}",
               "verification_uri":"{{base}}link",
               "verification_uri_complete":"{{base}}link?code={code}",
               "expires_in":{expires_in},"interval":5}}"#
        ))
    }

    /// A stub answering the start with `start` and the polls with `polls`.
    fn linking_with(start: Reply, polls: Vec<Reply>) -> (Stub, HttpCoordinator) {
        let mut routes = HashMap::new();
        routes.insert("/api/v1/compute/link".to_string(), vec![start]);
        routes.insert("/api/v1/compute/link/poll".to_string(), polls);
        let stub = Stub::start_sequences(routes);
        let api = HttpCoordinator::new(&stub.base(), None).unwrap();
        (stub, api)
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn start_validates_like_link() {
        let t0 = Instant::now();
        // A page outside the coordinator.
        let (stub, api) = linking(vec![granted()], "https://evil.example/link");
        let store = MemoryStore::default();
        let err = start(&api, api.base(), &store, Slot::Volunteer, "Test laptop", t0).unwrap_err();
        assert!(err.to_string().contains("outside"), "{err}");
        assert_eq!(stub.seen(), vec!["POST /api/v1/compute/link".to_string()]);
        // A code in another form, and a code already expired.
        for (reply, text) in [
            (start_reply_with("wdjb-mjht", 600), "code in a form"),
            (start_reply_with("WDJB-MJHT", 0), "already expired"),
        ] {
            let (stub, api) = linking_with(reply, vec![granted()]);
            let err = start(&api, api.base(), &store, Slot::Volunteer, "x", t0).unwrap_err();
            assert!(err.to_string().contains(text), "{err}");
            assert_eq!(stub.seen().len(), 1);
        }
        assert_eq!(store.load(Slot::Volunteer).unwrap(), None);
        // Already linked: nothing is asked of the site, and a window can tell.
        let (stub, api) = linking(vec![granted()], "{base}link");
        let linked = MemoryStore::with(Slot::Volunteer, TOKEN);
        let err = start(&api, api.base(), &linked, Slot::Volunteer, "x", t0).unwrap_err();
        assert_eq!(
            err.downcast_ref::<AlreadyLinked>(),
            Some(&AlreadyLinked { verifier: false })
        );
        assert_eq!(
            err.to_string(),
            "This computer is already linked. Run `naturae-transits unlink` first."
        );
        assert!(stub.seen().is_empty());
        // The verifier slot is its own: linking it is allowed.
        assert!(start(&api, api.base(), &linked, Slot::Verifier, "x", t0).is_ok());
    }

    #[test]
    fn poll_once_pending_then_linked() {
        let (stub, api) = linking(vec![pending(), pending(), granted()], "{base}link");
        let store = MemoryStore::default();
        let t0 = Instant::now();
        let mut p = start(
            &api,
            api.base(),
            &store,
            Slot::Volunteer,
            " Test laptop ",
            t0,
        )
        .unwrap();
        let base = stub.base();
        assert_eq!(p.user_code, "WDJB-MJHT");
        assert_eq!(p.page, format!("{base}link"));
        assert_eq!(p.page_with_code, format!("{base}link?code=WDJB-MJHT"));
        assert_eq!(p.interval(), secs(5));
        assert_eq!(p.expires_in(t0), secs(600));
        assert_eq!(
            p.poll_once(&api, &store, t0 + secs(5)).unwrap(),
            PollOutcome::Waiting { next_in: secs(5) }
        );
        assert_eq!(
            p.poll_once(&api, &store, t0 + secs(10)).unwrap(),
            PollOutcome::Waiting { next_in: secs(5) }
        );
        assert_eq!(store.load(Slot::Volunteer).unwrap(), None);
        assert_eq!(
            p.poll_once(&api, &store, t0 + secs(15)).unwrap(),
            PollOutcome::Linked {
                label: "Test laptop".into()
            }
        );
        assert_eq!(store.load(Slot::Volunteer).unwrap().as_deref(), Some(TOKEN));
        // The cleaned name went to the site; the device code to each poll.
        let seen = stub.requests();
        assert!(String::from_utf8_lossy(&seen[0].body).contains("\"Test laptop\""));
        assert_eq!(seen.len(), 4);
        assert!(
            seen[1..]
                .iter()
                .all(|r| String::from_utf8_lossy(&r.body).contains(DEVICE_CODE))
        );
    }

    #[test]
    fn poll_once_slow_down_widens() {
        let slow = Reply::new(400, r#"{"error":"slow_down"}"#);
        let (_stub, api) = linking(vec![slow.clone(), pending(), slow], "{base}link");
        let store = MemoryStore::default();
        let t0 = Instant::now();
        let mut p = start(&api, api.base(), &store, Slot::Volunteer, "x", t0).unwrap();
        let mut waits = Vec::new();
        for i in 1..=3 {
            match p.poll_once(&api, &store, t0 + secs(i)).unwrap() {
                PollOutcome::Waiting { next_in } => waits.push(next_in.as_secs()),
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(waits, vec![10, 10, 15]);
        assert_eq!(p.interval(), secs(15));
    }

    #[test]
    fn poll_once_after_expiry_is_expired_without_a_request() {
        let (stub, api) = linking(vec![granted()], "{base}link");
        let store = MemoryStore::default();
        let t0 = Instant::now();
        let mut p = start(&api, api.base(), &store, Slot::Volunteer, "x", t0).unwrap();
        assert_eq!(p.expires_in(t0 + secs(599)), secs(1));
        assert_eq!(p.expires_in(t0 + secs(601)), Duration::ZERO);
        assert_eq!(
            p.poll_once(&api, &store, t0 + secs(600)).unwrap(),
            PollOutcome::Expired
        );
        // Only the start went out; the token was not asked for.
        assert_eq!(stub.seen(), vec!["POST /api/v1/compute/link".to_string()]);
        assert_eq!(store.load(Slot::Volunteer).unwrap(), None);
    }

    #[test]
    fn poll_once_refused_or_expired_on_the_site() {
        for (reply, outcome) in [
            (r#"{"error":"access_denied"}"#, PollOutcome::Refused),
            (r#"{"error":"expired_token"}"#, PollOutcome::Expired),
        ] {
            let (_stub, api) = linking(vec![Reply::new(400, reply)], "{base}link");
            let store = MemoryStore::default();
            let t0 = Instant::now();
            let mut p = start(&api, api.base(), &store, Slot::Volunteer, "x", t0).unwrap();
            assert_eq!(p.poll_once(&api, &store, t0 + secs(5)).unwrap(), outcome);
        }
    }

    #[test]
    fn poll_once_failures_tolerated_then_error() {
        let busy = Reply::new(503, r#"{"error":"unavailable"}"#);
        // A pending answer in between starts the count again.
        let polls = vec![
            busy.clone(),
            busy.clone(),
            busy.clone(),
            pending(),
            busy.clone(),
            busy.clone(),
            busy.clone(),
            busy,
        ];
        let (_stub, api) = linking(polls, "{base}link");
        let store = MemoryStore::default();
        let t0 = Instant::now();
        let mut p = start(&api, api.base(), &store, Slot::Volunteer, "x", t0).unwrap();
        for i in 1..=4 {
            assert_eq!(
                p.poll_once(&api, &store, t0 + secs(5 * i)).unwrap(),
                PollOutcome::Waiting { next_in: secs(5) },
                "poll {i}"
            );
        }
        // Then MAX_POLL_FAILURES in a row: the last is an error.
        for i in 5..(4 + u64::from(MAX_POLL_FAILURES)) {
            assert!(
                p.poll_once(&api, &store, t0 + secs(5 * i)).is_ok(),
                "poll {i}"
            );
        }
        let err = p
            .poll_once(&api, &store, t0 + secs(100))
            .unwrap_err()
            .to_string();
        assert!(err.contains("busy"), "{err}");
    }

    #[test]
    fn poll_once_refuses_a_token_of_another_scope_or_shape() {
        let verifier = Reply::ok(format!(
            r#"{{"token":"{TOKEN}","device_id":"{}","scope":"verifier"}}"#,
            Uuid::nil()
        ));
        let (_stub, api) = linking(vec![verifier], "{base}link");
        let store = MemoryStore::default();
        let t0 = Instant::now();
        let mut p = start(&api, api.base(), &store, Slot::Volunteer, "x", t0).unwrap();
        let err = format!("{:#}", p.poll_once(&api, &store, t0 + secs(5)).unwrap_err());
        assert!(err.contains("account page"), "{err}");
        assert_eq!(store.load(Slot::Volunteer).unwrap(), None);
    }

    #[test]
    fn pending_debug_hides_the_device_code() {
        let (_stub, api) = linking(vec![granted()], "{base}link");
        let store = MemoryStore::default();
        let p = start(
            &api,
            api.base(),
            &store,
            Slot::Volunteer,
            "x",
            Instant::now(),
        )
        .unwrap();
        let shown = format!("{p:?}");
        assert!(!shown.contains(DEVICE_CODE), "{shown}");
        assert!(
            shown.contains("WDJB-MJHT") && shown.contains("redacted"),
            "{shown}"
        );
    }

    fn api_with_token(stub: &Stub) -> HttpCoordinator {
        HttpCoordinator::new(&stub.base(), Some(TOKEN.into())).unwrap()
    }

    fn stub_for(path: &str, reply: Reply) -> Stub {
        Stub::start([(path.to_string(), reply)].into())
    }

    fn unlink_opts() -> UnlinkOptions {
        UnlinkOptions {
            verifier: false,
            local: false,
            state_dir: None,
        }
    }

    /// Runs `unlink` against `stub`; how many clients it made, and its output.
    fn run_unlink(
        stub: &Stub,
        store: &dyn TokenStore,
        opts: &UnlinkOptions,
    ) -> (Result<()>, usize, String) {
        let made = std::cell::Cell::new(0);
        let base = stub.base();
        let connect = |token: String| -> Result<Box<dyn Coordinator>> {
            made.set(made.get() + 1);
            Ok(Box::new(HttpCoordinator::new(&base, Some(token))?))
        };
        let mut out = Vec::new();
        let result = unlink(&connect, store, opts, &mut out);
        (result, made.get(), String::from_utf8(out).unwrap())
    }

    #[test]
    fn unlink_deletes_token_even_on_401() {
        let stub = stub_for(
            "/api/v1/compute/device",
            Reply::new(401, r#"{"error":"invalid_token"}"#),
        );
        let store = MemoryStore::with(Slot::Volunteer, TOKEN);
        run_unlink(&stub, &store, &unlink_opts()).0.unwrap();
        assert_eq!(store.load(Slot::Volunteer).unwrap(), None);
        assert_eq!(
            stub.seen(),
            vec!["DELETE /api/v1/compute/device".to_string()]
        );
    }

    #[test]
    fn unlink_deletes_token_after_success() {
        let stub = stub_for("/api/v1/compute/device", Reply::new(204, ""));
        let store = MemoryStore::with(Slot::Volunteer, TOKEN);
        let (result, _, out) = run_unlink(&stub, &store, &unlink_opts());
        result.unwrap();
        assert_eq!(store.load(Slot::Volunteer).unwrap(), None);
        assert!(out.contains("Disconnected"));
    }

    #[test]
    fn unlink_keeps_token_when_the_server_cannot_be_reached() {
        let stub = stub_for(
            "/api/v1/compute/device",
            Reply::new(503, r#"{"error":"unavailable"}"#),
        );
        let store = MemoryStore::with(Slot::Volunteer, TOKEN);
        assert!(run_unlink(&stub, &store, &unlink_opts()).0.is_err());
        assert!(store.load(Slot::Volunteer).unwrap().is_some());
    }

    #[test]
    fn unlink_without_token_calls_nothing() {
        let stub = stub_for("/api/v1/compute/device", Reply::new(204, ""));
        let (result, made, out) = run_unlink(&stub, &MemoryStore::default(), &unlink_opts());
        result.unwrap();
        assert_eq!(made, 0);
        assert!(stub.seen().is_empty());
        assert!(out.contains("not linked"));
    }

    #[test]
    fn unlink_deletes_a_damaged_token_here() {
        let stub = stub_for("/api/v1/compute/device", Reply::new(204, ""));
        let store = MemoryStore::with(Slot::Volunteer, "nct_damaged");
        let (result, made, out) = run_unlink(&stub, &store, &unlink_opts());
        result.unwrap();
        assert_eq!(made, 0);
        assert!(stub.seen().is_empty());
        assert_eq!(store.load(Slot::Volunteer).unwrap(), None);
        assert!(out.contains("account page"), "{out}");
        assert!(!out.contains("nct_damaged"), "{out}");
    }

    #[test]
    fn unlink_local_deletes_without_asking_the_site() {
        let stub = stub_for("/api/v1/compute/device", Reply::new(204, ""));
        let store = MemoryStore::with(Slot::Volunteer, TOKEN);
        let opts = UnlinkOptions {
            local: true,
            ..unlink_opts()
        };
        let (result, made, out) = run_unlink(&stub, &store, &opts);
        result.unwrap();
        assert_eq!(made, 0);
        assert!(stub.seen().is_empty());
        assert_eq!(store.load(Slot::Volunteer).unwrap(), None);
        assert!(out.contains("account page"), "{out}");
    }

    #[test]
    fn unlink_keeps_the_token_on_404_and_names_local() {
        // Computing switched off on the site: the device is not forgotten there.
        let stub = stub_for(
            "/api/v1/compute/device",
            Reply::new(404, r#"{"error":"not_found"}"#),
        );
        let store = MemoryStore::with(Slot::Volunteer, TOKEN);
        let (result, _, _) = run_unlink(&stub, &store, &unlink_opts());
        let message = format!("{:#}", result.unwrap_err());
        assert!(message.contains("unlink --local"), "{message}");
        assert_eq!(store.load(Slot::Volunteer).unwrap().as_deref(), Some(TOKEN));
    }

    #[test]
    fn unlink_says_where_unsent_results_remain() {
        let dir = std::env::temp_dir().join(format!(
            "naturae-transits-unlink-{}-{}",
            std::process::id(),
            crate::fetch::part_token()
        ));
        std::fs::create_dir_all(dir.join("results")).unwrap();
        std::fs::write(
            dir.join("results").join(format!("{}.json", Uuid::nil())),
            b"{}",
        )
        .unwrap();
        let stub = stub_for("/api/v1/compute/device", Reply::new(204, ""));
        let store = MemoryStore::with(Slot::Volunteer, TOKEN);
        let opts = UnlinkOptions {
            state_dir: Some(dir.clone()),
            ..unlink_opts()
        };
        let (result, _, out) = run_unlink(&stub, &store, &opts);
        std::fs::remove_dir_all(&dir).unwrap();
        result.unwrap();
        assert!(out.contains(&dir.display().to_string()), "{out}");
        assert!(out.contains("1 result"), "{out}");
    }

    fn me(experimental: bool) -> String {
        serde_json::to_string(&MeResponse {
            device: MeDevice {
                id: Uuid::nil(),
                label: "Mac\u{1b}[2J".into(),
                scope: Scope::Volunteer,
            },
            account: MeAccount { name: "Ada".into() },
            stars_analysed: 12,
            results_pending: 1,
            results_agreed: 10,
            results_outvoted: 0,
            signals: 2,
            experimental,
            campaigns: vec![CampaignProgress {
                name: "known-planets-test-1".into(),
                title: "Test: known planets".into(),
                experimental,
                tasks: 100,
                done: 40,
            }],
            live: Vec::new(),
        })
        .unwrap()
    }

    #[test]
    fn status_lists_the_stars_the_site_counts_as_held() {
        let mut me: MeResponse = serde_json::from_str(&me(true)).unwrap();
        me.live = vec![LiveAssignment {
            id: Uuid::nil(),
            tic: 261136679,
            campaign: "known-planets-\u{1b}[2J".into(),
            deadline: time::OffsetDateTime::from_unix_timestamp(1_797_069_600).unwrap(),
        }];
        let stub = stub_for(
            "/api/v1/compute/me",
            Reply::ok(serde_json::to_string(&me).unwrap()),
        );
        let mut out = Vec::new();
        status(&api_with_token(&stub), None, &mut out).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(
            out.contains("Held by this computer on the site: 1 star"),
            "{out}"
        );
        assert!(
            out.contains("TIC 261136679 (known-planets-[2J), until 2026-12-12 10:00 UTC"),
            "{out}"
        );
        assert!(!out.contains('\u{1b}'));
    }

    #[test]
    fn status_says_nothing_of_held_stars_when_the_site_lists_none() {
        // A site older than the list, or a computer that holds nothing.
        let stub = stub_for("/api/v1/compute/me", Reply::ok(me(true)));
        let mut out = Vec::new();
        status(&api_with_token(&stub), None, &mut out).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(!out.contains("Held by this computer"), "{out}");
    }

    #[test]
    fn status_prints_plain_lines_and_calls_signals_experimental() {
        let stub = stub_for("/api/v1/compute/me", Reply::ok(me(true)));
        let mut out = Vec::new();
        status(&api_with_token(&stub), None, &mut out).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(out.contains("Signals found: 2 (experimental engine: these are not candidates)"));
        assert!(out.contains("Stars analysed: 12"));
        assert!(out.contains("Campaign Test: known planets (known-planets-test-1): 40 of 100"));
        assert!(
            !out.contains('\u{1b}'),
            "server text must be stripped of controls"
        );
        assert!(!out.to_lowercase().contains("planet found"));

        let stub = stub_for("/api/v1/compute/me", Reply::ok(me(false)));
        let mut out = Vec::new();
        status(&api_with_token(&stub), None, &mut out).unwrap();
        assert!(
            String::from_utf8(out)
                .unwrap()
                .contains("Signals found: 2\n")
        );
    }

    #[test]
    fn status_lists_at_most_fifty_campaigns() {
        let mut me: MeResponse = serde_json::from_str(&me(true)).unwrap();
        me.campaigns = (0..60)
            .map(|n| CampaignProgress {
                name: format!("c-{n}"),
                title: format!("Campaign {n}"),
                experimental: true,
                tasks: 1,
                done: 0,
            })
            .collect();
        let stub = stub_for(
            "/api/v1/compute/me",
            Reply::ok(serde_json::to_string(&me).unwrap()),
        );
        let mut out = Vec::new();
        status(&api_with_token(&stub), None, &mut out).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert_eq!(out.matches("Campaign Campaign").count(), 50, "{out}");
        assert!(out.contains("and 10 more"), "{out}");
    }

    #[test]
    fn status_says_what_waits_in_the_work_folder_even_when_the_site_is_off() {
        let dir = std::env::temp_dir().join(format!(
            "naturae-transits-status-{}-{}",
            std::process::id(),
            crate::fetch::part_token()
        ));
        std::fs::create_dir_all(dir.join("results")).unwrap();
        for n in 1..=2u128 {
            std::fs::write(
                dir.join("results")
                    .join(format!("{}.json", Uuid::from_u128(n))),
                b"{}",
            )
            .unwrap();
        }
        // Kept-aside files are not waiting.
        std::fs::write(dir.join("results").join("x.json.orphan"), b"{}").unwrap();
        let stub = stub_for("/api/v1/compute/me", Reply::new(404, ""));
        let mut out = Vec::new();
        let result = status(&api_with_token(&stub), Some(&dir), &mut out);
        let empty = std::env::temp_dir().join(format!(
            "naturae-transits-status-none-{}",
            crate::fetch::part_token()
        ));
        let ok = stub_for("/api/v1/compute/me", Reply::ok(me(true)));
        let mut quiet = Vec::new();
        status(&api_with_token(&ok), Some(&empty), &mut quiet).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(result.is_err());
        let out = String::from_utf8(out).unwrap();
        assert!(out.contains("2 results not sent yet"), "{out}");
        assert!(out.contains(&dir.display().to_string()), "{out}");
        // Nothing waiting, nothing said about it.
        assert!(!String::from_utf8(quiet).unwrap().contains("Waiting"));
    }

    #[test]
    fn status_without_a_valid_token_says_to_link() {
        let stub = stub_for(
            "/api/v1/compute/me",
            Reply::new(401, r#"{"error":"invalid_token"}"#),
        );
        let err = status(&api_with_token(&stub), None, &mut Vec::new()).unwrap_err();
        assert!(err.to_string().contains("naturae-transits link"));
    }
}
