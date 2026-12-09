//! Command-line front end for the transit-core engine.

mod fetch;
#[cfg(test)]
#[path = "../tests/support/http_stub.rs"]
mod http_stub;
mod mast;
mod run;
mod validate;

use std::path::{Path, PathBuf};

use anyhow::Context;
use clap::{Args, Parser, Subcommand};
use transit_core::Params;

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

fn main() -> anyhow::Result<()> {
    match Cli::parse().command {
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
