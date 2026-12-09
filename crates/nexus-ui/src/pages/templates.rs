//! Built-in page templates (Edit Page spec, "Pages and templates"). UI-free.
//!
//! PR 6 adds `builtin.dashboard`: the rows that replace the hand-drawn Dashboard (VFD meters,
//! health hero, the four overview cards and the top processes list). The migrated Pro rows
//! follow them. An existing Dashboard page gains these rows once, through
//! [`upgrade_from_template`], which is versioned by `Page::template_revision`.

use super::edit::{all_ids, tile_count};
use super::model::{
    BindingRole, Column, FaceConfig, FaceId, LoadMode, NodeId, Page, PageId, PageMargin,
    RangeConfig, Row, RowHeight, RowKind, Section, SensorBinding, SensorSelector, TemplateId, Tile,
};
use super::store::{DASHBOARD_PAGE_ID, MAX_ROWS, MAX_TILES_PER_PAGE};
use std::collections::{BTreeMap, HashSet};

/// Template id of the Dashboard page.
pub const DASHBOARD_TEMPLATE_ID: &str = "builtin.dashboard";

/// Revision of the Dashboard template rows. Revision 1 is the first set (PR 6). A page with a
/// lower `template_revision` gets the rows prepended once. A later revision must add its own
/// upgrade step; it must never prepend the whole set again.
pub const DASHBOARD_TEMPLATE_REVISION: u32 = 1;

/// Style keys and values the Dashboard template sets. The faces declare them in the registry.
pub mod style {
    /// `vfdRow`: `"strip"` draws the members side by side without a card (the meter strip).
    pub const VFD_LAYOUT: &str = "layout";
    pub const VFD_LAYOUT_STRIP: &str = "strip";
    /// `gauge`: `"hostSummary"` draws the plain-language host summary next to the ring.
    pub const GAUGE_CAPTION: &str = "caption";
    pub const GAUGE_CAPTION_HOST_SUMMARY: &str = "hostSummary";
    /// `gauge`: color the ring by level (high is good) instead of the binding color.
    pub const GAUGE_LEVEL_COLORS: &str = "levelColors";
    /// `overview`: which overview card to draw.
    pub const OVERVIEW_TOPIC: &str = "topic";
    pub const OVERVIEW_TOPICS: &[&str] = &["cpu", "memory", "gpu", "storageNetwork"];
    /// `table`: `"top5"` draws the five processes with the highest impact.
    pub const TABLE_VIEW: &str = "view";
    pub const TABLE_VIEW_TOP5: &str = "top5";
}

fn binding(path: &str, label: Option<&str>) -> SensorBinding {
    SensorBinding {
        id: NodeId::random(),
        selector: SensorSelector::Exact {
            path: path.to_string(),
        },
        role: BindingRole::Primary,
        label: label.map(str::to_string),
        color: None,
        member_colors: BTreeMap::new(),
    }
}

fn tile(title: &str, face: &str, bindings: Vec<SensorBinding>, cfg: FaceConfig) -> Tile {
    Tile {
        id: NodeId::random(),
        title: title.to_string(),
        show_title: false,
        face: FaceId(face.to_string()),
        bindings,
        face_config: cfg,
        min_update_ms: 0,
    }
}

fn style_map(pairs: &[(&str, serde_json::Value)]) -> BTreeMap<String, serde_json::Value> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), v.clone()))
        .collect()
}

fn fixed_range() -> Option<RangeConfig> {
    Some(RangeConfig {
        auto: false,
        from: 0.0,
        to: 100.0,
    })
}

fn row_of(tiles: Vec<Tile>) -> Row {
    Row {
        id: NodeId::random(),
        kind: RowKind::Tiles,
        height: RowHeight::Auto,
        columns: tiles
            .into_iter()
            .map(|t| Column {
                id: NodeId::random(),
                weight: 1,
                sections: vec![Section {
                    id: NodeId::random(),
                    tiles: vec![t],
                }],
            })
            .collect(),
    }
}

fn overview(title: &str, topic: &str) -> Tile {
    tile(
        title,
        "overview",
        Vec::new(),
        FaceConfig {
            style: style_map(&[(style::OVERVIEW_TOPIC, topic.into())]),
            ..FaceConfig::default()
        },
    )
}

