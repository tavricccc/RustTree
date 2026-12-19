use std::path::PathBuf;

use cpui::{
    Align, Color, CursorIcon, FileDialog, IconName, LineCap, LineJoin, Motion, Path, Rect, Sizing,
    StrokeStyle, Ui,
};
use rusttree_core::{NodeId, SortColumn, SortOrder, format_bytes, format_count, format_timestamp};

use crate::actions::{Action, Actions, apply, enter_item};
use crate::flat_list::{show_cleanup_view, show_largest_view, show_search_view};
use crate::i18n::Lang;
use crate::menu::item_menu;
use crate::palette;
use crate::selection::SelectMode;
use crate::state::{AppState, AppTab};

pub const ROW_HEIGHT: f32 = 30.0;
pub const CONTENT_PX: f32 = 10.0;
/// Space between a card edge and its rows, so rounded row highlights never touch the border.
const CARD_PX: f32 = 6.0;
const COL_PCT_W: f32 = 120.0;
const COL_ALLOC_W: f32 = 96.0;
const COL_SIZE_W: f32 = 96.0;
const COL_FILES_W: f32 = 80.0;
const COL_MOD_W: f32 = 96.0;

/// Secondary columns of the tree table, dropped when they would squeeze the names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OptionalColumns {
    size: bool,
    files: bool,
    modified: bool,
}

impl OptionalColumns {
    /// `width` is the space shared by the table and its margins.
    fn for_width(width: f32) -> Self {
        Self {
            files: width >= 590.0,
            modified: width >= 700.0,
            size: width >= 800.0,
        }
    }
}

pub fn show_upper_panel(ui: &mut Ui<'_>, state: &mut AppState) {
    let theme = ui.theme();
    let lang = state.lang;
    let tr = lang.tr();

    // Deferred actions to avoid borrow conflicts while reading `state.tree`.
    let mut actions = Actions::new();

    ui.column().fill().children(|ui| {
        // Empty / scanning state when no tree is loaded yet.
        if state.tree.is_none() {
            card(ui, |ui| {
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
                                actions.push(Action::Scan(PathBuf::from(&state.selected_target)));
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
            });
            return;
        }

        // Quiet 32px breadcrumb + inline summary + selection actions strip.
        if let Some(tree) = &state.tree {
            ui.row()
                .w_fill()
                .h(32)
                .px(CONTENT_PX)
                .gap(10)
                .children(|ui| {
                    if state.is_searching() {
                        let results = &state.search_results;
                        ui.text(lang.format_search_matches(results.items.len(), results.total))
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
                            actions.push(Action::ClearSearch);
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
                                    actions.push(Action::Zoom(anc_id));
                                }
                            }
                        });
                    }

                    ui.spacer();

                    show_scan_summary(ui, state);

                    // Zoom controls when zoomed into a subfolder.
                    let current_root = state.treemap_root.unwrap_or(tree.root);
                    if current_root != tree.root {
                        ui.vertical_separator();
                        if ui
                            .button(tr.treemap_up)
                            .ghost()
                            .small()
                            .icon(IconName::ArrowUp)
                            .clicked()
                        {
                            actions.push(Action::ZoomUp);
                        }
                        if ui
                            .button(tr.treemap_reset)
                            .ghost()
                            .small()
                            .icon(IconName::RotateCcw)
                            .clicked()
                        {
                            actions.push(Action::ZoomReset);
                        }
                    }

                    // Subtle selection actions on the right.
                    if state.selection.single().is_some() {
                        ui.vertical_separator();
                        let reveal = ui
                            .button(tr.action_open)
                            .ghost()
                            .small()
                            .icon(IconName::ExternalLink)
                            .tooltip(tr.action_open_tip);
                        if reveal.clicked() {
                            actions.push(Action::Reveal);
                        }
                        let copy = ui
                            .button(tr.action_copy)
                            .ghost()
                            .small()
                            .icon(IconName::Copy)
                            .tooltip(tr.action_copy_tip);
                        if copy.clicked() {
                            actions.push(Action::CopyPath);
                        }
                    }
                });
        }

        if state.is_searching() {
            card(ui, |ui| show_search_view(ui, state, &mut actions));
            return;
        }
        match state.active_tab {
            AppTab::Tree => {
                let mut ext_w = state.ext_panel_width;
                ui.resizable(&mut ext_w)
                    .size_second()
                    .min(200)
                    .min_rest(420)
                    .first(|ui| {
                        card(ui, |ui| show_tree_table(ui, state, &mut actions));
                    })
                    .second(|ui| {
                        card(ui, |ui| show_extensions_sidebar(ui, state, &mut actions));
                    });
                state.ext_panel_width = ext_w;
            }
            AppTab::FileTypes => card(ui, |ui| show_file_types_view(ui, state, &mut actions)),
            AppTab::Largest => card(ui, |ui| show_largest_view(ui, state, &mut actions)),
            AppTab::Cleanup => card(ui, |ui| show_cleanup_view(ui, state, &mut actions)),
        }
    });

    state.scroll_to = None;
    apply(ui, state, actions);
}

