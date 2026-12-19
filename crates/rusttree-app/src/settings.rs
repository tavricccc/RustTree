use std::fs;
use std::path::PathBuf;

use cpui::{Appearance, Ui};
use rusttree_core::{SortColumn, SortOrder};

use crate::i18n::Lang;
use crate::state::AppState;

pub const DEFAULT_WINDOW: (f32, f32) = (1280.0, 840.0);

/// What the app remembers between runs, one `key=value` line each. Unknown or broken lines are
/// ignored, so that older and newer versions can share the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub lang: Lang,
    pub appearance: Appearance,
    pub sort_col: SortColumn,
    pub sort_order: SortOrder,
    pub treemap_height: f32,
    pub ext_panel_width: f32,
    pub window: (f32, f32),
    pub maximized: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lang: Lang::default(),
            appearance: Appearance::System,
            sort_col: SortColumn::AllocatedSize,
            sort_order: SortOrder::Desc,
            treemap_height: 380.0,
            ext_panel_width: 265.0,
            window: DEFAULT_WINDOW,
            maximized: false,
        }
    }
}

const APPEARANCES: [(&str, Appearance); 3] = [
    ("system", Appearance::System),
    ("light", Appearance::Light),
    ("dark", Appearance::Dark),
];
const COLUMNS: [(&str, SortColumn); 5] = [
    ("name", SortColumn::Name),
    ("allocated", SortColumn::AllocatedSize),
    ("size", SortColumn::LogicalSize),
    ("files", SortColumn::FileCount),
    ("modified", SortColumn::Modified),
];
const ORDERS: [(&str, SortOrder); 2] = [("asc", SortOrder::Asc), ("desc", SortOrder::Desc)];

fn read<T: Copy>(names: &[(&str, T)], text: &str, slot: &mut T) {
    if let Some(&(_, value)) = names.iter().find(|(name, _)| *name == text) {
        *slot = value;
    }
}

fn name<T: PartialEq>(names: &[(&'static str, T)], value: &T) -> &'static str {
    names
        .iter()
        .find(|(_, other)| other == value)
        .map_or("", |(name, _)| name)
}

fn read_length(text: &str, slot: &mut f32) {
    if let Ok(value) = text.parse::<f32>()
        && (50.0..=20_000.0).contains(&value)
    {
        *slot = value;
    }
}

impl Settings {
    fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let value = value.trim();
            match key.trim() {
                "language" => {
                    let known = Lang::ALL.into_iter().find(|lang| lang.code() == value);
                    s.lang = known.unwrap_or(s.lang);
                }
                "theme" => read(&APPEARANCES, value, &mut s.appearance),
                "sort_column" => read(&COLUMNS, value, &mut s.sort_col),
                "sort_order" => read(&ORDERS, value, &mut s.sort_order),
                "treemap_height" => read_length(value, &mut s.treemap_height),
                "extensions_width" => read_length(value, &mut s.ext_panel_width),
                "window_width" => read_length(value, &mut s.window.0),
                "window_height" => read_length(value, &mut s.window.1),
                "maximized" => s.maximized = value == "true",
                _ => {}
            }
        }
        s
    }

    fn to_text(&self) -> String {
        format!(
            "language={}\ntheme={}\nsort_column={}\nsort_order={}\ntreemap_height={}\n\
             extensions_width={}\nwindow_width={}\nwindow_height={}\nmaximized={}\n",
            self.lang.code(),
            name(&APPEARANCES, &self.appearance),
            name(&COLUMNS, &self.sort_col),
            name(&ORDERS, &self.sort_order),
            self.treemap_height.round(),
            self.ext_panel_width.round(),
            self.window.0.round(),
            self.window.1.round(),
            self.maximized,
        )
    }
}

/// Keeps the settings file in step with the app.
pub struct SettingsFile {
    path: PathBuf,
    saved: Settings,
}

impl SettingsFile {
    /// `None` when Windows names no folder for settings; the app then runs without them.
    pub fn open() -> Option<Self> {
        let folder = std::env::var_os(if cfg!(windows) { "APPDATA" } else { "HOME" })?;
        let path = PathBuf::from(folder).join("RustTree").join("settings.ini");
        let saved = fs::read_to_string(&path)
            .map_or_else(|_| Settings::default(), |text| Settings::parse(&text));
        Some(Self { path, saved })
    }

    pub fn saved(&self) -> &Settings {
        &self.saved
    }

    /// Writes the file if something changed. Waits while the mouse button is down, so that
    /// dragging a divider writes once.
    pub fn sync(&mut self, ui: &Ui<'_>, state: &AppState) {
        if ui.input().down {
            return;
        }
        let maximized = ui.window_maximized();
        let current = Settings {
            lang: state.lang,
            appearance: state.appearance,
            sort_col: state.sort_col,
            sort_order: state.sort_order,
            treemap_height: state.treemap_height.round(),
            ext_panel_width: state.ext_panel_width.round(),
            // The size to come back to, not that of the whole screen.
            window: if maximized {
                self.saved.window
            } else {
                let (w, h) = ui.window_size();
                (w.round(), h.round())
            },
            maximized,
        };
        if current == self.saved {
            return;
        }
        // Failing to save only costs the preference, and is not tried again until it changes.
        if let Some(folder) = self.path.parent() {
            let _ = fs::create_dir_all(folder);
        }
        let _ = fs::write(&self.path, current.to_text());
        self.saved = current;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip() {
        let settings = Settings {
            lang: Lang::En,
            appearance: Appearance::Dark,
            sort_col: SortColumn::Modified,
            sort_order: SortOrder::Asc,
            treemap_height: 300.0,
            ext_panel_width: 222.0,
            window: (1500.0, 900.0),
            maximized: true,
        };
        assert_eq!(Settings::parse(&settings.to_text()), settings);
    }

    #[test]
    fn broken_lines_fall_back_to_defaults() {
        let text = "theme=pink\nlanguage=en\nwindow_width=NaN\ntreemap_height=-4\nnoise\nnew=1";
        let expected = Settings {
            lang: Lang::En,
            ..Settings::default()
        };
        assert_eq!(Settings::parse(text), expected);
    }
}