/// The Dashboard template rows (7 tiles). Ids are random; [`upgrade_from_template`] makes them
/// unique within the page.
pub fn dashboard_template_rows() -> Vec<Row> {
    let vfd = tile(
        "Live Meters",
        "vfdRow",
        vec![
            binding("cpu/total/utilization", Some("CPU LOAD")),
            binding("memory/system/used_percent", Some("MEMORY USED")),
            binding("gpu/0/utilization", Some("GPU ACTIVE")),
        ],
        FaceConfig {
            range: fixed_range(),
            style: style_map(&[(style::VFD_LAYOUT, style::VFD_LAYOUT_STRIP.into())]),
            ..FaceConfig::default()
        },
    );
    let health = tile(
        "System Health",
        "gauge",
        vec![binding("health/system/score", Some("Health"))],
        FaceConfig {
            range: fixed_range(),
            style: style_map(&[
                (
                    style::GAUGE_CAPTION,
                    style::GAUGE_CAPTION_HOST_SUMMARY.into(),
                ),
                (style::GAUGE_LEVEL_COLORS, true.into()),
            ]),
            ..FaceConfig::default()
        },
    );
    let top = tile(
        "Top Processes",
        "table",
        vec![binding("collection/processes/rows", None)],
        FaceConfig {
            style: style_map(&[(style::TABLE_VIEW, style::TABLE_VIEW_TOP5.into())]),
            ..FaceConfig::default()
        },
    );
    vec![
        row_of(vec![vfd]),
        row_of(vec![health]),
        row_of(vec![
            overview("Processor", "cpu"),
            overview("Memory", "memory"),
        ]),
        row_of(vec![
            overview("Graphics & Silicon Power", "gpu"),
            overview("Storage & Network", "storageNetwork"),
        ]),
        row_of(vec![top]),
    ]
}

/// Why a template upgrade was not applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpgradeSkip {
    /// The prepend would pass the page structure limits. The page is left unchanged.
    TooLarge { rows: usize, tiles: usize },
}

impl std::fmt::Display for UpgradeSkip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge { rows, tiles } => write!(
                f,
                "the Dashboard template rows were not added: the page would have {rows} rows and {tiles} tiles"
            ),
        }
    }
}

/// Gives every node of `rows` a fresh id that `taken` does not hold.
fn reid_rows(rows: &mut [Row], taken: &mut HashSet<String>) {
    let mut fresh = |id: &mut NodeId| {
        while !taken.insert(id.as_str().to_string()) {
            *id = NodeId::random();
        }
    };
    for r in rows {
        fresh(&mut r.id);
        for c in &mut r.columns {
            fresh(&mut c.id);
            for s in &mut c.sections {
                fresh(&mut s.id);
                for t in &mut s.tiles {
                    fresh(&mut t.id);
                    for b in &mut t.bindings {
                        fresh(&mut b.id);
                    }
                }
            }
        }
    }
}

/// The one-time, versioned template upgrade. A page made from `builtin.dashboard` whose
/// `template_revision` is below [`DASHBOARD_TEMPLATE_REVISION`] gets the template rows
/// prepended above its own rows, and the revision is raised. Every existing row, id and edit
/// stays as it was. A second call changes nothing. A row the user later deletes stays deleted,
/// because the revision, not the presence of the rows, marks the upgrade as done.
///
/// Returns `Ok(true)` when the page changed. Pages from other templates, or with no template,
/// are left alone. When the prepend would pass the structure limits the page is unchanged and
/// the reason is returned (logged by the caller, never fatal).
pub fn upgrade_from_template(page: &mut Page) -> Result<bool, UpgradeSkip> {
    let is_dashboard = page
        .template
        .as_ref()
        .is_some_and(|t| t.0 == DASHBOARD_TEMPLATE_ID);
    if !is_dashboard || page.template_revision >= DASHBOARD_TEMPLATE_REVISION {
        return Ok(false);
    }
    let mut rows = dashboard_template_rows();
    let add_tiles: usize = rows
        .iter()
        .flat_map(|r| &r.columns)
        .flat_map(|c| &c.sections)
        .map(|s| s.tiles.len())
        .sum();
    let total_rows = page.rows.len() + rows.len();
    let total_tiles = tile_count(page) + add_tiles;
    if total_rows > MAX_ROWS || total_tiles > MAX_TILES_PER_PAGE {
        return Err(UpgradeSkip::TooLarge {
            rows: total_rows,
            tiles: total_tiles,
        });
    }
    let mut taken: HashSet<String> = all_ids(page).into_iter().map(str::to_string).collect();
    reid_rows(&mut rows, &mut taken);
    rows.append(&mut page.rows);
    page.rows = rows;
    page.template_revision = DASHBOARD_TEMPLATE_REVISION;
    Ok(true)
}

