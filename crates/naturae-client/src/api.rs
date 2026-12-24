//! The HTTP client of the coordinator on naturae.wiki.
//!
//! Safety rules, all enforced here: the base URL is a compiled constant
//! (tests and the end-to-end harness may also name a loopback server); no
//! redirect is followed; every request has a timeout; every response body is
//! read with a size cap; the token lives in a type with a redacted `Debug`,
//! goes only into the `Authorization` header and is scrubbed from every error
//! message; text that comes from the server is stripped of control characters
//! before it is shown.

use std::fmt;
use std::time::Duration;

use crate::searches;
use anyhow::bail;
use serde::Serialize;
use serde::de::DeserializeOwned;
use transit_protocol::{
    AccountDevice, CampaignFile, ClaimRequest, ClaimResponse, ClientInfo, DevicesResponse,
    ErrorBody, ErrorCode, LinkGranted, LinkRequest, LinkStart, MAX_LABEL_CHARS, MeResponse,
    PROTOCOL_HEADER, PROTOCOL_VERSION, PollRequest, ReleaseReason, ReleaseRequest, ResultReceipt,
    ResultSubmission, Standing, StandingsRequest, StandingsResponse, TOKEN_PREFIX,
};
use uuid::Uuid;

/// The coordinator. Never taken from a server response.
pub const COORDINATOR: &str = "https://naturae.wiki/";

/// Largest response body read.
const MAX_RESPONSE_BYTES: u64 = 1 << 20;

/// Overall time allowed for one request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// Longest text from the server that is shown.
const MAX_SHOWN_CHARS: usize = 200;

/// A request that did not give a success answer.
#[derive(Debug, Clone)]
pub enum ApiError {
    /// The server answered with an error status. `body` is `Unknown` with no
    /// fields when the answer was not a protocol error body.
    Http {
        status: u16,
        body: ErrorBody,
        /// The `Retry-After` header, in seconds, if it was a number.
        retry_after: Option<u32>,
    },
    /// The request did not complete (connection, timeout, TLS).
    Network(String),
    /// The answer breaks the protocol (a redirect, too large, not JSON).
    Protocol(String),
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::Http { status, body, .. } => {
                write!(f, "the server answered {status} ({:?})", body.error)?;
                if let Some(reason) = &body.reason {
                    write!(f, ": {}", plain(reason))?;
                }
                Ok(())
            }
            ApiError::Network(why) => write!(f, "network error: {}", plain(why)),
            ApiError::Protocol(why) => {
                write!(f, "unexpected answer from the server: {}", plain(why))
            }
        }
    }
}

impl std::error::Error for ApiError {}

/// The server needs a different program version (exit code 3, decision D16).
#[derive(Debug)]
pub struct UpdateRequired(pub String);

impl fmt::Display for UpdateRequired {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UpdateRequired {}

/// Text from the server made safe to print: control, bidirectional,
/// zero-width, tag and filler characters removed and combining marks capped
/// ([`transit_protocol::visible_text`]), at most [`MAX_SHOWN_CHARS`]
/// characters.
pub fn plain(text: &str) -> String {
    transit_protocol::visible_text(text)
        .chars()
        .take(MAX_SHOWN_CHARS)
        .collect()
}

/// Most engine names shown from a server's answer.
const MAX_ENGINES_SHOWN: usize = 5;

/// An API token. Its `Debug` is redacted and it has no `Display`.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    /// A token of the shape the site issues: `nct_` and 43 base64url
    /// characters. The error never contains the text.
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        let ok = text.strip_prefix(TOKEN_PREFIX).is_some_and(|rest| {
            rest.len() == 43
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
        if !ok {
            bail!(
                "the stored token is not in the form the site issues; run `naturae \
                 unlink` (with --verifier for that connection) to delete it, then link again"
            );
        }
        Ok(Self(text.to_string()))
    }

    fn expose(&self) -> &str {
        &self.0
    }
}

/// A name for a token that reveals nothing of it: the first 8 hex digits of
/// its SHA-256. The work loop records it to tell its own results from those
/// made under another token.
pub fn token_fingerprint(token: &str) -> String {
    transit_protocol::sha256_hex(token.as_bytes())[..8].to_string()
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

/// What the program may ask of the coordinator. The loop and the campaign
/// commands (later tasks) use the methods the link commands do not.
#[allow(dead_code)]
pub trait Coordinator {
    fn link_start(&self, req: &LinkRequest) -> Result<LinkStart, ApiError>;
    fn link_poll(&self, device_code: &str) -> Result<LinkGranted, ApiError>;
    fn claim(&self, req: &ClaimRequest) -> Result<ClaimResponse, ApiError>;
    fn submit(&self, id: Uuid, sub: &ResultSubmission) -> Result<ResultReceipt, ApiError>;
    fn release(&self, id: Uuid, reason: ReleaseReason) -> Result<(), ApiError>;
    fn me(&self) -> Result<MeResponse, ApiError>;
    fn unlink(&self) -> Result<(), ApiError>;
    fn upload_campaign(&self, c: &CampaignFile) -> Result<(), ApiError>;
    /// `state` is `active`, `paused` or `closed`.
    fn campaign_state(&self, name: &str, state: &str) -> Result<(), ApiError>;
}

/// The coordinator over HTTPS.
pub struct HttpCoordinator {
    base: String,
    token: Option<Secret>,
    agent: ureq::Agent,
}

impl fmt::Debug for HttpCoordinator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpCoordinator")
            .field("base", &self.base)
            .field("token", &self.token.as_ref().map(|_| "<redacted>"))
            .finish_non_exhaustive()
    }
}

