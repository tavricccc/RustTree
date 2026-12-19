use std::path::PathBuf;

use cpui::{Align, Color, CursorIcon, FileDialog, IconName, Rect, Sizing, Ui};
use rusttree_core::{
    NodeId, SortColumn, SortOrder, format_bytes, format_count, format_timestamp,
};

use crate::state::{AppState, AppTab, open_in_explorer, rgb_to_color};

const ROW_HEIGHT: f32 = 26.0;
const COL_PCT_W: f32 = 94.0;
const COL_ALLOC_W: f32 = 92.0;
const COL_SIZE_W: f32 = 92.0;
const COL_FILES_W: f32 = 76.0;
const COL_MOD_W: f32 = 90.0;

pub fn show_upper_panel(ui: &mut Ui<'_>, state: &mut AppState) {
    let theme = ui.theme();

    // Deferred actions to avoid borrow conflicts while reading `state.tree`.
    let mut toggle_node: Option<NodeId> = None;
    let mut select_node: Option<NodeId> = None;
    let mut zoom_node: Option<NodeId> = None;
    let mut open_explorer_path: Option<String> = None;
    let mut copy_path: Option<String> = None;
    let mut sort_clicked: Option<SortColumn> = None;
    let mut trigger_scan: Option<PathBuf> = None;

    ui.column().fill().bg(theme.background).children(|ui| {
        // Sub-header bar: segmented tabs + breadcrumb + quick actions for selected item.
        ui.row()
            .w_fill()
            .h(36)
            .px(12)
            .gap(10)
            .bg(theme.surface)
            .children(|ui| {
                ui.segmented(&mut state.active_tab)
                    .small()
                    .aria_label("View mode")
                    .children(|group| {
                        group.item(AppTab::Tree, "Tree");
                        group.item(AppTab::FileTypes, "File Types");
                        group.item(AppTab::Largest, "Largest");
                    });

                if state.is_searching() {
                    ui.badge(format!(
                        "Search · {} matches",
                        format_count(state.search_results.len() as u64)
                    ))
                    .primary();
                    if ui
                        .button("Clear")
                        .ghost()
                        .small()
                        .icon(IconName::Close)
                        .clicked()
                    {
                        state.search_query.clear();
                        state.update_search();
                    }
                } else if let Some(tree) = &state.tree {
                    ui.vertical_separator();
                    let current_root = state.treemap_root.unwrap_or(tree.root);
                    let ancestors = tree.ancestors(current_root);
                    let last = ancestors.len().saturating_sub(1);

                    ui.breadcrumb().children(|bc| {
                        for (i, &anc_id) in ancestors.iter().enumerate() {
                            let label = display_node_name(tree, anc_id);
                            if i == last {
                                bc.current(label);
                            } else if bc.item(label).clicked() {
                                zoom_node = Some(anc_id);
                            }
                        }
                    });
                }

                ui.spacer();

                // Quick subtle actions for the selected item.
                if let (Some(tree), Some(sel_id)) = (&state.tree, state.selected_node)
                    && sel_id.index() < tree.node_count()
                {
                    let sel_node = tree.node(sel_id);
                    if sel_node.is_dir && state.treemap_root != Some(sel_id) {
                        let btn = ui
                            .button("Zoom")
                            .ghost()
                            .small()
                            .icon(IconName::ZoomIn)
                            .response();
                        ui.tooltip(&btn, "Zoom Treemap into selected folder");
                        if btn.clicked() {
                            zoom_node = Some(sel_id);
                        }
                    }

                    let exp_btn = ui
                        .button("Explorer")
                        .ghost()
                        .small()
                        .icon(IconName::ExternalLink)
                        .response();
                    ui.tooltip(&exp_btn, "Reveal in File Explorer");
                    if exp_btn.clicked() {
                        open_explorer_path = Some(tree.full_path(sel_id));
                    }

                    let copy_btn = ui
                        .button("Copy")
                        .ghost()
                        .small()
                        .icon(IconName::Copy)
                        .response();
                    ui.tooltip(&copy_btn, "Copy full path to clipboard");
                    if copy_btn.clicked() {
                        copy_path = Some(tree.full_path(sel_id));
                    }
                }
            });

        ui.separator();

        // Main data area.
        if state.tree.is_none() {
            if state.is_scanning() {
                ui.column()
                    .fill()
                    .justify_center()
                    .items_center()
                    .gap(10)
                    .children(|ui| {
                        ui.spinner();
                        ui.text("Scanning disk…").font_medium();
                        ui.text("Building directory hierarchy and aggregating sizes.")
                            .text_sm()
                            .muted();
                    });
            } else {
                ui.empty("Ready to analyze disk space")
                    .icon(IconName::HardDrive)
                    .description(
                        "Pick a drive or folder from the toolbar, or drop a folder onto this window.",
                    )
                    .children(|ui| {
                        if ui
                            .button(format!("Scan {}", state.selected_target))
                            .primary()
                            .icon(IconName::Play)
                            .clicked()
                        {
                            trigger_scan = Some(PathBuf::from(&state.selected_target));
                        }
                        if ui
                            .button("Choose Folder…")
                            .outline()
                            .icon(IconName::Folder)
                            .clicked()
                        {
                            ui.show_file_dialog(
                                "pick_folder",
                                FileDialog::open_folder().title("Select folder to scan"),
                            );
                        }
                    });
            }
            return;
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
                AppTab::Tree => show_tree_table(
                    ui,
                    state,
                    &mut sort_clicked,
                    &mut toggle_node,
                    &mut select_node,
                    &mut zoom_node,
                    &mut open_explorer_path,
                    &mut copy_path,
                ),
                AppTab::FileTypes => show_file_types_view(ui, state),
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
        state.set_notice("Copied path to clipboard");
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
    let root_alloc = tree.node(tree.root).allocated_size.max(1);

    // Column header row.
    ui.row()
        .w_fill()
        .h(26)
        .px(10)
        .gap(8)
        .bg(theme.muted)
        .children(|ui| {
            header_cell(
                ui,
                "Name",
                SortColumn::Name,
                state.sort_col,
                state.sort_order,
                Sizing::FILL,
                Align::Start,
                sort_clicked,
            );
            header_cell(
                ui,
                "%",
                SortColumn::AllocatedSize,
                state.sort_col,
                state.sort_order,
                Sizing::Fixed(COL_PCT_W),
                Align::End,
                sort_clicked,
            );
            header_cell(
                ui,
                "Allocated",
                SortColumn::AllocatedSize,
                state.sort_col,
                state.sort_order,
                Sizing::Fixed(COL_ALLOC_W),
                Align::End,
                sort_clicked,
            );
            header_cell(
                ui,
                "Size",
                SortColumn::LogicalSize,
                state.sort_col,
                state.sort_order,
                Sizing::Fixed(COL_SIZE_W),
                Align::End,
                sort_clicked,
            );
            header_cell(
                ui,
                "Files",
                SortColumn::FileCount,
                state.sort_col,
                state.sort_order,
                Sizing::Fixed(COL_FILES_W),
                Align::End,
                sort_clicked,
            );
            header_cell(
                ui,
                "Modified",
                SortColumn::Modified,
                state.sort_col,
                state.sort_order,
                Sizing::Fixed(COL_MOD_W),
                Align::End,
                sort_clicked,
            );
        });

    ui.separator();

    // Virtualized tree rows.
    let count = state.visible_rows.len();
    ui.list(count).row_height(ROW_HEIGHT).fill().show(|ui, idx| {
        let row = state.visible_rows[idx];
        let node = tree.node(row.node_id);
        let is_selected = state.selected_node == Some(row.node_id);
        let is_treemap_root = state.treemap_root == Some(row.node_id) && row.node_id != tree.root;
        let pct = (node.allocated_size as f64 / root_alloc as f64).clamp(0.0, 1.0);
        let dot_color = rgb_to_color(tree.color_for_node(row.node_id));

        let row_bg = if is_selected {
            theme.selection
        } else if idx % 2 == 1 {
            theme.muted.alpha(0.32)
        } else {
            theme.background
        };

        let mut chevron_clicked = false;
        let (_, resp) = ui
            .row()
            .w_fill()
            .h(ROW_HEIGHT)
            .px(10)
            .gap(8)
            .bg(row_bg)
            .hover(|s| {
                if is_selected {
                    s
                } else {
                    s.bg(theme.muted.alpha(0.75))
                }
            })
            .children_with_response(|ui| {
                // Indented name column (fills remaining width).
                ui.row().w_fill().gap(5).children(|ui| {
                    let indent = f32::from(row.depth) * 16.0;
                    if indent > 0.0 {
                        ui.row().w(indent).h(1);
                    }

                    if row.has_children {
                        let chev_icon = if row.is_expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        };
                        let (_, chev_resp) = ui
                            .row()
                            .w(16)
                            .h(18)
                            .justify_center()
                            .rounded_sm()
                            .hover(|s| s.bg(theme.muted))
                            .children_with_response(|ui| {
                                ui.icon(chev_icon)
                                    .size(12)
                                    .text_color(theme.muted_foreground);
                            });
                        if chev_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if chev_resp.clicked() {
                            chevron_clicked = true;
                        }
                    } else {
                        ui.row().w(16).h(1);
                    }

                    // Subtle color dot.
                    color_dot(ui, dot_color);

                    let name = display_node_name(tree, row.node_id);
                    let text = ui.text(name).text_sm().truncate().w_fill();
                    if row.is_dir {
                        text.font_medium();
                    } else {
                        text.text_color(theme.foreground.alpha(0.92));
                    }

                    if is_treemap_root {
                        ui.badge("Zoomed").primary();
                    }
                });

                // Proportional percentage bar + value.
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
            if row.is_dir && ui.menu_item("Zoom in Treemap").icon(IconName::ZoomIn).clicked() {
                *zoom_node = Some(row.node_id);
            }
            if row.has_children {
                let label = if row.is_expanded { "Collapse" } else { "Expand" };
                if ui.menu_item(label).clicked() {
                    *toggle_node = Some(row.node_id);
                }
            }
            if ui
                .menu_item("Open in Explorer")
                .icon(IconName::ExternalLink)
                .clicked()
            {
                *open_explorer_path = Some(tree.full_path(row.node_id));
            }
            if ui.menu_item("Copy Path").icon(IconName::Copy).clicked() {
                *copy_path = Some(tree.full_path(row.node_id));
            }
        });
    });
}

fn show_file_types_view(ui: &mut Ui<'_>, state: &AppState) {
    let Some(tree) = &state.tree else {
        return;
    };
    let theme = ui.theme();
    let stats = tree.extension_stats();
    let total_alloc = tree.node(tree.root).allocated_size.max(1);

    // Header row.
    ui.row()
        .w_fill()
        .h(26)
        .px(12)
        .gap(10)
        .bg(theme.muted)
        .children(|ui| {
            ui.text("Extension")
                .text_sm()
                .font_medium()
                .muted()
                .w(140);
            ui.text("Share")
                .text_sm()
                .font_medium()
                .muted()
                .w_fill();
            ui.text("Allocated")
                .text_sm()
                .font_medium()
                .muted()
                .text_align(Align::End)
                .w(100);
            ui.text("%")
                .text_sm()
                .font_medium()
                .muted()
                .text_align(Align::End)
                .w(68);
            ui.text("Files")
                .text_sm()
                .font_medium()
                .muted()
                .text_align(Align::End)
                .w(90);
        });

    ui.separator();

    if stats.is_empty() {
        ui.empty("No file type statistics").icon(IconName::File);
        return;
    }

    ui.list(stats.len())
        .row_height(ROW_HEIGHT)
        .fill()
        .show(|ui, idx| {
            let ext = &stats[idx];
            let color = rgb_to_color(ext.color_rgb);
            let pct = (ext.allocated_size as f64 / total_alloc as f64).clamp(0.0, 1.0);
            let row_bg = if idx % 2 == 1 {
                theme.muted.alpha(0.32)
            } else {
                theme.background
            };

            ui.row()
                .w_fill()
                .h(ROW_HEIGHT)
                .px(12)
                .gap(10)
                .bg(row_bg)
                .children(|ui| {
                    ui.row().w(140).gap(6).children(|ui| {
                        color_dot(ui, color);
                        let label = if ext.ext.is_empty() {
                            "(no ext)".to_string()
                        } else if ext.ext.starts_with('.') {
                            ext.ext.clone()
                        } else {
                            format!(".{}", ext.ext)
                        };
                        ui.text(label).text_sm().font_medium().mono().truncate();
                    });

                    // Full-width proportional bar.
                    ui.canvas(Sizing::FILL, 6)
                        .pointer_events_none()
                        .paint(|p| {
                            let (w, h) = p.size();
                            p.rounded(Rect::new(0.0, 0.0, w, h), 3.0, p.theme().muted);
                            let fw = (w * pct as f32).max(if pct > 0.0 { 2.0 } else { 0.0 });
                            if fw > 0.0 {
                                p.rounded(Rect::new(0.0, 0.0, fw.min(w), h), 3.0, color);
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

    ui.row()
        .w_fill()
        .h(26)
        .px(12)
        .gap(10)
        .bg(theme.muted)
        .children(|ui| {
            ui.text("#")
                .text_sm()
                .font_medium()
                .muted()
                .text_align(Align::End)
                .w(36);
            ui.text("Name")
                .text_sm()
                .font_medium()
                .muted()
                .w(240);
            ui.text("Allocated")
                .text_sm()
                .font_medium()
                .muted()
                .text_align(Align::End)
                .w(96);
            ui.text("Path")
                .text_sm()
                .font_medium()
                .muted()
                .w_fill();
        });

    ui.separator();

    if state.largest_cache.is_empty() {
        ui.empty("No files found").icon(IconName::File);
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
            let row_bg = if is_selected {
                theme.selection
            } else if idx % 2 == 1 {
                theme.muted.alpha(0.32)
            } else {
                theme.background
            };

            let (_, resp) = ui
                .row()
                .w_fill()
                .h(ROW_HEIGHT)
                .px(12)
                .gap(10)
                .bg(row_bg)
                .hover(|s| {
                    if is_selected {
                        s
                    } else {
                        s.bg(theme.muted.alpha(0.75))
                    }
                })
                .children_with_response(|ui| {
                    ui.text(idx + 1)
                        .text_sm()
                        .muted()
                        .tabular_nums(true)
                        .text_align(Align::End)
                        .w(36);

                    ui.row().w(240).gap(6).children(|ui| {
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

            if resp.clicked() || resp.secondary_clicked() {
                *select_node = Some(id);
            }

            ui.context_menu(&resp).children(|ui| {
                if ui
                    .menu_item("Open in Explorer")
                    .icon(IconName::ExternalLink)
                    .clicked()
                {
                    *open_explorer_path = Some(tree.full_path(id));
                }
                if ui.menu_item("Copy Path").icon(IconName::Copy).clicked() {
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

    ui.row()
        .w_fill()
        .h(26)
        .px(12)
        .gap(10)
        .bg(theme.muted)
        .children(|ui| {
            ui.text("Name")
                .text_sm()
                .font_medium()
                .muted()
                .w(240);
            ui.text("Allocated")
                .text_sm()
                .font_medium()
                .muted()
                .text_align(Align::End)
                .w(96);
            ui.text("Path")
                .text_sm()
                .font_medium()
                .muted()
                .w_fill();
        });

    ui.separator();

    if state.search_results.is_empty() {
        ui.empty("No matching files")
            .icon(IconName::Search)
            .description(format!("No items matched \"{}\".", state.search_query.trim()));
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
            let row_bg = if is_selected {
                theme.selection
            } else if idx % 2 == 1 {
                theme.muted.alpha(0.32)
            } else {
                theme.background
            };

            let (_, resp) = ui
                .row()
                .w_fill()
                .h(ROW_HEIGHT)
                .px(12)
                .gap(10)
                .bg(row_bg)
                .hover(|s| {
                    if is_selected {
                        s
                    } else {
                        s.bg(theme.muted.alpha(0.75))
                    }
                })
                .children_with_response(|ui| {
                    ui.row().w(240).gap(6).children(|ui| {
                        color_dot(ui, dot_color);
                        let t = ui.text(display_node_name(tree, id)).text_sm().truncate().w_fill();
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

            if resp.double_clicked() && node.is_dir {
                *zoom_node = Some(id);
            } else if resp.clicked() || resp.secondary_clicked() {
                *select_node = Some(id);
            }

            ui.context_menu(&resp).children(|ui| {
                if node.is_dir && ui.menu_item("Zoom in Treemap").icon(IconName::ZoomIn).clicked() {
                    *zoom_node = Some(id);
                }
                if ui
                    .menu_item("Open in Explorer")
                    .icon(IconName::ExternalLink)
                    .clicked()
                {
                    *open_explorer_path = Some(tree.full_path(id));
                }
                if ui.menu_item("Copy Path").icon(IconName::Copy).clicked() {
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
        .h(22)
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

fn color_dot(ui: &mut Ui<'_>, color: Color) {
    ui.canvas(7, 7).pointer_events_none().paint(|p| {
        p.rounded(Rect::new(0.0, 0.0, 7.0, 7.0), 3.5, color);
    });
}

fn pct_bar_cell(ui: &mut Ui<'_>, pct: f32, color: Color, width: f32) {
    ui.row().w(width).gap(6).children(|ui| {
        ui.canvas(42, 5).pointer_events_none().paint(|p| {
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

pub fn display_node_name(tree: &rusttree_core::DiskTree, id: NodeId) -> String {
    let name = tree.name(id);
    if !name.is_empty() {
        return name.to_string();
    }
    if id == tree.root {
        return tree.root_path.to_string_lossy().into_owned();
    }
    "(unnamed)".to_string()
}
