//! Process table header logic (UX plan step 7a).
//!
//! Pure functions for the sort direction label, the Show filter and the
//! column catalog. The egui drawing code calls these and holds no rules.

use crate::faces::{ColumnDisplayStyle, TableColumnConfig, default_process_columns};
use crate::views::ProcessSortColumn;
use serde::{Deserialize, Serialize};

/// Words that say what a sort direction means for a column.
/// The arrow stays. The label removes the guesswork.
pub fn sort_direction_label(column: ProcessSortColumn, descending: bool) -> &'static str {
    match (column, descending) {
        (ProcessSortColumn::Name | ProcessSortColumn::Group, false) => "A to Z",
        (ProcessSortColumn::Name | ProcessSortColumn::Group, true) => "Z to A",
        (_, true) => "High to low",
        (_, false) => "Low to high",
    }
}

/// Header text for one column: label plus the direction word when active.
/// The arrow itself is painted by the caller. Triangle and arrow glyphs draw
/// as empty boxes in the bundled egui font on macOS.
pub fn header_text(
    label: &str,
    column: Option<ProcessSortColumn>,
    active: Option<(ProcessSortColumn, bool)>,
) -> String {
    match (column, active) {
        (Some(c), Some((a, desc))) if c == a => {
            format!("{label}  {}", sort_direction_label(c, desc))
        }
        _ => label.to_string(),
    }
}

/// Which processes the table shows. Persisted in preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ShowFilter {
    #[default]
    All,
    /// Processes that use CPU now.
    Active,
    /// Processes with a Moderate or higher impact tier.
    HighImpact,
}

impl ShowFilter {
    pub const ALL: [Self; 3] = [Self::All, Self::Active, Self::HighImpact];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All Processes",
            Self::Active => "Active Processes",
            Self::HighImpact => "High Impact",
        }
    }

    /// True when a process with these readings stays in the table.
    pub fn matches(self, cpu_percent: f64, mem_mib: f64) -> bool {
        match self {
            Self::All => true,
            Self::Active => cpu_percent >= 0.5,
            Self::HighImpact => cpu_percent >= 10.0 || mem_mib >= 512.0,
        }
    }
}

/// Columns that the catalog adds on top of the original seven.
/// They start hidden so existing layouts do not change.
fn catalog_extras() -> Vec<TableColumnConfig> {
    use compact_str::CompactString as C;
    let mk = |id: &'static str, label: &'static str| TableColumnConfig {
        id: C::const_new(id),
        label: C::const_new(label),
        is_percentage: false,
        style: ColumnDisplayStyle::Hidden,
    };
    vec![
        mk("ppid", "Parent PID"),
        mk("resident", "Resident Memory"),
        mk("disk_read", "Disk Read"),
        mk("disk_write", "Disk Write"),
        mk("cpu_history", "CPU History"),
    ]
}

/// Full catalog in default order.
pub fn column_catalog() -> Vec<TableColumnConfig> {
    let mut all = default_process_columns();
    all.extend(catalog_extras());
    all
}

/// Appends catalog columns that a saved layout lacks. Never reorders or
/// changes columns that exist. Saved prefs from older builds gain the new
/// columns as hidden.
pub fn merge_catalog(columns: &mut Vec<TableColumnConfig>) {
    for extra in column_catalog() {
        if !columns.iter().any(|c| c.id == extra.id) {
            let mut e = extra;
            e.style = ColumnDisplayStyle::Hidden;
            columns.push(e);
        }
    }
}

/// Number of columns shown.
pub fn visible_count(columns: &[TableColumnConfig]) -> usize {
    columns
        .iter()
        .filter(|c| c.style != ColumnDisplayStyle::Hidden && c.id.as_str() != "actions")
        .count()
}

/// A column can hide only when another column stays visible.
pub fn can_hide(columns: &[TableColumnConfig], id: &str) -> bool {
    let shown = columns
        .iter()
        .any(|c| c.id == id && c.style != ColumnDisplayStyle::Hidden);
    !shown || visible_count(columns) > 1
}

