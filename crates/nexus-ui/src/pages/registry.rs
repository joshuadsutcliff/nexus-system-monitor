//! Face registry: one `FaceSpec` per face with capability flags (Edit Page spec, "Face
//! contract"). The editor reads only `FaceSpec.caps` and `FaceSpec.style_options`, through
//! `editor_api`. Nothing here draws anything.

use crate::faces::ValueKind;

/// Bit set over [`ValueKind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ValueKinds(u8);

impl ValueKinds {
    pub const NONE: Self = Self(0);

    const fn bit(k: ValueKind) -> u8 {
        1 << (k as u8)
    }

    pub const fn of(kinds: &[ValueKind]) -> Self {
        let mut bits = 0;
        let mut i = 0;
        while i < kinds.len() {
            bits |= Self::bit(kinds[i]);
            i += 1;
        }
        Self(bits)
    }

    pub const fn contains(self, k: ValueKind) -> bool {
        self.0 & Self::bit(k) != 0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SensorsCap {
    /// The face reads fixed sources. The editor offers no sensor picker.
    None,
    Accepts {
        kinds: ValueKinds,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnsCap {
    None,
    /// Grid faces: a column count, 0 = auto.
    Count,
    /// Table faces: a list of table columns.
    Table,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaceCaps {
    pub sensors: SensorsCap,
    /// More than one resolved sensor allowed.
    pub multi_sensor: bool,
    /// A Total role binding is offered.
    pub total: bool,
    /// A LowPriority role binding is offered.
    pub low_priority: bool,
    pub legend: bool,
    pub range: bool,
    pub columns: ColumnsCap,
    /// Offers a nested face picker.
    pub nests: bool,
    /// Can be the nested face of a grid.
    pub nestable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StyleOption {
    Toggle {
        key: &'static str,
        label: &'static str,
        default: bool,
    },
    Choice {
        key: &'static str,
        label: &'static str,
        values: &'static [&'static str],
    },
    Slider {
        key: &'static str,
        label: &'static str,
        min: f32,
        max: f32,
    },
}

impl StyleOption {
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Toggle { key, .. } | Self::Choice { key, .. } | Self::Slider { key, .. } => key,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub caps: FaceCaps,
    /// Declared options, rendered generically by the editor.
    pub style_options: &'static [StyleOption],
    /// Logical px. The editor warns below it. The spec gives no numbers, these are starting values.
    pub min_size: (u16, u16),
}

const NUMERIC: SensorsCap = SensorsCap::Accepts {
    kinds: ValueKinds::of(&[ValueKind::Numeric]),
};

const NONE_CAPS: FaceCaps = FaceCaps {
    sensors: SensorsCap::None,
    multi_sensor: false,
    total: false,
    low_priority: false,
    legend: false,
    range: false,
    columns: ColumnsCap::None,
    nests: false,
    nestable: false,
};

const SMOOTH: StyleOption = StyleOption::Toggle {
    key: "smooth",
    label: "Smooth lines",
    default: true,
};
const STACKED: StyleOption = StyleOption::Toggle {
    key: "stacked",
    label: "Stacked",
    default: false,
};
const GRID_LINES: StyleOption = StyleOption::Toggle {
    key: "gridLines",
    label: "Grid lines",
    default: true,
};
const FILL_OPACITY: StyleOption = StyleOption::Slider {
    key: "fillOpacity",
    label: "Fill opacity",
    min: 0.0,
    max: 1.0,
};
const START_ANGLE: StyleOption = StyleOption::Slider {
    key: "startAngle",
    label: "Start angle",
    min: -180.0,
    max: 180.0,
};
const END_ANGLE: StyleOption = StyleOption::Slider {
    key: "endAngle",
    label: "End angle",
    min: -180.0,
    max: 180.0,
};
const ORIENTATION: StyleOption = StyleOption::Choice {
    key: "orientation",
    label: "Orientation",
    values: &["vertical", "horizontal"],
};

// PR 6 options. The first value of a Choice is its default.
const VFD_LAYOUT: StyleOption = StyleOption::Choice {
    key: "layout",
    label: "Layout",
    values: &["stacked", "strip"],
};
const GAUGE_CAPTION: StyleOption = StyleOption::Choice {
    key: "caption",
    label: "Caption",
    values: &["none", "hostSummary"],
};
const GAUGE_LEVEL_COLORS: StyleOption = StyleOption::Toggle {
    key: "levelColors",
    label: "Color by level",
    default: false,
};
const TABLE_VIEW: StyleOption = StyleOption::Choice {
    key: "view",
    label: "Rows",
    values: &["full", "top5"],
};
const OVERVIEW_TOPIC: StyleOption = StyleOption::Choice {
    key: "topic",
    label: "Topic",
    values: &["cpu", "memory", "gpu", "storageNetwork"],
};

/// The built-in faces, in picker order (spec table).
pub const BUILTIN_FACES: &[FaceSpec] = &[
    FaceSpec {
        id: "line",
        label: "Line chart",
        caps: FaceCaps {
            sensors: NUMERIC,
            multi_sensor: true,
            low_priority: true,
            legend: true,
            range: true,
            nestable: true,
            ..NONE_CAPS
        },
        style_options: &[SMOOTH, FILL_OPACITY, GRID_LINES, STACKED],
        min_size: (160, 100),
    },
    FaceSpec {
        id: "bar",
        label: "Bar",
        caps: FaceCaps {
            sensors: NUMERIC,
            multi_sensor: true,
            total: true,
            legend: true,
            range: true,
            nestable: true,
            ..NONE_CAPS
        },
        style_options: &[ORIENTATION, STACKED],
        min_size: (140, 100),
    },
    FaceSpec {
        id: "pie",
        label: "Pie / ring",
        caps: FaceCaps {
            sensors: NUMERIC,
            multi_sensor: true,
            total: true,
            legend: true,
            nestable: true,
            ..NONE_CAPS
        },
        style_options: &[START_ANGLE, END_ANGLE],
        min_size: (120, 120),
    },
    FaceSpec {
        id: "bigNumber",
        label: "Big number",
        caps: FaceCaps {
            sensors: SensorsCap::Accepts {
                kinds: ValueKinds::of(&[
                    ValueKind::Numeric,
                    ValueKind::Text,
                    ValueKind::Duration,
                    ValueKind::Flag,
                ]),
            },
            nestable: true,
            ..NONE_CAPS
        },
        style_options: &[],
        min_size: (100, 60),
    },
    FaceSpec {
        id: "gauge",
        label: "Gauge",
        caps: FaceCaps {
            sensors: NUMERIC,
            total: true,
            range: true,
            nestable: true,
            ..NONE_CAPS
        },
        style_options: &[GAUGE_CAPTION, GAUGE_LEVEL_COLORS],
        min_size: (100, 100),
    },
    FaceSpec {
        id: "grid",
        label: "Grid of mini charts",
        caps: FaceCaps {
            sensors: SensorsCap::Accepts {
                kinds: ValueKinds::of(&[ValueKind::Numeric, ValueKind::Text]),
            },
            multi_sensor: true,
            columns: ColumnsCap::Count,
            nests: true,
            ..NONE_CAPS
        },
        style_options: &[],
        min_size: (200, 120),
    },
    FaceSpec {
        id: "table",
        label: "Table",
        caps: FaceCaps {
            sensors: SensorsCap::Accepts {
                kinds: ValueKinds::of(&[ValueKind::Collection]),
            },
            columns: ColumnsCap::Table,
            ..NONE_CAPS
        },
        style_options: &[TABLE_VIEW],
        min_size: (240, 160),
    },
    FaceSpec {
        id: "vfdRow",
        label: "VFD row",
        caps: FaceCaps {
            sensors: NUMERIC,
            multi_sensor: true,
            range: true,
            nestable: true,
            ..NONE_CAPS
        },
        style_options: &[VFD_LAYOUT],
        min_size: (200, 40),
    },
    FaceSpec {
        id: "colorGrid",
        label: "Color grid",
        caps: FaceCaps {
            sensors: NUMERIC,
            multi_sensor: true,
            nestable: true,
            ..NONE_CAPS
        },
        style_options: &[],
        min_size: (120, 80),
    },
    FaceSpec {
        id: "clusterGrid",
        label: "Cluster grid",
        caps: FaceCaps {
            sensors: NUMERIC,
            multi_sensor: true,
            nestable: true,
            ..NONE_CAPS
        },
        style_options: &[],
        min_size: (160, 100),
    },
    FaceSpec {
        id: "diskOcean",
        label: "Disk ocean",
        caps: NONE_CAPS,
        style_options: &[],
        min_size: (200, 140),
    },
    FaceSpec {
        id: "diskDefrag",
        label: "Disk defrag",
        caps: NONE_CAPS,
        style_options: &[],
        min_size: (200, 120),
    },
    FaceSpec {
        id: "vectorTunnel",
        label: "Vector tunnel",
        caps: NONE_CAPS,
        style_options: &[],
        min_size: (200, 140),
    },
    // PR 6: the Dashboard overview cards (processor, memory, graphics and power, storage and
    // network). Like disk ocean they read fixed sources from the snapshot, so they take no
    // sensors; the topic is a declared style option.
    FaceSpec {
        id: "overview",
        label: "Overview card",
        caps: NONE_CAPS,
        style_options: &[OVERVIEW_TOPIC],
        min_size: (280, 200),
    },
];

/// Lookup over a set of face specs.
#[derive(Debug, Clone)]
pub struct FaceRegistry {
    specs: Vec<FaceSpec>,
}

impl Default for FaceRegistry {
    fn default() -> Self {
        Self::builtin()
    }
}

impl FaceRegistry {
    pub fn builtin() -> Self {
        Self {
            specs: BUILTIN_FACES.to_vec(),
        }
    }

    pub fn from_specs(specs: Vec<FaceSpec>) -> Self {
        Self { specs }
    }

    /// `None` for an unknown id: the page draws "Display style not available".
    pub fn get(&self, id: &str) -> Option<&FaceSpec> {
        self.specs.iter().find(|s| s.id == id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &FaceSpec> {
        self.specs.iter()
    }

    pub fn len(&self) -> usize {
        self.specs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.specs.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::faces::{FaceKind, SensorRegistry};
    use crate::pages::editor_api::{
        BindingInfo, DrawerBlock, drawer_blocks, drawer_blocks_for, ignored_bindings,
        nestable_faces, picker_accepts,
    };
    use crate::pages::migrate::legacy_face_id;
    use crate::pages::model::BindingRole;
    use nexus_core::SystemSnapshot;

    const EDITOR_API_SRC: &str = include_str!("editor_api.rs");

    #[test]
    fn ids_are_unique_and_every_legacy_face_is_registered() {
        let reg = FaceRegistry::builtin();
        for (i, a) in reg.iter().enumerate() {
            assert!(reg.iter().skip(i + 1).all(|b| b.id != a.id), "dup {}", a.id);
        }
        for k in FaceKind::ALL {
            assert!(reg.get(legacy_face_id(k)).is_some(), "{k:?}");
        }
        assert!(reg.get("gauge").is_some());
        assert!(reg.get("noSuchFace").is_none());
        assert_eq!(reg.len(), 14);
    }

    #[test]
    fn registry_matches_the_spec_table() {
        // (id, multi, total, low, legend, range, columns, nests, nestable)
        use ColumnsCap::{Count, None as NoCol, Table};
        type Row = (
            &'static str,
            bool,
            bool,
            bool,
            bool,
            bool,
            ColumnsCap,
            bool,
            bool,
        );
        let rows: [Row; 14] = [
            ("line", true, false, true, true, true, NoCol, false, true),
            ("bar", true, true, false, true, true, NoCol, false, true),
            ("pie", true, true, false, true, false, NoCol, false, true),
            (
                "bigNumber",
                false,
                false,
                false,
                false,
                false,
                NoCol,
                false,
                true,
            ),
            ("gauge", false, true, false, false, true, NoCol, false, true),
            ("grid", true, false, false, false, false, Count, true, false),
            (
                "table", false, false, false, false, false, Table, false, false,
            ),
            (
                "vfdRow", true, false, false, false, true, NoCol, false, true,
            ),
            (
                "colorGrid",
                true,
                false,
                false,
                false,
                false,
                NoCol,
                false,
                true,
            ),
            (
                "clusterGrid",
                true,
                false,
                false,
                false,
                false,
                NoCol,
                false,
                true,
            ),
            (
                "diskOcean",
                false,
                false,
                false,
                false,
                false,
                NoCol,
                false,
                false,
            ),
            (
                "diskDefrag",
                false,
                false,
                false,
                false,
                false,
                NoCol,
                false,
                false,
            ),
            (
                "vectorTunnel",
                false,
                false,
                false,
                false,
                false,
                NoCol,
                false,
                false,
            ),
            (
                "overview", false, false, false, false, false, NoCol, false, false,
            ),
        ];
        let reg = FaceRegistry::builtin();
        for (id, multi, total, low, legend, range, cols, nests, nestable) in rows {
            let c = reg.get(id).unwrap().caps;
            let got = (
                c.multi_sensor,
                c.total,
                c.low_priority,
                c.legend,
                c.range,
                c.columns,
                c.nests,
                c.nestable,
            );
            assert_eq!(
                got,
                (multi, total, low, legend, range, cols, nests, nestable),
                "{id}"
            );
        }
        let kinds = |id: &str| match reg.get(id).unwrap().caps.sensors {
            SensorsCap::None => ValueKinds::NONE,
            SensorsCap::Accepts { kinds } => kinds,
        };
        assert_eq!(
            kinds("bigNumber"),
            ValueKinds::of(&[
                ValueKind::Numeric,
                ValueKind::Text,
                ValueKind::Duration,
                ValueKind::Flag
            ])
        );
        assert_eq!(
            kinds("grid"),
            ValueKinds::of(&[ValueKind::Numeric, ValueKind::Text])
        );
        assert_eq!(kinds("table"), ValueKinds::of(&[ValueKind::Collection]));
        for none in ["diskOcean", "diskDefrag", "vectorTunnel"] {
            assert!(kinds(none).is_empty(), "{none}");
        }
    }

    #[test]
    fn registry_agrees_with_legacy_face_properties() {
        let reg = FaceRegistry::builtin();
        for k in FaceKind::ALL {
            let p = k.properties();
            let c = reg.get(legacy_face_id(k)).unwrap().caps;
            let has_sensors = !matches!(c.sensors, SensorsCap::None);
            // The two tables read a fixed collection today; the registry models it as a kind.
            let table = matches!(k, FaceKind::ProcessTable | FaceKind::ApplicationsTable);
            assert_eq!(has_sensors, p.supports_sensors || table, "{k:?} sensors");
            assert_eq!(c.nestable, p.allows_in_face_grid, "{k:?} nestable");
            assert_eq!(c.low_priority, p.supports_low_priority_sensors, "{k:?} low");
            // The merged `bar` face offers a Total for the plain bar chart too (spec).
            if k != FaceKind::BarChart {
                assert_eq!(c.total, p.supports_total_sensors, "{k:?} total");
            }
        }
    }

    #[test]
    fn grid_nested_list_excludes_grid_and_table() {
        let reg = FaceRegistry::builtin();
        let ids: Vec<&str> = nestable_faces(&reg).iter().map(|s| s.id).collect();
        assert!(!ids.contains(&"grid") && !ids.contains(&"table"));
        assert!(ids.contains(&"line") && ids.contains(&"gauge"));
        // Faces that do not nest are never listed as nestable-by-accident.
        assert!(
            reg.iter()
                .filter(|s| s.caps.nests)
                .all(|s| !s.caps.nestable)
        );
    }

    /// Contract: the editor builds the whole drawer from flags. Rebuilding every face's
    /// drawer from a spec with a different id must give the same blocks, and the editor API
    /// source must not name any face id.
    #[test]
    fn editor_reads_only_flags_never_a_face_id() {
        let reg = FaceRegistry::builtin();
        for s in reg.iter() {
            let real = drawer_blocks_for(&reg, s.id).unwrap();
            assert_eq!(real, drawer_blocks(&s.caps, s.style_options), "{}", s.id);
            let renamed = FaceSpec {
                id: "zzzAnonymous",
                label: "Anon",
                ..*s
            };
            let anon = FaceRegistry::from_specs(vec![renamed]);
            assert_eq!(
                drawer_blocks_for(&anon, "zzzAnonymous").unwrap(),
                real,
                "{}",
                s.id
            );
            // The shared blocks are always there, in order.
            assert_eq!(real[0], DrawerBlock::TitleAndShowTitle);
            assert_eq!(real[1], DrawerBlock::DisplayStylePicker);
            assert_eq!(*real.last().unwrap(), DrawerBlock::UpdateInterval);
        }
        assert!(drawer_blocks_for(&reg, "unknown").is_none());

        let src = EDITOR_API_SRC.split("#[cfg(test)]").next().unwrap();
        for s in reg.iter() {
            assert!(
                !src.contains(&format!("\"{}\"", s.id)),
                "editor_api.rs names face id {:?}",
                s.id
            );
        }
        for banned in [
            "FaceKind",
            ".id ==",
            ".id.",
            "legacy_face_id",
            "match spec.id",
            "match face",
        ] {
            assert!(!src.contains(banned), "editor_api.rs contains {banned:?}");
        }
    }

    #[test]
    fn drawer_blocks_follow_flags() {
        let reg = FaceRegistry::builtin();
        let blocks = |id| drawer_blocks_for(&reg, id).unwrap();
        let has = |b: &[DrawerBlock], f: fn(&DrawerBlock) -> bool| b.iter().any(f);
        let line = blocks("line");
        assert!(has(&line, |b| matches!(b, DrawerBlock::LowPrioritySensors)));
        assert!(has(&line, |b| matches!(b, DrawerBlock::Legend)));
        assert!(!has(&line, |b| matches!(b, DrawerBlock::TotalSensors)));
        assert_eq!(
            line.iter()
                .filter(|b| matches!(b, DrawerBlock::Style(_)))
                .count(),
            reg.get("line").unwrap().style_options.len()
        );
        let pie = blocks("pie");
        assert!(has(&pie, |b| matches!(b, DrawerBlock::TotalSensors)));
        assert!(!has(&pie, |b| matches!(b, DrawerBlock::Range)));
        let grid = blocks("grid");
        assert!(has(&grid, |b| matches!(b, DrawerBlock::NestedFace)));
        assert!(has(&grid, |b| matches!(
            b,
            DrawerBlock::Columns(ColumnsCap::Count)
        )));
        let table = blocks("table");
        assert!(has(&table, |b| matches!(
            b,
            DrawerBlock::Columns(ColumnsCap::Table)
        )));
        let ocean = blocks("diskOcean");
        assert!(!has(&ocean, |b| matches!(b, DrawerBlock::Sensors { .. })));
        assert_eq!(ocean.len(), 3);
    }

    #[test]
    fn picker_filters_by_kind() {
        let reg = FaceRegistry::builtin();
        let line = reg.get("line").unwrap().caps;
        let big = reg.get("bigNumber").unwrap().caps;
        let ocean = reg.get("diskOcean").unwrap().caps;
        assert!(picker_accepts(&line, ValueKind::Numeric));
        assert!(!picker_accepts(&line, ValueKind::Text));
        assert!(picker_accepts(&big, ValueKind::Text) && picker_accepts(&big, ValueKind::Flag));
        assert!(!picker_accepts(&ocean, ValueKind::Numeric));
    }

    #[test]
    fn swap_greys_bindings_instead_of_dropping_them() {
        let reg = FaceRegistry::builtin();
        let b = |role, kind| BindingInfo { role, kind };
        let set = [
            b(BindingRole::Primary, Some(ValueKind::Numeric)),
            b(BindingRole::Primary, Some(ValueKind::Numeric)),
            b(BindingRole::Total, Some(ValueKind::Numeric)),
            b(BindingRole::LowPriority, Some(ValueKind::Numeric)),
            b(BindingRole::Primary, Some(ValueKind::Text)),
            b(BindingRole::Primary, None),
        ];
        let line = reg.get("line").unwrap().caps;
        assert_eq!(ignored_bindings(&line, &set), vec![2, 4]);
        let big = reg.get("bigNumber").unwrap().caps;
        // One primary only, no total, no low priority (a second primary is ignored, even a Text one).
        assert_eq!(ignored_bindings(&big, &set), vec![1, 2, 3, 4, 5]);
        let ocean = reg.get("diskOcean").unwrap().caps;
        assert_eq!(ignored_bindings(&ocean, &set), vec![0, 1, 2, 3, 4, 5]);
        // The query never changes the input, so a swap back shows everything again.
        assert!(ignored_bindings(&reg.get("pie").unwrap().caps, &set[..2]).is_empty());
    }

    #[test]
    fn descriptors_carry_a_value_kind_and_keep_numeric_behaviour() {
        let snap = SystemSnapshot::new_empty(1, 1_000_000);
        let found = SensorRegistry::discover(&snap);
        let kind = |p: &str| {
            found
                .iter()
                .find(|d| d.path.as_path_string() == p)
                .unwrap_or_else(|| panic!("{p} not discovered"))
                .kind
        };
        assert_eq!(kind("cpu/total/utilization"), ValueKind::Numeric);
        assert_eq!(kind("gpu/0/model"), ValueKind::Text);
        assert_eq!(kind("os/system/hostname"), ValueKind::Text);
        assert_eq!(kind("disk/root/categories"), ValueKind::DiskCategories);
        assert_eq!(kind("system/uptime/duration"), ValueKind::Duration);
        assert_eq!(kind("os/system/uptime"), ValueKind::Duration);
        // Behaviour kept: only Text and DiskCategories sensors were non-numeric before.
        for d in &found {
            let was_non_numeric = matches!(d.kind, ValueKind::Text | ValueKind::DiskCategories);
            assert_eq!(
                d.is_numeric(),
                !was_non_numeric,
                "{}",
                d.path.as_path_string()
            );
        }
        let non_numeric: Vec<String> = found
            .iter()
            .filter(|d| !d.is_numeric())
            .map(|d| d.path.as_path_string())
            .collect();
        assert_eq!(
            non_numeric,
            [
                "gpu/0/model",
                "disk/root/categories",
                "os/system/hostname",
                "os/system/os_version",
                "os/system/kernel",
                "os/system/arch"
            ]
        );
    }

    #[test]
    fn value_kinds_bit_set() {
        let k = ValueKinds::of(&[ValueKind::Text, ValueKind::Collection]);
        assert!(k.contains(ValueKind::Text) && k.contains(ValueKind::Collection));
        assert!(!k.contains(ValueKind::Numeric) && !k.contains(ValueKind::DiskCategories));
        assert!(ValueKinds::NONE.is_empty());
    }
}
