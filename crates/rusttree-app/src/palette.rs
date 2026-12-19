//! Every color the interface uses beyond the `cpui` theme lives here.
//!
//! The look is deliberately quiet: off-white / charcoal cards on a slightly darker frame, one blue
//! accent, and low-chroma category tints of similar lightness so no single tile shouts.

use cpui::{Color, Theme};
use rusttree_core::FileCategory;

/// Light theme: soft off-white cards, no pure white or pure black.
pub fn light_theme() -> Theme {
    Theme {
        background: Color::hex(0xfcfcfd),
        foreground: Color::hex(0x23262d),
        surface: Color::hex(0xffffff),
        muted: Color::hex(0xe4e7ec),
        muted_foreground: Color::hex(0x626975),
        border: Color::hex(0xe1e4e9),
        border_strong: Color::hex(0xc6cbd3),
        secondary: Color::hex(0xe8ebef),
        secondary_foreground: Color::hex(0x23262d),
        ..Theme::light()
    }
    .with_accent(Color::hex(0x3768c8))
    .with_font_size(13.5)
    .with_radius(7.0)
}

/// Dark theme: blue-grey charcoal.
pub fn dark_theme() -> Theme {
    Theme {
        background: Color::hex(0x1b1e23),
        foreground: Color::hex(0xd6dae0),
        surface: Color::hex(0x22262c),
        muted: Color::hex(0x272b32),
        muted_foreground: Color::hex(0x979eaa),
        border: Color::hex(0x2b2f37),
        border_strong: Color::hex(0x424854),
        secondary: Color::hex(0x2d323a),
        secondary_foreground: Color::hex(0xd6dae0),
        ..Theme::dark()
    }
    .with_accent(Color::hex(0x7aa8ea))
    .with_font_size(13.5)
    .with_radius(7.0)
}

/// `theme` with the denser rows and slightly smaller text of menus.
pub fn menu_theme(theme: Theme) -> Theme {
    Theme {
        font_size: 13.0,
        row_height: 25.0,
        ..theme
    }
}

/// Window frame behind the cards, toolbar and status bar.
pub fn frame(theme: &Theme) -> Color {
    Color::hex(if theme.is_dark() { 0x14161a } else { 0xeceef2 })
}

/// Background of a treemap folder; each nesting level is one small step away from the card.
pub fn folder_fill(theme: &Theme, depth: u8) -> Color {
    let step = 0.035 * f32::from(depth.min(3) + 1);
    theme.background.mix(theme.foreground, step)
}

/// Soft fill for large treemap tiles. Body text stays readable on all of them.
pub fn category_fill(theme: &Theme, category: FileCategory) -> Color {
    let (light, dark) = match category {
        FileCategory::Program => (0xc3d2ec, 0x3a4c6b),
        FileCategory::Media => (0xeacbc8, 0x684645),
        FileCategory::Archive => (0xe9dbb9, 0x5f5338),
        FileCategory::Document => (0xc8dfca, 0x3d5844),
        FileCategory::Data => (0xd6cde8, 0x514a69),
        FileCategory::Other => (0xd5d9e0, 0x3c424c),
    };
    Color::hex(if theme.is_dark() { dark } else { light })
}

/// Stronger version of the same hue for small marks such as legend and list swatches.
pub fn category_mark(theme: &Theme, category: FileCategory) -> Color {
    let (light, dark) = match category {
        FileCategory::Program => (0x7b9bd2, 0x7d9fd6),
        FileCategory::Media => (0xd08d87, 0xcf918c),
        FileCategory::Archive => (0xcbaa62, 0xc9ad70),
        FileCategory::Document => (0x7fb086, 0x86b58d),
        FileCategory::Data => (0xa08fc9, 0xa697cc),
        FileCategory::Other => (0xa5adb9, 0x7f8794),
    };
    Color::hex(if theme.is_dark() { dark } else { light })
}
