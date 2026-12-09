//! Analyze and dump commands.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use rayon::prelude::*;
use transit_core::analyze::{AnalyzeError, analyze};
use transit_core::{Params, Report, fits, prepare};

/// Reads the files and analyses them as one star.
fn analyze_paths(paths: &[PathBuf], p: &Params) -> Result<Report> {
    let mut contents = Vec::with_capacity(paths.len());
    for path in paths {
        contents.push(std::fs::read(path).with_context(|| format!("reading {}", path.display()))?);
    }
    let slices: Vec<&[u8]> = contents.iter().map(Vec::as_slice).collect();
    analyze(&slices, p).map_err(|e| match e {
        AnalyzeError::Fits { index, source } => match paths.get(index) {
            Some(path) => anyhow!("{}: {source}", path.display()),
            None => anyhow!("file {index}: {source}"),
        },
        other => anyhow!(other),
    })
}

fn pretty(report: &Report) -> Result<String> {
    Ok(serde_json::to_string_pretty(report)?)
}

/// `analyze <FILE>...`: one report for one star.
pub fn analyze_files(files: &[PathBuf], out: Option<&Path>, p: &Params) -> Result<()> {
    let report = analyze_paths(files, p)?;
    let json = pretty(&report)?;
    match out {
        Some(path) => std::fs::write(path, json + "\n")
            .with_context(|| format!("writing {}", path.display()))?,
        None => println!("{json}"),
    }
    eprintln!("digest: {}", report.digest());
    Ok(())
}

/// FITS files of one star directory, sorted by name.
fn fits_in(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = entry?.path();
        let is_fits = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("fits"));
        if path.is_file() && is_fits {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

/// `analyze --tic-dir`: one `<tic>.json` per star sub-directory.
pub fn analyze_tic_dir(dir: &Path, out_dir: &Path, jobs: Option<usize>, p: &Params) -> Result<()> {
    let mut stars: Vec<PathBuf> = Vec::new();
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = entry?.path();
        if path.is_dir() {
            stars.push(path);
        }
    }
    stars.sort();
    if stars.is_empty() {
        bail!("no star directories in {}", dir.display());
    }
    std::fs::create_dir_all(out_dir).with_context(|| format!("creating {}", out_dir.display()))?;

    let jobs =
        jobs.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get() / 2));
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(jobs.max(1))
        .build()?;
    let results: Vec<Result<String>> = pool.install(|| {
        stars
            .par_iter()
            .map(|star| {
                let files = fits_in(star)?;
                let report =
                    analyze_paths(&files, p).with_context(|| format!("star {}", star.display()))?;
                let path = out_dir.join(format!("{}.json", report.tic));
                std::fs::write(&path, pretty(&report)? + "\n")
                    .with_context(|| format!("writing {}", path.display()))?;
                Ok(format!("{} digest: {}", report.tic, report.digest()))
            })
            .collect()
    });

    let mut failures = 0usize;
    for r in results {
        match r {
            Ok(line) => eprintln!("{line}"),
            Err(e) => {
                failures += 1;
                eprintln!("error: {e:#}");
            }
        }
    }
    if failures > 0 {
        bail!("{failures} of {} stars failed", stars.len());
    }
    Ok(())
}

/// `dump <FILE> --csv out.csv`: cleaned curve as `time,flux,flux_err`.
pub fn dump(file: &Path, csv: &Path) -> Result<()> {
    let bytes = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let raw = fits::read_sector(&bytes).map_err(|e| anyhow!("{}: {e}", file.display()))?;
    let params = Params::default();
    let lc = prepare::clean_sector(&raw, &params).ok_or_else(|| {
        anyhow!(
            "{}: insufficient data (fewer than {} usable points after cleaning)",
            file.display(),
            params.min_points
        )
    })?;
    let mut out = String::from("time,flux,flux_err\n");
    for ((t, f), e) in lc.time.iter().zip(&lc.flux).zip(&lc.flux_err) {
        writeln!(out, "{t:?},{f:?},{e:?}")?;
    }
    std::fs::write(csv, out).with_context(|| format!("writing {}", csv.display()))?;
    Ok(())
}

/// `grid --baseline D`: the engine's trial periods, one per line.
pub fn grid(baseline_days: f64) {
    for period in transit_core::bls::period_grid(baseline_days, &Params::default()) {
        println!("{period:?}");
    }
}

/// `fetch --tic N --sectors 1,2 --dir D`: saves the 2-minute files into `D/<tic>/`.
pub fn fetch(tic: u64, sectors: &[u16], dir: &Path) -> Result<()> {
    crate::mast::check_task(tic, sectors)?;
    let star_dir = dir.join(tic.to_string());
    let mut failures = 0usize;
    for &sector in sectors {
        let result = crate::mast::find_light_curve(tic, sector).and_then(|key| match key {
            Some(key) => crate::mast::download(&key, tic, sector, &star_dir).map(Some),
            None => Ok(None),
        });
        match result {
            Ok(Some(path)) => eprintln!("sector {sector}: {}", path.display()),
            Ok(None) => eprintln!("sector {sector}: no 2-minute file"),
            Err(e) => {
                failures += 1;
                eprintln!("error: sector {sector}: {e:#}");
            }
        }
    }
    if failures > 0 {
        bail!("{failures} of {} sectors failed", sectors.len());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncated_file_error_names_the_path() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../transit-core/tests/fixtures/pimen_s0001_lc.fits");
        let bytes = std::fs::read(&fixture).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "naturae-transits-run-test-{}-truncated",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("truncated_lc.fits");
        std::fs::write(&path, &bytes[..5000]).unwrap();

        let result = analyze_paths(std::slice::from_ref(&path), &Params::default());
        std::fs::remove_dir_all(&dir).unwrap();

        let e = result.unwrap_err();
        let text = format!("{e:#}");
        assert!(text.contains(&path.display().to_string()), "{text}");
    }
}