/// Shows or hides one column. Returns true when the layout changed.
/// A shown column takes its catalog default style (text if the default is hidden).
pub fn set_column_visible(columns: &mut [TableColumnConfig], id: &str, visible: bool) -> bool {
    if !visible && !can_hide(columns, id) {
        return false;
    }
    let default_style = column_catalog()
        .into_iter()
        .find(|c| c.id == id)
        .map(|c| c.style)
        .filter(|s| *s != ColumnDisplayStyle::Hidden)
        .unwrap_or(ColumnDisplayStyle::TextOnly);
    let Some(col) = columns.iter_mut().find(|c| c.id == id) else {
        return false;
    };
    let now = col.style != ColumnDisplayStyle::Hidden;
    if now == visible {
        return false;
    }
    col.style = if visible {
        default_style
    } else {
        ColumnDisplayStyle::Hidden
    };
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direction_labels_follow_column_type() {
        assert_eq!(
            sort_direction_label(ProcessSortColumn::Name, false),
            "A to Z"
        );
        assert_eq!(
            sort_direction_label(ProcessSortColumn::Name, true),
            "Z to A"
        );
        assert_eq!(
            sort_direction_label(ProcessSortColumn::Cpu, true),
            "High to low"
        );
        assert_eq!(
            sort_direction_label(ProcessSortColumn::Pid, false),
            "Low to high"
        );
    }

    #[test]
    fn header_text_labels_only_the_active_column() {
        let active = Some((ProcessSortColumn::Cpu, true));
        assert_eq!(
            header_text("CPU %", Some(ProcessSortColumn::Cpu), active),
            "CPU %  High to low"
        );
        assert_eq!(
            header_text("PID", Some(ProcessSortColumn::Pid), active),
            "PID"
        );
        assert_eq!(header_text("X", None, active), "X");
    }

    #[test]
    fn show_filter_matching() {
        assert!(ShowFilter::All.matches(0.0, 0.0));
        assert!(!ShowFilter::Active.matches(0.1, 900.0));
        assert!(ShowFilter::Active.matches(0.5, 0.0));
        assert!(ShowFilter::HighImpact.matches(10.0, 0.0));
        assert!(ShowFilter::HighImpact.matches(0.0, 512.0));
        assert!(!ShowFilter::HighImpact.matches(9.9, 511.0));
    }

    #[test]
    fn show_filter_round_trips_and_defaults() {
        let s = serde_json::to_string(&ShowFilter::HighImpact).unwrap();
        assert_eq!(
            serde_json::from_str::<ShowFilter>(&s).unwrap(),
            ShowFilter::HighImpact
        );
        assert_eq!(ShowFilter::default(), ShowFilter::All);
    }

    #[test]
    fn merge_adds_missing_columns_hidden_and_keeps_order() {
        let mut cols = default_process_columns();
        cols.swap(0, 1);
        let before: Vec<_> = cols.iter().map(|c| c.id.clone()).collect();
        merge_catalog(&mut cols);
        assert_eq!(cols.len(), column_catalog().len());
        let after: Vec<_> = cols
            .iter()
            .take(before.len())
            .map(|c| c.id.clone())
            .collect();
        assert_eq!(before, after);
        assert!(cols.iter().find(|c| c.id == "ppid").unwrap().style == ColumnDisplayStyle::Hidden);
        let n = cols.len();
        merge_catalog(&mut cols);
        assert_eq!(cols.len(), n);
    }

    #[test]
    fn hide_and_show_columns_with_floor() {
        let mut cols = column_catalog();
        assert!(set_column_visible(&mut cols, "ppid", true));
        assert!(!set_column_visible(&mut cols, "ppid", true));
        assert!(set_column_visible(&mut cols, "ppid", false));
        for id in ["impact", "cpu", "mem", "group", "pid"] {
            assert!(set_column_visible(&mut cols, id, false));
        }
        assert_eq!(visible_count(&cols), 1);
        assert!(!can_hide(&cols, "name"));
        assert!(!set_column_visible(&mut cols, "name", false));
        assert!(can_hide(&cols, "ppid"));
    }

    #[test]
    fn showing_restores_catalog_default_style() {
        let mut cols = column_catalog();
        set_column_visible(&mut cols, "cpu", false);
        set_column_visible(&mut cols, "cpu", true);
        assert_eq!(
            cols.iter().find(|c| c.id == "cpu").unwrap().style,
            ColumnDisplayStyle::LineChart
        );
    }

    #[test]
    fn old_prefs_without_new_field_load_with_defaults() {
        let prefs = crate::prefs::UserPreferences::default();
        let mut v = serde_json::to_value(&prefs).unwrap();
        v.as_object_mut().unwrap().remove("processShowFilter");
        let back: crate::prefs::UserPreferences = serde_json::from_value(v).unwrap();
        assert_eq!(back.process_show_filter, ShowFilter::All);
        let mut p2 = prefs;
        p2.process_show_filter = ShowFilter::Active;
        let again: crate::prefs::UserPreferences =
            serde_json::from_str(&serde_json::to_string(&p2).unwrap()).unwrap();
        assert_eq!(again.process_show_filter, ShowFilter::Active);
    }
}
