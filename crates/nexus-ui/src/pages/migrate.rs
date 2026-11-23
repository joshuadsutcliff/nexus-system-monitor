//! Pure migration from the legacy dashboard state (`PageEngine` of `DashboardTile`s) to a v1
//! [`Page`]. Writes nothing and nothing in the app calls it yet (Edit Page spec, PR 3; the
//! cutover lives in PR 5). See the spec section "Migration".

use super::model::{
    BindingRole, Column, ColumnsConfig, FaceConfig, FaceId, LoadMode, NodeId, Page, PageMargin,
    RangeConfig, Rgb, Row, RowHeight, RowKind, Section, SensorBinding, SensorSelector, TemplateId,
    Tile,
};
use super::patterns::{NoGroups, Pattern};
use crate::faces::{DashboardTile, FaceKind, PageEngine, SensorPath};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

/// Title of the row that holds every legacy tile.
pub const PRO_ROW_TITLE: &str = "Pro Telemetry Workspace";
/// The largest `min_update_ms` a page may carry (spec, Import rule 8).
pub const MAX_MIN_UPDATE_MS: u32 = 60_000;

/// Face id for each legacy `FaceKind` (spec, Migration face table).
pub const fn legacy_face_id(face: FaceKind) -> &'static str {
    match face {
        FaceKind::CompressedHistoryGraph => "line",
        FaceKind::BarChart | FaceKind::HorizontalCompositionBar => "bar",
        FaceKind::PieChart => "pie",
        FaceKind::KpiTextReadout => "bigNumber",
        FaceKind::VfdSegmentedMeter => "vfdRow",
        FaceKind::FaceGrid => "grid",
        FaceKind::ProcessTable | FaceKind::ApplicationsTable => "table",
        FaceKind::ColorGrid => "colorGrid",
        FaceKind::ProcessorClusterGrid => "clusterGrid",
        FaceKind::DiskOceanMetaballs => "diskOcean",
        FaceKind::DiskDefragBlocks => "diskDefrag",
        FaceKind::VectorTunnelTempest => "vectorTunnel",
    }
}

/// What the migration could not place. Dropped items are listed so the caller can log them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MigrationReport {
    /// `(tile id, color key)` pairs whose key matched no binding.
    pub dropped_color_keys: Vec<(String, String)>,
    /// Tile ids whose `min_update_ms` was clamped to [`MAX_MIN_UPDATE_MS`].
    pub clamped_update_interval: Vec<String>,
}

/// Migrates with random node ids.
pub fn migrate_legacy_page(engine: &PageEngine) -> (Page, MigrationReport) {
    migrate_legacy_page_with(engine, &mut NodeId::random)
}

/// Migrates with a caller-supplied id source, so tests can get a deterministic page.
pub fn migrate_legacy_page_with(
    engine: &PageEngine,
    new_id: &mut dyn FnMut() -> NodeId,
) -> (Page, MigrationReport) {
    let mut report = MigrationReport::default();
    let mut rows = vec![Row {
        id: new_id(),
        kind: RowKind::Title {
            text: PRO_ROW_TITLE.to_string(),
        },
        height: RowHeight::Auto,
        columns: Vec::new(),
    }];

    // Same pairing rule as the live renderer: a tile with col_span >= 2 takes a full row,
    // two consecutive half tiles share a row. A lone half tile keeps half width through an
    // empty spacer column.
    let mut groups: Vec<Vec<&DashboardTile>> = Vec::new();
    let mut pending: Option<&DashboardTile> = None;
    for t in &engine.tiles {
        if t.col_span >= 2 {
            if let Some(p) = pending.take() {
                groups.push(vec![p]);
            }
            groups.push(vec![t]);
        } else if let Some(p) = pending.take() {
            groups.push(vec![p, t]);
        } else {
            pending = Some(t);
        }
    }
    if let Some(p) = pending {
        groups.push(vec![p]);
    }

    for g in groups {
        let full = g.len() == 1 && g[0].col_span >= 2;
        let mut columns: Vec<Column> = g
            .iter()
            .map(|t| Column {
                id: new_id(),
                weight: 1,
                sections: vec![Section {
                    id: new_id(),
                    tiles: vec![migrate_tile(t, new_id, &mut report)],
                }],
            })
            .collect();
        if !full && columns.len() == 1 {
            columns.push(Column {
                id: new_id(),
                weight: 1,
                sections: Vec::new(),
            });
        }
        rows.push(Row {
            id: new_id(),
            kind: RowKind::Tiles,
            height: RowHeight::Auto,
            columns,
        });
    }

    let page = Page {
        id: super::model::PageId("dashboard".to_string()),
        title: "Dashboard".to_string(),
        icon: Some("gauge".to_string()),
        template: Some(TemplateId("builtin.dashboard".to_string())),
        template_revision: 0,
        margin: PageMargin::Large,
        load: LoadMode::OnStart,
        rows,
    };
    (page, report)
}

