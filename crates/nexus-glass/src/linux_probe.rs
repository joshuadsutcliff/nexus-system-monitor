use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const CACHE_TTL: Duration = Duration::from_secs(1);
const MAX_CONFIG_BYTES: u64 = 256 * 1024;

static REDUCED_TRANSPARENCY_CACHE: OnceLock<Mutex<Option<(Instant, bool)>>> = OnceLock::new();

/// Queries Linux / XDG desktop reduced-transparency settings using bounded direct file reads
/// and optional environment overrides. Never spawns external commands and fails open to `false`.
pub(crate) fn os_prefers_reduced_transparency() -> bool {
    let now = Instant::now();
    let cache = REDUCED_TRANSPARENCY_CACHE.get_or_init(|| Mutex::new(None));
    {
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((checked_at, cached)) = *guard
            && now.saturating_duration_since(checked_at) < CACHE_TTL
        {
            return cached;
        }
    }
    let detected = probe_linux_reduced_transparency();
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some((now, detected));
    detected
}

fn probe_linux_reduced_transparency() -> bool {
    if let Ok(raw) = std::env::var("NEXUS_REDUCED_TRANSPARENCY")
        && let Some(val) = parse_env_bool(&raw)
    {
        return val;
    }

    let Some(config_dir) = xdg_config_dir() else {
        return false;
    };

    if let Some(kwinrc) = read_bounded_utf8(&config_dir.join("kwinrc"))
        && kwinrc_prefers_reduced_transparency(&kwinrc)
    {
        return true;
    }

    let xfwm4_path = config_dir
        .join("xfce4")
        .join("xfconf")
        .join("xfce-perchannel-xml")
        .join("xfwm4.xml");
    if let Some(xfwm4) = read_bounded_utf8(&xfwm4_path)
        && xfwm4_prefers_reduced_transparency(&xfwm4)
    {
        return true;
    }

    false
}

fn xdg_config_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg));
    }
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(|home| PathBuf::from(home).join(".config"))
}

fn read_bounded_utf8(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut buf = String::new();
    file.take(MAX_CONFIG_BYTES).read_to_string(&mut buf).ok()?;
    Some(buf)
}

/// Parses a boolean environment flag (`1`/`true`/`yes`/`on` vs `0`/`false`/`no`/`off`).
pub(crate) fn parse_env_bool(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Section-aware parser for KDE Plasma `kwinrc`.
///
/// Returns `true` when `[Plugins] blurEnabled=false` or `[Compositing] Enabled=false`.
/// Ignores `Enabled=false` inside unrelated sections to avoid false positives.
pub(crate) fn kwinrc_prefers_reduced_transparency(contents: &str) -> bool {
    let mut section = "";
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('[') {
            section = rest.strip_suffix(']').map_or("", str::trim);
            continue;
        }
        let Some((key, val)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();
        if section == "Plugins"
            && key.eq_ignore_ascii_case("blurEnabled")
            && parse_env_bool(val) == Some(false)
        {
            return true;
        }
        if section == "Compositing"
            && key.eq_ignore_ascii_case("Enabled")
            && parse_env_bool(val) == Some(false)
        {
            return true;
        }
    }
    false
}

/// Checks XFCE `xfwm4.xml` for `<property name="use_compositing" ... value="false"/>`.
pub(crate) fn xfwm4_prefers_reduced_transparency(contents: &str) -> bool {
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.contains("name=\"use_compositing\"")
            && (trimmed.contains("value=\"false\"") || trimmed.contains("value=\"0\""))
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_bool_parser_handles_truthy_falsy_and_invalid() {
        for raw in ["1", "true", "TRUE", " yes ", "On"] {
            assert_eq!(parse_env_bool(raw), Some(true), "{raw}");
        }
        for raw in ["0", "false", "FALSE", " no ", "Off"] {
            assert_eq!(parse_env_bool(raw), Some(false), "{raw}");
        }
        for raw in ["", "maybe", "2"] {
            assert_eq!(parse_env_bool(raw), None, "{raw}");
        }
    }

    #[test]
    fn kwinrc_parser_tracks_sections_without_false_positives() {
        let blur_off = "[Plugins]\nblurEnabled=false\n";
        assert!(kwinrc_prefers_reduced_transparency(blur_off));

        let compositing_off = "[Compositing]\nBackend=OpenGL\nEnabled=false\n";
        assert!(kwinrc_prefers_reduced_transparency(compositing_off));

        // Unrelated sections with Enabled=false must not trigger reduced transparency.
        let unrelated = "[NightColor]\nActive=false\n[TabBox]\nEnabled=false\n[Plugins]\nblurEnabled=true\n[Compositing]\nEnabled=true\n";
        assert!(!kwinrc_prefers_reduced_transparency(unrelated));

        assert!(!kwinrc_prefers_reduced_transparency(""));
    }

    #[test]
    fn xfwm4_parser_detects_disabled_compositing() {
        let disabled = r#"<channel name="xfwm4" version="1.0"><property name="general" type="empty"><property name="use_compositing" type="bool" value="false"/></property></channel>"#;
        assert!(xfwm4_prefers_reduced_transparency(disabled));

        let enabled = r#"<property name="use_compositing" type="bool" value="true"/>"#;
        assert!(!xfwm4_prefers_reduced_transparency(enabled));
    }

    #[test]
    fn linux_probe_smoke_does_not_panic() {
        let _ = os_prefers_reduced_transparency();
    }
}
