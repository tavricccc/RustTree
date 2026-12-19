use std::path::PathBuf;

use cpui::{Key, Response, Shortcut, Ui};
use rusttree_core::{DiskTree, NodeId};

use crate::actions::{Action, Actions};
use crate::palette::menu_theme;
use crate::state::AppState;

/// The menu of a right-clicked item, the same in every view. Text only, grouped by purpose:
/// opening, looking inside, copying, and last, apart from the rest, deleting.
///
/// A right click selects the item first, so the commands act on the selection.
pub fn item_menu(
    ui: &mut Ui<'_>,
    state: &AppState,
    target: &Response,
    id: NodeId,
    actions: &mut Actions,
) {
    let Some(tree) = &state.tree else {
        return;
    };
    ui.with_theme(menu_theme(ui.theme()), |ui| {
        ui.context_menu(target).children(|ui| {
            if state.selection.len() > 1 {
                selection_commands(ui, state, tree, actions);
            } else {
                item_commands(ui, state, tree, id, actions);
            }
        });
    });
}

fn item_commands(
    ui: &mut Ui<'_>,
    state: &AppState,
    tree: &DiskTree,
    id: NodeId,
    actions: &mut Actions,
) {
    let tr = state.lang.tr();
    let node = tree.node(id);

    if node.is_dir {
        command(ui, tr.menu_open_folder, None, Action::Open, actions);
    } else {
        command(ui, tr.menu_open, None, Action::Open, actions);
        command(ui, tr.menu_reveal, None, Action::Reveal, actions);
    }
    command(ui, tr.menu_terminal, None, Action::OpenTerminal, actions);

    if node.is_dir {
        ui.menu_separator();
        if state.treemap_root != Some(id) {
            command(ui, tr.menu_zoom, None, Action::Zoom(id), actions);
        }
        if state.treemap_root.is_some_and(|root| root != tree.root) {
            command(ui, tr.menu_zoom_up, None, Action::ZoomUp, actions);
        }
        let path = PathBuf::from(tree.full_path(id));
        command(ui, tr.menu_scan, None, Action::Scan(path), actions);
    }

    ui.menu_separator();
    copy_commands(ui, state, actions);

    ui.menu_separator();
    let properties = Shortcut::new(Key::Enter).alt();
    command(
        ui,
        tr.menu_properties,
        Some(properties),
        Action::Properties,
        actions,
    );

    ui.menu_separator();
    trash_command(ui, state, tree, tr.menu_trash, actions);
}

fn selection_commands(ui: &mut Ui<'_>, state: &AppState, tree: &DiskTree, actions: &mut Actions) {
    copy_commands(ui, state, actions);
    ui.menu_separator();
    let label = state.lang.format_menu_trash_many(state.selection.len());
    trash_command(ui, state, tree, &label, actions);
}

fn copy_commands(ui: &mut Ui<'_>, state: &AppState, actions: &mut Actions) {
    let tr = state.lang.tr();
    let copy = Shortcut::command('c');
    command(ui, tr.menu_copy_path, Some(copy), Action::CopyPath, actions);
    command(ui, tr.menu_copy_name, None, Action::CopyName, actions);
}

fn trash_command(
    ui: &mut Ui<'_>,
    state: &AppState,
    tree: &DiskTree,
    label: &str,
    actions: &mut Actions,
) {
    let allowed = !state.is_trashing() && !tree.deletable(state.selection.iter()).is_empty();
    let item = ui
        .menu_item(label)
        .shortcut(Shortcut::new(Key::Delete))
        .danger()
        .disabled(!allowed);
    if item.clicked() {
        actions.push(Action::Trash);
    }
}

fn command(
    ui: &mut Ui<'_>,
    label: &str,
    shortcut: Option<Shortcut>,
    action: Action,
    actions: &mut Actions,
) {
    let item = ui
        .menu_item(label)
        .when_some(shortcut, |item, shortcut| item.shortcut(shortcut));
    if item.clicked() {
        actions.push(action);
    }
}
