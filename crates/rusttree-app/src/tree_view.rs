use std::path::PathBuf;

use cpui::{
    Align, Color, CursorIcon, FileDialog, IconName, LineCap, LineJoin, Motion, Path, Rect, Sizing,
    StrokeStyle, Ui,
};
use rusttree_core::{
    NodeId, SortColumn, SortOrder, format_bytes, format_count, format_timestamp,
};

use crate::i18n::Lang;
use crate::state::{AppState, AppTab, open_in_explorer, rgb_to_color};

const ROW_HEIGHT: f32 = 30.0;
const CONTENT_PX: f32 = 16.0;
const COL_PCT_W: f32 = 100.0;
const COL_ALLOC_W: f32 = 96.0;
const COL_SIZE_W: f32 = 96.0;
const COL_FILES_W: f32 = 80.0;
const COL_MOD_W: f32 = 96.0;

pub fn show_upper_panel(ui: &mut Ui<'_>, state: &mut AppState) {
    let theme = ui.theme();
    let lang = state.lang;
    let tr = lang.tr();

    // Deferred actions to avoid borrow conflicts while reading `state.tree`.
    let mut toggle_node: Option<NodeId> = None;
    let mut select_node: Option<NodeId> = None;
    let mut zoom_node: Option<NodeId> = None;
    let mut open_explorer_path: Option<String> = None;
    let mut copy_path: Option<String> = None;
    let mut sort_clicked: Option<SortColumn> = None;
    let mut trigger_scan: Option<PathBuf> = None;
    let mut clear_search = false;
    let mut toggle_highlight_ext: Option<u16> = None;
    let mut clear_highlight_ext = false;

    ui.column().fill().bg(theme.background).children(|ui| {
        // Empty / scanning state when no tree is loaded yet.
        if state.tree.is_none() {
            if state.is_scanning() {
                ui.column()
                    .fill()
                    .justify_center()
                    .items_center()
                    .gap(10)
                    .children(|ui| {
                        ui.spinner();
                        ui.text(tr.scanning_title).font_medium();
                        ui.text(tr.scanning_desc).text_sm().muted();
                    });
            } else {
                ui.empty(tr.empty_title)
                    .icon(IconName::HardDrive)
                    .description(tr.empty_desc)
                    .children(|ui| {
                        if ui
                            .button(lang.format_scan_target(&state.selected_target))
                            .primary()
                            .icon(IconName::Play)
                            .clicked()
                        {
                            trigger_scan = Some(PathBuf::from(&state.selected_target));
                        }
                        if ui
                            .button(tr.choose_folder)
                            .outline()
                            .icon(IconName::Folder)
                            .clicked()
                        {
                            ui.show_file_dialog(
                                "pick_folder",
                                FileDialog::open_folder().title(tr.select_folder_dialog),
                            );
                        }
                    });
            }
            return;
        }

        // Quiet 32px breadcrumb + inline summary + selection actions strip.
        if let Some(tree) = &state.tree {
            ui.row()
                .w_fill()
                .h(32)
                .px(CONTENT_PX)
                .gap(10)
                .bg(theme.background)
                .children(|ui| {
                    if state.is_searching() {
                        let count_str = format_count(state.search_results.len() as u64);
                        ui.text(lang.format_search_matches(&count_str))
                            .text_sm()
                            .font_medium()
                            .text_color(theme.accent);
                        if ui
                            .button(tr.action_clear)
                            .ghost()
                            .small()
                            .icon(IconName::Close)
                            .clicked()
                        {
                            clear_search = true;
                        }
                    } else {
                        let current_root = state.treemap_root.unwrap_or(tree.root);
                        let ancestors = tree.ancestors(current_root);
                        let last = ancestors.len().saturating_sub(1);

                        ui.breadcrumb().children(|bc| {
                            for (i, &anc_id) in ancestors.iter().enumerate() {
                                let label = display_node_name(tree, anc_id, lang);
                                if i == last {
                                    bc.current(label);
                                } else if bc.item(label).clicked() {
                                    zoom_node = Some(anc_id);
                                }
                            }
                        });
                    }

                    ui.spacer();

                    // Quiet inline scan summary.
                    let root = tree.node(tree.root);
                    let secs = tree.elapsed_ms as f64 / 1000.0;
                    ui.text(lang.format_scanned_summary(
                        &format_bytes(root.allocated_size),
                        &format_count(u64::from(root.file_count)),
                        secs,
                    ))
                    .text_sm()
                    .muted()
                    .tabular_nums(true);

                    // Subtle selection actions on the right.
                    if let Some(sel_id) = state.selected_node
                        && sel_id.index() < tree.node_count()
                    {
                        ui.vertical_separator();
                        let sel_node = tree.node(sel_id);
                        if sel_node.is_dir && state.treemap_root != Some(sel_id) {
                            let btn = ui
                                .button(tr.action_zoom)
                                .ghost()
                                .small()
                                .icon(IconName::ZoomIn)
                                .response();
                            ui.tooltip(&btn, tr.action_zoom_tip);
                            if btn.clicked() {
                                zoom_node = Some(sel_id);
                            }
                        }

                        let exp_btn = ui
                            .button(tr.action_open)
                            .ghost()
                            .small()
                            .icon(IconName::ExternalLink)
                            .response();
                        ui.tooltip(&exp_btn, tr.action_open_tip);
                        if exp_btn.clicked() {
                            open_explorer_path = Some(tree.full_path(sel_id));
                        }

                        let copy_btn = ui
                            .button(tr.action_copy)
                            .ghost()
                            .small()
                            .icon(IconName::Copy)
                            .response();
                        ui.tooltip(&copy_btn, tr.action_copy_tip);
                        if copy_btn.clicked() {
                            copy_path = Some(tree.full_path(sel_id));
                        }
                    }
                });

            hairline(ui, theme.border.alpha(0.45));
        }

        if state.is_searching() {
            show_search_view(
                ui,
                state,
                &mut select_node,
                &mut zoom_node,
                &mut open_explorer_path,
                &mut copy_path,
            );
        } else {
            match state.active_tab {
                AppTab::Tree => {
                    let mut ext_w = state.ext_panel_width;
                    ui.resizable(&mut ext_w)
                        .size_second()
                        .min(200)
                        .min_rest(420)
                        .first(|ui| {
                            ui.column().fill().children(|ui| {
                                show_tree_table(
                                    ui,
                                    state,
                                    &mut sort_clicked,
                                    &mut toggle_node,
                                    &mut select_node,
                                    &mut zoom_node,
                                    &mut open_explorer_path,
                                    &mut copy_path,
                                );
                            });
                        })
                        .second(|ui| {
                            show_extensions_sidebar(
                                ui,
                                state,
                                &mut toggle_highlight_ext,
                                &mut clear_highlight_ext,
                            );
                        });
                    state.ext_panel_width = ext_w;
                }
                AppTab::FileTypes => show_file_types_view(ui, state, &mut toggle_highlight_ext),
                AppTab::Largest => show_largest_view(
                    ui,
                    state,
                    &mut select_node,
                    &mut open_explorer_path,
                    &mut copy_path,
                ),
            }
        }
    });

    // Apply deferred mutations.
    if clear_search {
        state.search_query.clear();
        state.update_search();
    }
    if let Some(col) = sort_clicked {
        state.set_sort(col);
    }
    if let Some(id) = select_node {
        state.selected_node = Some(id);
    }
    if let Some(id) = toggle_node {
        state.toggle_expand(id);
    }
    if let Some(id) = zoom_node {
        state.zoom_treemap(id);
    }
    if let Some(path) = open_explorer_path {
        open_in_explorer(&path);
    }
    if let Some(path) = copy_path {
        ui.copy_text(&path);
        state.set_notice(state.lang.tr().notice_copied);
    }
    if clear_highlight_ext {
        state.highlighted_ext = None;
    }
    if let Some(ext_id) = toggle_highlight_ext {
        state.toggle_highlighted_ext(ext_id);
    }
    if let Some(path) = trigger_scan {
        let waker = ui.waker();
        state.start_scan(path, waker);
    }
}

