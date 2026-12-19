use cpui::{
    Color, CursorIcon, Font, FontWeight, IconName, Painter, Path, Rect, Sizing, StrokeStyle, Ui,
};
use rusttree_core::{NodeId, format_bytes};

use crate::state::{AppState, open_in_explorer, rgb_to_color};
use crate::tree_view::display_node_name;

const CONTENT_PX: f32 = 16.0;
const CARD_PAD: f32 = 6.0;
const CARD_RADIUS: f32 = 8.0;

pub fn show_treemap_panel(ui: &mut Ui<'_>, state: &mut AppState) {
    let theme = ui.theme();
    let pointer = ui.pointer();
    let lang = state.lang;
    let tr = lang.tr();

    let mut zoom_up = false;
    let mut zoom_reset = false;
    let mut zoom_to: Option<NodeId> = None;
    let mut open_explorer_path: Option<String> = None;
    let mut copy_path: Option<String> = None;

    ui.column()
        .fill()
        .bg(theme.background)
        .children(|ui| {
            // Compact treemap header with live hover readout & zoom controls.
            ui.row()
                .w_fill()
                .h(30)
                .px(CONTENT_PX)
                .gap(8)
                .bg(theme.background)
                .children(|ui| {
                    if let Some(tree) = &state.tree {
                        let current_root = state.treemap_root.unwrap_or(tree.root);
                        let root_node = tree.node(current_root);
                        let root_name = display_node_name(tree, current_root, lang);

                        ui.text(root_name).text_sm().font_medium().truncate();
                        ui.text("·").text_sm().muted();
                        ui.text(format_bytes(root_node.allocated_size))
                            .text_sm()
                            .muted()
                            .tabular_nums(true);

                        // Crisp live hover readout so even tiny 8px tiles are effortlessly readable.
                        if let Some(hid) = state.hovered_treemap_node
                            && hid.index() < tree.node_count()
                            && hid != current_root
                        {
                            let hnode = tree.node(hid);
                            let hname = display_node_name(tree, hid, lang);
                            let hcolor = rgb_to_color(tree.color_for_node(hid));
                            let denom = root_node.allocated_size.max(1) as f64;
                            let pct = (hnode.allocated_size as f64 / denom * 100.0).clamp(0.0, 100.0);

                            ui.text("›").text_sm().muted();
                            ui.canvas(7, 7).pointer_events_none().paint(|p| {
                                p.rounded(Rect::new(0.0, 0.0, 7.0, 7.0), 3.5, hcolor);
                            });
                            ui.text(hname)
                                .text_sm()
                                .font_medium()
                                .truncate();
                            ui.text("·").text_sm().muted();
                            ui.text(format_bytes(hnode.allocated_size))
                                .text_sm()
                                .tabular_nums(true);
                            ui.text(format_args!("({pct:.1}%)"))
                                .text_sm()
                                .muted()
                                .tabular_nums(true);
                        }

                        ui.spacer();

                        if current_root != tree.root {
                            if ui
                                .button(tr.treemap_up)
                                .ghost()
                                .small()
                                .icon(IconName::ArrowUp)
                                .clicked()
                            {
                                zoom_up = true;
                            }
                            if ui
                                .button(tr.treemap_reset)
                                .ghost()
                                .small()
                                .icon(IconName::RotateCcw)
                                .clicked()
                            {
                                zoom_reset = true;
                            }
                        }
                    } else {
                        ui.text(tr.treemap_title).text_sm().font_medium().muted();
                    }
                });

            // Framed data-viz card container with equal 16px left/right margins and 10px bottom margin.
            ui.row()
                .fill()
                .px(CONTENT_PX)
                .children(|ui| {
                    ui.column()
                        .fill()
                        .children(|ui| {
                            if state.tree.is_none() {
                                ui.canvas(Sizing::FILL, Sizing::FILL)
                                    .pointer_events_none()
                                    .paint(|p| {
                                        let (w, h) = p.size();
                                        let t = *p.theme();
                                        let card_h = (h - 10.0).max(0.0);
                                        if w > 4.0 && card_h > 4.0 {
                                            let card = Rect::new(0.5, 0.5, w - 1.0, card_h - 1.0);
                                            p.rounded(card, CARD_RADIUS, t.surface);
                                            stroke_rounded_rect(p, card, CARD_RADIUS, 1.0, t.border);

                                            let font = Font::ui(12.5);
                                            let tw = p.measure(font, tr.treemap_empty);
                                            p.text(
                                                font,
                                                ((w - tw) * 0.5, (card_h - 16.0) * 0.5),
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

                                    let card_h = (h - 10.0).max(0.0);
                                    if w < 16.0 || card_h < 16.0 {
                                        return;
                                    }

                                    let card = Rect::new(0.5, 0.5, w - 1.0, card_h - 1.0);
                                    let dark = t.is_dark();
                                    let card_ground = if dark {
                                        Color::hex(0x111114)
                                    } else {
                                        Color::hex(0xe4e4e7)
                                    };
                                    p.rounded(card, CARD_RADIUS, card_ground);

                                    let inner_x = CARD_PAD;
                                    let inner_y = CARD_PAD;
                                    let inner_w = (w - CARD_PAD * 2.0).max(0.0);
                                    let inner_h = (card_h - CARD_PAD * 2.0).max(0.0);

                                    state.ensure_treemap_layout(inner_w, inner_h);

                                    // Resolve hovered tile in the same frame for zero-lag highlight.
                                    let resp = p.response();
                                    let hovered = if resp.hovered()
                                        && let Some((px, py)) = pointer
                                    {
                                        let r = resp.rect();
                                        let lx = px - r.x - inner_x;
                                        let ly = py - r.y - inner_y;
                                        if lx >= 0.0 && ly >= 0.0 && lx < inner_w && ly < inner_h {
                                            state.treemap_layout.hit_test(lx, ly)
                                        } else {
                                            None
                                        }
                                    } else {
                                        None
                                    };
                                    state.hovered_treemap_node = hovered;

                                    let Some(tree) = &state.tree else {
                                        stroke_rounded_rect(p, card, CARD_RADIUS, 1.0, t.border);
                                        return;
                                    };

                                    let folder_title_font =
                                        Font::ui(11.5).weight(FontWeight::MEDIUM);
                                    let folder_size_font = Font::ui(10.5).tabular_nums();
                                    let leaf_title_font =
                                        Font::ui(11.5).weight(FontWeight::MEDIUM);
                                    let leaf_single_font =
                                        Font::ui(11.0).weight(FontWeight::MEDIUM);
                                    let leaf_size_font = Font::ui(10.5).tabular_nums();

                                    let mut hovered_outline: Option<(Rect, f32)> = None;
                                    let mut selected_outline: Option<(Rect, f32)> = None;
                                    let mut ext_match_outlines: Vec<(Rect, f32)> = Vec::new();

                                    for r in &state.treemap_layout.rects {
                                        if r.w < 1.0 || r.h < 1.0 {
                                            continue;
                                        }
                                        let rx = inner_x + r.x;
                                        let ry = inner_y + r.y;
                                        let tile_rect = Rect::new(rx, ry, r.w, r.h);
                                        let is_hovered = hovered == Some(r.node_id);
                                        let is_selected = state.selected_node == Some(r.node_id);
                                        let base = rgb_to_color(r.color_rgb);

                                        if r.is_container {
                                            let radius = 4.0;
                                            let mut container_bg = match (dark, r.depth) {
                                                (true, 0) => Color::hex(0x18181b),
                                                (true, _) => Color::hex(0x202024),
                                                (false, 0) => Color::hex(0xf4f4f5),
                                                (false, _) => Color::hex(0xe8e8ec),
                                            };
                                            if is_hovered {
                                                container_bg = container_bg.mix(
                                                    if dark {
                                                        Color::hex(0xffffff)
                                                    } else {
                                                        Color::hex(0x09090b)
                                                    },
                                                    0.06,
                                                );
                                            }
                                            p.rounded(tile_rect, radius, container_bg);
                                            stroke_rounded_rect(
                                                p,
                                                Rect::new(
                                                    rx + 0.5,
                                                    ry + 0.5,
                                                    (r.w - 1.0).max(0.0),
                                                    (r.h - 1.0).max(0.0),
                                                ),
                                                radius,
                                                1.0,
                                                t.border,
                                            );

                                            // Reserved top header strip (`r.header_h` = 20px) — never overlaps children.
                                            let header_h = r.header_h.max(18.0);
                                            let dot_y = ry + (header_h - 6.0) * 0.5;
                                            p.rounded(
                                                Rect::new(rx + 6.0, dot_y, 6.0, 6.0),
                                                3.0,
                                                base,
                                            );

                                            let mut right_reserved = 6.0;
                                            if r.w >= 145.0 {
                                                let size_str = format_bytes(
                                                    tree.node(r.node_id).allocated_size,
                                                );
                                                let sw = p.measure(folder_size_font, &size_str);
                                                let sx = rx + r.w - sw - 7.0;
                                                let sy = ry + (header_h - 13.0) * 0.5;
                                                p.text(
                                                    folder_size_font,
                                                    (sx, sy),
                                                    &size_str,
                                                    t.muted_foreground,
                                                );
                                                right_reserved = sw + 15.0;
                                            }

                                            let name = tree.name(r.node_id);
                                            let max_name_w = r.w - 17.0 - right_reserved;
                                            if !name.is_empty() && max_name_w > 16.0 {
                                                let fitted = fit_text(
                                                    p,
                                                    folder_title_font,
                                                    name,
                                                    max_name_w,
                                                );
                                                if !fitted.is_empty() {
                                                    let ty = ry + (header_h - 14.5) * 0.5;
                                                    p.text(
                                                        folder_title_font,
                                                        (rx + 17.0, ty),
                                                        &fitted,
                                                        t.foreground,
                                                    );
                                                }
                                            }

                                            if is_selected {
                                                selected_outline = Some((tile_rect, radius));
                                            }
                                            if is_hovered {
                                                hovered_outline = Some((tile_rect, radius));
                                            }
                                        } else {
                                            let radius = if r.w >= 10.0 && r.h >= 10.0 {
                                                2.5
                                            } else {
                                                1.0
                                            };
                                            let node = tree.node(r.node_id);
                                            let highlight_state =
                                                state.highlighted_ext.map(|target_ext| {
                                                    !node.is_dir && node.ext_id == target_ext
                                                });
                                            let is_dimmed = highlight_state == Some(false);
                                            let is_ext_match = highlight_state == Some(true);

                                            // Full, vivid tile color; dim non-matching tiles when filtering by extension.
                                            let mut fill = if is_dimmed {
                                                base.alpha(0.16)
                                            } else {
                                                base
                                            };
                                            if is_hovered && !is_dimmed {
                                                fill = fill.mix(Color::hex(0xffffff), 0.14);
                                            }

                                            p.rounded(tile_rect, radius, fill);

                                            // Tactile cushion/bevel depth: 1px light top/left, 1px dark bottom/right.
                                            if !is_dimmed && r.w >= 4.0 && r.h >= 4.0 {
                                                let hi = Color::hex(0xffffff).alpha(0.24);
                                                let lo = Color::hex(0x000000).alpha(0.32);
                                                let inset =
                                                    radius.min(r.w * 0.25).min(r.h * 0.25);
                                                p.line(
                                                    (rx + inset, ry + 0.5),
                                                    (rx + r.w - inset, ry + 0.5),
                                                    1.0,
                                                    hi,
                                                );
                                                p.line(
                                                    (rx + 0.5, ry + inset),
                                                    (rx + 0.5, ry + r.h - inset),
                                                    1.0,
                                                    hi,
                                                );
                                                p.line(
                                                    (rx + inset, ry + r.h - 0.5),
                                                    (rx + r.w - inset, ry + r.h - 0.5),
                                                    1.0,
                                                    lo,
                                                );
                                                p.line(
                                                    (rx + r.w - 0.5, ry + inset),
                                                    (rx + r.w - 0.5, ry + r.h - inset),
                                                    1.0,
                                                    lo,
                                                );
                                            }

                                            // Readable 2-line or single-line typography (skip when dimmed).
                                            if !is_dimmed {
                                                let ink = contrasting_text_color(fill);
                                                let name = tree.name(r.node_id);
                                                if r.w >= 72.0 && r.h >= 36.0 {
                                                    let max_w = r.w - 12.0;
                                                    if !name.is_empty() {
                                                        let fitted = fit_text(
                                                            p,
                                                            leaf_title_font,
                                                            name,
                                                            max_w,
                                                        );
                                                        if !fitted.is_empty() {
                                                            p.text(
                                                                leaf_title_font,
                                                                (rx + 6.0, ry + 5.0),
                                                                &fitted,
                                                                ink.alpha(0.96),
                                                            );
                                                        }
                                                    }
                                                    let size_str =
                                                        format_bytes(node.allocated_size);
                                                    let fitted_sz = fit_text(
                                                        p,
                                                        leaf_size_font,
                                                        &size_str,
                                                        max_w,
                                                    );
                                                    if !fitted_sz.is_empty() {
                                                        p.text(
                                                            leaf_size_font,
                                                            (rx + 6.0, ry + 20.5),
                                                            &fitted_sz,
                                                            ink.alpha(0.84),
                                                        );
                                                    }
                                                } else if r.w >= 50.0
                                                    && r.h >= 19.0
                                                    && !name.is_empty()
                                                {
                                                    let max_w = r.w - 10.0;
                                                    let fitted = fit_text(
                                                        p,
                                                        leaf_single_font,
                                                        name,
                                                        max_w,
                                                    );
                                                    if !fitted.is_empty() {
                                                        let ty =
                                                            ry + ((r.h - 14.0) * 0.5).max(2.0);
                                                        p.text(
                                                            leaf_single_font,
                                                            (rx + 5.0, ty),
                                                            &fitted,
                                                            ink.alpha(0.95),
                                                        );
                                                    }
                                                }
                                            }

                                            if is_ext_match {
                                                ext_match_outlines.push((tile_rect, radius));
                                            }
                                            if is_selected {
                                                selected_outline = Some((tile_rect, radius));
                                            }
                                            if is_hovered {
                                                hovered_outline = Some((tile_rect, radius));
                                            }
                                        }
                                    }

                                    // Crisp bright outlines for highlighted extension matches.
                                    let match_stroke = Color::hex(0xffffff).alpha(0.92);
                                    for (mr, rad) in ext_match_outlines {
                                        stroke_rounded_rect(p, mr, rad, 1.5, match_stroke);
                                    }

                                    // Crisp 2px accent rounded outline for selected tile.
                                    if let Some((sr, rad)) = selected_outline {
                                        stroke_rounded_rect(p, sr, rad, 2.0, t.accent);
                                    }
                                    // Crisp 2px high-contrast rounded outline for hovered tile on top.
                                    if let Some((hr, rad)) = hovered_outline {
                                        let hover_stroke = if dark {
                                            Color::hex(0xffffff)
                                        } else {
                                            Color::hex(0x18181b)
                                        };
                                        stroke_rounded_rect(p, hr, rad, 2.0, hover_stroke);
                                    }

                                    // Outer card border.
                                    stroke_rounded_rect(p, card, CARD_RADIUS, 1.0, t.border);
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
                                } else if !node.parent.is_none()
                                    && state.treemap_root != Some(node.parent)
                                {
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
                                let can_zoom_up =
                                    state.treemap_root.is_some_and(|r| r != tree.root);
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
                });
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

fn contrasting_text_color(color: Color) -> Color {
    let luma = 0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b;
    if luma > 0.56 {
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
