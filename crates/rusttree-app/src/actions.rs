use std::path::PathBuf;

use cpui::{Key, Shortcut, Ui};
use rusttree_core::{NodeId, SortColumn, format_bytes};

use crate::selection::SelectMode;
use crate::shell;
use crate::state::{AppState, AppTab};

/// Rows that Page Up and Page Down move by.
const PAGE_ROWS: usize = 12;
const TRASH_DIALOG: &str = "trash";

/// Something the user asked for while the interface was being built. Collected while the tree is
/// borrowed for drawing and carried out afterwards by [`apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Selects in a list; the treemap follows.
    Select(NodeId, SelectMode),
    /// Selects in the treemap, which stays; the tree follows.
    SelectTile(NodeId, SelectMode),
    ToggleExpand(NodeId),
    Zoom(NodeId),
    ZoomUp,
    /// To the folder above the path in the path field.
    Up,
    /// To a path typed or pasted into the path field.
    GoTo(String),
    SortBy(SortColumn),
    HighlightExt(u16),
    ClearHighlight,
    ClearSearch,
    Scan(PathBuf),
    /// The rest act on the selected items.
    Open,
    Reveal,
    OpenTerminal,
    CopyPath,
    CopyName,
    Properties,
    Trash,
}

pub type Actions = Vec<Action>;

pub fn apply(ui: &mut Ui<'_>, state: &mut AppState, actions: Actions) {
    for action in actions {
        match action {
            Action::Select(id, mode) => {
                select(state, id, mode);
                state.follow_selection();
            }
            Action::SelectTile(id, mode) => {
                select(state, id, mode);
                if let Some(id) = state.selection.single() {
                    state.reveal(id);
                    ui.request_repaint();
                }
            }
            Action::ToggleExpand(id) => state.toggle_expand(id),
            Action::Zoom(id) => state.go_to_item(id),
            Action::ZoomUp => state.zoom_treemap_up(),
            Action::Up => state.go_up(),
            Action::GoTo(path) => {
                let waker = ui.waker();
                state.go_to(&path, waker);
            }
            Action::SortBy(col) => state.set_sort(col),
            Action::HighlightExt(ext) => state.toggle_highlighted_ext(ext),
            Action::ClearHighlight => state.highlighted_ext = None,
            Action::ClearSearch => state.clear_search(),
            Action::Scan(path) => {
                let waker = ui.waker();
                state.scan_folder(path, waker);
            }
            Action::Open => with_single_path(state, |path, _| shell::open(path)),
            Action::Reveal => with_single_path(state, |path, _| shell::reveal(path)),
            Action::OpenTerminal => with_single_path(state, |path, is_dir| {
                shell::open_terminal(&shell::folder_of(path, is_dir));
            }),
            Action::Properties => with_single_path(state, |path, _| shell::show_properties(path)),
            Action::CopyPath => copy_lines(ui, state, true),
            Action::CopyName => copy_lines(ui, state, false),
            Action::Trash => request_trash(ui, state),
        }
    }
}

fn select(state: &mut AppState, id: NodeId, mode: SelectMode) {
    let mut selection = std::mem::take(&mut state.selection);
    selection.click(id, mode, || state.listed_items());
    state.selection = selection;
}

fn with_single_path(state: &AppState, act: impl FnOnce(&str, bool)) {
    if let (Some(tree), Some(id)) = (&state.tree, state.selection.single()) {
        act(&tree.full_path(id), tree.node(id).is_dir);
    }
}

/// Copies the selected paths or names, one per line, in the order of the list on screen.
fn copy_lines(ui: &mut Ui<'_>, state: &mut AppState, paths: bool) {
    let Some(tree) = &state.tree else {
        return;
    };
    let mut ids: Vec<NodeId> = state
        .listed_items()
        .into_iter()
        .filter(|&id| state.selection.contains(id))
        .collect();
    // Items selected in the treemap may not be in the list.
    if ids.len() < state.selection.len() {
        ids = state.selection.iter().collect();
    }
    if ids.is_empty() {
        return;
    }
    let lines: Vec<String> = ids
        .iter()
        .map(|&id| {
            if paths {
                tree.full_path(id)
            } else {
                tree.name(id).to_string()
            }
        })
        .collect();
    ui.copy_text(lines.join("\r\n"));
    let tr = state.lang.tr();
    state.set_notice(if paths {
        tr.notice_copied
    } else {
        tr.notice_name_copied
    });
}

fn request_trash(ui: &mut Ui<'_>, state: &mut AppState) {
    let tr = state.lang.tr();
    if state.is_trashing() {
        state.set_notice(tr.notice_trash_busy);
        return;
    }
    let Some(tree) = &state.tree else {
        return;
    };
    let items = tree.deletable(state.selection.iter());
    if items.is_empty() {
        state.set_notice(tr.notice_protected);
        return;
    }
    state.trash_request = items;
    ui.open_dialog(TRASH_DIALOG);
}

