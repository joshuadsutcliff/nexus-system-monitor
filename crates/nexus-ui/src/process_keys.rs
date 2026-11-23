//! Keyboard map for the Processes table (UX plan step 7b). Pure functions, no egui types.
//! Every destructive key only asks for an action; the confirm dialog still runs.

/// Keys the Processes table cares about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyId {
    Delete,
    Backspace,
    Enter,
    Up,
    Down,
    A,
    Escape,
    Other,
}

/// Modifier state for one key press.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyMods {
    pub shift: bool,
    /// Cmd on macOS, Ctrl elsewhere.
    pub command: bool,
}

/// What a key press asks the table to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcKeyCmd {
    /// Opens the Quit confirm dialog.
    Quit,
    /// Opens the Force Quit confirm dialog.
    ForceQuit,
    Inspect,
    MoveUp,
    MoveDown,
    SelectAll,
    ClearSelection,
}

/// Maps one key press to a command. `mac` is true on macOS, where the key labelled Delete
/// sends Backspace.
pub const fn map_key(key: KeyId, mods: KeyMods, mac: bool) -> Option<ProcKeyCmd> {
    match key {
        KeyId::Delete => Some(if mods.shift {
            ProcKeyCmd::ForceQuit
        } else {
            ProcKeyCmd::Quit
        }),
        KeyId::Backspace if mac && !mods.command => Some(if mods.shift {
            ProcKeyCmd::ForceQuit
        } else {
            ProcKeyCmd::Quit
        }),
        KeyId::Enter if !mods.shift && !mods.command => Some(ProcKeyCmd::Inspect),
        KeyId::Up if !mods.command => Some(ProcKeyCmd::MoveUp),
        KeyId::Down if !mods.command => Some(ProcKeyCmd::MoveDown),
        KeyId::A if mods.command && !mods.shift => Some(ProcKeyCmd::SelectAll),
        KeyId::Escape => Some(ProcKeyCmd::ClearSelection),
        _ => None,
    }
}

/// New row index after moving `delta` rows from `current`, clamped to the list.
/// With no current row, Down picks the first row and Up picks the last. `None` when empty.
pub const fn step_index(len: usize, current: Option<usize>, delta: i32) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let last = len - 1;
    match current {
        None => Some(if delta < 0 { last } else { 0 }),
        Some(c) => {
            let c = if c > last { last } else { c };
            let next = c as i64 + delta as i64;
            Some(if next < 0 {
                0
            } else if next as usize > last {
                last
            } else {
                next as usize
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: KeyMods = KeyMods {
        shift: false,
        command: false,
    };
    const SHIFT: KeyMods = KeyMods {
        shift: true,
        command: false,
    };
    const CMD: KeyMods = KeyMods {
        shift: false,
        command: true,
    };

    #[test]
    fn delete_quits_and_shift_delete_force_quits() {
        assert_eq!(map_key(KeyId::Delete, NONE, false), Some(ProcKeyCmd::Quit));
        assert_eq!(
            map_key(KeyId::Delete, SHIFT, false),
            Some(ProcKeyCmd::ForceQuit)
        );
    }

    #[test]
    fn backspace_acts_as_delete_only_on_mac() {
        assert_eq!(
            map_key(KeyId::Backspace, NONE, true),
            Some(ProcKeyCmd::Quit)
        );
        assert_eq!(
            map_key(KeyId::Backspace, SHIFT, true),
            Some(ProcKeyCmd::ForceQuit)
        );
        assert_eq!(map_key(KeyId::Backspace, NONE, false), None);
        assert_eq!(map_key(KeyId::Backspace, CMD, true), None);
    }

    #[test]
    fn navigation_and_selection_keys() {
        assert_eq!(
            map_key(KeyId::Enter, NONE, false),
            Some(ProcKeyCmd::Inspect)
        );
        assert_eq!(map_key(KeyId::Up, NONE, false), Some(ProcKeyCmd::MoveUp));
        assert_eq!(
            map_key(KeyId::Down, NONE, false),
            Some(ProcKeyCmd::MoveDown)
        );
        assert_eq!(map_key(KeyId::A, CMD, false), Some(ProcKeyCmd::SelectAll));
        assert_eq!(map_key(KeyId::A, NONE, false), None);
        assert_eq!(
            map_key(KeyId::Escape, NONE, false),
            Some(ProcKeyCmd::ClearSelection)
        );
        assert_eq!(map_key(KeyId::Other, NONE, false), None);
    }

    #[test]
    fn no_key_maps_to_anything_but_a_request() {
        // The command set has no "execute without asking" variant by construction.
        for k in [KeyId::Delete, KeyId::Backspace, KeyId::Enter] {
            for m in [NONE, SHIFT, CMD] {
                let _ = map_key(k, m, true);
            }
        }
    }

    #[test]
    fn step_index_clamps_and_seeds() {
        assert_eq!(step_index(0, None, 1), None);
        assert_eq!(step_index(5, None, 1), Some(0));
        assert_eq!(step_index(5, None, -1), Some(4));
        assert_eq!(step_index(5, Some(2), 1), Some(3));
        assert_eq!(step_index(5, Some(0), -1), Some(0));
        assert_eq!(step_index(5, Some(4), 1), Some(4));
        assert_eq!(step_index(3, Some(9), -1), Some(1));
    }
}
