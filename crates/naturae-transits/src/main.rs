//! Command-line front end for the transit-core engine.

mod mast;
mod run;
mod validate;

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

/// Transit search for TESS light curves.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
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
}

#[derive(Args)]
struct ValidateArgs {
    #[command(subcommand)]
    kind: ValidateKind,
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
    /// The first 20 analysed stars with no periodic signal and no dip, in
    /// the format of `inject --targets`.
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
}

#[derive(Args)]
struct DumpArgs {
    /// SPOC light-curve file.
    file: PathBuf,
    /// Output CSV path.
    #[arg(long)]
    csv: PathBuf,
}

fn main() -> anyhow::Result<()> {
    match Cli::parse().command {
        Command::Analyze(a) => match a.tic_dir {
            Some(dir) => run::analyze_tic_dir(&dir, &a.out_dir, a.jobs),
            None => run::analyze_files(&a.files, a.out.as_deref()),
        },
        Command::Dump(d) => run::dump(&d.file, &d.csv),
        Command::Fetch(f) => run::fetch(f.tic, &f.sectors, &f.dir),
        Command::Validate(v) => match v.kind {
            ValidateKind::Planets(r) => validate::planets(&r.targets, &r.dir, &r.out, r.jobs),
            ValidateKind::Binaries(r) => validate::binaries(&r.targets, &r.dir, &r.out, r.jobs),
            ValidateKind::Field(f) => validate::field(
                f.sector,
                f.count,
                &f.dir,
                &f.out,
                &f.targets_out,
                &f.quiet_out,
                f.jobs,
            ),
            ValidateKind::Quiet(q) => validate::quiet(&q.dir, &q.out, &q.candidates, q.jobs),
            ValidateKind::Inject(i) => validate::inject(
                &i.targets,
                &i.dir,
                i.seed,
                &i.out,
                i.selection.as_deref(),
                i.jobs,
            ),
        },
        Command::Grid(g) => {
            run::grid(g.baseline);
            Ok(())
        }
    }
}