/// Asks before the requested items go to the Recycle Bin.
pub fn show_trash_dialog(ui: &mut Ui<'_>, state: &mut AppState) {
    let lang = state.lang;
    let tr = lang.tr();
    let Some(tree) = &state.tree else {
        return;
    };
    let size = state
        .trash_request
        .iter()
        .map(|&id| tree.node(id).allocated_size)
        .sum();
    let title = match state.trash_request[..] {
        [id] => lang.format_trash_one(tree.name(id)),
        ref items => lang.format_trash_many(items.len()),
    };
    let confirmed = ui
        .alert_dialog(TRASH_DIALOG, title)
        .description(lang.format_trash_desc(&format_bytes(size)))
        .confirm(tr.trash_confirm)
        .confirmed();
    if confirmed {
        let waker = ui.waker();
        state.start_trash(waker);
    }
}

/// Keyboard commands. Keys a text field or an open menu uses never get here.
pub fn handle_keys(ui: &mut Ui<'_>, state: &mut AppState) {
    if ui.is_dialog_open(TRASH_DIALOG) {
        return;
    }
    if ui.shortcut_pressed(Shortcut::command('f')) {
        state.focus_search = true;
    }
    if ui.shortcut_pressed(Shortcut::new(Key::F5)) && !state.is_scanning() {
        let target = PathBuf::from(&state.selected_target);
        let waker = ui.waker();
        state.start_scan(target, waker);
    }
    if state.tree.is_none() {
        return;
    }

    let mut actions = Actions::new();
    if ui.key_pressed(Key::Escape) && state.is_searching() {
        actions.push(Action::ClearSearch);
    }
    if ui.shortcut_pressed(Shortcut::new(Key::Delete)) {
        actions.push(Action::Trash);
    }
    if ui.shortcut_pressed(Shortcut::command('c')) {
        actions.push(Action::CopyPath);
    }
    if ui.shortcut_pressed(Shortcut::new(Key::Enter).alt()) {
        actions.push(Action::Properties);
    } else if ui.key_pressed(Key::Enter)
        && let Some(id) = state.selection.single()
    {
        actions.extend(enter_item(state, id));
    }
    if ui.shortcut_pressed(Shortcut::command('a')) {
        // Not the scanned folder itself, which holds everything else.
        let mut listed = state.listed_items();
        let root = state.tree.as_ref().map(|tree| tree.root);
        listed.retain(|&id| Some(id) != root);
        if !listed.is_empty() {
            state.selection.set_all(&listed);
        }
    }
    move_selection(ui, state, &mut actions);
    apply(ui, state, actions);
}

/// What Enter or a double click does: folders open in the tree, or in the treemap elsewhere.
pub fn enter_item(state: &AppState, id: NodeId) -> Option<Action> {
    let node = state.tree.as_ref()?.node(id);
    if !node.is_dir {
        return None;
    }
    let in_tree = state.active_tab == AppTab::Tree && !state.is_searching();
    Some(if in_tree && !node.first_child.is_none() {
        Action::ToggleExpand(id)
    } else {
        Action::Zoom(id)
    })
}

fn move_selection(ui: &Ui<'_>, state: &mut AppState, actions: &mut Actions) {
    const MOVES: [Key; 8] = [
        Key::Up,
        Key::Down,
        Key::PageUp,
        Key::PageDown,
        Key::Home,
        Key::End,
        Key::Left,
        Key::Right,
    ];
    let Some(key) = MOVES.into_iter().find(|&key| ui.key_pressed(key)) else {
        return;
    };
    let listed = state.listed_items();
    let Some(last) = listed.len().checked_sub(1) else {
        return;
    };
    let lead = state.selection.lead();
    let at = lead.and_then(|lead| listed.iter().position(|&id| id == lead));
    let target = match (key, at) {
        (Key::Home, _) => 0,
        (Key::End, _) => last,
        (Key::Left | Key::Right, _) => {
            if let Some(id) = lead {
                open_or_close(state, id, key == Key::Right, actions);
            }
            return;
        }
        (_, None) => 0,
        (Key::Up, Some(at)) => at.saturating_sub(1),
        (Key::Down, Some(at)) => (at + 1).min(last),
        (Key::PageUp, Some(at)) => at.saturating_sub(PAGE_ROWS),
        (_, Some(at)) => (at + PAGE_ROWS).min(last),
    };
    let mode = SelectMode::of_click(ui.input().shift, false);
    actions.push(Action::Select(listed[target], mode));
    state.scroll_to = Some(listed[target]);
}

/// Right opens a folder in the tree and then steps into it; Left closes it and then steps out.
fn open_or_close(state: &mut AppState, id: NodeId, open: bool, actions: &mut Actions) {
    if state.active_tab != AppTab::Tree || state.is_searching() {
        return;
    }
    let Some(row) = state.visible_rows.iter().position(|row| row.node_id == id) else {
        return;
    };
    let is_open = state.visible_rows[row].is_expanded && !state.is_closing(id);
    if state.visible_rows[row].has_children && is_open != open {
        actions.push(Action::ToggleExpand(id));
        return;
    }
    let target = if open {
        is_open
            .then(|| state.visible_rows.get(row + 1))
            .flatten()
            .map(|next| next.node_id)
    } else {
        state
            .tree
            .as_ref()
            .map(|tree| tree.node(id).parent)
            .filter(|parent| !parent.is_none())
    };
    if let Some(target) = target {
        actions.push(Action::Select(target, SelectMode::Only));
        state.scroll_to = Some(target);
    }
}