#[allow(clippy::too_many_arguments)]
fn show_tree_table(
    ui: &mut Ui<'_>,
    state: &AppState,
    sort_clicked: &mut Option<SortColumn>,
    toggle_node: &mut Option<NodeId>,
    select_node: &mut Option<NodeId>,
    zoom_node: &mut Option<NodeId>,
    open_explorer_path: &mut Option<String>,
    copy_path: &mut Option<String>,
) {
    let Some(tree) = &state.tree else {
        return;
    };
    let theme = ui.theme();
    let lang = state.lang;
    let tr = lang.tr();
    let root_alloc = tree.node(tree.root).allocated_size.max(1);
    let sel_bg = selection_tint(&theme);
    let hover_bg = theme.muted.alpha(0.55);
    let row_border = theme.border.alpha(0.35);

    // Clean column header row (no heavy grey slab).
    ui.row()
        .w_fill()
        .h(28)
        .px(CONTENT_PX)
        .gap(10)
        .bg(theme.background)
        .children(|ui| {
            header_cell(
                ui,
                tr.col_name,
                SortColumn::Name,
                state.sort_col,
                state.sort_order,
                Sizing::FILL,
                Align::Start,
                sort_clicked,
            );
            header_cell(
                ui,
                tr.col_pct,
                SortColumn::AllocatedSize,
                state.sort_col,
                state.sort_order,
                Sizing::Fixed(COL_PCT_W),
                Align::End,
                sort_clicked,
            );
            header_cell(
                ui,
                tr.col_allocated,
                SortColumn::AllocatedSize,
                state.sort_col,
                state.sort_order,
                Sizing::Fixed(COL_ALLOC_W),
                Align::End,
                sort_clicked,
            );
            header_cell(
                ui,
                tr.col_size,
                SortColumn::LogicalSize,
                state.sort_col,
                state.sort_order,
                Sizing::Fixed(COL_SIZE_W),
                Align::End,
                sort_clicked,
            );
            header_cell(
                ui,
                tr.col_files,
                SortColumn::FileCount,
                state.sort_col,
                state.sort_order,
                Sizing::Fixed(COL_FILES_W),
                Align::End,
                sort_clicked,
            );
            header_cell(
                ui,
                tr.col_modified,
                SortColumn::Modified,
                state.sort_col,
                state.sort_order,
                Sizing::Fixed(COL_MOD_W),
                Align::End,
                sort_clicked,
            );
        });

    hairline(ui, theme.border.alpha(0.55));

    // Virtualized tree rows — clean flat background, subtle hairline bottom borders, no zebra stripes.
    let count = state.visible_rows.len();
    ui.list(count).row_height(ROW_HEIGHT).fill().show(|ui, idx| {
        let row = state.visible_rows[idx];
        let node = tree.node(row.node_id);
        let is_selected = state.selected_node == Some(row.node_id);
        let is_treemap_root = state.treemap_root == Some(row.node_id) && row.node_id != tree.root;
        let pct = (node.allocated_size as f64 / root_alloc as f64).clamp(0.0, 1.0);
        let dot_color = rgb_to_color(tree.color_for_node(row.node_id));
        let row_bg = if is_selected { sel_bg } else { theme.background };
        let anim_prog = state.row_anim_progress(row.node_id);
        let row_opacity = anim_prog.unwrap_or(1.0);
        let anim_slide = anim_prog.map_or(0.0, |p| (1.0 - p) * 8.0);

        let mut chevron_clicked = false;
        let (_, resp) = ui
            .column()
            .w_fill()
            .h(ROW_HEIGHT)
            .bg(row_bg)
            .opacity(row_opacity)
            .hover(|s| if is_selected { s } else { s.bg(hover_bg) })
            .children_with_response(|ui| {
                ui.row()
                    .w_fill()
                    .h(ROW_HEIGHT - 1.0)
                    .px(CONTENT_PX)
                    .gap(10)
                    .children(|ui| {
                        // Indented name column.
                        ui.row().w_fill().gap(6).children(|ui| {
                            let indent = f32::from(row.depth) * 16.0 + anim_slide;
                            if indent > 0.0 {
                                ui.row().w(indent).h(1);
                            }

                            if row.has_children {
                                let is_visually_expanded =
                                    row.is_expanded && !state.is_closing(row.node_id);
                                let chev_t = ui.animate_with(
                                    ("chev", row.node_id.0),
                                    if is_visually_expanded { 1.0 } else { 0.0 },
                                    Motion::new(0.16).ease_out(),
                                );
                                let chev_color = theme.muted_foreground;
                                let (_, chev_resp) = ui
                                    .row()
                                    .w(18)
                                    .h(20)
                                    .justify_center()
                                    .rounded_sm()
                                    .hover(|s| s.bg(theme.muted))
                                    .children_with_response(|ui| {
                                        ui.canvas(16, 16)
                                            .pointer_events_none()
                                            .paint(move |p| {
                                                let angle = chev_t * std::f32::consts::FRAC_PI_2;
                                                let (sin, cos) = angle.sin_cos();
                                                let rot = |x: f32, y: f32| {
                                                    (8.0 + x * cos - y * sin, 8.0 + x * sin + y * cos)
                                                };
                                                let p0 = rot(-2.0, -3.5);
                                                let p1 = rot(2.0, 0.0);
                                                let p2 = rot(-2.0, 3.5);
                                                let mut path = Path::new();
                                                path.move_to(p0.0, p0.1)
                                                    .line_to(p1.0, p1.1)
                                                    .line_to(p2.0, p2.1);
                                                let style = StrokeStyle::new(1.5)
                                                    .cap(LineCap::Round)
                                                    .join(LineJoin::Round);
                                                p.stroke_path(&path, style, chev_color);
                                            });
                                    });
                                if chev_resp.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if chev_resp.clicked() {
                                    chevron_clicked = true;
                                }
                            } else {
                                ui.row().w(18).h(1);
                            }

                            color_dot(ui, dot_color);

                            let name = display_node_name(tree, row.node_id, lang);
                            let text = ui.text(name).text_sm().truncate().w_fill();
                            if row.is_dir {
                                text.font_medium();
                            } else {
                                text.text_color(theme.foreground.alpha(0.90));
                            }

                            if is_treemap_root {
                                ui.badge(tr.zoomed_badge).primary();
                            }
                        });

                        // Proportional percentage pill bar + tabular value.
                        pct_bar_cell(ui, pct as f32, dot_color, COL_PCT_W);

                        // Allocated size.
                        ui.text(format_bytes(node.allocated_size))
                            .text_sm()
                            .tabular_nums(true)
                            .text_align(Align::End)
                            .w(COL_ALLOC_W);

                        // Logical size.
                        ui.text(format_bytes(node.logical_size))
                            .text_sm()
                            .muted()
                            .tabular_nums(true)
                            .text_align(Align::End)
                            .w(COL_SIZE_W);

                        // File count.
                        let files_text = if row.is_dir {
                            format_count(u64::from(node.file_count))
                        } else {
                            "—".to_string()
                        };
                        ui.text(files_text)
                            .text_sm()
                            .muted()
                            .tabular_nums(true)
                            .text_align(Align::End)
                            .w(COL_FILES_W);

                        // Modified timestamp.
                        ui.text(format_timestamp(node.modified_ts))
                            .text_sm()
                            .muted()
                            .tabular_nums(true)
                            .text_align(Align::End)
                            .w(COL_MOD_W);
                    });

                hairline(ui, row_border);
            });

        if chevron_clicked {
            *toggle_node = Some(row.node_id);
            *select_node = Some(row.node_id);
        } else if resp.double_clicked() {
            *select_node = Some(row.node_id);
            if row.has_children {
                *toggle_node = Some(row.node_id);
            } else if row.is_dir {
                *zoom_node = Some(row.node_id);
            }
        } else if resp.clicked() || resp.secondary_clicked() {
            *select_node = Some(row.node_id);
        }

        // Right-click context menu.
        ui.context_menu(&resp).children(|ui| {
            if row.is_dir && ui.menu_item(tr.menu_zoom).icon(IconName::ZoomIn).clicked() {
                *zoom_node = Some(row.node_id);
            }
            if row.has_children {
                let label = if row.is_expanded {
                    tr.menu_collapse
                } else {
                    tr.menu_expand
                };
                if ui.menu_item(label).clicked() {
                    *toggle_node = Some(row.node_id);
                }
            }
            if ui
                .menu_item(tr.menu_open_explorer)
                .icon(IconName::ExternalLink)
                .clicked()
            {
                *open_explorer_path = Some(tree.full_path(row.node_id));
            }
            if ui
                .menu_item(tr.menu_copy_path)
                .icon(IconName::Copy)
                .clicked()
            {
                *copy_path = Some(tree.full_path(row.node_id));
            }
        });
    });
}

