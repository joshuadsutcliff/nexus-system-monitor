//! Spacing and text-size tokens (UX plan step 2a).
//!
//! One place for the layout scale. Spacing tokens scale with [`Density`].
//! Text sizes are integer and never scale with density.

use serde::{Deserialize, Serialize};

/// Space between an icon and its label, and inside chips.
pub const SPACE_XS: f32 = 4.0;
/// Space between controls in one row.
pub const SPACE_SM: f32 = 8.0;
/// Padding inside a card.
pub const SPACE_MD: f32 = 12.0;
/// Outer page margin.
pub const SPACE_LG: f32 = 16.0;
/// Gap between page sections.
pub const SPACE_XL: f32 = 24.0;
/// Card and panel corner radius.
pub const RADIUS_CARD: f32 = 6.0;
/// Button, chip and input corner radius.
pub const RADIUS_CONTROL: f32 = 4.0;
/// Table row and menu item height.
pub const ROW_HEIGHT: f32 = 28.0;

/// Page title, one per page.
pub const TEXT_TITLE: f32 = 18.0;
/// Card and section headings.
pub const TEXT_SECTION: f32 = 15.0;
/// All normal text and table cells.
pub const TEXT_BODY: f32 = 14.0;
/// Axis labels, hints, secondary values.
pub const TEXT_CAPTION: f32 = 12.0;
/// The four allowed text sizes, largest first.
pub const TEXT_SIZES: [f32; 4] = [TEXT_TITLE, TEXT_SECTION, TEXT_BODY, TEXT_CAPTION];

/// `Inter-Medium` font at `size` logical pixels (registered in `configure_bundled_fonts`).
#[inline]
pub fn font_medium(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name("medium".into()))
}

/// `Inter-SemiBold` font at `size` logical pixels (registered in `configure_bundled_fonts`).
#[inline]
pub fn font_semibold(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name("semibold".into()))
}

/// Layout density. Scales spacing tokens only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

impl Density {
    /// Multiplier applied to spacing tokens.
    pub fn factor(self) -> f32 {
        match self {
            Self::Comfortable => 1.0,
            Self::Compact => 0.75,
        }
    }

    /// Scales a spacing value and rounds to a whole pixel.
    pub fn scale(self, px: f32) -> f32 {
        (px * self.factor()).round()
    }

    pub fn space_xs(self) -> f32 {
        self.scale(SPACE_XS)
    }
    pub fn space_sm(self) -> f32 {
        self.scale(SPACE_SM)
    }
    pub fn space_md(self) -> f32 {
        self.scale(SPACE_MD)
    }
    pub fn space_lg(self) -> f32 {
        self.scale(SPACE_LG)
    }
    pub fn space_xl(self) -> f32 {
        self.scale(SPACE_XL)
    }

    /// Padding inside a card (Edit Page spec, density table): 12 px Comfortable, 8 px Compact.
    pub fn card_padding(self) -> f32 {
        match self {
            Self::Comfortable => SPACE_MD,
            Self::Compact => 8.0,
        }
    }

    /// Gap between cards and between page rows: 8 px Comfortable, 6 px Compact.
    pub fn card_gap(self) -> f32 {
        match self {
            Self::Comfortable => SPACE_SM,
            Self::Compact => 6.0,
        }
    }

    /// Table row height: 28 px Comfortable, 24 px Compact (matching `MIN_TARGET = 24.0`).
    pub fn row_height(self) -> f32 {
        match self {
            Self::Comfortable => ROW_HEIGHT,
            Self::Compact => 24.0,
        }
    }

    /// Outer page margin for a page's margin setting. Large is 16 px Comfortable and 12 px
    /// Compact; Small is half of Large; None is 0.
    pub fn page_margin(self, margin: crate::pages::model::PageMargin) -> f32 {
        use crate::pages::model::PageMargin;
        let large = match self {
            Self::Comfortable => SPACE_LG,
            Self::Compact => 12.0,
        };
        match margin {
            PageMargin::None => 0.0,
            PageMargin::Small => (large / 2.0).round(),
            PageMargin::Large => large,
        }
    }

    /// The Settings label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Comfortable => "Comfortable",
            Self::Compact => "Compact",
        }
    }

    pub const ALL: [Self; 2] = [Self::Comfortable, Self::Compact];

    /// Parses `comfortable` or `compact` (any case), for the `--density` harness flag.
    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "comfortable" => Some(Self::Comfortable),
            "compact" => Some(Self::Compact),
            _ => None,
        }
    }
}

