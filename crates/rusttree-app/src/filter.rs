use std::time::{SystemTime, UNIX_EPOCH};

use cpui::{IconName, Ui};
use rusttree_core::{FileCategory, SearchFilter};

use crate::palette::menu_theme;
use crate::state::AppState;

const MB: u64 = 1 << 20;
const GB: u64 = 1 << 30;
const DAY_SECS: i64 = 86_400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinSize {
    Mb100,
    Gb1,
    Gb10,
}

impl MinSize {
    const ALL: [Self; 3] = [Self::Mb100, Self::Gb1, Self::Gb10];

    fn bytes(self) -> u64 {
        match self {
            Self::Mb100 => 100 * MB,
            Self::Gb1 => GB,
            Self::Gb10 => 10 * GB,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Untouched {
    HalfYear,
    Year,
    TwoYears,
}

impl Untouched {
    const ALL: [Self; 3] = [Self::HalfYear, Self::Year, Self::TwoYears];

    fn days(self) -> i64 {
        match self {
            Self::HalfYear => 182,
            Self::Year => 365,
            Self::TwoYears => 730,
        }
    }
}

/// Search conditions picked from the filter menu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Limits {
    pub min_size: Option<MinSize>,
    pub untouched: Option<Untouched>,
    pub category: Option<FileCategory>,
}

impl Limits {
    pub fn to_filter(self, text: &str) -> SearchFilter {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        SearchFilter {
            text: text.to_string(),
            min_size: self.min_size.map_or(0, MinSize::bytes),
            modified_before: self.untouched.map(|age| now - age.days() * DAY_SECS),
            category: self.category,
        }
    }
}

/// The filter button beside the search field, with its menu.
pub fn show_filter_button(ui: &mut Ui<'_>, state: &mut AppState) {
    let lang = state.lang;
    let tr = lang.tr();
    let active = state.limits != Limits::default();
    let button = ui.button(tr.filter).small().icon(IconName::Filter);
    let button = if active {
        button.primary()
    } else {
        button.ghost()
    };
    let button = button.icon_only().tooltip(tr.filter).response();

    let before = state.limits;
    let limits = &mut state.limits;
    ui.with_theme(menu_theme(ui.theme()), |ui| {
        ui.dropdown_menu(&button).children(|ui| {
            ui.menu_label(tr.filter_size);
            for size in MinSize::ALL {
                choice(ui, lang.min_size_label(size), &mut limits.min_size, size);
            }
            ui.menu_label(tr.filter_untouched);
            for age in Untouched::ALL {
                choice(ui, lang.untouched_label(age), &mut limits.untouched, age);
            }
            ui.menu_label(tr.filter_category);
            for category in FileCategory::ALL {
                let label = lang.category_label(category);
                choice(ui, label, &mut limits.category, category);
            }
        });
    });
    if state.limits != before {
        state.update_search();
    }
}

/// One option of a group; choosing the current one again turns it off.
fn choice<T: Copy + PartialEq>(ui: &mut Ui<'_>, label: &str, current: &mut Option<T>, value: T) {
    let on = *current == Some(value);
    if ui.menu_item(label).checked(on).clicked() {
        *current = if on { None } else { Some(value) };
    }
}
