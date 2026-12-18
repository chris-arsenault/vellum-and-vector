use clap::Parser;

use arch::cli::{Cli, run};

fn main() {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            eprintln!("arch: {err:#}");
            std::process::exit(2);
        }
    }
}
