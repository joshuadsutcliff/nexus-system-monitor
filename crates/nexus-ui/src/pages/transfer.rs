//! Page export and import, the `.nexuspage` file (Edit Page spec, "Export and import", PR 8).
//! UI-free. The file dialogs live in the desktop app; this module only turns bytes into a
//! checked [`Page`] and back.
//!
//! Import runs the spec checks in order and stops at the first failure:
//!
//! 1. size at most 1 MiB (files go through the bounded reader, [`store::read_bounded`]);
//! 2. valid UTF-8 and valid JSON;
//! 3. `format == "nexus.page"`;
//! 4. `version` is an integer from 1 to [`super::model::PAGE_SCHEMA_VERSION`]; a larger one is a file from
//!    a newer Nexus ("This page needs a newer Nexus.");
//! 5. typed parse into [`PageFile`];
//! 6. to 9. structure, string, number and nesting limits ([`store::check_page`]), plus the
//!    import-only length limits on `icon` and `template`.
//! 10. Unknown faces and unknown sensors pass: they draw the placeholder and the Missing
//!     sensor chip.
//!
//! Nothing from the file names a file on disk: the page library gives the imported page and
//! every node new ids ([`reassign_ids`]).
//!
//! The import path holds no `unwrap`, `expect` or unchecked indexing (enforced below).

#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

use super::model::{NodeId, Page, PageFile, PageParseError, parse_page_file};
use super::registry::FaceRegistry;
use super::store::{self, MAX_PAGE_BYTES, MAX_TEXT_CHARS, StoreError};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// File extension of an exported page, without the dot.
pub const PAGE_FILE_EXTENSION: &str = "nexuspage";

/// The `exportedBy` value written into an exported file.
pub fn exported_by() -> String {
    format!("Nexus System Monitor {}", env!("CARGO_PKG_VERSION"))
}

/// Why an import failed. Each message is one plain sentence for the user. On any of these the
/// app and the page list are unchanged.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImportError {
    #[error("The file could not be read: {0}")]
    Io(String),
    #[error("The file is larger than 1 MiB, so it is not a Nexus page.")]
    TooLarge,
    #[error("The file is not a Nexus page (it is not valid JSON text).")]
    NotJson,
    #[error("The file is not a Nexus page.")]
    WrongFormat,
    #[error("The page file has an unsupported version.")]
    BadVersion,
    #[error("This page needs a newer Nexus.")]
    NewerVersion,
    #[error("The page file is damaged: {0}.")]
    Invalid(String),
}

/// Longest error text shown to the user, in characters.
pub const MAX_NOTICE_CHARS: usize = 200;

