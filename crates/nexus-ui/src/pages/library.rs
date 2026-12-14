//! The set of pages (Edit Page spec, "Pages and templates", PR 7). UI-free.
//!
//! [`PageLibrary`] owns the page index and the saved copy of every listed page. Every page
//! action (add, rename, reorder, hide, show, reset, delete, and the editor's Save) goes
//! through it, so the files and the index change together:
//!
//! - A page file is written before the index names it (add), and the index drops a page
//!   before its file is removed (delete). A crash between the two leaves an unlisted file,
//!   never an index entry whose file was deleted on purpose.
//! - With `write == false` (test and screenshot runs) every action runs in memory only.
//! - An index saved by a newer Nexus blocks every index action. A page saved by a newer Nexus
//!   blocks every action that writes or deletes that page.
//! - A listed page that fails to load never stops the others: it loads through the recovery
//!   ladder (`.bak`, then an empty page; the template is unknown when the file is unreadable)
//!   and keeps its index entry.

use super::model::{Page, PageId, TemplateId};
use super::registry::FaceRegistry;
use super::store::{
    self, DASHBOARD_PAGE_ID, MAX_TEXT_CHARS, NEWER_PAGE_MESSAGE, PageIndex, PageSource, StoreError,
};
use super::templates::template_page;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Shown when the page index came from a newer Nexus.
pub const NEWER_INDEX_MESSAGE: &str = "The page list was saved by a newer Nexus version";

/// Why a page action did not run. Nothing was written when this is returned.
#[derive(Debug, thiserror::Error)]
pub enum PageOpError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("{0}")]
    Refused(String),
}

fn refused(msg: impl Into<String>) -> PageOpError {
    PageOpError::Refused(msg.into())
}

/// One sidebar row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageEntry {
    pub id: PageId,
    pub title: String,
    pub template: Option<TemplateId>,
    pub hidden: bool,
}

impl PageEntry {
    pub fn is_dashboard(&self) -> bool {
        self.id.as_str() == DASHBOARD_PAGE_ID
    }
}

#[derive(Debug, Clone)]
pub struct PageLibrary {
    dir: PathBuf,
    write: bool,
    index: PageIndex,
    index_blocked: Option<String>,
    pages: HashMap<PageId, Page>,
    blocked: HashMap<PageId, String>,
    empty: Page,
}

impl PageLibrary {
    /// Builds the library from the start-up result. `dashboard` is the page `startup` loaded
    /// (with its legacy fallback). Every other listed page loads through the recovery ladder.
    /// Returns log lines for recoveries. Never fails.
    pub fn open(
        dir: &Path,
        write: bool,
        startup: &store::Startup,
        registry: &FaceRegistry,
    ) -> (Self, Vec<String>) {
        let mut notes = Vec::new();
        let mut lib = Self {
            dir: dir.to_path_buf(),
            write,
            index: startup.index.clone(),
            index_blocked: startup.index_newer.then(|| NEWER_INDEX_MESSAGE.to_string()),
            pages: HashMap::new(),
            blocked: HashMap::new(),
            empty: Page::default(),
        };
        let dash = PageId(DASHBOARD_PAGE_ID.to_string());
        let mut dash_page = startup.page.clone();
        dash_page.id = dash.clone();
        lib.pages.insert(dash.clone(), dash_page);
        if let Some(msg) = &startup.save_blocked {
            lib.blocked.insert(dash.clone(), msg.clone());
        }
        lib.normalize_index();
        let ids: Vec<PageId> = lib.index.order.clone();
        for id in ids {
            if id == dash {
                continue;
            }
            let (page, source, pnotes) = store::load_page(dir, id.as_str(), registry, &mut || None);
            notes.extend(pnotes);
            if source == PageSource::NewerVersion {
                lib.blocked
                    .insert(id.clone(), NEWER_PAGE_MESSAGE.to_string());
            }
            lib.pages.insert(id, page);
        }
        (lib, notes)
    }

    /// In-memory repair of an index that breaks an invariant (duplicates, a hidden id that is
    /// not listed, no visible page, a start page that is hidden). Written with the next index
    /// action.
    fn normalize_index(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.index.order.retain(|p| seen.insert(p.clone()));
        let dash = PageId(DASHBOARD_PAGE_ID.to_string());
        if !self.index.order.contains(&dash) {
            self.index.order.insert(0, dash.clone());
        }
        let order = self.index.order.clone();
        let mut hseen = std::collections::HashSet::new();
        self.index
            .hidden
            .retain(|p| order.contains(p) && hseen.insert(p.clone()));
        if self.visible_ids_of(&self.index).is_empty() {
            self.index.hidden.retain(|p| *p != dash);
        }
        fix_start(&mut self.index);
    }

