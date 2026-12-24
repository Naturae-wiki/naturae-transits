//! The Naturae command line: the transit search for naturae.wiki (the
//! transit-core engine and the volunteer client) and the wiki in a terminal.

mod campaign;
#[cfg(test)]
#[path = "../../naturae-client/tests/support/http_stub.rs"]
mod http_stub;
mod run;
mod service;
mod validate;
mod wiki;

use naturae_client::{api, fetch, link, mast, token, work};

// An end-to-end build must use the e2e keychain service, never the real one.
#[cfg(feature = "e2e")]
const _: () = assert!(token::E2E, "the e2e feature must reach naturae-client");

use std::path::{Path, PathBuf};

use anyhow::Context;
use clap::{Args, Parser, Subcommand};
use transit_core::Params;

/// Naturae: search TESS stars for planets with naturae.wiki, and read the wiki.
///
/// To help the planet search: `naturae link`, then `naturae work`.
/// To read the wiki: `naturae search <words>`, then `naturae read <id>`.
#[derive(Parser)]
#[command(name = "naturae", version, about, long_about)]
struct Cli {
    /// The coordinator (or `NATURAE_SERVER`), for the end-to-end harness only: `http://127.0.0.1:<port>/`.
    #[cfg(feature = "e2e")]
    #[arg(long, global = true, hide = true)]
    server: Option<String>,
    /// The bucket (or `NATURAE_BUCKET`), for the end-to-end harness only: `http://127.0.0.1:<port>/`.
    #[cfg(feature = "e2e")]
    #[arg(long, global = true, hide = true)]
    bucket: Option<String>,
    /// The first wait (and its cap, twice as long) of `work` while computing
    /// is switched off, in seconds, for the end-to-end harness only.
    #[cfg(feature = "e2e")]
    #[arg(long, global = true, hide = true)]
    pause_seconds: Option<u64>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Connect this computer to your naturae.wiki account with a short code.
    Link(LinkArgs),
    /// Take stars from naturae.wiki, search them and send the reports back.
    Work(WorkArgs),
    /// Show this computer and what it has sent.
    Status(StatusArgs),
    /// Run `work` in the background at every start of this computer.
    #[command(subcommand)]
    Service(service::ServiceCommand),
    /// Disconnect this computer from your account.
    Unlink(UnlinkArgs),
    /// Search the pages of the wiki.
    Search(SearchArgs),
    /// Read a page of the wiki in the terminal.
    Read(ReadArgs),
    /// List the wiki's subjects, or the pages of one.
    Subjects(SubjectsArgs),
    /// The most read pages of the wiki in the last 30 days.
    Popular(PopularArgs),
    /// Search the light curves of one star (files) or of many (--tic-dir).
    Analyze(AnalyzeArgs),
    /// Write the cleaned light curve of one file as CSV.
    Dump(DumpArgs),
    /// Download 2-minute light curves of one star from the public TESS bucket.
    Fetch(FetchArgs),
    /// Print the engine's period grid for a baseline, one period per line.
    Grid(GridArgs),
    /// Measure the engine: known planets, binaries, unfiltered stars, injections.
    Validate(ValidateArgs),
    /// Build, upload and manage campaigns (a verifier connection).
    #[command(subcommand)]
    Campaign(CampaignCommand),
}

/// How wiki text is drawn.
#[derive(Args)]
struct LookArgs {
    /// Columns of text (default: the terminal's width, at most 100).
    #[arg(long)]
    width: Option<usize>,
    /// No colour or bold, even in a terminal (also: `NO_COLOR=1`).
    #[arg(long)]
    plain: bool,
}

impl LookArgs {
    fn look(&self) -> wiki::Look {
        wiki::Look::for_stdout(self.width, self.plain)
    }
}

#[derive(Args)]
struct SearchArgs {
    /// Words to look for.
    #[arg(required = true, num_args = 1..)]
    words: Vec<String>,
    /// Most pages shown (the site gives at most 20).
    #[arg(long, default_value_t = 10)]
    limit: u32,
    #[command(flatten)]
    look: LookArgs,
}

#[derive(Args)]
struct ReadArgs {
    /// The page: its id (as `naturae search` prints it) or its address.
    page: String,
    /// Number the links and list their addresses at the end.
    #[arg(long)]
    links: bool,
    /// Print the page instead of opening it in a pager (`$PAGER`, else `less`).
    #[arg(long)]
    no_pager: bool,
    #[command(flatten)]
    look: LookArgs,
}