/// The Dashboard as a new install gets it: the template rows without the migrated legacy
/// "Pro Telemetry Workspace" tiles. "Reset to template" uses this.
pub fn builtin_dashboard() -> Page {
    let mut page = Page {
        id: PageId(DASHBOARD_PAGE_ID.to_string()),
        title: "Dashboard".to_string(),
        icon: Some("gauge".to_string()),
        template: Some(TemplateId(DASHBOARD_TEMPLATE_ID.to_string())),
        template_revision: 0,
        margin: PageMargin::Large,
        load: LoadMode::OnStart,
        rows: Vec::new(),
    };
    let _ = upgrade_from_template(&mut page);
    page
}

/// Template ids of the pages Add Page offers (spec, "Pages and templates"). Each template stays
/// at 8 tiles or fewer.
pub const PERFORMANCE_TEMPLATE_ID: &str = "builtin.performance";
pub const THERMALS_TEMPLATE_ID: &str = "builtin.thermals";
pub const DISK_TEMPLATE_ID: &str = "builtin.disk";
pub const NETWORK_TEMPLATE_ID: &str = "builtin.network";
pub const BLANK_TEMPLATE_ID: &str = "builtin.blank";

/// `(template id, page title)` in the order the Add Page dialog lists them. The Dashboard
/// template is not offered: there is one Dashboard page, and Reset restores it.
pub const ADD_PAGE_TEMPLATES: &[(&str, &str)] = &[
    (BLANK_TEMPLATE_ID, "Blank page"),
    (PERFORMANCE_TEMPLATE_ID, "Performance"),
    (THERMALS_TEMPLATE_ID, "Thermals"),
    (DISK_TEMPLATE_ID, "Disk"),
    (NETWORK_TEMPLATE_ID, "Network"),
];

fn pattern(expr: &str, label: Option<&str>) -> SensorBinding {
    SensorBinding {
        selector: SensorSelector::Pattern {
            expr: expr.to_string(),
        },
        ..binding("cpu/total/utilization", label)
    }
}

/// A line chart. The face draws its own title, so the card title stays off.
fn line(title: &str, bindings: Vec<SensorBinding>) -> Tile {
    tile(title, "line", bindings, FaceConfig::default())
}

fn titled(mut t: Tile) -> Tile {
    t.show_title = true;
    t
}

/// Gives every node a fresh id unique within the page.
fn unique_ids(page: &mut Page) {
    let mut taken = HashSet::new();
    reid_rows(&mut page.rows, &mut taken);
}

fn template_shell(id: &str, title: &str, rows: Vec<Row>) -> Page {
    let mut page = Page {
        title: title.to_string(),
        template: Some(TemplateId(id.to_string())),
        template_revision: 1,
        rows,
        ..Page::default()
    };
    unique_ids(&mut page);
    page
}

