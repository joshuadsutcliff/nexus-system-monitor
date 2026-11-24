//! Page edit session and the edit-mode state machine (Edit Page spec, "Edit mode state
//! machine"). UI-free: no egui and no file I/O. The app hands `save` a persist closure, and
//! `save` is the only call that ever returns a page to persist. No other path commits.

use super::model::{Column, NodeId, Page, Row, RowHeight, RowKind, Section, Tile};
use super::store::{
    MAX_COLUMNS_PER_ROW, MAX_ROWS, MAX_SECTIONS_PER_COLUMN, MAX_TILES_PER_PAGE,
    MAX_TILES_PER_SECTION,
};
use std::collections::HashSet;

/// Undo entries kept per session. The oldest entry drops first.
pub const UNDO_LIMIT: usize = 100;

/// The editor shows a hint above this many tiles. It does not block (spec, Rules).
pub const TILE_HINT_THRESHOLD: usize = 8;

/// Staged edits of one page with undo and redo over whole `Page` values.
#[derive(Debug, Clone)]
pub struct PageEditSession {
    original: Page,
    current: Page,
    undo: Vec<Page>,
    redo: Vec<Page>,
    /// Key of the open coalescing gesture (one drag or one text-field focus).
    gesture: Option<u64>,
}

impl PageEditSession {
    pub fn new(page: Page) -> Self {
        Self {
            original: page.clone(),
            current: page,
            undo: Vec::new(),
            redo: Vec::new(),
            gesture: None,
        }
    }

    /// The page as it was when the session started (the last saved page).
    pub fn original(&self) -> &Page {
        &self.original
    }

    /// The staged page.
    pub fn current(&self) -> &Page {
        &self.current
    }

