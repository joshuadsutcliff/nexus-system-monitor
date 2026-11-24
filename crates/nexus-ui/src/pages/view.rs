//! Render view-model for a [`Page`] (Edit Page spec, PR 5 part 2). No egui here.
//!
//! [`resolve_page`] walks rows, columns, sections and tiles once and expands every sensor
//! pattern against the discovered sensors. The app calls it when the page changes or when
//! [`discovery_signature`] changes, never per frame (spec, risk 8). The draw path only reads
//! the result.
//!
//! Each tile with a face the legacy drawer knows gets an adapter [`DashboardTile`], so the
//! existing face drawing code draws it unchanged. A face without a legacy drawer (`gauge`, or
//! an unknown face id from a newer Nexus) has no adapter and draws a placeholder.

use super::model::{
    BindingRole, ColumnsConfig, NodeId, Page, PageMargin, RowKind, SensorSelector, Tile,
};
use super::patterns::{GroupTable, NamedGroups, Pattern};
use super::store::MAX_COLUMNS_PER_ROW;
use crate::faces::{DashboardTile, FaceKind, SensorDescriptor, SensorPath, TileFaceConfig};
use compact_str::CompactString;
use nexus_core::{LogicalProcessorClass, SystemSnapshot};
use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};

/// One concrete sensor and its short label.
pub type Member = (SensorPath, CompactString);

/// Which Dashboard overview card an `overview` tile draws (style `topic`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverviewTopic {
    Cpu,
    Memory,
    Gpu,
    StorageNetwork,
}

/// Everything the `gauge` face needs, resolved once.
#[derive(Debug, Clone, PartialEq)]
pub struct GaugeView {
    /// Lower end of the ring.
    pub from: f64,
    /// Upper end when there is no Total binding: the range maximum, or the sensor's default
    /// maximum when the range is automatic.
    pub to: f64,
    /// The Total binding's first member: its value is the maximum when present.
    pub total: Option<SensorPath>,
    /// The sensor color of the first Primary member (binding color or member color).
    /// `None` = the accent color.
    pub color: Option<[u8; 3]>,
    /// Color the ring by level (high is good) instead of the sensor color.
    pub level_colors: bool,
    /// Draw the plain-language host summary beside the ring.
    pub host_summary: bool,
    /// The first member is the health score sensor: the renderer uses the per-tick cached
    /// health report instead of scoring the snapshot again.
    pub health: bool,
}

/// Which smoothed app meter a strip member uses. Resolved once, so the draw path does no
/// string matching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeterKind {
    Cpu,
    Memory,
    Gpu,
    /// No smoothed meter: the level is the value over 100.
    Other,
}

/// One member of a `vfdRow` strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StripMeter {
    pub kind: MeterKind,
    pub unit: &'static str,
    /// The member's sensor color, `None` = the accent color.
    pub color: Option<[u8; 3]>,
}

/// The value unit of a sensor for meters and readouts: W, C, MHz, B/s, else %.
pub fn sensor_unit(sp: &SensorPath) -> &'static str {
    let m = sp.metric.as_str();
    if m == "watts" {
        "W"
    } else if m.contains("celsius") {
        "C"
    } else if m == "mhz" {
        "MHz"
    } else if m.ends_with("_bps") {
        "B/s"
    } else {
        "%"
    }
}

/// The axis unit of a sensor in a line chart: as [`sensor_unit`], but a metric that is not a
/// percentage has no unit.
pub fn chart_unit(sp: &SensorPath) -> &'static str {
    match sensor_unit(sp) {
        "%" => {
            let m = sp.metric.as_str();
            if m.contains("utilization") || m.contains("percent") || m.contains("residency") {
                "%"
            } else {
                ""
            }
        }
        u => u,
    }
}

