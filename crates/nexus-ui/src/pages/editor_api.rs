//! Editor-facing queries over face capabilities. This file reads only `FaceCaps` and
//! `StyleOption`. It never names or compares a face id, and a contract test in
//! `registry.rs` scans this file's source to keep it that way.

use super::model::BindingRole;
use super::registry::{
    ColumnsCap, FaceCaps, FaceRegistry, FaceSpec, SensorsCap, StyleOption, ValueKinds,
};
use crate::faces::ValueKind;

/// One block of the tile drawer, in display order (spec, "Tile drawer").
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DrawerBlock {
    TitleAndShowTitle,
    DisplayStylePicker,
    Sensors { accepts: ValueKinds, multi: bool },
    TotalSensors,
    LowPrioritySensors,
    Legend,
    Range,
    Columns(ColumnsCap),
    NestedFace,
    Style(StyleOption),
    UpdateInterval,
}

/// Builds the drawer from flags alone.
pub fn drawer_blocks(caps: &FaceCaps, style_options: &[StyleOption]) -> Vec<DrawerBlock> {
    let mut out = vec![
        DrawerBlock::TitleAndShowTitle,
        DrawerBlock::DisplayStylePicker,
    ];
    if let SensorsCap::Accepts { kinds } = caps.sensors {
        out.push(DrawerBlock::Sensors {
            accepts: kinds,
            multi: caps.multi_sensor,
        });
        if caps.total {
            out.push(DrawerBlock::TotalSensors);
        }
        if caps.low_priority {
            out.push(DrawerBlock::LowPrioritySensors);
        }
    }
    if caps.legend {
        out.push(DrawerBlock::Legend);
    }
    if caps.range {
        out.push(DrawerBlock::Range);
    }
    if caps.columns != ColumnsCap::None {
        out.push(DrawerBlock::Columns(caps.columns));
    }
    if caps.nests {
        out.push(DrawerBlock::NestedFace);
    }
    out.extend(style_options.iter().copied().map(DrawerBlock::Style));
    out.push(DrawerBlock::UpdateInterval);
    out
}

/// The drawer for a face id from the registry. `None` for an unknown face.
pub fn drawer_blocks_for(registry: &FaceRegistry, face: &str) -> Option<Vec<DrawerBlock>> {
    registry
        .get(face)
        .map(|s| drawer_blocks(&s.caps, s.style_options))
}

/// Whether the picker offers a sensor of this kind to the face.
pub fn picker_accepts(caps: &FaceCaps, kind: ValueKind) -> bool {
    match caps.sensors {
        SensorsCap::None => false,
        SensorsCap::Accepts { kinds } => kinds.contains(kind),
    }
}

/// Faces the grid's nested face picker lists.
pub fn nestable_faces(registry: &FaceRegistry) -> Vec<&FaceSpec> {
    registry.iter().filter(|s| s.caps.nestable).collect()
}

/// What the editor knows about one binding when it decides what to grey out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BindingInfo {
    pub role: BindingRole,
    /// `None` when the sensor is unknown (missing). Unknown sensors are never greyed by kind.
    pub kind: Option<ValueKind>,
}

/// Indices of bindings the face ignores. A swap keeps every binding. The drawer labels these
/// "Not shown by this style" and shows them again after a swap back.
pub fn ignored_bindings(caps: &FaceCaps, bindings: &[BindingInfo]) -> Vec<usize> {
    let mut seen_primary = false;
    let mut out = Vec::new();
    for (i, b) in bindings.iter().enumerate() {
        let ignored = match caps.sensors {
            SensorsCap::None => true,
            SensorsCap::Accepts { kinds } => {
                let role_off = match b.role {
                    BindingRole::Primary => {
                        let extra = seen_primary && !caps.multi_sensor;
                        seen_primary = true;
                        extra
                    }
                    BindingRole::Total => !caps.total,
                    BindingRole::LowPriority => !caps.low_priority,
                };
                role_off || b.kind.is_some_and(|k| !kinds.contains(k))
            }
        };
        if ignored {
            out.push(i);
        }
    }
    out
}