fn show_extensions_sidebar(
    ui: &mut Ui<'_>,
    state: &AppState,
    toggle_highlight_ext: &mut Option<u16>,
    clear_highlight_ext: &mut bool,
) {
    let Some(tree) = &state.tree else {
        return;
    };
    let theme = ui.theme();
    let tr = state.lang.tr();
    let stats = tree.extension_stats();
    let total_alloc = tree.node(tree.root).allocated_size.max(1);
    let sel_bg = selection_tint(&theme);
    let hover_bg = theme.muted.alpha(0.55);
    let row_border = theme.border.alpha(0.35);

    ui.column().fill().bg(theme.background).children(|ui| {
        // Compact 28px header aligned with the tree table header.
        ui.row()
            .w_fill()
            .h(28)
            .px(12)
            .gap(8)
            .bg(theme.background)
            .children(|ui| {
                ui.text(tr.ext_sidebar_title)
                    .text_sm()
                    .font_medium()
                    .muted();
                ui.spacer();
                if state.highlighted_ext.is_some()
                    && ui
                        .button(tr.action_clear)
                        .ghost()
                        .small()
                        .clicked()
                {
                    *clear_highlight_ext = true;
                }
            });

        hairline(ui, theme.border.alpha(0.55));

        if stats.is_empty() {
            ui.column()
                .fill()
                .justify_center()
                .items_center()
                .children(|ui| {
                    ui.text(tr.ext_sidebar_empty).text_sm().muted();
                });
            return;
        }

        ui.list(stats.len())
            .row_height(28.0)
            .fill()
            .show(|ui, idx| {
                let ext = &stats[idx];
                let ext_id = idx as u16;
                let is_active = state.highlighted_ext == Some(ext_id);
                let color = rgb_to_color(ext.color_rgb);
                let pct = (ext.allocated_size as f64 / total_alloc as f64).clamp(0.0, 1.0) * 100.0;
                let row_bg = if is_active { sel_bg } else { theme.background };

                let (_, resp) = ui
                    .column()
                    .w_fill()
                    .h(28)
                    .bg(row_bg)
                    .hover(|s| if is_active { s } else { s.bg(hover_bg) })
                    .children_with_response(|ui| {
                        ui.row()
                            .w_fill()
                            .h(27)
                            .px(10)
                            .gap(8)
                            .children(|ui| {
                                // Crisp 4px vertical vivid color bar.
                                ui.canvas(4, 18)
                                    .pointer_events_none()
                                    .paint(move |p| {
                                        p.rounded(Rect::new(0.0, 0.0, 4.0, 18.0), 2.0, color);
                                    });

                                let label = format_ext_label(&ext.ext, tr);
                                ui.text(label)
                                    .text_sm()
                                    .font_medium()
                                    .mono()
                                    .truncate()
                                    .w_fill();

                                ui.text(format_args!("{pct:.1}%"))
                                    .text_sm()
                                    .muted()
                                    .tabular_nums(true)
                                    .text_align(Align::End)
                                    .w(44);

                                ui.text(format_bytes(ext.allocated_size))
                                    .text_sm()
                                    .tabular_nums(true)
                                    .text_align(Align::End)
                                    .w(68);
                            });
                        hairline(ui, row_border);
                    });

                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    *toggle_highlight_ext = Some(ext_id);
                }
            });
    });
}

