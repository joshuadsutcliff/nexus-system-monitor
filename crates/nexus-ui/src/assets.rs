use nexus_core::{PopoutSkin, SkinValidationError, validate_skin_image_bytes};
use std::fs;
use std::path::{Path, PathBuf};

/// Compile-time embedded `Michroma-Regular.ttf` (SIL OFL 1.1) inside `crates/nexus-ui/assets/fonts/`.
pub const UI_FONT_MICHROMA_REGULAR_TTF: &[u8] =
    include_bytes!("../assets/fonts/Michroma-Regular.ttf");

/// Compile-time embedded `Silkscreen-Regular.ttf` (SIL OFL 1.1) dot-matrix / pixel display font
/// inside `crates/nexus-ui/assets/fonts/` (replaces non-commercial `LED Dot-Matrix.ttf`).
pub const UI_FONT_SILKSCREEN_REGULAR_TTF: &[u8] =
    include_bytes!("../assets/fonts/Silkscreen-Regular.ttf");

/// Backward-compatible alias for the bundled dot-matrix / retro display font bytes.
pub const UI_FONT_LED_DOT_MATRIX_TTF: &[u8] = UI_FONT_SILKSCREEN_REGULAR_TTF;

/// Compile-time embedded `Inter-Regular.ttf` (SIL OFL 1.1) for primary UI copy.
pub const UI_FONT_INTER_REGULAR_TTF: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");

/// Compile-time embedded `Inter-Medium.ttf` (SIL OFL 1.1) for labels, nav items, and badges.
pub const UI_FONT_INTER_MEDIUM_TTF: &[u8] = include_bytes!("../assets/fonts/Inter-Medium.ttf");

/// Compile-time embedded `Inter-SemiBold.ttf` (SIL OFL 1.1) for headings and KPI values.
pub const UI_FONT_INTER_SEMIBOLD_TTF: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");

/// Compile-time embedded `JetBrainsMono-Regular.ttf` (SIL OFL 1.1) for telemetry readouts and tables.
pub const UI_FONT_JETBRAINS_MONO_REGULAR_TTF: &[u8] =
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");

/// `FontDefinitions` key of the bundled JetBrains Mono face.
pub const BUNDLED_MONO_FONT_KEY: &str = "JetBrains Mono";

/// `FontDefinitions` key of the optional system monospace face (fallback only).
pub const SYSTEM_MONO_FONT_KEY: &str = "ui-mono-system";

/// Resolved primary UI font set.
/// Prefers the native OS UI typeface (SF Pro on macOS, Segoe UI Variable / Segoe UI on Windows)
/// with bundled Inter as a fallback. Monospace is always the bundled JetBrains Mono; a
/// system monospace face (Cascadia Mono on Windows) is kept only as a glyph fallback.
pub struct UiFontBundle {
    pub regular: Vec<u8>,
    pub medium: Vec<u8>,
    pub semibold: Vec<u8>,
    /// Bundled JetBrains Mono, on every platform.
    pub mono: Vec<u8>,
    /// Optional system monospace face, ordered after `mono`.
    pub system_mono: Option<Vec<u8>>,
}