    /// Dirty means the staged page differs from the start. Undo back to the start is clean.
    pub fn is_dirty(&self) -> bool {
        self.current != self.original
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    fn push_undo(&mut self, before: Page) {
        self.undo.push(before);
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// One discrete mutation, one undo entry. Closes any open gesture first. Returns whether
    /// the page changed (a no-op makes no entry).
    pub fn mutate<R>(&mut self, f: impl FnOnce(&mut Page) -> R) -> (bool, R) {
        self.gesture = None;
        let before = self.current.clone();
        let r = f(&mut self.current);
        let changed = self.current != before;
        if changed {
            self.push_undo(before);
        }
        (changed, r)
    }

    /// A mutation that is part of a gesture. The first changing call of a gesture pushes one
    /// undo entry. Later calls with the same key change the page with no new entry, so a
    /// 60-frame drag is one undo step. A different key starts a new gesture.
    pub fn mutate_coalesced(&mut self, key: u64, f: impl FnOnce(&mut Page)) -> bool {
        if self.gesture == Some(key) {
            let before_len = self.undo.len();
            f(&mut self.current);
            debug_assert_eq!(before_len, self.undo.len());
            return true;
        }
        self.gesture = None;
        let before = self.current.clone();
        f(&mut self.current);
        if self.current == before {
            return false;
        }
        self.push_undo(before);
        self.gesture = Some(key);
        true
    }

    /// Ends the open gesture (pointer release or focus loss).
    pub fn end_gesture(&mut self) {
        self.gesture = None;
    }

    pub fn gesture(&self) -> Option<u64> {
        self.gesture
    }

    pub fn undo(&mut self) -> bool {
        self.gesture = None;
        match self.undo.pop() {
            Some(prev) => {
                let cur = std::mem::replace(&mut self.current, prev);
                self.redo.push(cur);
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        self.gesture = None;
        match self.redo.pop() {
            Some(next) => {
                let cur = std::mem::replace(&mut self.current, next);
                self.undo.push(cur);
                true
            }
            None => false,
        }
    }
}

/// Where the editor is. `I` is the app's intent type (open a view, quit, and so on), so the
/// state machine stays free of UI types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditMode<I> {
    Viewing,
    Editing,
    /// A dirty session met an exit path. The prompt offers Save, Discard and Keep editing.
    ConfirmLeave {
        intent: I,
    },
}

/// Result of [`PageEditor::save`].
#[derive(Debug, Clone, PartialEq)]
pub enum SaveOutcome<I> {
    /// Persisted. The app adopts `page` as the saved page and then runs `intent`, if any.
    Saved { page: Page, intent: Option<I> },
    /// The persist closure failed. The editor stays in `Editing` (dirty), keeps the staged
    /// page, shows `error` and drops the intent.
    Failed { error: String },
    /// No session was open.
    NotEditing,
}

/// The one Edit toggle per page: Viewing, Editing and ConfirmLeave.
#[derive(Debug, Clone)]
pub struct PageEditor<I> {
    mode: EditMode<I>,
    session: Option<PageEditSession>,
    /// Error banner after a failed save. Cleared by the next successful save or a discard.
    pub error: Option<String>,
}

impl<I> Default for PageEditor<I> {
    fn default() -> Self {
        Self {
            mode: EditMode::Viewing,
            session: None,
            error: None,
        }
    }
}

impl<I> PageEditor<I> {
    pub fn mode(&self) -> &EditMode<I> {
        &self.mode
    }

    /// True in `Editing` and in `ConfirmLeave` (the session is open in both).
    pub fn is_editing(&self) -> bool {
        self.session.is_some()
    }

    pub fn is_confirming(&self) -> bool {
        matches!(self.mode, EditMode::ConfirmLeave { .. })
    }

    pub fn is_dirty(&self) -> bool {
        self.session.as_ref().is_some_and(PageEditSession::is_dirty)
    }

    pub fn session(&self) -> Option<&PageEditSession> {
        self.session.as_ref()
    }

    pub fn session_mut(&mut self) -> Option<&mut PageEditSession> {
        self.session.as_mut()
    }

    /// Viewing to Editing (clean), staging a copy of the saved page. No-op when already editing.
    pub fn begin(&mut self, saved: &Page) {
        if self.session.is_none() {
            self.session = Some(PageEditSession::new(saved.clone()));
            self.mode = EditMode::Editing;
            self.error = None;
        }
    }

    fn close(&mut self) {
        self.session = None;
        self.mode = EditMode::Viewing;
        self.error = None;
    }

    /// Every exit path (Edit toggle, Esc, navigate away, palette, quit) calls this. Returns the
    /// intent when it may run now: always in Viewing, and in a clean session (which closes).
    /// A dirty session moves to `ConfirmLeave { intent }` and returns `None`. Nothing commits.
    /// While a prompt is already open, a new intent is dropped and the open prompt stays.
    pub fn request_leave(&mut self, intent: I) -> Option<I> {
        match self.mode {
            EditMode::Viewing => Some(intent),
            EditMode::ConfirmLeave { .. } => None,
            EditMode::Editing => {
                if self.is_dirty() {
                    self.mode = EditMode::ConfirmLeave { intent };
                    None
                } else {
                    self.close();
                    Some(intent)
                }
            }
        }
    }

    /// Discard (the toolbar button or the prompt button): back to Viewing with the staged page
    /// dropped. Returns the pending intent from a prompt, if any.
    pub fn discard(&mut self) -> Option<I> {
        let mode = std::mem::replace(&mut self.mode, EditMode::Viewing);
        self.close();
        match mode {
            EditMode::ConfirmLeave { intent } => Some(intent),
            _ => None,
        }
    }

    /// Keep editing: closes the prompt, keeps the staged page, drops the intent.
    pub fn keep_editing(&mut self) {
        if self.is_confirming() {
            self.mode = EditMode::Editing;
        }
    }

    /// Save (the toolbar button or the prompt button). The only commit path.
    pub fn save<E: std::fmt::Display>(
        &mut self,
        persist: impl FnOnce(&Page) -> Result<(), E>,
    ) -> SaveOutcome<I> {
        let Some(session) = self.session.as_mut() else {
            return SaveOutcome::NotEditing;
        };
        session.end_gesture();
        match persist(session.current()) {
            Ok(()) => {
                let page = session.current().clone();
                let mode = std::mem::replace(&mut self.mode, EditMode::Viewing);
                self.close();
                let intent = match mode {
                    EditMode::ConfirmLeave { intent } => Some(intent),
                    _ => None,
                };
                SaveOutcome::Saved { page, intent }
            }
            Err(e) => {
                let error = e.to_string();
                self.mode = EditMode::Editing;
                self.error = Some(error.clone());
                SaveOutcome::Failed { error }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Pure page operations. Each keeps ids unique and stable: existing nodes keep their ids, and a
// new node gets a random id that no node of the page already uses.
// ---------------------------------------------------------------------------------------------

/// Every node id in the page (rows, columns, sections, tiles, bindings).
pub fn all_ids(page: &Page) -> HashSet<&str> {
    let mut out = HashSet::new();
    for r in &page.rows {
        out.insert(r.id.as_str());
        for c in &r.columns {
            out.insert(c.id.as_str());
            for s in &c.sections {
                out.insert(s.id.as_str());
                for t in &s.tiles {
                    out.insert(t.id.as_str());
                    for b in &t.bindings {
                        out.insert(b.id.as_str());
                    }
                }
            }
        }
    }
    out
}

/// A random id that no node of `page` uses.
pub fn fresh_id(page: &Page) -> NodeId {
    let ids = all_ids(page);
    loop {
        let id = NodeId::random();
        if !ids.contains(id.as_str()) {
            return id;
        }
    }
}

pub fn tile_count(page: &Page) -> usize {
    page.rows
        .iter()
        .flat_map(|r| &r.columns)
        .flat_map(|c| &c.sections)
        .map(|s| s.tiles.len())
        .sum()
}

pub fn row_index(page: &Page, id: &NodeId) -> Option<usize> {
    page.rows.iter().position(|r| &r.id == id)
}

fn insert_row(page: &mut Page, after: Option<&NodeId>, row: Row) {
    let at = after
        .and_then(|a| row_index(page, a))
        .map_or(page.rows.len(), |i| i + 1);
    page.rows.insert(at, row);
}

/// `n` random ids, distinct from each other and from every node of `page`.
pub fn fresh_ids(page: &Page, n: usize) -> Vec<NodeId> {
    let mut taken = all_ids(page)
        .into_iter()
        .map(str::to_string)
        .collect::<HashSet<String>>();
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let id = NodeId::random();
        if taken.insert(id.0.clone()) {
            out.push(id);
        }
    }
    out
}

/// Add Row: one column with one empty section, below `after` or at the end. `None` at the
/// row limit.
pub fn add_row(page: &mut Page, after: Option<&NodeId>) -> Option<NodeId> {
    if page.rows.len() >= MAX_ROWS {
        return None;
    }
    let mut ids = fresh_ids(page, 3).into_iter();
    let (row_id, col_id, sec_id) = (ids.next()?, ids.next()?, ids.next()?);
    insert_row(
        page,
        after,
        Row {
            id: row_id.clone(),
            kind: RowKind::Tiles,
            height: RowHeight::Auto,
            columns: vec![Column {
                id: col_id,
                weight: 1,
                sections: vec![Section {
                    id: sec_id,
                    tiles: Vec::new(),
                }],
            }],
        },
    );
    Some(row_id)
}

/// Add Title: a `Title` row below `after` or at the end.
pub fn add_title_row(page: &mut Page, after: Option<&NodeId>, text: &str) -> Option<NodeId> {
    if page.rows.len() >= MAX_ROWS {
        return None;
    }
    let id = fresh_id(page);
    insert_row(
        page,
        after,
        Row {
            id: id.clone(),
            kind: RowKind::Title {
                text: text.to_string(),
            },
            height: RowHeight::Auto,
            columns: Vec::new(),
        },
    );
    Some(id)
}

/// Moves a row to final position `to` (clamped). Returns whether the order changed.
pub fn move_row(page: &mut Page, id: &NodeId, to: usize) -> bool {
    let Some(from) = row_index(page, id) else {
        return false;
    };
    let to = to.min(page.rows.len() - 1);
    if from == to {
        return false;
    }
    let row = page.rows.remove(from);
    page.rows.insert(to, row);
    true
}

pub fn remove_row(page: &mut Page, id: &NodeId) -> bool {
    match row_index(page, id) {
        Some(i) => {
            page.rows.remove(i);
            true
        }
        None => false,
    }
}

/// Sets the text of a Title row.
pub fn set_title_text(page: &mut Page, id: &NodeId, text: &str) -> bool {
    match page.rows.iter_mut().find(|r| &r.id == id) {
        Some(Row {
            kind: RowKind::Title { text: t },
            ..
        }) => {
            if t != text {
                *t = text.to_string();
            }
            true
        }
        _ => false,
    }
}

/// Adds a column with one empty section to a Tiles row. `None` at the column limit.
pub fn add_column(page: &mut Page, row_id: &NodeId) -> Option<NodeId> {
    let mut ids = fresh_ids(page, 2).into_iter();
    let (col_id, sec_id) = (ids.next()?, ids.next()?);
    let i = row_index(page, row_id)?;
    let row = &mut page.rows[i];
    if row.kind != RowKind::Tiles || row.columns.len() >= MAX_COLUMNS_PER_ROW {
        return None;
    }
    row.columns.push(Column {
        id: col_id.clone(),
        weight: 1,
        sections: vec![Section {
            id: sec_id,
            tiles: Vec::new(),
        }],
    });
    Some(col_id)
}

fn column_mut<'a>(page: &'a mut Page, id: &NodeId) -> Option<&'a mut Column> {
    page.rows
        .iter_mut()
        .flat_map(|r| r.columns.iter_mut())
        .find(|c| &c.id == id)
}

pub fn remove_column(page: &mut Page, id: &NodeId) -> bool {
    for r in &mut page.rows {
        if let Some(i) = r.columns.iter().position(|c| &c.id == id) {
            r.columns.remove(i);
            return true;
        }
    }
    false
}

/// Sets a column weight, clamped to 1..=12.
pub fn set_column_weight(page: &mut Page, id: &NodeId, weight: u8) -> bool {
    match column_mut(page, id) {
        Some(c) => {
            c.weight = weight.clamp(1, 12);
            true
        }
        None => false,
    }
}

/// Adds an empty section to a column. `None` at the section limit.
pub fn add_section(page: &mut Page, col_id: &NodeId) -> Option<NodeId> {
    let id = fresh_id(page);
    let col = column_mut(page, col_id)?;
    if col.sections.len() >= MAX_SECTIONS_PER_COLUMN {
        return None;
    }
    col.sections.push(Section {
        id: id.clone(),
        tiles: Vec::new(),
    });
    Some(id)
}

fn section_mut<'a>(page: &'a mut Page, id: &NodeId) -> Option<&'a mut Section> {
    page.rows
        .iter_mut()
        .flat_map(|r| r.columns.iter_mut())
        .flat_map(|c| c.sections.iter_mut())
        .find(|s| &s.id == id)
}

pub fn remove_section(page: &mut Page, id: &NodeId) -> bool {
    for c in page.rows.iter_mut().flat_map(|r| r.columns.iter_mut()) {
        if let Some(i) = c.sections.iter().position(|s| &s.id == id) {
            c.sections.remove(i);
            return true;
        }
    }
    false
}

/// Adds `tile` at the end of a section. The tile and each of its bindings get fresh ids.
/// `None` at the section or page tile limit.
pub fn add_tile(page: &mut Page, section_id: &NodeId, mut tile: Tile) -> Option<NodeId> {
    if tile_count(page) >= MAX_TILES_PER_PAGE {
        return None;
    }
    let mut ids = fresh_ids(page, 1 + tile.bindings.len()).into_iter();
    tile.id = ids.next()?;
    for (b, id) in tile.bindings.iter_mut().zip(ids) {
        b.id = id;
    }
    let id = tile.id.clone();
    let sec = section_mut(page, section_id)?;
    if sec.tiles.len() >= MAX_TILES_PER_SECTION {
        return None;
    }
    sec.tiles.push(tile);
    Some(id)
}

pub fn tile<'a>(page: &'a Page, id: &NodeId) -> Option<&'a Tile> {
    page.rows
        .iter()
        .flat_map(|r| &r.columns)
        .flat_map(|c| &c.sections)
        .flat_map(|s| &s.tiles)
        .find(|t| &t.id == id)
}

