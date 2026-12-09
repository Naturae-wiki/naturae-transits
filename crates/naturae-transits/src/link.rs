//! The `link`, `unlink` and `status` commands.

use std::io::Write;
use std::time::Duration;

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

/// What the volunteer asked for.
pub struct LinkOptions {
    pub verifier: bool,
    /// The computer's name, already chosen (the host name by default).
    pub label: String,
    pub no_browser: bool,
}

/// What `link` needs from the outside, so tests need neither a clock nor a
/// browser.
pub struct Env<'a> {
    pub sleeper: &'a dyn Fn(Duration),
    pub opener: &'a dyn Fn(&str) -> Result<()>,
}

/// A user code as the site issues it: capitals, digits and dashes.
fn plausible_user_code(code: &str) -> bool {
    (4..=16).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
}

/// Links this computer: shows the code, waits for the owner to confirm on
/// the site and stores the token. `base` is the coordinator's address with
/// its trailing slash; every URL shown or opened is built from it, never
/// taken from the response.
pub fn link(
    api: &dyn Coordinator,
    base: &str,
    store: &dyn TokenStore,
    opts: &LinkOptions,
    env: &Env<'_>,
    out: &mut dyn Write,
) -> Result<()> {
    let slot = Slot::from_flag(opts.verifier);
    if store.load(slot)?.is_some() {
        bail!(
            "This computer is already linked. Run `naturae-transits unlink{}` first.",
            if opts.verifier { " --verifier" } else { "" }
        );
    }
    let scope = if opts.verifier {
        Scope::Verifier
    } else {
        Scope::Volunteer
    };
    let label = clean_label(&opts.label);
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
    let mut interval = start.interval.clamp(MIN_INTERVAL, MAX_INTERVAL);

    let page = format!("{base}link");
    writeln!(out, "Open {page} and enter {}", start.user_code)?;
    if !opts.no_browser {
        let url = format!("{page}?code={}", start.user_code);
        if (env.opener)(&url).is_err() {
            writeln!(out, "(Could not open a browser: open the page yourself.)")?;
        }
    }

    let mut waited = 0u32;
    let mut failures = 0u32;
    while waited < expires {
        (env.sleeper)(Duration::from_secs(u64::from(interval)));
        waited = waited.saturating_add(interval);
        match api.link_poll(&start.device_code) {
            Ok(granted) => {
                if granted.scope != scope {
                    bail!("The server granted a different kind of access than asked: stopping.");
                }
                // The token is checked for shape, then handed to the store
                // and nowhere else.
                Secret::parse(&granted.token)?;
                store.save(slot, &granted.token).map_err(|e| {
                    e.context(
                        "The computer is linked on the site but its token could not be saved; \
                         remove the computer on your account page and link again",
                    )
                })?;
                writeln!(
                    out,
                    "Connected as {label}. Run `naturae-transits work{}` to start.",
                    if opts.verifier { " --verifier" } else { "" }
                )?;
                return Ok(());
            }
            Err(ApiError::Http { body, .. }) if body.error == ErrorCode::AuthorizationPending => {
                failures = 0;
            }
            Err(ApiError::Http { body, .. }) if body.error == ErrorCode::SlowDown => {
                failures = 0;
                interval = (interval + SLOW_DOWN_STEP).min(MAX_INTERVAL);
            }
            Err(ApiError::Http { body, .. }) if body.error == ErrorCode::AccessDenied => {
                bail!("The link was refused on the site.");
            }
            Err(ApiError::Http { body, .. }) if body.error == ErrorCode::ExpiredToken => {
                bail!("The code expired. Run `naturae-transits link` again.");
            }
            Err(
                err @ (ApiError::Network(_)
                | ApiError::Http {
                    status: 429 | 503, ..
                }),
            ) => {
                failures += 1;
                if failures >= MAX_POLL_FAILURES {
                    return Err(user_error(err));
                }
            }
            Err(err) => return Err(user_error(err)),
        }
    }
    bail!("The code expired before it was confirmed. Run `naturae-transits link` again.")
}

/// `unlink`: the server forgets this computer, then the token is deleted,
/// also when the server says the token is no longer valid. Any other failure
/// keeps the token so the volunteer can try again.
pub fn unlink(
    api: &dyn Coordinator,
    store: &dyn TokenStore,
    verifier: bool,
    out: &mut dyn Write,
) -> Result<()> {
    let slot = Slot::from_flag(verifier);
    if store.load(slot)?.is_none() {
        writeln!(out, "This computer is not linked.")?;
        return Ok(());
    }
    match api.unlink() {
        Ok(()) => {
            store.delete(slot)?;
            writeln!(
                out,
                "Disconnected. This computer is no longer linked to your account."
            )?;
            Ok(())
        }
        Err(ApiError::Http { status: 401, .. }) => {
            store.delete(slot)?;
            writeln!(
                out,
                "The site no longer knew this computer. The stored token is deleted."
            )?;
            Ok(())
        }
        Err(err) => Err(user_error(err).context("The computer was not unlinked")),
    }
}

