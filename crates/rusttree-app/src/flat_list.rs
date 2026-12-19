//! The views that list items from anywhere in the tree: largest files, search and cleanup.

use cpui::{Align, IconName, Ui};
use rusttree_core::{NodeId, format_bytes};

use crate::actions::{Action, Actions, enter_item};
use crate::menu::item_menu;
use crate::selection::SelectMode;
use crate::state::AppState;
use crate::tree_view::{
    CONTENT_PX, ROW_HEIGHT, display_node_name, hairline, node_icon, selection_tint,
};

const NAME_W: f32 = 240.0;
const SIZE_W: f32 = 96.0;

/// The column only one view has.
struct ExtraColumn<'a> {
    title: &'a str,
    width: f32,
    align: Align,
    cell: &'a dyn Fn(usize) -> String,
}

pub fn show_largest_view(ui: &mut Ui<'_>, state: &AppState, actions: &mut Actions) {
    let tr = state.lang.tr();
    let rank = ExtraColumn {
        title: "#",
        width: 36.0,
        align: Align::End,
        cell: &|row| (row + 1).to_string(),
    };
    let empty = (tr.no_files_found, IconName::File, String::new());
    show_items(ui, state, &state.largest_cache, Some(rank), empty, actions);
}

pub fn show_search_view(ui: &mut Ui<'_>, state: &AppState, actions: &mut Actions) {
    let tr = state.lang.tr();
    let query = state.search_query.trim();
    let hint = if query.is_empty() {
        String::new()
    } else {
        state.lang.format_no_matches_desc(query)
    };
    let empty = (tr.no_matching_files, IconName::Search, hint);
    show_items(ui, state, &state.search_results.items, None, empty, actions);
}

pub fn show_cleanup_view(ui: &mut Ui<'_>, state: &AppState, actions: &mut Actions) {
    let lang = state.lang;
    let tr = lang.tr();
    let ids: Vec<NodeId> = state.cleanup.iter().map(|item| item.node).collect();
    let kind = ExtraColumn {
        title: tr.col_kind,
        width: 110.0,
        align: Align::Start,
        cell: &|row| lang.cleanup_label(state.cleanup[row].kind).to_string(),
    };
    let empty = (tr.no_cleanup, IconName::Success, String::new());
    show_items(ui, state, &ids, Some(kind), empty, actions);
}

fn show_items(
    ui: &mut Ui<'_>,
    state: &AppState,
    ids: &[NodeId],
    extra: Option<ExtraColumn<'_>>,
    empty: (&str, IconName, String),
    actions: &mut Actions,
) {
    let Some(tree) = &state.tree else {
        return;
    };
    let theme = ui.theme();
    let tr = state.lang.tr();

    ui.row()
        .w_fill()
        .h(28)
        .px(CONTENT_PX)
        .gap(12)
        .bg(theme.background)
        .children(|ui| {
            if let Some(extra) = &extra {
                header(ui, extra.title, extra.align, Some(extra.width));
            }
            header(ui, tr.col_name, Align::Start, Some(NAME_W));
            header(ui, tr.col_allocated, Align::End, Some(SIZE_W));
            header(ui, tr.col_path, Align::Start, None);
        });
    hairline(ui, theme.border.alpha(0.55));

    if ids.is_empty() {
        let (title, icon, hint) = empty;
        ui.empty(title).icon(icon).description(hint);
        return;
    }

    let sel_bg = selection_tint(&theme);
    let hover_bg = theme.muted.alpha(0.55);
    let list = ui
        .list(ids.len())
        .row_height(ROW_HEIGHT)
        .fill()
        .show(|ui, idx| {
            let id = ids[idx];
            let node = tree.node(id);
            let is_selected = state.selection.contains(id);
            let row_bg = if is_selected {
                sel_bg
            } else {
                theme.background
            };
            let (_, resp) = ui
                .row()
                .w_fill()
                .h(ROW_HEIGHT)
                .px(CONTENT_PX)
                .gap(12)
                .rounded_md()
                .bg(row_bg)
                .hover(|s| if is_selected { s } else { s.bg(hover_bg) })
                .children_with_response(|ui| {
                    if let Some(extra) = &extra {
                        ui.text((extra.cell)(idx))
                            .text_sm()
                            .muted()
                            .tabular_nums(true)
                            .text_align(extra.align)
                            .truncate()
                            .w(extra.width);
                    }
                    ui.row().w(NAME_W).gap(8).children(|ui| {
                        node_icon(ui, node.is_dir);
                        let name = ui
                            .text(display_node_name(tree, id, state.lang))
                            .text_sm()
                            .truncate()
                            .w_fill();
                        if node.is_dir {
                            name.font_medium();
                        }
                    });
                    ui.text(format_bytes(node.allocated_size))
                        .text_sm()
                        .tabular_nums(true)
                        .text_align(Align::End)
                        .w(SIZE_W);
                    ui.text(tree.full_path(id))
                        .text_sm()
                        .muted()
                        .truncate()
                        .w_fill();
                });

            if resp.double_clicked() {
                actions.push(Action::Select(id, SelectMode::Only));
                actions.extend(enter_item(state, id));
            } else if resp.clicked() {
                let input = ui.input();
                let mode = SelectMode::of_click(input.shift, input.command);
                actions.push(Action::Select(id, mode));
            } else if resp.secondary_clicked() {
                actions.push(Action::Select(id, SelectMode::ForMenu));
            }
            item_menu(ui, state, &resp, id, actions);
        });
    let target = state.scroll_to;
    if let Some(row) = target.and_then(|target| ids.iter().position(|&id| id == target)) {
        ui.scroll_to_row(&list, row);
    }
}

fn header(ui: &mut Ui<'_>, title: &str, align: Align, width: Option<f32>) {
    let text = ui
        .text(title)
        .text_sm()
        .font_medium()
        .muted()
        .text_align(align);
    match width {
        Some(width) => text.w(width),
        None => text.w_fill(),
    };
}
