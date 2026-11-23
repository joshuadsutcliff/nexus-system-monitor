//! KDE Breeze colour-scheme roles (UX plan step 6, REA 4 to 10).
//!
//! The defaults are parsed from the published Breeze scheme files, embedded verbatim in
//! `theme/kde/`:
//! - <https://invent.kde.org/plasma/breeze/-/raw/master/colors/BreezeDark.colors>
//! - <https://invent.kde.org/plasma/breeze/-/raw/master/colors/BreezeLight.colors>
//!
//! (LGPL-2.0-or-later, KDE contributors; the SPDX header stays in each file.) No colour value
//! in this module is invented. The `KDE System Scheme` preset on Linux additionally reads
//! `~/.config/kdeglobals`, read-only, and only while that preset is active.

use std::collections::HashMap;
use std::path::PathBuf;

pub const BREEZE_DARK_SRC: &str = include_str!("kde/BreezeDark.colors");
pub const BREEZE_LIGHT_SRC: &str = include_str!("kde/BreezeLight.colors");

/// One `[Colors:*]` group: the roles KDE defines for a surface kind. Values are sRGB 0..=255.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoleSet {
    pub background_normal: [u8; 3],
    pub background_alternate: [u8; 3],
    pub foreground_normal: [u8; 3],
    pub foreground_inactive: [u8; 3],
    pub foreground_active: [u8; 3],
    pub foreground_link: [u8; 3],
    pub foreground_visited: [u8; 3],
    pub foreground_negative: [u8; 3],
    pub foreground_neutral: [u8; 3],
    pub foreground_positive: [u8; 3],
    pub decoration_focus: [u8; 3],
    pub decoration_hover: [u8; 3],
}

const ROLE_KEYS: [&str; 12] = [
    "BackgroundNormal",
    "BackgroundAlternate",
    "ForegroundNormal",
    "ForegroundInactive",
    "ForegroundActive",
    "ForegroundLink",
    "ForegroundVisited",
    "ForegroundNegative",
    "ForegroundNeutral",
    "ForegroundPositive",
    "DecorationFocus",
    "DecorationHover",
];

impl RoleSet {
    fn get_mut(&mut self, key: &str) -> Option<&mut [u8; 3]> {
        Some(match key {
            "BackgroundNormal" => &mut self.background_normal,
            "BackgroundAlternate" => &mut self.background_alternate,
            "ForegroundNormal" => &mut self.foreground_normal,
            "ForegroundInactive" => &mut self.foreground_inactive,
            "ForegroundActive" => &mut self.foreground_active,
            "ForegroundLink" => &mut self.foreground_link,
            "ForegroundVisited" => &mut self.foreground_visited,
            "ForegroundNegative" => &mut self.foreground_negative,
            "ForegroundNeutral" => &mut self.foreground_neutral,
            "ForegroundPositive" => &mut self.foreground_positive,
            "DecorationFocus" => &mut self.decoration_focus,
            "DecorationHover" => &mut self.decoration_hover,
            _ => return None,
        })
    }
}

/// The six `[Colors:*]` groups Nexus maps, as a whole scheme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KdeScheme {
    pub is_dark: bool,
    pub window: RoleSet,
    pub view: RoleSet,
    pub button: RoleSet,
    pub selection: RoleSet,
    pub tooltip: RoleSet,
    pub header: RoleSet,
}

type Groups = HashMap<String, HashMap<String, [u8; 3]>>;

/// Parses `r,g,b` (0..=255 each). Rejects anything else.
fn parse_rgb(raw: &str) -> Option<[u8; 3]> {
    let mut it = raw.split(',').map(|p| p.trim().parse::<u8>());
    let rgb = [it.next()?.ok()?, it.next()?.ok()?, it.next()?.ok()?];
    if it.next().is_some() {
        return None;
    }
    Some(rgb)
}

/// Lenient ini parse. Keeps only `[Colors:*]` groups and only `r,g,b` values.
/// Malformed lines and unknown groups are skipped, never an error.
fn parse_groups(text: &str) -> Groups {
    let mut groups: Groups = HashMap::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            // `[Colors:Header][Inactive]` is a sub-group; only the plain group maps.
            current = match rest.strip_suffix(']') {
                Some(name) if name.starts_with("Colors:") && !name.contains("][") => {
                    Some(name.to_owned())
                }
                _ => None,
            };
            continue;
        }
        if let (Some(group), Some((k, v))) = (&current, line.split_once('='))
            && let Some(rgb) = parse_rgb(v)
        {
            groups
                .entry(group.clone())
                .or_default()
                .insert(k.trim().to_owned(), rgb);
        }
    }
    groups
}