fn show_file_types_view(
    ui: &mut Ui<'_>,
    state: &AppState,
    toggle_highlight_ext: &mut Option<u16>,
) {
    let Some(tree) = &state.tree else {
        return;
    };
    let theme = ui.theme();
    let tr = state.lang.tr();
    let stats = tree.extension_stats();
    let total_alloc = tree.node(tree.root).allocated_size.max(1);
    let sel_bg = selection_tint(&theme);
    let hover_bg = theme.muted.alpha(0.55);
    let row_border = theme.border.alpha(0.35);

    ui.row()
        .w_fill()
        .h(28)
        .px(CONTENT_PX)
        .gap(12)
        .bg(theme.background)
        .children(|ui| {
            ui.text(tr.col_extension)
                .text_sm()
                .font_medium()
                .muted()
                .w(140);
            ui.text(tr.col_share)
                .text_sm()
                .font_medium()
                .muted()
                .w_fill();
            ui.text(tr.col_allocated)
                .text_sm()
                .font_medium()
                .muted()
                .text_align(Align::End)
                .w(100);
            ui.text(tr.col_pct)
                .text_sm()
                .font_medium()
                .muted()
                .text_align(Align::End)
                .w(68);
            ui.text(tr.col_files)
                .text_sm()
                .font_medium()
                .muted()
                .text_align(Align::End)
                .w(90);
        });

    hairline(ui, theme.border.alpha(0.55));

    if stats.is_empty() {
        ui.empty(tr.no_file_types).icon(IconName::File);
        return;
    }

    ui.list(stats.len())
        .row_height(ROW_HEIGHT)
        .fill()
        .show(|ui, idx| {
            let ext = &stats[idx];
            let ext_id = idx as u16;
            let is_active = state.highlighted_ext == Some(ext_id);
            let color = rgb_to_color(ext.color_rgb);
            let pct = (ext.allocated_size as f64 / total_alloc as f64).clamp(0.0, 1.0);
            let row_bg = if is_active { sel_bg } else { theme.background };

            let (_, resp) = ui
                .column()
                .w_fill()
                .h(ROW_HEIGHT)
                .bg(row_bg)
                .hover(|s| if is_active { s } else { s.bg(hover_bg) })
                .children_with_response(|ui| {
                    ui.row()
                        .w_fill()
                        .h(ROW_HEIGHT - 1.0)
                        .px(CONTENT_PX)
                        .gap(12)
                        .children(|ui| {
                            ui.row().w(140).gap(8).children(|ui| {
                                color_dot(ui, color);
                                let label = format_ext_label(&ext.ext, tr);
                                ui.text(label).text_sm().font_medium().mono().truncate();
                            });

                            ui.canvas(Sizing::FILL, 5)
                                .pointer_events_none()
                                .paint(|p| {
                                    let (w, h) = p.size();
                                    p.rounded(
                                        Rect::new(0.0, 0.0, w, h),
                                        2.5,
                                        p.theme().muted,
                                    );
                                    let fw =
                                        (w * pct as f32).max(if pct > 0.0 { 2.0 } else { 0.0 });
                                    if fw > 0.0 {
                                        p.rounded(
                                            Rect::new(0.0, 0.0, fw.min(w), h),
                                            2.5,
                                            color,
                                        );
                                    }
                                });

                            ui.text(format_bytes(ext.allocated_size))
                                .text_sm()
                                .tabular_nums(true)
                                .text_align(Align::End)
                                .w(100);

                            ui.text(format_args!("{:.1}%", pct * 100.0))
                                .text_sm()
                                .muted()
                                .tabular_nums(true)
                                .text_align(Align::End)
                                .w(68);

                            ui.text(format_count(ext.file_count))
                                .text_sm()
                                .muted()
                                .tabular_nums(true)
                                .text_align(Align::End)
                                .w(90);
                        });
                    hairline(ui, row_border);
                });

            if resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if resp.clicked() {
                *toggle_highlight_ext = Some(ext_id);
            }
        });
}