/// `builtin.performance`: line charts for CPU, memory, GPU, disk IO and network, and a
/// per-core grid (6 tiles).
pub fn builtin_performance() -> Page {
    let cores = titled(tile(
        "Per-core load",
        "grid",
        vec![pattern("cpu/core_*/utilization", None)],
        FaceConfig {
            range: fixed_range(),
            columns: Some(super::model::ColumnsConfig::Count { n: 5 }),
            nested_face: Some(FaceId("pie".to_string())),
            ..FaceConfig::default()
        },
    ));
    let rows = vec![
        row_of(vec![
            line("CPU", vec![binding("cpu/total/utilization", Some("CPU"))]),
            line(
                "Memory",
                vec![binding("memory/system/used_percent", Some("Used"))],
            ),
        ]),
        row_of(vec![cores]),
        row_of(vec![line(
            "GPU",
            vec![binding("gpu/0/utilization", Some("GPU"))],
        )]),
        // Multi-member charts take a full row: their legends do not fit half a row.
        row_of(vec![line(
            "Disk IO",
            vec![
                pattern("disk/*/read_bps", Some("Read")),
                pattern("disk/*/write_bps", Some("Write")),
            ],
        )]),
        row_of(vec![line(
            "Network",
            vec![
                pattern("network/*/rx_bps !network/[total]/*", Some("Down")),
                pattern("network/*/tx_bps !network/[total]/*", Some("Up")),
            ],
        )]),
    ];
    template_shell(PERFORMANCE_TEMPLATE_ID, "Performance", rows)
}

/// `builtin.thermals`: thermal grid, package watts and cluster residency (3 tiles).
pub fn builtin_thermals() -> Page {
    let grid = titled(tile(
        "Thermal sensors",
        "grid",
        vec![pattern("thermal/*/celsius", None)],
        FaceConfig {
            columns: Some(super::model::ColumnsConfig::Count { n: 4 }),
            nested_face: Some(FaceId("bigNumber".to_string())),
            ..FaceConfig::default()
        },
    ));
    let watts = titled(tile(
        "Package watts",
        "bigNumber",
        vec![binding("soc/package/watts", Some("Package"))],
        FaceConfig::default(),
    ));
    let clusters = titled(tile(
        "Cluster residency",
        "clusterGrid",
        vec![
            binding("soc/p_cluster/residency", None),
            binding("soc/e_cluster/residency", None),
        ],
        FaceConfig::default(),
    ));
    let rows = vec![row_of(vec![grid]), row_of(vec![watts, clusters])];
    template_shell(THERMALS_TEMPLATE_ID, "Thermals", rows)
}

/// `builtin.disk`: per-disk bar, read and write line charts (3 tiles).
pub fn builtin_disk() -> Page {
    let bar = titled(tile(
        "Disk used",
        "bar",
        vec![pattern("disk/*/used_percent", None)],
        FaceConfig {
            range: fixed_range(),
            ..FaceConfig::default()
        },
    ));
    let rows = vec![
        row_of(vec![bar]),
        row_of(vec![line("Read", vec![pattern("disk/*/read_bps", None)])]),
        row_of(vec![line("Write", vec![pattern("disk/*/write_bps", None)])]),
    ];
    template_shell(DISK_TEMPLATE_ID, "Disk", rows)
}

/// `builtin.network`: per-interface line charts with the total excluded (2 tiles).
pub fn builtin_network() -> Page {
    let rows = vec![
        row_of(vec![line(
            "Download",
            vec![pattern("network/*/rx_bps !network/[total]/*", None)],
        )]),
        row_of(vec![line(
            "Upload",
            vec![pattern("network/*/tx_bps !network/[total]/*", None)],
        )]),
    ];
    template_shell(NETWORK_TEMPLATE_ID, "Network", rows)
}

/// `builtin.blank`: an empty page.
pub fn builtin_blank() -> Page {
    template_shell(BLANK_TEMPLATE_ID, "New page", Vec::new())
}

/// True when `id` is a template this build knows (Reset to template can run). Cheap: no
/// page is built.
pub fn is_known_template(id: &TemplateId) -> bool {
    matches!(
        id.0.as_str(),
        DASHBOARD_TEMPLATE_ID
            | PERFORMANCE_TEMPLATE_ID
            | THERMALS_TEMPLATE_ID
            | DISK_TEMPLATE_ID
            | NETWORK_TEMPLATE_ID
            | BLANK_TEMPLATE_ID
    )
}