/// Faces drawn by the page renderer itself rather than through a legacy `FaceKind` adapter.
/// Chosen from the face id and its declared style options at resolve time, so the draw path
/// does no string matching.
#[derive(Debug, Clone, PartialEq)]
pub enum PageFaceView {
    Gauge(GaugeView),
    Overview(OverviewTopic),
    /// `table` with view `top5`.
    TopProcesses,
    /// `vfdRow` with layout `strip`: members side by side, no card. One meter per member,
    /// parallel to `members`.
    VfdStrip(Vec<StripMeter>),
    /// `grid` with nested face `gauge`: one ring per member, `columns` wide. `maxima` is
    /// parallel to `members` (the range maximum, else the sensor's default maximum).
    GaugeGrid {
        columns: u8,
        from: f64,
        maxima: Vec<f64>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTile {
    /// The page tile id (stable across edits, so tile histories keep their key).
    pub id: NodeId,
    pub title: String,
    pub show_title: bool,
    /// Face id as stored in the page.
    pub face_id: String,
    /// Adapter for the legacy face drawer. `None` draws the placeholder.
    pub legacy: Option<DashboardTile>,
    /// Concrete members of the Primary bindings, in binding order.
    pub members: Vec<Member>,
    /// Concrete members of every binding (Primary, Total, LowPriority), for history recording.
    pub all_members: Vec<SensorPath>,
    /// The sensor the card subtitle describes (the legacy group form of the first Primary
    /// binding when it is a migrated group pattern).
    pub subtitle_path: Option<SensorPath>,
    /// Filled by the app after resolving (needs the snapshot); empty here.
    pub subtitle: String,
    /// Selectors that matched no sensor.
    pub missing: Vec<String>,
    /// Set for faces the page renderer draws itself (see [`PageFaceView`]).
    pub view: Option<PageFaceView>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedColumn {
    pub id: NodeId,
    pub weight: u8,
    /// Section ids, parallel to `sections`.
    pub section_ids: Vec<NodeId>,
    pub sections: Vec<Vec<ResolvedTile>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ResolvedRow {
    Title(String),
    Tiles(Vec<ResolvedColumn>),
}

impl ResolvedTile {
    /// True when the tile has sensor bindings but none of them matched a sensor. The face
    /// drawer would then substitute CPU data, so the renderer shows a Missing sensor line.
    pub fn all_sensors_missing(&self) -> bool {
        self.members.is_empty() && !self.missing.is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResolvedPage {
    pub rows: Vec<ResolvedRow>,
    /// Row ids, parallel to `rows`.
    pub row_ids: Vec<NodeId>,
    /// The page's outer margin setting (the renderer turns it into pixels per density).
    pub margin: PageMargin,
}

impl ResolvedPage {
    pub fn tiles(&self) -> impl Iterator<Item = &ResolvedTile> {
        self.rows
            .iter()
            .filter_map(|r| match r {
                ResolvedRow::Tiles(cols) => Some(cols),
                ResolvedRow::Title(_) => None,
            })
            .flatten()
            .flat_map(|c| &c.sections)
            .flatten()
    }
}

/// Inputs of a resolve: the discovered sensors, the named groups and the member labeler.
pub struct Discovery<'a> {
    pub sensors: &'a [SensorDescriptor],
    pub groups: &'a dyn NamedGroups,
    pub label: &'a dyn Fn(&SensorPath) -> CompactString,
}

/// Legacy face drawn for a page tile. `None` for faces with no legacy drawer.
pub fn legacy_face(tile: &Tile) -> Option<FaceKind> {
    Some(match tile.face.0.as_str() {
        "line" => FaceKind::CompressedHistoryGraph,
        "bar" => {
            if tile
                .face_config
                .style
                .get("orientation")
                .and_then(|v| v.as_str())
                == Some("horizontal")
            {
                FaceKind::HorizontalCompositionBar
            } else {
                FaceKind::BarChart
            }
        }
        "pie" => FaceKind::PieChart,
        "bigNumber" => FaceKind::KpiTextReadout,
        "vfdRow" => FaceKind::VfdSegmentedMeter,
        "grid" => FaceKind::FaceGrid,
        "table" => {
            let apps = tile.bindings.iter().any(|b| {
                matches!(&b.selector, SensorSelector::Exact { path } if path == "collection/applications/rows")
            });
            if apps {
                FaceKind::ApplicationsTable
            } else {
                FaceKind::ProcessTable
            }
        }
        "colorGrid" => FaceKind::ColorGrid,
        "clusterGrid" => FaceKind::ProcessorClusterGrid,
        "diskOcean" => FaceKind::DiskOceanMetaballs,
        "diskDefrag" => FaceKind::DiskDefragBlocks,
        "vectorTunnel" => FaceKind::VectorTunnelTempest,
        _ => return None,
    })
}

fn nested_legacy_face(id: &str) -> FaceKind {
    match id {
        "line" => FaceKind::CompressedHistoryGraph,
        "bar" => FaceKind::BarChart,
        "pie" => FaceKind::PieChart,
        "bigNumber" => FaceKind::KpiTextReadout,
        "colorGrid" => FaceKind::ColorGrid,
        "clusterGrid" => FaceKind::ProcessorClusterGrid,
        _ => FaceKind::VfdSegmentedMeter,
    }
}

/// Legacy group path for a migrated group pattern (inverse of `migrate::legacy_selector`), so
/// the card subtitle reads as before. `None` for any other pattern.
pub fn legacy_group_path(expr: &str) -> Option<SensorPath> {
    let mut it = expr.split('/');
    let (c, i, m) = (it.next()?, it.next()?, it.next()?);
    if it.next().is_some() || m.contains(char::is_whitespace) {
        return None;
    }
    let inst = match (c, i, m) {
        ("cpu", "core_*", _) => "[Group:AllCores]",
        ("cpu", "[P]", _) => "[P-Cluster]",
        ("cpu", "[E]", _) => "[E-Cluster]",
        ("disk", "*", _) => "[Group:AllDisks]",
        ("network", "*", _) => "[Group:AllInterfaces]",
        ("thermal", "*", "celsius") => "[Group:AllSensors]",
        ("soc", "media_*", "residency") => "[Group:MediaBlocks]",
        _ => return None,
    };
    Some(SensorPath::new(c, inst, m))
}

fn is_collection(path: &str) -> bool {
    path.starts_with("collection/")
}

/// Expands one selector. An exact path is one member labeled with its path (as the legacy
/// drawer did). A pattern matches the discovered concrete sensors (group pseudo-sensors such as
/// `network/[Group:AllInterfaces]/rx_bps` are skipped), in discovery order.
fn expand(selector: &SensorSelector, d: &Discovery<'_>) -> Vec<Member> {
    match selector {
        SensorSelector::Exact { path } => {
            if is_collection(path) {
                return Vec::new();
            }
            SensorPath::parse_str(path)
                .map(|sp| vec![(sp, CompactString::from(path.as_str()))])
                .unwrap_or_default()
        }
        SensorSelector::Pattern { expr } => {
            let Ok(p) = Pattern::parse(expr) else {
                return Vec::new();
            };
            let mut out: Vec<Member> = Vec::new();
            for s in d.sensors.iter().filter(|s| !s.path.is_group()) {
                if p.matches_path(&s.path, d.groups) && !out.iter().any(|(x, _)| x == &s.path) {
                    out.push((s.path.clone(), (d.label)(&s.path)));
                }
            }
            out
        }
    }
}

fn style_bool(tile: &Tile, key: &str, default: bool) -> bool {
    tile.face_config
        .style
        .get(key)
        .and_then(|v| v.as_bool())
        .unwrap_or(default)
}

fn style_f32(tile: &Tile, key: &str, default: f32) -> f32 {
    tile.face_config
        .style
        .get(key)
        .and_then(|v| v.as_f64())
        .map_or(default, |v| v as f32)
}

/// Resolves one tile.
pub fn resolve_tile(tile: &Tile, d: &Discovery<'_>) -> ResolvedTile {
    let mut members: Vec<Member> = Vec::new();
    let mut total: Vec<SensorPath> = Vec::new();
    let mut low: Vec<SensorPath> = Vec::new();
    let mut all: Vec<SensorPath> = Vec::new();
    let mut colors: HashMap<CompactString, [u8; 3]> = HashMap::new();
    let mut missing = Vec::new();
    let mut subtitle_path = None;

    for b in &tile.bindings {
        let expanded = expand(&b.selector, d);
        let is_coll = matches!(&b.selector, SensorSelector::Exact { path } if is_collection(path));
        if expanded.is_empty() && !is_coll {
            missing.push(match &b.selector {
                SensorSelector::Exact { path } => path.clone(),
                SensorSelector::Pattern { expr } => expr.clone(),
            });
        }
        if b.role == BindingRole::Primary && subtitle_path.is_none() && !is_coll {
            subtitle_path = match &b.selector {
                SensorSelector::Exact { path } => SensorPath::parse_str(path),
                SensorSelector::Pattern { expr } => legacy_group_path(expr),
            };
        }
        for (sp, _) in &expanded {
            let key = sp.as_path_string();
            let color = b.member_colors.get(&key).copied().or(b.color);
            if let Some(c) = color {
                colors.insert(CompactString::from(key), [c.r, c.g, c.b]);
            }
            all.push(sp.clone());
        }
        // A user label (rename) names the member of a single-sensor binding.
        let expanded = match (&b.label, expanded.as_slice()) {
            (Some(l), [(sp, _)]) => vec![(sp.clone(), CompactString::from(l.as_str()))],
            _ => expanded,
        };
        match b.role {
            BindingRole::Primary => members.extend(expanded),
            BindingRole::Total => total.extend(expanded.into_iter().map(|(sp, _)| sp)),
            BindingRole::LowPriority => low.extend(expanded.into_iter().map(|(sp, _)| sp)),
        }
    }

    let view = page_face_view(tile, total.first().cloned(), &members, &colors, d);
    let legacy = legacy_face(tile).map(|face| {
        let def = TileFaceConfig::default();
        let range = tile.face_config.range.unwrap_or_default();
        let has_range = tile.face_config.range.is_some();
        DashboardTile {
            id: CompactString::from(tile.id.as_str()),
            title: CompactString::from(tile.title.as_str()),
            face,
            sensors: members.iter().map(|(sp, _)| sp.clone()).collect(),
            col_span: 1,
            row_span: 1,
            config: TileFaceConfig {
                show_title: tile.show_title,
                show_legend: tile.face_config.legend.unwrap_or(def.show_legend),
                stacked: style_bool(tile, "stacked", def.stacked),
                smooth: style_bool(tile, "smooth", def.smooth),
                fill_opacity: style_f32(tile, "fillOpacity", def.fill_opacity),
                grid_lines: style_bool(tile, "gridLines", def.grid_lines),
                range_auto_y: if has_range {
                    range.auto
                } else {
                    def.range_auto_y
                },
                range_from: if has_range {
                    range.from
                } else {
                    def.range_from
                },
                range_to: if has_range { range.to } else { def.range_to },
                pie_start_angle: style_f32(tile, "startAngle", def.pie_start_angle),
                pie_end_angle: style_f32(tile, "endAngle", def.pie_end_angle),
                grid_columns: match &tile.face_config.columns {
                    Some(ColumnsConfig::Count { n }) => *n,
                    _ => def.grid_columns,
                },
                nested_face: tile
                    .face_config
                    .nested_face
                    .as_ref()
                    .map_or(def.nested_face, |f| nested_legacy_face(&f.0)),
                min_update_ms: u64::from(tile.min_update_ms),
                sensor_colors: colors,
                low_priority_sensors: low,
                total_sensors: total,
            },
        }
    });

    ResolvedTile {
        id: tile.id.clone(),
        title: tile.title.clone(),
        show_title: tile.show_title,
        face_id: tile.face.0.clone(),
        legacy,
        members,
        all_members: all,
        subtitle_path,
        subtitle: String::new(),
        missing,
        view,
    }
}

fn style_str<'a>(tile: &'a Tile, key: &str) -> Option<&'a str> {
    tile.face_config.style.get(key).and_then(|v| v.as_str())
}

/// The renderer-drawn view of a tile, from its face id and declared style options.
fn page_face_view(
    tile: &Tile,
    total: Option<SensorPath>,
    members: &[Member],
    colors: &HashMap<CompactString, [u8; 3]>,
    d: &Discovery<'_>,
) -> Option<PageFaceView> {
    use super::templates::style;
    match tile.face.0.as_str() {
        "gauge" => {
            let first = members.first().map(|(sp, _)| sp);
            let auto_max = first
                .and_then(|sp| d.sensors.iter().find(|s| &s.path == sp))
                .map(|s| f64::from(s.default_max))
                .filter(|m| *m > 0.0)
                .unwrap_or(100.0);
            let (from, to) = match tile.face_config.range {
                Some(r) if !r.auto && r.to > r.from => (r.from, r.to),
                _ => (0.0, auto_max),
            };
            let color = first.and_then(|sp| colors.get(sp.as_path_string().as_str()).copied());
            Some(PageFaceView::Gauge(GaugeView {
                from,
                to,
                total,
                color,
                level_colors: style_bool(tile, style::GAUGE_LEVEL_COLORS, false),
                host_summary: style_str(tile, style::GAUGE_CAPTION)
                    == Some(style::GAUGE_CAPTION_HOST_SUMMARY),
                health: first.is_some_and(|sp| {
                    (
                        sp.category.as_str(),
                        sp.instance.as_str(),
                        sp.metric.as_str(),
                    ) == ("health", "system", "score")
                }),
            }))
        }
        "overview" => Some(PageFaceView::Overview(
            match style_str(tile, style::OVERVIEW_TOPIC) {
                Some("memory") => OverviewTopic::Memory,
                Some("gpu") => OverviewTopic::Gpu,
                Some("storageNetwork") => OverviewTopic::StorageNetwork,
                _ => OverviewTopic::Cpu,
            },
        )),
        "table" if style_str(tile, style::TABLE_VIEW) == Some(style::TABLE_VIEW_TOP5) => {
            Some(PageFaceView::TopProcesses)
        }
        "vfdRow" if style_str(tile, style::VFD_LAYOUT) == Some(style::VFD_LAYOUT_STRIP) => {
            Some(PageFaceView::VfdStrip(
                members
                    .iter()
                    .map(|(sp, _)| {
                        let key = sp.as_path_string();
                        StripMeter {
                            kind: match key.as_str() {
                                "cpu/total/utilization" => MeterKind::Cpu,
                                "memory/system/used_percent" => MeterKind::Memory,
                                "gpu/0/utilization" => MeterKind::Gpu,
                                _ => MeterKind::Other,
                            },
                            unit: sensor_unit(sp),
                            color: colors.get(key.as_str()).copied(),
                        }
                    })
                    .collect(),
            ))
        }
        "grid"
            if tile
                .face_config
                .nested_face
                .as_ref()
                .is_some_and(|f| f.0 == "gauge") =>
        {
            let range = tile.face_config.range.filter(|r| !r.auto && r.to > r.from);
            let maxima = members
                .iter()
                .map(|(sp, _)| match range {
                    Some(r) => r.to,
                    None => d
                        .sensors
                        .iter()
                        .find(|s| &s.path == sp)
                        .map(|s| f64::from(s.default_max))
                        .filter(|m| *m > 0.0)
                        .unwrap_or(100.0),
                })
                .collect();
            Some(PageFaceView::GaugeGrid {
                columns: match &tile.face_config.columns {
                    Some(ColumnsConfig::Count { n }) if *n > 0 => (*n).min(6),
                    _ => 2,
                },
                from: range.map_or(0.0, |r| r.from),
                maxima,
            })
        }
        _ => None,
    }
}

/// Resolves a whole page. Rows of an unknown kind are skipped. Columns past the structure
/// limit are dropped (a checked page never has them).
pub fn resolve_page(page: &Page, d: &Discovery<'_>) -> ResolvedPage {
    let mut rows = Vec::with_capacity(page.rows.len());
    let mut row_ids = Vec::with_capacity(page.rows.len());
    for row in &page.rows {
        let resolved = match &row.kind {
            RowKind::Title { text } => ResolvedRow::Title(text.clone()),
            RowKind::Tiles => ResolvedRow::Tiles(
                row.columns
                    .iter()
                    .take(MAX_COLUMNS_PER_ROW)
                    .map(|c| ResolvedColumn {
                        id: c.id.clone(),
                        weight: c.weight.clamp(1, 12),
                        section_ids: c.sections.iter().map(|s| s.id.clone()).collect(),
                        sections: c
                            .sections
                            .iter()
                            .map(|s| s.tiles.iter().map(|t| resolve_tile(t, d)).collect())
                            .collect(),
                    })
                    .collect(),
            ),
            RowKind::Unknown => continue,
        };
        rows.push(resolved);
        row_ids.push(row.id.clone());
    }
    ResolvedPage {
        rows,
        row_ids,
        margin: page.margin,
    }
}

/// Widths of up to [`MAX_COLUMNS_PER_ROW`] weighted columns that share `avail` points with
/// `spacing` between them. Returns the widths and the column count used.
pub fn column_widths(
    weights: &[u8],
    avail: f32,
    spacing: f32,
) -> ([f32; MAX_COLUMNS_PER_ROW], usize) {
    let mut out = [0.0f32; MAX_COLUMNS_PER_ROW];
    let n = weights.len().min(MAX_COLUMNS_PER_ROW);
    if n == 0 {
        return (out, 0);
    }
    let sum: u32 = weights[..n]
        .iter()
        .map(|w| u32::from((*w).clamp(1, 12)))
        .sum();
    let content = (avail - spacing * (n as f32 - 1.0)).max(0.0);
    for (slot, w) in out.iter_mut().zip(&weights[..n]) {
        *slot = content * f32::from((*w).clamp(1, 12)) / sum as f32;
    }
    (out, n)
}

/// True when every column of a row has the same weight (the row can use equal columns).
pub fn equal_weights(cols: &[ResolvedColumn]) -> bool {
    cols.windows(2).all(|w| w[0].weight == w[1].weight)
}

/// A cheap fingerprint of everything a pattern can match: core ids and classes, disk,
/// interface, thermal sensor, media block and cluster names. Hashes in place, allocates
/// nothing. The app re-resolves the page only when this changes.
pub fn discovery_signature(snap: &SystemSnapshot) -> u64 {
    let mut h = DefaultHasher::new();
    for c in &snap.system.cores {
        c.core_index.hash(&mut h);
        c.class.hash(&mut h);
    }
    0xd15cu16.hash(&mut h);
    for d in &snap.disks {
        d.bsd_name.as_str().hash(&mut h);
    }
    0x4e37u16.hash(&mut h);
    for n in &snap.networks {
        n.interface.as_str().hash(&mut h);
    }
    0x7e44u16.hash(&mut h);
    for t in &snap.hardware_telemetry.thermals.sensors {
        t.name.as_str().hash(&mut h);
    }
    0x3ed1u16.hash(&mut h);
    for m in &snap.hardware_telemetry.soc_power.media_blocks {
        m.id.as_str().hash(&mut h);
        m.label.as_str().hash(&mut h);
    }
    0xc105u16.hash(&mut h);
    for c in &snap.hardware_telemetry.soc_power.cluster_clocks {
        c.cluster_name.as_str().hash(&mut h);
    }
    h.finish()
}

/// Named groups `P` and `E`: the performance and efficiency core instances (`core_N`).
pub fn core_groups(snap: &SystemSnapshot) -> GroupTable {
    let mut t: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for c in &snap.system.cores {
        let key = match c.class {
            LogicalProcessorClass::Performance => "P",
            LogicalProcessorClass::Efficiency => "E",
            _ => continue,
        };
        t.entry(key.to_string())
            .or_default()
            .push(format!("core_{}", c.core_index));
    }
    GroupTable(t)
}

/// Short member label, as the legacy group expansion gave it: `P3`/`E4`/`C2` for cores, the
/// instance name for disks, interfaces and thermal sensors, the block label for media blocks.
pub fn legacy_member_label(sp: &SensorPath, snap: &SystemSnapshot) -> CompactString {
    let inst = sp.instance.as_str();
    match sp.category.as_str() {
        "cpu" => {
            if let Some(idx) = inst
                .strip_prefix("core_")
                .and_then(|n| n.parse::<u32>().ok())
            {
                let tag = snap
                    .system
                    .cores
                    .iter()
                    .find(|c| c.core_index == idx)
                    .map_or("C", |c| match c.class {
                        LogicalProcessorClass::Performance => "P",
                        LogicalProcessorClass::Efficiency => "E",
                        _ => "C",
                    });
                return CompactString::from(format!("{tag}{idx}"));
            }
        }
        "disk" | "network" | "thermal" => return CompactString::from(inst),
        "soc" => {
            if let Some(id) = inst.strip_prefix("media_")
                && let Some(m) = snap
                    .hardware_telemetry
                    .soc_power
                    .media_blocks
                    .iter()
                    .find(|m| m.id.as_str() == id)
            {
                return m.label.clone();
            }
        }
        _ => {}
    }
    CompactString::from(sp.as_path_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::faces::{PageEngine, ValueKind};
    use crate::pages::migrate::migrate_legacy_page;
    use crate::pages::model::{FaceId, NodeId, Rgb, SensorBinding};

    fn d(path: &str) -> SensorDescriptor {
        SensorDescriptor {
            path: SensorPath::parse_str(path).expect("path"),
            label: CompactString::from(path),
            unit: CompactString::const_new("%"),
            default_max: 100,
            kind: ValueKind::Numeric,
        }
    }

    fn fake_sensors() -> Vec<SensorDescriptor> {
        [
            "cpu/total/utilization",
            "cpu/[Group:AllCores]/utilization",
            "cpu/core_0/utilization",
            "cpu/core_1/utilization",
            "cpu/core_2/utilization",
            "network/[Group:AllInterfaces]/rx_bps",
            "network/en0/rx_bps",
            "network/en0/tx_bps",
            "network/lo0/rx_bps",
        ]
        .iter()
        .map(|p| d(p))
        .collect()
    }

    fn label(sp: &SensorPath) -> CompactString {
        CompactString::from(format!("L:{}", sp.instance))
    }

    fn groups() -> GroupTable {
        let mut t = BTreeMap::new();
        t.insert(
            "P".to_string(),
            vec!["core_0".to_string(), "core_1".to_string()],
        );
        GroupTable(t)
    }

    fn binding(selector: SensorSelector, role: BindingRole, color: Option<Rgb>) -> SensorBinding {
        SensorBinding {
            id: NodeId::random(),
            selector,
            role,
            label: None,
            color,
            member_colors: BTreeMap::new(),
        }
    }

    #[test]
    fn default_legacy_page_resolves_to_the_same_drawable_tiles() {
        let legacy = PageEngine::new_default_summary();
        let (page, _) = migrate_legacy_page(&legacy);
        let sensors = fake_sensors();
        let g = groups();
        let disc = Discovery {
            sensors: &sensors,
            groups: &g,
            label: &label,
        };
        let view = resolve_page(&page, &disc);
        assert!(matches!(&view.rows[0], ResolvedRow::Title(t) if t == "Pro Telemetry Workspace"));
        let tiles: Vec<&ResolvedTile> = view.tiles().collect();
        assert_eq!(tiles.len(), legacy.tiles.len());
        for (rt, lt) in tiles.iter().zip(&legacy.tiles) {
            let a = rt.legacy.as_ref().expect("every legacy face has a drawer");
            assert_eq!(a.face, lt.face, "{}", lt.title);
            assert_eq!(a.title, lt.title);
            assert_eq!(a.sensors, lt.sensors, "{}", lt.title);
            // Every config field the drawer reads comes back unchanged.
            let mut want = lt.config.clone();
            if lt.face == FaceKind::HorizontalCompositionBar {
                want.stacked = true; // the migration sets style.stacked for the composition bar
            }
            assert_eq!(a.config, want, "{}", lt.title);
            assert_eq!(rt.subtitle_path.as_ref(), lt.sensors.first());
        }
        // Layout: three paired rows of two equal columns.
        let paired = view
            .rows
            .iter()
            .filter(|r| matches!(r, ResolvedRow::Tiles(c) if c.len() == 2 && equal_weights(c)))
            .count();
        assert_eq!(paired, 3);
    }

    #[test]
    fn dashboard_template_tiles_resolve_to_renderer_views() {
        use crate::pages::templates::dashboard_template_rows;
        let page = Page {
            rows: dashboard_template_rows(),
            ..Page::default()
        };
        let sensors: Vec<SensorDescriptor> = [
            "cpu/total/utilization",
            "memory/system/used_percent",
            "gpu/0/utilization",
            "health/system/score",
        ]
        .iter()
        .map(|p| d(p))
        .collect();
        let g = groups();
        let disc = Discovery {
            sensors: &sensors,
            groups: &g,
            label: &label,
        };
        let view = resolve_page(&page, &disc);
        let tiles: Vec<&ResolvedTile> = view.tiles().collect();
        assert_eq!(tiles.len(), 7);
        // Meter strip: three members named by the binding labels, nothing missing.
        let Some(PageFaceView::VfdStrip(meters)) = &tiles[0].view else {
            panic!("meter strip view expected, got {:?}", tiles[0].view);
        };
        assert_eq!(
            meters.iter().map(|m| m.kind).collect::<Vec<_>>(),
            vec![MeterKind::Cpu, MeterKind::Memory, MeterKind::Gpu],
            "meter kinds resolve once from the sensor paths"
        );
        assert!(meters.iter().all(|m| m.unit == "%"));
        let labels: Vec<&str> = tiles[0].members.iter().map(|(_, l)| l.as_str()).collect();
        assert_eq!(labels, ["CPU LOAD", "MEMORY USED", "GPU ACTIVE"]);
        assert!(tiles[0].missing.is_empty());
        // Health gauge on the health score sensor, fixed 0..100 range, level colors.
        match &tiles[1].view {
            Some(PageFaceView::Gauge(g)) => {
                assert_eq!((g.from, g.to), (0.0, 100.0));
                assert!(g.level_colors && g.host_summary);
                assert!(g.total.is_none());
            }
            other => panic!("gauge expected, got {other:?}"),
        }
        assert_eq!(
            tiles[1].members[0].0,
            SensorPath::new("health", "system", "score")
        );
        let topics: Vec<_> = tiles[2..6].iter().map(|t| t.view.clone()).collect();
        assert_eq!(
            topics,
            [
                Some(PageFaceView::Overview(OverviewTopic::Cpu)),
                Some(PageFaceView::Overview(OverviewTopic::Memory)),
                Some(PageFaceView::Overview(OverviewTopic::Gpu)),
                Some(PageFaceView::Overview(OverviewTopic::StorageNetwork)),
            ]
        );
        assert_eq!(tiles[6].view, Some(PageFaceView::TopProcesses));
        assert!(tiles[6].missing.is_empty());
    }

    #[test]
    fn gauge_uses_the_total_binding_and_migrated_faces_keep_no_view() {
        let tile = Tile {
            face: FaceId("gauge".into()),
            bindings: vec![
                binding(
                    SensorSelector::Exact {
                        path: "cpu/core_0/utilization".into(),
                    },
                    BindingRole::Primary,
                    Some(Rgb { r: 1, g: 2, b: 3 }),
                ),
                binding(
                    SensorSelector::Exact {
                        path: "cpu/total/utilization".into(),
                    },
                    BindingRole::Total,
                    None,
                ),
            ],
            ..Tile::default()
        };
        let sensors = fake_sensors();
        let g = groups();
        let disc = Discovery {
            sensors: &sensors,
            groups: &g,
            label: &label,
        };
        let rt = resolve_tile(&tile, &disc);
        match rt.view {
            Some(PageFaceView::Gauge(g)) => {
                assert_eq!(
                    g.total,
                    Some(SensorPath::new("cpu", "total", "utilization"))
                );
                assert!(!g.level_colors && !g.host_summary);
                assert_eq!(
                    g.color,
                    Some([1, 2, 3]),
                    "the binding color reaches the ring"
                );
                assert_eq!(
                    (g.from, g.to),
                    (0.0, 100.0),
                    "automatic range: sensor maximum"
                );
            }
            other => panic!("gauge expected, got {other:?}"),
        }
        // A plain vfdRow and table (migrated tiles) keep the legacy drawer.
        let (page, _) = migrate_legacy_page(&PageEngine::new_default_summary());
        let view = resolve_page(&page, &disc);
        assert!(view.tiles().all(|t| t.view.is_none()));
    }

    #[test]
    fn patterns_expand_against_discovery_and_skip_group_pseudo_sensors() {
        let sensors = fake_sensors();
        let g = groups();
        let disc = Discovery {
            sensors: &sensors,
            groups: &g,
            label: &label,
        };
        let tile = Tile {
            face: FaceId("line".into()),
            bindings: vec![
                binding(
                    SensorSelector::Pattern {
                        expr: "network/*/rx_bps".into(),
                    },
                    BindingRole::Primary,
                    Some(Rgb { r: 1, g: 2, b: 3 }),
                ),
                binding(
                    SensorSelector::Pattern {
                        expr: "cpu/[P]/utilization".into(),
                    },
                    BindingRole::LowPriority,
                    None,
                ),
                binding(
                    SensorSelector::Pattern {
                        expr: "disk/*/read_bps".into(),
                    },
                    BindingRole::Total,
                    None,
                ),
            ],
            ..Tile::default()
        };
        let rt = resolve_tile(&tile, &disc);
        let names: Vec<String> = rt.members.iter().map(|(p, _)| p.as_path_string()).collect();
        assert_eq!(names, vec!["network/en0/rx_bps", "network/lo0/rx_bps"]);
        assert_eq!(rt.members[0].1, "L:en0");
        let a = rt.legacy.clone().expect("line has a drawer");
        assert_eq!(a.face, FaceKind::CompressedHistoryGraph);
        // A pattern color covers every member (the group-color gap in the old renderer).
        assert_eq!(a.config.sensor_colors.len(), 2);
        assert_eq!(a.config.sensor_colors["network/lo0/rx_bps"], [1, 2, 3]);
        assert_eq!(
            a.config.low_priority_sensors,
            vec![
                SensorPath::new("cpu", "core_0", "utilization"),
                SensorPath::new("cpu", "core_1", "utilization")
            ]
        );
        assert_eq!(rt.missing, vec!["disk/*/read_bps".to_string()]);
        assert!(!rt.all_sensors_missing());
        let only_missing = Tile {
            face: FaceId("vfdRow".into()),
            bindings: vec![binding(
                SensorSelector::Pattern {
                    expr: "thermal/*/celsius".into(),
                },
                BindingRole::Primary,
                None,
            )],
            ..Tile::default()
        };
        assert!(resolve_tile(&only_missing, &disc).all_sensors_missing());
        assert_eq!(
            rt.subtitle_path,
            Some(SensorPath::new(
                "network",
                "[Group:AllInterfaces]",
                "rx_bps"
            ))
        );
        assert_eq!(rt.all_members.len(), 4);
    }

    #[test]
    fn member_color_overrides_the_pattern_color() {
        let sensors = fake_sensors();
        let disc = Discovery {
            sensors: &sensors,
            groups: &super::super::patterns::NoGroups,
            label: &label,
        };
        let mut b = binding(
            SensorSelector::Pattern {
                expr: "cpu/core_*/utilization".into(),
            },
            BindingRole::Primary,
            Some(Rgb { r: 9, g: 9, b: 9 }),
        );
        b.member_colors
            .insert("cpu/core_1/utilization".into(), Rgb { r: 7, g: 7, b: 7 });
        let tile = Tile {
            face: FaceId("vfdRow".into()),
            bindings: vec![b],
            ..Tile::default()
        };
        let a = resolve_tile(&tile, &disc).legacy.expect("adapter");
        assert_eq!(a.config.sensor_colors["cpu/core_0/utilization"], [9, 9, 9]);
        assert_eq!(a.config.sensor_colors["cpu/core_1/utilization"], [7, 7, 7]);
        assert_eq!(a.sensors.len(), 3);
    }

    #[test]
    fn gauge_and_unknown_faces_have_no_legacy_drawer_but_keep_bindings() {
        for face in ["gauge", "fromTheFuture"] {
            let tile = Tile {
                face: FaceId(face.into()),
                bindings: vec![binding(
                    SensorSelector::Exact {
                        path: "cpu/total/utilization".into(),
                    },
                    BindingRole::Primary,
                    None,
                )],
                ..Tile::default()
            };
            let disc = Discovery {
                sensors: &[],
                groups: &super::super::patterns::NoGroups,
                label: &label,
            };
            let rt = resolve_tile(&tile, &disc);
            assert!(rt.legacy.is_none());
            assert!(!rt.all_sensors_missing(), "exact paths always resolve");
            assert_eq!(rt.members.len(), 1);
        }
    }

    #[test]
    fn units_resolve_from_the_metric_name() {
        let u = |p: &str| sensor_unit(&SensorPath::parse_str(p).expect("path"));
        let c = |p: &str| chart_unit(&SensorPath::parse_str(p).expect("path"));
        assert_eq!(u("disk/disk0/read_bps"), "B/s");
        assert_eq!(u("network/en0/tx_bps"), "B/s");
        assert_eq!(u("soc/package/watts"), "W");
        assert_eq!(u("cpu/total/utilization"), "%");
        assert_eq!(c("disk/disk0/write_bps"), "B/s");
        assert_eq!(c("cpu/total/utilization"), "%");
        assert_eq!(c("gpu/0/mhz"), "MHz");
        assert_eq!(c("system/load/avg_1m"), "");
    }

    #[test]
    fn nested_gauge_in_a_grid_resolves_to_rings_and_health_gauge_is_flagged() {
        let grid = Tile {
            face: FaceId("grid".into()),
            face_config: crate::pages::model::FaceConfig {
                nested_face: Some(FaceId("gauge".into())),
                ..Default::default()
            },
            bindings: vec![binding(
                SensorSelector::Exact {
                    path: "cpu/total/utilization".into(),
                },
                BindingRole::Primary,
                None,
            )],
            ..Tile::default()
        };
        let disc = Discovery {
            sensors: &[],
            groups: &super::super::patterns::NoGroups,
            label: &label,
        };
        let rt = resolve_tile(&grid, &disc);
        assert_eq!(
            rt.view,
            Some(PageFaceView::GaugeGrid {
                columns: 2,
                from: 0.0,
                maxima: vec![100.0]
            })
        );
        let health = Tile {
            face: FaceId("gauge".into()),
            bindings: vec![binding(
                SensorSelector::Exact {
                    path: "health/system/score".into(),
                },
                BindingRole::Primary,
                None,
            )],
            ..Tile::default()
        };
        let Some(PageFaceView::Gauge(g)) = resolve_tile(&health, &disc).view else {
            panic!("gauge view expected");
        };
        assert!(g.health);
    }

    #[test]
    fn tables_map_back_by_collection_binding() {
        let mut engine = PageEngine::default();
        for face in [FaceKind::ProcessTable, FaceKind::ApplicationsTable] {
            engine.tiles.push(crate::faces::DashboardTile {
                id: CompactString::const_new("t"),
                title: CompactString::const_new("T"),
                face,
                sensors: Vec::new(),
                col_span: 2,
                row_span: 1,
                config: TileFaceConfig::default(),
            });
        }
        let (page, _) = migrate_legacy_page(&engine);
        let disc = Discovery {
            sensors: &[],
            groups: &super::super::patterns::NoGroups,
            label: &label,
        };
        let view = resolve_page(&page, &disc);
        let faces: Vec<FaceKind> = view
            .tiles()
            .map(|t| t.legacy.as_ref().expect("adapter").face)
            .collect();
        assert_eq!(
            faces,
            vec![FaceKind::ProcessTable, FaceKind::ApplicationsTable]
        );
        assert!(
            view.tiles()
                .all(|t| t.members.is_empty() && t.missing.is_empty() && !t.all_sensors_missing())
        );
    }

    #[test]
    fn column_widths_follow_weights() {
        let (w, n) = column_widths(&[1, 2, 1], 408.0, 4.0);
        assert_eq!(n, 3);
        assert!((w[0] - 100.0).abs() < 1e-3);
        assert!((w[1] - 200.0).abs() < 1e-3);
        assert!((w[2] - 100.0).abs() < 1e-3);
        let (_, n) = column_widths(&[1; 9], 100.0, 0.0);
        assert_eq!(n, MAX_COLUMNS_PER_ROW);
        let (w, n) = column_widths(&[0, 0], 10.0, 20.0);
        assert_eq!(n, 2);
        assert_eq!(w[0], 0.0, "never negative");
        assert_eq!(column_widths(&[], 100.0, 4.0).1, 0);
    }

    #[test]
    fn legacy_group_path_inverts_the_migration() {
        use crate::pages::migrate::legacy_selector;
        for (c, i, m) in [
            ("cpu", "[Group:AllCores]", "utilization"),
            ("cpu", "[P-Cluster]", "utilization"),
            ("network", "[Group:AllInterfaces]", "rx_bps"),
            ("disk", "[Group:AllDisks]", "read_bps"),
            ("thermal", "[Group:AllSensors]", "celsius"),
            ("soc", "[Group:MediaBlocks]", "residency"),
        ] {
            let SensorSelector::Pattern { expr } = legacy_selector(&SensorPath::new(c, i, m))
            else {
                panic!("group became a pattern");
            };
            assert_eq!(legacy_group_path(&expr), Some(SensorPath::new(c, i, m)));
        }
        assert_eq!(legacy_group_path("network/en*/rx_bps"), None);
    }

    #[test]
    fn discovery_signature_changes_only_with_matchable_names() {
        let a = SystemSnapshot::new_empty(1, 1);
        let mut b = SystemSnapshot::new_empty(2, 99);
        assert_eq!(discovery_signature(&a), discovery_signature(&b));
        let metric = b.hardware_telemetry.soc_power.cpu_watts;
        b.hardware_telemetry
            .thermals
            .sensors
            .push(nexus_core::ThermalSensorReading {
                name: CompactString::const_new("tdie1"),
                celsius: metric,
            });
        assert_ne!(discovery_signature(&a), discovery_signature(&b));
    }
}