fn show_largest_view(
    ui: &mut Ui<'_>,
    state: &AppState,
    select_node: &mut Option<NodeId>,
    open_explorer_path: &mut Option<String>,
    copy_path: &mut Option<String>,
) {
    let Some(tree) = &state.tree else {
        return;
    };
    let theme = ui.theme();
    let tr = state.lang.tr();
    let sel_bg = selection_tint(&theme);
    let hover_bg = theme.muted.alpha(0.55);
    let row_border = theme.border.alpha(0.35);

    ui.row()
        .w_fill()
        .h(28)
        .px(CONTENT_PX)
        .gap(12)
        .bg(theme.background)
        .children(|ui| {
            ui.text("#")
                .text_sm()
                .font_medium()
                .muted()
                .text_align(Align::End)
                .w(36);
            ui.text(tr.col_name)
                .text_sm()
                .font_medium()
                .muted()
                .w(240);
            ui.text(tr.col_allocated)
                .text_sm()
                .font_medium()
                .muted()
                .text_align(Align::End)
                .w(96);
            ui.text(tr.col_path)
                .text_sm()
                .font_medium()
                .muted()
                .w_fill();
        });

    hairline(ui, theme.border.alpha(0.55));

    if state.largest_cache.is_empty() {
        ui.empty(tr.no_files_found).icon(IconName::File);
        return;
    }

    ui.list(state.largest_cache.len())
        .row_height(ROW_HEIGHT)
        .fill()
        .show(|ui, idx| {
            let id = state.largest_cache[idx];
            let node = tree.node(id);
            let is_selected = state.selected_node == Some(id);
            let dot_color = rgb_to_color(tree.color_for_node(id));
            let row_bg = if is_selected { sel_bg } else { theme.background };

            let (_, resp) = ui
                .column()
                .w_fill()
                .h(ROW_HEIGHT)
                .bg(row_bg)
                .hover(|s| if is_selected { s } else { s.bg(hover_bg) })
                .children_with_response(|ui| {
                    ui.row()
                        .w_fill()
                        .h(ROW_HEIGHT - 1.0)
                        .px(CONTENT_PX)
                        .gap(12)
                        .children(|ui| {
                            ui.text(idx + 1)
                                .text_sm()
                                .muted()
                                .tabular_nums(true)
                                .text_align(Align::End)
                                .w(36);

                            ui.row().w(240).gap(8).children(|ui| {
                                color_dot(ui, dot_color);
                                ui.text(tree.name(id))
                                    .text_sm()
                                    .font_medium()
                                    .truncate()
                                    .w_fill();
                            });

                            ui.text(format_bytes(node.allocated_size))
                                .text_sm()
                                .tabular_nums(true)
                                .text_align(Align::End)
                                .w(96);

                            ui.text(tree.full_path(id))
                                .text_sm()
                                .muted()
                                .truncate()
                                .w_fill();
                        });
                    hairline(ui, row_border);
                });

            if resp.clicked() || resp.secondary_clicked() {
                *select_node = Some(id);
            }

            ui.context_menu(&resp).children(|ui| {
                if ui
                    .menu_item(tr.menu_open_explorer)
                    .icon(IconName::ExternalLink)
                    .clicked()
                {
                    *open_explorer_path = Some(tree.full_path(id));
                }
                if ui
                    .menu_item(tr.menu_copy_path)
                    .icon(IconName::Copy)
                    .clicked()
                {
                    *copy_path = Some(tree.full_path(id));
                }
            });
        });
}

