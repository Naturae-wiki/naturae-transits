//! Command-line front end for the transit-core engine.

mod mast;
mod run;
mod validate;

use clap::Parser;

/// Transit search for TESS light curves.
#[derive(Parser)]
#[command(version, about)]
struct Cli {}

fn main() {
    let _cli = Cli::parse();
}