/// `http://127.0.0.1:<port>/`, the only plain-HTTP server ever accepted.
#[cfg(any(test, feature = "e2e", feature = "local-server"))]
fn is_loopback_base(server: &str) -> bool {
    server
        .strip_prefix("http://127.0.0.1:")
        .and_then(|rest| rest.strip_suffix('/'))
        .filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|p| p.parse::<u16>().ok())
        .is_some_and(|p| p != 0)
}

impl HttpCoordinator {
    /// A client for `server`, which must be [`COORDINATOR`] (or, in tests and
    /// the end-to-end build, `http://127.0.0.1:<port>/`). `token` is sent to
    /// that server only.
    pub fn new(server: &str, token: Option<String>) -> anyhow::Result<Self> {
        let token = token.as_deref().map(Secret::parse).transpose()?;
        let agent = if server == COORDINATOR {
            crate::mast::public_agent().clone()
        } else {
            Self::local_agent(server)?
        };
        Ok(Self {
            base: server.to_string(),
            token,
            agent,
        })
    }

    #[cfg(any(test, feature = "e2e", feature = "local-server"))]
    fn local_agent(server: &str) -> anyhow::Result<ureq::Agent> {
        if !is_loopback_base(server) {
            bail!("the server must be {COORDINATOR} (or a loopback test server)");
        }
        Ok(crate::mast::local_agent())
    }

    #[cfg(not(any(test, feature = "e2e", feature = "local-server")))]
    fn local_agent(_server: &str) -> anyhow::Result<ureq::Agent> {
        bail!("the server must be {COORDINATOR}")
    }

    /// The [`token_fingerprint`] of this client's token, if it has one.
    pub fn fingerprint(&self) -> Option<String> {
        self.token.as_ref().map(|t| token_fingerprint(t.expose()))
    }

    /// The server this client talks to, with its trailing slash.
    pub fn base(&self) -> &str {
        &self.base
    }

    /// `text` with the token, if it appears, replaced.
    fn scrub(&self, text: &str) -> String {
        match &self.token {
            Some(token) => text.replace(token.expose(), "<redacted>"),
            None => text.to_string(),
        }
    }

    /// A network error with `why`, scrubbed of the token.
    fn network(&self, why: impl fmt::Display) -> ApiError {
        ApiError::Network(self.scrub(&why.to_string()))
    }

    fn decorate<B>(&self, request: ureq::RequestBuilder<B>, auth: bool) -> ureq::RequestBuilder<B> {
        let mut request = request
            .header(PROTOCOL_HEADER, PROTOCOL_VERSION.to_string())
            .header("User-Agent", user_agent());
        if auth && let Some(token) = &self.token {
            request = request.header("Authorization", format!("Bearer {}", token.expose()));
        }
        request
    }

