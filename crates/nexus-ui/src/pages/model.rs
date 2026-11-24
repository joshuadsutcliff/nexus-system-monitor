//! On-disk page model, schema version 1. Pure types and pure (de)serialize helpers.
//! No file I/O. See the Edit Page spec, "Data model" and "Serde rules".

use crate::faces::TableColumnConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};

pub const PAGE_FORMAT: &str = "nexus.page";
pub const PAGE_SCHEMA_VERSION: u32 = 1;

#[allow(clippy::trivially_copy_pass_by_ref)] // serde passes a reference
fn is_zero(v: &u32) -> bool {
    *v == 0
}

const BASE32: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// 12 base32 characters from std's randomly seeded hasher. Never derived from a count.
fn random_id12() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut h = RandomState::new().build_hasher();
    h.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    if let Ok(d) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        h.write_u128(d.as_nanos());
    }
    let mut bits = h.finish();
    (0..12)
        .map(|_| {
            let c = BASE32[(bits & 31) as usize] as char;
            bits >>= 5;
            c
        })
        .collect()
}

macro_rules! id_newtype {
    ($(#[$m:meta])* $name:ident, $prefix:expr) => {
        $(#[$m])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);
        impl $name {
            pub fn random() -> Self {
                Self(format!("{}{}", $prefix, random_id12()))
            }
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        impl Default for $name {
            fn default() -> Self {
                Self::random()
            }
        }
    };
}

id_newtype!(
    /// Stable page slug, for example `dashboard` or `p-...`.
    PageId,
    "p-"
);
id_newtype!(
    /// Random node id for rows, columns, sections, tiles and bindings.
    NodeId,
    ""
);

/// String key for a face. A newtype so a file naming an unknown face still parses.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FaceId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TemplateId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// Envelope. No `default`: `format`, `version` and `page` are required, so `{}` fails.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageFile {
    pub format: String,
    pub version: u32,
    pub page: Page,
    #[serde(
        default,
        rename = "exportedBy",
        skip_serializing_if = "Option::is_none"
    )]
    pub exported_by: Option<String>,
}

