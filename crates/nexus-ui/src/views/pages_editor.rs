#![forbid(unsafe_code)]

use crate::desktop::{GuiApp, prune_history_map};
use crate::faces::{FaceKind, SensorPath, SensorRegistry};
use crate::theme::spacing::SPACE_SM;
use crate::views::{Destination, GuiView};
use crate::widgets::cards::{hig_card, hig_columns_2_equal_idx};
use crate::widgets::format::human_sensor_subtitle;
use compact_str::CompactString;
use egui::{Color32, CornerRadius, FontId, Key, RichText};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// The action that met a dirty page edit (Edit Page spec, `ConfirmLeave { intent }`). It runs
/// after Save or Discard and is dropped by Keep editing.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum EditIntent {
    /// The Edit toggle or Esc.
    CloseEditor,
    /// Navigate to another view.
    OpenView(GuiView),
    /// A command palette action that leaves the page.
    PaletteAction(u8),
    /// Quit the app (window close, tray or IPC quit, updater relaunch).
    Quit,
    /// Open another page (sidebar PAGES section).
    OpenPage(crate::pages::model::PageId),
    /// Add a page from a template; the new page opens in Editing.
    AddPage(crate::pages::model::TemplateId),
    /// Add an imported page that already passed the import checks; it opens in Viewing.
    ImportPage(Box<crate::pages::model::Page>),
}

/// A page action dialog (Edit Page spec, "Pages and templates").
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PageDialog {
    AddPage,
    Rename {
        id: crate::pages::model::PageId,
        text: String,
    },
    ConfirmReset(crate::pages::model::PageId),
    ConfirmDelete(crate::pages::model::PageId),
    /// A plain message, for example why an import was refused. Drawn at top level, so it
    /// shows on every view.
    Notice {
        title: String,
        text: String,
    },
}

/// Work a page dialog button schedules; it runs after the modal closes.
type PageDialogRun = Box<dyn FnOnce(&mut GuiApp)>;

/// A page action picked in a menu; applied after the menu closes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PageMenuAction {
    Dialog(PageDialog),
    Move(crate::pages::model::PageId, isize),
    SetHidden(crate::pages::model::PageId, bool),
    /// Export Page: the saved copy of this page to a `.nexuspage` file.
    Export(crate::pages::model::PageId),
    /// Import Page: a `.nexuspage` file as a new page.
    Import,
    /// Use Studio Dashboard: render the built-in Dashboard concept again instead of the
    /// saved custom tiles.
    UseStudioDashboard,
}

/// What an open page file dialog is for.
pub(crate) enum PageFileOp {
    /// The export bytes, made from the saved page when the dialog opened.
    Export {
        title: String,
        bytes: Vec<u8>,
    },
    Import,
    /// Export System Info report as UTF-8 `.txt`.
    SysInfoExport {
        content: String,
    },
}

/// An open native file dialog (rfd) for page export or import. rfd's guidance for windowed
/// apps: create the async dialog on the main thread and await it on another thread. The
/// dialog runs beside the UI (a sheet on macOS), so the frame loop never blocks on it. The
/// chosen path (`None` = cancelled) arrives on `rx`, read once per frame.
pub(crate) struct PendingPageFileDialog {
    pub(crate) op: PageFileOp,
    pub(crate) rx: std::sync::mpsc::Receiver<Option<PathBuf>>,
}

/// Drives one dialog future to completion on the current (helper) thread. Nothing else runs
/// on that thread, so a park and unpark waker is enough; no async runtime is needed.
pub(crate) fn block_on_dialog<F: std::future::Future>(fut: F) -> F::Output {
    struct ThreadWaker(std::thread::Thread);
    impl std::task::Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = std::task::Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = std::task::Context::from_waker(&waker);
    let mut fut = std::pin::pin!(fut);
    loop {
        if let std::task::Poll::Ready(v) = fut.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::park();
    }
}

/// What the edit drawer shows (one drawer pattern for the page and for tiles).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PageDrawer {
    Page,
    Tile(crate::pages::model::NodeId),
}

/// One picker row: path, label and the lowercased text the search matches.
pub(crate) struct PickerEntry {
    pub(crate) path: String,
    pub(crate) label: CompactString,
    pub(crate) kind: crate::faces::ValueKind,
    pub(crate) key: String,
}

/// Tile drawer picker data, valid for one discovery signature and one tile.
pub(crate) struct PickerCache {
    pub(crate) sig: u64,
    pub(crate) tile: crate::pages::model::NodeId,
    pub(crate) entries: Vec<PickerEntry>,
    pub(crate) kinds: HashMap<String, crate::faces::ValueKind>,
}

/// An edit action collected while the page draws; applied after the loop.
#[derive(Debug, Clone)]
pub(crate) enum PageEditOp {
    SelectRow(crate::pages::model::NodeId),
    SelectTile(crate::pages::model::NodeId),
    RemoveRow(crate::pages::model::NodeId),
    MoveRow {
        id: crate::pages::model::NodeId,
        target: crate::pages::model::NodeId,
    },
    AddColumn(crate::pages::model::NodeId),
    RemoveColumn(crate::pages::model::NodeId),
    AddSection(crate::pages::model::NodeId),
    RemoveSection(crate::pages::model::NodeId),
    AddTile(crate::pages::model::NodeId),
    MoveTile {
        id: crate::pages::model::NodeId,
        section: crate::pages::model::NodeId,
        before: Option<crate::pages::model::NodeId>,
    },
}

/// Drag payloads of the page editor. The mutation runs on release only.
#[derive(Debug, Clone)]
pub(crate) struct RowDrag(crate::pages::model::NodeId);
#[derive(Debug, Clone)]
pub(crate) struct TileDrag(crate::pages::model::NodeId);

/// The payload released over `resp`, taken only when it has type `T`. egui's take removes
/// the payload before the type check, so an unguarded call for the wrong type would destroy
/// a row drag released over a section or a tile.
pub(crate) fn release_payload<T: std::any::Any + Send + Sync>(
    resp: &egui::Response,
) -> Option<Arc<T>> {
    if egui::DragAndDrop::has_payload_of_type::<T>(&resp.ctx) {
        resp.dnd_release_payload::<T>()
    } else {
        None
    }
}

impl GuiApp {
    // ----- Page edit mode (Edit Page spec, "Edit mode state machine") -----------------------

    /// Viewing to Editing: stages a copy of the saved Dashboard page.
    pub(crate) fn begin_page_edit(&mut self) {
        self.page_save_warning = None;
        self.page_editor
            .begin(self.page_library.page_or_dashboard(&self.active_page));
        self.page_drawer = None;
        self.selected_row = None;
        self.refresh_page_view(true);
    }

    /// The Edit toggle, Esc and the palette edit action.
    pub(crate) fn toggle_page_edit(&mut self) {
        if self.page_editor.is_editing() {
            self.leave_page_edit(EditIntent::CloseEditor);
        } else {
            self.active_view = GuiView::Dest(Destination::Summary);
            self.begin_page_edit();
        }
    }

    /// Every exit path calls this. A clean session closes and the intent runs now. A dirty
    /// session opens the ConfirmLeave prompt. Nothing here commits.
    pub(crate) fn leave_page_edit(&mut self, intent: EditIntent) {
        let was_editing = self.page_editor.is_editing();
        if let Some(intent) = self.page_editor.request_leave(intent) {
            if was_editing {
                self.after_page_edit_closed();
            }
            self.run_edit_intent(intent);
        } else if self.page_editor.is_confirming() {
            // The prompt draws on the Dashboard.
            self.active_view = GuiView::Dest(Destination::Summary);
        }
    }

    /// True when the app may quit now. With a dirty page edit it opens the prompt instead and
    /// the quit runs after Save or Discard.
    pub(crate) fn quit_allowed(&mut self) -> bool {
        if !self.page_editor.is_editing() {
            return true;
        }
        self.leave_page_edit(EditIntent::Quit);
        self.pending_quit
    }

    pub(crate) fn after_page_edit_closed(&mut self) {
        self.page_drawer = None;
        self.picker_cache = None;
        self.selected_row = None;
        self.refresh_page_view(true);
    }

    pub(crate) fn run_edit_intent(&mut self, intent: EditIntent) {
        match intent {
            EditIntent::CloseEditor => {}
            EditIntent::OpenView(v) => self.active_view = v,
            EditIntent::PaletteAction(code) => self.run_palette_action(code),
            EditIntent::Quit => self.pending_quit = true,
            EditIntent::OpenPage(id) => self.open_page(id),
            EditIntent::AddPage(t) => self.run_add_page(&t),
            EditIntent::ImportPage(page) => self.run_import_page(*page),
        }
    }

    /// The saved copy of the page the Dashboard view shows.
    pub(crate) fn active_saved_page(&self) -> &crate::pages::model::Page {
        self.page_library.page_or_dashboard(&self.active_page)
    }

    pub(crate) fn active_page_is_dashboard(&self) -> bool {
        self.active_page.as_str() == crate::pages::store::DASHBOARD_PAGE_ID
    }