/// Monospace family order: bundled JetBrains Mono first, then the system monospace face
/// (when loaded), then the existing egui fallbacks. Duplicates are removed.
pub fn monospace_family_order(has_system_mono: bool, existing: &[String]) -> Vec<String> {
    let mut out = vec![BUNDLED_MONO_FONT_KEY.to_owned()];
    if has_system_mono {
        out.push(SYSTEM_MONO_FONT_KEY.to_owned());
    }
    for name in existing {
        if !out.contains(name) {
            out.push(name.clone());
        }
    }
    out
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn read_nonempty_font(path: &str) -> Option<Vec<u8>> {
    let bytes = fs::read(path).ok()?;
    if bytes.is_empty() { None } else { Some(bytes) }
}

/// Loads native OS UI fonts when available, falling back to bundled Inter and JetBrains Mono.
pub fn load_ui_font_bundle() -> UiFontBundle {
    #[cfg(target_os = "macos")]
    {
        let regular = read_nonempty_font("/System/Library/Fonts/SFNS.ttf")
            .unwrap_or_else(|| UI_FONT_INTER_REGULAR_TTF.to_vec());
        UiFontBundle {
            regular,
            medium: UI_FONT_INTER_MEDIUM_TTF.to_vec(),
            semibold: UI_FONT_INTER_SEMIBOLD_TTF.to_vec(),
            mono: UI_FONT_JETBRAINS_MONO_REGULAR_TTF.to_vec(),
            system_mono: None,
        }
    }
    #[cfg(target_os = "windows")]
    {
        let regular = read_nonempty_font(r"C:\Windows\Fonts\SegUIVar.ttf")
            .or_else(|| read_nonempty_font(r"C:\Windows\Fonts\segoeui.ttf"))
            .unwrap_or_else(|| UI_FONT_INTER_REGULAR_TTF.to_vec());
        let semibold = read_nonempty_font(r"C:\Windows\Fonts\seguisb.ttf")
            .unwrap_or_else(|| UI_FONT_INTER_SEMIBOLD_TTF.to_vec());
        let medium = read_nonempty_font(r"C:\Windows\Fonts\seguisb.ttf")
            .unwrap_or_else(|| UI_FONT_INTER_MEDIUM_TTF.to_vec());
        UiFontBundle {
            regular,
            medium,
            semibold,
            mono: UI_FONT_JETBRAINS_MONO_REGULAR_TTF.to_vec(),
            system_mono: read_nonempty_font(r"C:\Windows\Fonts\CascadiaMono.ttf"),
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        UiFontBundle {
            regular: UI_FONT_INTER_REGULAR_TTF.to_vec(),
            medium: UI_FONT_INTER_MEDIUM_TTF.to_vec(),
            semibold: UI_FONT_INTER_SEMIBOLD_TTF.to_vec(),
            mono: UI_FONT_JETBRAINS_MONO_REGULAR_TTF.to_vec(),
            system_mono: None,
        }
    }
}

/// Compile-time embedded `AppIcon.png` inside `crates/nexus-ui/assets/`.
pub const UI_APP_ICON_PNG: &[u8] = include_bytes!("../assets/AppIcon.png");

/// Compile-time embedded `.nexusskin` v1 JSON definitions inside `crates/nexus-ui/assets/skins/`.
pub const UI_SKIN_CONSOLE_JSON: &str = include_str!("../assets/skins/Console.nexusskin");
pub const UI_SKIN_TRACES_JSON: &str = include_str!("../assets/skins/Traces.nexusskin");
pub const UI_SKIN_WINAMP_JSON: &str = include_str!("../assets/skins/Winamp.nexusskin");
pub const UI_SKIN_WMP_JSON: &str = include_str!("../assets/skins/Windows Media Player.nexusskin");
pub const UI_SKIN_WINTASKMAN_JSON: &str =
    include_str!("../assets/skins/Windows Task Manager.nexusskin/skin.json");
pub const UI_SKIN_WINTASKMAN_LOGO_PNG: &[u8] =
    include_bytes!("../assets/skins/Windows Task Manager.nexusskin/taskman.png");

/// Resolves the macOS `.app` bundle `Contents/Resources` directory relative to `std::env::current_exe()`
/// when running inside `Nexus System Monitor.app/Contents/MacOS/nexus-monitor`.
pub fn resolve_bundle_resources_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let macos_dir = exe.parent()?;
    if macos_dir.file_name().and_then(|n| n.to_str()) != Some("MacOS") {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    let resources_dir = contents_dir.join("Resources");
    if resources_dir.is_dir() {
        Some(resources_dir)
    } else {
        None
    }
}

/// Loads `(michroma_ttf, silkscreen_ttf)` from the `.app` bundle `Contents/Resources/` if available,
/// falling back to the compile-time bytes embedded directly in `crates/nexus-ui/assets/fonts/`.
pub fn load_standalone_fonts(override_resources_dir: Option<&Path>) -> (Vec<u8>, Vec<u8>) {
    let res_dir = override_resources_dir
        .map(Path::to_path_buf)
        .or_else(resolve_bundle_resources_dir);

    if let Some(dir) = res_dir {
        let michroma_path = dir.join("Michroma-Regular.ttf");
        let display_path = dir.join("Silkscreen-Regular.ttf");
        if let (Ok(m), Ok(l)) = (fs::read(&michroma_path), fs::read(&display_path))
            && !m.is_empty()
            && !l.is_empty()
        {
            return (m, l);
        }
    }
    (
        UI_FONT_MICHROMA_REGULAR_TTF.to_vec(),
        UI_FONT_SILKSCREEN_REGULAR_TTF.to_vec(),
    )
}

/// Loads and validates all 5 `.nexusskin` definitions from `Contents/Resources/Skins/` if running inside
/// a packaged `.app` bundle, falling back to the compile-time assets in `crates/nexus-ui/assets/skins/`.
pub fn load_standalone_skins(
    override_resources_dir: Option<&Path>,
) -> Result<Vec<PopoutSkin>, SkinValidationError> {
    let res_dir = override_resources_dir
        .map(Path::to_path_buf)
        .or_else(resolve_bundle_resources_dir);

    if let Some(dir) = res_dir {
        let skins_dir = dir.join("Skins");
        if skins_dir.is_dir() {
            let candidates = [
                skins_dir.join("Console.nexusskin"),
                skins_dir.join("Traces.nexusskin"),
                skins_dir.join("Winamp.nexusskin"),
                skins_dir.join("Windows Media Player.nexusskin"),
                skins_dir.join("Windows Task Manager.nexusskin"),
            ];
            if candidates.iter().all(|p| p.exists()) {
                let mut loaded = Vec::with_capacity(5);
                for path in &candidates {
                    loaded.push(PopoutSkin::load_from_path(path)?);
                }
                return Ok(loaded);
            }
        }
    }

    validate_skin_image_bytes(UI_SKIN_WINTASKMAN_LOGO_PNG.len())?;
    let raw_skins = [
        UI_SKIN_CONSOLE_JSON,
        UI_SKIN_TRACES_JSON,
        UI_SKIN_WINAMP_JSON,
        UI_SKIN_WMP_JSON,
        UI_SKIN_WINTASKMAN_JSON,
    ];
    raw_skins
        .into_iter()
        .map(PopoutSkin::parse_and_validate)
        .collect()
}

#[cfg(test)]
mod font_order_tests {
    use super::*;

    #[test]
    fn bundled_jetbrains_mono_is_first_monospace() {
        let existing = vec!["Hack".to_owned(), "Ubuntu-Light".to_owned()];
        let order = monospace_family_order(true, &existing);
        assert_eq!(order[0], BUNDLED_MONO_FONT_KEY);
        assert_eq!(order[1], SYSTEM_MONO_FONT_KEY);
        assert_eq!(&order[2..], existing.as_slice());
        let order = monospace_family_order(false, &existing);
        assert_eq!(order[0], BUNDLED_MONO_FONT_KEY);
        assert_eq!(&order[1..], existing.as_slice());
    }

    #[test]
    fn bundle_mono_is_jetbrains_on_every_platform() {
        let bundle = load_ui_font_bundle();
        assert_eq!(bundle.mono.as_slice(), UI_FONT_JETBRAINS_MONO_REGULAR_TTF);
    }

    #[test]
    fn every_bundled_font_has_a_non_empty_license_file() {
        let fonts_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts");
        let mut audited = 0usize;
        for entry in fs::read_dir(&fonts_dir).expect("read assets/fonts") {
            let path = entry.expect("dir entry").path();
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            if !ext.eq_ignore_ascii_case("ttf") && !ext.eq_ignore_ascii_case("otf") {
                continue;
            }
            audited += 1;
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .expect("font file stem");
            let family = stem.split('-').next().unwrap_or(stem);
            let candidates = [
                fonts_dir.join(format!("OFL-{family}.txt")),
                fonts_dir.join(format!("LICENSE-{family}.txt")),
                fonts_dir.join(format!("{stem}.LICENSE.txt")),
            ];
            let found = candidates.iter().find(|p| p.is_file()).unwrap_or_else(|| {
                panic!(
                    "font '{}' is missing a bundled SPDX license file (checked: {:?})",
                    path.display(),
                    candidates
                )
            });
            let text = fs::read_to_string(found).expect("read license text");
            assert!(
                !text.trim().is_empty(),
                "license file '{}' must be non-empty",
                found.display()
            );
            assert!(
                text.contains("SIL OPEN FONT LICENSE")
                    || text.contains("Apache License")
                    || text.contains("MIT License"),
                "license file '{}' must contain a recognized permissive font license",
                found.display()
            );
        }
        assert!(
            audited >= 6,
            "expected at least 6 bundled font files to be audited, found {audited}"
        );
    }
}
