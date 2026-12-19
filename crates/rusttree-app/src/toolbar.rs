use std::path::PathBuf;

use cpui::{Appearance, Button, Element, FileDialog, IconName, Rect, Sizing, Ui};
use rusttree_core::format_bytes;

use crate::filter::show_filter_button;
use crate::i18n::Strings;
use crate::state::{AppState, AppTab, ScanStatus};

const SEARCH_MIN_W: f32 = 110.0;
const SEARCH_MAX_W: f32 = 300.0;
/// Room for everything in the bar but the search field, plus some empty space to drag.
const BAR_RESERVED_W: f32 = 790.0;

pub fn show_header(ui: &mut Ui<'_>, state: &mut AppState) {
    let lang = state.lang;
    let tr = lang.tr();
    let mut trigger_scan: Option<PathBuf> = None;
    // The search field gives way first, so the window buttons never leave the window.
    let search_w = (ui.window_size().0 - BAR_RESERVED_W).clamp(SEARCH_MIN_W, SEARCH_MAX_W);

    // Build volume/target dropdown options cleanly: "C:\ · 416 / 930 GB".
    let mut options: Vec<(String, String)> = state
        .volumes
        .iter()
        .map(|v| {
            let label = if v.total_bytes > 0 {
                format!(
                    "{} · {} / {}",
                    v.path,
                    format_bytes(v.used_bytes),
                    format_bytes(v.total_bytes)
                )
            } else {
                v.path.clone()
            };
            (v.path.clone(), label)
        })
        .collect();

    if let Some(custom) = &state.custom_folder {
        let s = custom.to_string_lossy().into_owned();
        if !options.iter().any(|(val, _)| val == &s) {
            options.push((s.clone(), s));
        }
    } else if !options.iter().any(|(val, _)| val == &state.selected_target) {
        options.push((state.selected_target.clone(), state.selected_target.clone()));
    }

    // Handle native folder picker result if it closed this frame.
    if let Some([path]) = ui.file_dialog_result("pick_folder") {
        trigger_scan = Some(path.clone());
    }

    ui.column().w_fill().children(|ui| {
        // The only bar at the top: its empty space drags the window like a system title bar.
        ui.row()
            .w_fill()
            .h(46)
            .pl(8)
            .pr(6)
            .gap(8)
            .drag_window()
            .children(|ui| {
                // Left: drive selector + icon-only folder picker + primary Scan/Stop button.
                ui.select(&mut state.selected_target, &options)
                    .small()
                    .w(215);

                if ui
                    .button(tr.choose_folder)
                    .outline()
                    .small()
                    .icon(IconName::Folder)
                    .icon_only()
                    .tooltip(tr.choose_folder)
                    .clicked()
                {
                    ui.show_file_dialog(
                        "pick_folder",
                        FileDialog::open_folder().title(tr.select_folder_dialog),
                    );
                }

                if state.is_scanning() {
                    if ui
                        .button(tr.stop)
                        .danger()
                        .small()
                        .icon(IconName::Stop)
                        .clicked()
                    {
                        state.cancel_scan();
                    }
                } else if state.tree.is_some() {
                    if ui
                        .button(tr.rescan)
                        .outline()
                        .small()
                        .icon(IconName::RotateCcw)
                        .clicked()
                    {
                        trigger_scan = Some(PathBuf::from(&state.selected_target));
                    }
                } else if ui
                    .button(tr.scan)
                    .primary()
                    .small()
                    .icon(IconName::Play)
                    .clicked()
                {
                    trigger_scan = Some(PathBuf::from(&state.selected_target));
                }

                // Center: search, with room on both sides to grab the window.
                ui.spacer();
                let search = ui
                    .text_input(&mut state.search_query)
                    .placeholder(tr.search_placeholder)
                    .icon(IconName::Search)
                    .clearable()
                    .small()
                    .w(search_w)
                    .response();
                if search.changed() {
                    state.update_search();
                }
                if std::mem::take(&mut state.focus_search) {
                    ui.focus(&search);
                }
                show_filter_button(ui, state);

                ui.spacer();

                // Right: segmented view switcher + icon-only theme toggle.
                ui.segmented(&mut state.active_tab)
                    .small()
                    .aria_label(tr.view_mode_aria)
                    .children(|group| {
                        group.item(AppTab::Tree, tr.tab_tree);
                        group.item(AppTab::FileTypes, tr.tab_types);
                        group.item(AppTab::Largest, tr.tab_largest);
                        group.item(AppTab::Cleanup, tr.tab_cleanup);
                    });

                let theme_icon = match state.appearance {
                    Appearance::System => IconName::Monitor,
                    Appearance::Light => IconName::Sun,
                    Appearance::Dark => IconName::Moon,
                };
                if ui
                    .button(tr.theme_aria)
                    .ghost()
                    .small()
                    .icon(theme_icon)
                    .icon_only()
                    .tooltip(lang.appearance_tooltip(state.appearance))
                    .clicked()
                {
                    let next = state.cycle_appearance();
                    ui.set_appearance(next);
                }

                show_window_buttons(ui, tr);
            });

        // Thin progress line only while scanning; the cards below separate themselves.
        if state.is_scanning() {
            show_scan_progress_line(ui, state);
        }
    });

    if let Some(path) = trigger_scan {
        let waker = ui.waker();
        state.scan_folder(path, waker);
    }
}

/// Minimize, maximize / restore and close, replacing the system's title bar buttons.
fn show_window_buttons(ui: &mut Ui<'_>, tr: &Strings) {
    let maximized = ui.window_maximized();
    let (resize_label, resize_icon) = if maximized {
        (tr.window_restore, IconName::WindowRestore)
    } else {
        (tr.window_maximize, IconName::WindowMaximize)
    };

    ui.row().pl(4).gap(2).children(|ui| {
        if window_button(ui, tr.window_minimize, IconName::Minus).clicked() {
            ui.minimize_window();
        }
        // Marked so Windows 11 offers Snap Layouts on hover.
        if window_button(ui, resize_label, resize_icon)
            .maximize_button()
            .clicked()
        {
            ui.set_window_maximized(!maximized);
        }
        if window_button(ui, tr.window_close, IconName::Close).clicked() {
            ui.request_close();
        }
    });
}

fn window_button<'u, 'a>(
    ui: &'u mut Ui<'a>,
    label: &str,
    icon: IconName,
) -> Element<'u, 'a, Button> {
    ui.button(label)
        .ghost()
        .icon(icon)
        .icon_only()
        .tooltip(label)
        .tab_stop(false)
}

fn show_scan_progress_line(ui: &mut Ui<'_>, state: &AppState) {
    let elapsed = match &state.scan_status {
        ScanStatus::Scanning { started_at, .. } => started_at.elapsed().as_secs_f32(),
        _ => return,
    };

    ui.canvas(Sizing::FILL, 2).pointer_events_none().paint(|p| {
        let (w, h) = p.size();
        let t = *p.theme();
        let track = t.border.alpha(0.45);
        p.rect(Rect::new(0.0, 0.0, w, h), track);

        // Smooth indeterminate sliding bar.
        let seg_w = (w * 0.28).clamp(64.0, 260.0);
        let cycle = (elapsed * 0.65).fract();
        let x = -seg_w + cycle * (w + seg_w);
        let x0 = x.max(0.0);
        let x1 = (x + seg_w).min(w);
        if x1 > x0 {
            p.rect(Rect::new(x0, 0.0, x1 - x0, h), t.accent);
        }
    });
}