fn show_search_view(
    ui: &mut Ui<'_>,
    state: &AppState,
    select_node: &mut Option<NodeId>,
    zoom_node: &mut Option<NodeId>,
    open_explorer_path: &mut Option<String>,
    copy_path: &mut Option<String>,
) {
    let Some(tree) = &state.tree else {
        return;
    };
    let theme = ui.theme();
    let lang = state.lang;
    let tr = lang.tr();
    let sel_bg = selection_tint(&theme);
    let hover_bg = theme.muted.alpha(0.55);
    let row_border = theme.border.alpha(0.35);

    ui.row()
        .w_fill()
        .h(28)
        .px(CONTENT_PX)
        .gap(12)
        .bg(theme.background)
        .children(|ui| {
            ui.text(tr.col_name)
                .text_sm()
                .font_medium()
                .muted()
                .w(240);
            ui.text(tr.col_allocated)
                .text_sm()
                .font_medium()
                .muted()
                .text_align(Align::End)
                .w(96);
            ui.text(tr.col_path)
                .text_sm()
                .font_medium()
                .muted()
                .w_fill();
        });

    hairline(ui, theme.border.alpha(0.55));

    if state.search_results.is_empty() {
        ui.empty(tr.no_matching_files)
            .icon(IconName::Search)
            .description(lang.format_no_matches_desc(state.search_query.trim()));
        return;
    }

    ui.list(state.search_results.len())
        .row_height(ROW_HEIGHT)
        .fill()
        .show(|ui, idx| {
            let id = state.search_results[idx];
            let node = tree.node(id);
            let is_selected = state.selected_node == Some(id);
            let dot_color = rgb_to_color(tree.color_for_node(id));
            let row_bg = if is_selected { sel_bg } else { theme.background };

            let (_, resp) = ui
                .column()
                .w_fill()
                .h(ROW_HEIGHT)
                .bg(row_bg)
                .hover(|s| if is_selected { s } else { s.bg(hover_bg) })
                .children_with_response(|ui| {
                    ui.row()
                        .w_fill()
                        .h(ROW_HEIGHT - 1.0)
                        .px(CONTENT_PX)
                        .gap(12)
                        .children(|ui| {
                            ui.row().w(240).gap(8).children(|ui| {
                                color_dot(ui, dot_color);
                                let t = ui
                                    .text(display_node_name(tree, id, lang))
                                    .text_sm()
                                    .truncate()
                                    .w_fill();
                                if node.is_dir {
                                    t.font_medium();
                                }
                            });

                            ui.text(format_bytes(node.allocated_size))
                                .text_sm()
                                .tabular_nums(true)
                                .text_align(Align::End)
                                .w(96);

                            ui.text(tree.full_path(id))
                                .text_sm()
                                .muted()
                                .truncate()
                                .w_fill();
                        });
                    hairline(ui, row_border);
                });

            if resp.double_clicked() && node.is_dir {
                *zoom_node = Some(id);
            } else if resp.clicked() || resp.secondary_clicked() {
                *select_node = Some(id);
            }

            ui.context_menu(&resp).children(|ui| {
                if node.is_dir && ui.menu_item(tr.menu_zoom).icon(IconName::ZoomIn).clicked() {
                    *zoom_node = Some(id);
                }
                if ui
                    .menu_item(tr.menu_open_explorer)
                    .icon(IconName::ExternalLink)
                    .clicked()
                {
                    *open_explorer_path = Some(tree.full_path(id));
                }
                if ui
                    .menu_item(tr.menu_copy_path)
                    .icon(IconName::Copy)
                    .clicked()
                {
                    *copy_path = Some(tree.full_path(id));
                }
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn header_cell(
    ui: &mut Ui<'_>,
    label: &str,
    col: SortColumn,
    active_col: SortColumn,
    order: SortOrder,
    width: Sizing,
    align: Align,
    sort_clicked: &mut Option<SortColumn>,
) {
    let active = active_col == col;
    let arrow = if active {
        match order {
            SortOrder::Asc => " ▴",
            SortOrder::Desc => " ▾",
        }
    } else {
        ""
    };
    let text = format!("{label}{arrow}");
    let theme = ui.theme();

    let (_, resp) = ui
        .row()
        .w(width)
        .h(24)
        .children_with_response(|ui| {
            let t = ui
                .text(&text)
                .text_sm()
                .font_medium()
                .text_align(align)
                .w_fill();
            if active {
                t.text_color(theme.foreground);
            } else {
                t.muted();
            }
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    if resp.clicked() {
        *sort_clicked = Some(col);
    }
}

fn selection_tint(theme: &cpui::Theme) -> Color {
    if theme.is_dark() {
        theme.accent.alpha(0.18)
    } else {
        theme.accent.alpha(0.10)
    }
}

fn hairline(ui: &mut Ui<'_>, color: Color) {
    ui.row().w_fill().h(1).bg(color);
}

fn color_dot(ui: &mut Ui<'_>, color: Color) {
    ui.canvas(7, 7).pointer_events_none().paint(|p| {
        p.rounded(Rect::new(0.0, 0.0, 7.0, 7.0), 3.5, color);
    });
}

fn pct_bar_cell(ui: &mut Ui<'_>, pct: f32, color: Color, width: f32) {
    ui.row().w(width).gap(8).children(|ui| {
        ui.canvas(44, 5).pointer_events_none().paint(|p| {
            let (w, h) = p.size();
            p.rounded(Rect::new(0.0, 0.0, w, h), 2.5, p.theme().muted);
            let fw = (w * pct).max(if pct > 0.001 { 2.0 } else { 0.0 });
            if fw > 0.0 {
                p.rounded(Rect::new(0.0, 0.0, fw.min(w), h), 2.5, color);
            }
        });
        ui.text(format_args!("{:.1}%", pct * 100.0))
            .text_sm()
            .muted()
            .tabular_nums(true)
            .text_align(Align::End)
            .w_fill();
    });
}

fn format_ext_label(ext: &str, tr: &crate::i18n::Strings) -> String {
    if ext.is_empty() || ext == "(no ext)" {
        tr.no_ext.to_string()
    } else if ext.starts_with('.') || ext.starts_with('(') {
        ext.to_string()
    } else {
        format!(".{ext}")
    }
}

pub fn display_node_name(tree: &rusttree_core::DiskTree, id: NodeId, lang: Lang) -> String {
    let name = tree.name(id);
    if !name.is_empty() {
        return name.to_string();
    }
    if id == tree.root {
        return tree.root_path.to_string_lossy().into_owned();
    }
    lang.tr().unnamed.to_string()
}