/// `status`: what the site knows about this computer and its results.
pub fn status(api: &dyn Coordinator, out: &mut dyn Write) -> Result<()> {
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
    for campaign in &me.campaigns {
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
    Ok(())
}

/// Opens `url` in the default browser. The URL is passed as one argument,
/// never through a shell.
pub fn open_in_browser(url: &str) -> Result<()> {
    let status = if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).status()?
    } else if cfg!(windows) {
        std::process::Command::new("cmd")
            .args(["/c", "start", ""])
            .arg(url)
            .status()?
    } else {
        std::process::Command::new("xdg-open").arg(url).status()?
    };
    if !status.success() {
        bail!("the browser command failed");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use transit_protocol::{CampaignProgress, MeAccount, MeDevice, MeResponse};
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
    }

    impl Harness {
        fn new() -> Self {
            Self {
                sleeps: RefCell::new(Vec::new()),
                opened: RefCell::new(Vec::new()),
            }
        }

        fn run(
            &self,
            api: &HttpCoordinator,
            store: &dyn TokenStore,
            opts: &LinkOptions,
        ) -> (Result<()>, String) {
            let sleeper = |d: Duration| self.sleeps.borrow_mut().push(d.as_secs());
            let opener = |url: &str| {
                self.opened.borrow_mut().push(url.to_string());
                Ok(())
            };
            let env = Env {
                sleeper: &sleeper,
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
            no_browser: false,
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

    fn api_with_token(stub: &Stub) -> HttpCoordinator {
        HttpCoordinator::new(&stub.base(), Some(TOKEN.into())).unwrap()
    }

    fn stub_for(path: &str, reply: Reply) -> Stub {
        Stub::start([(path.to_string(), reply)].into())
    }

    #[test]
    fn unlink_deletes_token_even_on_401() {
        let stub = stub_for(
            "/api/v1/compute/device",
            Reply::new(401, r#"{"error":"invalid_token"}"#),
        );
        let store = MemoryStore::with(Slot::Volunteer, TOKEN);
        let mut out = Vec::new();
        unlink(&api_with_token(&stub), &store, false, &mut out).unwrap();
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
        let other = MemoryStore::default();
        other.save(Slot::Verifier, TOKEN).unwrap();
        let mut out = Vec::new();
        unlink(&api_with_token(&stub), &store, false, &mut out).unwrap();
        assert_eq!(store.load(Slot::Volunteer).unwrap(), None);
        assert!(String::from_utf8(out).unwrap().contains("Disconnected"));
    }

    #[test]
    fn unlink_keeps_token_when_the_server_cannot_be_reached() {
        let stub = stub_for(
            "/api/v1/compute/device",
            Reply::new(503, r#"{"error":"unavailable"}"#),
        );
        let store = MemoryStore::with(Slot::Volunteer, TOKEN);
        let mut out = Vec::new();
        assert!(unlink(&api_with_token(&stub), &store, false, &mut out).is_err());
        assert!(store.load(Slot::Volunteer).unwrap().is_some());
    }

    #[test]
    fn unlink_without_token_calls_nothing() {
        let stub = stub_for("/api/v1/compute/device", Reply::new(204, ""));
        let mut out = Vec::new();
        unlink(
            &api_with_token(&stub),
            &MemoryStore::default(),
            false,
            &mut out,
        )
        .unwrap();
        assert!(stub.seen().is_empty());
        assert!(String::from_utf8(out).unwrap().contains("not linked"));
    }

    fn me(experimental: bool) -> String {
        serde_json::to_string(&MeResponse {
            device: MeDevice {
                id: Uuid::nil(),
                label: "Mac\u{1b}[2J".into(),
                scope: Scope::Volunteer,
            },
            account: MeAccount {
                name: "Giuseppe".into(),
            },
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
        })
        .unwrap()
    }

    #[test]
    fn status_prints_plain_lines_and_calls_signals_experimental() {
        let stub = stub_for("/api/v1/compute/me", Reply::ok(me(true)));
        let mut out = Vec::new();
        status(&api_with_token(&stub), &mut out).unwrap();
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
        status(&api_with_token(&stub), &mut out).unwrap();
        assert!(
            String::from_utf8(out)
                .unwrap()
                .contains("Signals found: 2\n")
        );
    }

    #[test]
    fn status_without_a_valid_token_says_to_link() {
        let stub = stub_for(
            "/api/v1/compute/me",
            Reply::new(401, r#"{"error":"invalid_token"}"#),
        );
        let err = status(&api_with_token(&stub), &mut Vec::new()).unwrap_err();
        assert!(err.to_string().contains("naturae-transits link"));
    }
}
