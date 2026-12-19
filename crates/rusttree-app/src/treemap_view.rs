use cpui::{Color, CursorIcon, Font, FontWeight, Painter, Path, Rect, Sizing, StrokeStyle, Ui};
use rusttree_core::{DiskTree, FileCategory, TreemapRect, format_bytes};

use crate::actions::{Action, Actions, apply};
use crate::i18n::Lang;
use crate::menu::item_menu;
use crate::palette;
use crate::selection::{SelectMode, Selection};
use crate::state::AppState;
use crate::tree_view::card;

pub fn show_treemap_panel(ui: &mut Ui<'_>, state: &mut AppState) {
    let pointer = ui.pointer();
    let lang = state.lang;
    let mut actions = Actions::new();

    card(ui, |ui| {
        show_legend(ui, lang);

        let canvas_resp = ui
            .canvas(Sizing::FILL, Sizing::FILL)
            .track_pointer()
            .paint(|p| {
                let (w, h) = p.size();
                let t = *p.theme();
                p.rect(Rect::new(0.0, 0.0, w, h), t.background);

                if w < 8.0 || h < 8.0 {
                    return;
                }

                state.ensure_treemap_layout(w, h);

                // Resolve hovered tile in the same frame for zero-lag highlight.
                let resp = p.response();
                let hovered = if resp.hovered()
                    && let Some((px, py)) = pointer
                {
                    let r = resp.rect();
                    let lx = px - r.x;
                    let ly = py - r.y;
                    if lx >= 0.0 && ly >= 0.0 && lx < w && ly < h {
                        state.treemap_layout.hit_test(lx, ly)
                    } else {
                        None
                    }
                } else {
                    None
                };
                state.hovered_treemap_node = hovered;

                let Some(tree) = &state.tree else {
                    return;
                };

                let mut hovered_outline: Option<Rect> = None;
                let mut selected_outlines: Vec<Rect> = Vec::new();

                for r in &state.treemap_layout.rects {
                    let tile = Rect::new(r.x, r.y, r.w, r.h);
                    let is_hovered = hovered == Some(r.node_id);

                    if r.is_container {
                        p.rounded(tile, TILE_RADIUS + 2.0, palette::folder_fill(&t, r.depth));
                        paint_folder_header(p, tree, r);
                    } else if r.other_count > 0 {
                        p.rounded(tile, tile_radius(r), palette::folder_fill(&t, r.depth + 1));
                        if r.w >= 64.0 && r.h >= 20.0 {
                            let label = lang.format_other_items(r.other_count);
                            paint_line(p, SIZE_FONT, &label, r, 4.0, t.muted_foreground);
                        }
                    } else {
                        let dimmed = state
                            .highlighted_ext
                            .is_some_and(|ext| !tree.node_matches_ext(r.node_id, ext));
                        let mut fill =
                            palette::category_fill(&t, tree.category_for_node(r.node_id));
                        if dimmed {
                            fill = palette::folder_fill(&t, r.depth).mix(fill, 0.2);
                        } else if is_hovered {
                            fill = fill.mix(t.foreground, 0.07);
                        }
                        p.rounded(tile, tile_radius(r), fill);
                        paint_tile_label(p, tree, r, dimmed);
                    }

                    // "Other" tiles share their parent's id, so they never own an outline.
                    if r.other_count == 0 {
                        if is_hovered {
                            hovered_outline = Some(tile);
                        }
                        if is_selected(&state.selection, tree, r) {
                            selected_outlines.push(tile);
                        }
                    }
                }

                if let Some(tile) = hovered_outline {
                    stroke_inside(p, tile, 1.0, t.foreground.alpha(0.45));
                }
                for tile in selected_outlines {
                    stroke_inside(p, tile, 1.5, t.accent);
                }
            });

        if canvas_resp.hovered() && state.hovered_treemap_node.is_some() {
            ui.set_cursor(CursorIcon::Pointer);
        }

        if let Some(hit_id) = state.hovered_treemap_node
            && let Some(tree) = &state.tree
        {
            if canvas_resp.double_clicked() {
                actions.push(Action::SelectTile(hit_id, SelectMode::Only));
                let node = tree.node(hit_id);
                let folder = if node.is_dir { hit_id } else { node.parent };
                if !folder.is_none() && state.treemap_root != Some(folder) {
                    actions.push(Action::Zoom(folder));
                }
            } else if canvas_resp.clicked() {
                // The tiles have no order, so Shift adds to the selection as Ctrl does.
                let input = ui.input();
                let mode = SelectMode::of_click(false, input.shift || input.command);
                actions.push(Action::SelectTile(hit_id, mode));
            } else if canvas_resp.secondary_clicked() {
                actions.push(Action::SelectTile(hit_id, SelectMode::ForMenu));
            }
        }

        // The right click selected its tile, and the pointer may be anywhere once the menu is open.
        if let Some(id) = state.selection.lead() {
            item_menu(ui, state, &canvas_resp, id, &mut actions);
        }
    });

    apply(ui, state, actions);
}

