#![forbid(unsafe_code)]

use crate::faces::{ColumnDisplayStyle, TableColumnConfig};
use crate::theme::spacing::{SPACE_LG, SPACE_SM, TEXT_CAPTION};
use crate::widgets::cards::hig_card;
use compact_str::CompactString;
use egui::{Color32, FontId, RichText};

pub fn draw_configure_columns_panel(
    ui: &mut egui::Ui,
    salt: &str,
    columns: &mut Vec<TableColumnConfig>,
    defaults_fn: fn() -> Vec<TableColumnConfig>,
    accent: Color32,
) -> bool {
    let mut dirty = false;
    hig_card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Configure Columns & Cell Display Styles")
                    .font(FontId::proportional(14.0))
                    .strong()
                    .color(ui.visuals().strong_text_color()),
            );
            let _ = accent;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Reset Defaults").clicked() {
                    *columns = defaults_fn();
                    dirty = true;
                }
            });
        });
        ui.add_space(4.0);
        let len = columns.len();
        let mut move_up: Option<usize> = None;
        let mut move_down: Option<usize> = None;
        for (i, col) in columns.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(i > 0, egui::Button::new("↑").small())
                    .clicked()
                {
                    move_up = Some(i);
                }
                if ui
                    .add_enabled(i + 1 < len, egui::Button::new("↓").small())
                    .clicked()
                {
                    move_down = Some(i);
                }
                let mut visible = col.style != ColumnDisplayStyle::Hidden;
                if ui.checkbox(&mut visible, col.label.as_str()).changed() {
                    col.style = if visible {
                        ColumnDisplayStyle::TextOnly
                    } else {
                        ColumnDisplayStyle::Hidden
                    };
                    dirty = true;
                }
                egui::ComboBox::from_id_salt(format!("{salt}_{}", col.id))
                    .selected_text(col.style.label())
                    .show_ui(ui, |ui| {
                        for &st in ColumnDisplayStyle::allowed_for(col.is_percentage) {
                            if ui
                                .selectable_value(&mut col.style, st, st.label())
                                .changed()
                            {
                                dirty = true;
                            }
                        }
                    });
            });
        }
        if let Some(i) = move_up {
            columns.swap(i, i - 1);
            dirty = true;
        }
        if let Some(i) = move_down {
            columns.swap(i, i + 1);
            dirty = true;
        }
    });
    dirty
}

/// Floating column catalog (UX plan step 7a): one checkbox per catalog column.
/// Returns true when the layout changed.
pub fn draw_column_catalog_window(
    ctx: &egui::Context,
    open: &mut bool,
    columns: &mut [TableColumnConfig],
) -> bool {
    use crate::table_header::{can_hide, column_catalog, set_column_visible};
    let mut dirty = false;
    let style = ctx.global_style();
    let solid = egui::Frame::window(&style).fill(style.visuals.panel_fill.to_opaque());
    egui::Window::new("Column catalog")
        .frame(solid)
        .anchor(egui::Align2::RIGHT_TOP, [-SPACE_LG, 96.0])
        .open(open)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.label(
                RichText::new("Choose which columns the table shows.")
                    .font(FontId::proportional(TEXT_CAPTION))
                    .color(ui.visuals().weak_text_color()),
            );
            ui.add_space(SPACE_SM);
            let ids: Vec<(CompactString, CompactString)> = columns
                .iter()
                .map(|c| (c.id.clone(), c.label.clone()))
                .collect();
            for (id, label) in ids {
                let mut visible = columns
                    .iter()
                    .any(|c| c.id == id && c.style != ColumnDisplayStyle::Hidden);
                let locked = visible && !can_hide(columns, id.as_str());
                if ui
                    .add_enabled(!locked, egui::Checkbox::new(&mut visible, label.as_str()))
                    .changed()
                    && set_column_visible(columns, id.as_str(), visible)
                {
                    dirty = true;
                }
            }
            ui.add_space(SPACE_SM);
            if ui.button("Restore default columns").clicked() {
                for c in column_catalog() {
                    let want = c.style != ColumnDisplayStyle::Hidden;
                    if set_column_visible(columns, c.id.as_str(), want) {
                        dirty = true;
                    }
                }
            }
        });
    dirty
}
