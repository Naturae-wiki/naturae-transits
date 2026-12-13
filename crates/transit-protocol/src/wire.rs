//! Message types. Unknown fields are ignored on purpose (compatibility
//! rules): a newer peer may add optional fields.

use serde::{Deserialize, Serialize};
use std::fmt;
use time::OffsetDateTime;
use uuid::Uuid;

/// Who is talking: program and engine versions and the platform.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientInfo {
    /// `naturae-transits 0.2.0`.
    pub client: String,
    /// The engine string, `transit-core 0.4.0`.
    pub engine: String,
    /// `macos-aarch64`.
    pub platform: String,
}

/// What a linked computer may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Takes copies of tasks.
    Volunteer,
    /// Also takes verification tasks and manages campaigns.
    Verifier,
}

/// Why a task was handed out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// One of the copies compared with each other.
    Copy,
    /// A check of an agreed result by a trusted computer.
    Verify,
}

/// Start linking a computer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkRequest {
    /// The name the owner gives the computer; clean it with
    /// [`clean_label`](crate::clean_label).
    pub device: String,
    pub scope: Scope,
    pub client: ClientInfo,
}

/// The codes of a link in progress.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkStart {
    /// Secret the computer polls with.
    pub device_code: String,
    /// Short code the owner types on the site.
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: String,
    /// Seconds the codes stay valid.
    pub expires_in: u32,
    /// Minimum seconds between polls.
    pub interval: u32,
}

impl fmt::Debug for LinkStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LinkStart")
            .field("device_code", &"<redacted>")
            .field("user_code", &"<redacted>")
            .field("verification_uri", &self.verification_uri)
            .field("expires_in", &self.expires_in)
            .field("interval", &self.interval)
            .finish_non_exhaustive()
    }
}

/// The poll of a link in progress.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PollRequest {
    pub device_code: String,
}

impl fmt::Debug for PollRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PollRequest")
            .field("device_code", &"<redacted>")
            .finish()
    }
}

/// The token of a newly linked computer; sent once.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkGranted {
    pub token: String,
    pub device_id: Uuid,
    pub scope: Scope,
}

impl fmt::Debug for LinkGranted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LinkGranted")
            .field("token", &"<redacted>")
            .field("device_id", &self.device_id)
            .field("scope", &self.scope)
            .finish()
    }
}

/// Ask for a task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClaimRequest {
    pub client: ClientInfo,
    /// Chosen by the program (a random UUID) and written to disk before the
    /// request is sent. The same key from the same computer gets the same
    /// assignment back while it is live, and no task once it is over, so a
    /// claim whose answer was lost can be asked again safely. Absent in the
    /// requests of older programs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim_key: Option<Uuid>,
}

/// A task, or none and when to ask again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClaimResponse {
    pub task: Option<Task>,
    pub retry_after: Option<u32>,
}

/// One copy of one star to search. The server names no URL and no file:
/// the client derives every download from `tic` and `sectors`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    /// The assignment's id.
    pub id: Uuid,
    pub role: Role,
    pub campaign: String,
    pub tic: u64,
    /// Strictly ascending.
    pub sectors: Vec<u16>,
    /// The engine string the result must carry.
    pub engine: String,
    /// Canonical JSON of the engine's `Params`.
    pub params: String,
    #[serde(with = "time::serde::rfc3339")]
    pub deadline: OffsetDateTime,
    pub experimental: bool,
}

/// Give an assignment back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReleaseRequest {
    pub reason: ReleaseReason,
}

/// Why an assignment is given back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseReason {
    Stopped,
    BadFile,
    RefusedTask,
    NoSpace,
}

/// The result of one assignment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResultSubmission {
    pub client: ClientInfo,
    /// The engine's `Report::canonical_json()`, verbatim.
    pub report: String,
    /// Lowercase hex SHA-256 of `report`.
    pub report_sha256: String,
    /// Task sectors with no usable file, ascending.
    pub missing_sectors: Vec<u16>,
    /// One entry per sector of the report, in its order.
    pub files: Vec<FileDigest>,
    pub wall_seconds: f64,
}

/// A light-curve file the result was computed from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileDigest {
    pub sector: u16,
    /// The bucket key.
    pub key: String,
    pub sha256: String,
    pub bytes: u64,
}