#[derive(Args)]
struct SubjectsArgs {
    /// A subject's slug, to list its areas and pages.
    subject: Option<String>,
    #[command(flatten)]
    look: LookArgs,
}

#[derive(Args)]
struct PopularArgs {
    /// Only pages of this subject (its slug).
    #[arg(long)]
    subject: Option<String>,
    #[command(flatten)]
    look: LookArgs,
}

/// Where the token is kept: the OS keychain unless a file is named.
#[derive(Args)]
struct ConnectionArgs {
    /// Use the verifier connection instead of the volunteer one.
    #[arg(long)]
    verifier: bool,
    /// Keep the token in this file (created private, mode 0600) instead of the
    /// OS keychain, for computers that have none. One file per connection.
    /// A build without the keychain uses a file in the program's data folder
    /// when none is named.
    #[arg(long, env = "NATURAE_TOKEN_FILE")]
    token_file: Option<PathBuf>,
}

#[derive(Args)]
struct UnlinkArgs {
    #[command(flatten)]
    connection: ConnectionArgs,
    /// Delete the token on this computer only, without telling the site: the
    /// computer stays listed on your account page until you remove it there.
    #[arg(long)]
    local: bool,
    /// The folder `work` keeps its work in, if it is not the program's data
    /// folder (as `work --state-dir`): to say what is still waiting there.
    #[arg(long)]
    state_dir: Option<PathBuf>,
}

#[derive(Args)]
struct StatusArgs {
    #[command(flatten)]
    connection: ConnectionArgs,
    /// The folder `work` keeps its work in, if it is not the program's data
    /// folder (as `work --state-dir`): to say what is still waiting there.
    #[arg(long)]
    state_dir: Option<PathBuf>,
}

#[derive(Args)]
struct WorkArgs {
    #[command(flatten)]
    connection: ConnectionArgs,
    /// Stars searched at the same time: at most half the cores.
    #[arg(long, default_value_t = 1)]
    jobs: usize,
    /// Cap the download rate, in megabits per second.
    #[arg(long)]
    max_mbps: Option<f64>,
    /// Stop after the first result is sent.
    #[arg(long)]
    once: bool,
    /// Stop after this many results are sent.
    #[arg(long)]
    max_tasks: Option<u64>,
    /// End (exit code 0) when the site has no star to give right now, or has
    /// computing switched off, instead of waiting. The work in hand is
    /// finished and sent first.
    #[arg(long)]
    no_wait: bool,
    /// Keep the work in progress in this folder instead of the program's data folder.
    #[arg(long)]
    state_dir: Option<PathBuf>,
}

#[derive(Subcommand)]
enum CampaignCommand {
    /// Write a campaign file from a list of stars (`tic,sector,...` CSV).
    Build(CampaignBuildArgs),
    /// Send a campaign file to the site.
    Upload(CampaignUploadArgs),
    /// Stop handing out the stars of a campaign, for now.
    Pause(CampaignNameArgs),
    /// Hand out the stars of a paused campaign again.
    Resume(CampaignNameArgs),
    /// Close a campaign for good.
    Close(CampaignNameArgs),
}

#[derive(Args)]
struct CampaignBuildArgs {
    /// Campaign name: lower-case letters, digits and dashes.
    #[arg(long)]
    name: String,
    /// Title shown to volunteers.
    #[arg(long)]
    title: String,
    /// Star list: `tic,sector,...` (extra columns are ignored).
    #[arg(long)]
    targets: PathBuf,
    /// Search every sector up to --max-sector for light curves instead of
    /// using the sector of each line (one bucket listing per star and sector).
    #[arg(long, requires = "max_sector")]
    all_sectors: bool,
    /// Highest sector to probe with --all-sectors.
    #[arg(long, requires = "all_sectors")]
    max_sector: Option<u16>,
    /// Copies of each star that must agree.
    #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u8).range(1..=3))]
    copies: u8,
    /// Share of agreed stars sent to a trusted verifier anyway, per thousand.
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u16).range(0..=1000))]
    verify_permille: u16,
    /// Hours a volunteer has to return a copy.
    #[arg(long, default_value_t = 48, value_parser = clap::value_parser!(u16).range(1..=336))]
    deadline_hours: u16,
    /// Campaigns with a higher number are served first.
    #[arg(long, default_value_t = 0)]
    priority: i32,
    /// Write a public campaign instead of an experimental one.
    #[arg(long)]
    public: bool,
    /// The campaign file to write.
    #[arg(long)]
    out: PathBuf,
}