/// Converts a legacy sensor path to a selector. Group instances become patterns.
pub fn legacy_selector(sp: &SensorPath) -> SensorSelector {
    let met = sp.metric.as_str();
    let expr = match (sp.category.as_str(), sp.instance.as_str()) {
        ("cpu", "[Group:AllCores]" | "*") => Some(format!("cpu/core_*/{met}")),
        ("cpu", "[Group:P]" | "[P-Cluster]") => Some(format!("cpu/[P]/{met}")),
        ("cpu", "[Group:E]" | "[E-Cluster]") => Some(format!("cpu/[E]/{met}")),
        ("disk", "[Group:AllDisks]" | "*") => Some(format!("disk/*/{met}")),
        ("network", "[Group:AllInterfaces]" | "*") => Some(format!("network/*/{met}")),
        ("thermal", "[Group:AllSensors]" | "*") => Some("thermal/*/celsius".to_string()),
        ("soc", "[Group:MediaBlocks]" | "*") => Some("soc/media_*/residency".to_string()),
        _ => None,
    };
    match expr {
        Some(expr) => SensorSelector::Pattern { expr },
        None => SensorSelector::Exact {
            path: sp.as_path_string(),
        },
    }
}

fn f32_json(v: f32) -> Value {
    // Go through the shortest decimal form so 0.35f32 stays 0.35, not 0.3499999940395355.
    v.to_string()
        .parse::<f64>()
        .ok()
        .and_then(serde_json::Number::from_f64)
        .map_or(Value::Null, Value::Number)
}

fn rgb(c: [u8; 3]) -> Rgb {
    Rgb {
        r: c[0],
        g: c[1],
        b: c[2],
    }
}

