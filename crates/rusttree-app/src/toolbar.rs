use std::path::PathBuf;

use cpui::{FileDialog, IconName, Rect, Sizing, Tone, Ui};
use rusttree_core::{ScanEngine, format_bytes, format_count};

use crate::state::{AppState, ScanStatus};

pub fn show_toolbar(ui: &mut Ui<'_>, state: &mut AppState) {
    let theme = ui.theme();
    let mut trigger_scan: Option<PathBuf> = None;

    // Build volume/target dropdown options.
    let mut options: Vec<(String, String)> = state
        .volumes
        .iter()
        .map(|v| {
            let fs = if v.fs_type.is_empty() {
                String::new()
            } else {
                format!(" ({})", v.fs_type)
            };
            let cap = if v.total_bytes > 0 {
                format!(
                    " · {} / {}",
                    format_bytes(v.used_bytes),
                    format_bytes(v.total_bytes)
                )
            } else {
                String::new()
            };
            let label = format!("{}{}{}", v.path, fs, cap);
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

    ui.row()
        .w_fill()
        .h(44)
        .px(12)
        .gap(8)
        .bg(theme.surface)
        .children(|ui| {
            // Volume selector dropdown.
            ui.select(&mut state.selected_target, &options)
                .small()
                .w(235);

            // Native folder picker button.
            if ui
                .button("Folder…")
                .outline()
                .small()
                .icon(IconName::Folder)
                .clicked()
            {
                ui.show_file_dialog(
                    "pick_folder",
                    FileDialog::open_folder().title("Select folder to scan"),
                );
            }

            // Scan / Stop primary action button.
            if state.is_scanning() {
                if ui
                    .button("Stop")
                    .danger()
                    .small()
                    .icon(IconName::Stop)
                    .clicked()
                {
                    state.cancel_scan();
                }
            } else if ui
                .button("Scan")
                .primary()
                .small()
                .icon(IconName::Play)
                .clicked()
            {
                trigger_scan = Some(PathBuf::from(&state.selected_target));
            }

            ui.vertical_separator();

            // Compact search input.
            let search = ui
                .text_input(&mut state.search_query)
                .placeholder("Search files…")
                .icon(IconName::Search)
                .clearable()
                .small()
                .w(210)
                .response();
            if search.changed() {
                state.update_search();
            }

            ui.spacer();

            // Subtle engine + elapsed time badge when a scan result exists.
            if let Some(tree) = &state.tree {
                let engine_tone = match tree.engine {
                    ScanEngine::NtfsMft => Tone::Accent,
                    ScanEngine::ParallelWalk => Tone::Neutral,
                };
                ui.badge(tree.engine.label()).tone(engine_tone);
                let secs = tree.elapsed_ms as f64 / 1000.0;
                ui.text(format_args!("{secs:.2}s"))
                    .text_sm()
                    .muted()
                    .tabular_nums(true);
            }

            // Subtle non-elevated hint on Windows.
            if cfg!(windows) && !state.elevated {
                let hint = ui
                    .row()
                    .gap(4)
                    .px(6)
                    .py(2)
                    .rounded_sm()
                    .bg_muted()
                    .children_with_response(|ui| {
                        ui.icon(IconName::Shield)
                            .size(12)
                            .text_color(theme.muted_foreground);
                        ui.text("Admin for MFT").text_sm().muted();
                    })
                    .1;
                ui.tooltip(
                    &hint,
                    "Run as Administrator to unlock instant NTFS MFT scanning",
                );
            }

            // Appearance toggle button (Auto / Light / Dark).
            let icon = match state.appearance {
                cpui::Appearance::System => IconName::Monitor,
                cpui::Appearance::Light => IconName::Sun,
                cpui::Appearance::Dark => IconName::Moon,
            };
            let btn = ui
                .button(state.appearance_label())
                .ghost()
                .small()
                .icon(icon)
                .response();
            ui.tooltip(&btn, "Cycle theme: System / Light / Dark");
            if btn.clicked() {
                let next = state.cycle_appearance();
                ui.set_appearance(next);
            }
        });

    if let Some(path) = trigger_scan {
        let waker = ui.waker();
        state.start_scan(path, waker);
    }

    ui.separator();
}

pub fn show_progress_strip(ui: &mut Ui<'_>, state: &AppState) {
    let theme = ui.theme();

    ui.row()
        .w_fill()
        .h(26)
        .px(12)
        .gap(10)
        .bg(theme.background)
        .children(|ui| match &state.scan_status {
            ScanStatus::Scanning {
                progress,
                started_at,
                target,
                ..
            } => {
                ui.spinner();
                let elapsed = started_at.elapsed().as_secs_f32();
                if let Some(p) = progress {
                    ui.text(format_args!(
                        "{}  {} files · {} folders · {}  ({elapsed:.1}s)",
                        p.phase.label(),
                        format_count(p.files_scanned),
                        format_count(p.dirs_scanned),
                        format_bytes(p.bytes_scanned),
                    ))
                    .text_sm()
                    .muted()
                    .tabular_nums(true);
                } else {
                    ui.text(format_args!(
                        "Scanning {}…  ({elapsed:.1}s)",
                        target.display()
                    ))
                    .text_sm()
                    .muted()
                    .truncate()
                    .tabular_nums(true);
                }
                ui.spacer();
                ui.progress(None).w(140);
            }
            ScanStatus::Error(err) => {
                ui.text(format_args!("Scan error: {err}"))
                    .text_sm()
                    .text_color(theme.danger)
                    .truncate()
                    .w_fill();
            }
            ScanStatus::Idle => {
                // Capacity or scanned summary bar.
                let fraction = if let Some(vol) = state.selected_volume() {
                    if vol.total_bytes > 0 {
                        (vol.used_bytes as f32 / vol.total_bytes as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                } else if state.tree.is_some() {
                    1.0
                } else {
                    0.0
                };

                // Thin 4px sleek bar.
                ui.canvas(Sizing::FILL, 4)
                    .pointer_events_none()
                    .paint(|p| {
                        let (w, h) = p.size();
                        let t = *p.theme();
                        p.rounded(Rect::new(0.0, 0.0, w, h), 2.0, t.muted);
                        if fraction > 0.0 {
                            let fill_w = (w * fraction).max(3.0).min(w);
                            let bar_color = if fraction > 0.9 {
                                t.danger
                            } else if fraction > 0.75 {
                                t.warning
                            } else {
                                t.accent
                            };
                            p.rounded(Rect::new(0.0, 0.0, fill_w, h), 2.0, bar_color);
                        }
                    });

                // Minimal right-aligned summary.
                if let Some(tree) = &state.tree {
                    let root = tree.node(tree.root);
                    ui.text(format_args!(
                        "Scanned {} · {} files · {} folders",
                        format_bytes(root.allocated_size),
                        format_count(u64::from(root.file_count)),
                        format_count(u64::from(root.dir_count)),
                    ))
                    .text_sm()
                    .muted()
                    .tabular_nums(true);
                } else if let Some(vol) = state.selected_volume() {
                    if vol.total_bytes > 0 {
                        ui.text(format_args!(
                            "{} used · {} free of {}",
                            format_bytes(vol.used_bytes),
                            format_bytes(vol.free_bytes),
                            format_bytes(vol.total_bytes),
                        ))
                        .text_sm()
                        .muted()
                        .tabular_nums(true);
                    }
                } else {
                    ui.text("Select a drive or folder to scan").text_sm().muted();
                }
            }
        });

    ui.separator();
}