/// The page a template id builds, for Add Page and Reset. `None` for an unknown template.
/// The page id is random; the caller sets the real one.
pub fn template_page(id: &TemplateId) -> Option<Page> {
    match id.0.as_str() {
        DASHBOARD_TEMPLATE_ID => Some(builtin_dashboard()),
        PERFORMANCE_TEMPLATE_ID => Some(builtin_performance()),
        THERMALS_TEMPLATE_ID => Some(builtin_thermals()),
        DISK_TEMPLATE_ID => Some(builtin_disk()),
        NETWORK_TEMPLATE_ID => Some(builtin_network()),
        BLANK_TEMPLATE_ID => Some(builtin_blank()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::faces::PageEngine;
    use crate::pages::migrate::{PRO_ROW_TITLE, migrate_legacy_page};
    use crate::pages::model::{PageFile, page_file_to_json, parse_page_file};

    #[test]
    fn known_template_check_matches_template_page() {
        for id in [
            DASHBOARD_TEMPLATE_ID,
            PERFORMANCE_TEMPLATE_ID,
            THERMALS_TEMPLATE_ID,
            DISK_TEMPLATE_ID,
            NETWORK_TEMPLATE_ID,
            BLANK_TEMPLATE_ID,
            "builtin.fromTheFuture",
            "",
        ] {
            let t = TemplateId(id.to_string());
            assert_eq!(is_known_template(&t), template_page(&t).is_some(), "{id}");
        }
    }
    use crate::pages::registry::FaceRegistry;
    use crate::pages::store::check_page;

    fn template_tiles() -> usize {
        dashboard_template_rows()
            .iter()
            .flat_map(|r| &r.columns)
            .flat_map(|c| &c.sections)
            .map(|s| s.tiles.len())
            .sum()
    }

    fn migrated_legacy() -> Page {
        migrate_legacy_page(&PageEngine::new_default_summary()).0
    }

    #[test]
    fn template_has_at_most_eight_tiles_and_known_faces() {
        assert!(template_tiles() <= 8, "{}", template_tiles());
        let reg = FaceRegistry::builtin();
        for r in dashboard_template_rows() {
            for c in &r.columns {
                for s in &c.sections {
                    for t in &s.tiles {
                        let spec = reg.get(&t.face.0).expect("registered face");
                        // Every style key the template sets is declared by its face, with a
                        // declared value.
                        for (k, v) in &t.face_config.style {
                            let opt = spec
                                .style_options
                                .iter()
                                .find(|o| o.key() == k)
                                .unwrap_or_else(|| panic!("{} does not declare {k}", spec.id));
                            if let crate::pages::registry::StyleOption::Choice { values, .. } = opt
                            {
                                let v = v.as_str().expect("choice value is a string");
                                assert!(values.contains(&v), "{}: {k}={v}", spec.id);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn builtin_dashboard_passes_checks_and_round_trips() {
        let page = builtin_dashboard();
        let reg = FaceRegistry::builtin();
        check_page(&page, &reg).expect("builtin dashboard passes the structure checks");
        assert_eq!(page.template_revision, DASHBOARD_TEMPLATE_REVISION);
        let file = PageFile::new(page.clone());
        let json = page_file_to_json(&file).expect("serialize");
        let back = parse_page_file(json.as_bytes()).expect("parse");
        assert_eq!(back.page, page);
        assert!(json.contains("templateRevision"), "{json}");
    }

    #[test]
    fn upgrade_prepends_once_and_keeps_user_rows() {
        let mut page = migrated_legacy();
        // A user edit on the migrated page: rename the first Pro tile.
        page.rows[1].columns[0].sections[0].tiles[0].title = "My CPU".to_string();
        let before = page.clone();
        let n_tpl = dashboard_template_rows().len();

        assert_eq!(upgrade_from_template(&mut page), Ok(true));
        assert_eq!(page.rows.len(), before.rows.len() + n_tpl);
        // The user rows follow the template rows unchanged, ids included.
        assert_eq!(&page.rows[n_tpl..], &before.rows[..]);
        assert_eq!(page.template_revision, DASHBOARD_TEMPLATE_REVISION);
        // Every id is unique.
        let reg = FaceRegistry::builtin();
        check_page(&page, &reg).expect("upgraded page passes the checks");

        // Idempotent: a second run changes nothing.
        let once = page.clone();
        assert_eq!(upgrade_from_template(&mut page), Ok(false));
        assert_eq!(page, once);
    }

    #[test]
    fn deleted_template_row_stays_deleted() {
        let mut page = migrated_legacy();
        upgrade_from_template(&mut page).expect("fits");
        page.rows.remove(0);
        let edited = page.clone();
        assert_eq!(upgrade_from_template(&mut page), Ok(false));
        assert_eq!(page, edited);
    }

    #[test]
    fn upgrade_survives_save_and_reload() {
        let mut page = migrated_legacy();
        upgrade_from_template(&mut page).expect("fits");
        let json = page_file_to_json(&PageFile::new(page.clone())).expect("serialize");
        let mut back = parse_page_file(json.as_bytes()).expect("parse").page;
        assert_eq!(upgrade_from_template(&mut back), Ok(false));
        assert_eq!(back, page);
    }

    #[test]
    fn other_pages_are_not_upgraded() {
        let mut page = migrated_legacy();
        page.template = None;
        let before = page.clone();
        assert_eq!(upgrade_from_template(&mut page), Ok(false));
        assert_eq!(page, before);
        page.template = Some(TemplateId("builtin.network".into()));
        assert_eq!(upgrade_from_template(&mut page), Ok(false));
    }

    #[test]
    fn upgrade_skips_when_the_page_is_full() {
        let mut page = migrated_legacy();
        while page.rows.len() < MAX_ROWS {
            page.rows.push(Row {
                id: NodeId::random(),
                kind: RowKind::Title { text: "t".into() },
                height: RowHeight::Auto,
                columns: Vec::new(),
            });
        }
        let before = page.clone();
        assert!(matches!(
            upgrade_from_template(&mut page),
            Err(UpgradeSkip::TooLarge { .. })
        ));
        assert_eq!(page, before);
    }

    #[test]
    fn reset_page_for_dashboard_template() {
        let t = template_page(&TemplateId(DASHBOARD_TEMPLATE_ID.into())).expect("known");
        assert_eq!(t.template_revision, DASHBOARD_TEMPLATE_REVISION);
        assert_eq!(t.rows.len(), dashboard_template_rows().len());
        assert_eq!(tile_count(&t), template_tiles());
        assert!(template_page(&TemplateId("builtin.nope".into())).is_none());
    }

    #[test]
    fn builtin_dashboard_excludes_pro_telemetry_workspace() {
        let page = builtin_dashboard();
        assert_eq!(tile_count(&page), template_tiles());
        let has_pro_title = page
            .rows
            .iter()
            .any(|r| matches!(&r.kind, RowKind::Title { text } if text == PRO_ROW_TITLE));
        assert!(
            !has_pro_title,
            "builtin_dashboard() must not include the migrated Pro Telemetry Workspace title row"
        );
    }

    #[test]
    fn every_add_page_template_passes_checks_and_round_trips() {
        let reg = FaceRegistry::builtin();
        for (id, _) in ADD_PAGE_TEMPLATES {
            let page = template_page(&TemplateId((*id).to_string())).expect("known template");
            assert_eq!(page.template.as_ref().map(|t| t.0.as_str()), Some(*id));
            assert!(tile_count(&page) <= 8, "{id}: {} tiles", tile_count(&page));
            check_page(&page, &reg).unwrap_or_else(|e| panic!("{id}: {e}"));
            for r in &page.rows {
                for c in &r.columns {
                    for s in &c.sections {
                        for t in &s.tiles {
                            assert!(reg.get(&t.face.0).is_some(), "{id}: face {}", t.face.0);
                        }
                    }
                }
            }
            let json = page_file_to_json(&PageFile::new(page.clone())).expect("serialize");
            let back = parse_page_file(json.as_bytes()).expect("parse");
            assert_eq!(back.page, page, "{id}");
            // Building a template twice gives distinct node ids.
            let again = template_page(&TemplateId((*id).to_string())).expect("known");
            if let (Some(a), Some(b)) = (page.rows.first(), again.rows.first()) {
                assert_ne!(a.id, b.id, "{id}");
            }
        }
        assert_eq!(builtin_blank().rows.len(), 0);
        assert!(tile_count(&builtin_performance()) >= 5);
    }
}