fn role_set(groups: &Groups, name: &str, base: &RoleSet) -> RoleSet {
    let mut out = *base;
    if let Some(g) = groups.get(&format!("Colors:{name}")) {
        for key in ROLE_KEYS {
            if let (Some(v), Some(slot)) = (g.get(key), out.get_mut(key)) {
                *slot = *v;
            }
        }
    }
    out
}

fn luminance(rgb: [u8; 3]) -> f32 {
    (0.299 * f32::from(rgb[0]) + 0.587 * f32::from(rgb[1]) + 0.114 * f32::from(rgb[2])) / 255.0
}

impl KdeScheme {
    /// Parses `text`; every group or key it lacks comes from `base`.
    pub fn parse_with_base(text: &str, base: &KdeScheme) -> KdeScheme {
        let g = parse_groups(text);
        let window = role_set(&g, "Window", &base.window);
        KdeScheme {
            is_dark: luminance(window.background_normal) < 0.5,
            window,
            view: role_set(&g, "View", &base.view),
            button: role_set(&g, "Button", &base.button),
            selection: role_set(&g, "Selection", &base.selection),
            tooltip: role_set(&g, "Tooltip", &base.tooltip),
            header: role_set(&g, "Header", &base.header),
        }
    }

    /// Published Breeze Dark.
    pub fn breeze_dark() -> KdeScheme {
        Self::parse_embedded(BREEZE_DARK_SRC)
    }

    /// Published Breeze Light.
    pub fn breeze_light() -> KdeScheme {
        Self::parse_embedded(BREEZE_LIGHT_SRC)
    }

    fn parse_embedded(src: &str) -> KdeScheme {
        // Bootstrap base: all-zero roles, overwritten by the embedded file's own groups.
        let zero = RoleSet {
            background_normal: [0; 3],
            background_alternate: [0; 3],
            foreground_normal: [0; 3],
            foreground_inactive: [0; 3],
            foreground_active: [0; 3],
            foreground_link: [0; 3],
            foreground_visited: [0; 3],
            foreground_negative: [0; 3],
            foreground_neutral: [0; 3],
            foreground_positive: [0; 3],
            decoration_focus: [0; 3],
            decoration_hover: [0; 3],
        };
        let base = KdeScheme {
            is_dark: true,
            window: zero,
            view: zero,
            button: zero,
            selection: zero,
            tooltip: zero,
            header: zero,
        };
        Self::parse_with_base(src, &base)
    }

    /// Parses a user `kdeglobals`. Falls back to the Breeze variant that matches the
    /// darkness of the file's own Window colour (Breeze Dark when that is unreadable).
    pub fn from_kdeglobals_str(text: &str) -> KdeScheme {
        let dark = Self::breeze_dark();
        let light = Self::breeze_light();
        let probe = Self::parse_with_base(text, &dark);
        let base = if probe.is_dark { dark } else { light };
        Self::parse_with_base(text, &base)
    }

    /// Mix of the window background and foreground (KDE derives separators the same way).
    /// `amount` 0.0 is the background, 1.0 the foreground.
    pub fn separator(&self, amount: f32) -> [u8; 3] {
        mix(
            self.window.background_normal,
            self.window.foreground_normal,
            amount,
        )
    }
}

pub fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let f = |i: usize| (f32::from(a[i]) * (1.0 - t) + f32::from(b[i]) * t).round() as u8;
    [f(0), f(1), f(2)]
}

/// `~/.config/kdeglobals` (honours `XDG_CONFIG_HOME`). Linux only.
#[cfg(target_os = "linux")]
fn kdeglobals_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("kdeglobals"))
}

#[cfg(not(target_os = "linux"))]
fn kdeglobals_path() -> Option<PathBuf> {
    None
}