/// One quiet line about the scan: files, time and, for a whole drive, its free space and the part
/// of its used space that the scan could not see.
fn show_scan_summary(ui: &mut Ui<'_>, state: &AppState) {
    let Some(tree) = &state.tree else {
        return;
    };
    let lang = state.lang;
    let root = tree.node(tree.root);
    let mut parts = vec![lang.format_scanned_files_summary(
        &format_count(u64::from(root.file_count)),
        tree.elapsed_ms as f64 / 1000.0,
    )];
    if let Some(volume) = state.scanned_volume() {
        parts.push(lang.format_free_space(&format_bytes(volume.free_bytes)));
        let missing = volume.used_bytes.saturating_sub(root.allocated_size);
        // Less than this is the file system's own bookkeeping and changes while scanning.
        if missing > volume.used_bytes / 100 {
            parts.push(lang.format_uncounted(&format_bytes(missing)));
        }
    }
    if tree.skipped_entries > 0 {
        parts.push(lang.format_unreadable(&format_count(tree.skipped_entries)));
    }
    let explain = parts.len() > 1;
    let text = ui
        .text(parts.join(" · "))
        .text_sm()
        .muted()
        .tabular_nums(true)
        .response();
    if explain {
        ui.tooltip(&text, lang.tr().disk_totals_tip);
    }
}