#[derive(Args)]
struct CampaignUploadArgs {
    /// The campaign file written by `campaign build`.
    file: PathBuf,
    /// Yes, send a campaign that is not experimental: its results count in
    /// the site's public numbers.
    #[arg(long)]
    confirm_public: bool,
    /// Keep the token in this file instead of the OS keychain.
    #[arg(long)]
    token_file: Option<PathBuf>,
}

#[derive(Args)]
struct CampaignNameArgs {
    /// Campaign name.
    name: String,
    /// Keep the token in this file instead of the OS keychain.
    #[arg(long)]
    token_file: Option<PathBuf>,
}

/// The verifier connection of a campaign command.
fn verifier_connection(token_file: &Option<PathBuf>) -> ConnectionArgs {
    ConnectionArgs {
        verifier: true,
        token_file: token_file.clone(),
    }
}

#[derive(Args)]
struct LinkArgs {
    #[command(flatten)]
    connection: ConnectionArgs,
    /// The name this computer shows on your account; default is its host name.
    #[arg(long)]
    name: Option<String>,
    /// Print the address instead of opening a browser.
    #[arg(long)]
    no_browser: bool,
}

#[derive(Args)]
struct ValidateArgs {
    #[command(subcommand)]
    kind: ValidateKind,
    /// Engine parameters: a JSON file with every field of `Params` (as in
    /// the `params` of a report). Default parameters when absent.
    #[arg(long, global = true)]
    params: Option<PathBuf>,
}

#[derive(Subcommand)]
enum ValidateKind {
    /// Known planets: `tic,sector,period_days,depth_ppm,tmag`.
    Planets(ValidateRun),
    /// Known eclipsing binaries: `tic,sector,period_days`.
    Binaries(ValidateRun),
    /// Analyse the first N bright stars without a TOI of a sector (no filter
    /// on the engine's result); write them and the quiet list for `inject`.
    Field(FieldArgs),
    /// Build the list of quiet stars (`tic,sector,tmag`) for `inject`
    /// (sectors 1-2, engine-filtered; superseded by `field`).
    Quiet(QuietArgs),
    /// Inject transits into quiet stars and measure their recovery.
    Inject(InjectArgs),
}

#[derive(Args)]
struct FieldArgs {
    /// Sector whose bucket listing gives the candidates.
    #[arg(long)]
    sector: u16,
    /// Stars to analyse (N).
    #[arg(long)]
    count: usize,
    /// Light-curve directory, `<DIR>/<tic>/`; missing files are downloaded.
    #[arg(long)]
    dir: PathBuf,
    /// JSON file with every examined candidate, the summary and the criteria.
    #[arg(long)]
    out: PathBuf,
    /// The analysed stars, `tic,sector,tmag` (CSV with `#` comment header).
    #[arg(long)]
    targets_out: PathBuf,
    /// The first 20 analysed stars with no periodic signal, no dip and a
    /// sector noise factor <= 2, in the format of `inject --targets`.
    #[arg(long)]
    quiet_out: PathBuf,
    /// Candidates analysed in parallel; default is half the cores.
    #[arg(long)]
    jobs: Option<usize>,
}

#[derive(Args)]
struct QuietArgs {
    /// Light-curve directory, `<DIR>/<tic>/`; missing files are downloaded.
    #[arg(long)]
    dir: PathBuf,
    /// The list to write (CSV with `#` comment header).
    #[arg(long)]
    out: PathBuf,
    /// JSON file with every examined candidate.
    #[arg(long)]
    candidates: PathBuf,
    /// Candidates analysed in parallel; default is half the cores.
    #[arg(long)]
    jobs: Option<usize>,
}

