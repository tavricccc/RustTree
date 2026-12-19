use cpui::{
    Color, CursorIcon, Font, FontWeight, IconName, Painter, Path, Rect, Sizing, StrokeStyle, Ui,
};
use rusttree_core::{NodeId, format_bytes};

use crate::state::{AppState, open_in_explorer, rgb_to_color};

const DARK_INK: Color = Color::hex(0x09090b);

pub fn show_treemap_panel(ui: &mut Ui<'_>, state: &mut AppState) {
    let theme = ui.theme();
    let pointer = ui.pointer();
    let lang = state.lang;
    let tr = lang.tr();

    let mut zoom_up = false;
    let mut zoom_to: Option<NodeId> = None;
    let mut open_explorer_path: Option<String> = None;
    let mut copy_path: Option<String> = None;

    ui.column()
        .fill()
        .px(16)
        .py(8)
        .bg(theme.background)
        .children(|ui| {
            if state.tree.is_none() {
                ui.canvas(Sizing::FILL, Sizing::FILL)
                    .pointer_events_none()
                    .paint(|p| {
                        let (w, h) = p.size();
                        let t = *p.theme();
                        p.rect(Rect::new(0.0, 0.0, w, h), t.background);
                        if w > 16.0 && h > 16.0 {
                            let font = Font::ui(12.5);
                            let tw = p.measure(font, tr.treemap_empty);
                            p.text(
                                font,
                                ((w - tw) * 0.5, (h - 16.0) * 0.5),
                                tr.treemap_empty,
                                t.muted_foreground,
                            );
                        }
                    });
                return;
            }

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

                    let dark = t.is_dark();
                    let container_fill = if dark {
                        Color::hex(0x1c1c1f)
                    } else {
                        Color::hex(0xf4f4f5)
                    };
                    let other_fill = if dark {
                        Color::hex(0x3f3f46)
                    } else {
                        Color::hex(0xd4d4d8)
                    };
                    let outline_color = if dark {
                        Color::hex(0xffffff)
                    } else {
                        DARK_INK
                    };

                    let folder_title_font = Font::ui(11.5).weight(FontWeight::MEDIUM);
                    let folder_size_font = Font::ui(10.5).tabular_nums();
                    let leaf_title_font = Font::ui(11.5).weight(FontWeight::MEDIUM);
                    let leaf_single_font = Font::ui(11.0).weight(FontWeight::MEDIUM);
                    let leaf_size_font = Font::ui(10.5).tabular_nums();
                    let other_font = Font::ui(10.5);

                    let mut hovered_outline: Option<(Rect, f32)> = None;
                    let mut selected_outline: Option<(Rect, f32)> = None;

                    for r in &state.treemap_layout.rects {
                        if r.w < 1.0 || r.h < 1.0 {
                            continue;
                        }
                        let tile_rect = Rect::new(r.x, r.y, r.w, r.h);
                        let is_hovered = hovered == Some(r.node_id);
                        let is_selected = state.selected_node == Some(r.node_id);

                        if r.is_container {
                            let radius = 3.0;
                            p.rounded(tile_rect, radius, container_fill);

                            // ONLY draw folder header when layout reserved a header strip.
                            if r.header_h > 0.0 {
                                let header_h = r.header_h;
                                let mut right_reserved = 6.0;
                                if r.w >= 145.0 {
                                    let size_str =
                                        format_bytes(tree.node(r.node_id).allocated_size);
                                    let sw = p.measure(folder_size_font, &size_str);
                                    let sx = r.x + r.w - sw - 6.0;
                                    let sy = r.y + (header_h - 13.0) * 0.5;
                                    p.text(
                                        folder_size_font,
                                        (sx, sy),
                                        &size_str,
                                        t.muted_foreground,
                                    );
                                    right_reserved = sw + 14.0;
                                }

                                let name = tree.name(r.node_id);
                                let max_name_w = r.w - 6.0 - right_reserved;
                                if !name.is_empty() && max_name_w > 16.0 {
                                    let fitted =
                                        fit_text(p, folder_title_font, name, max_name_w);
                                    if !fitted.is_empty() {
                                        let ty = r.y + (header_h - 14.5) * 0.5;
                                        p.text(
                                            folder_title_font,
                                            (r.x + 6.0, ty),
                                            &fitted,
                                            t.foreground,
                                        );
                                    }
                                }
                            }

                            if is_selected {
                                selected_outline = Some((tile_rect, radius));
                            }
                            if is_hovered {
                                hovered_outline = Some((tile_rect, radius));
                            }
                        } else if r.other_count > 0 {
                            let radius = if r.w.min(r.h) < 12.0 { 0.0 } else { 2.0 };
                            let is_dimmed = state.highlighted_ext.is_some();
                            let fill = if is_dimmed {
                                other_fill.alpha(0.12)
                            } else {
                                other_fill
                            };
                            p.rounded(tile_rect, radius, fill);

                            if !is_dimmed && r.w >= 64.0 && r.h >= 20.0 {
                                let label = lang.format_other_items(r.other_count);
                                let max_w = r.w - 10.0;
                                let fitted = fit_text(p, other_font, &label, max_w);
                                if !fitted.is_empty() {
                                    let ty = r.y + ((r.h - 13.0) * 0.5).max(2.0);
                                    p.text(
                                        other_font,
                                        (r.x + 5.0, ty),
                                        &fitted,
                                        t.muted_foreground,
                                    );
                                }
                            }
                        } else {
                            let radius = if r.w.min(r.h) < 12.0 { 0.0 } else { 2.0 };
                            let base = rgb_to_color(r.color_rgb);
                            let is_dimmed = state
                                .highlighted_ext
                                .is_some_and(|target_ext| !tree.node_matches_ext(r.node_id, target_ext));

                            let mut fill = if is_dimmed {
                                base.alpha(0.12)
                            } else {
                                base
                            };
                            if is_hovered && !is_dimmed {
                                fill = fill.mix(Color::hex(0xffffff), 0.10);
                            }

                            p.rounded(tile_rect, radius, fill);

                            // High-contrast dark ink on leaf tiles (skip when dimmed).
                            if !is_dimmed {
                                let node = tree.node(r.node_id);
                                let name = tree.name(r.node_id);
                                if r.w >= 72.0 && r.h >= 36.0 {
                                    let max_w = r.w - 12.0;
                                    if !name.is_empty() {
                                        let fitted =
                                            fit_text(p, leaf_title_font, name, max_w);
                                        if !fitted.is_empty() {
                                            p.text(
                                                leaf_title_font,
                                                (r.x + 6.0, r.y + 5.0),
                                                &fitted,
                                                DARK_INK.alpha(0.95),
                                            );
                                        }
                                    }
                                    let size_str = format_bytes(node.allocated_size);
                                    let fitted_sz =
                                        fit_text(p, leaf_size_font, &size_str, max_w);
                                    if !fitted_sz.is_empty() {
                                        p.text(
                                            leaf_size_font,
                                            (r.x + 6.0, r.y + 20.5),
                                            &fitted_sz,
                                            DARK_INK.alpha(0.78),
                                        );
                                    }
                                } else if r.w >= 50.0 && r.h >= 19.0 && !name.is_empty() {
                                    let max_w = r.w - 10.0;
                                    let fitted =
                                        fit_text(p, leaf_single_font, name, max_w);
                                    if !fitted.is_empty() {
                                        let ty = r.y + ((r.h - 14.0) * 0.5).max(2.0);
                                        p.text(
                                            leaf_single_font,
                                            (r.x + 5.0, ty),
                                            &fitted,
                                            DARK_INK.alpha(0.95),
                                        );
                                    }
                                }
                            }

                            if is_selected {
                                selected_outline = Some((tile_rect, radius));
                            }
                            if is_hovered {
                                hovered_outline = Some((tile_rect, radius));
                            }
                        }
                    }

                    // Crisp high-contrast outline for selection and hover only.
                    if let Some((sr, rad)) = selected_outline {
                        stroke_rounded_rect(p, sr, rad, 2.0, outline_color);
                    }
                    if let Some((hr, rad)) = hovered_outline {
                        stroke_rounded_rect(p, hr, rad, 1.5, outline_color);
                    }
                });

            if canvas_resp.hovered() && state.hovered_treemap_node.is_some() {
                ui.set_cursor(CursorIcon::Pointer);
            }

            // Click / double-click handling.
            if canvas_resp.double_clicked()
                && let Some(hit_id) = state.hovered_treemap_node
                && let Some(tree) = &state.tree
            {
                state.selected_node = Some(hit_id);
                let node = tree.node(hit_id);
                if node.is_dir {
                    zoom_to = Some(hit_id);
                } else if !node.parent.is_none() && state.treemap_root != Some(node.parent) {
                    zoom_to = Some(node.parent);
                }
            } else if (canvas_resp.clicked() || canvas_resp.secondary_clicked())
                && let Some(hit_id) = state.hovered_treemap_node
            {
                state.selected_node = Some(hit_id);
            }

            // Right-click localized context menu on treemap.
            let ctx_target = state.hovered_treemap_node.or(state.selected_node);
            if let (Some(tree), Some(target_id)) = (&state.tree, ctx_target) {
                let target_node = tree.node(target_id);
                let can_zoom_up = state.treemap_root.is_some_and(|r| r != tree.root);
                ui.context_menu(&canvas_resp).children(|ui| {
                    if target_node.is_dir
                        && ui
                            .menu_item(tr.menu_zoom)
                            .icon(IconName::ZoomIn)
                            .clicked()
                    {
                        zoom_to = Some(target_id);
                    }
                    if can_zoom_up
                        && ui
                            .menu_item(tr.menu_zoom_up)
                            .icon(IconName::ArrowUp)
                            .clicked()
                    {
                        zoom_up = true;
                    }
                    if ui
                        .menu_item(tr.menu_open_explorer)
                        .icon(IconName::ExternalLink)
                        .clicked()
                    {
                        open_explorer_path = Some(tree.full_path(target_id));
                    }
                    if ui
                        .menu_item(tr.menu_copy_path)
                        .icon(IconName::Copy)
                        .clicked()
                    {
                        copy_path = Some(tree.full_path(target_id));
                    }
                });
            }
        });

    if zoom_up {
        state.zoom_treemap_up();
    }
    if let Some(id) = zoom_to {
        state.zoom_treemap(id);
    }
    if let Some(path) = open_explorer_path {
        open_in_explorer(&path);
    }
    if let Some(path) = copy_path {
        ui.copy_text(&path);
        state.set_notice(state.lang.tr().notice_copied);
    }
}

fn stroke_rounded_rect(p: &mut Painter<'_>, rect: Rect, radius: f32, width: f32, color: Color) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let mut path = Path::new();
    path.rounded_rect(rect, radius);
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