fn show_tree_table(ui: &mut Ui<'_>, state: &AppState, actions: &mut Actions) {
    let Some(tree) = &state.tree else {
        return;
    };
    let theme = ui.theme();
    let cols = OptionalColumns::for_width(ui.window_size().0 - state.ext_panel_width);
    let lang = state.lang;
    let tr = lang.tr();
    let sel_bg = selection_tint(&theme);
    let hover_bg = theme.muted.alpha(0.55);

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
                true,
                actions,
            );
            header_cell(
                ui,
                tr.col_pct_parent,
                SortColumn::AllocatedSize,
                state.sort_col,
                state.sort_order,
                Sizing::Fixed(COL_PCT_W),
                Align::End,
                false,
                actions,
            );
            header_cell(
                ui,
                tr.col_allocated,
                SortColumn::AllocatedSize,
                state.sort_col,
                state.sort_order,
                Sizing::Fixed(COL_ALLOC_W),
                Align::End,
                true,
                actions,
            );
            if cols.size {
                header_cell(
                    ui,
                    tr.col_size,
                    SortColumn::LogicalSize,
                    state.sort_col,
                    state.sort_order,
                    Sizing::Fixed(COL_SIZE_W),
                    Align::End,
                    true,
                    actions,
                );
            }
            if cols.files {
                header_cell(
                    ui,
                    tr.col_files,
                    SortColumn::FileCount,
                    state.sort_col,
                    state.sort_order,
                    Sizing::Fixed(COL_FILES_W),
                    Align::End,
                    true,
                    actions,
                );
            }
            if cols.modified {
                header_cell(
                    ui,
                    tr.col_modified,
                    SortColumn::Modified,
                    state.sort_col,
                    state.sort_order,
                    Sizing::Fixed(COL_MOD_W),
                    Align::End,
                    true,
                    actions,
                );
            }
        });

    hairline(ui, theme.border.alpha(0.55));

    // Virtualized tree rows — clean flat background, no row dividers.
    let count = state.visible_rows.len();
    let list = ui
        .list(count)
        .row_height(ROW_HEIGHT)
        .fill()
        .show(|ui, idx| {
            let row = state.visible_rows[idx];
            let node = tree.node(row.node_id);
            let is_selected = state.selection.contains(row.node_id);
            let is_treemap_root =
                state.treemap_root == Some(row.node_id) && row.node_id != tree.root;
            let pct = if row.node_id == tree.root || node.parent.is_none() {
                1.0
            } else {
                let parent_alloc = tree.node(node.parent).allocated_size.max(1);
                (node.allocated_size as f64 / parent_alloc as f64).clamp(0.0, 1.0)
            };
            let row_bg = if is_selected {
                sel_bg
            } else {
                theme.background
            };
            let anim_prog = state.row_anim_progress(row.node_id);
            let row_opacity = anim_prog.unwrap_or(1.0);
            let anim_slide = anim_prog.map_or(0.0, |p| (1.0 - p) * 8.0);

            let mut chevron_clicked = false;
            let (_, resp) = ui
                .row()
                .w_fill()
                .h(ROW_HEIGHT)
                .px(CONTENT_PX)
                .gap(10)
                .rounded_md()
                .bg(row_bg)
                .opacity(row_opacity)
                .hover(|s| if is_selected { s } else { s.bg(hover_bg) })
                .children_with_response(|ui| {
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
                                    ui.canvas(16, 16).pointer_events_none().paint(move |p| {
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

                        node_icon(ui, row.is_dir);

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

                    // Proportional percentage of parent pill bar + tabular value.
                    pct_bar_cell(ui, pct as f32, COL_PCT_W);

                    // Allocated size.
                    ui.text(format_bytes(node.allocated_size))
                        .text_sm()
                        .tabular_nums(true)
                        .text_align(Align::End)
                        .w(COL_ALLOC_W);

                    // Logical size.
                    if cols.size {
                        ui.text(format_bytes(node.logical_size))
                            .text_sm()
                            .muted()
                            .tabular_nums(true)
                            .text_align(Align::End)
                            .w(COL_SIZE_W);
                    }

                    // File count.
                    if cols.files {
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
                    }

                    // Modified timestamp.
                    if cols.modified {
                        ui.text(format_timestamp(node.modified_ts))
                            .text_sm()
                            .muted()
                            .tabular_nums(true)
                            .text_align(Align::End)
                            .w(COL_MOD_W);
                    }
                });

            if chevron_clicked {
                actions.push(Action::Select(row.node_id, SelectMode::Only));
                actions.push(Action::ToggleExpand(row.node_id));
            } else if resp.double_clicked() {
                actions.push(Action::Select(row.node_id, SelectMode::Only));
                actions.extend(enter_item(state, row.node_id));
            } else if resp.clicked() {
                let input = ui.input();
                let mode = SelectMode::of_click(input.shift, input.command);
                actions.push(Action::Select(row.node_id, mode));
            } else if resp.secondary_clicked() {
                actions.push(Action::Select(row.node_id, SelectMode::ForMenu));
            }
            item_menu(ui, state, &resp, row.node_id, actions);
        });
    let target = state.scroll_to;
    if let Some(row) = target.and_then(|id| state.visible_rows.iter().position(|r| r.node_id == id))
    {
        ui.scroll_to_row(&list, row);
    }
}

fn show_extensions_sidebar(ui: &mut Ui<'_>, state: &AppState, actions: &mut Actions) {
    let Some(tree) = &state.tree else {
        return;
    };
    let theme = ui.theme();
    let tr = state.lang.tr();
    let stats = tree.extension_stats();
    let total_alloc = tree.node(tree.root).allocated_size.max(1);
    let sel_bg = selection_tint(&theme);
    let hover_bg = theme.muted.alpha(0.55);

    ui.column().fill().children(|ui| {
        // Compact 28px header aligned with the tree table header.
        ui.row()
            .w_fill()
            .h(28)
            .px(CONTENT_PX)
            .gap(8)
            .bg(theme.background)
            .children(|ui| {
                ui.text(tr.ext_sidebar_title)
                    .text_sm()
                    .font_medium()
                    .muted();
                ui.spacer();
                if state.highlighted_ext.is_some()
                    && ui.button(tr.action_clear).ghost().small().clicked()
                {
                    actions.push(Action::ClearHighlight);
                }
            });

        hairline(ui, theme.border.alpha(0.55));

        if state.extensions.is_empty() {
            ui.column()
                .fill()
                .justify_center()
                .items_center()
                .children(|ui| {
                    ui.text(tr.ext_sidebar_empty).text_sm().muted();
                });
            return;
        }

        ui.list(state.extensions.len())
            .row_height(ROW_HEIGHT)
            .fill()
            .show(|ui, idx| {
                let ext_id = state.extensions[idx];
                let ext = &stats[ext_id as usize];
                let is_active = state.highlighted_ext == Some(ext_id);
                let color = palette::category_mark(&theme, ext.category);
                let pct = (ext.allocated_size as f64 / total_alloc as f64).clamp(0.0, 1.0) * 100.0;
                let row_bg = if is_active { sel_bg } else { theme.background };

                let (_, resp) = ui
                    .row()
                    .w_fill()
                    .h(ROW_HEIGHT)
                    .px(CONTENT_PX)
                    .gap(8)
                    .rounded_md()
                    .bg(row_bg)
                    .hover(|s| if is_active { s } else { s.bg(hover_bg) })
                    .children_with_response(|ui| {
                        // Clean 8x8 rounded 2px color swatch.
                        ui.canvas(8, 8).pointer_events_none().paint(move |p| {
                            p.rounded(Rect::new(0.0, 0.0, 8.0, 8.0), 2.0, color);
                        });

                        let label = format_ext_label(&ext.ext, tr);
                        ui.text(label).text_sm().truncate().w_fill();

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

                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    actions.push(Action::HighlightExt(ext_id));
                }
            });
    });
}

fn show_file_types_view(ui: &mut Ui<'_>, state: &AppState, actions: &mut Actions) {
    let Some(tree) = &state.tree else {
        return;
    };
    let theme = ui.theme();
    let tr = state.lang.tr();
    let stats = tree.extension_stats();
    let total_alloc = tree.node(tree.root).allocated_size.max(1);
    let sel_bg = selection_tint(&theme);
    let hover_bg = theme.muted.alpha(0.55);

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

    if state.extensions.is_empty() {
        ui.empty(tr.no_file_types).icon(IconName::File);
        return;
    }

    ui.list(state.extensions.len())
        .row_height(ROW_HEIGHT)
        .fill()
        .show(|ui, idx| {
            let ext_id = state.extensions[idx];
            let ext = &stats[ext_id as usize];
            let is_active = state.highlighted_ext == Some(ext_id);
            let color = palette::category_mark(&theme, ext.category);
            let pct = (ext.allocated_size as f64 / total_alloc as f64).clamp(0.0, 1.0);
            let row_bg = if is_active { sel_bg } else { theme.background };

            let (_, resp) = ui
                .row()
                .w_fill()
                .h(ROW_HEIGHT)
                .px(CONTENT_PX)
                .gap(12)
                .rounded_md()
                .bg(row_bg)
                .hover(|s| if is_active { s } else { s.bg(hover_bg) })
                .children_with_response(|ui| {
                    ui.row().w(140).gap(8).children(|ui| {
                        ui.canvas(8, 8).pointer_events_none().paint(move |p| {
                            p.rounded(Rect::new(0.0, 0.0, 8.0, 8.0), 2.0, color);
                        });
                        let label = format_ext_label(&ext.ext, tr);
                        ui.text(label).text_sm().truncate();
                    });

                    ui.canvas(Sizing::FILL, 6).pointer_events_none().paint(|p| {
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

            if resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if resp.clicked() {
                actions.push(Action::HighlightExt(ext_id));
            }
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
    show_arrow: bool,
    actions: &mut Actions,
) {
    let active = show_arrow && active_col == col;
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

    let (_, resp) = ui.row().w(width).h(24).children_with_response(|ui| {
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
        actions.push(Action::SortBy(col));
    }
}

pub fn selection_tint(theme: &cpui::Theme) -> Color {
    if theme.is_dark() {
        theme.accent.alpha(0.18)
    } else {
        theme.accent.alpha(0.10)
    }
}

pub fn hairline(ui: &mut Ui<'_>, color: Color) {
    ui.row().w_fill().h(1).bg(color);
}

pub fn node_icon(ui: &mut Ui<'_>, is_dir: bool) {
    let icon = if is_dir {
        IconName::Folder
    } else {
        IconName::File
    };
    let color = ui.theme().muted_foreground;
    ui.icon(icon).size(14).text_color(color);
}

/// Rounded surface that groups one region of the window.
pub fn card(ui: &mut Ui<'_>, content: impl FnOnce(&mut Ui<'_>)) {
    let theme = ui.theme();
    ui.column()
        .fill()
        .px(CARD_PX)
        .py(4)
        .bg(theme.background)
        .rounded_lg()
        .border(1, theme.border)
        .overflow_hidden()
        .children(content);
}

fn pct_bar_cell(ui: &mut Ui<'_>, pct: f32, width: f32) {
    ui.row().w(width).gap(8).children(|ui| {
        ui.canvas(64, 4).pointer_events_none().paint(|p| {
            let (w, h) = p.size();
            let t = *p.theme();
            p.rounded(Rect::new(0.0, 0.0, w, h), 2.0, t.muted);
            let fw = (w * pct).max(if pct > 0.001 { 2.0 } else { 0.0 });
            if fw > 0.0 {
                p.rounded(Rect::new(0.0, 0.0, fw.min(w), h), 2.0, t.accent.alpha(0.75));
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