#[derive(Args)]
struct InjectArgs {
    /// Quiet-star list: `tic,sector,tmag` (e.g. `field --quiet-out`).
    #[arg(long)]
    targets: PathBuf,
    /// Light-curve directory, `<DIR>/<tic>/`; missing files are downloaded.
    #[arg(long)]
    dir: PathBuf,
    /// Seed of the injection phases and dip times.
    #[arg(long)]
    seed: u64,
    /// JSON result file.
    #[arg(long)]
    out: PathBuf,
    /// Selection provenance copied into the output: the JSON of `validate
    /// field` (or of `validate quiet` for the older list).
    #[arg(long)]
    selection: Option<PathBuf>,
    /// Trials run in parallel; default is half the cores.
    #[arg(long)]
    jobs: Option<usize>,
}

#[derive(Args)]
struct ValidateRun {
    /// Target list (CSV with `#` comment header).
    #[arg(long)]
    targets: PathBuf,
    /// Light-curve directory, `<DIR>/<tic>/`; missing files are downloaded.
    #[arg(long)]
    dir: PathBuf,
    /// JSON result file.
    #[arg(long)]
    out: PathBuf,
    /// Stars analysed in parallel; default is half the cores.
    #[arg(long)]
    jobs: Option<usize>,
}

#[derive(Args)]
struct GridArgs {
    /// Baseline in days (last minus first time of the cleaned curve).
    #[arg(long)]
    baseline: f64,
}

#[derive(Args)]
struct FetchArgs {
    /// TIC identifier of the star.
    #[arg(long)]
    tic: u64,
    /// Sectors to fetch, comma separated.
    #[arg(long, value_delimiter = ',', required = true)]
    sectors: Vec<u16>,
    /// Download directory; files go to `<DIR>/<tic>/`.
    #[arg(long)]
    dir: PathBuf,
}

#[derive(Args)]
struct AnalyzeArgs {
    /// SPOC light-curve files of one star, any order.
    #[arg(required_unless_present = "tic_dir", conflicts_with = "tic_dir")]
    files: Vec<PathBuf>,
    /// Directory with one sub-directory of FITS files per star.
    #[arg(long, conflicts_with_all = ["files", "out"])]
    tic_dir: Option<PathBuf>,
    /// Write the report here instead of standard output (files mode).
    #[arg(long)]
    out: Option<PathBuf>,
    /// Directory for the `<tic>.json` reports (--tic-dir mode).
    #[arg(long, requires = "tic_dir", default_value = ".")]
    out_dir: PathBuf,
    /// Stars analysed in parallel (--tic-dir mode); default is half the cores.
    #[arg(long, requires = "tic_dir")]
    jobs: Option<usize>,
    /// Engine parameters: a JSON file with every field of `Params` (as in
    /// the `params` of a report). Default parameters when absent.
    #[arg(long)]
    params: Option<PathBuf>,
}

#[derive(Args)]
struct DumpArgs {
    /// SPOC light-curve file.
    file: PathBuf,
    /// Output CSV path.
    #[arg(long)]
    csv: PathBuf,
}

