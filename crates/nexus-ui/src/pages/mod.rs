//! Page model for the Edit Page design (page, rows, columns, sections, tiles).
//!
//! UI-free on purpose: nothing here touches egui. Only `store` touches files.

pub mod edit;
pub mod editor_api;
pub mod legacy;
pub mod library;
pub mod migrate;
pub mod model;
pub mod patterns;
pub mod registry;
pub mod store;
pub mod templates;
pub mod transfer;
pub mod view;