    /// One request; the body of a success answer. `body` makes it a POST,
    /// otherwise `delete` chooses between DELETE and GET.
    fn call(
        &self,
        path: &str,
        body: Option<Vec<u8>>,
        delete: bool,
        auth: bool,
    ) -> Result<Vec<u8>, ApiError> {
        if auth && self.token.is_none() {
            return Err(ApiError::Protocol(
                "no token: this computer is not linked".into(),
            ));
        }
        let url = format!("{}{path}", self.base);
        let timeout = Some(REQUEST_TIMEOUT);
        let outcome = match body {
            Some(bytes) => {
                let request = self
                    .agent
                    .post(&url)
                    .config()
                    .timeout_global(timeout)
                    .build();
                self.decorate(request, auth)
                    .content_type("application/json")
                    .send(&bytes[..])
            }
            None if delete => {
                let request = self
                    .agent
                    .delete(&url)
                    .config()
                    .timeout_global(timeout)
                    .build();
                self.decorate(request, auth).call()
            }
            None => {
                let request = self
                    .agent
                    .get(&url)
                    .config()
                    .timeout_global(timeout)
                    .build();
                self.decorate(request, auth).call()
            }
        };
        let mut response = outcome.map_err(|e| self.network(e))?;
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u32>().ok());
        if (300..400).contains(&status) {
            return Err(ApiError::Protocol(
                "the server answered with a redirect, which is never followed".into(),
            ));
        }
        let bytes = response
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_BYTES)
            .read_to_vec()
            .map_err(|e| match e {
                ureq::Error::BodyExceedsLimit(_) => {
                    ApiError::Protocol(format!("response larger than {MAX_RESPONSE_BYTES} bytes"))
                }
                other => self.network(other),
            })?;
        if (200..300).contains(&status) {
            return Ok(bytes);
        }
        if status < 200 {
            return Err(ApiError::Protocol(format!("status {status}")));
        }
        let body = serde_json::from_slice::<ErrorBody>(&bytes).unwrap_or(ErrorBody {
            error: ErrorCode::Unknown,
            reason: None,
            min_protocol: None,
            max_protocol: None,
            engines: Vec::new(),
        });
        Err(ApiError::Http {
            status,
            body,
            retry_after,
        })
    }

    fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &impl Serialize,
        auth: bool,
    ) -> Result<T, ApiError> {
        let bytes = self.post_unit(path, body, auth)?;
        self.parse(&bytes)
    }

    fn post_unit(
        &self,
        path: &str,
        body: &impl Serialize,
        auth: bool,
    ) -> Result<Vec<u8>, ApiError> {
        let json = serde_json::to_vec(body).map_err(|e| ApiError::Protocol(e.to_string()))?;
        self.call(path, Some(json), false, auth)
    }

    fn parse<T: DeserializeOwned>(&self, bytes: &[u8]) -> Result<T, ApiError> {
        serde_json::from_slice(bytes)
            .map_err(|e| ApiError::Protocol(self.scrub(&format!("unreadable answer: {e}"))))
    }
}

impl HttpCoordinator {
    /// `POST /api/v1/compute/standings`: what became of results this
    /// account sent, by assignment id. A site older than the call answers
    /// 404.
    pub fn standings(&self, ids: &[Uuid]) -> Result<Vec<Standing>, ApiError> {
        let req = StandingsRequest { ids: ids.to_vec() };
        self.post::<StandingsResponse>("api/v1/compute/standings", &req, true)
            .map(|r| r.results)
    }

    /// `GET /api/v1/compute/devices`: the computers of this account.
    pub fn devices(&self) -> Result<Vec<AccountDevice>, ApiError> {
        let bytes = self.call("api/v1/compute/devices", None, false, true)?;
        self.parse::<DevicesResponse>(&bytes).map(|r| r.devices)
    }
}

impl Coordinator for HttpCoordinator {
    fn link_start(&self, req: &LinkRequest) -> Result<LinkStart, ApiError> {
        self.post("api/v1/compute/link", req, false)
    }

    fn link_poll(&self, device_code: &str) -> Result<LinkGranted, ApiError> {
        let req = PollRequest {
            device_code: device_code.to_string(),
        };
        self.post("api/v1/compute/link/poll", &req, false)
    }

    fn claim(&self, req: &ClaimRequest) -> Result<ClaimResponse, ApiError> {
        self.post("api/v1/compute/tasks/claim", req, true)
    }

    fn submit(&self, id: Uuid, sub: &ResultSubmission) -> Result<ResultReceipt, ApiError> {
        self.post(&format!("api/v1/compute/tasks/{id}/result"), sub, true)
    }

    fn release(&self, id: Uuid, reason: ReleaseReason) -> Result<(), ApiError> {
        self.post_unit(
            &format!("api/v1/compute/tasks/{id}/release"),
            &ReleaseRequest { reason },
            true,
        )
        .map(|_| ())
    }

    fn me(&self) -> Result<MeResponse, ApiError> {
        let bytes = self.call("api/v1/compute/me", None, false, true)?;
        self.parse(&bytes)
    }

    fn unlink(&self) -> Result<(), ApiError> {
        self.call("api/v1/compute/device", None, true, true)
            .map(|_| ())
    }

    fn upload_campaign(&self, c: &CampaignFile) -> Result<(), ApiError> {
        self.post_unit("api/v1/compute/campaigns", c, true)
            .map(|_| ())
    }

    fn campaign_state(&self, name: &str, state: &str) -> Result<(), ApiError> {
        // The name goes into the path: only what a campaign name may hold.
        let clean = !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !clean {
            return Err(ApiError::Protocol("not a campaign name".into()));
        }
        #[derive(Serialize)]
        struct Body<'a> {
            state: &'a str,
        }
        self.post_unit(
            &format!("api/v1/compute/campaigns/{name}/state"),
            &Body { state },
            true,
        )
        .map(|_| ())
    }
}