/// The parameters of a run: those of the JSON file, or the defaults.
fn load_params(path: Option<&Path>) -> anyhow::Result<Params> {
    let Some(path) = path else {
        return Ok(Params::default());
    };
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

/// The token store the arguments choose.
fn token_store(conn: &ConnectionArgs) -> Box<dyn token::TokenStore> {
    match token_path(conn) {
        Some(path) => Box::new(token::TokenFile(path)),
        // The keychain, or the data folder's file where it cannot be used.
        None => match token::KeychainOrFile::default_for(conn.verifier) {
            Ok(store) => Box::new(store),
            Err(_) => Box::new(token::Keychain),
        },
    }
}

/// The token file of a connection: the one named, or, in a build without
/// the keychain, `token` (`verifier-token`) in the program's data folder,
/// which is created. `None` means the keychain (and that same file where
/// the keychain cannot be used).
fn token_path(conn: &ConnectionArgs) -> Option<PathBuf> {
    if let Some(path) = &conn.token_file {
        return Some(path.clone());
    }
    if cfg!(feature = "keychain") {
        return None;
    }
    let path = token::default_token_file(conn.verifier).ok()?;
    // Errors show up when the file is written, with its name.
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    Some(path)
}

/// The coordinator's address: the compiled constant, or the loopback test
/// server when built for the end-to-end harness.
fn server_url(cli: &Cli) -> String {
    #[cfg(feature = "e2e")]
    if let Some(server) = cli
        .server
        .clone()
        .or_else(|| std::env::var("NATURAE_SERVER").ok())
    {
        return server;
    }
    let _ = cli;
    api::COORDINATOR.to_string()
}

/// Where light curves come from: the public TESS bucket, or the loopback
/// test bucket when built for the end-to-end harness.
fn bucket(cli: &Cli) -> fetch::Bucket {
    #[cfg(feature = "e2e")]
    if let Some(base) = cli
        .bucket
        .clone()
        .or_else(|| std::env::var("NATURAE_BUCKET").ok())
    {
        return fetch::Bucket::local(&base);
    }
    let _ = cli;
    fetch::Bucket::public()
}

/// `work`: the loop, with Ctrl-C and the volunteer's limits.
fn run_work(cli: &Cli, a: &WorkArgs) -> anyhow::Result<()> {
    let mut limits = fetch::Limits::default();
    if let Some(mbps) = a.max_mbps {
        limits.max_mbps = Some(mbps);
    }
    let mut settings = work::Settings {
        jobs: a.jobs,
        limits,
        once: a.once,
        max_tasks: a.max_tasks,
        no_wait: a.no_wait,
        pause: pause(cli),
        state_dir: state_dir(&a.state_dir, a.connection.verifier)?,
        owner: None,
    };
    // Refuse a bad setting before anything is asked of the site or the keychain.
    settings.check()?;
    let store = token_store(&a.connection);
    let api = coordinator(cli, &a.connection, &*store, Needs::Token)?;
    settings.owner = api.fingerprint();
    let stop = work::interrupt_flag();
    let sleeper = |d| work::sleep_unless(d, stop);
    let summary = work::run(&api, &bucket(cli), &settings, stop, &sleeper)?;
    let out = &mut std::io::stderr();
    use std::io::Write as _;
    writeln!(
        out,
        "{}: {} sent, {} given back, {} dropped",
        match summary.stopped {
            work::Stopped::Limit => "done",
            work::Stopped::Interrupted => "stopped",
            work::Stopped::ComputeOff => "stopped (computing is off)",
            work::Stopped::NoWork => "done (no star to search right now)",
        },
        summary.sent,
        summary.released,
        summary.dropped
    )?;
    writeln!(out, "{}", work::closing_line(&summary))?;
    Ok(())
}

/// The waits of `work` while computing is switched off: the program's own,
/// or short ones for the end-to-end harness.
fn pause(cli: &Cli) -> work::Pause {
    #[cfg(feature = "e2e")]
    if let Some(first) = cli.pause_seconds {
        return work::Pause {
            first,
            cap: first.saturating_mul(2),
        };
    }
    let _ = cli;
    work::Pause::default()
}

/// The state directory `--state-dir` names, or the default one.
fn state_dir(named: &Option<PathBuf>, verifier: bool) -> anyhow::Result<PathBuf> {
    match named {
        Some(dir) => Ok(dir.clone()),
        None => work::default_state_dir(verifier),
    }
}

/// Whether a command needs this computer's token.
#[derive(Clone, Copy, PartialEq)]
enum Needs {
    /// Not at all (`link`: there is none yet).
    Nothing,
    Token,
}

/// A client for the coordinator holding this computer's token (if any).
fn coordinator(
    cli: &Cli,
    conn: &ConnectionArgs,
    store: &dyn token::TokenStore,
    needs: Needs,
) -> anyhow::Result<api::HttpCoordinator> {
    let token = match needs {
        Needs::Nothing => None,
        Needs::Token => {
            let found = store.load(token::Slot::from_flag(conn.verifier))?;
            if found.is_none() {
                anyhow::bail!(
                    "This computer is not linked. Run `naturae link{}`.",
                    if conn.verifier { " --verifier" } else { "" }
                );
            }
            found
        }
    };
    api::HttpCoordinator::new(&server_url(cli), token)
}

fn main() {
    if let Err(error) = run(Cli::parse()) {
        // "The server needs another program version": exit code 3 (D16).
        if let Some(update) = error.downcast_ref::<api::UpdateRequired>() {
            eprintln!("{update}");
            std::process::exit(3);
        }
        eprintln!("Error: {error:?}");
        std::process::exit(1);
    }
}

fn run_campaign(cli: &Cli, command: &CampaignCommand) -> anyhow::Result<()> {
    let out = &mut std::io::stdout();
    let (token_file, name, state) = match command {
        CampaignCommand::Build(a) => {
            let spec = campaign::BuildSpec {
                name: a.name.clone(),
                title: a.title.clone(),
                copies: a.copies,
                verify_permille: a.verify_permille,
                deadline_hours: a.deadline_hours,
                priority: a.priority,
                public: a.public,
            };
            let bucket = fetch::Bucket::public();
            let sectors = match (a.all_sectors, a.max_sector) {
                (true, Some(max_sector)) => campaign::Sectors::Probe {
                    max_sector,
                    bucket: &bucket,
                },
                _ => campaign::Sectors::AsListed,
            };
            return campaign::build_file(&a.targets, &a.out, &spec, sectors, out);
        }
        CampaignCommand::Upload(a) => {
            let conn = verifier_connection(&a.token_file);
            let store = token_store(&conn);
            let api = coordinator(cli, &conn, &*store, Needs::Token)?;
            return campaign::upload(&api, &a.file, a.confirm_public, out);
        }
        CampaignCommand::Pause(a) => (&a.token_file, &a.name, "paused"),
        CampaignCommand::Resume(a) => (&a.token_file, &a.name, "active"),
        CampaignCommand::Close(a) => (&a.token_file, &a.name, "closed"),
    };
    let conn = verifier_connection(token_file);
    let store = token_store(&conn);
    let api = coordinator(cli, &conn, &*store, Needs::Token)?;
    campaign::set_state(&api, name, state, out)
}

fn run(cli: Cli) -> anyhow::Result<()> {
    match &cli.command {
        Command::Link(a) => {
            let store = token_store(&a.connection);
            let api = coordinator(&cli, &a.connection, &*store, Needs::Nothing)?;
            let opts = link::LinkOptions {
                verifier: a.connection.verifier,
                label: a.name.clone().unwrap_or_else(api::default_label),
                named: a.name.is_some(),
                no_browser: a.no_browser,
            };
            let env = link::Env {
                sleeper: &std::thread::sleep,
                now: &std::time::Instant::now,
                opener: &link::open_in_browser,
            };
            return link::link(
                &api,
                api.base(),
                &*store,
                &opts,
                &env,
                &mut std::io::stdout(),
            );
        }
        Command::Unlink(a) => {
            let store = token_store(&a.connection);
            let server = server_url(&cli);
            let connect = |token: String| -> anyhow::Result<Box<dyn api::Coordinator>> {
                Ok(Box::new(api::HttpCoordinator::new(&server, Some(token))?))
            };
            let opts = link::UnlinkOptions {
                verifier: a.connection.verifier,
                local: a.local,
                state_dir: state_dir(&a.state_dir, a.connection.verifier).ok(),
            };
            return link::unlink(&connect, &*store, &opts, &mut std::io::stdout());
        }
        Command::Status(a) => {
            let store = token_store(&a.connection);
            let api = coordinator(&cli, &a.connection, &*store, Needs::Token)?;
            let local = state_dir(&a.state_dir, a.connection.verifier).ok();
            return link::status(&api, local.as_deref(), &mut std::io::stdout());
        }
        Command::Campaign(c) => return run_campaign(&cli, c),
        Command::Work(a) => return run_work(&cli, a),
        _ => {}
    }
    match cli.command {
        Command::Link(_)
        | Command::Unlink(_)
        | Command::Status(_)
        | Command::Campaign(_)
        | Command::Work(_) => {
            unreachable!()
        }
        Command::Analyze(a) => {
            let p = load_params(a.params.as_deref())?;
            match a.tic_dir {
                Some(dir) => run::analyze_tic_dir(&dir, &a.out_dir, a.jobs, &p),
                None => run::analyze_files(&a.files, a.out.as_deref(), &p),
            }
        }
        Command::Dump(d) => run::dump(&d.file, &d.csv),
        Command::Fetch(f) => run::fetch(f.tic, &f.sectors, &f.dir),
        Command::Validate(v) => {
            let p = load_params(v.params.as_deref())?;
            match v.kind {
                ValidateKind::Planets(r) => {
                    validate::planets(&r.targets, &r.dir, &r.out, r.jobs, &p)
                }
                ValidateKind::Binaries(r) => {
                    validate::binaries(&r.targets, &r.dir, &r.out, r.jobs, &p)
                }
                ValidateKind::Field(f) => validate::field(
                    f.sector,
                    f.count,
                    &f.dir,
                    &f.out,
                    &f.targets_out,
                    &f.quiet_out,
                    f.jobs,
                    &p,
                ),
                ValidateKind::Quiet(q) => {
                    validate::quiet(&q.dir, &q.out, &q.candidates, q.jobs, &p)
                }
                ValidateKind::Inject(i) => validate::inject(
                    &i.targets,
                    &i.dir,
                    i.seed,
                    &i.out,
                    i.selection.as_deref(),
                    i.jobs,
                    &p,
                ),
            }
        }
        Command::Grid(g) => {
            run::grid(g.baseline);
            Ok(())
        }
        Command::Service(c) => service::run(&c),
        Command::Search(a) => wiki::search(&a.words.join(" "), a.limit, a.look.look()),
        Command::Read(a) => wiki::read(&a.page, a.look.look(), a.links, !a.no_pager),
        Command::Subjects(a) => wiki::subjects(a.subject.as_deref(), a.look.look()),
        Command::Popular(a) => wiki::popular(a.subject.as_deref(), a.look.look()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Cli {
        let mut all = vec!["naturae"];
        all.extend_from_slice(args);
        Cli::try_parse_from(all).unwrap_or_else(|e| panic!("{args:?}: {e}"))
    }

    #[test]
    fn state_dir_is_taken_by_work_unlink_and_status() {
        let named = Some(PathBuf::from("/tmp/naturae-work"));
        match parse(&["unlink", "--state-dir", "/tmp/naturae-work", "--local"]).command {
            Command::Unlink(a) => assert_eq!(a.state_dir, named),
            _ => panic!("not unlink"),
        }
        match parse(&["status", "--state-dir", "/tmp/naturae-work"]).command {
            Command::Status(a) => assert_eq!(a.state_dir, named),
            _ => panic!("not status"),
        }
        match parse(&["work", "--state-dir", "/tmp/naturae-work"]).command {
            Command::Work(a) => assert_eq!(a.state_dir, named),
            _ => panic!("not work"),
        }
        // The same folder whichever command names it; the default otherwise.
        assert_eq!(state_dir(&named, false).unwrap(), named.clone().unwrap());
        if let Ok(default) = work::default_state_dir(true) {
            assert_eq!(state_dir(&None, true).unwrap(), default);
        }
    }

    #[test]
    fn no_wait_is_a_flag_of_work_and_once_keeps_its_meaning() {
        match parse(&["work", "--once", "--no-wait"]).command {
            Command::Work(a) => assert!(a.once && a.no_wait),
            _ => panic!("not work"),
        }
        match parse(&["work", "--once"]).command {
            Command::Work(a) => assert!(a.once && !a.no_wait),
            _ => panic!("not work"),
        }
    }

    #[test]
    fn public_campaigns_are_asked_for_by_name() {
        let build = [
            "campaign",
            "build",
            "--name",
            "a",
            "--title",
            "A",
            "--targets",
            "a.csv",
            "--out",
            "a.json",
        ];
        let public = |args: &[&str]| match parse(args).command {
            Command::Campaign(CampaignCommand::Build(a)) => a.public,
            Command::Campaign(CampaignCommand::Upload(a)) => a.confirm_public,
            _ => panic!("not campaign build or upload"),
        };
        assert!(!public(&build));
        assert!(public(&[&build[..], &["--public"]].concat()));
        assert!(!public(&["campaign", "upload", "a.json"]));
        assert!(public(&[
            "campaign",
            "upload",
            "a.json",
            "--confirm-public"
        ]));
    }

    #[test]
    fn params_file_is_read_whole() {
        assert_eq!(load_params(None).unwrap(), Params::default());
        let dir = std::env::temp_dir().join(format!(
            "naturae-transits-params-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("params.json");
        let p = Params {
            edge_days: 0.1,
            ..Params::default()
        };
        std::fs::write(&path, serde_json::to_string_pretty(&p).unwrap()).unwrap();
        let read = load_params(Some(&path));
        // A partial file is refused.
        let partial = dir.join("partial.json");
        std::fs::write(&partial, r#"{"edge_days": 0.1}"#).unwrap();
        let refused = load_params(Some(&partial));
        let missing = load_params(Some(&dir.join("missing.json")));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(read.unwrap(), p);
        assert!(refused.is_err());
        assert!(missing.is_err());
    }
}