/// The server's answer to a result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResultReceipt {
    pub status: ReceiptStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptStatus {
    Accepted,
    Duplicate,
}

/// Counts for the program's `status` command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeResponse {
    pub device: MeDevice,
    pub account: MeAccount,
    pub stars_analysed: u64,
    pub results_pending: u64,
    pub results_agreed: u64,
    pub results_outvoted: u64,
    pub signals: u64,
    pub experimental: bool,
    pub campaigns: Vec<CampaignProgress>,
    /// This computer's assignments that are neither submitted nor released
    /// and whose deadline is ahead. Empty from sites older than the field.
    #[serde(default)]
    pub live: Vec<LiveAssignment>,
}

/// An assignment the site counts as held by the calling computer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveAssignment {
    /// The assignment's id.
    pub id: Uuid,
    pub tic: u64,
    pub campaign: String,
    #[serde(with = "time::serde::rfc3339")]
    pub deadline: OffsetDateTime,
}

/// `GET /api/v1/compute/devices`: the computers linked to the calling
/// computer's account, most recently used first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DevicesResponse {
    pub devices: Vec<AccountDevice>,
}

/// One computer of the account.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountDevice {
    pub id: Uuid,
    pub label: String,
    pub scope: Scope,
    /// `macos-aarch64`.
    pub platform: String,
    /// `naturae-desktop 0.1.0`.
    pub client: String,
    #[serde(with = "time::serde::rfc3339")]
    pub linked_at: OffsetDateTime,
    /// When it last asked the site anything, to the minute.
    #[serde(with = "time::serde::rfc3339")]
    pub last_used_at: OffsetDateTime,
    /// The computer that asked.
    pub this: bool,
    /// Results it sent, all time.
    pub stars_sent: u64,
    /// Stars it holds now: claimed, not sent or given back, deadline ahead.
    pub holding: u64,
}

/// The most results one standings request may ask about.
pub const MAX_STANDINGS: usize = 200;

/// `POST /api/v1/compute/standings`: what became of results this account
/// sent, by assignment id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StandingsRequest {
    /// At most [`MAX_STANDINGS`].
    pub ids: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StandingsResponse {
    /// One for each id that is a result the calling account sent; other ids
    /// are left out.
    pub results: Vec<Standing>,
}

/// One sent result as the others' results left it. Counts only: never who
/// the others are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Standing {
    /// The assignment's id.
    pub id: Uuid,
    pub state: StandingState,
    /// Other volunteers' accounts whose result for the same star is the
    /// same, report for report. Deleted accounts count as one.
    pub others: u32,
    /// A verifier's computer searched the star too and got the same report.
    pub checked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StandingState {
    /// Not enough results agree yet, one way or the other.
    Pending,
    /// Enough results carry the same report as this one.
    Agreed,
    /// Enough results carry a different report.
    Outvoted,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeDevice {
    pub id: Uuid,
    pub label: String,
    pub scope: Scope,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeAccount {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CampaignProgress {
    pub name: String,
    pub title: String,
    pub experimental: bool,
    pub tasks: u64,
    pub done: u64,
}

/// A campaign as the verifier CLI uploads it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CampaignFile {
    pub name: String,
    pub title: String,
    pub engine: String,
    /// Canonical JSON of the engine's `Params`.
    pub params: String,
    pub copies: u8,
    pub verify_permille: u16,
    pub deadline_hours: u16,
    pub priority: i32,
    pub experimental: bool,
    pub tasks: Vec<CampaignTask>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CampaignTask {
    pub tic: u64,
    /// Strictly ascending.
    pub sectors: Vec<u16>,
    #[serde(default)]
    pub priority: i32,
}

/// The body of every error response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: ErrorCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_protocol: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_protocol: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub engines: Vec<String>,
}

/// Error codes; a code from a newer server reads as `Unknown`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidRequest,
    InvalidToken,
    Blocked,
    NotInTest,
    Forbidden,
    NotFound,
    Gone,
    AlreadySubmitted,
    EngineMismatch,
    TooManyDevices,
    TooLarge,
    InvalidResult,
    UpgradeRequired,
    RateLimited,
    Unavailable,
    AuthorizationPending,
    SlowDown,
    AccessDenied,
    ExpiredToken,
    #[serde(other)]
    Unknown,
}
