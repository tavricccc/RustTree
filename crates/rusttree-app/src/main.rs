mod state;
mod toolbar;
mod tree_view;
mod treemap_view;

use cpui::{App, Appearance, BaseColor, Color, Options, Theme, Ui};
use rusttree_core::{format_bytes, format_count};

use state::AppState;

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

        // Poll background scan progress/completion.
        // Only request continuous repaints while actively scanning (0% idle CPU).
        if self.state.poll_scan() {
            ui.request_repaint();
        }

        ui.column().fill().children(|ui| {
            // 1. Compact Top Toolbar (~44px).
            toolbar::show_toolbar(ui, &mut self.state);

            // 2. Sleek Capacity / Progress Strip (~26px).
            toolbar::show_progress_strip(ui, &self.state);

            // 3. Resizable Vertical Split: Upper Data View (~58%) / Lower Treemap (~42%).
            let mut treemap_h = self.state.treemap_height;
            ui.resizable(&mut treemap_h)
                .vertical()
                .size_second()
                .min(120)
                .min_rest(180)
                .first(|ui| {
                    tree_view::show_upper_panel(ui, &mut self.state);
                })
                .second(|ui| {
                    treemap_view::show_treemap_panel(ui, &mut self.state);
                });
            self.state.treemap_height = treemap_h;

            // 4. Minimal Bottom Status Bar (~26px).
            ui.separator();
            show_status_bar(ui, &mut self.state);
        });
    }
}

fn show_status_bar(ui: &mut Ui<'_>, state: &mut AppState) {
    let theme = ui.theme();
    let notice = state.active_notice().map(str::to_string);

    ui.row()
        .w_fill()
        .h(26)
        .px(12)
        .gap(10)
        .bg(theme.surface)
        .children(|ui| {
            // Left: brief notice, or hovered treemap item, or selected row full path + size.
            if let Some(msg) = notice {
                ui.text(msg)
                    .text_sm()
                    .text_color(theme.accent)
                    .truncate()
                    .w_fill();
            } else if let Some(tree) = &state.tree {
                let focus_id = state.hovered_treemap_node.or(state.selected_node);
                if let Some(id) = focus_id
                    && id.index() < tree.node_count()
                {
                    let node = tree.node(id);
                    ui.text(tree.full_path(id))
                        .text_sm()
                        .muted()
                        .truncate()
                        .w_fill();
                    ui.text(format_bytes(node.allocated_size))
                        .text_sm()
                        .font_medium()
                        .tabular_nums(true);
                } else {
                    ui.text(tree.root_path.to_string_lossy())
                        .text_sm()
                        .muted()
                        .truncate()
                        .w_fill();
                }
            } else {
                ui.text("Idle").text_sm().muted().w_fill();
            }

            // Right: total nodes count & engine badge.
            if let Some(tree) = &state.tree {
                ui.vertical_separator();
                ui.text(format_args!(
                    "{} items",
                    format_count(tree.node_count() as u64)
                ))
                .text_sm()
                .muted()
                .tabular_nums(true);
                ui.text(tree.engine.label()).text_sm().muted();
            }
        });
}

fn main() -> Result<(), cpui::Error> {
    let light = Theme::light()
        .with_base_color(BaseColor::Zinc)
        .with_accent(Color::hex(0x2563eb))
        .compact();
    let dark = Theme::dark()
        .with_base_color(BaseColor::Zinc)
        .with_accent(Color::hex(0x3b82f6))
        .compact();

    let options = Options::new("RustTree")
        .size(1240, 820)
        .min_size(860, 560)
        .centered()
        .appearance(Appearance::System)
        .themes(light, dark);

    cpui::run(options, RustTreeApp::new())
}