fn migrate_tile(
    t: &DashboardTile,
    new_id: &mut dyn FnMut() -> NodeId,
    report: &mut MigrationReport,
) -> Tile {
    let cfg = &t.config;

    // Bindings: collection source for the tables first, then Primary, Total, LowPriority.
    let mut bindings: Vec<SensorBinding> = Vec::new();
    let mut push = |selector: SensorSelector, role: BindingRole| {
        bindings.push(SensorBinding {
            id: new_id(),
            selector,
            role,
            label: None,
            color: None,
            member_colors: BTreeMap::new(),
        });
    };
    match t.face {
        FaceKind::ProcessTable => push(
            SensorSelector::Exact {
                path: "collection/processes/rows".to_string(),
            },
            BindingRole::Primary,
        ),
        FaceKind::ApplicationsTable => push(
            SensorSelector::Exact {
                path: "collection/applications/rows".to_string(),
            },
            BindingRole::Primary,
        ),
        _ => {}
    }
    for (list, role) in [
        (&t.sensors, BindingRole::Primary),
        (&cfg.total_sensors, BindingRole::Total),
        (&cfg.low_priority_sensors, BindingRole::LowPriority),
    ] {
        for sp in list {
            push(legacy_selector(sp), role);
        }
    }
    apply_colors(t, &mut bindings, report);

    let mut style: BTreeMap<String, Value> = BTreeMap::new();
    style.insert("stacked".into(), json!(cfg.stacked));
    style.insert("smooth".into(), json!(cfg.smooth));
    style.insert("fillOpacity".into(), f32_json(cfg.fill_opacity));
    style.insert("gridLines".into(), json!(cfg.grid_lines));
    style.insert("startAngle".into(), f32_json(cfg.pie_start_angle));
    style.insert("endAngle".into(), f32_json(cfg.pie_end_angle));
    match t.face {
        FaceKind::BarChart => {
            style.insert("orientation".into(), json!("vertical"));
        }
        FaceKind::HorizontalCompositionBar => {
            style.insert("orientation".into(), json!("horizontal"));
            style.insert("stacked".into(), json!(true));
        }
        _ => {}
    }

    let min_update_ms = u32::try_from(cfg.min_update_ms)
        .unwrap_or(u32::MAX)
        .min(MAX_MIN_UPDATE_MS);
    if u64::from(min_update_ms) != cfg.min_update_ms {
        report.clamped_update_interval.push(t.id.to_string());
    }

    Tile {
        id: new_id(),
        title: t.title.to_string(),
        show_title: cfg.show_title,
        face: FaceId(legacy_face_id(t.face).to_string()),
        bindings,
        face_config: FaceConfig {
            legend: Some(cfg.show_legend),
            range: Some(RangeConfig {
                auto: cfg.range_auto_y,
                from: cfg.range_from,
                to: cfg.range_to,
            }),
            columns: Some(ColumnsConfig::Count {
                n: cfg.grid_columns,
            }),
            nested_face: Some(FaceId(legacy_face_id(cfg.nested_face).to_string())),
            style,
        },
        min_update_ms,
    }
}

