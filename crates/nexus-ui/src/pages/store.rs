//! Page files on disk (Edit Page spec, "Where pages live" and "Migration", PR 5 part 1).
//!
//! Layout under the pages folder (next to `preferences.json`, see [`pages_dir_for`]):
//! `index.json`, `<PageId>.json`, `<PageId>.json.bak` and, after a failed load,
//! `<PageId>.json.corrupt-<unix-ts>`. Every function takes an explicit folder so tests
//! never touch environment variables or the real data folder.
//!
//! Nothing here reads or writes `preferences.json`: a page error never costs other settings.

use super::migrate::migrate_legacy_page;
use super::model::{
    Page, PageId, PageParseError, SensorSelector, page_file_to_json, parse_page_file,
};
use super::model::{PageFile, RowKind};
use super::patterns::Pattern;
use super::registry::FaceRegistry;
use crate::faces::PageEngine;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Folder name of the page store, next to the preferences file.
pub const PAGES_DIR_NAME: &str = "pages";
/// File name of the page index.
pub const INDEX_FILE: &str = "index.json";
/// Id of the Dashboard page (the page the migration builds).
pub const DASHBOARD_PAGE_ID: &str = "dashboard";
/// The largest page or index file the loader reads (spec, Import rule 1).
pub const MAX_PAGE_BYTES: u64 = 1024 * 1024;
/// Index schema version.
pub const INDEX_VERSION: u32 = 1;

// Structure limits (spec, Import rule 6 to 8).
pub const MAX_ROWS: usize = 32;
pub const MAX_COLUMNS_PER_ROW: usize = 6;
pub const MAX_SECTIONS_PER_COLUMN: usize = 8;
pub const MAX_TILES_PER_SECTION: usize = 8;
pub const MAX_TILES_PER_PAGE: usize = 64;
pub const MAX_BINDINGS_PER_TILE: usize = 64;
pub const MAX_TEXT_CHARS: usize = 128;
pub const MAX_PATH_CHARS: usize = 256;

/// The pages folder for a resolved preferences file path. Derived from the preferences path,
/// so `NEXUS_PREFS_PATH` also redirects the pages folder.
pub fn pages_dir_for(prefs_path: &Path) -> PathBuf {
    match prefs_path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.join(PAGES_DIR_NAME),
        _ => PathBuf::from(PAGES_DIR_NAME),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("file is larger than 1 MiB")]
    TooLarge,
    #[error("{0}")]
    Parse(#[from] PageParseError),
    #[error("page structure check failed: {0}")]
    Invalid(String),
}

/// `{ "version": 1, "order": [PageId], "hidden": [PageId], "startPage": PageId }`.
/// `version` is required, so `{}` fails and takes the recovery path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageIndex {
    pub version: u32,
    #[serde(default)]
    pub order: Vec<PageId>,
    #[serde(default)]
    pub hidden: Vec<PageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_page: Option<PageId>,
}

impl PageIndex {
    pub fn with_pages(order: Vec<PageId>) -> Self {
        let start_page = order
            .iter()
            .find(|p| p.as_str() == DASHBOARD_PAGE_ID)
            .or_else(|| order.first())
            .cloned();
        Self {
            version: INDEX_VERSION,
            order,
            hidden: Vec::new(),
            start_page,
        }
    }
}