/// Reads the user's active scheme. `None` on non-Linux, a missing file or any read error.
/// Call only while the `KDE System Scheme` preset is selected.
pub fn load_user_scheme() -> Option<KdeScheme> {
    let text = std::fs::read_to_string(kdeglobals_path()?).ok()?;
    Some(KdeScheme::from_kdeglobals_str(&text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breeze_dark_matches_published_values() {
        let s = KdeScheme::breeze_dark();
        assert!(s.is_dark);
        assert_eq!(s.window.background_normal, [32, 35, 38]);
        assert_eq!(s.view.background_normal, [20, 22, 24]);
        assert_eq!(s.view.background_alternate, [29, 31, 34]);
        assert_eq!(s.button.background_normal, [41, 44, 48]);
        assert_eq!(s.selection.background_normal, [61, 174, 233]);
        assert_eq!(s.tooltip.background_normal, [41, 44, 48]);
        assert_eq!(s.window.foreground_negative, [218, 68, 83]);
        assert_eq!(s.window.foreground_neutral, [246, 116, 0]);
        assert_eq!(s.window.foreground_positive, [39, 174, 96]);
        assert_eq!(s.window.foreground_link, [29, 153, 243]);
        assert_eq!(s.window.decoration_focus, [61, 174, 233]);
        assert_eq!(s.header.background_normal, [41, 44, 48]);
    }

    #[test]
    fn breeze_light_matches_published_values() {
        let s = KdeScheme::breeze_light();
        assert!(!s.is_dark);
        assert_eq!(s.window.background_normal, [239, 240, 241]);
        assert_eq!(s.window.background_alternate, [227, 229, 231]);
        assert_eq!(s.view.background_normal, [255, 255, 255]);
        assert_eq!(s.view.background_alternate, [247, 247, 247]);
        assert_eq!(s.window.foreground_normal, [35, 38, 41]);
        assert_eq!(s.window.foreground_inactive, [112, 125, 138]);
    }

    #[test]
    fn kdeglobals_valid_scheme_overrides_roles() {
        let text = "[Colors:Window]\nBackgroundNormal=10,20,30\nForegroundNormal=200,201,202\n\
                    [Colors:Selection]\nBackgroundNormal=1,2,3\n";
        let s = KdeScheme::from_kdeglobals_str(text);
        assert_eq!(s.window.background_normal, [10, 20, 30]);
        assert_eq!(s.window.foreground_normal, [200, 201, 202]);
        assert_eq!(s.selection.background_normal, [1, 2, 3]);
        assert!(s.is_dark);
        // Keys the file lacks come from Breeze Dark.
        assert_eq!(s.window.foreground_negative, [218, 68, 83]);
        assert_eq!(s.view, KdeScheme::breeze_dark().view);
    }

    #[test]
    fn kdeglobals_missing_group_falls_back_to_breeze() {
        let text = "[General]\nColorScheme=Foo\n[Colors:Window]\nBackgroundNormal=250,250,250\n";
        let s = KdeScheme::from_kdeglobals_str(text);
        assert!(!s.is_dark);
        // A light Window picks the Breeze Light base for everything else.
        assert_eq!(s.view, KdeScheme::breeze_light().view);
        assert_eq!(s.window.background_normal, [250, 250, 250]);
    }

    #[test]
    fn kdeglobals_malformed_is_ignored_not_fatal() {
        let text = "garbage\n[Colors:Window\nBackgroundNormal=1,2\n[Colors:View]\n\
                    BackgroundNormal=300,0,0\nBackgroundAlternate=1,2,3,4\n=\n\u{0}\u{1}\n";
        let s = KdeScheme::from_kdeglobals_str(text);
        assert_eq!(s, KdeScheme::breeze_dark());
        assert_eq!(KdeScheme::from_kdeglobals_str(""), KdeScheme::breeze_dark());
    }

    #[test]
    fn header_sub_group_does_not_override_header() {
        let text = "[Colors:Header][Inactive]\nBackgroundNormal=9,9,9\n";
        let s = KdeScheme::from_kdeglobals_str(text);
        assert_eq!(s.header, KdeScheme::breeze_dark().header);
    }

    #[test]
    fn separator_mixes_window_roles() {
        let s = KdeScheme::breeze_dark();
        assert_eq!(s.separator(0.0), s.window.background_normal);
        assert_eq!(s.separator(1.0), s.window.foreground_normal);
    }
}
