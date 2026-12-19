use cpui::{Color, CursorIcon, Font, IconName, Painter, Rect, Sizing, Ui};
use rusttree_core::{NodeId, format_bytes};

use crate::state::{AppState, open_in_explorer, rgb_to_color};
use crate::tree_view::display_node_name;

pub fn show_treemap_panel(ui: &mut Ui<'_>, state: &mut AppState) {
    let theme = ui.theme();
    let pointer = ui.pointer();

    let mut zoom_up = false;
    let mut zoom_reset = false;
    let mut zoom_to: Option<NodeId> = None;
    let mut open_explorer_path: Option<String> = None;
    let mut copy_path: Option<String> = None;

    ui.column().fill().bg(theme.background).children(|ui| {
        // Compact treemap header strip.
        ui.row()
            .w_fill()
            .h(26)
            .px(12)
            .gap(8)
            .bg(theme.surface)
            .children(|ui| {
                ui.text("Treemap").text_sm().font_medium().muted();

                if let Some(tree) = &state.tree {
                    let current_root = state.treemap_root.unwrap_or(tree.root);
                    let root_node = tree.node(current_root);
                    let name = display_node_name(tree, current_root);

                    ui.text("·").text_sm().muted();
                    ui.text(name).text_sm().font_medium().truncate();
                    ui.text(format_bytes(root_node.allocated_size))
                        .text_sm()
                        .muted()
                        .tabular_nums(true);

                    ui.spacer();

                    if current_root != tree.root {
                        if ui
                            .button("Up")
                            .ghost()
                            .small()
                            .icon(IconName::ArrowUp)
                            .clicked()
                        {
                            zoom_up = true;
                        }
                        if ui
                            .button("Reset")
                            .ghost()
                            .small()
                            .icon(IconName::RotateCcw)
                            .clicked()
                        {
                            zoom_reset = true;
                        }
                    }
                }
            });

        ui.separator();

        if state.tree.is_none() {
            ui.column()
                .fill()
                .justify_center()
                .items_center()
                .children(|ui| {
                    ui.text("Treemap appears here after scanning")
                        .text_sm()
                        .muted();
                });
            return;
        }

        // Interactive treemap canvas.
        let canvas_resp = ui
            .canvas(Sizing::FILL, Sizing::FILL)
            .track_pointer()
            .paint(|p| {
                let (w, h) = p.size();
                let t = *p.theme();
                p.rect(Rect::new(0.0, 0.0, w, h), t.background);

                if w < 4.0 || h < 4.0 {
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
                    state.treemap_layout.hit_test(lx, ly)
                } else {
                    None
                };
                state.hovered_treemap_node = hovered;

                let Some(tree) = &state.tree else {
                    return;
                };

                let label_font = Font::ui(11.0);
                let border_bg = if t.is_dark() {
                    Color::hex(0x09090b)
                } else {
                    Color::hex(0xffffff)
                };

                let mut hovered_rect: Option<Rect> = None;
                let mut selected_rect: Option<Rect> = None;

                for r in &state.treemap_layout.rects {
                    if r.w < 1.0 || r.h < 1.0 {
                        continue;
                    }
                    let tile_rect = Rect::new(r.x, r.y, r.w, r.h);
                    let base = rgb_to_color(r.color_rgb);

                    // Subtle 1px separation between tiles.
                    let inset = if r.w > 3.0 && r.h > 3.0 { 0.5 } else { 0.0 };
                    let inner = Rect::new(
                        r.x + inset,
                        r.y + inset,
                        (r.w - inset * 2.0).max(1.0),
                        (r.h - inset * 2.0).max(1.0),
                    );
                    if inset > 0.0 {
                        p.rect(tile_rect, border_bg.alpha(0.65));
                    }
                    p.rect(inner, base);

                    // Label inside tiles large enough to read cleanly.
                    if r.w > 64.0 && r.h > 22.0 {
                        let name = tree.name(r.node_id);
                        if !name.is_empty() {
                            let max_text_w = r.w - 10.0;
                            let text_color = contrasting_text(r.color_rgb);
                            let fitted = fit_text(p, label_font, name, max_text_w);
                            if !fitted.is_empty() {
                                p.text(label_font, (r.x + 5.0, r.y + 4.0), &fitted, text_color);
                            }
                        }
                    }

                    if state.selected_node == Some(r.node_id) {
                        selected_rect = Some(tile_rect);
                    }
                    if hovered == Some(r.node_id) {
                        hovered_rect = Some(tile_rect);
                    }
                }

                // Draw crisp selection outline.
                if let Some(sr) = selected_rect {
                    draw_outline(p, sr, 2.0, t.accent);
                }
                // Draw bright hover outline on top.
                if let Some(hr) = hovered_rect {
                    let outline_color = if t.is_dark() {
                        Color::hex(0xffffff)
                    } else {
                        Color::hex(0x09090b)
                    };
                    draw_outline(p, hr, 2.0, outline_color);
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

        // Right-click context menu on treemap.
        let ctx_target = state.hovered_treemap_node.or(state.selected_node);
        if let (Some(tree), Some(target_id)) = (&state.tree, ctx_target) {
            let target_node = tree.node(target_id);
            let can_zoom_up = state.treemap_root.is_some_and(|r| r != tree.root);
            ui.context_menu(&canvas_resp).children(|ui| {
                if target_node.is_dir
                    && ui
                        .menu_item("Zoom into Folder")
                        .icon(IconName::ZoomIn)
                        .clicked()
                {
                    zoom_to = Some(target_id);
                }
                if can_zoom_up && ui.menu_item("Zoom Up").icon(IconName::ArrowUp).clicked() {
                    zoom_up = true;
                }
                if ui
                    .menu_item("Open in Explorer")
                    .icon(IconName::ExternalLink)
                    .clicked()
                {
                    open_explorer_path = Some(tree.full_path(target_id));
                }
                if ui.menu_item("Copy Path").icon(IconName::Copy).clicked() {
                    copy_path = Some(tree.full_path(target_id));
                }
            });
        }
    });

    if zoom_up {
        state.zoom_treemap_up();
    }
    if zoom_reset && let Some(tree) = &state.tree {
        let root = tree.root;
        state.treemap_root = Some(root);
        state.selected_node = Some(root);
        state.invalidate_treemap();
    }
    if let Some(id) = zoom_to {
        state.zoom_treemap(id);
    }
    if let Some(path) = open_explorer_path {
        open_in_explorer(&path);
    }
    if let Some(path) = copy_path {
        ui.copy_text(&path);
        state.set_notice("Copied path to clipboard");
    }
}

fn draw_outline(p: &mut Painter<'_>, rect: Rect, thickness: f32, color: Color) {
    let t = thickness.min(rect.w * 0.5).min(rect.h * 0.5);
    if t <= 0.0 {
        return;
    }
    // Top
    p.rect(Rect::new(rect.x, rect.y, rect.w, t), color);
    // Bottom
    p.rect(Rect::new(rect.x, rect.y + rect.h - t, rect.w, t), color);
    // Left
    p.rect(Rect::new(rect.x, rect.y + t, t, (rect.h - 2.0 * t).max(0.0)), color);
    // Right
    p.rect(
        Rect::new(
            rect.x + rect.w - t,
            rect.y + t,
            t,
            (rect.h - 2.0 * t).max(0.0),
        ),
        color,
    );
}

fn contrasting_text(rgb: u32) -> Color {
    let r = ((rgb >> 16) & 0xff) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xff) as f32 / 255.0;
    let b = (rgb & 0xff) as f32 / 255.0;
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    if luma > 0.58 {
        Color::hex(0x09090b)
    } else {
        Color::hex(0xfafafa)
    }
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