    /// Shows page `id`. Callers make sure no edit session is open (they go through
    /// `request_open_page`, which uses ConfirmLeave). Resolves the page once here, never per
    /// frame.
    pub(crate) fn open_page(&mut self, id: crate::pages::model::PageId) {
        let id = if self.page_library.contains(&id) {
            id
        } else {
            self.page_library.start_page()
        };
        self.active_view = GuiView::Dest(Destination::Summary);
        if self.active_page != id {
            self.active_page = id;
            self.page_drawer = None;
            self.selected_row = None;
            self.picker_cache = None;
            self.refresh_page_view(true);
        }
    }

    /// Sidebar click on a page. While a page is in Editing this goes through ConfirmLeave.
    pub(crate) fn request_open_page(&mut self, id: crate::pages::model::PageId) {
        if self.active_view == GuiView::Dest(Destination::Summary) && self.active_page == id {
            return;
        }
        if self.page_editor.is_editing() {
            self.leave_page_edit(EditIntent::OpenPage(id));
        } else {
            self.open_page(id);
        }
    }

    /// Add Page (from the dialog). While a page is in Editing this goes through ConfirmLeave.
    pub(crate) fn request_add_page(&mut self, template: crate::pages::model::TemplateId) {
        if self.page_editor.is_editing() {
            self.leave_page_edit(EditIntent::AddPage(template));
        } else {
            self.run_add_page(&template);
        }
    }

    pub(crate) fn run_add_page(&mut self, template: &crate::pages::model::TemplateId) {
        match self.page_library.add_page(template, &self.face_registry) {
            Ok(id) => {
                self.page_action_error = None;
                self.open_page(id);
                self.begin_page_edit();
            }
            Err(e) => self.report_page_action_error(e),
        }
    }

    pub(crate) fn report_page_action_error(&mut self, e: crate::pages::library::PageOpError) {
        eprintln!("nexus: pages: {e}");
        self.page_action_error = Some(e.to_string());
    }

    /// True when `id` is the page with an open edit session. Rename, Hide, Reset and Delete
    /// are disabled for it (spec, "Edit mode state machine").
    pub(crate) fn page_is_being_edited(&self, id: &crate::pages::model::PageId) -> bool {
        self.page_editor.is_editing() && *id == self.active_page
    }

    /// After an action that may hide or delete the shown page: show the start page instead.
    pub(crate) fn ensure_active_page_visible(&mut self) {
        let visible = self
            .page_library
            .entries()
            .iter()
            .any(|e| e.id == self.active_page && !e.hidden);
        if !visible && !self.page_is_being_edited(&self.active_page.clone()) {
            let start = self.page_library.start_page();
            if self.active_view == GuiView::Dest(Destination::Summary) {
                self.open_page(start);
            } else {
                self.active_page = start;
                self.refresh_page_view(true);
            }
        }
    }

    pub(crate) fn apply_page_menu_action(&mut self, action: PageMenuAction) {
        match action {
            PageMenuAction::Dialog(d) => {
                self.page_action_error = None;
                self.page_dialog = Some(d);
            }
            PageMenuAction::Move(id, delta) => match self.page_library.move_page(&id, delta) {
                Ok(_) => self.page_action_error = None,
                Err(e) => self.report_page_action_error(e),
            },
            PageMenuAction::SetHidden(id, hidden) => {
                if hidden && self.page_is_being_edited(&id) {
                    return;
                }
                match self.page_library.set_hidden(&id, hidden) {
                    Ok(()) => {
                        self.page_action_error = None;
                        self.ensure_active_page_visible();
                    }
                    Err(e) => self.report_page_action_error(e),
                }
            }
            PageMenuAction::Export(id) => self.start_page_export(&id),
            PageMenuAction::Import => self.start_page_import(),
            PageMenuAction::UseStudioDashboard => {
                self.dashboard_uses_custom_tiles = false;
                self.mark_prefs_dirty();
            }
        }
    }

    // ----- Page export and import (Edit Page spec, "Export and import", PR 8) -------------

    /// Export Page: serializes the SAVED copy of `id` now (never the staged edit) and opens
    /// the native save dialog. The bytes are written when a path comes back.
    pub(crate) fn start_page_export(&mut self, id: &crate::pages::model::PageId) {
        if self.page_file_dialog.is_some() || self.page_library.save_blocked(id).is_some() {
            return;
        }
        let Some(page) = self.page_library.page(id) else {
            return;
        };
        match crate::pages::transfer::export_page_bytes(page) {
            Ok(bytes) => {
                let title = page.title.clone();
                let name = crate::pages::transfer::default_export_file_name(&title);
                let dialog = self.page_rfd_dialog("Export Page").set_file_name(name);
                self.spawn_page_file_dialog(
                    PageFileOp::Export { title, bytes },
                    dialog.save_file(),
                );
            }
            Err(e) => self.show_page_notice(
                "Export failed",
                format!("The page could not be exported: {e}"),
            ),
        }
    }

    /// Import Page: opens the native open dialog. The file is checked when a path comes back.
    pub(crate) fn start_page_import(&mut self) {
        if self.page_file_dialog.is_some() {
            return;
        }
        let dialog = self.page_rfd_dialog("Import Page");
        self.spawn_page_file_dialog(PageFileOp::Import, dialog.pick_file());
    }

    pub(crate) fn start_sysinfo_export(&mut self, content: String, filename: &str) {
        if self.page_file_dialog.is_some() {
            return;
        }
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title("Export System Information Report")
            .set_file_name(filename)
            .add_filter("Text files", &["txt"]);
        if let Some(window) = &self.window {
            dialog = dialog.set_parent(window.as_ref());
        }
        self.spawn_page_file_dialog(PageFileOp::SysInfoExport { content }, dialog.save_file());
    }

    pub(crate) fn page_rfd_dialog(&self, title: &str) -> rfd::AsyncFileDialog {
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title(title)
            .add_filter("Nexus page", &[crate::pages::transfer::PAGE_FILE_EXTENSION]);
        // Parent to the main window, so the macOS sheet never attaches to the popout.
        if let Some(window) = &self.window {
            dialog = dialog.set_parent(window.as_ref());
        }
        dialog
    }

    /// Awaits the dialog future (already created on this, the main, thread) on a helper
    /// thread and hands the chosen path back through a channel.
    pub(crate) fn spawn_page_file_dialog(
        &mut self,
        op: PageFileOp,
        fut: impl std::future::Future<Output = Option<rfd::FileHandle>> + Send + 'static,
    ) {
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = self.egui_ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("nexus-page-file-dialog".to_string())
            .spawn(move || {
                let path = block_on_dialog(fut).map(|h| h.path().to_path_buf());
                let _ = tx.send(path);
                ctx.request_repaint();
            });
        match spawned {
            Ok(_) => self.page_file_dialog = Some(PendingPageFileDialog { op, rx }),
            Err(e) => self.show_page_notice(
                "File dialog",
                format!("The file dialog could not open: {e}"),
            ),
        }
    }