/// Cuts `s` to [`MAX_NOTICE_CHARS`] characters (on a character boundary) and adds `…` when cut.
pub fn cap_notice(s: &str) -> String {
    let mut it = s.chars();
    let head: String = it.by_ref().take(MAX_NOTICE_CHARS).collect();
    if it.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

impl From<PageParseError> for ImportError {
    fn from(e: PageParseError) -> Self {
        match e {
            PageParseError::Json(msg) => Self::Invalid(cap_notice(&msg)),
            PageParseError::WrongFormat => Self::WrongFormat,
            PageParseError::BadVersion(_) => Self::BadVersion,
            PageParseError::NewerVersion => Self::NewerVersion,
        }
    }
}

/// Checks import bytes and returns the page they hold (spec steps 1 to 10). The page keeps
/// the ids from the file; [`super::library::PageLibrary::import_page`] replaces them.
///
/// Takes the face registry because step 9 (a grid's nested face must be nestable) needs it.
pub fn import_page_bytes(bytes: &[u8], registry: &FaceRegistry) -> Result<Page, ImportError> {
    // 1. Size. The file wrapper already stops at the cap; this covers byte callers too.
    if bytes.len() as u64 > MAX_PAGE_BYTES {
        return Err(ImportError::TooLarge);
    }
    // 2. UTF-8 and JSON, before the envelope checks, so a non-JSON file says so.
    if serde_json::from_slice::<serde::de::IgnoredAny>(bytes).is_err() {
        return Err(ImportError::NotJson);
    }
    // 3 to 5. Staged envelope parse: format, version, then the typed parse.
    let file: PageFile = parse_page_file(bytes)?;
    let page = file.page;
    // 6 to 9. The same structure checks a local page file passes.
    store::check_page(&page, registry).map_err(|e| match e {
        StoreError::Invalid(msg) => ImportError::Invalid(cap_notice(&msg)),
        other => ImportError::Invalid(cap_notice(&other.to_string())),
    })?;
    // Import-only limits on the two free strings `check_page` does not bound.
    for (what, value) in [
        ("page icon", page.icon.as_deref()),
        (
            "page template",
            page.template.as_ref().map(|t| t.0.as_str()),
        ),
    ] {
        if value.is_some_and(|v| v.chars().count() > MAX_TEXT_CHARS) {
            return Err(ImportError::Invalid(format!(
                "{what} is longer than {MAX_TEXT_CHARS} characters"
            )));
        }
    }
    Ok(page)
}

/// Reads an import file through the bounded reader (never allocates past 1 MiB plus one
/// byte), then runs [`import_page_bytes`].
pub fn read_import_file(path: &Path, registry: &FaceRegistry) -> Result<Page, ImportError> {
    let bytes = store::read_bounded(path).map_err(|e| match e {
        StoreError::TooLarge => ImportError::TooLarge,
        other => ImportError::Io(cap_notice(&other.to_string())),
    })?;
    import_page_bytes(&bytes, registry)
}

/// The `.nexuspage` bytes of a saved page: a [`PageFile`] with `exportedBy` set. Nothing else
/// is stripped (spec, "Export and import").
pub fn export_page_bytes(page: &Page) -> Result<Vec<u8>, String> {
    let mut file = PageFile::new(page.clone());
    file.exported_by = Some(exported_by());
    super::model::page_file_to_json(&file)
        .map(String::into_bytes)
        .map_err(|e| e.to_string())
}

/// Writes export bytes with the tmp-file-and-rename pattern, so a failed write never leaves
/// a half file at `path`.
pub fn write_export(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    store::write_atomic(path, bytes)
}

/// A safe default file name for the save dialog: the title with only letters, digits,
/// spaces, `-` and `_`, at most 64 characters, then `.nexuspage`.
pub fn default_export_file_name(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' {
                c
            } else {
                ' '
            }
        })
        .collect();
    let stem: String = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(64)
        .collect();
    let stem = stem.trim();
    let stem = if stem.is_empty() { "page" } else { stem };
    format!("{stem}.{PAGE_FILE_EXTENSION}")
}

/// Adds `.nexuspage` to a chosen save path that has no extension. A path with another
/// extension is kept as the user chose it.
pub fn with_page_extension(path: PathBuf) -> PathBuf {
    if path.extension().is_some() {
        path
    } else {
        path.with_extension(PAGE_FILE_EXTENSION)
    }
}

/// Gives every row, column, section, tile and binding a new random id, distinct inside the
/// page. The page id is left for the library, which picks one no file uses.
pub fn reassign_ids(page: &mut Page) {
    let mut taken: HashSet<NodeId> = HashSet::new();
    let mut fresh = |id: &mut NodeId| loop {
        let candidate = NodeId::random();
        if taken.insert(candidate.clone()) {
            *id = candidate;
            break;
        }
    };
    for row in &mut page.rows {
        fresh(&mut row.id);
        for col in &mut row.columns {
            fresh(&mut col.id);
            for sec in &mut col.sections {
                fresh(&mut sec.id);
                for tile in &mut sec.tiles {
                    fresh(&mut tile.id);
                    for b in &mut tile.bindings {
                        fresh(&mut b.id);
                    }
                }
            }
        }
    }
}

/// Title for an imported page: `title`, or `title (2)`, `title (3)`, ... when another page
/// uses it. An empty title becomes "Imported page". The base is cut so the result stays
/// within [`MAX_TEXT_CHARS`].
pub fn import_title(title: &str, taken: &[&str]) -> String {
    let base = title.trim();
    let base = if base.is_empty() {
        "Imported page"
    } else {
        base
    };
    let fit = |suffix: &str| -> String {
        let room = MAX_TEXT_CHARS.saturating_sub(suffix.chars().count());
        let cut: String = base.chars().take(room).collect();
        format!("{}{suffix}", cut.trim_end())
    };
    let plain = fit("");
    if !taken.contains(&plain.as_str()) {
        return plain;
    }
    (2u32..)
        .map(|n| fit(&format!(" ({n})")))
        .find(|t| !taken.contains(&t.as_str()))
        .unwrap_or(plain)
}

#[cfg(test)]
mod tests;
