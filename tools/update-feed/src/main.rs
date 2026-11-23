use std::path::PathBuf;

use clap::Parser;
use update_feed::{ASSET_MAP, Config, build_feed, parse_exclude_keys, read_notes};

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
    /// File of feed keys (one per line, `#` comments) to omit from latest.json.
    #[arg(long)]
    exclude_keys_file: Option<PathBuf>,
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
    let exclude_keys = match &a.exclude_keys_file {
        Some(p) => match std::fs::read_to_string(p) {
            Ok(t) => parse_exclude_keys(&t),
            Err(e) => {
                eprintln!("error: cannot read exclude-keys file: {e}");
                std::process::exit(1);
            }
        },
        None => Vec::new(),
    };
    for k in &exclude_keys {
        if !ASSET_MAP.iter().any(|(key, _)| key == k) {
            eprintln!("error: unknown key in exclude-keys file: {k}");
            std::process::exit(1);
        }
    }
    let cfg = Config {
        assets_dir: a.assets_dir,
        version: a.version,
        notes,
        base_url: a.base_url,
        secret_key_file: a.secret_key_file,
        out_dir: a.out_dir,
        exclude_keys,
    };
    match build_feed(&cfg) {
        Ok(n) => println!("signed {n} assets, wrote latest.json"),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}