/// The tile Add tile inserts: a CPU line chart. The drawer then sets its face and sensors.
pub fn new_tile() -> Tile {
    use super::model::{BindingRole, FaceId, SensorBinding, SensorSelector};
    Tile {
        title: "CPU".to_string(),
        face: FaceId("line".to_string()),
        bindings: vec![SensorBinding {
            selector: SensorSelector::Exact {
                path: "cpu/total/utilization".to_string(),
            },
            role: BindingRole::Primary,
            ..SensorBinding::default()
        }],
        ..Tile::default()
    }
}

/// The first tile of the page in row, column, section order.
pub fn first_tile_id(page: &Page) -> Option<NodeId> {
    page.rows
        .iter()
        .flat_map(|r| &r.columns)
        .flat_map(|c| &c.sections)
        .flat_map(|s| &s.tiles)
        .next()
        .map(|t| t.id.clone())
}

pub fn tile_mut<'a>(page: &'a mut Page, id: &NodeId) -> Option<&'a mut Tile> {
    page.rows
        .iter_mut()
        .flat_map(|r| r.columns.iter_mut())
        .flat_map(|c| c.sections.iter_mut())
        .flat_map(|s| s.tiles.iter_mut())
        .find(|t| &t.id == id)
}

pub fn remove_tile(page: &mut Page, id: &NodeId) -> Option<Tile> {
    for s in page
        .rows
        .iter_mut()
        .flat_map(|r| r.columns.iter_mut())
        .flat_map(|c| c.sections.iter_mut())
    {
        if let Some(i) = s.tiles.iter().position(|t| &t.id == id) {
            return Some(s.tiles.remove(i));
        }
    }
    None
}

