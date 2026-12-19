use std::path::PathBuf;

use cpui::{Appearance, FileDialog, IconName, Rect, Sizing, Ui};
use rusttree_core::format_bytes;

use crate::state::{AppState, AppTab, ScanStatus};

pub fn show_header(ui: &mut Ui<'_>, state: &mut AppState) {
    let theme = ui.theme();
    let lang = state.lang;
    let tr = lang.tr();
    let mut trigger_scan: Option<PathBuf> = None;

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
        let chosen = path.clone();
        let chosen_str = chosen.to_string_lossy().into_owned();
        state.custom_folder = Some(chosen.clone());
        state.selected_target = chosen_str;
        trigger_scan = Some(chosen);
    }

    ui.column().w_fill().bg(theme.surface).children(|ui| {
        // Single unified 48px header bar with 16px horizontal padding.
        ui.row()
            .w_fill()
            .h(48)
            .px(16)
            .gap(10)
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
                } else if ui
                    .button(tr.scan)
                    .primary()
                    .small()
                    .icon(IconName::Play)
                    .clicked()
                {
                    trigger_scan = Some(PathBuf::from(&state.selected_target));
                }

                // Center: clean flexible search input.
                let search = ui
                    .text_input(&mut state.search_query)
                    .placeholder(tr.search_placeholder)
                    .icon(IconName::Search)
                    .clearable()
                    .small()
                    .w_fill()
                    .response();
                if search.changed() {
                    state.update_search();
                }

                // Right: segmented view switcher + icon-only theme toggle.
                ui.segmented(&mut state.active_tab)
                    .small()
                    .aria_label(tr.view_mode_aria)
                    .children(|group| {
                        group.item(AppTab::Tree, tr.tab_tree);
                        group.item(AppTab::FileTypes, tr.tab_types);
                        group.item(AppTab::Largest, tr.tab_largest);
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
            });

        // Integrated 2px progress / capacity line at the bottom edge of the header.
        show_header_edge_line(ui, state);
    });

    if let Some(path) = trigger_scan {
        let waker = ui.waker();
        state.start_scan(path, waker);
    }
}

fn show_header_edge_line(ui: &mut Ui<'_>, state: &AppState) {
    let scan_phase_t = match &state.scan_status {
        ScanStatus::Scanning { started_at, .. } => Some(started_at.elapsed().as_secs_f32()),
        _ => None,
    };
    let is_error = matches!(state.scan_status, ScanStatus::Error(_));
    let capacity_fraction = state.selected_volume().and_then(|vol| {
        if vol.total_bytes > 0 {
            Some((vol.used_bytes as f32 / vol.total_bytes as f32).clamp(0.0, 1.0))
        } else {
            None
        }
    });

    ui.canvas(Sizing::FILL, 2)
        .pointer_events_none()
        .paint(|p| {
            let (w, h) = p.size();
            let t = *p.theme();
            let track = t.border.alpha(0.45);

            if let Some(elapsed) = scan_phase_t {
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
            } else if is_error {
                p.rect(Rect::new(0.0, 0.0, w, h), t.danger);
            } else if let Some(frac) = capacity_fraction {
                p.rect(Rect::new(0.0, 0.0, w, h), track);
                let fill_w = (w * frac).max(2.0).min(w);
                let bar_color = if frac > 0.90 {
                    t.danger.alpha(0.85)
                } else if frac > 0.75 {
                    t.warning.alpha(0.85)
                } else {
                    t.accent.alpha(0.70)
                };
                p.rect(Rect::new(0.0, 0.0, fill_w, h), bar_color);
            } else {
                p.rect(Rect::new(0.0, h - 1.0, w, 1.0), track);
            }
        });
}