/// Applies the tokens to an egui `Style`: spacing, margins and integer text sizes.
pub fn apply_to_style(style: &mut egui::Style, density: Density) {
    use egui::{FontId, Margin, TextStyle, vec2};
    let sm = density.space_sm();
    let xs = density.space_xs();
    style.spacing.item_spacing = vec2(sm, xs + 1.0);
    style.spacing.button_padding = vec2(sm + 2.0, xs + 1.0);
    // Cards (`hig_card`) read their padding from `window_margin`, so it is the card token.
    style.spacing.window_margin = Margin::same(density.card_padding() as i8);
    style.spacing.menu_margin = Margin::same(density.space_sm() as i8);
    style
        .text_styles
        .insert(TextStyle::Heading, font_semibold(TEXT_TITLE));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(TEXT_BODY));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(TEXT_BODY));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(TEXT_BODY));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(TEXT_CAPTION));
}

/// Applies the tokens to every style of a context.
pub fn apply_to_ctx(ctx: &egui::Context, density: Density) {
    ctx.all_styles_mut(|style| apply_to_style(style, density));
}

/// Parses a `WxH` window size such as `1280x820`. Bounds: 320..=8192 per side.
pub fn parse_window_size(s: &str) -> Result<(u32, u32), String> {
    let (w, h) = s.trim().split_once(['x', 'X']).ok_or_else(|| {
        format!("invalid --window-size '{s}': expected WxH, for example 1280x820")
    })?;
    let parse = |part: &str, name: &str| {
        part.parse::<u32>()
            .map_err(|_| format!("invalid --window-size '{s}': {name} is not a whole number"))
    };
    let (w, h) = (parse(w, "width")?, parse(h, "height")?);
    if !(320..=8192).contains(&w) || !(320..=8192).contains(&h) {
        return Err(format!(
            "invalid --window-size '{s}': each side must be 320 to 8192"
        ));
    }
    Ok((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_match_adopted_values() {
        assert_eq!(SPACE_MD, 12.0);
        assert_eq!(SPACE_LG, 16.0);
        assert_eq!(TEXT_SIZES, [18.0, 15.0, 14.0, 12.0]);
        const {
            assert!(TEXT_BODY >= 14.0);
            assert!(TEXT_CAPTION >= 12.0);
        }
        assert!(TEXT_SIZES.iter().all(|s| s.fract() == 0.0));
    }

    #[test]
    fn density_scales_spacing_not_text() {
        assert_eq!(Density::default(), Density::Comfortable);
        assert_eq!(Density::Comfortable.space_md(), 12.0);
        assert_eq!(Density::Comfortable.space_lg(), 16.0);
        assert_eq!(Density::Compact.space_md(), 9.0);
        assert_eq!(Density::Compact.space_lg(), 12.0);
        let mut a = egui::Style::default();
        let mut b = egui::Style::default();
        apply_to_style(&mut a, Density::Comfortable);
        apply_to_style(&mut b, Density::Compact);
        assert_eq!(a.text_styles, b.text_styles);
        assert!(b.spacing.item_spacing.x < a.spacing.item_spacing.x);
        assert!(a.text_styles.values().all(|f| TEXT_SIZES.contains(&f.size)));
    }

    #[test]
    fn density_tokens_match_the_spec_table() {
        use crate::pages::model::PageMargin;
        let c = Density::Comfortable;
        let k = Density::Compact;
        assert_eq!((c.card_padding(), k.card_padding()), (12.0, 8.0));
        assert_eq!((c.card_gap(), k.card_gap()), (8.0, 6.0));
        assert_eq!((c.row_height(), k.row_height()), (28.0, 24.0));
        assert!(k.row_height() >= 24.0);
        assert_eq!(
            (
                c.page_margin(PageMargin::Large),
                k.page_margin(PageMargin::Large)
            ),
            (16.0, 12.0)
        );
        assert_eq!(c.page_margin(PageMargin::Small), 8.0);
        assert_eq!(k.page_margin(PageMargin::Small), 6.0);
        assert_eq!(c.page_margin(PageMargin::None), 0.0);
        let mut a = egui::Style::default();
        let mut b = egui::Style::default();
        apply_to_style(&mut a, c);
        apply_to_style(&mut b, k);
        assert_eq!(a.spacing.window_margin, egui::Margin::same(12));
        assert_eq!(b.spacing.window_margin, egui::Margin::same(8));
        assert_eq!(Density::from_slug("Compact"), Some(k));
        assert_eq!(Density::from_slug("comfortable"), Some(c));
        assert_eq!(Density::from_slug("dense"), None);
        // Stored as the variant name, as the PR 2a field always was.
        assert_eq!(serde_json::to_string(&k).expect("json"), "\"Compact\"");
    }

    #[test]
    fn window_size_parsing() {
        assert_eq!(parse_window_size("1280x820"), Ok((1280, 820)));
        assert_eq!(parse_window_size("900X820"), Ok((900, 820)));
        for bad in ["", "1280", "axb", "1280x", "10x10", "99999x820", "-1x820"] {
            assert!(parse_window_size(bad).is_err(), "{bad}");
        }
    }
}