/// Moves a tile into `to_section` before the tile `before`, or at the end when `before` is
/// `None` or not in that section. The tile keeps its id. Returns whether the page changed.
pub fn move_tile(
    page: &mut Page,
    id: &NodeId,
    to_section: &NodeId,
    before: Option<&NodeId>,
) -> bool {
    if before == Some(id) {
        return false;
    }
    let Some(target) = section_mut(page, to_section) else {
        return false;
    };
    let same_section = target.tiles.iter().any(|t| &t.id == id);
    if !same_section && target.tiles.len() >= MAX_TILES_PER_SECTION {
        return false;
    }
    let before_snapshot = page.clone();
    let Some(t) = remove_tile(page, id) else {
        return false;
    };
    let Some(target) = section_mut(page, to_section) else {
        *page = before_snapshot;
        return false;
    };
    let at = before
        .and_then(|b| target.tiles.iter().position(|x| &x.id == b))
        .unwrap_or(target.tiles.len());
    target.tiles.insert(at, t);
    *page != before_snapshot
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::model::{FaceId, PageId, SensorBinding, SensorSelector};

    fn mk_tile(title: &str) -> Tile {
        Tile {
            title: title.to_string(),
            face: FaceId("line".to_string()),
            bindings: vec![SensorBinding {
                selector: SensorSelector::Exact {
                    path: "cpu/total/utilization".to_string(),
                },
                ..SensorBinding::default()
            }],
            ..Tile::default()
        }
    }

    fn page() -> Page {
        let mut p = Page {
            id: PageId("dashboard".to_string()),
            title: "Dashboard".to_string(),
            ..Page::default()
        };
        add_title_row(&mut p, None, "Pro Telemetry Workspace");
        let r = add_row(&mut p, None).expect("row");
        let sec = p.rows[row_index(&p, &r).expect("idx")].columns[0].sections[0]
            .id
            .clone();
        add_tile(&mut p, &sec, mk_tile("CPU")).expect("tile");
        add_tile(&mut p, &sec, mk_tile("GPU")).expect("tile");
        p
    }

    fn first_section(p: &Page) -> NodeId {
        p.rows
            .iter()
            .flat_map(|r| &r.columns)
            .flat_map(|c| &c.sections)
            .next()
            .expect("section")
            .id
            .clone()
    }

    #[test]
    fn undo_and_redo_over_page() {
        let base = page();
        let mut s = PageEditSession::new(base.clone());
        let (changed, r1) = s.mutate(|p| add_row(p, None));
        assert!(changed && r1.is_some());
        let after_one = s.current().clone();
        s.mutate(|p| add_title_row(p, None, "Network"));
        assert_eq!(s.current().rows.len(), base.rows.len() + 2);
        assert!(s.undo());
        assert_eq!(s.current(), &after_one);
        assert!(s.undo());
        assert_eq!(s.current(), &base);
        assert!(!s.is_dirty(), "undo to the start is clean");
        assert!(!s.undo());
        assert!(s.redo());
        assert_eq!(s.current(), &after_one);
        assert!(s.is_dirty());
        // A new mutation clears redo.
        s.mutate(|p| remove_row(p, &p.rows[0].id.clone()));
        assert!(!s.can_redo());
    }

    #[test]
    fn noop_mutation_makes_no_undo_entry() {
        let mut s = PageEditSession::new(page());
        let (changed, _) = s.mutate(|_| ());
        assert!(!changed);
        assert!(!s.can_undo());
    }

    #[test]
    fn sixty_frame_drag_is_one_undo_entry() {
        let base = page();
        let tid = base.rows[1].columns[0].sections[0].tiles[0].id.clone();
        let mut s = PageEditSession::new(base.clone());
        let key = 0xD4A6;
        for frame in 1..=60u32 {
            s.mutate_coalesced(key, |p| {
                if let Some(t) = tile_mut(p, &tid) {
                    t.min_update_ms = frame * 100;
                }
            });
        }
        s.end_gesture();
        assert_eq!(s.undo_len(), 1);
        assert_eq!(tile(s.current(), &tid).expect("tile").min_update_ms, 6000);
        assert!(s.undo());
        assert_eq!(s.current(), &base);
        // A second gesture after release is a second entry.
        s.mutate_coalesced(key, |p| {
            if let Some(t) = tile_mut(p, &tid) {
                t.title = "X".to_string();
            }
        });
        s.end_gesture();
        s.mutate_coalesced(key, |p| {
            if let Some(t) = tile_mut(p, &tid) {
                t.title = "XY".to_string();
            }
        });
        assert_eq!(s.undo_len(), 2);
    }

    #[test]
    fn undo_history_is_capped() {
        let mut s = PageEditSession::new(page());
        for i in 0..(UNDO_LIMIT + 20) {
            s.mutate(|p| p.title = format!("T{i}"));
        }
        assert_eq!(s.undo_len(), UNDO_LIMIT);
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Intent {
        CloseEditor,
        OpenView(u8),
        Palette(u8),
        Quit,
    }

    const ALL_INTENTS: [Intent; 4] = [
        Intent::CloseEditor,
        Intent::OpenView(3),
        Intent::Palette(2),
        Intent::Quit,
    ];

    fn dirty_editor(saved: &Page) -> PageEditor<Intent> {
        let mut ed = PageEditor::default();
        ed.begin(saved);
        ed.session_mut()
            .expect("session")
            .mutate(|p| add_title_row(p, None, "Staged"));
        assert!(ed.is_dirty());
        ed
    }

    #[test]
    fn discard_restores_the_original() {
        let saved = page();
        let mut ed = dirty_editor(&saved);
        assert_eq!(ed.discard(), None);
        assert_eq!(ed.mode(), &EditMode::Viewing);
        assert!(ed.session().is_none());
        // A fresh edit starts from the saved page, not the staged one.
        ed.begin(&saved);
        assert_eq!(ed.session().expect("session").current(), &saved);
    }

    #[test]
    fn no_exit_path_commits_without_save() {
        let saved = page();
        for intent in ALL_INTENTS {
            let mut persisted: Vec<Page> = Vec::new();
            let mut ed = dirty_editor(&saved);
            // The exit path asks and runs nothing.
            assert_eq!(ed.request_leave(intent.clone()), None);
            assert_eq!(
                ed.mode(),
                &EditMode::ConfirmLeave {
                    intent: intent.clone()
                }
            );
            // A second exit while the prompt is open is dropped.
            assert_eq!(ed.request_leave(Intent::Quit), None);
            // Keep editing keeps the staged page and drops the intent.
            ed.keep_editing();
            assert_eq!(ed.mode(), &EditMode::Editing);
            assert!(ed.is_dirty());
            // Discard from the prompt runs the intent and persists nothing.
            assert_eq!(ed.request_leave(intent.clone()), None);
            assert_eq!(ed.discard(), Some(intent.clone()));
            assert!(persisted.is_empty());
            // Save from the prompt persists the staged page, then runs the intent.
            let mut ed = dirty_editor(&saved);
            let staged = ed.session().expect("s").current().clone();
            ed.request_leave(intent.clone());
            let out = ed.save(|p| {
                persisted.push(p.clone());
                Ok::<(), String>(())
            });
            assert_eq!(
                out,
                SaveOutcome::Saved {
                    page: staged.clone(),
                    intent: Some(intent.clone())
                }
            );
            assert_eq!(persisted, vec![staged]);
            assert_eq!(ed.mode(), &EditMode::Viewing);
        }
    }

    #[test]
    fn clean_session_leaves_at_once() {
        let saved = page();
        let mut ed: PageEditor<Intent> = PageEditor::default();
        assert_eq!(ed.request_leave(Intent::Quit), Some(Intent::Quit));
        ed.begin(&saved);
        assert_eq!(
            ed.request_leave(Intent::OpenView(1)),
            Some(Intent::OpenView(1))
        );
        assert!(!ed.is_editing());
        // Dirty, then undone back to the start, is clean again.
        let mut ed = dirty_editor(&saved);
        ed.session_mut().expect("s").undo();
        assert_eq!(ed.request_leave(Intent::Quit), Some(Intent::Quit));
    }

    #[test]
    fn failed_save_stays_dirty_and_drops_the_intent() {
        let saved = page();
        let mut ed = dirty_editor(&saved);
        let staged = ed.session().expect("s").current().clone();
        ed.request_leave(Intent::Quit);
        let out = ed.save(|_| Err("disk full"));
        assert_eq!(
            out,
            SaveOutcome::Failed {
                error: "disk full".to_string()
            }
        );
        assert_eq!(ed.mode(), &EditMode::Editing);
        assert!(ed.is_dirty());
        assert_eq!(ed.session().expect("s").current(), &staged);
        assert_eq!(ed.error.as_deref(), Some("disk full"));
    }

    #[test]
    fn ids_distinct_after_add_remove_restart_add() {
        let mut p = page();
        let sec = first_section(&p);
        let a = add_tile(&mut p, &sec, mk_tile("A")).expect("a");
        assert!(remove_tile(&mut p, &a).is_some());
        // Restart: a new session from the saved page, as after Save and a relaunch.
        let json =
            crate::pages::model::page_file_to_json(&crate::pages::model::PageFile::new(p.clone()))
                .expect("json");
        let mut p = crate::pages::model::parse_page_file(json.as_bytes())
            .expect("parse")
            .page;
        let mut s = PageEditSession::new(p.clone());
        let (_, b) = s.mutate(|pg| add_tile(pg, &sec, mk_tile("B")));
        let b = b.expect("b");
        assert_ne!(a, b);
        p = s.current().clone();
        let r = add_row(&mut p, None).expect("row");
        add_title_row(&mut p, Some(&r), "T").expect("title");
        let col = p.rows[row_index(&p, &r).expect("r")].columns[0].id.clone();
        add_column(&mut p, &r).expect("col");
        add_section(&mut p, &col).expect("sec");
        // Every id in the page is distinct.
        let mut seen = HashSet::new();
        let mut count = 0;
        for r in &p.rows {
            let mut ids = vec![r.id.clone()];
            for c in &r.columns {
                ids.push(c.id.clone());
                for s in &c.sections {
                    ids.push(s.id.clone());
                    for t in &s.tiles {
                        ids.push(t.id.clone());
                        ids.extend(t.bindings.iter().map(|b| b.id.clone()));
                    }
                }
            }
            for id in ids {
                count += 1;
                assert!(seen.insert(id), "duplicate id");
            }
        }
        assert_eq!(seen.len(), count);
    }

    #[test]
    fn edits_keep_existing_ids_stable() {
        let p0 = page();
        let ids0: HashSet<String> = all_ids(&p0).into_iter().map(str::to_string).collect();
        let mut s = PageEditSession::new(p0);
        let tid = s.current().rows[1].columns[0].sections[0].tiles[0]
            .id
            .clone();
        s.mutate(|p| {
            add_row(p, None);
            if let Some(t) = tile_mut(p, &tid) {
                t.title = "Renamed".to_string();
            }
            let r = p.rows[1].id.clone();
            move_row(p, &r, 0);
        });
        let ids1: HashSet<String> = all_ids(s.current())
            .into_iter()
            .map(str::to_string)
            .collect();
        assert!(ids0.is_subset(&ids1), "no existing id changes on edit");
    }

    #[test]
    fn move_row_and_tile() {
        let mut p = page();
        let title = p.rows[0].id.clone();
        assert!(move_row(&mut p, &title, 99));
        assert_eq!(p.rows.last().expect("last").id, title);
        assert!(!move_row(&mut p, &title, 1));
        let sec = first_section(&p);
        let a = p.rows[0].columns[0].sections[0].tiles[0].id.clone();
        let b = p.rows[0].columns[0].sections[0].tiles[1].id.clone();
        // Move a after b (to the end), then back before b.
        assert!(move_tile(&mut p, &a, &sec, None));
        assert_eq!(p.rows[0].columns[0].sections[0].tiles[1].id, a);
        assert!(move_tile(&mut p, &a, &sec, Some(&b)));
        assert_eq!(p.rows[0].columns[0].sections[0].tiles[0].id, a);
        // Between sections.
        let r2 = add_row(&mut p, None).expect("row");
        let sec2 = p.rows[row_index(&p, &r2).expect("r")].columns[0].sections[0]
            .id
            .clone();
        assert!(move_tile(&mut p, &a, &sec2, None));
        assert_eq!(p.rows[0].columns[0].sections[0].tiles.len(), 1);
        assert_eq!(tile(&p, &a).expect("a").title, "CPU");
        // Unknown target changes nothing.
        let before = p.clone();
        assert!(!move_tile(&mut p, &a, &NodeId("nope".to_string()), None));
        assert_eq!(p, before);
    }

    #[test]
    fn add_row_shape_and_limits() {
        let mut p = page();
        let first = p.rows[0].id.clone();
        let r = add_row(&mut p, Some(&first)).expect("row");
        assert_eq!(
            row_index(&p, &r),
            Some(1),
            "inserted below the selected row"
        );
        let row = &p.rows[1];
        assert_eq!(row.kind, RowKind::Tiles);
        assert_eq!(row.columns.len(), 1);
        assert_eq!(row.columns[0].sections.len(), 1);
        assert!(row.columns[0].sections[0].tiles.is_empty());
        while p.rows.len() < MAX_ROWS {
            add_title_row(&mut p, None, "x").expect("title");
        }
        assert!(add_row(&mut p, None).is_none());
        assert!(add_title_row(&mut p, None, "y").is_none());
    }
}