/// The program that talks to the site, as it names itself in every request
/// (`ClientInfo.client` and the `User-Agent`). The command line is
/// `naturae-transits`; the desktop app names itself. Never the product's
/// display name: the site and the runbook tell programs apart by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientName {
    /// Lower-case letters, digits and dashes.
    pub name: &'static str,
    pub version: &'static str,
}

impl ClientName {
    /// The command line, with this library's version.
    pub const COMMAND_LINE: ClientName = ClientName {
        name: "naturae-transits",
        version: env!("CARGO_PKG_VERSION"),
    };

    fn is_valid(&self) -> bool {
        let shape = |s: &str, extra: &[u8]| {
            !s.is_empty()
                && s.len() <= 40
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || extra.contains(&b))
        };
        shape(self.name, b"-") && shape(self.version, b".-+")
    }
}

static CLIENT_NAME: std::sync::OnceLock<ClientName> = std::sync::OnceLock::new();

/// Names the program for every request of this process. Call it once,
/// before any request: the name is fixed by the first request (or the first
/// call), so it cannot change in the middle of a run. Gives the name back
/// if one was already fixed, or if it is not lower-case letters, digits and
/// dashes (the version: digits, letters, dots, `-` and `+`).
pub fn set_client_name(name: ClientName) -> Result<(), ClientName> {
    set_name_in(&CLIENT_NAME, name)
}

fn set_name_in(cell: &std::sync::OnceLock<ClientName>, name: ClientName) -> Result<(), ClientName> {
    if !name.is_valid() {
        return Err(name);
    }
    cell.set(name)
}

/// The name of this process: the one set, or the command line's.
fn client_name() -> ClientName {
    *CLIENT_NAME.get_or_init(|| ClientName::COMMAND_LINE)
}

/// Who is talking: program, engine and platform.
pub fn client_info() -> ClientInfo {
    client_info_of(client_name())
}

fn client_info_of(name: ClientName) -> ClientInfo {
    ClientInfo {
        client: format!("{} {}", name.name, name.version),
        // The protocol names one engine: with a second search this must
        // name them all (`docs/adding-a-search.md`).
        engine: searches::TESS.engine.to_string(),
        platform: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
    }
}

/// `naturae-transits/0.1.0 (transit-core 0.4.0; macos-aarch64)`.
fn user_agent() -> String {
    user_agent_of(client_name())
}

fn user_agent_of(name: ClientName) -> String {
    let info = client_info_of(name);
    format!(
        "{}/{} ({}; {})",
        name.name, name.version, info.engine, info.platform
    )
}

/// The error to show the volunteer for a failed request, following the
/// "Errors" table of the protocol. A server that needs another program
/// version gives an [`UpdateRequired`] (exit code 3).
pub fn user_error(err: ApiError) -> anyhow::Error {
    let ApiError::Http {
        status,
        body,
        retry_after,
    } = &err
    else {
        return anyhow::Error::new(err);
    };
    let status = *status;
    match (status, body.error) {
        (401, _) => {
            anyhow::anyhow!("This computer is no longer connected: run `naturae link`")
        }
        (403, ErrorCode::Blocked) => {
            anyhow::anyhow!("This account is blocked from volunteer computing")
        }
        (403, ErrorCode::NotInTest) => {
            anyhow::anyhow!("Volunteer computing is not open to this account yet (closed test)")
        }
        (403, _) => anyhow::anyhow!("This computer is not allowed to do that"),
        // An unknown path and "assignment not found" both answer 404 with
        // `{"error":"not_found"}`, and a switched-off site may answer with
        // nothing: the body cannot tell them apart. The commands that know
        // which one they asked for (the work loop) handle 404 themselves.
        (404, _) => anyhow::anyhow!(
            "The server does not know what was asked: volunteer computing may be switched \
             off there, or the name is wrong"
        ),
        (409, ErrorCode::EngineMismatch) => {
            let engines: Vec<String> = body
                .engines
                .iter()
                .take(MAX_ENGINES_SHOWN)
                .map(|e| plain(e))
                .collect();
            let more = body.engines.len().saturating_sub(MAX_ENGINES_SHOWN);
            anyhow::Error::new(UpdateRequired(format!(
                "This server needs engine {}{}; this program has {}. Update naturae.",
                if engines.is_empty() {
                    "another version".to_string()
                } else {
                    engines.join(" or ")
                },
                if more > 0 {
                    format!(" (and {more} more)")
                } else {
                    String::new()
                },
                searches::engines()
            )))
        }
        (426, _) => {
            let message = match body.max_protocol {
                Some(max) if max < PROTOCOL_VERSION => {
                    "The server is older than this program: try again later.".to_string()
                }
                _ => format!(
                    "This server needs a newer naturae (it speaks protocol {} to {}, \
                     this program speaks {PROTOCOL_VERSION}). Update the program.",
                    body.min_protocol.map_or("?".into(), |v| v.to_string()),
                    body.max_protocol.map_or("?".into(), |v| v.to_string()),
                ),
            };
            anyhow::Error::new(UpdateRequired(message))
        }
        (429 | 503, _) => match retry_after {
            Some(s) => anyhow::anyhow!("The server is busy: try again in {s} seconds"),
            None => anyhow::anyhow!("The server is busy: try again later"),
        },
        (400, ErrorCode::InvalidRequest) => anyhow::anyhow!(
            "The server did not understand the request (a bug in this program{})",
            body.reason
                .as_deref()
                .map(|r| format!(": {}", plain(r)))
                .unwrap_or_default()
        ),
        _ => anyhow::Error::new(err),
    }
}