impl PageFile {
    pub fn new(page: Page) -> Self {
        Self {
            format: PAGE_FORMAT.to_string(),
            version: PAGE_SCHEMA_VERSION,
            page,
            exported_by: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Page {
    pub id: PageId,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<TemplateId>,
    /// Revision of the template rows this page already holds. A one-time page upgrade adds
    /// newer template rows and raises it (see `templates::upgrade_from_template`). 0 = none.
    #[serde(skip_serializing_if = "is_zero")]
    pub template_revision: u32,
    pub margin: PageMargin,
    pub load: LoadMode,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum PageMargin {
    None,
    Small,
    #[default]
    Large,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum LoadMode {
    OnStart,
    #[default]
    #[serde(other)]
    OnDemand,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Row {
    pub id: NodeId,
    pub kind: RowKind,
    pub height: RowHeight,
    pub columns: Vec<Column>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RowKind {
    #[default]
    Tiles,
    Title {
        text: String,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RowHeight {
    #[default]
    Auto,
    Fixed {
        px: u16,
    },
    Fill,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Column {
    pub id: NodeId,
    /// Relative width, 1..=12 (range is checked at import, not by serde).
    pub weight: u8,
    pub sections: Vec<Section>,
}

impl Default for Column {
    fn default() -> Self {
        Self {
            id: NodeId::default(),
            weight: 1,
            sections: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Section {
    pub id: NodeId,
    pub tiles: Vec<Tile>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tile {
    pub id: NodeId,
    pub title: String,
    pub show_title: bool,
    pub face: FaceId,
    pub bindings: Vec<SensorBinding>,
    pub face_config: FaceConfig,
    /// 0 = every sample.
    pub min_update_ms: u32,
}

impl Default for Tile {
    fn default() -> Self {
        Self {
            id: NodeId::default(),
            title: String::new(),
            show_title: true,
            face: FaceId::default(),
            bindings: Vec::new(),
            face_config: FaceConfig::default(),
            min_update_ms: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SensorBinding {
    pub id: NodeId,
    pub selector: SensorSelector,
    pub role: BindingRole,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// `None` = automatic palette color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Rgb>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub member_colors: BTreeMap<String, Rgb>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum BindingRole {
    #[default]
    Primary,
    Total,
    LowPriority,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SensorSelector {
    Exact { path: String },
    Pattern { expr: String },
}

impl Default for SensorSelector {
    fn default() -> Self {
        Self::Exact {
            path: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct FaceConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<RangeConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<ColumnsConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nested_face: Option<FaceId>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub style: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RangeConfig {
    pub auto: bool,
    pub from: f64,
    pub to: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ColumnsConfig {
    /// Grid faces; 0 = auto.
    Count {
        n: u8,
    },
    Table {
        columns: Vec<TableColumnConfig>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PageParseError {
    #[error("not a valid page file: {0}")]
    Json(String),
    #[error("not a Nexus page file")]
    WrongFormat,
    #[error("unsupported page version {0}")]
    BadVersion(u32),
    #[error("This page needs a newer Nexus.")]
    NewerVersion,
}

/// Strict, staged envelope parse (spec, "Export and import" steps 2 to 5): valid JSON, then
/// `format`, then `version`, then the typed parse. A file from a newer Nexus fails with
/// [`PageParseError::NewerVersion`] even when its page data no longer fits this version's
/// types. Rejects `{}`, a wrong `format` and an out-of-range or non-integer `version`.
pub fn parse_page_file(bytes: &[u8]) -> Result<PageFile, PageParseError> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| PageParseError::Json(e.to_string()))?;
    check_envelope(&value)?;
    serde_json::from_value(value).map_err(|e| PageParseError::Json(e.to_string()))
}

/// Steps 3 and 4 on the untyped JSON: `format` is `"nexus.page"` and `version` is an integer
/// from 1 to [`PAGE_SCHEMA_VERSION`]. A larger integer is a newer file.
fn check_envelope(value: &serde_json::Value) -> Result<(), PageParseError> {
    match value.get("format") {
        Some(serde_json::Value::String(f)) if f == PAGE_FORMAT => {}
        _ => return Err(PageParseError::WrongFormat),
    }
    match value.get("version").and_then(serde_json::Value::as_u64) {
        Some(v) if v > u64::from(PAGE_SCHEMA_VERSION) => Err(PageParseError::NewerVersion),
        Some(v) if v >= 1 => Ok(()),
        _ => Err(PageParseError::BadVersion(0)),
    }
}

pub fn page_file_to_json(file: &PageFile) -> Result<String, PageParseError> {
    serde_json::to_string_pretty(file).map_err(|e| PageParseError::Json(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const GOLDEN: &str = r#"{
  "format": "nexus.page",
  "version": 1,
  "page": {
    "id": "dashboard",
    "title": "Dashboard",
    "icon": "gauge",
    "template": "builtin.dashboard",
    "margin": "large",
    "load": "onStart",
    "rows": [
      { "id": "r1", "kind": { "type": "tiles" }, "height": { "type": "auto" },
        "columns": [
          { "id": "c1", "weight": 1, "sections": [
            { "id": "s1", "tiles": [
              { "id": "t1", "title": "CPU", "showTitle": true, "face": "line",
                "minUpdateMs": 0,
                "bindings": [
                  { "id": "b1", "role": "primary",
                    "selector": { "type": "exact", "path": "cpu/total/utilization" },
                    "color": { "r": 49, "g": 91, "b": 239 } }
                ],
                "faceConfig": { "legend": false, "range": { "auto": true, "from": 0, "to": 100 } } }
            ] }
          ] }
        ] },
      { "id": "r2", "kind": { "type": "title", "text": "Network" }, "height": { "type": "auto" }, "columns": [] }
    ]
  }
}"#;

    fn norm(v: Value) -> Value {
        match v {
            Value::Number(n) => json!(n.as_f64()),
            Value::Array(a) => Value::Array(a.into_iter().map(norm).collect()),
            Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, norm(v))).collect()),
            other => other,
        }
    }

    #[test]
    fn golden_fixture_roundtrips_to_equal_value() {
        let file = parse_page_file(GOLDEN.as_bytes()).expect("golden parses");
        assert_eq!(file.page.id.as_str(), "dashboard");
        assert_eq!(file.page.load, LoadMode::OnStart);
        assert_eq!(file.page.rows.len(), 2);
        assert_eq!(
            file.page.rows[1].kind,
            RowKind::Title {
                text: "Network".into()
            }
        );
        let tile = &file.page.rows[0].columns[0].sections[0].tiles[0];
        assert_eq!(
            tile.bindings[0].color,
            Some(Rgb {
                r: 49,
                g: 91,
                b: 239
            })
        );
        let again: Value = serde_json::to_value(&file).unwrap();
        let original: Value = serde_json::from_str(GOLDEN).unwrap();
        // f64 fields serialize as `0.0`; compare numbers by value, not by int/float repr.
        assert_eq!(norm(again), norm(original));
        // Text round trip too.
        let reparsed = parse_page_file(page_file_to_json(&file).unwrap().as_bytes()).unwrap();
        assert_eq!(reparsed, file);
    }

    #[test]
    fn unit_enums_are_plain_strings_and_data_enums_are_tagged() {
        assert_eq!(
            serde_json::to_value(PageMargin::Small).unwrap(),
            json!("small")
        );
        assert_eq!(
            serde_json::to_value(LoadMode::OnStart).unwrap(),
            json!("onStart")
        );
        assert_eq!(
            serde_json::to_value(BindingRole::LowPriority).unwrap(),
            json!("lowPriority")
        );
        assert_eq!(
            serde_json::to_value(RowHeight::Fixed { px: 40 }).unwrap(),
            json!({"type": "fixed", "px": 40})
        );
        assert_eq!(
            serde_json::to_value(SensorSelector::Pattern {
                expr: "a/*/b".into()
            })
            .unwrap(),
            json!({"type": "pattern", "expr": "a/*/b"})
        );
        assert_eq!(
            serde_json::to_value(ColumnsConfig::Count { n: 3 }).unwrap(),
            json!({"type": "count", "n": 3})
        );
    }

    #[test]
    fn empty_object_and_missing_envelope_fields_are_rejected() {
        assert!(parse_page_file(b"{}").is_err());
        assert!(parse_page_file(br#"{"format":"nexus.page","version":1}"#).is_err());
        assert!(parse_page_file(br#"{"format":"nexus.page","page":{}}"#).is_err());
        assert!(parse_page_file(br#"{"version":1,"page":{}}"#).is_err());
        assert!(parse_page_file(b"").is_err());
        assert!(parse_page_file(b"\xff\xfe").is_err());
    }

    #[test]
    fn wrong_format_and_versions_are_rejected() {
        let p = |f: &str, v: u32| {
            format!(r#"{{"format":"{f}","version":{v},"page":{{}}}}"#).into_bytes()
        };
        assert_eq!(
            parse_page_file(&p("other", 1)),
            Err(PageParseError::WrongFormat)
        );
        assert_eq!(
            parse_page_file(&p("nexus.page", 0)),
            Err(PageParseError::BadVersion(0))
        );
        assert_eq!(
            parse_page_file(&p("nexus.page", 2)),
            Err(PageParseError::NewerVersion)
        );
        assert!(parse_page_file(&p("nexus.page", 1)).is_ok());
    }

    #[test]
    fn page_body_tolerates_missing_and_unknown_fields() {
        let f = parse_page_file(
            br#"{"format":"nexus.page","version":1,"page":{"title":"X","future":1,
            "rows":[{"kind":{"type":"wizard"},"columns":[{"sections":[{"tiles":[{"face":"zzz"}]}]}]}]}}"#,
        )
        .unwrap();
        let row = &f.page.rows[0];
        assert_eq!(row.kind, RowKind::Unknown);
        assert_eq!(row.columns[0].weight, 1);
        let tile = &row.columns[0].sections[0].tiles[0];
        assert!(tile.show_title);
        assert_eq!(tile.face, FaceId("zzz".into()));
        assert_eq!(f.page.margin, PageMargin::Large);
    }

    #[test]
    fn unknown_load_mode_falls_back_to_on_demand() {
        let f =
            parse_page_file(br#"{"format":"nexus.page","version":1,"page":{"load":"sometimes"}}"#)
                .unwrap();
        assert_eq!(f.page.load, LoadMode::OnDemand);
    }

    #[test]
    fn full_page_roundtrips_with_every_variant() {
        let mut style = BTreeMap::new();
        style.insert("stacked".to_string(), json!(true));
        style.insert("fillOpacity".to_string(), json!(0.4));
        let mut member_colors = BTreeMap::new();
        member_colors.insert("network/en0/rx_bps".to_string(), Rgb { r: 1, g: 2, b: 3 });
        let tile = Tile {
            id: NodeId("t".into()),
            title: "Net".into(),
            show_title: false,
            face: FaceId("grid".into()),
            bindings: vec![
                SensorBinding {
                    id: NodeId("b1".into()),
                    selector: SensorSelector::Pattern {
                        expr: "network/*/rx_bps !network/[total]/*".into(),
                    },
                    role: BindingRole::Total,
                    label: Some("All".into()),
                    color: Some(Rgb { r: 9, g: 8, b: 7 }),
                    member_colors,
                },
                SensorBinding::default(),
            ],
            face_config: FaceConfig {
                legend: Some(true),
                range: Some(RangeConfig {
                    auto: false,
                    from: 1.5,
                    to: 9.5,
                }),
                columns: Some(ColumnsConfig::Count { n: 4 }),
                nested_face: Some(FaceId("line".into())),
                style,
            },
            min_update_ms: 500,
        };
        let page = Page {
            id: PageId("p1".into()),
            title: "T".into(),
            icon: None,
            template: Some(TemplateId("builtin.network".into())),
            template_revision: 3,
            margin: PageMargin::None,
            load: LoadMode::OnStart,
            rows: vec![
                Row {
                    id: NodeId("r".into()),
                    kind: RowKind::Tiles,
                    height: RowHeight::Fixed { px: 120 },
                    columns: vec![Column {
                        id: NodeId("c".into()),
                        weight: 12,
                        sections: vec![Section {
                            id: NodeId("s".into()),
                            tiles: vec![tile],
                        }],
                    }],
                },
                Row {
                    id: NodeId("r2".into()),
                    kind: RowKind::Title { text: "Hi".into() },
                    height: RowHeight::Fill,
                    columns: vec![],
                },
            ],
        };
        let mut file = PageFile::new(page);
        file.exported_by = Some("nexus 0.9.1".into());
        let json = page_file_to_json(&file).unwrap();
        assert_eq!(parse_page_file(json.as_bytes()).unwrap(), file);
        assert!(json.contains("\"exportedBy\""));
    }

    #[test]
    fn table_columns_roundtrip() {
        let cfg = ColumnsConfig::Table {
            columns: crate::faces::default_process_columns(),
        };
        let v = serde_json::to_value(&cfg).unwrap();
        assert_eq!(v["type"], "table");
        let back: ColumnsConfig = serde_json::from_value(v).unwrap();
        assert_eq!(back, cfg);
    }

    #[test]
    fn random_ids_are_12_base32_and_distinct() {
        let ids: Vec<String> = (0..200).map(|_| NodeId::random().0).collect();
        for id in &ids {
            assert_eq!(id.len(), 12);
            assert!(id.bytes().all(|b| BASE32.contains(&b)));
        }
        let set: std::collections::HashSet<_> = ids.iter().collect();
        assert_eq!(set.len(), ids.len());
        assert!(PageId::random().0.starts_with("p-"));
    }
}
