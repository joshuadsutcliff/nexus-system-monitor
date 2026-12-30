//! Compatibility re-export facade for [`crate::views`] and [`crate::widgets`].
//!
//! All view implementations now live under [`crate::views`] and reusable UI primitives
//! under [`crate::widgets`]. This module preserves every historical public path so no
//! internal or external caller breaks.
#![forbid(unsafe_code)]

pub use crate::views::GuiView;
pub use crate::views::connections::*;
pub use crate::views::disk_space::{draw_disk_space_extra_tabs, draw_disk_top_entries_list};
pub use crate::views::drivers::*;
pub use crate::views::installed_apps::*;
pub use crate::views::platform_cache::*;
pub use crate::views::power::*;
pub use crate::views::services::*;
pub use crate::views::startup::*;
pub use crate::views::system_info::*;
pub use crate::views::users::*;
pub use crate::views::wireless_radar::*;
pub use crate::widgets::appearance::*;
pub use crate::widgets::banners::*;
pub use crate::widgets::cards::*;
pub use crate::widgets::columns::*;
pub use crate::widgets::format::*;
pub use crate::widgets::meters::*;
pub use crate::widgets::modals::*;
pub use crate::widgets::sparklines::*;
pub(crate) use crate::widgets::sparklines::{
    SCROLL_REPAINT_INTERVAL_ID, SMOOTH_GRAPH_SCROLLING_ID,
};
