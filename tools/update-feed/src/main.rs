use std::path::PathBuf;

use clap::Parser;
use update_feed::{Config, build_feed, read_notes};

#[derive(Parser)]
#[command(about = "Build and sign the Nexus update feed")]
struct Args {
    #[arg(long)]
    assets_dir: PathBuf,
    #[arg(long)]
    version: String,
    #[arg(long)]
    notes_file: PathBuf,
    #[arg(long)]
    base_url: String,
    #[arg(long)]
    secret_key_file: PathBuf,
    #[arg(long)]
    out_dir: PathBuf,
}

fn main() {
    let a = Args::parse();
    let notes = match read_notes(&a.notes_file) {
        Ok(n) => n,
        Err(e) => {
            eprintln!("error: cannot read notes file: {e}");
            std::process::exit(1);
        }
    };
    let cfg = Config {
        assets_dir: a.assets_dir,
        version: a.version,
        notes,
        base_url: a.base_url,
        secret_key_file: a.secret_key_file,
        out_dir: a.out_dir,
    };
    match build_feed(&cfg) {
        Ok(n) => println!("signed {n} assets, wrote latest.json"),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}