/// The error that ends the work loop for a failed request that needs the
/// volunteer (one the loop does not handle itself), typed. Its text is
/// [`user_error`]'s.
pub fn classify_stop(err: &ApiError) -> crate::events::LoopError {
    use crate::events::LoopError;
    if let ApiError::Http { status, body, .. } = err {
        match (*status, body.error) {
            (401, _) => return LoopError::Disconnected,
            (403, ErrorCode::Blocked) => return LoopError::Blocked,
            (403, ErrorCode::NotInTest) => return LoopError::NotInTest,
            (409, ErrorCode::TooManyDevices) => {
                return LoopError::TooManyDevices(user_error(err.clone()).to_string());
            }
            _ => {}
        }
    }
    match user_error(err.clone()).downcast::<UpdateRequired>() {
        Ok(update) => LoopError::UpdateRequired(update.0),
        Err(error) => LoopError::Other(error),
    }
}

/// A computer name for the link: the host name, made safe to show.
pub fn default_label() -> String {
    let from_env = ["HOSTNAME", "COMPUTERNAME"]
        .iter()
        .find_map(|name| std::env::var(name).ok())
        .filter(|v| !v.trim().is_empty());
    let raw = from_env.or_else(|| {
        // macOS: the system's own, by its full path. Elsewhere it is
        // looked up in `PATH`.
        let hostname = if cfg!(target_os = "macos") {
            "/bin/hostname"
        } else {
            "hostname"
        };
        let out = std::process::Command::new(hostname).output().ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    });
    let label = transit_protocol::clean_label(raw.as_deref().unwrap_or(""));
    debug_assert!(label.chars().count() <= MAX_LABEL_CHARS);
    label
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::http_stub::{Reply, Stub};

    pub const TOKEN: &str = "nct_ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnop0";

    fn routes(entries: Vec<(&str, Reply)>) -> Stub {
        Stub::start(
            entries
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        )
    }

    fn client(stub: &Stub) -> HttpCoordinator {
        HttpCoordinator::new(&stub.base(), Some(TOKEN.to_string())).unwrap()
    }

    fn claim_request() -> ClaimRequest {
        ClaimRequest {
            client: client_info(),
            claim_key: None,
        }
    }

    #[test]
    fn token_shape_is_checked_without_echoing_it() {
        assert!(Secret::parse(TOKEN).is_ok());
        for bad in [
            "",
            "nct_short",
            "abc_ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnop0",
            "nct_ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnop\n",
        ] {
            let err = Secret::parse(bad).unwrap_err().to_string();
            assert!(!err.contains(bad) || bad.is_empty());
        }
    }

    #[test]
    fn http_server_refused_unless_loopback() {
        for refused in [
            "http://example.com/",
            "http://naturae.wiki/",
            "https://evil.example/",
            "http://localhost:8080/",
            "http://127.0.0.1.evil.example:80/",
            "http://127.0.0.1:0/",
            "http://127.0.0.1:80",
            "http://127.0.0.1:80/x/",
        ] {
            assert!(HttpCoordinator::new(refused, None).is_err(), "{refused}");
        }
        assert!(HttpCoordinator::new("http://127.0.0.1:8123/", None).is_ok());
        assert!(HttpCoordinator::new(COORDINATOR, None).is_ok());
    }

    #[test]
    fn redirect_from_server_is_error() {
        let stub = routes(vec![
            (
                "/api/v1/compute/tasks/claim",
                Reply::redirect("http://127.0.0.1:9/elsewhere"),
            ),
            ("/elsewhere", Reply::ok("{}")),
        ]);
        let err = client(&stub).claim(&claim_request()).unwrap_err();
        assert!(matches!(err, ApiError::Protocol(_)), "{err:?}");
        assert_eq!(stub.seen().len(), 1);
    }

    #[test]
    fn oversized_response_is_error() {
        let stub = routes(vec![("/api/v1/compute/me", Reply::ok(vec![b' '; 2 << 20]))]);
        let err = client(&stub).me().unwrap_err();
        assert!(matches!(err, ApiError::Protocol(_)), "{err:?}");
        assert!(err.to_string().contains("larger"));
    }

    #[test]
    fn error_body_parsed() {
        let stub = routes(vec![(
            "/api/v1/compute/tasks/claim",
            Reply::new(
                426,
                r#"{"error":"upgrade_required","min_protocol":2,"max_protocol":3}"#,
            ),
        )]);
        match client(&stub).claim(&claim_request()).unwrap_err() {
            ApiError::Http { status, body, .. } => {
                assert_eq!(status, 426);
                assert_eq!(body.error, ErrorCode::UpgradeRequired);
                assert_eq!(body.min_protocol, Some(2));
                assert_eq!(body.max_protocol, Some(3));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn retry_after_header_is_kept() {
        let mut reply = Reply::new(503, r#"{"error":"unavailable"}"#);
        reply.headers.push(("Retry-After".into(), "30".into()));
        let stub = routes(vec![("/api/v1/compute/me", reply)]);
        match client(&stub).me().unwrap_err() {
            ApiError::Http { retry_after, .. } => assert_eq!(retry_after, Some(30)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn unknown_error_code_is_unknown() {
        let stub = routes(vec![
            (
                "/api/v1/compute/tasks/claim",
                Reply::new(400, r#"{"error":"something_from_the_future","extra":1}"#),
            ),
            ("/api/v1/compute/me", Reply::new(404, "")),
        ]);
        let api = client(&stub);
        match api.claim(&claim_request()).unwrap_err() {
            ApiError::Http { body, .. } => assert_eq!(body.error, ErrorCode::Unknown),
            other => panic!("{other:?}"),
        }
        // An empty 404 (compute off) is an error body of its own kind too.
        match api.me().unwrap_err() {
            ApiError::Http { status, body, .. } => {
                assert_eq!((status, body.error), (404, ErrorCode::Unknown));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn token_not_in_debug_output() {
        let api = HttpCoordinator::new("http://127.0.0.1:1/", Some(TOKEN.to_string())).unwrap();
        let shown = format!("{api:?} {:?}", Secret::parse(TOKEN).unwrap());
        assert!(!shown.contains(TOKEN), "{shown}");
        assert!(!shown.contains("ABCDEFGH"), "{shown}");
        assert!(shown.contains("redacted"));
    }

    #[test]
    fn token_is_scrubbed_from_errors() {
        // serde names an unknown variant in its error: the token would be
        // in the message if it were not scrubbed.
        let id = Uuid::nil();
        let stub = routes(vec![(
            &format!("/api/v1/compute/tasks/{id}/result"),
            Reply::ok(format!(r#"{{"status":"{TOKEN}"}}"#)),
        )]);
        let api = client(&stub);
        let sub = ResultSubmission {
            client: client_info(),
            report: String::new(),
            report_sha256: String::new(),
            missing_sectors: Vec::new(),
            files: Vec::new(),
            wall_seconds: 0.0,
        };
        let err = api.submit(id, &sub).unwrap_err();
        assert!(matches!(err, ApiError::Protocol(_)), "{err:?}");
        let text = format!("{err} {err:?}");
        assert!(text.contains("unknown variant"), "{text}");
        assert!(!text.contains(TOKEN), "{text}");
        // A network error naming the token is scrubbed too.
        let err = api.network(format!("connection reset while sending {TOKEN}"));
        let text = format!("{err} {err:?}");
        assert!(text.contains("connection reset"), "{text}");
        assert!(!text.contains(TOKEN), "{text}");
    }

    #[test]
    fn engine_lists_from_the_server_are_capped() {
        let body = serde_json::json!({
            "error": "engine_mismatch",
            "engines": (0..9).map(|n| format!("transit-core 9.{n}.0")).collect::<Vec<_>>(),
        });
        let err = user_error(ApiError::Http {
            status: 409,
            body: serde_json::from_value(body).unwrap(),
            retry_after: None,
        });
        let text = err.to_string();
        assert!(text.contains("transit-core 9.4.0"), "{text}");
        assert!(!text.contains("transit-core 9.5.0"), "{text}");
        assert!(text.contains("and 4 more"), "{text}");
    }

    #[test]
    fn requests_carry_protocol_header_and_user_agent() {
        let stub = routes(vec![
            (
                "/api/v1/compute/tasks/claim",
                Reply::ok(r#"{"task":null,"retry_after":900}"#),
            ),
            (
                "/api/v1/compute/link",
                Reply::new(400, r#"{"error":"invalid_request"}"#),
            ),
        ]);
        let api = client(&stub);
        let answer = api.claim(&claim_request()).unwrap();
        assert_eq!(answer.retry_after, Some(900));
        let _ = api.link_start(&LinkRequest {
            device: "x".into(),
            scope: transit_protocol::Scope::Volunteer,
            client: client_info(),
        });
        let seen = stub.requests();
        for request in &seen {
            assert_eq!(request.header(PROTOCOL_HEADER), Some("1"));
            let agent = request.header("user-agent").unwrap();
            assert!(agent.starts_with("naturae-transits/"), "{agent}");
            assert!(agent.contains("transit-core"), "{agent}");
        }
        // The token goes with authenticated calls only.
        assert_eq!(
            seen[0].header("authorization"),
            Some(format!("Bearer {TOKEN}").as_str())
        );
        assert_eq!(seen[1].header("authorization"), None);
    }

    #[test]
    fn unlink_is_a_delete_and_release_posts_its_reason() {
        let id = Uuid::nil();
        let stub = routes(vec![
            ("/api/v1/compute/device", Reply::new(204, "")),
            (
                &format!("/api/v1/compute/tasks/{id}/release"),
                Reply::ok("{}"),
            ),
        ]);
        let api = client(&stub);
        api.unlink().unwrap();
        api.release(id, ReleaseReason::BadFile).unwrap();
        let seen = stub.requests();
        assert_eq!(seen[0].method, "DELETE");
        assert_eq!(seen[1].method, "POST");
        assert_eq!(
            String::from_utf8_lossy(&seen[1].body),
            r#"{"reason":"bad_file"}"#
        );
    }

    #[test]
    fn campaign_names_cannot_escape_the_path() {
        let stub = routes(vec![]);
        let api = client(&stub);
        for bad in ["", "../x", "a/b", "A", "a?b", "a b"] {
            assert!(api.campaign_state(bad, "paused").is_err(), "{bad}");
        }
        assert!(stub.seen().is_empty());
    }

    #[test]
    fn client_name_defaults_to_the_command_line() {
        // No test sets the name of the process: it is the command line's.
        let info = client_info();
        assert_eq!(
            info.client,
            format!("naturae-transits {}", env!("CARGO_PKG_VERSION"))
        );
        assert!(user_agent().starts_with(&format!(
            "naturae-transits/{} (transit-core",
            env!("CARGO_PKG_VERSION")
        )));
        assert_eq!(client_name(), ClientName::COMMAND_LINE);
    }

    #[test]
    fn client_name_can_be_set_once() {
        let app = ClientName {
            name: "naturae-desktop",
            version: "0.1.0",
        };
        let cell = std::sync::OnceLock::new();
        assert_eq!(set_name_in(&cell, app), Ok(()));
        // A second name is refused: the first stays.
        assert_eq!(
            set_name_in(&cell, ClientName::COMMAND_LINE),
            Err(ClientName::COMMAND_LINE)
        );
        assert_eq!(cell.get(), Some(&app));
        assert_eq!(client_info_of(app).client, "naturae-desktop 0.1.0");
        let agent = user_agent_of(app);
        assert!(
            agent.starts_with("naturae-desktop/0.1.0 (transit-core"),
            "{agent}"
        );
        // A name that would break the header or the site's records is refused.
        for bad in ["", "Naturae", "a b", "a/b", "naturae\n"] {
            let cell = std::sync::OnceLock::new();
            let name = ClientName {
                name: bad,
                version: "0.1.0",
            };
            assert_eq!(set_name_in(&cell, name), Err(name), "{bad:?}");
            assert!(cell.get().is_none());
        }
        let cell = std::sync::OnceLock::new();
        let name = ClientName {
            name: "naturae-desktop",
            version: "0.1 beta",
        };
        assert_eq!(set_name_in(&cell, name), Err(name));
    }

    #[test]
    fn stop_errors_are_typed_with_the_same_text() {
        use crate::events::LoopError;
        let http = |status, body: &str| ApiError::Http {
            status,
            body: serde_json::from_str(body).unwrap(),
            retry_after: None,
        };
        let cases = [
            http(401, r#"{"error":"invalid_token"}"#),
            http(403, r#"{"error":"blocked"}"#),
            http(403, r#"{"error":"not_in_test"}"#),
            http(
                409,
                r#"{"error":"too_many_devices","reason":"ten at most"}"#,
            ),
            http(
                409,
                r#"{"error":"engine_mismatch","engines":["transit-core 9.9.9"]}"#,
            ),
            http(
                426,
                r#"{"error":"upgrade_required","min_protocol":2,"max_protocol":3}"#,
            ),
            http(403, r#"{"error":"forbidden"}"#),
            http(400, r#"{"error":"invalid_request"}"#),
        ];
        let kinds: Vec<&str> = cases
            .iter()
            .map(|err| {
                let typed = classify_stop(err);
                // The same text as before, and as the command line prints it.
                assert_eq!(typed.to_string(), user_error(err.clone()).to_string());
                assert_eq!(
                    format!("{:?}", typed.into_anyhow()),
                    format!("{:?}", user_error(err.clone()))
                );
                match classify_stop(err) {
                    LoopError::Disconnected => "disconnected",
                    LoopError::Blocked => "blocked",
                    LoopError::NotInTest => "not in test",
                    LoopError::TooManyDevices(_) => "too many devices",
                    LoopError::UpdateRequired(_) => "update",
                    LoopError::Busy => "busy",
                    LoopError::Other(_) => "other",
                }
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "disconnected",
                "blocked",
                "not in test",
                "too many devices",
                "update",
                "update",
                "other",
                "other"
            ]
        );
        // Exit code 3 still finds its type.
        assert!(
            classify_stop(&cases[5])
                .into_anyhow()
                .downcast_ref::<UpdateRequired>()
                .is_some()
        );
    }

    #[test]
    fn update_required_and_hints_for_the_volunteer() {
        let http = |status, body: &str| ApiError::Http {
            status,
            body: serde_json::from_str(body).unwrap(),
            retry_after: None,
        };
        let e = user_error(http(
            426,
            r#"{"error":"upgrade_required","min_protocol":2,"max_protocol":3}"#,
        ));
        assert!(e.downcast_ref::<UpdateRequired>().is_some());
        let e = user_error(http(
            409,
            r#"{"error":"engine_mismatch","engines":["transit-core 9.9.9\u001b[2J"]}"#,
        ));
        let text = e.to_string();
        assert!(e.downcast_ref::<UpdateRequired>().is_some());
        assert!(
            text.contains("transit-core 9.9.9") && !text.contains('\u{1b}'),
            "{text}"
        );
        // The real site answers an unknown path with the same body as an
        // unknown assignment; both must read as "not switched on or not
        // there", never as a bare "not found" error dump.
        for body in [r#"{"error":"not_found"}"#, r#"{"error":"something_else"}"#] {
            let text = user_error(http(404, body)).to_string();
            assert!(text.contains("switched off"), "{text}");
        }
        let e = user_error(http(401, r#"{"error":"invalid_token"}"#));
        assert!(e.to_string().contains("naturae link"));
        assert!(e.downcast_ref::<UpdateRequired>().is_none());
        // A client newer than the server is told to wait, not to update.
        let e = user_error(http(
            426,
            r#"{"error":"upgrade_required","min_protocol":0,"max_protocol":0}"#,
        ));
        assert!(e.to_string().contains("older than this program"));
    }

    #[test]
    fn server_text_is_stripped_of_controls() {
        assert_eq!(plain("a\u{1b}[31mb\u{202e}c\n"), "a[31mbc");
        assert_eq!(plain(&"x".repeat(500)).len(), MAX_SHOWN_CHARS);
    }

    #[test]
    fn server_text_is_stripped_of_invisible_characters() {
        for (class, c) in [
            ("arabic letter mark", "\u{061C}"),
            ("zero width", "\u{200B}\u{200C}\u{200D}"),
            (
                "word joiner and invisible operators",
                "\u{2060}\u{2061}\u{2064}",
            ),
            ("byte order mark", "\u{FEFF}"),
            ("separators", "\u{2028}\u{2029}"),
            ("tags", "\u{E0001}\u{E0041}\u{E007F}"),
            ("hangul fillers", "\u{115F}\u{1160}\u{3164}\u{FFA0}"),
        ] {
            assert_eq!(plain(&format!("a{c}b")), "ab", "{class}");
        }
        assert_eq!(
            plain(&format!("e{}", "\u{0301}".repeat(9))),
            format!("e{}", "\u{0301}".repeat(3))
        );
    }

    #[test]
    fn sequences_are_not_needed_for_plain_routes() {
        // Guards the stub helper used by the link tests.
        let mut map = HashMap::new();
        map.insert("/a".to_string(), vec![Reply::ok("1"), Reply::ok("2")]);
        let stub = Stub::start_sequences(map);
        let get = |n: usize| {
            let agent = crate::mast::local_agent();
            let _ = n;
            agent
                .get(format!("{}a", stub.base()))
                .call()
                .unwrap()
                .body_mut()
                .read_to_string()
                .unwrap()
        };
        assert_eq!(
            (get(0), get(1), get(2)),
            ("1".into(), "2".into(), "2".into())
        );
    }
}