    fn visible_ids_of(&self, index: &PageIndex) -> Vec<PageId> {
        index
            .order
            .iter()
            .filter(|p| !index.hidden.contains(p))
            .cloned()
            .collect()
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn index(&self) -> &PageIndex {
        &self.index
    }

    /// Every listed page in index order, hidden ones included.
    pub fn entries(&self) -> Vec<PageEntry> {
        self.index
            .order
            .iter()
            .map(|id| {
                let page = self.pages.get(id);
                PageEntry {
                    id: id.clone(),
                    title: page
                        .map(|p| p.title.clone())
                        .filter(|t| !t.trim().is_empty())
                        .unwrap_or_else(|| "Untitled".to_string()),
                    template: page.and_then(|p| p.template.clone()),
                    hidden: self.index.hidden.contains(id),
                }
            })
            .collect()
    }

    pub fn visible_count(&self) -> usize {
        self.visible_ids_of(&self.index).len()
    }

    pub fn contains(&self, id: &PageId) -> bool {
        self.index.order.contains(id)
    }

    /// The saved copy of a listed page.
    pub fn page(&self, id: &PageId) -> Option<&Page> {
        self.pages.get(id)
    }

    /// Iterates over every saved page in the library.
    pub fn pages(&self) -> impl Iterator<Item = &Page> {
        self.pages.values()
    }

    /// The saved copy of `id`, else of the Dashboard page (always loaded), else an empty page.
    pub fn page_or_dashboard(&self, id: &PageId) -> &Page {
        self.pages
            .get(id)
            .or_else(|| self.pages.get(&PageId(DASHBOARD_PAGE_ID.to_string())))
            .unwrap_or(&self.empty)
    }

    /// The message to show instead of saving `id`, when its file came from a newer Nexus.
    pub fn save_blocked(&self, id: &PageId) -> Option<&str> {
        self.blocked.get(id).map(String::as_str)
    }

    /// The start page: `startPage` when listed and visible, else the first visible page.
    pub fn start_page(&self) -> PageId {
        let visible = self.visible_ids_of(&self.index);
        self.index
            .start_page
            .clone()
            .filter(|p| visible.contains(p))
            .or_else(|| visible.first().cloned())
            .unwrap_or_else(|| PageId(DASHBOARD_PAGE_ID.to_string()))
    }

    fn commit_index(&mut self, mut next: PageIndex) -> Result<(), PageOpError> {
        if let Some(msg) = &self.index_blocked {
            return Err(refused(msg.clone()));
        }
        fix_start(&mut next);
        if self.write {
            store::save_index(&self.dir, &next)?;
        }
        self.index = next;
        Ok(())
    }

    fn check_writable(&self, id: &PageId) -> Result<(), PageOpError> {
        if !self.contains(id) {
            return Err(refused(format!("no page `{}`", id.as_str())));
        }
        if let Some(msg) = self.blocked.get(id) {
            return Err(refused(msg.clone()));
        }
        Ok(())
    }

    fn write_page(&mut self, page: Page, registry: &FaceRegistry) -> Result<(), PageOpError> {
        store::check_page(&page, registry)?;
        if self.write {
            store::save_page(&self.dir, &page, registry)?;
        }
        self.pages.insert(page.id.clone(), page);
        Ok(())
    }

    /// The editor's Save: the only commit path of a page edit. Writes the page and, when
    /// `index.json` is missing (a failed first write), the whole in-memory index, never a
    /// one-page index that would drop the other pages.
    ///
    /// `Ok(Some(warning))`: the page was written, only the index write failed.
    pub fn save_page(
        &mut self,
        page: &Page,
        registry: &FaceRegistry,
    ) -> Result<Option<String>, PageOpError> {
        self.check_writable(&page.id)?;
        if self.write {
            fs::create_dir_all(&self.dir).map_err(StoreError::from)?;
        }
        self.write_page(page.clone(), registry)?;
        if self.write
            && self.index_blocked.is_none()
            && !self.dir.join(store::INDEX_FILE).exists()
            && let Err(e) = store::save_index(&self.dir, &self.index)
        {
            return Ok(Some(format!(
                "The page was saved, but the page index was not written: {e}"
            )));
        }
        Ok(None)
    }

    /// A page id that the index, the loaded pages and the folder do not use.
    fn fresh_page_id(&self) -> PageId {
        loop {
            let id = PageId::random();
            let path = store::page_path(&self.dir, id.as_str());
            let on_disk = path.exists() || store::with_suffix(&path, ".bak").exists();
            if store::file_name_ok(id.as_str())
                && !self.index.order.contains(&id)
                && !self.pages.contains_key(&id)
                && !on_disk
            {
                return id;
            }
        }
    }

    /// Adds a page built from `template` (`builtin.blank` for a blank page) at the end of the
    /// list. The page file is written first, then the index. Returns the new id.
    pub fn add_page(
        &mut self,
        template: &TemplateId,
        registry: &FaceRegistry,
    ) -> Result<PageId, PageOpError> {
        if let Some(msg) = &self.index_blocked {
            return Err(refused(msg.clone()));
        }
        let Some(mut page) = template_page(template) else {
            return Err(refused(format!("unknown template `{}`", template.0)));
        };
        if template.0 == super::templates::DASHBOARD_TEMPLATE_ID {
            return Err(refused("there is only one Dashboard page"));
        }
        page.id = self.fresh_page_id();
        page.title = self.unique_title(&page.title);
        self.insert_new_page(page, registry)
    }

    /// Writes a new page file, then appends the page to the index. When the index write
    /// fails the new file is removed again, so the folder and the index stay consistent.
    fn insert_new_page(
        &mut self,
        page: Page,
        registry: &FaceRegistry,
    ) -> Result<PageId, PageOpError> {
        store::check_page(&page, registry)?;
        if self.write {
            fs::create_dir_all(&self.dir).map_err(StoreError::from)?;
            store::save_page(&self.dir, &page, registry)?;
        }
        let mut next = self.index.clone();
        next.order.push(page.id.clone());
        if let Err(e) = self.commit_index(next) {
            // Keep the folder consistent with the index: drop the unlisted new file.
            if self.write {
                let _ = fs::remove_file(store::page_path(&self.dir, page.id.as_str()));
            }
            return Err(e);
        }
        let id = page.id.clone();
        self.pages.insert(id.clone(), page);
        Ok(id)
    }

    /// Imports a page that passed the import checks (`transfer::import_page_bytes`) as a NEW
    /// page at the end of the list (spec, "Export and import"):
    ///
    /// - the page and every row, column, section, tile and binding get new random ids, so
    ///   nothing from the file (its page id included) ever names a file or meets an id in use;
    /// - a title that another page uses gets " (2)" or the next free number;
    /// - a `template` this Nexus does not know is dropped, so Reset is offered only when it
    ///   can work.
    ///
    /// The page file is written first, then the index. Returns the new id. On an error
    /// nothing is written and the page list is unchanged.
    pub fn import_page(
        &mut self,
        mut page: Page,
        registry: &FaceRegistry,
    ) -> Result<PageId, PageOpError> {
        if let Some(msg) = &self.index_blocked {
            return Err(refused(msg.clone()));
        }
        super::transfer::reassign_ids(&mut page);
        page.id = self.fresh_page_id();
        let taken: Vec<&str> = self.pages.values().map(|p| p.title.as_str()).collect();
        page.title = super::transfer::import_title(&page.title, &taken);
        if page.template.as_ref().and_then(template_page).is_none() {
            page.template = None;
            page.template_revision = 0;
        }
        self.insert_new_page(page, registry)
    }

    /// `base`, or `base 2`, `base 3`, ... when another page already has that title.
    fn unique_title(&self, base: &str) -> String {
        let taken: Vec<&str> = self.pages.values().map(|p| p.title.as_str()).collect();
        if !taken.contains(&base) {
            return base.to_string();
        }
        (2..)
            .map(|n| format!("{base} {n}"))
            .find(|t| !taken.contains(&t.as_str()))
            .unwrap_or_else(|| base.to_string())
    }

    /// Renames a page. Only the title in its file changes; the id and the file name stay.
    pub fn rename(
        &mut self,
        id: &PageId,
        title: &str,
        registry: &FaceRegistry,
    ) -> Result<(), PageOpError> {
        self.check_writable(id)?;
        let title = title.trim();
        if title.is_empty() {
            return Err(refused("a page title cannot be empty"));
        }
        if title.chars().count() > MAX_TEXT_CHARS {
            return Err(refused(format!(
                "a page title is at most {MAX_TEXT_CHARS} characters"
            )));
        }
        let mut page = self.pages.get(id).cloned().unwrap_or_default();
        if page.title == title {
            return Ok(());
        }
        page.id = id.clone();
        page.title = title.to_string();
        self.write_page(page, registry)
    }

    /// The visible page `delta` places from `id` (Move Up is -1, Move Down is +1). Hidden pages
    /// do not count: the sidebar shows visible pages only. `None` at either end, for a hidden
    /// page and for `delta == 0`.
    fn visible_neighbor(&self, id: &PageId, delta: isize) -> Option<PageId> {
        let visible = self.visible_ids_of(&self.index);
        let from = visible.iter().position(|p| p == id)?;
        let to = from as isize + delta;
        if delta == 0 || to < 0 || to as usize >= visible.len() {
            return None;
        }
        visible.get(to as usize).cloned()
    }

    /// True when Move Up (`delta` -1) or Move Down (+1) can move `id` among the visible pages.
    pub fn can_move(&self, id: &PageId, delta: isize) -> bool {
        self.visible_neighbor(id, delta).is_some()
    }

    /// Moves a page past its visible neighbor (Move Up is -1, Move Down is +1). Hidden pages
    /// are skipped and keep their places relative to each other. Returns `false` at either end.
    pub fn move_page(&mut self, id: &PageId, delta: isize) -> Result<bool, PageOpError> {
        let Some(from) = self.index.order.iter().position(|p| p == id) else {
            return Err(refused(format!("no page `{}`", id.as_str())));
        };
        let Some(target) = self.visible_neighbor(id, delta) else {
            return Ok(false);
        };
        let mut next = self.index.clone();
        let moved = next.order.remove(from);
        let Some(t) = next.order.iter().position(|p| *p == target) else {
            return Ok(false);
        };
        // Down: after the target. Up: before it.
        let to = if delta > 0 { t + 1 } else { t };
        next.order.insert(to, moved);
        self.commit_index(next)?;
        Ok(true)
    }

    /// Hides or shows a page. The last visible page cannot be hidden.
    pub fn set_hidden(&mut self, id: &PageId, hidden: bool) -> Result<(), PageOpError> {
        if !self.contains(id) {
            return Err(refused(format!("no page `{}`", id.as_str())));
        }
        let is_hidden = self.index.hidden.contains(id);
        if is_hidden == hidden {
            return Ok(());
        }
        let mut next = self.index.clone();
        if hidden {
            if self.visible_count() <= 1 {
                return Err(refused("the last visible page cannot be hidden"));
            }
            next.hidden.push(id.clone());
        } else {
            next.hidden.retain(|p| p != id);
        }
        self.commit_index(next)
    }

    /// Replaces the rows of a page made from a template with the template rows. The id,
    /// title, icon, margin and load mode stay. The previous file is kept as `.bak`.
    pub fn reset_to_template(
        &mut self,
        id: &PageId,
        registry: &FaceRegistry,
    ) -> Result<(), PageOpError> {
        self.check_writable(id)?;
        let Some(page) = self.pages.get(id).cloned() else {
            return Err(refused(format!("no page `{}`", id.as_str())));
        };
        let Some(tpl) = page.template.as_ref().and_then(template_page) else {
            return Err(refused("this page was not made from a template"));
        };
        let reset = Page {
            rows: tpl.rows,
            template_revision: tpl.template_revision,
            ..page
        };
        self.write_page(reset, registry)
    }

    /// Deletes a page: the index drops it first, then `<id>.json` and `<id>.json.bak` are
    /// removed. The Dashboard page cannot be deleted (hide it instead).
    pub fn delete(&mut self, id: &PageId) -> Result<Vec<String>, PageOpError> {
        if id.as_str() == DASHBOARD_PAGE_ID {
            return Err(refused(
                "the Dashboard page cannot be deleted; hide it instead",
            ));
        }
        self.check_writable(id)?;
        let mut next = self.index.clone();
        next.order.retain(|p| p != id);
        next.hidden.retain(|p| p != id);
        if self.visible_ids_of(&next).is_empty() {
            // Never leave the list with no visible page: show the Dashboard again.
            next.hidden.retain(|p| p.as_str() != DASHBOARD_PAGE_ID);
        }
        self.commit_index(next)?;
        self.pages.remove(id);
        let mut notes = Vec::new();
        if self.write && store::file_name_ok(id.as_str()) {
            let path = store::page_path(&self.dir, id.as_str());
            for p in [path.clone(), store::with_suffix(&path, ".bak")] {
                match fs::remove_file(&p) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => notes.push(format!("could not remove {}: {e}", p.display())),
                }
            }
        }
        Ok(notes)
    }

