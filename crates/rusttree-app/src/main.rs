#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod i18n;
mod state;
mod toolbar;
mod tree_view;
mod treemap_view;

use cpui::{App, Appearance, BaseColor, Color, IconName, Locale, Options, Theme, Ui};
use rusttree_core::{format_bytes, format_count};

use state::{AppState, ScanStatus};

struct RustTreeApp {
    state: AppState,
}

impl RustTreeApp {
    fn new() -> Self {
        Self {
            state: AppState::new(),
        }
    }
}

impl App for RustTreeApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        // Support dropping a folder directly onto the window to scan it.
        if let Some(dropped) = ui.dropped_files().first().cloned() {
            let target = if dropped.is_dir() {
                dropped
            } else {
                dropped
                    .parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or(dropped)
            };
            let target_str = target.to_string_lossy().into_owned();
            self.state.custom_folder = Some(target.clone());
            self.state.selected_target = target_str;
            let waker = ui.waker();
            self.state.start_scan(target, waker);
        }

        // Poll background scan progress/completion and active expand/collapse transitions.
        // Only request continuous repaints while actively scanning or animating (0% idle CPU).
        let scanning = self.state.poll_scan();
        let animating = self.state.tick_animations();
        if scanning || animating {
            ui.request_repaint();
        }

        ui.column().fill().children(|ui| {
            // 1. Single Unified Header Bar (48px) + integrated 2px progress/capacity line.
            toolbar::show_header(ui, &mut self.state);

            // 2. Resizable Vertical Split: Upper Data View / Lower Treemap Card.
            let mut treemap_h = self.state.treemap_height;
            ui.resizable(&mut treemap_h)
                .vertical()
                .size_second()
                .min(140)
                .min_rest(180)
                .first(|ui| {
                    tree_view::show_upper_panel(ui, &mut self.state);
                })
                .second(|ui| {
                    treemap_view::show_treemap_panel(ui, &mut self.state);
                });
            self.state.treemap_height = treemap_h;

            // 3. Minimal Bottom Status Bar (28px).
            ui.separator();
            show_status_bar(ui, &mut self.state);
        });
    }
}

fn show_status_bar(ui: &mut Ui<'_>, state: &mut AppState) {
    let theme = ui.theme();
    let lang = state.lang;
    let tr = lang.tr();
    let notice = state.active_notice().map(str::to_string);
    let mut toggle_lang = false;

    ui.row()
        .w_fill()
        .h(28)
        .px(16)
        .gap(12)
        .bg(theme.surface)
        .children(|ui| {
            // Left: notice > live scan progress > scan error > hovered/selected path > idle.
            if let Some(msg) = notice {
                ui.text(msg)
                    .text_sm()
                    .text_color(theme.accent)
                    .truncate()
                    .w_fill();
            } else if let ScanStatus::Scanning {
                progress,
                started_at,
                target,
                ..
            } = &state.scan_status
            {
                let elapsed = started_at.elapsed().as_secs_f32();
                let line = if let Some(p) = progress {
                    lang.format_scan_progress(
                        p.phase,
                        &format_count(p.files_scanned),
                        &format_count(p.dirs_scanned),
                        &format_bytes(p.bytes_scanned),
                        elapsed,
                    )
                } else {
                    lang.format_scanning_target(&target.display().to_string(), elapsed)
                };
                ui.text(line)
                    .text_sm()
                    .muted()
                    .tabular_nums(true)
                    .truncate()
                    .w_fill();
            } else if let ScanStatus::Error(err) = &state.scan_status {
                ui.text(lang.format_scan_error(err))
                    .text_sm()
                    .text_color(theme.danger)
                    .truncate()
                    .w_fill();
            } else if let Some(tree) = &state.tree {
                let focus_id = state.hovered_treemap_node.or(state.selected_node);
                if let Some(id) = focus_id
                    && id.index() < tree.node_count()
                {
                    let node = tree.node(id);
                    let root_alloc = tree.node(tree.root).allocated_size.max(1) as f64;
                    let pct = (node.allocated_size as f64 / root_alloc * 100.0).clamp(0.0, 100.0);
                    ui.text(tree.full_path(id))
                        .text_sm()
                        .muted()
                        .truncate();
                    ui.text("·").text_sm().muted();
                    ui.text(format_bytes(node.allocated_size))
                        .text_sm()
                        .font_medium()
                        .tabular_nums(true);
                    ui.text(format_args!("({pct:.1}%)"))
                        .text_sm()
                        .muted()
                        .tabular_nums(true);
                    ui.spacer();
                } else {
                    let root_node = tree.node(tree.root);
                    ui.text(tree.root_path.to_string_lossy())
                        .text_sm()
                        .muted()
                        .truncate();
                    ui.text("·").text_sm().muted();
                    ui.text(format_bytes(root_node.allocated_size))
                        .text_sm()
                        .font_medium()
                        .tabular_nums(true);
                    ui.text("(100.0%)")
                        .text_sm()
                        .muted()
                        .tabular_nums(true);
                    ui.spacer();
                }
            } else {
                ui.text(tr.status_idle).text_sm().muted().w_fill();
            }

            // Right: subtle engine indicator, quiet Windows admin hint, and 繁中 / EN toggle.
            if let Some(tree) = &state.tree {
                ui.text(lang.engine_label(tree.engine))
                    .text_sm()
                    .muted();
            }

            if cfg!(windows) && !state.elevated {
                let elev_btn = ui
                    .button(tr.admin_mft_hint)
                    .ghost()
                    .small()
                    .icon(IconName::Shield)
                    .response();
                ui.tooltip(&elev_btn, tr.admin_mft_tooltip);
                if elev_btn.clicked() && rusttree_core::try_relaunch_elevated() {
                    std::process::exit(0);
                }
            }

            let lang_btn = ui
                .button(lang.switch_label())
                .ghost()
                .small()
                .response();
            ui.tooltip(&lang_btn, lang.switch_tooltip());
            if lang_btn.clicked() {
                toggle_lang = true;
            }
        });

    if toggle_lang {
        let next = state.toggle_lang();
        ui.set_locale(next.cpui_locale());
    }
}

fn main() -> Result<(), cpui::Error> {
    let no_elevate = std::env::args().any(|a| a == "--no-elevate");
    if cfg!(windows)
        && !no_elevate
        && !rusttree_core::is_elevated()
        && rusttree_core::try_relaunch_elevated()
    {
        return Ok(());
    }
    // User declined UAC or elevation failed: continue launching in standard mode.

    let light = Theme::light()
        .with_base_color(BaseColor::Zinc)
        .with_accent(Color::hex(0x2563eb))
        .with_font_size(13.5)
        .with_radius(8.0);
    let dark = Theme::dark()
        .with_base_color(BaseColor::Zinc)
        .with_accent(Color::hex(0x3b82f6))
        .with_font_size(13.5)
        .with_radius(8.0);

    let options = Options::new("RustTree")
        .size(1280, 840)
        .min_size(880, 580)
        .centered()
        .appearance(Appearance::System)
        .locale(Locale::zh_tw())
        .themes(light, dark);

    cpui::run(options, RustTreeApp::new())
}