const TILE_RADIUS: f32 = 3.0;
const NAME_FONT: Font = Font::ui(11.5);
const SIZE_FONT: Font = Font::ui(10.5).tabular_nums();

fn tile_radius(r: &TreemapRect) -> f32 {
    TILE_RADIUS.min(r.w.min(r.h) * 0.2)
}

/// True when the rect's item, or any folder joined into its header, is selected.
fn is_selected(selection: &Selection, tree: &DiskTree, r: &TreemapRect) -> bool {
    let mut at = r.node_id;
    loop {
        if selection.contains(at) {
            return true;
        }
        if at == r.chain_head || at.is_none() {
            return false;
        }
        at = tree.node(at).parent;
    }
}

/// Names of the folders joined into one header, outermost first.
fn chain_label(tree: &DiskTree, r: &TreemapRect) -> String {
    let mut names = vec![tree.name(r.node_id)];
    let mut at = r.node_id;
    while at != r.chain_head {
        at = tree.node(at).parent;
        names.push(tree.name(at));
    }
    names.reverse();
    names.join(" / ")
}

fn show_legend(ui: &mut Ui<'_>, lang: Lang) {
    let theme = ui.theme();
    ui.row().w_fill().h(26).px(6).gap(14).children(|ui| {
        for category in FileCategory::ALL {
            let mark = palette::category_mark(&theme, category);
            ui.row().gap(6).children(|ui| {
                ui.canvas(8, 8).pointer_events_none().paint(move |p| {
                    p.rounded(Rect::new(0.0, 0.0, 8.0, 8.0), 2.0, mark);
                });
                ui.text(lang.category_label(category)).text_sm().muted();
            });
        }
    });
}

fn paint_folder_header(p: &mut Painter<'_>, tree: &DiskTree, r: &TreemapRect) {
    let t = *p.theme();
    let size = format_bytes(tree.node(r.chain_head).allocated_size);
    let size_w = p.measure(SIZE_FONT, &size);
    let top = r.y + (r.header_h - 15.0) * 0.5;
    p.text(
        SIZE_FONT,
        (r.x + r.w - size_w - 7.0, top + 1.0),
        &size,
        t.muted_foreground,
    );

    // When a joined path does not fit, its innermost folder is the informative part.
    let font = NAME_FONT.weight(FontWeight::MEDIUM);
    let room = r.w - size_w - 24.0;
    let full = chain_label(tree, r);
    let label = if p.measure(font, &full) <= room {
        full
    } else {
        fit_text(p, font, tree.name(r.node_id), room)
    };
    p.text(font, (r.x + 7.0, top), &label, t.foreground);
}

fn paint_tile_label(p: &mut Painter<'_>, tree: &DiskTree, r: &TreemapRect, dimmed: bool) {
    if r.w < 48.0 || r.h < 20.0 {
        return;
    }
    let t = *p.theme();
    let strength = if dimmed { 0.4 } else { 1.0 };
    let name = tree.name(r.node_id);
    if r.h < 40.0 {
        let top = (r.h - 15.0) * 0.5;
        paint_line(p, NAME_FONT, name, r, top, t.foreground.alpha(strength));
        return;
    }
    paint_line(p, NAME_FONT, name, r, 6.0, t.foreground.alpha(strength));
    let size = format_bytes(tree.node(r.node_id).allocated_size);
    if p.measure(SIZE_FONT, &size) <= r.w - 14.0 {
        let ink = t.foreground.alpha(0.72 * strength);
        paint_line(p, SIZE_FONT, &size, r, 22.0, ink);
    }
}

/// Draws one line inside `r`, shortened to fit; skipped when only a stub would remain.
fn paint_line(p: &mut Painter<'_>, font: Font, text: &str, r: &TreemapRect, top: f32, ink: Color) {
    let fitted = fit_text(p, font, text, r.w - 14.0);
    let is_stub = fitted.len() < text.len() && fitted.chars().count() < 5;
    if !fitted.is_empty() && !is_stub {
        p.text(font, (r.x + 7.0, r.y + top), &fitted, ink);
    }
}

fn stroke_inside(p: &mut Painter<'_>, rect: Rect, width: f32, color: Color) {
    let half = width * 0.5;
    let inner = Rect::new(
        rect.x + half,
        rect.y + half,
        (rect.w - width).max(0.0),
        (rect.h - width).max(0.0),
    );
    let mut path = Path::new();
    path.rounded_rect(inner, TILE_RADIUS);
    p.stroke_path(&path, StrokeStyle::new(width), color);
}

fn fit_text(p: &Painter<'_>, font: Font, text: &str, max_width: f32) -> String {
    if p.measure(font, text) <= max_width {
        return text.to_string();
    }
    let ellipsis = "…";
    let ell_w = p.measure(font, ellipsis);
    if ell_w >= max_width {
        return String::new();
    }
    let mut end = 0usize;
    for (idx, ch) in text.char_indices() {
        let next = idx + ch.len_utf8();
        if p.measure(font, &text[..next]) + ell_w > max_width {
            break;
        }
        end = next;
    }
    if end == 0 {
        return String::new();
    }
    format!("{}{ellipsis}", &text[..end])
}