    /// Checks the index invariants. Used by tests after every action and after a restart.
    pub fn check_invariants(&self) -> Result<(), String> {
        let idx = &self.index;
        let mut seen = std::collections::HashSet::new();
        if !idx.order.iter().all(|p| seen.insert(p)) {
            return Err("duplicate id in order".into());
        }
        if !idx.order.iter().any(|p| p.as_str() == DASHBOARD_PAGE_ID) {
            return Err("order does not list the Dashboard".into());
        }
        if !idx.hidden.iter().all(|p| idx.order.contains(p)) {
            return Err("hidden id not in order".into());
        }
        let visible = self.visible_ids_of(idx);
        if visible.is_empty() {
            return Err("no visible page".into());
        }
        match &idx.start_page {
            Some(s) if visible.contains(s) => {}
            other => return Err(format!("start page {other:?} is not a visible page")),
        }
        if !idx.order.iter().all(|p| self.pages.contains_key(p)) {
            return Err("a listed page has no loaded copy".into());
        }
        Ok(())
    }
}

/// Points `startPage` at a visible page: kept when visible, else the first visible page.
fn fix_start(index: &mut PageIndex) {
    let visible: Vec<&PageId> = index
        .order
        .iter()
        .filter(|p| !index.hidden.contains(p))
        .collect();
    let ok = index
        .start_page
        .as_ref()
        .is_some_and(|s| visible.contains(&s));
    if !ok {
        index.start_page = visible.first().map(|p| (*p).clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::faces::PageEngine;
    use crate::pages::store::{INDEX_FILE, page_path, startup};
    use crate::pages::templates::{
        BLANK_TEMPLATE_ID, NETWORK_TEMPLATE_ID, PERFORMANCE_TEMPLATE_ID,
    };

    fn tmp_dir(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        std::env::temp_dir().join(format!("nexus_lib_{name}_{}_{nanos}", std::process::id()))
    }

    fn reg() -> FaceRegistry {
        FaceRegistry::builtin()
    }

    fn tid(s: &str) -> TemplateId {
        TemplateId(s.to_string())
    }

    /// A start, as the app does it: `startup` then `PageLibrary::open`.
    fn boot(dir: &Path, write: bool) -> PageLibrary {
        let s = startup(dir, &PageEngine::new_default_summary(), &reg(), write);
        let (lib, _) = PageLibrary::open(dir, write, &s, &reg());
        lib.check_invariants().expect("invariants after start");
        lib
    }

    fn ok(lib: &PageLibrary) {
        lib.check_invariants().expect("invariants");
    }

    fn ids(lib: &PageLibrary) -> Vec<String> {
        lib.index().order.iter().map(|p| p.0.clone()).collect()
    }

    #[test]
    fn one_page_install_lists_the_dashboard_only() {
        let dir = tmp_dir("one");
        let lib = boot(&dir, true);
        assert_eq!(ids(&lib), vec![DASHBOARD_PAGE_ID]);
        assert_eq!(lib.visible_count(), 1);
        assert_eq!(lib.start_page().as_str(), DASHBOARD_PAGE_ID);
        assert_eq!(lib.entries()[0].title, "Dashboard");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn add_rename_reorder_hide_round_trip_through_a_restart() {
        let dir = tmp_dir("ops");
        let mut lib = boot(&dir, true);
        let perf = lib
            .add_page(&tid(PERFORMANCE_TEMPLATE_ID), &reg())
            .expect("add");
        ok(&lib);
        let blank = lib.add_page(&tid(BLANK_TEMPLATE_ID), &reg()).expect("add");
        ok(&lib);
        assert!(page_path(&dir, perf.as_str()).exists());
        assert!(page_path(&dir, blank.as_str()).exists());
        assert_eq!(
            ids(&lib),
            vec![DASHBOARD_PAGE_ID, perf.as_str(), blank.as_str()]
        );

        lib.rename(&perf, "  My perf  ", &reg()).expect("rename");
        ok(&lib);
        assert!(lib.rename(&perf, "   ", &reg()).is_err());
        assert!(lib.move_page(&blank, -1).expect("move"));
        ok(&lib);
        assert!(!lib.move_page(&blank, -5).expect("out of range is a no-op"));
        assert_eq!(
            ids(&lib),
            vec![DASHBOARD_PAGE_ID, blank.as_str(), perf.as_str()]
        );
        lib.set_hidden(&blank, true).expect("hide");
        ok(&lib);
        assert_eq!(lib.visible_count(), 2);

        let again = boot(&dir, true);
        assert_eq!(again.index(), lib.index());
        assert_eq!(again.page(&perf).map(|p| p.title.as_str()), Some("My perf"));
        assert_eq!(again.page(&perf), lib.page(&perf));
        assert!(again.entries().iter().any(|e| e.id == blank && e.hidden));
        // The id and file name stay after a rename.
        assert!(page_path(&dir, perf.as_str()).exists());

        let mut again = again;
        again.set_hidden(&blank, false).expect("show");
        ok(&again);
        assert_eq!(again.visible_count(), 3);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn last_visible_page_cannot_be_hidden_and_start_page_moves() {
        let dir = tmp_dir("hide");
        let mut lib = boot(&dir, true);
        let dash = PageId(DASHBOARD_PAGE_ID.into());
        assert!(lib.set_hidden(&dash, true).is_err());
        let net = lib
            .add_page(&tid(NETWORK_TEMPLATE_ID), &reg())
            .expect("add");
        lib.set_hidden(&dash, true).expect("hide the Dashboard");
        ok(&lib);
        assert_eq!(lib.start_page(), net);
        assert_eq!(lib.index().start_page.as_ref(), Some(&net));
        assert!(lib.set_hidden(&net, true).is_err());
        // Deleting the only visible page shows the Dashboard again.
        lib.delete(&net).expect("delete");
        ok(&lib);
        assert_eq!(lib.visible_count(), 1);
        assert_eq!(lib.start_page(), dash);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_removes_file_and_index_entry_and_spares_the_dashboard() {
        let dir = tmp_dir("delete");
        let mut lib = boot(&dir, true);
        let a = lib
            .add_page(&tid(PERFORMANCE_TEMPLATE_ID), &reg())
            .expect("add");
        let b = lib.add_page(&tid(BLANK_TEMPLATE_ID), &reg()).expect("add");
        // A save makes a .bak of the first copy.
        let mut edited = lib.page(&a).cloned().expect("page");
        edited.title = "Edited".into();
        lib.save_page(&edited, &reg()).expect("save");
        let path = page_path(&dir, a.as_str());
        assert!(store::with_suffix(&path, ".bak").exists());

        lib.delete(&a).expect("delete");
        ok(&lib);
        assert!(!path.exists());
        assert!(!store::with_suffix(&path, ".bak").exists());
        assert!(!lib.contains(&a));
        assert!(page_path(&dir, b.as_str()).exists(), "other page kept");
        assert!(page_path(&dir, DASHBOARD_PAGE_ID).exists());

        let dash = PageId(DASHBOARD_PAGE_ID.into());
        assert!(lib.delete(&dash).is_err());
        assert!(page_path(&dir, DASHBOARD_PAGE_ID).exists());

        let again = boot(&dir, true);
        assert_eq!(ids(&again), vec![DASHBOARD_PAGE_ID, b.as_str()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reset_restores_template_rows_and_keeps_title() {
        let dir = tmp_dir("reset");
        let mut lib = boot(&dir, true);
        let a = lib
            .add_page(&tid(PERFORMANCE_TEMPLATE_ID), &reg())
            .expect("add");
        let original_rows = lib.page(&a).expect("page").rows.len();
        let mut edited = lib.page(&a).cloned().expect("page");
        edited.rows.truncate(1);
        edited.title = "Mine".into();
        lib.save_page(&edited, &reg()).expect("save");
        lib.reset_to_template(&a, &reg()).expect("reset");
        ok(&lib);
        let p = lib.page(&a).expect("page");
        assert_eq!(p.rows.len(), original_rows);
        assert_eq!(p.title, "Mine");
        assert_eq!(p.id, a);
        let again = boot(&dir, true);
        assert_eq!(again.page(&a), lib.page(&a));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_or_missing_listed_page_does_not_crash_or_wipe_others() {
        let dir = tmp_dir("corrupt");
        let mut lib = boot(&dir, true);
        let a = lib
            .add_page(&tid(PERFORMANCE_TEMPLATE_ID), &reg())
            .expect("add");
        let b = lib
            .add_page(&tid(NETWORK_TEMPLATE_ID), &reg())
            .expect("add");
        let c = lib.add_page(&tid(BLANK_TEMPLATE_ID), &reg()).expect("add");
        let b_saved = lib.page(&b).cloned();
        let dash_saved = lib.page(&PageId(DASHBOARD_PAGE_ID.into())).cloned();
        // a: garbage. c: file removed, no .bak.
        fs::write(page_path(&dir, a.as_str()), b"{ not json").expect("write");
        fs::remove_file(page_path(&dir, c.as_str())).expect("rm");

        let again = boot(&dir, true);
        assert_eq!(ids(&again), ids(&lib), "every entry stays listed");
        assert_eq!(again.page(&b).cloned(), b_saved, "other page untouched");
        assert_eq!(
            again.page(&PageId(DASHBOARD_PAGE_ID.into())).cloned(),
            dash_saved
        );
        // The corrupt file was moved aside, never deleted.
        let moved = fs::read_dir(&dir)
            .expect("dir")
            .filter_map(Result::ok)
            .any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(&format!("{}.json.corrupt-", a.as_str()))
            });
        assert!(moved);
        assert!(again.page(&a).is_some_and(|p| p.rows.is_empty()));
        assert!(again.page(&c).is_some_and(|p| p.rows.is_empty()));
        // The broken entries can still be deleted.
        let mut again = again;
        again.delete(&a).expect("delete a");
        again.delete(&c).expect("delete c");
        ok(&again);
        assert_eq!(ids(&again), vec![DASHBOARD_PAGE_ID, b.as_str()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_index_with_bak_keeps_all_pages() {
        let dir = tmp_dir("index_bak");
        let mut lib = boot(&dir, true);
        let a = lib
            .add_page(&tid(PERFORMANCE_TEMPLATE_ID), &reg())
            .expect("add");
        let b = lib.add_page(&tid(BLANK_TEMPLATE_ID), &reg()).expect("add");
        fs::write(dir.join(INDEX_FILE), b"garbage").expect("write");
        let again = boot(&dir, true);
        // The .bak holds the index before the last add; the rebuild path never drops files.
        assert!(again.contains(&a));
        assert!(page_path(&dir, b.as_str()).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn restored_index_bak_gains_new_pages_and_drops_deleted_ones() {
        let dir = tmp_dir("index_bak_reconcile");
        let mut lib = boot(&dir, true);
        let a = lib
            .add_page(&tid(PERFORMANCE_TEMPLATE_ID), &reg())
            .expect("add");
        let b = lib.add_page(&tid(BLANK_TEMPLATE_ID), &reg()).expect("add");
        let c = lib
            .add_page(&tid(NETWORK_TEMPLATE_ID), &reg())
            .expect("add");
        lib.delete(&b).expect("delete");
        assert!(!page_path(&dir, b.as_str()).exists());
        let d = lib.add_page(&tid(BLANK_TEMPLATE_ID), &reg()).expect("add");
        // .bak: dashboard, a, c (before the add of d). index.json: dashboard, a, c, d.
        fs::write(dir.join(INDEX_FILE), b"garbage").expect("write");
        let again = boot(&dir, true);
        ok(&again);
        let got = ids(&again);
        assert!(got.contains(&a.as_str().to_string()));
        assert!(got.contains(&c.as_str().to_string()));
        assert!(
            got.contains(&d.as_str().to_string()),
            "a page file the .bak does not list is appended"
        );
        assert!(
            !got.contains(&b.as_str().to_string()),
            "deleted page stays gone"
        );
        assert!(
            !again.index().hidden.contains(&d),
            "appended pages are visible"
        );
        assert_eq!(got.last().map(String::as_str), Some(d.as_str()));
        // The repaired index was written back.
        let third = boot(&dir, true);
        assert_eq!(third.index(), again.index());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn restored_index_bak_never_re_adds_a_page_whose_file_is_gone() {
        let dir = tmp_dir("index_bak_gone");
        let mut lib = boot(&dir, true);
        let a = lib.add_page(&tid(BLANK_TEMPLATE_ID), &reg()).expect("add");
        let b = lib.add_page(&tid(BLANK_TEMPLATE_ID), &reg()).expect("add");
        // .bak lists dashboard and a. Remove a's files behind the app's back.
        let _ = fs::remove_file(page_path(&dir, a.as_str()));
        let _ = fs::remove_file(dir.join(format!("{}.json.bak", a.as_str())));
        fs::write(dir.join(INDEX_FILE), b"garbage").expect("write");
        let again = boot(&dir, true);
        ok(&again);
        assert_eq!(ids(&again), vec![DASHBOARD_PAGE_ID, b.as_str()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn move_up_and_down_skip_hidden_pages() {
        let dir = tmp_dir("move_visible");
        let mut lib = boot(&dir, true);
        let a = lib.add_page(&tid(BLANK_TEMPLATE_ID), &reg()).expect("add");
        let h = lib.add_page(&tid(BLANK_TEMPLATE_ID), &reg()).expect("add");
        let b = lib.add_page(&tid(BLANK_TEMPLATE_ID), &reg()).expect("add");
        lib.set_hidden(&h, true).expect("hide");
        // Visible: dashboard, a, b. Order: dashboard, a, h, b.
        assert!(!lib.can_move(&b, 1), "b is the last visible page");
        assert!(lib.can_move(&b, -1));
        assert!(!lib.can_move(&h, -1), "a hidden page has no visible place");
        assert!(lib.move_page(&b, -1).expect("move"));
        ok(&lib);
        assert_eq!(
            ids(&lib),
            vec![DASHBOARD_PAGE_ID, b.as_str(), a.as_str(), h.as_str()],
            "one press moves b past one visible page"
        );
        assert!(lib.move_page(&b, 1).expect("move"));
        assert_eq!(
            ids(&lib),
            vec![DASHBOARD_PAGE_ID, a.as_str(), b.as_str(), h.as_str()]
        );
        assert!(
            !lib.move_page(&b, 1).expect("end"),
            "b is last among visible pages"
        );
        assert!(!lib.can_move(&lib.start_page(), -1));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ids_are_unique_and_safe_file_names() {
        let dir = tmp_dir("ids");
        let mut lib = boot(&dir, true);
        let mut seen = std::collections::HashSet::new();
        seen.insert(DASHBOARD_PAGE_ID.to_string());
        for _ in 0..12 {
            let id = lib.add_page(&tid(BLANK_TEMPLATE_ID), &reg()).expect("add");
            assert!(store::file_name_ok(id.as_str()), "{}", id.as_str());
            assert!(seen.insert(id.0.clone()), "duplicate {}", id.as_str());
        }
        // Delete, restart, add again: still distinct.
        let first = lib.index().order[1].clone();
        lib.delete(&first).expect("delete");
        let mut again = boot(&dir, true);
        let id = again
            .add_page(&tid(BLANK_TEMPLATE_ID), &reg())
            .expect("add");
        assert!(!again.index().order[..again.index().order.len() - 1].contains(&id));
        assert_ne!(id, first);
        ok(&again);
        // Titles of the blank pages are distinct.
        let titles: std::collections::HashSet<String> =
            again.entries().into_iter().map(|e| e.title).collect();
        assert_eq!(titles.len(), again.entries().len());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_write_mode_keeps_everything_in_memory() {
        let dir = tmp_dir("memory");
        let mut lib = boot(&dir, false);
        let a = lib
            .add_page(&tid(PERFORMANCE_TEMPLATE_ID), &reg())
            .expect("add");
        lib.rename(&a, "X", &reg()).expect("rename");
        lib.move_page(&a, -1).expect("move");
        ok(&lib);
        assert_eq!(ids(&lib), vec![a.as_str(), DASHBOARD_PAGE_ID]);
        assert!(!dir.exists(), "nothing written");
    }

    #[test]
    fn newer_index_blocks_index_actions() {
        let dir = tmp_dir("newer_index");
        let _ = boot(&dir, true);
        fs::write(
            dir.join(INDEX_FILE),
            br#"{"version": 99, "order": ["dashboard"]}"#,
        )
        .expect("write");
        let mut lib = boot(&dir, true);
        assert!(lib.add_page(&tid(BLANK_TEMPLATE_ID), &reg()).is_err());
        let after = fs::read_to_string(dir.join(INDEX_FILE)).expect("read");
        assert!(after.contains("99"), "newer index untouched");
        // No stray page file from the refused add.
        let jsons = fs::read_dir(&dir)
            .expect("dir")
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with("p-"))
            .count();
        assert_eq!(jsons, 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_index_save_writes_the_whole_list() {
        let dir = tmp_dir("missing_index");
        let mut lib = boot(&dir, true);
        let a = lib.add_page(&tid(BLANK_TEMPLATE_ID), &reg()).expect("add");
        fs::remove_file(dir.join(INDEX_FILE)).expect("rm");
        let dash = lib
            .page(&PageId(DASHBOARD_PAGE_ID.into()))
            .cloned()
            .expect("dash");
        assert_eq!(lib.save_page(&dash, &reg()).expect("save"), None);
        let again = boot(&dir, true);
        assert!(again.contains(&a), "the other page stays listed");
        let _ = fs::remove_dir_all(&dir);
    }
}
