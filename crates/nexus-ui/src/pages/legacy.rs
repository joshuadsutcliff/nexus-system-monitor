//! Read-only reader for the legacy dashboard layout (Edit Page spec, PR 9 legacy removal).
//!
//! Before the page store, the Dashboard tiles lived in `preferences.json` as
//! `workspaceProfile.page.tiles[]` (or in the fallback `workspace_profile.json`). The runtime
//! types for that layout are gone. These structs only parse the old JSON so the first start
//! of a user who upgrades from an old version can still migrate the layout into `pages/`
//! ([`super::migrate`]). Nothing writes this shape any more: a downgrade after this release
//! shows the old default layout (spec, risk 5).
//!
//! Serde ignores keys these structs do not name (`row_span`, the profile `id` and `name`), so
//! every file the old versions wrote still parses.

use crate::faces::{FaceKind, SensorPath, TileFaceConfig};
use compact_str::CompactString;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

fn default_span() -> u8 {
    1
}

/// One legacy tile (the old `DashboardTile` JSON shape).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LegacyTile {
    pub id: CompactString,
    pub title: CompactString,
    pub face: FaceKind,
    pub sensors: Vec<SensorPath>,
    /// `>= 2` takes a full row (migration step 4).
    #[serde(default = "default_span")]
    pub col_span: u8,
    #[serde(default)]
    pub config: TileFaceConfig,
}

/// The legacy page (the old `PageEngine` JSON shape): a flat tile list.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LegacyPage {
    pub tiles: Vec<LegacyTile>,
}

/// The legacy `workspaceProfile` object. Only `page` is read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LegacyWorkspace {
    pub page: LegacyPage,
}

impl LegacyWorkspace {
    /// Reads the fallback `workspace_profile.json`.
    pub fn load_from(path: &Path) -> std::io::Result<Self> {
        let raw = fs::read_to_string(path)?;
        serde_json::from_str(&raw)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
}

fn tile(
    id: &'static str,
    title: CompactString,
    face: FaceKind,
    sensors: Vec<SensorPath>,
) -> LegacyTile {
    LegacyTile {
        id: CompactString::const_new(id),
        title,
        face,
        sensors,
        col_span: 1,
        config: TileFaceConfig::default(),
    }
}

impl LegacyPage {
    /// The layout every old version started with. A user with no saved legacy layout
    /// migrates this, and the built-in Dashboard template appends its Pro rows from it.
    pub fn default_summary() -> Self {
        let clusters = if nexus_core::HostPlatform::current().is_macos() {
            "Apple Silicon Clusters"
        } else {
            "Processor & GPU Clusters"
        };
        Self {
            tiles: vec![
                tile(
                    "tile.cpu",
                    CompactString::const_new("CPU Load"),
                    FaceKind::VfdSegmentedMeter,
                    vec![SensorPath::new("cpu", "total", "utilization")],
                ),
                tile(
                    "tile.cpu_history",
                    CompactString::const_new("CPU History"),
                    FaceKind::CompressedHistoryGraph,
                    vec![SensorPath::new("cpu", "total", "utilization")],
                ),
                tile(
                    "tile.soc_clusters",
                    CompactString::const_new(clusters),
                    FaceKind::ProcessorClusterGrid,
                    vec![
                        SensorPath::new("soc", "p_cluster", "residency"),
                        SensorPath::new("soc", "e_cluster", "residency"),
                    ],
                ),
                tile(
                    "tile.memory_bar",
                    CompactString::const_new("Memory Composition"),
                    FaceKind::HorizontalCompositionBar,
                    vec![
                        SensorPath::new("memory", "system", "used_percent"),
                        SensorPath::new("memory", "system", "pressure"),
                    ],
                ),
                tile(
                    "tile.soc_power",
                    CompactString::const_new("SoC Package Watts"),
                    FaceKind::KpiTextReadout,
                    vec![SensorPath::new("soc", "package", "watts")],
                ),
                tile(
                    "tile.disk_ocean",
                    CompactString::const_new("Disk Space Ocean"),
                    FaceKind::DiskOceanMetaballs,
                    vec![SensorPath::new("disk", "root", "categories")],
                ),
            ],
        }
    }
}

/// The legacy layout the first start migrates: the `workspaceProfile` from preferences, else
/// the fallback `workspace_profile.json`, else the default layout. Once `pages/` exists the
/// page store ignores it.
pub fn startup_legacy_page(from_prefs: Option<LegacyWorkspace>, profile_path: &Path) -> LegacyPage {
    if let Some(wp) = from_prefs {
        return wp.page;
    }
    LegacyWorkspace::load_from(profile_path)
        .map(|wp| wp.page)
        .unwrap_or_else(|_| LegacyPage::default_summary())
}

/// The legacy layout to keep in `preferences.json` after startup. It is held (written back on
/// every save) until `pages/` is confirmed on disk: the migration wrote the dashboard page and
/// index, or `pages/` was already migrated. A failed or skipped write (read-only folder, disk
/// full, screenshot or test run) keeps it, so the next start can still migrate the user's
/// layout instead of the default one. Once `pages/` exists the next save drops the field.
pub fn legacy_to_hold(
    from_prefs: Option<LegacyWorkspace>,
    startup: &super::store::Startup,
) -> Option<LegacyWorkspace> {
    use super::store::StartupKind;
    match startup.kind {
        StartupKind::Migrated if !startup.wrote => from_prefs,
        _ => None,
    }
}