    /// Once per frame: takes the result of a finished file dialog. Cancel does nothing.
    pub(crate) fn poll_page_file_dialog(&mut self) {
        let Some(pending) = &self.page_file_dialog else {
            return;
        };
        let result = match pending.rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
        };
        let Some(pending) = self.page_file_dialog.take() else {
            return;
        };
        let Some(path) = result else {
            return;
        };
        match pending.op {
            PageFileOp::Export { title, bytes } => match Self::write_page_export(&bytes, path) {
                Ok(path) => self.show_page_notice(
                    "Page exported",
                    format!("\"{title}\" was saved to {}.", path.display()),
                ),
                Err(e) => self.show_page_notice("Export failed", e),
            },
            PageFileOp::Import => {
                self.request_import_file(&path);
            }
            PageFileOp::SysInfoExport { content } => {
                let final_path = if path.extension().is_none() {
                    path.with_extension("txt")
                } else {
                    path
                };
                match std::fs::write(&final_path, content.as_bytes()) {
                    Ok(()) => {
                        let name = final_path
                            .file_name()
                            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                        self.platform_cache.sysinfo_export_status =
                            Some((format!("Exported {name}"), false, Instant::now()));
                    }
                    Err(e) => {
                        self.platform_cache.sysinfo_export_status =
                            Some((format!("Export failed: {e}"), true, Instant::now()));
                    }
                }
            }
        }
    }

    /// Writes export bytes (tmp file and rename). Adds `.nexuspage` to a path with no
    /// extension. Returns the written path. When the extension was added and that file
    /// already exists, nothing is written: the OS dialog confirmed only the name without it.
    pub(crate) fn write_page_export(bytes: &[u8], path: PathBuf) -> Result<PathBuf, String> {
        let chosen = path;
        let path = crate::pages::transfer::with_page_extension(chosen.clone());
        if path != chosen && path.exists() {
            let name = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            return Err(format!(
                "A file named {name} already exists. Export again and pick that name to replace it."
            ));
        }
        match crate::pages::transfer::write_export(&path, bytes) {
            Ok(()) => {
                eprintln!("nexus: pages: exported a page to {}", path.display());
                Ok(path)
            }
            Err(e) => {
                eprintln!("nexus: pages: export to {}: {e}", path.display());
                Err(format!(
                    "The page could not be saved to {}: {e}",
                    path.display()
                ))
            }
        }
    }

    /// The one import path (file dialog and harness). The file is read and checked first; a
    /// bad file shows one message and changes nothing. A good page is added now, or, while a
    /// page is in Editing, after the ConfirmLeave prompt (Save or Discard; Keep editing drops
    /// the import). Returns true when the file passed the checks.
    pub(crate) fn request_import_file(&mut self, path: &Path) -> bool {
        match crate::pages::transfer::read_import_file(path, &self.face_registry) {
            Err(e) => {
                eprintln!("nexus: pages: import {} refused: {e}", path.display());
                self.show_page_notice("Import failed", e.to_string());
                false
            }
            Ok(page) => {
                if self.page_editor.is_confirming() {
                    // The open prompt keeps its own intent and would drop this one silently.
                    eprintln!(
                        "nexus: pages: import {} refused: a Save or Discard prompt is open",
                        path.display()
                    );
                    self.show_page_notice(
                        "Import not started",
                        "Finish the Save or Discard prompt, then import the page again."
                            .to_string(),
                    );
                    return false;
                }
                if self.page_editor.is_editing() {
                    self.leave_page_edit(EditIntent::ImportPage(Box::new(page)));
                } else {
                    self.run_import_page(page);
                }
                true
            }
        }
    }

    /// Adds a checked page through the page library (new ids, free title, file then index)
    /// and opens it.
    pub(crate) fn run_import_page(&mut self, page: crate::pages::model::Page) {
        match self.page_library.import_page(page, &self.face_registry) {
            Ok(id) => {
                self.page_action_error = None;
                eprintln!("nexus: pages: imported a page as `{}`", id.as_str());
                self.open_page(id);
            }
            Err(e) => {
                eprintln!("nexus: pages: import: {e}");
                self.show_page_notice("Import failed", e.to_string());
            }
        }
    }

    pub(crate) fn show_page_notice(&mut self, title: &str, text: String) {
        self.page_dialog = Some(PageDialog::Notice {
            title: title.to_string(),
            text: crate::pages::transfer::cap_notice(&text),
        });
    }

    /// Save: the only path that writes `pages/dashboard.json`. Harness runs keep the saved page
    /// in memory only. A failed write stays in Editing (dirty) with the error banner.
    pub(crate) fn save_page_edit(&mut self) {
        if let Some(msg) = self.page_library.save_blocked(&self.active_page) {
            self.page_editor.error = Some(msg.to_string());
            return;
        }
        // The library writes `pages/<id>.json` (memory only in harness runs, where it was
        // opened with writes off) and keeps the index whole.
        let library = &mut self.page_library;
        let registry = &self.face_registry;
        let mut warning: Option<String> = None;
        let outcome = self
            .page_editor
            .save(|page| library.save_page(page, registry).map(|w| warning = w));
        match outcome {
            crate::pages::edit::SaveOutcome::Saved { page, intent } => {
                if let Some(w) = &warning {
                    eprintln!("nexus: pages: {w}");
                }
                self.page_save_warning = warning;
                debug_assert_eq!(page.id, self.active_page);
                if self.active_page_is_dashboard() {
                    self.dashboard_uses_custom_tiles = true;
                    self.mark_prefs_dirty();
                }
                self.after_page_edit_closed();
                if let Some(intent) = intent {
                    self.run_edit_intent(intent);
                }
                self.prune_page_histories_at(Instant::now());
            }
            crate::pages::edit::SaveOutcome::Failed { error } => {
                eprintln!("nexus: pages: could not save the page: {error}");
            }
            crate::pages::edit::SaveOutcome::NotEditing => {}
        }
    }

    /// Discard: drops the staged page with no prompt (Discard is the explicit choice).
    pub(crate) fn discard_page_edit(&mut self) {
        let intent = self.page_editor.discard();
        self.after_page_edit_closed();
        if let Some(intent) = intent {
            self.run_edit_intent(intent);
        }
    }

    /// One discrete staged mutation (one undo entry). Re-resolves the view when it changed.
    pub(crate) fn page_edit_mutate<R>(
        &mut self,
        f: impl FnOnce(&mut crate::pages::model::Page) -> R,
    ) -> Option<R> {
        let session = self.page_editor.session_mut()?;
        let (changed, r) = session.mutate(f);
        if changed {
            self.refresh_page_view(true);
        }
        Some(r)
    }

    /// A staged mutation that coalesces with the open gesture `key` (one drag or one text
    /// field focus is one undo entry).
    pub(crate) fn page_edit_mutate_coalesced(
        &mut self,
        key: egui::Id,
        f: impl FnOnce(&mut crate::pages::model::Page),
    ) {
        let Some(session) = self.page_editor.session_mut() else {
            return;
        };
        if session.mutate_coalesced(key.value(), f) {
            self.refresh_page_view(true);
        }
    }

    pub(crate) fn page_edit_undo(&mut self) {
        if self
            .page_editor
            .session_mut()
            .is_some_and(crate::pages::edit::PageEditSession::undo)
        {
            self.refresh_page_view(true);
        }
    }

    pub(crate) fn page_edit_redo(&mut self) {
        if self
            .page_editor
            .session_mut()
            .is_some_and(crate::pages::edit::PageEditSession::redo)
        {
            self.refresh_page_view(true);
        }
    }

    /// Re-resolves the Dashboard page when `force` is set or the set of matchable sensors
    /// changed. Called where the page or the snapshot changes, never from a draw path.
    pub(crate) fn refresh_page_view(&mut self, force: bool) {
        use crate::pages::view::{
            Discovery, ResolvedRow, core_groups, discovery_signature, legacy_member_label,
            resolve_page,
        };
        let sig = discovery_signature(&self.snapshot);
        if !force && self.page_view_sig == Some(sig) {
            return;
        }
        let snap = Arc::clone(&self.snapshot);
        let sensors = SensorRegistry::discover(&snap);
        let groups = core_groups(&snap);
        let label = |sp: &SensorPath| legacy_member_label(sp, &snap);
        let disc = Discovery {
            sensors: &sensors,
            groups: &groups,
            label: &label,
        };
        // While editing, the staged page draws (by reference, no clone).
        let page = self.page_editor.session().map_or(
            self.page_library.page_or_dashboard(&self.active_page),
            |s| s.current(),
        );
        let mut view = resolve_page(page, &disc);
        for row in &mut view.rows {
            let ResolvedRow::Tiles(cols) = row else {
                continue;
            };
            for tile in cols.iter_mut().flat_map(|c| &mut c.sections).flatten() {
                tile.subtitle = match (&tile.subtitle_path, &tile.legacy) {
                    (Some(sp), _) => human_sensor_subtitle(sp, &snap),
                    (None, Some(lt)) => lt.face.label().to_string(),
                    (None, None) => tile.face_id.clone(),
                };
            }
        }
        self.page_view = Arc::new(view);
        self.page_view_sig = Some(sig);
    }

    pub(crate) fn prune_page_histories_at(&mut self, now: Instant) {
        use crate::pages::model::{RowKind, SensorSelector};
        use crate::pages::patterns::Pattern;
        use crate::pages::view::{core_groups, legacy_face};
        use std::collections::HashSet;

        let mut keep_sensors: HashSet<CompactString> = HashSet::new();
        let mut keep_tiles: HashSet<CompactString> = HashSet::new();

        for tile in self.page_view.tiles() {
            for sp in &tile.all_members {
                keep_sensors.insert(CompactString::from(sp.as_path_string()));
            }
            if let Some(lt) = &tile.legacy
                && lt.face == FaceKind::CompressedHistoryGraph
            {
                keep_tiles.insert(lt.id.clone());
            }
        }

        let sensors = SensorRegistry::discover(&self.snapshot);
        let groups = core_groups(&self.snapshot);
        for page in self.page_library.pages() {
            for row in &page.rows {
                if !matches!(row.kind, RowKind::Tiles) {
                    continue;
                }
                for col in &row.columns {
                    for sec in &col.sections {
                        for tile in &sec.tiles {
                            if legacy_face(tile) == Some(FaceKind::CompressedHistoryGraph) {
                                keep_tiles.insert(CompactString::from(tile.id.as_str()));
                            }
                            for binding in &tile.bindings {
                                match &binding.selector {
                                    SensorSelector::Exact { path } => {
                                        if !path.starts_with("collection/") {
                                            keep_sensors.insert(CompactString::from(path.as_str()));
                                        }
                                    }
                                    SensorSelector::Pattern { expr } => {
                                        if let Ok(pat) = Pattern::parse(expr) {
                                            for s in sensors.iter().filter(|s| !s.path.is_group()) {
                                                if pat.matches_path(&s.path, &groups) {
                                                    keep_sensors.insert(CompactString::from(
                                                        s.path.as_path_string(),
                                                    ));
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        prune_history_map(&mut self.sensor_histories, &keep_sensors, now);
        prune_history_map(&mut self.tile_histories, &keep_tiles, now);
        self.last_history_prune_at = now;
    }

    /// Ends the open edit gesture when its widget finished (drag release or focus loss).
    pub(crate) fn end_page_gesture_if(&mut self, r: &egui::Response) {
        if (r.drag_stopped() || r.lost_focus())
            && let Some(s) = self.page_editor.session_mut()
        {
            s.end_gesture();
        }
    }

    /// Right drawer of the page editor: the page settings or one tile. One drawer pattern for
    /// both (spec, "Configure Page"). Tile fields read face capabilities from the registry and
    /// never match on a face id.
    pub(crate) fn draw_page_drawer(&mut self, ui: &mut egui::Ui) {
        let Some(target) = self.page_drawer.clone() else {
            return;
        };
        let mut close = false;
        egui::Panel::right("nexus_page_edit_drawer")
            .default_size(340.0)
            .show(ui, |ui| {
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let heading = match &target {
                        PageDrawer::Page => "Configure Page",
                        PageDrawer::Tile(_) => "Configure Tile",
                    };
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(heading)
                                .font(FontId::proportional(15.0))
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Close").clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt("page_edit_drawer_scroll")
                        .show(ui, |ui| match &target {
                            PageDrawer::Page => self.draw_page_config_fields(ui),
                            PageDrawer::Tile(id) => {
                                if !self.draw_tile_config_fields(ui, id) {
                                    close = true;
                                }
                            }
                        });
                });
            });
        if close {
            self.page_drawer = None;
        }
    }

    /// Configure Page: title, icon, margin and load mode, all staged.
    pub(crate) fn draw_page_config_fields(&mut self, ui: &mut egui::Ui) {
        use crate::pages::model::{LoadMode, PageMargin};
        let Some(page) = self.page_editor.session().map(|s| s.current()) else {
            return;
        };
        let mut title = page.title.clone();
        let mut icon = page.icon.clone().unwrap_or_default();
        let (old_margin, old_load) = (page.margin, page.load);
        let (mut margin, mut load) = (old_margin, old_load);

        ui.label("Title");
        let r = ui.add(
            egui::TextEdit::singleline(&mut title)
                .char_limit(crate::pages::store::MAX_TEXT_CHARS)
                .desired_width(f32::INFINITY),
        );
        if r.changed() {
            self.page_edit_mutate_coalesced(r.id, move |p| p.title = title);
        }
        self.end_page_gesture_if(&r);

        ui.label("Icon");
        let r = ui.add(
            egui::TextEdit::singleline(&mut icon)
                .char_limit(crate::pages::store::MAX_TEXT_CHARS)
                .hint_text("gauge")
                .desired_width(f32::INFINITY),
        );
        if r.changed() {
            let v = icon.trim().to_string();
            self.page_edit_mutate_coalesced(r.id, move |p| {
                p.icon = (!v.is_empty()).then_some(v);
            });
        }
        self.end_page_gesture_if(&r);

        ui.add_space(SPACE_SM);
        egui::ComboBox::from_label("Margin")
            .selected_text(format!("{margin:?}"))
            .show_ui(ui, |ui| {
                for m in [PageMargin::None, PageMargin::Small, PageMargin::Large] {
                    ui.selectable_value(&mut margin, m, format!("{m:?}"));
                }
            });
        egui::ComboBox::from_label("Load")
            .selected_text(match load {
                LoadMode::OnStart => "On start",
                LoadMode::OnDemand => "On demand",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut load, LoadMode::OnDemand, "On demand");
                ui.selectable_value(&mut load, LoadMode::OnStart, "On start");
            });
        if margin != old_margin || load != old_load {
            self.page_edit_mutate(|p| {
                p.margin = margin;
                p.load = load;
            });
        }
    }

    /// The picker data for the tile drawer. Rebuilt only when the discovery signature changes
    /// or the drawer shows another tile; every other frame returns the cached `Arc`.
    pub(crate) fn picker_cache_for(
        &mut self,
        tile: &crate::pages::model::NodeId,
    ) -> Arc<PickerCache> {
        let sig = crate::pages::view::discovery_signature(&self.snapshot);
        if let Some(c) = &self.picker_cache
            && c.sig == sig
            && &c.tile == tile
        {
            return Arc::clone(c);
        }
        let discovered = SensorRegistry::discover(&self.snapshot);
        let mut kinds = HashMap::with_capacity(discovered.len());
        let entries: Vec<PickerEntry> = discovered
            .iter()
            .map(|d| {
                let path = d.path.as_path_string().to_string();
                let key = format!(
                    "{}\n{}",
                    d.label.to_ascii_lowercase(),
                    path.to_ascii_lowercase()
                );
                kinds.entry(path.clone()).or_insert(d.kind);
                PickerEntry {
                    path,
                    label: d.label.clone(),
                    kind: d.kind,
                    key,
                }
            })
            .collect();
        let cache = Arc::new(PickerCache {
            sig,
            tile: tile.clone(),
            entries,
            kinds,
        });
        self.picker_cache = Some(Arc::clone(&cache));
        cache
    }

    /// The tile drawer (spec, "Tile drawer", in order): title and Show title, display style,
    /// sensors, legend, range, columns, nested face, style options, update interval. Returns
    /// false when the tile no longer exists. Every change is staged.
    pub(crate) fn draw_tile_config_fields(
        &mut self,
        ui: &mut egui::Ui,
        id: &crate::pages::model::NodeId,
    ) -> bool {
        use crate::pages::edit::{fresh_ids, tile_mut};
        use crate::pages::editor_api::{BindingInfo, ignored_bindings, picker_accepts};
        use crate::pages::model::{
            BindingRole, ColumnsConfig, FaceId, RangeConfig, SensorBinding, SensorSelector,
        };
        use crate::pages::registry::{ColumnsCap, SensorsCap, StyleOption};

        let Some(tile) = self
            .page_editor
            .session()
            .and_then(|s| crate::pages::edit::tile(s.current(), id))
            .cloned()
        else {
            return false;
        };
        let tid = id.clone();
        let spec = self.face_registry.get(&tile.face.0).copied();

        // 1. Title and Show title.
        ui.label("Title");
        let mut title = tile.title.clone();
        let r = ui.add(
            egui::TextEdit::singleline(&mut title)
                .char_limit(crate::pages::store::MAX_TEXT_CHARS)
                .desired_width(f32::INFINITY),
        );
        if r.changed() {
            let t_id = tid.clone();
            self.page_edit_mutate_coalesced(r.id, move |p| {
                if let Some(t) = tile_mut(p, &t_id) {
                    t.title = title;
                }
            });
        }
        self.end_page_gesture_if(&r);
        let mut show = tile.show_title;
        if ui.checkbox(&mut show, "Show title").changed() {
            self.page_edit_mutate(|p| {
                if let Some(t) = tile_mut(p, &tid) {
                    t.show_title = show;
                }
            });
        }

        // 2. Display style. A swap keeps bindings, colors and config.
        let mut face = tile.face.0.clone();
        egui::ComboBox::from_label("Display style")
            .selected_text(spec.map_or("Display style not available", |s| s.label))
            .show_ui(ui, |ui| {
                for s in self.face_registry.iter() {
                    ui.selectable_value(&mut face, s.id.to_string(), s.label);
                }
            });
        if face != tile.face.0 {
            self.page_edit_mutate(|p| {
                if let Some(t) = tile_mut(p, &tid) {
                    t.face = FaceId(face);
                }
            });
        }

        // 3. Sensors: one chip per binding. Bindings the style ignores stay, greyed.
        ui.add_space(SPACE_SM);
        ui.label(RichText::new("Sensors").strong());
        let picker = self.picker_cache_for(id);
        let kind_of = |path: &str| picker.kinds.get(path).copied();
        let infos: Vec<BindingInfo> = tile
            .bindings
            .iter()
            .map(|b| BindingInfo {
                role: b.role,
                kind: match &b.selector {
                    SensorSelector::Exact { path } => kind_of(path),
                    SensorSelector::Pattern { .. } => None,
                },
            })
            .collect();
        let ignored = spec.map_or_else(
            || (0..tile.bindings.len()).collect(),
            |s| ignored_bindings(&s.caps, &infos),
        );
        let mut remove_binding: Option<usize> = None;
        let mut recolor: Option<(usize, [u8; 3], egui::Id)> = None;
        let colors = spec.is_some_and(|s| matches!(s.caps.sensors, SensorsCap::Accepts { .. }));
        if tile.bindings.is_empty() {
            ui.label(RichText::new("No sensors").weak());
        }
        for (i, b) in tile.bindings.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                if colors {
                    // The color sits on the binding, so a face swap never changes it. A
                    // pattern color covers every member without its own color.
                    let mut c = b.color.map_or([128, 128, 128], |c| [c.r, c.g, c.b]);
                    let r = ui.color_edit_button_srgb(&mut c);
                    if r.changed() {
                        recolor = Some((i, c, r.id));
                    }
                }
                let role = match b.role {
                    BindingRole::Primary => "",
                    BindingRole::Total => "Total: ",
                    BindingRole::LowPriority => "Low priority: ",
                };
                let text = match &b.selector {
                    SensorSelector::Exact { path } => b.label.clone().unwrap_or(path.clone()),
                    SensorSelector::Pattern { expr } => {
                        format!("{} (pattern)", b.label.as_deref().unwrap_or(expr))
                    }
                };
                let mut rt = RichText::new(format!("{role}{text}"));
                let is_ignored = ignored.contains(&i);
                if is_ignored {
                    rt = rt.weak();
                }
                ui.label(rt);
                if is_ignored {
                    ui.label(RichText::new("Not shown by this style").weak().small());
                }
                if ui.small_button("Remove").clicked() {
                    remove_binding = Some(i);
                }
            });
        }
        if let Some((i, [r, g, b], key)) = recolor {
            let t_id = tid.clone();
            self.page_edit_mutate_coalesced(key, move |p| {
                if let Some(t) = tile_mut(p, &t_id)
                    && let Some(binding) = t.bindings.get_mut(i)
                {
                    binding.color = Some(crate::pages::model::Rgb { r, g, b });
                }
            });
        }
        if let Some(i) = remove_binding {
            self.page_edit_mutate(|p| {
                if let Some(t) = tile_mut(p, &tid)
                    && i < t.bindings.len()
                {
                    t.bindings.remove(i);
                }
            });
        }

        // 4. Add sensor: role, search, kind filter from the face capabilities, custom pattern.
        let mut add: Option<(SensorSelector, BindingRole)> = None;
        if let Some(caps) = spec.map(|s| s.caps)
            && matches!(caps.sensors, SensorsCap::Accepts { .. })
        {
            if (self.picker_bind_target == BindingRole::Total && !caps.total)
                || (self.picker_bind_target == BindingRole::LowPriority && !caps.low_priority)
            {
                self.picker_bind_target = BindingRole::Primary;
            }
            ui.horizontal(|ui| {
                ui.label("Add as");
                ui.selectable_value(&mut self.picker_bind_target, BindingRole::Primary, "Sensor");
                if caps.total {
                    ui.selectable_value(&mut self.picker_bind_target, BindingRole::Total, "Total");
                }
                if caps.low_priority {
                    ui.selectable_value(
                        &mut self.picker_bind_target,
                        BindingRole::LowPriority,
                        "Low priority",
                    );
                }
            });
            ui.add(
                egui::TextEdit::singleline(&mut self.picker_search)
                    .hint_text("Search sensors")
                    .desired_width(f32::INFINITY),
            );
            let q = self.picker_search.trim().to_ascii_lowercase();
            let role = self.picker_bind_target;
            egui::ScrollArea::vertical()
                .id_salt("page_drawer_picker")
                .max_height(180.0)
                .show(ui, |ui| {
                    for d in picker
                        .entries
                        .iter()
                        .filter(|d| picker_accepts(&caps, d.kind))
                        .filter(|d| q.is_empty() || d.key.contains(&q))
                        .take(200)
                    {
                        if ui
                            .selectable_label(false, format!("+ {}", d.label))
                            .on_hover_text(d.path.as_str())
                            .clicked()
                        {
                            add = Some((
                                SensorSelector::Exact {
                                    path: d.path.clone(),
                                },
                                role,
                            ));
                        }
                    }
                });
            ui.label("Custom pattern");
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.picker_pattern)
                        .char_limit(crate::pages::store::MAX_PATH_CHARS)
                        .hint_text("network/*/rx_bps !network/lo*/*")
                        .desired_width(200.0),
                );
                let expr = self.picker_pattern.trim().to_string();
                let parsed = crate::pages::patterns::Pattern::parse(&expr);
                if ui
                    .add_enabled(parsed.is_ok(), egui::Button::new("Add"))
                    .clicked()
                {
                    add = Some((SensorSelector::Pattern { expr }, role));
                }
            });
        }
        if let Some((selector, role)) = add {
            self.page_edit_mutate(|p| {
                let Some(bid) = fresh_ids(p, 1).pop() else {
                    return;
                };
                if let Some(t) = tile_mut(p, &tid)
                    && t.bindings.len() < crate::pages::store::MAX_BINDINGS_PER_TILE
                {
                    if role == BindingRole::Total {
                        // One Total, as the legacy drawer did.
                        t.bindings.retain(|b| b.role != BindingRole::Total);
                    }
                    if !t
                        .bindings
                        .iter()
                        .any(|b| b.role == role && b.selector == selector)
                    {
                        t.bindings.push(SensorBinding {
                            id: bid,
                            selector,
                            role,
                            ..SensorBinding::default()
                        });
                    }
                }
            });
        }

        // 5. Generic option blocks, each shown only when the face declares it.
        let Some(spec) = spec else {
            return true;
        };
        let caps = spec.caps;
        let cfg = &tile.face_config;
        if caps.legend {
            let mut legend = cfg.legend.unwrap_or(false);
            if ui.checkbox(&mut legend, "Show legend").changed() {
                self.page_edit_mutate(|p| {
                    if let Some(t) = tile_mut(p, &tid) {
                        t.face_config.legend = Some(legend);
                    }
                });
            }
        }
        if caps.range {
            let mut range = cfg.range.unwrap_or(RangeConfig {
                auto: true,
                from: 0.0,
                to: 100.0,
            });
            let before = range;
            ui.checkbox(&mut range.auto, "Automatic range");
            let mut gesture: Option<egui::Response> = None;
            if !range.auto {
                ui.horizontal(|ui| {
                    ui.label("From");
                    let a = ui.add(egui::DragValue::new(&mut range.from).speed(1.0));
                    ui.label("To");
                    let b = ui.add(egui::DragValue::new(&mut range.to).speed(1.0));
                    gesture = Some(if a.changed() || a.drag_stopped() || a.lost_focus() {
                        a
                    } else {
                        b
                    });
                });
            }
            if !range.auto {
                // From stays below To: the edited field gives way, so a Save never fails on
                // the range.
                if range.from >= range.to {
                    if range.to == before.to {
                        range.from = range.to - 1.0;
                    } else {
                        range.to = range.from + 1.0;
                    }
                }
            }
            if range != before {
                if range.auto != before.auto {
                    self.page_edit_mutate(|p| {
                        if let Some(t) = tile_mut(p, &tid) {
                            t.face_config.range = Some(range);
                        }
                    });
                } else if let Some(r) = &gesture {
                    let t_id = tid.clone();
                    self.page_edit_mutate_coalesced(r.id, move |p| {
                        if let Some(t) = tile_mut(p, &t_id) {
                            t.face_config.range = Some(range);
                        }
                    });
                }
            }
            if let Some(r) = &gesture {
                self.end_page_gesture_if(r);
            }
        }
        if caps.columns == ColumnsCap::Count {
            let mut n = match &cfg.columns {
                Some(ColumnsConfig::Count { n }) => *n,
                _ => 0,
            };
            let before = n;
            let r = ui
                .horizontal(|ui| {
                    ui.label("Columns (0 = auto)");
                    ui.add(egui::DragValue::new(&mut n).range(0..=12))
                })
                .inner;
            if n != before {
                self.page_edit_mutate_coalesced(r.id, |p| {
                    if let Some(t) = tile_mut(p, &tid) {
                        t.face_config.columns = Some(ColumnsConfig::Count { n });
                    }
                });
            }
            self.end_page_gesture_if(&r);
        }
        if caps.nests {
            let current = cfg.nested_face.clone().map(|f| f.0).unwrap_or_default();
            let mut nested = current.clone();
            let label = self
                .face_registry
                .get(&nested)
                .map_or("Default", |s| s.label);
            egui::ComboBox::from_label("Nested style")
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for s in crate::pages::editor_api::nestable_faces(&self.face_registry) {
                        ui.selectable_value(&mut nested, s.id.to_string(), s.label);
                    }
                });
            if nested != current {
                self.page_edit_mutate(|p| {
                    if let Some(t) = tile_mut(p, &tid) {
                        t.face_config.nested_face = Some(FaceId(nested));
                    }
                });
            }
        }
        for opt in spec.style_options {
            let key = opt.key();
            let value = cfg.style.get(key);
            match *opt {
                StyleOption::Toggle { label, default, .. } => {
                    let mut v = value
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(default);
                    if ui.checkbox(&mut v, label).changed() {
                        self.page_edit_mutate(|p| {
                            if let Some(t) = tile_mut(p, &tid) {
                                t.face_config.style.insert(key.to_string(), v.into());
                            }
                        });
                    }
                }
                StyleOption::Choice { label, values, .. } => {
                    let cur = value
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_else(|| values.first().copied().unwrap_or(""))
                        .to_string();
                    let mut v = cur.clone();
                    egui::ComboBox::from_label(label)
                        .selected_text(v.clone())
                        .show_ui(ui, |ui| {
                            for choice in values {
                                ui.selectable_value(&mut v, (*choice).to_string(), *choice);
                            }
                        });
                    if v != cur {
                        self.page_edit_mutate(|p| {
                            if let Some(t) = tile_mut(p, &tid) {
                                t.face_config.style.insert(key.to_string(), v.into());
                            }
                        });
                    }
                }
                StyleOption::Slider {
                    label, min, max, ..
                } => {
                    let cur = value
                        .and_then(serde_json::Value::as_f64)
                        .map_or(min, |f| f as f32);
                    let mut v = cur;
                    let r = ui.add(egui::Slider::new(&mut v, min..=max).text(label));
                    if (v - cur).abs() > f32::EPSILON {
                        self.page_edit_mutate_coalesced(r.id, |p| {
                            if let Some(t) = tile_mut(p, &tid) {
                                t.face_config.style.insert(key.to_string(), v.into());
                            }
                        });
                    }
                    self.end_page_gesture_if(&r);
                }
            }
        }

        // 6. Update interval.
        let mut ms = tile.min_update_ms;
        ui.label("Update interval (ms, 0 = every sample)");
        let r = ui.add(
            egui::Slider::new(&mut ms, 0..=crate::pages::migrate::MAX_MIN_UPDATE_MS).step_by(100.0),
        );
        if ms != tile.min_update_ms {
            self.page_edit_mutate_coalesced(r.id, |p| {
                if let Some(t) = tile_mut(p, &tid) {
                    t.min_update_ms = ms;
                }
            });
        }
        self.end_page_gesture_if(&r);

        ui.add_space(SPACE_SM);
        ui.separator();
        if ui.button("Remove tile").clicked() {
            self.page_edit_mutate(|p| crate::pages::edit::remove_tile(p, &tid));
            return false;
        }
        true
    }

    /// One row in Editing: an outlined drop zone with a drag handle and the row controls.
    pub(crate) fn draw_edit_row(
        &mut self,
        ui: &mut egui::Ui,
        row_id: &crate::pages::model::NodeId,
        row: &crate::pages::view::ResolvedRow,
        positional: bool,
        accent: Color32,
        ops: &mut Vec<PageEditOp>,
    ) {
        use crate::pages::view::ResolvedRow;
        let selected = self.selected_row.as_ref() == Some(row_id);
        let stroke = if selected {
            egui::Stroke::new(1.5, accent)
        } else {
            ui.visuals().widgets.noninteractive.bg_stroke
        };
        let frame = egui::Frame::new()
            .stroke(stroke)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::same(6));
        let zone = frame.show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.dnd_drag_source(
                    egui::Id::unique(("nexus_page_row_drag", row_id.as_str())),
                    RowDrag(row_id.clone()),
                    |ui| {
                        ui.label(RichText::new("Drag row").weak());
                    },
                )
                .response
                .on_hover_text("Drag onto another row to move this row there");
                let label = match row {
                    ResolvedRow::Title(_) => "Title row",
                    ResolvedRow::Tiles(_) => "Row",
                };
                if ui
                    .selectable_label(selected, label)
                    .on_hover_text("Add Row and Add Title insert below the selected row")
                    .clicked()
                {
                    ops.push(PageEditOp::SelectRow(row_id.clone()));
                }
                if matches!(row, ResolvedRow::Tiles(_)) && ui.small_button("Add column").clicked() {
                    ops.push(PageEditOp::AddColumn(row_id.clone()));
                }
                if ui.small_button("Remove row").clicked() {
                    ops.push(PageEditOp::RemoveRow(row_id.clone()));
                }
            });
            match row {
                ResolvedRow::Title(text) => {
                    let mut t = text.clone();
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut t)
                            .char_limit(crate::pages::store::MAX_TEXT_CHARS)
                            .desired_width(f32::INFINITY),
                    );
                    if r.changed() {
                        let rid = row_id.clone();
                        self.page_edit_mutate_coalesced(r.id, move |p| {
                            crate::pages::edit::set_title_text(p, &rid, &t);
                        });
                    }
                    self.end_page_gesture_if(&r);
                }
                ResolvedRow::Tiles(cols) => {
                    if cols.is_empty() {
                        ui.label(RichText::new("No columns. Use Add column.").weak());
                    } else {
                        self.draw_tiles_row(ui, cols, positional, accent, ops);
                    }
                }
            }
        });
        if let Some(p) = release_payload::<RowDrag>(&zone.response)
            && p.0 != *row_id
        {
            ops.push(PageEditOp::MoveRow {
                id: p.0.clone(),
                target: row_id.clone(),
            });
        }
    }

    /// The columns of a Tiles row: `ui.columns` for equal weights (parity), weighted widths
    /// otherwise.
    pub(crate) fn draw_tiles_row(
        &mut self,
        ui: &mut egui::Ui,
        cols: &[crate::pages::view::ResolvedColumn],
        positional: bool,
        accent: Color32,
        ops: &mut Vec<PageEditOp>,
    ) {
        use crate::pages::view::{column_widths, equal_weights};
        match cols.len() {
            0 => {}
            1 => self.draw_page_column(ui, &cols[0], positional, accent, ops),
            2 if equal_weights(cols) && !self.page_editor.is_editing() => {
                hig_columns_2_equal_idx(
                    ui,
                    ("tiles_row_eq", cols[0].id.as_str()),
                    |col_ui, idx| {
                        self.draw_page_column(col_ui, &cols[idx], positional, accent, ops);
                    },
                );
            }
            n if equal_weights(cols) => {
                ui.columns(n, |uis| {
                    for (col, col_ui) in cols.iter().zip(uis.iter_mut()) {
                        self.draw_page_column(col_ui, col, positional, accent, ops);
                    }
                });
            }
            _ => {
                let mut weights = [1u8; crate::pages::store::MAX_COLUMNS_PER_ROW];
                for (w, c) in weights.iter_mut().zip(cols.iter()) {
                    *w = c.weight;
                }
                let k = cols.len().min(weights.len());
                let spacing = ui.spacing().item_spacing.x;
                let (widths, n) = column_widths(&weights[..k], ui.available_width(), spacing);
                ui.horizontal_top(|ui| {
                    for (col, width) in cols.iter().zip(widths.iter()).take(n) {
                        ui.allocate_ui_with_layout(
                            egui::vec2(*width, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(*width);
                                self.draw_page_column(ui, col, positional, accent, ops);
                            },
                        );
                    }
                });
            }
        }
    }

    pub(crate) fn draw_page_column(
        &mut self,
        ui: &mut egui::Ui,
        col: &crate::pages::view::ResolvedColumn,
        positional: bool,
        accent: Color32,
        ops: &mut Vec<PageEditOp>,
    ) {
        if !self.page_editor.is_editing() {
            let gap = self.app.theme.density.card_gap();
            let mut first = true;
            for tile in col.sections.iter().flatten() {
                if !first {
                    ui.add_space(gap);
                }
                first = false;
                self.draw_page_tile(ui, tile, positional, accent);
            }
            return;
        }

        // Editing: column controls, then each section as a tile drop zone.
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Width").weak());
            let mut w = col.weight;
            let r = ui
                .add(egui::DragValue::new(&mut w).range(1..=12))
                .on_hover_text("Relative column width, 1 to 12");
            if w != col.weight {
                let cid = col.id.clone();
                self.page_edit_mutate_coalesced(r.id, move |p| {
                    crate::pages::edit::set_column_weight(p, &cid, w);
                });
            }
            self.end_page_gesture_if(&r);
            if ui.small_button("Add section").clicked() {
                ops.push(PageEditOp::AddSection(col.id.clone()));
            }
            if ui.small_button("Remove column").clicked() {
                ops.push(PageEditOp::RemoveColumn(col.id.clone()));
            }
        });
        if col.sections.is_empty() {
            ui.label(RichText::new("No sections. Use Add section.").weak());
        }
        for (tiles, sid) in col.sections.iter().zip(col.section_ids.iter()) {
            let frame = egui::Frame::new()
                .stroke(egui::Stroke::new(
                    1.0,
                    ui.visuals().widgets.noninteractive.bg_stroke.color,
                ))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::same(4));
            let mut tile_drop = false;
            let zone = frame.show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                if tiles.is_empty() {
                    ui.label(RichText::new("Empty section. Drop a tile here.").weak());
                }
                for tile in tiles {
                    let selected =
                        matches!(&self.page_drawer, Some(PageDrawer::Tile(t)) if *t == tile.id);
                    ui.horizontal(|ui| {
                        ui.dnd_drag_source(
                            egui::Id::unique(("nexus_page_tile_drag", tile.id.as_str())),
                            TileDrag(tile.id.clone()),
                            |ui| {
                                ui.label(RichText::new("Drag tile").weak());
                            },
                        )
                        .response
                        .on_hover_text("Drag onto a tile or a section to move this tile");
                        if ui.selectable_label(selected, "Configure").clicked() {
                            ops.push(PageEditOp::SelectTile(tile.id.clone()));
                        }
                    });
                    let inner = ui.scope(|ui| self.draw_page_tile(ui, tile, positional, accent));
                    let rect = inner.response.rect;
                    let resp = ui.interact(
                        rect,
                        egui::Id::unique(("nexus_page_tile_select", tile.id.as_str())),
                        egui::Sense::click(),
                    );
                    if selected {
                        ui.painter().rect_stroke(
                            rect,
                            CornerRadius::same(8),
                            egui::Stroke::new(2.0, accent),
                            egui::StrokeKind::Outside,
                        );
                    }
                    if resp.clicked() {
                        ops.push(PageEditOp::SelectTile(tile.id.clone()));
                    }
                    if let Some(p) = release_payload::<TileDrag>(&resp) {
                        tile_drop = true;
                        if p.0 != tile.id {
                            ops.push(PageEditOp::MoveTile {
                                id: p.0.clone(),
                                section: sid.clone(),
                                before: Some(tile.id.clone()),
                            });
                        }
                    }
                    ui.add_space(SPACE_SM);
                }
                ui.horizontal(|ui| {
                    if ui.small_button("Add tile").clicked() {
                        ops.push(PageEditOp::AddTile(sid.clone()));
                    }
                    if ui.small_button("Remove section").clicked() {
                        ops.push(PageEditOp::RemoveSection(sid.clone()));
                    }
                });
            });
            if !tile_drop && let Some(p) = release_payload::<TileDrag>(&zone.response) {
                ops.push(PageEditOp::MoveTile {
                    id: p.0.clone(),
                    section: sid.clone(),
                    before: None,
                });
            }
            ui.add_space(SPACE_SM);
        }
    }

    /// Applies the edit actions collected while drawing. Each is one staged mutation and one
    /// undo entry. Drag moves run here, on release only.
    pub(crate) fn apply_page_edit_ops(&mut self, ops: Vec<PageEditOp>) {
        use crate::pages::edit as ed;
        for op in ops {
            match op {
                PageEditOp::SelectRow(id) => {
                    self.selected_row = if self.selected_row.as_ref() == Some(&id) {
                        None
                    } else {
                        Some(id)
                    };
                }
                PageEditOp::SelectTile(id) => {
                    self.app.process_table.inspector_open = false;
                    self.page_drawer = Some(PageDrawer::Tile(id));
                }
                PageEditOp::RemoveRow(id) => {
                    self.page_edit_mutate(|p| ed::remove_row(p, &id));
                }
                PageEditOp::MoveRow { id, target } => {
                    self.page_edit_mutate(|p| {
                        ed::row_index(p, &target).is_some_and(|to| ed::move_row(p, &id, to))
                    });
                }
                PageEditOp::AddColumn(row) => {
                    self.page_edit_mutate(|p| ed::add_column(p, &row));
                }
                PageEditOp::RemoveColumn(id) => {
                    self.page_edit_mutate(|p| ed::remove_column(p, &id));
                }
                PageEditOp::AddSection(col) => {
                    self.page_edit_mutate(|p| ed::add_section(p, &col));
                }
                PageEditOp::RemoveSection(id) => {
                    self.page_edit_mutate(|p| ed::remove_section(p, &id));
                }
                PageEditOp::AddTile(sec) => {
                    if let Some(Some(id)) =
                        self.page_edit_mutate(|p| ed::add_tile(p, &sec, ed::new_tile()))
                    {
                        self.page_drawer = Some(PageDrawer::Tile(id));
                    }
                }
                PageEditOp::MoveTile {
                    id,
                    section,
                    before,
                } => {
                    self.page_edit_mutate(|p| ed::move_tile(p, &id, &section, before.as_ref()));
                }
            }
        }
        self.drop_stale_page_selection();
    }

    /// Closes the tile drawer and clears the row selection when their node no longer exists
    /// (after a remove, an undo or a redo).
    pub(crate) fn drop_stale_page_selection(&mut self) {
        let Some(page) = self.page_editor.session().map(|s| s.current()) else {
            return;
        };
        if let Some(PageDrawer::Tile(id)) = &self.page_drawer
            && crate::pages::edit::tile(page, id).is_none()
        {
            self.page_drawer = None;
        }
        if let Some(id) = &self.selected_row
            && crate::pages::edit::row_index(page, id).is_none()
        {
            self.selected_row = None;
        }
    }

    /// The edit toolbar (spec: exactly 5 controls plus a sixth "More" menu with Undo, Redo
    /// and Reset to template).
    pub(crate) fn draw_page_edit_toolbar(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let dirty = self.page_editor.is_dirty();
        let (can_undo, can_redo) = self
            .page_editor
            .session()
            .map_or((false, false), |s| (s.can_undo(), s.can_redo()));
        let tiles = self
            .page_editor
            .session()
            .map_or(0, |s| crate::pages::edit::tile_count(s.current()));
        let (mut save, mut discard, mut add_row, mut add_title, mut configure) =
            (false, false, false, false, false);
        let (mut undo, mut redo, mut reset) = (false, false, false);
        let can_reset = self
            .page_editor
            .session()
            .and_then(|s| s.current().template.as_ref())
            .is_some_and(crate::pages::templates::is_known_template);
        let page_drawer_open = self.page_drawer == Some(PageDrawer::Page);
        egui::Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .stroke(egui::Stroke::new(1.0, accent))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::same(SPACE_SM as i8))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(if dirty {
                            "Editing: unsaved changes"
                        } else {
                            "Editing"
                        })
                        .strong(),
                    );
                    save = ui
                        .add_enabled(
                            self.page_library.save_blocked(&self.active_page).is_none(),
                            egui::Button::new("Save"),
                        )
                        .on_hover_text("Save the page and leave Edit")
                        .clicked();
                    discard = ui
                        .button("Discard")
                        .on_hover_text("Drop every change since Edit")
                        .clicked();
                    add_row = ui
                        .button("Add Row")
                        .on_hover_text("Insert a row below the selected row, or at the end")
                        .clicked();
                    add_title = ui.button("Add Title").clicked();
                    configure = ui
                        .selectable_label(page_drawer_open, "Configure Page")
                        .clicked();
                    ui.menu_button("More", |ui| {
                        let cmd = if cfg!(target_os = "macos") {
                            "Cmd"
                        } else {
                            "Ctrl"
                        };
                        if ui
                            .add_enabled(
                                can_undo,
                                egui::Button::new("Undo").shortcut_text(format!("{cmd}+Z")),
                            )
                            .clicked()
                        {
                            undo = true;
                            ui.close();
                        }
                        if ui
                            .add_enabled(
                                can_redo,
                                egui::Button::new("Redo").shortcut_text(format!("Shift+{cmd}+Z")),
                            )
                            .clicked()
                        {
                            redo = true;
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(can_reset, egui::Button::new("Reset to template"))
                            .on_disabled_hover_text(
                                "This page was not made from a template this version knows",
                            )
                            .clicked()
                        {
                            reset = true;
                            ui.close();
                        }
                    });
                });
                if let Some(msg) = self.page_library.save_blocked(&self.active_page) {
                    ui.colored_label(ui.visuals().error_fg_color, msg);
                }
                if let Some(err) = &self.page_editor.error {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        format!("Could not save the page: {err}"),
                    );
                }
                if tiles > crate::pages::edit::TILE_HINT_THRESHOLD {
                    ui.label(
                        RichText::new(format!(
                            "This page has {tiles} tiles. Pages read best with 8 or fewer."
                        ))
                        .weak(),
                    );
                }
            });
        ui.add_space(SPACE_SM);

        if save {
            self.save_page_edit();
            return;
        }
        if discard {
            self.discard_page_edit();
            return;
        }
        let after = self.selected_row.clone();
        if add_row
            && let Some(Some(id)) =
                self.page_edit_mutate(|p| crate::pages::edit::add_row(p, after.as_ref()))
        {
            self.selected_row = Some(id);
        }
        if add_title
            && let Some(Some(id)) = self.page_edit_mutate(|p| {
                crate::pages::edit::add_title_row(p, after.as_ref(), "New title")
            })
        {
            self.selected_row = Some(id);
        }
        if configure {
            self.page_drawer = if page_drawer_open {
                None
            } else {
                Some(PageDrawer::Page)
            };
        }
        if undo {
            self.page_edit_undo();
        }
        if redo {
            self.page_edit_redo();
        }
        if reset {
            // Staged like every edit: the template's rows (builtin.dashboard: the template
            // rows, then the default Pro rows) replace the rows, and Save or Discard decides.
            // Undo brings the old rows back.
            let template = self
                .page_editor
                .session()
                .and_then(|s| s.current().template.clone())
                .and_then(|t| crate::pages::templates::template_page(&t));
            if let Some(t) = template {
                self.page_edit_mutate(|p| {
                    p.rows = t.rows;
                    p.template_revision = t.template_revision;
                });
            }
        }
        self.drop_stale_page_selection();
    }

    /// The page actions for `id`, shared by the top-bar menu and the sidebar context menu.
    /// Returns the picked action; the caller applies it after the menu closes. Rename, Hide,
    /// Reset and Delete are disabled for the page in Editing (spec, "Edit mode state machine").
    pub(crate) fn page_actions_menu(
        &self,
        ui: &mut egui::Ui,
        id: &crate::pages::model::PageId,
        with_hidden_list: bool,
    ) -> Option<PageMenuAction> {
        let entries = self.page_library.entries();
        let entry = entries.iter().find(|e| e.id == *id)?;
        let editing_this = self.page_is_being_edited(id);
        let blocked = self.page_library.save_blocked(id).is_some();
        let mut action = None;
        let mut pick = |ui: &mut egui::Ui, a: PageMenuAction| {
            action = Some(a);
            ui.close();
        };
        if ui.button("Add Page\u{2026}").clicked() {
            pick(ui, PageMenuAction::Dialog(PageDialog::AddPage));
        }
        ui.separator();
        if ui
            .add_enabled(
                !editing_this && !blocked,
                egui::Button::new("Rename\u{2026}"),
            )
            .clicked()
        {
            pick(
                ui,
                PageMenuAction::Dialog(PageDialog::Rename {
                    id: id.clone(),
                    text: entry.title.clone(),
                }),
            );
        }
        if ui
            .add_enabled(
                self.page_library.can_move(id, -1),
                egui::Button::new("Move Up"),
            )
            .clicked()
        {
            pick(ui, PageMenuAction::Move(id.clone(), -1));
        }
        if ui
            .add_enabled(
                self.page_library.can_move(id, 1),
                egui::Button::new("Move Down"),
            )
            .clicked()
        {
            pick(ui, PageMenuAction::Move(id.clone(), 1));
        }
        let can_hide = !editing_this && self.page_library.visible_count() > 1;
        if ui
            .add_enabled(can_hide, egui::Button::new("Hide"))
            .on_disabled_hover_text("The last visible page and the page in Edit cannot be hidden")
            .clicked()
        {
            pick(ui, PageMenuAction::SetHidden(id.clone(), true));
        }
        if let Some(t) = &entry.template
            && ui
                .add_enabled(
                    !editing_this && !blocked && crate::pages::templates::is_known_template(t),
                    egui::Button::new("Reset to template\u{2026}"),
                )
                .on_disabled_hover_text(if editing_this || blocked {
                    "Not available while this page is in Edit or cannot be saved"
                } else {
                    "This page was made from a template this version does not know"
                })
                .clicked()
        {
            pick(
                ui,
                PageMenuAction::Dialog(PageDialog::ConfirmReset(id.clone())),
            );
        }
        if !entry.is_dashboard()
            && ui
                .add_enabled(
                    !editing_this && !blocked,
                    egui::Button::new("Delete\u{2026}"),
                )
                .clicked()
        {
            pick(
                ui,
                PageMenuAction::Dialog(PageDialog::ConfirmDelete(id.clone())),
            );
        }
        ui.separator();
        let no_dialog = self.page_file_dialog.is_none();
        if ui
            .add_enabled(
                no_dialog && !blocked,
                egui::Button::new("Export Page\u{2026}"),
            )
            .on_hover_text(if editing_this {
                "Saves the last saved version of this page; unsaved edits are not included"
            } else {
                "Save this page as a .nexuspage file"
            })
            .clicked()
        {
            pick(ui, PageMenuAction::Export(id.clone()));
        }
        if ui
            .add_enabled(no_dialog, egui::Button::new("Import Page\u{2026}"))
            .on_hover_text("Add a page from a .nexuspage file")
            .clicked()
        {
            pick(ui, PageMenuAction::Import);
        }
        if id.as_str() == crate::pages::store::DASHBOARD_PAGE_ID
            && ui
                .add_enabled(
                    self.dashboard_uses_custom_tiles,
                    egui::Button::new("Use Studio Dashboard"),
                )
                .on_hover_text("Show the built-in Studio Dashboard instead of the custom tiles")
                .clicked()
        {
            pick(ui, PageMenuAction::UseStudioDashboard);
        }
        let hidden: Vec<_> = entries.iter().filter(|e| e.hidden).collect();
        if with_hidden_list && !hidden.is_empty() {
            ui.separator();
            ui.menu_button("Show hidden pages", |ui| {
                for e in hidden {
                    if ui.button(format!("Show {}", e.title)).clicked() {
                        pick(ui, PageMenuAction::SetHidden(e.id.clone(), false));
                    }
                }
            });
        }
        action
    }

    /// Add Page, Rename, Reset and Delete dialogs. Each action persists through the page
    /// library at once (atomic file writes and the index) and never touches the page in Edit.
    pub(crate) fn draw_page_dialog(&mut self, ctx: &egui::Context) {
        use crate::pages::model::TemplateId;
        let Some(dialog) = self.page_dialog.clone() else {
            return;
        };
        let title_of = |lib: &crate::pages::library::PageLibrary,
                        id: &crate::pages::model::PageId| {
            lib.entries()
                .into_iter()
                .find(|e| e.id == *id)
                .map_or_else(String::new, |e| e.title)
        };
        let mut close = false;
        let mut next = dialog.clone();
        let mut run: Option<PageDialogRun> = None;
        let modal = egui::Modal::new(egui::Id::unique("nexus_page_dialog")).show(ctx, |ui| {
            ui.set_width(380.0);
            match &mut next {
                PageDialog::AddPage => {
                    ui.heading("Add Page");
                    ui.add_space(SPACE_SM);
                    ui.label("Start from a template or a blank page. The new page opens in Edit.");
                    ui.add_space(SPACE_SM);
                    for (tid, label) in crate::pages::templates::ADD_PAGE_TEMPLATES {
                        if ui
                            .add_sized([ui.available_width(), 24.0], egui::Button::new(*label))
                            .clicked()
                        {
                            let t = TemplateId((*tid).to_string());
                            run = Some(Box::new(move |app: &mut Self| app.request_add_page(t)));
                            close = true;
                        }
                    }
                    ui.add_space(SPACE_SM);
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                }
                PageDialog::Rename { id, text } => {
                    ui.heading("Rename page");
                    ui.add_space(SPACE_SM);
                    let resp = ui.add(
                        egui::TextEdit::singleline(text)
                            .char_limit(crate::pages::store::MAX_TEXT_CHARS)
                            .desired_width(f32::INFINITY),
                    );
                    resp.request_focus();
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    ui.add_space(SPACE_SM);
                    ui.horizontal(|ui| {
                        let ok = !text.trim().is_empty();
                        if ui.add_enabled(ok, egui::Button::new("Rename")).clicked()
                            || (enter && ok)
                        {
                            let (id, t) = (id.clone(), text.clone());
                            run = Some(Box::new(move |app: &mut Self| {
                                if app.page_is_being_edited(&id) {
                                    return;
                                }
                                match app.page_library.rename(&id, &t, &app.face_registry) {
                                    Ok(()) => app.page_action_error = None,
                                    Err(e) => app.report_page_action_error(e),
                                }
                            }));
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                }
                PageDialog::ConfirmReset(id) => {
                    let name = title_of(&self.page_library, id);
                    ui.heading(format!("Reset \"{name}\" to its template?"));
                    ui.add_space(SPACE_SM);
                    ui.label("Its rows and tiles are replaced with the template rows. This cannot be undone.");
                    ui.add_space(SPACE_SM);
                    ui.horizontal(|ui| {
                        if ui.button("Reset").clicked() {
                            let id = id.clone();
                            run = Some(Box::new(move |app: &mut Self| {
                                if app.page_is_being_edited(&id) {
                                    return;
                                }
                                match app.page_library.reset_to_template(&id, &app.face_registry) {
                                    Ok(()) => {
                                        app.page_action_error = None;
                                        if id == app.active_page {
                                            app.refresh_page_view(true);
                                        }
                                        app.prune_page_histories_at(Instant::now());
                                    }
                                    Err(e) => app.report_page_action_error(e),
                                }
                            }));
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                }
                PageDialog::Notice { title, text } => {
                    ui.heading(title.as_str());
                    ui.add_space(SPACE_SM);
                    ui.label(text.as_str());
                    ui.add_space(SPACE_SM);
                    if ui.button("OK").clicked() {
                        close = true;
                    }
                }
                PageDialog::ConfirmDelete(id) => {
                    let name = title_of(&self.page_library, id);
                    ui.heading(format!("Delete \"{name}\"?"));
                    ui.add_space(SPACE_SM);
                    ui.label("The page and its file are removed. This cannot be undone.");
                    ui.add_space(SPACE_SM);
                    ui.horizontal(|ui| {
                        if ui.button("Delete").clicked() {
                            let id = id.clone();
                            run = Some(Box::new(move |app: &mut Self| {
                                if app.page_is_being_edited(&id) {
                                    return;
                                }
                                match app.page_library.delete(&id) {
                                    Ok(notes) => {
                                        for n in notes {
                                            eprintln!("nexus: pages: {n}");
                                        }
                                        app.page_action_error = None;
                                        app.ensure_active_page_visible();
                                        app.prune_page_histories_at(Instant::now());
                                    }
                                    Err(e) => app.report_page_action_error(e),
                                }
                            }));
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                }
            }
        });
        if close || modal.should_close() {
            self.page_dialog = None;
        } else {
            self.page_dialog = Some(next);
        }
        if let Some(f) = run {
            f(self);
        }
    }

    /// The ConfirmLeave prompt: Save, Discard or Keep editing. Save and Discard then run the
    /// intent; Keep editing drops it.
    pub(crate) fn draw_page_confirm_leave(&mut self, ctx: &egui::Context) {
        if !self.page_editor.is_confirming() {
            return;
        }
        let (mut save, mut discard, mut keep) = (false, false, false);
        let modal =
            egui::Modal::new(egui::Id::unique("nexus_page_confirm_leave")).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.heading("Save changes to this page?");
                ui.add_space(SPACE_SM);
                ui.label("Your edits are staged and not saved yet.");
                ui.add_space(SPACE_SM);
                ui.horizontal(|ui| {
                    save = ui.button("Save").clicked();
                    discard = ui.button("Discard").clicked();
                    keep = ui.button("Keep editing").clicked();
                });
            });
        if save {
            self.save_page_edit();
        } else if discard {
            self.discard_page_edit();
        } else if keep || modal.should_close() {
            self.page_editor.keep_editing();
        }
    }
}
