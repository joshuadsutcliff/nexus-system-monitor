//! Builds the signed update feed from a directory of release assets.

use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

/// Mirrors `nexus_update::feed::Asset`.
#[derive(Serialize)]
pub struct Asset {
    pub url: String,
    pub size: u64,
    pub minisig: String,
}

/// Mirrors `nexus_update::feed::Feed`.
#[derive(Serialize)]
pub struct Feed {
    pub version: String,
    pub pub_date: String,
    pub notes: String,
    pub assets: BTreeMap<String, Asset>,
}

pub struct Config {
    pub assets_dir: PathBuf,
    pub version: String,
    pub notes: String,
    pub base_url: String,
    pub secret_key_file: PathBuf,
    pub out_dir: PathBuf,
    /// Feed keys to leave out of `latest.json` (the assets stay on the release).
    pub exclude_keys: Vec<String>,
}

/// (feed key, file name template with `{v}` for the version)
pub const ASSET_MAP: &[(&str, &str)] = &[
    (
        "windows-x86_64-installer",
        "NexusMonitor-Windows-Installer-{v}.exe",
    ),
    (
        "windows-aarch64-installer",
        "NexusMonitor-Windows-ARM-Installer-{v}.exe",
    ),
    (
        "windows-x86_64-portable2",
        "NexusMonitor-Windows-Portable-{v}.zip",
    ),
    (
        "windows-aarch64-portable2",
        "NexusMonitor-Windows-ARM-Portable-{v}.zip",
    ),
    (
        "macos-aarch64-app",
        "NexusMonitor-MacOS-arm64-Portable-{v}.tar.gz",
    ),
    (
        "macos-x86_64-app",
        "NexusMonitor-MacOS-Intel-Portable-{v}.tar.gz",
    ),
    ("linux-x86_64-appimage", "NexusMonitor-Linux-{v}.AppImage"),
    (
        "linux-x86_64-portable2",
        "NexusMonitor-Linux-Portable-{v}.tar.gz",
    ),
    (
        "linux-aarch64-portable2",
        "NexusMonitor-Linux-ARM-Portable-{v}.tar.gz",
    ),
];

fn sign(sk: &minisign::SecretKey, data: &[u8]) -> Result<String, Box<dyn std::error::Error>> {
    let sig = minisign::sign(
        None,
        sk,
        Cursor::new(data),
        Some("nexus update"),
        Some("nexus update"),
    )?;
    Ok(sig.into_string())
}

/// UTC RFC3339 timestamp (seconds precision) for a Unix time.
pub fn rfc3339(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Sign every mapped asset, write `.minisig` files, `latest.json` and
/// `latest.json.minisig` into `cfg.out_dir`. Returns the number of assets.
pub fn build_feed(cfg: &Config) -> Result<usize, Box<dyn std::error::Error>> {
    let sk = minisign::SecretKey::from_unencrypted_box(
        fs::read_to_string(&cfg.secret_key_file)?.into(),
    )?;
    fs::create_dir_all(&cfg.out_dir)?;
    let base = cfg.base_url.trim_end_matches('/');
    let mut assets = BTreeMap::new();
    for (key, tmpl) in ASSET_MAP {
        if cfg.exclude_keys.iter().any(|k| k == key) {
            eprintln!("note: feed key {key} excluded by --exclude-keys-file");
            continue;
        }
        let name = tmpl.replace("{v}", &cfg.version);
        let path = cfg.assets_dir.join(&name);
        if !path.is_file() {
            eprintln!("warning: asset {name} not found, skipping {key}");
            continue;
        }
        let data = fs::read(&path)?;
        let sig = sign(&sk, &data)?;
        fs::write(cfg.out_dir.join(format!("{name}.minisig")), &sig)?;
        assets.insert(
            (*key).to_string(),
            Asset {
                url: format!("{base}/{name}"),
                size: data.len() as u64,
                minisig: sig,
            },
        );
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let feed = Feed {
        version: cfg.version.clone(),
        pub_date: rfc3339(now),
        notes: cfg.notes.clone(),
        assets,
    };
    let count = feed.assets.len();
    let json = serde_json::to_vec_pretty(&feed)?;
    fs::write(cfg.out_dir.join("latest.json"), &json)?;
    fs::write(cfg.out_dir.join("latest.json.minisig"), sign(&sk, &json)?)?;
    Ok(count)
}

/// Parse an exclude-keys file: one feed key per line, `#` starts a comment.
pub fn parse_exclude_keys(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn read_notes(path: &Path) -> std::io::Result<String> {
    fs::read_to_string(path)
}