/// Reads at most [`MAX_PAGE_BYTES`] plus one byte through one open handle. A file that is or
/// grows larger fails with [`StoreError::TooLarge`] and never allocates past the cap.
pub fn read_bounded(path: &Path) -> Result<Vec<u8>, StoreError> {
    let file = fs::File::open(path)?;
    let mut buf = Vec::new();
    file.take(MAX_PAGE_BYTES + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > MAX_PAGE_BYTES {
        return Err(StoreError::TooLarge);
    }
    Ok(buf)
}

fn invalid(msg: impl Into<String>) -> StoreError {
    StoreError::Invalid(msg.into())
}

fn check_text(what: &str, s: &str) -> Result<(), StoreError> {
    if s.chars().count() > MAX_TEXT_CHARS {
        return Err(invalid(format!(
            "{what} is longer than {MAX_TEXT_CHARS} characters"
        )));
    }
    Ok(())
}

/// Structure checks of a parsed page (spec, Import rules 6 to 9). Unknown faces and unknown
/// sensors pass (rule 10).
///
/// An exact path is checked as three non-empty `/` segments, not with the pattern grammar:
/// real instance names (thermal sensors, disks) can hold spaces, which the pattern grammar
/// reads as an exclusion separator.
pub fn check_page(page: &Page, registry: &FaceRegistry) -> Result<(), StoreError> {
    check_text("page title", &page.title)?;
    if page.rows.len() > MAX_ROWS {
        return Err(invalid(format!("more than {MAX_ROWS} rows")));
    }
    let mut tiles_total = 0usize;
    for row in &page.rows {
        if let RowKind::Title { text } = &row.kind {
            check_text("row title", text)?;
        }
        if row.columns.len() > MAX_COLUMNS_PER_ROW {
            return Err(invalid(format!(
                "more than {MAX_COLUMNS_PER_ROW} columns in a row"
            )));
        }
        for col in &row.columns {
            if !(1..=12).contains(&col.weight) {
                return Err(invalid("column weight outside 1 to 12"));
            }
            if col.sections.len() > MAX_SECTIONS_PER_COLUMN {
                return Err(invalid(format!(
                    "more than {MAX_SECTIONS_PER_COLUMN} sections in a column"
                )));
            }
            for sec in &col.sections {
                if sec.tiles.len() > MAX_TILES_PER_SECTION {
                    return Err(invalid(format!(
                        "more than {MAX_TILES_PER_SECTION} tiles in a section"
                    )));
                }
                tiles_total += sec.tiles.len();
                if tiles_total > MAX_TILES_PER_PAGE {
                    return Err(invalid(format!("more than {MAX_TILES_PER_PAGE} tiles")));
                }
                for tile in &sec.tiles {
                    check_tile(tile, registry)?;
                }
            }
        }
    }
    Ok(())
}

fn check_tile(tile: &super::model::Tile, registry: &FaceRegistry) -> Result<(), StoreError> {
    check_text("tile title", &tile.title)?;
    if tile.bindings.len() > MAX_BINDINGS_PER_TILE {
        return Err(invalid(format!(
            "more than {MAX_BINDINGS_PER_TILE} bindings in a tile"
        )));
    }
    for b in &tile.bindings {
        if let Some(l) = &b.label {
            check_text("binding label", l)?;
        }
        match &b.selector {
            SensorSelector::Exact { path } => {
                let ok = path.chars().count() <= MAX_PATH_CHARS
                    && path.split('/').count() == 3
                    && path.split('/').all(|s| !s.is_empty());
                if !ok {
                    return Err(invalid(format!("bad sensor path `{path}`")));
                }
            }
            SensorSelector::Pattern { expr } => {
                Pattern::parse(expr).map_err(|e| invalid(e.to_string()))?;
            }
        }
    }
    if let Some(r) = &tile.face_config.range {
        if !r.from.is_finite() || !r.to.is_finite() {
            return Err(invalid("range value is not finite"));
        }
        if !r.auto && r.from >= r.to {
            return Err(invalid("range from is not below range to"));
        }
    }
    if tile.min_update_ms > super::migrate::MAX_MIN_UPDATE_MS {
        return Err(invalid("minUpdateMs above 60000"));
    }
    if tile.face.0 == "grid"
        && let Some(nested) = &tile.face_config.nested_face
        && registry.get(&nested.0).is_some_and(|s| !s.caps.nestable)
    {
        return Err(invalid(format!(
            "face `{}` cannot be nested in a grid",
            nested.0
        )));
    }
    Ok(())
}

/// Repairs a freshly migrated page so it passes [`check_page`] where the legacy renderer had
/// an equivalent fallback. Returns one note per repair.
///
/// - A grid whose nested face is not nestable draws a VFD row, as the legacy renderer did.
/// - A fixed range with `from >= to` (or a non-finite bound) becomes automatic.
/// - A title longer than the text limit is cut to the limit.
pub fn sanitize_migrated(page: &mut Page, registry: &FaceRegistry) -> Vec<String> {
    let mut notes = Vec::new();
    for row in &mut page.rows {
        for col in &mut row.columns {
            for sec in &mut col.sections {
                for tile in &mut sec.tiles {
                    if tile.title.chars().count() > MAX_TEXT_CHARS {
                        tile.title = tile.title.chars().take(MAX_TEXT_CHARS).collect();
                        notes.push(format!("tile {}: title shortened", tile.id.as_str()));
                    }
                    let cfg = &mut tile.face_config;
                    if tile.face.0 == "grid"
                        && let Some(nested) = &cfg.nested_face
                        && registry.get(&nested.0).is_some_and(|s| !s.caps.nestable)
                    {
                        cfg.nested_face = Some(super::model::FaceId("vfdRow".to_string()));
                        notes.push(format!(
                            "tile {}: nested face set to vfdRow",
                            tile.id.as_str()
                        ));
                    }
                    if let Some(r) = &mut cfg.range {
                        let finite = r.from.is_finite() && r.to.is_finite();
                        if !finite || (!r.auto && r.from >= r.to) {
                            if !finite {
                                r.from = 0.0;
                                r.to = 100.0;
                            }
                            r.auto = true;
                            notes.push(format!("tile {}: range set to auto", tile.id.as_str()));
                        }
                    }
                }
            }
        }
    }
    notes
}

fn file_name_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn page_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.json"))
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

fn unix_ts() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Writes `bytes` to a temp file in the same folder, flushes it and renames it over `path`.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let tmp = with_suffix(path, &format!(".tmp.{}", std::process::id()));
    {
        use std::io::Write;
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Reads and checks one page file: bounded read, strict envelope, structure checks.
pub fn read_page_file(path: &Path, registry: &FaceRegistry) -> Result<Page, StoreError> {
    let bytes = read_bounded(path)?;
    let file = parse_page_file(&bytes)?;
    check_page(&file.page, registry)?;
    Ok(file.page)
}

fn read_index_file(path: &Path) -> Result<PageIndex, StoreError> {
    let bytes = read_bounded(path)?;
    let idx: PageIndex = serde_json::from_slice(&bytes)
        .map_err(|e| StoreError::Parse(PageParseError::Json(e.to_string())))?;
    if idx.version == 0 || idx.version > INDEX_VERSION {
        return Err(invalid(format!(
            "unsupported index version {}",
            idx.version
        )));
    }
    if idx
        .order
        .iter()
        .chain(&idx.hidden)
        .chain(&idx.start_page)
        .any(|p| !file_name_ok(p.as_str()))
    {
        return Err(invalid(
            "index names a page id that is not a safe file name",
        ));
    }
    Ok(idx)
}

/// Saves one page: copies the current file to `.bak` when it is a good page, then writes the
/// new file atomically.
pub fn save_page(dir: &Path, page: &Page, registry: &FaceRegistry) -> Result<(), StoreError> {
    if !file_name_ok(page.id.as_str()) {
        return Err(invalid(format!(
            "page id `{}` is not a safe file name",
            page.id.as_str()
        )));
    }
    check_page(page, registry)?;
    let path = page_path(dir, page.id.as_str());
    if read_page_file(&path, registry).is_ok() {
        fs::copy(&path, with_suffix(&path, ".bak"))?;
    }
    let json = page_file_to_json(&PageFile::new(page.clone()))?;
    write_atomic(&path, json.as_bytes())?;
    Ok(())
}

/// Saves the index with the same `.bak` and atomic-rename treatment as a page.
pub fn save_index(dir: &Path, index: &PageIndex) -> Result<(), StoreError> {
    let path = dir.join(INDEX_FILE);
    if read_index_file(&path).is_ok() {
        fs::copy(&path, with_suffix(&path, ".bak"))?;
    }
    let json = serde_json::to_string_pretty(index)
        .map_err(|e| StoreError::Parse(PageParseError::Json(e.to_string())))?;
    write_atomic(&path, json.as_bytes())?;
    Ok(())
}

/// Moves a file that failed to load aside as `<name>.corrupt-<unix-ts>`. Never deletes it.
fn quarantine(path: &Path) -> Option<PathBuf> {
    if !path.exists() {
        return None;
    }
    let target = with_suffix(path, &format!(".corrupt-{}", unix_ts()));
    match fs::rename(path, &target) {
        Ok(()) => Some(target),
        Err(e) => {
            eprintln!("nexus: could not move aside {}: {e}", path.display());
            None
        }
    }
}

/// Where a loaded page came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageSource {
    /// `<id>.json` loaded and passed every check.
    File,
    /// `<id>.json` failed; `<id>.json.bak` loaded.
    Backup,
    /// Both copies failed or were absent; the fallback (the migrated legacy page) was used.
    Fallback,
    /// Nothing usable; an empty page.
    Empty,
}

/// Loads a page with the recovery ladder: file, `.bak`, fallback, empty page. A file that
/// exists but fails a check is moved aside as `.corrupt-<ts>` (never deleted).
pub fn load_page(
    dir: &Path,
    id: &str,
    registry: &FaceRegistry,
    fallback: &mut dyn FnMut() -> Option<Page>,
) -> (Page, PageSource, Vec<String>) {
    let mut notes = Vec::new();
    if file_name_ok(id) {
        let path = page_path(dir, id);
        match read_page_file(&path, registry) {
            Ok(p) => return (p, PageSource::File, notes),
            Err(StoreError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                notes.push(format!("{} failed to load: {e}", path.display()));
                if let Some(q) = quarantine(&path) {
                    notes.push(format!("moved aside to {}", q.display()));
                }
            }
        }
        let bak = with_suffix(&path, ".bak");
        match read_page_file(&bak, registry) {
            Ok(p) => return (p, PageSource::Backup, notes),
            Err(StoreError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => notes.push(format!("{} failed to load: {e}", bak.display())),
        }
    } else {
        notes.push(format!("page id `{id}` is not a safe file name"));
    }
    if let Some(p) = fallback() {
        return (p, PageSource::Fallback, notes);
    }
    let page = Page {
        id: PageId(id.to_string()),
        title: "Untitled".to_string(),
        ..Page::default()
    };
    (page, PageSource::Empty, notes)
}

/// Loads `index.json`, then `index.json.bak`, then rebuilds it from the `*.json` page files in
/// file-name order. A failed `index.json` is moved aside. Returns `(index, rebuilt)`.
pub fn load_index(dir: &Path, registry: &FaceRegistry) -> (PageIndex, bool, Vec<String>) {
    let mut notes = Vec::new();
    let path = dir.join(INDEX_FILE);
    match read_index_file(&path) {
        Ok(i) => return (i, false, notes),
        Err(StoreError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            notes.push(format!("{} failed to load: {e}", path.display()));
            if let Some(q) = quarantine(&path) {
                notes.push(format!("moved aside to {}", q.display()));
            }
        }
    }
    let bak = with_suffix(&path, ".bak");
    if let Ok(i) = read_index_file(&bak) {
        return (i, true, notes);
    }
    let mut ids: Vec<String> = fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter_map(|e| e.file_name().to_str().map(str::to_string))
                .filter_map(|n| n.strip_suffix(".json").map(str::to_string))
                .filter(|stem| stem != "index" && file_name_ok(stem))
                .filter(|stem| read_page_file(&page_path(dir, stem), registry).is_ok())
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    notes.push(format!(
        "rebuilt the page index from {} page files",
        ids.len()
    ));
    (
        PageIndex::with_pages(ids.into_iter().map(PageId).collect()),
        true,
        notes,
    )
}

/// True when the store has been written at least once (the migration marker is the index).
pub fn is_migrated(dir: &Path) -> bool {
    let path = dir.join(INDEX_FILE);
    path.exists() || with_suffix(&path, ".bak").exists()
}

/// Migrates the legacy engine to the Dashboard page and repairs it so it passes the checks.
pub fn migrated_dashboard(legacy: &PageEngine, registry: &FaceRegistry) -> (Page, Vec<String>) {
    let (mut page, report) = migrate_legacy_page(legacy);
    let mut notes: Vec<String> = report
        .dropped_color_keys
        .iter()
        .map(|(t, k)| format!("tile {t}: dropped color key `{k}` (no matching binding)"))
        .collect();
    notes.extend(
        report
            .clamped_update_interval
            .iter()
            .map(|t| format!("tile {t}: update interval clamped to 60000 ms")),
    );
    notes.extend(sanitize_migrated(&mut page, registry));
    (page, notes)
}

/// What happened at start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupKind {
    /// No index existed: the legacy layout was migrated (and written when allowed).
    Migrated,
    /// The page store existed and was loaded.
    Loaded(PageSource),
}

#[derive(Debug, Clone)]
pub struct Startup {
    pub page: Page,
    pub kind: StartupKind,
    /// True when files were written in this call.
    pub wrote: bool,
    /// Log lines (recoveries, repairs, write failures). Never fatal.
    pub notes: Vec<String>,
}

/// First-start cutover and normal start in one call.
///
/// - No `index.json` (and no `.bak`): migrate `legacy`, write `dashboard.json` and then
///   `index.json` (the index is the "migrated" marker, so it goes last).
/// - Otherwise: load the index (with recovery) and the Dashboard page (with recovery). A page
///   recovered from `.bak` or the fallback is written back so the next start is clean.
///
/// With `write == false` (test and screenshot runs) nothing is written and the page lives in
/// memory only. A write failure is logged in `notes` and the in-memory page is still returned.
/// `preferences.json` is never read or written here.
pub fn startup(dir: &Path, legacy: &PageEngine, registry: &FaceRegistry, write: bool) -> Startup {
    let mut notes = Vec::new();
    if !is_migrated(dir) {
        let (page, mnotes) = migrated_dashboard(legacy, registry);
        notes.extend(mnotes);
        let mut wrote = false;
        if write {
            match write_migration(dir, &page, registry) {
                Ok(()) => wrote = true,
                Err(e) => notes.push(format!("could not write {}: {e}", dir.display())),
            }
        }
        return Startup {
            page,
            kind: StartupKind::Migrated,
            wrote,
            notes,
        };
    }

    let (mut index, index_rebuilt, inotes) = load_index(dir, registry);
    notes.extend(inotes);
    let mut fallback = || {
        let (p, n) = migrated_dashboard(legacy, registry);
        notes_sink(n);
        Some(p)
    };
    let (page, source, pnotes) = load_page(dir, DASHBOARD_PAGE_ID, registry, &mut fallback);
    notes.extend(pnotes);
    let mut wrote = false;
    if write {
        if source != PageSource::File {
            match save_page(dir, &page, registry) {
                Ok(()) => wrote = true,
                Err(e) => notes.push(format!("could not write the recovered page: {e}")),
            }
        }
        if !index.order.iter().any(|p| p.as_str() == DASHBOARD_PAGE_ID) {
            index.order.insert(0, PageId(DASHBOARD_PAGE_ID.to_string()));
            if index.start_page.is_none() {
                index.start_page = Some(PageId(DASHBOARD_PAGE_ID.to_string()));
            }
            match save_index(dir, &index) {
                Ok(()) => wrote = true,
                Err(e) => notes.push(format!("could not write the page index: {e}")),
            }
        } else if index_rebuilt {
            match save_index(dir, &index) {
                Ok(()) => wrote = true,
                Err(e) => notes.push(format!("could not write the page index: {e}")),
            }
        }
    }
    Startup {
        page,
        kind: StartupKind::Loaded(source),
        wrote,
        notes,
    }
}

// Repairs made while building a fallback page are informational only.
fn notes_sink(notes: Vec<String>) {
    for n in notes {
        eprintln!("nexus: pages: {n}");
    }
}

fn write_migration(dir: &Path, page: &Page, registry: &FaceRegistry) -> Result<(), StoreError> {
    fs::create_dir_all(dir)?;
    save_page(dir, page, registry)?;
    save_index(dir, &PageIndex::with_pages(vec![page.id.clone()]))
}

/// Save from the page editor (PR 5 part 3): writes the staged page atomically with a `.bak`
/// of the previous good copy. Writes `index.json` only when it is missing (for example when
/// the first-start write failed), so the saved page becomes the source of truth.
pub fn save_edited_page(
    dir: &Path,
    page: &Page,
    registry: &FaceRegistry,
) -> Result<(), StoreError> {
    fs::create_dir_all(dir)?;
    save_page(dir, page, registry)?;
    if !dir.join(INDEX_FILE).exists() {
        save_index(dir, &PageIndex::with_pages(vec![page.id.clone()]))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::faces::{DashboardTile, FaceKind, SensorPath, TileFaceConfig};
    use crate::pages::model::{FaceId, Section, Tile};
    use compact_str::CompactString;

    fn tmp_dir(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        std::env::temp_dir().join(format!("nexus_pages_{name}_{}_{nanos}", std::process::id()))
    }

    fn reg() -> FaceRegistry {
        FaceRegistry::builtin()
    }

    fn files_in(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .map(|rd| {
                rd.filter_map(Result::ok)
                    .filter_map(|e| e.file_name().to_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }

    fn legacy_custom() -> PageEngine {
        let mut engine = PageEngine::new_default_summary();
        engine.tiles.push(DashboardTile {
            id: CompactString::const_new("tile.custom_1"),
            title: CompactString::const_new("Net"),
            face: FaceKind::CompressedHistoryGraph,
            sensors: vec![SensorPath::new(
                "network",
                "[Group:AllInterfaces]",
                "rx_bps",
            )],
            col_span: 2,
            row_span: 1,
            config: TileFaceConfig::default(),
        });
        engine
    }

    #[test]
    fn pages_dir_follows_the_preferences_path() {
        assert_eq!(
            pages_dir_for(Path::new("/x/y/preferences.json")),
            PathBuf::from("/x/y/pages")
        );
        assert_eq!(
            pages_dir_for(Path::new("custom-prefs.json")),
            PathBuf::from("pages")
        );
    }

    #[test]
    fn first_start_migrates_and_writes_page_then_index() {
        let dir = tmp_dir("first_start");
        let legacy = legacy_custom();
        let s = startup(&dir, &legacy, &reg(), true);
        assert_eq!(s.kind, StartupKind::Migrated);
        assert!(s.wrote, "notes: {:?}", s.notes);
        assert_eq!(files_in(&dir), vec!["dashboard.json", "index.json"]);
        let on_disk = read_page_file(&dir.join("dashboard.json"), &reg()).expect("valid page");
        assert_eq!(on_disk, s.page);
        assert_eq!(
            on_disk.rows.len(),
            1 + 3 + 1,
            "title row, 3 paired rows, 1 full row"
        );
        let idx = read_index_file(&dir.join(INDEX_FILE)).expect("valid index");
        assert_eq!(idx.order, vec![PageId("dashboard".into())]);
        assert_eq!(idx.start_page, Some(PageId("dashboard".into())));

        // Second start loads the file and writes nothing.
        let again = startup(&dir, &PageEngine::default(), &reg(), true);
        assert_eq!(again.kind, StartupKind::Loaded(PageSource::File));
        assert!(!again.wrote);
        assert_eq!(again.page, s.page, "the legacy engine is not read again");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_runs_write_nothing() {
        let dir = tmp_dir("no_write");
        let s = startup(&dir, &PageEngine::new_default_summary(), &reg(), false);
        assert_eq!(s.kind, StartupKind::Migrated);
        assert!(!s.wrote);
        assert!(!dir.exists());
    }

    #[test]
    fn corrupt_page_moves_aside_and_loads_backup_without_touching_prefs() {
        let parent = tmp_dir("corrupt_page");
        let prefs_path = parent.join("preferences.json");
        fs::create_dir_all(&parent).expect("mkdir");
        fs::write(&prefs_path, b"{\"prefs\":\"untouched\"}").expect("prefs");
        let dir = pages_dir_for(&prefs_path);
        let first = startup(&dir, &PageEngine::new_default_summary(), &reg(), true);
        // A second save makes the .bak copy of the first.
        let mut second = first.page.clone();
        second.title = "Second".into();
        save_page(&dir, &second, &reg()).expect("save");
        assert!(dir.join("dashboard.json.bak").exists());

        fs::write(dir.join("dashboard.json"), b"{ truncated").expect("corrupt");
        let s = startup(&dir, &PageEngine::default(), &reg(), true);
        assert_eq!(s.kind, StartupKind::Loaded(PageSource::Backup));
        assert_eq!(s.page, first.page);
        assert!(
            files_in(&dir)
                .iter()
                .any(|f| f.starts_with("dashboard.json.corrupt-")),
            "{:?}",
            files_in(&dir)
        );
        // The recovered page is written back.
        assert_eq!(
            read_page_file(&dir.join("dashboard.json"), &reg()).expect("rewritten"),
            first.page
        );
        assert_eq!(
            fs::read(&prefs_path).expect("prefs"),
            b"{\"prefs\":\"untouched\"}"
        );
        let _ = fs::remove_dir_all(&parent);
    }

    #[test]
    fn empty_object_page_fails_and_both_bad_copies_fall_back_to_migration() {
        let dir = tmp_dir("both_bad");
        let _ = startup(&dir, &PageEngine::new_default_summary(), &reg(), true);
        fs::write(dir.join("dashboard.json"), b"{}").expect("write");
        fs::write(dir.join("dashboard.json.bak"), b"not json").expect("write");
        let legacy = legacy_custom();
        let s = startup(&dir, &legacy, &reg(), true);
        assert_eq!(s.kind, StartupKind::Loaded(PageSource::Fallback));
        let tiles: usize = s
            .page
            .rows
            .iter()
            .flat_map(|r| &r.columns)
            .flat_map(|c| &c.sections)
            .map(|sec| sec.tiles.len())
            .sum();
        assert_eq!(tiles, legacy.tiles.len());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_index_is_rebuilt_from_page_files() {
        let dir = tmp_dir("bad_index");
        let _ = startup(&dir, &PageEngine::new_default_summary(), &reg(), true);
        fs::write(dir.join(INDEX_FILE), b"{\"order\":[]}").expect("write");
        let (idx, rebuilt, notes) = load_index(&dir, &reg());
        assert!(rebuilt, "{notes:?}");
        assert_eq!(idx.order, vec![PageId("dashboard".into())]);
        assert_eq!(idx.start_page, Some(PageId("dashboard".into())));
        assert!(
            files_in(&dir)
                .iter()
                .any(|f| f.starts_with("index.json.corrupt-"))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bounded_reader_rejects_one_byte_over_the_cap() {
        let dir = tmp_dir("bounded");
        fs::create_dir_all(&dir).expect("mkdir");
        let at_cap = dir.join("at_cap.json");
        let over = dir.join("over.json");
        fs::write(&at_cap, vec![b' '; MAX_PAGE_BYTES as usize]).expect("write");
        fs::write(&over, vec![b' '; MAX_PAGE_BYTES as usize + 1]).expect("write");
        assert_eq!(
            read_bounded(&at_cap).expect("at cap").len() as u64,
            MAX_PAGE_BYTES
        );
        assert!(matches!(read_bounded(&over), Err(StoreError::TooLarge)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_write_leaves_no_temp_file() {
        let dir = tmp_dir("atomic");
        let p = dir.join("x.json");
        write_atomic(&p, b"one").expect("write");
        write_atomic(&p, b"two").expect("write");
        assert_eq!(fs::read(&p).expect("read"), b"two");
        assert_eq!(files_in(&dir), vec!["x.json"]);
        let _ = fs::remove_dir_all(&dir);
    }

    fn page_with_tile(tile: Tile) -> Page {
        let mut page = Page {
            id: PageId("dashboard".into()),
            title: "Dashboard".into(),
            ..Page::default()
        };
        page.rows.push(crate::pages::model::Row {
            columns: vec![crate::pages::model::Column {
                sections: vec![Section {
                    tiles: vec![tile],
                    ..Section::default()
                }],
                ..crate::pages::model::Column::default()
            }],
            ..crate::pages::model::Row::default()
        });
        page
    }

    #[test]
    fn structure_checks_and_migration_repairs() {
        // Exact paths may hold spaces (real thermal sensor names).
        let tile = Tile {
            face: FaceId("line".into()),
            bindings: vec![crate::pages::model::SensorBinding {
                selector: SensorSelector::Exact {
                    path: "thermal/PMU tdie1/celsius".into(),
                },
                ..Default::default()
            }],
            ..Tile::default()
        };
        assert!(check_page(&page_with_tile(tile), &reg()).is_ok());

        // A grid inside a grid fails, and the migration repair turns it into a VFD row.
        let mut grid = Tile {
            face: FaceId("grid".into()),
            ..Tile::default()
        };
        grid.face_config.nested_face = Some(FaceId("grid".into()));
        let mut page = page_with_tile(grid);
        assert!(check_page(&page, &reg()).is_err());
        let notes = sanitize_migrated(&mut page, &reg());
        assert_eq!(notes.len(), 1);
        assert!(check_page(&page, &reg()).is_ok());

        // An unknown face passes (it draws the placeholder).
        let unknown = Tile {
            face: FaceId("fromTheFuture".into()),
            ..Tile::default()
        };
        assert!(check_page(&page_with_tile(unknown), &reg()).is_ok());
    }

    #[test]
    fn legacy_grid_with_nested_grid_migrates_to_a_valid_page() {
        let mut engine = PageEngine::default();
        let config = TileFaceConfig {
            nested_face: FaceKind::FaceGrid,
            range_auto_y: false,
            range_from: 50.0,
            range_to: 10.0,
            ..TileFaceConfig::default()
        };
        engine.tiles.push(DashboardTile {
            id: CompactString::const_new("tile.grid"),
            title: CompactString::const_new("Cores"),
            face: FaceKind::FaceGrid,
            sensors: vec![SensorPath::new("cpu", "[Group:AllCores]", "utilization")],
            col_span: 2,
            row_span: 1,
            config,
        });
        let dir = tmp_dir("repair");
        let s = startup(&dir, &engine, &reg(), true);
        assert!(s.wrote, "{:?}", s.notes);
        assert_eq!(s.notes.len(), 2, "{:?}", s.notes);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn edited_page_save_round_trips_and_keeps_a_backup() {
        let dir = tmp_dir("edited_save");
        let first = startup(&dir, &PageEngine::new_default_summary(), &reg(), true);
        let mut s = crate::pages::edit::PageEditSession::new(first.page.clone());
        s.mutate(|p| crate::pages::edit::add_title_row(p, None, "Network"));
        let staged = s.current().clone();
        // Nothing reaches the disk before Save.
        let before = fs::read(dir.join("dashboard.json")).expect("page");
        assert_eq!(
            startup(&dir, &PageEngine::default(), &reg(), true).page,
            first.page
        );
        save_edited_page(&dir, &staged, &reg()).expect("save");
        assert_eq!(
            fs::read(dir.join("dashboard.json.bak")).expect("bak"),
            before
        );
        let again = startup(&dir, &PageEngine::default(), &reg(), true);
        assert_eq!(again.page, staged, "ids and rows survive a restart");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn edited_page_save_rebuilds_a_missing_index() {
        let dir = tmp_dir("edited_save_index");
        let (page, _) = migrated_dashboard(&PageEngine::new_default_summary(), &reg());
        save_edited_page(&dir, &page, &reg()).expect("save");
        assert_eq!(files_in(&dir), vec!["dashboard.json", "index.json"]);
        let _ = fs::remove_dir_all(&dir);
    }
}