/// Moves `sensor_colors` onto bindings. A key equal to a binding's legacy path string colors
/// that binding (a group key colors the pattern binding). A concrete member key colors the
/// matching member of a pattern binding. Anything left is reported as dropped.
fn apply_colors(t: &DashboardTile, bindings: &mut [SensorBinding], report: &mut MigrationReport) {
    let colors: &HashMap<_, _> = &t.config.sensor_colors;
    if colors.is_empty() {
        return;
    }
    // Legacy path string of each binding, in the same order bindings were built.
    let legacy_paths: Vec<String> = {
        let mut v = Vec::new();
        if matches!(t.face, FaceKind::ProcessTable | FaceKind::ApplicationsTable) {
            v.push(String::new()); // collection binding has no legacy path
        }
        for list in [
            &t.sensors,
            &t.config.total_sensors,
            &t.config.low_priority_sensors,
        ] {
            v.extend(list.iter().map(SensorPath::as_path_string));
        }
        v
    };
    let mut used: Vec<&str> = Vec::new();
    for (b, p) in bindings.iter_mut().zip(&legacy_paths) {
        if let Some(c) = colors.get(p.as_str()) {
            b.color = Some(rgb(*c));
            used.push(p.as_str());
        }
    }
    let mut keys: Vec<&str> = colors.keys().map(|k| k.as_str()).collect();
    keys.sort_unstable();
    for key in keys {
        if used.contains(&key) {
            continue;
        }
        let mut placed = false;
        if let Some(sp) = SensorPath::parse_str(key) {
            for b in bindings.iter_mut() {
                let SensorSelector::Pattern { expr } = &b.selector else {
                    continue;
                };
                if Pattern::parse(expr).is_ok_and(|p| p.matches_path(&sp, &NoGroups)) {
                    b.member_colors.insert(key.to_string(), rgb(colors[key]));
                    placed = true;
                }
            }
        }
        if !placed {
            report
                .dropped_color_keys
                .push((t.id.to_string(), key.to_string()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::faces::TileFaceConfig;
    use crate::pages::model::{PageFile, page_file_to_json, parse_page_file};
    use compact_str::CompactString;

    fn seq_ids() -> impl FnMut() -> NodeId {
        let mut n = 0u32;
        move || {
            n += 1;
            NodeId(format!("n{n}"))
        }
    }

    fn all_tiles(p: &Page) -> Vec<&Tile> {
        p.rows
            .iter()
            .flat_map(|r| &r.columns)
            .flat_map(|c| &c.sections)
            .flat_map(|s| &s.tiles)
            .collect()
    }

    fn strip_ids(p: &Page) -> Page {
        let mut p = p.clone();
        let mut n = 0;
        let mut next = || {
            n += 1;
            NodeId(format!("x{n}"))
        };
        for r in &mut p.rows {
            r.id = next();
            for c in &mut r.columns {
                c.id = next();
                for s in &mut c.sections {
                    s.id = next();
                    for t in &mut s.tiles {
                        t.id = next();
                        for b in &mut t.bindings {
                            b.id = next();
                        }
                    }
                }
            }
        }
        p
    }

    fn non_default_cfg() -> TileFaceConfig {
        let mut colors = HashMap::new();
        colors.insert(CompactString::from("cpu/total/utilization"), [1, 2, 3]);
        colors.insert(
            CompactString::from("cpu/[Group:AllCores]/utilization"),
            [4, 5, 6],
        );
        colors.insert(CompactString::from("cpu/core_3/utilization"), [7, 8, 9]);
        colors.insert(
            CompactString::from("memory/system/total_bytes"),
            [10, 11, 12],
        );
        colors.insert(CompactString::from("orphan/none/none"), [13, 14, 15]);
        TileFaceConfig {
            show_title: false,
            show_legend: false,
            stacked: true,
            smooth: false,
            fill_opacity: 0.8,
            grid_lines: false,
            range_auto_y: false,
            range_from: 5.0,
            range_to: 250.0,
            pie_start_angle: -90.0,
            pie_end_angle: 90.0,
            grid_columns: 7,
            nested_face: FaceKind::PieChart,
            min_update_ms: 2500,
            sensor_colors: colors,
            low_priority_sensors: vec![SensorPath::new("memory", "system", "total_bytes")],
            total_sensors: vec![SensorPath::new("disk", "[Group:AllDisks]", "read_bps")],
        }
    }

    fn fixture_tile(i: usize, face: FaceKind) -> DashboardTile {
        DashboardTile {
            id: CompactString::from(format!("tile.fx{i}")),
            title: CompactString::from(format!("Fixture {i}")),
            face,
            sensors: vec![
                SensorPath::new("cpu", "total", "utilization"),
                SensorPath::new("cpu", "[Group:AllCores]", "utilization"),
            ],
            col_span: 1,
            row_span: 3,
            config: non_default_cfg(),
        }
    }

    fn fixture_engine() -> PageEngine {
        PageEngine {
            tiles: FaceKind::ALL
                .iter()
                .enumerate()
                .map(|(i, f)| fixture_tile(i, *f))
                .collect(),
        }
    }

    #[test]
    fn every_config_field_arrives_in_its_new_home_on_every_face() {
        let engine = fixture_engine();
        let (page, report) = migrate_legacy_page_with(&engine, &mut seq_ids());
        let tiles = all_tiles(&page);
        assert_eq!(tiles.len(), FaceKind::ALL.len());
        for (t, kind) in tiles.iter().zip(FaceKind::ALL) {
            let ctx = format!("{kind:?}");
            assert_eq!(t.face.0, legacy_face_id(kind), "{ctx}");
            assert!(!t.show_title, "{ctx} show_title");
            assert_eq!(t.min_update_ms, 2500, "{ctx}");
            let fc = &t.face_config;
            assert_eq!(fc.legend, Some(false), "{ctx} legend");
            assert_eq!(
                fc.range,
                Some(RangeConfig {
                    auto: false,
                    from: 5.0,
                    to: 250.0
                }),
                "{ctx} range"
            );
            assert_eq!(fc.columns, Some(ColumnsConfig::Count { n: 7 }), "{ctx}");
            assert_eq!(fc.nested_face, Some(FaceId("pie".into())), "{ctx}");
            let s = &fc.style;
            if kind != FaceKind::HorizontalCompositionBar {
                assert_eq!(s["stacked"], json!(true), "{ctx} stacked");
            }
            assert_eq!(s["smooth"], json!(false), "{ctx}");
            assert_eq!(s["fillOpacity"], json!(0.8), "{ctx}");
            assert_eq!(s["gridLines"], json!(false), "{ctx}");
            assert_eq!(s["startAngle"], json!(-90.0), "{ctx}");
            assert_eq!(s["endAngle"], json!(90.0), "{ctx}");
            match kind {
                FaceKind::BarChart => assert_eq!(s["orientation"], json!("vertical")),
                FaceKind::HorizontalCompositionBar => {
                    assert_eq!(s["orientation"], json!("horizontal"));
                    assert_eq!(s["stacked"], json!(true));
                }
                _ => assert!(!s.contains_key("orientation"), "{ctx}"),
            }
            // Roles: [table source], 2 primary, 1 total, 1 low priority.
            let table = matches!(kind, FaceKind::ProcessTable | FaceKind::ApplicationsTable);
            let off = usize::from(table);
            assert_eq!(t.bindings.len(), 4 + off, "{ctx}");
            let roles: Vec<_> = t.bindings.iter().map(|b| b.role).collect();
            assert_eq!(
                roles[off..],
                [
                    BindingRole::Primary,
                    BindingRole::Primary,
                    BindingRole::Total,
                    BindingRole::LowPriority
                ],
                "{ctx}"
            );
            if table {
                let want = if kind == FaceKind::ProcessTable {
                    "collection/processes/rows"
                } else {
                    "collection/applications/rows"
                };
                assert_eq!(
                    t.bindings[0].selector,
                    SensorSelector::Exact { path: want.into() }
                );
            }
            // Colors.
            let b = &t.bindings[off];
            assert_eq!(b.color, Some(Rgb { r: 1, g: 2, b: 3 }), "{ctx}");
            let g = &t.bindings[off + 1];
            assert_eq!(
                g.selector,
                SensorSelector::Pattern {
                    expr: "cpu/core_*/utilization".into()
                }
            );
            assert_eq!(g.color, Some(Rgb { r: 4, g: 5, b: 6 }), "{ctx} group color");
            assert_eq!(
                g.member_colors["cpu/core_3/utilization"],
                Rgb { r: 7, g: 8, b: 9 },
                "{ctx} member color"
            );
            assert_eq!(
                t.bindings[off + 2].selector,
                SensorSelector::Pattern {
                    expr: "disk/*/read_bps".into()
                }
            );
            assert_eq!(
                t.bindings[off + 3].color,
                Some(Rgb {
                    r: 10,
                    g: 11,
                    b: 12
                }),
                "{ctx} low priority color"
            );
        }
        // row_span is dropped, one orphan color key per tile is reported.
        assert_eq!(report.dropped_color_keys.len(), FaceKind::ALL.len());
        assert!(
            report
                .dropped_color_keys
                .iter()
                .all(|(_, k)| k == "orphan/none/none")
        );
    }

    #[test]
    fn f32_style_values_stay_clean_decimals() {
        let (page, _) = migrate_legacy_page(&PageEngine::new_default_summary());
        let t = all_tiles(&page)[0];
        assert_eq!(t.face_config.style["fillOpacity"], json!(0.35));
        assert_eq!(t.face_config.style["startAngle"], json!(-180.0));
    }

    #[test]
    fn update_interval_clamps_and_reports() {
        let mut t = fixture_tile(0, FaceKind::BarChart);
        t.config.min_update_ms = u64::MAX;
        let (page, report) = migrate_legacy_page(&PageEngine { tiles: vec![t] });
        assert_eq!(all_tiles(&page)[0].min_update_ms, MAX_MIN_UPDATE_MS);
        assert_eq!(report.clamped_update_interval, vec!["tile.fx0".to_string()]);
    }

    #[test]
    fn default_legacy_tiles_all_map_into_pro_rows() {
        let engine = PageEngine::new_default_summary();
        let (page, report) = migrate_legacy_page(&engine);
        assert!(report.dropped_color_keys.is_empty());
        assert_eq!(page.id.as_str(), "dashboard");
        assert_eq!(page.template, Some(TemplateId("builtin.dashboard".into())));
        assert_eq!(page.load, LoadMode::OnStart);
        assert_eq!(page.margin, PageMargin::Large);
        assert_eq!(
            page.rows[0].kind,
            RowKind::Title {
                text: PRO_ROW_TITLE.into()
            }
        );
        assert!(page.rows[0].columns.is_empty());
        let tiles = all_tiles(&page);
        assert_eq!(tiles.len(), engine.tiles.len());
        // Every default tile id (incl. soc_clusters, soc_power, disk_ocean) lands, in order,
        // with its title and bindings.
        for id in ["tile.soc_clusters", "tile.soc_power", "tile.disk_ocean"] {
            assert!(engine.tiles.iter().any(|t| t.id == id), "{id} in default");
        }
        for (legacy, t) in engine.tiles.iter().zip(&tiles) {
            assert_eq!(t.title, legacy.title.as_str());
            assert_eq!(t.face.0, legacy_face_id(legacy.face));
            let want: Vec<String> = legacy
                .sensors
                .iter()
                .map(SensorPath::as_path_string)
                .collect();
            let got: Vec<String> = t
                .bindings
                .iter()
                .map(|b| match &b.selector {
                    SensorSelector::Exact { path } => path.clone(),
                    SensorSelector::Pattern { expr } => expr.clone(),
                })
                .collect();
            assert_eq!(got, want, "{}", legacy.id);
        }
        let disk = tiles
            .iter()
            .find(|t| t.title == "Disk Space Ocean")
            .unwrap();
        assert_eq!(disk.face.0, "diskOcean");
    }

    #[test]
    fn layout_follows_the_renderer_pairing_rule() {
        let mk = |id: &str, span: u8| DashboardTile {
            id: CompactString::from(id),
            title: CompactString::from(id),
            face: FaceKind::KpiTextReadout,
            sensors: vec![],
            col_span: span,
            row_span: 1,
            config: TileFaceConfig::default(),
        };
        // half, half | full | half, full | half
        let engine = PageEngine {
            tiles: vec![
                mk("a", 1),
                mk("b", 1),
                mk("c", 2),
                mk("d", 1),
                mk("e", 2),
                mk("f", 1),
            ],
        };
        let (page, _) = migrate_legacy_page(&engine);
        let shape: Vec<Vec<usize>> = page.rows[1..]
            .iter()
            .map(|r| r.columns.iter().map(|c| c.sections.len()).collect())
            .collect();
        // Lone half tiles keep half width via an empty spacer column.
        assert_eq!(
            shape,
            vec![vec![1, 1], vec![1], vec![1, 0], vec![1], vec![1, 0]]
        );
        assert!(page.rows[1..].iter().all(|r| r.kind == RowKind::Tiles));
        assert!(
            page.rows[1..]
                .iter()
                .flat_map(|r| &r.columns)
                .all(|c| c.weight == 1)
        );
    }

    #[test]
    fn group_instances_convert_to_patterns_that_parse() {
        let cases = [
            (
                "cpu",
                "[Group:AllCores]",
                "utilization",
                "cpu/core_*/utilization",
            ),
            ("cpu", "*", "utilization", "cpu/core_*/utilization"),
            ("cpu", "[Group:P]", "utilization", "cpu/[P]/utilization"),
            ("cpu", "[P-Cluster]", "utilization", "cpu/[P]/utilization"),
            ("cpu", "[Group:E]", "utilization", "cpu/[E]/utilization"),
            (
                "network",
                "[Group:AllInterfaces]",
                "rx_bps",
                "network/*/rx_bps",
            ),
            ("network", "*", "rx_bps", "network/*/rx_bps"),
            ("disk", "[Group:AllDisks]", "read_bps", "disk/*/read_bps"),
            (
                "thermal",
                "[Group:AllSensors]",
                "celsius",
                "thermal/*/celsius",
            ),
            (
                "soc",
                "[Group:MediaBlocks]",
                "residency",
                "soc/media_*/residency",
            ),
        ];
        for (c, i, m, want) in cases {
            let sel = legacy_selector(&SensorPath::new(c, i, m));
            assert_eq!(sel, SensorSelector::Pattern { expr: want.into() });
            assert!(Pattern::parse(want).is_ok(), "{want}");
        }
        assert_eq!(
            legacy_selector(&SensorPath::new("memory", "system", "used_percent")),
            SensorSelector::Exact {
                path: "memory/system/used_percent".into()
            }
        );
    }

    #[test]
    fn group_color_applies_to_the_pattern_binding() {
        let mut cfg = TileFaceConfig::default();
        cfg.sensor_colors.insert(
            CompactString::from("network/[Group:AllInterfaces]/rx_bps"),
            [9, 9, 9],
        );
        let t = DashboardTile {
            id: CompactString::from("t"),
            title: CompactString::from("t"),
            face: FaceKind::CompressedHistoryGraph,
            sensors: vec![SensorPath::new(
                "network",
                "[Group:AllInterfaces]",
                "rx_bps",
            )],
            col_span: 1,
            row_span: 1,
            config: cfg,
        };
        let (page, report) = migrate_legacy_page(&PageEngine { tiles: vec![t] });
        assert!(report.dropped_color_keys.is_empty());
        assert_eq!(
            all_tiles(&page)[0].bindings[0].color,
            Some(Rgb { r: 9, g: 9, b: 9 })
        );
    }

    #[test]
    fn migrating_twice_gives_the_same_page() {
        let engine = fixture_engine();
        let (a, ra) = migrate_legacy_page_with(&engine, &mut seq_ids());
        let (b, rb) = migrate_legacy_page_with(&engine, &mut seq_ids());
        assert_eq!(a, b);
        assert_eq!(ra, rb);
        // With random ids only the ids differ.
        let (c, _) = migrate_legacy_page(&engine);
        let (d, _) = migrate_legacy_page(&engine);
        assert_ne!(c, d);
        assert_eq!(strip_ids(&c), strip_ids(&d));
        // The input is not mutated.
        assert_eq!(engine, fixture_engine());
    }

    #[test]
    fn migrated_page_round_trips_through_page_file() {
        for engine in [
            PageEngine::new_default_summary(),
            fixture_engine(),
            PageEngine::default(),
        ] {
            let (page, _) = migrate_legacy_page(&engine);
            let json = page_file_to_json(&PageFile::new(page.clone())).unwrap();
            let back = parse_page_file(json.as_bytes()).unwrap();
            assert_eq!(back.page, page);
        }
    }

    #[test]
    fn empty_legacy_page_still_has_the_pro_title_row() {
        let (page, _) = migrate_legacy_page(&PageEngine::default());
        assert_eq!(page.rows.len(), 1);
    }

    #[test]
    fn every_legacy_face_has_an_id() {
        for k in FaceKind::ALL {
            assert!(!legacy_face_id(k).is_empty());
        }
    }
}
