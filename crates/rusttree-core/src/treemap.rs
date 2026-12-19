use crate::{DiskTree, NodeId};

#[derive(Debug, Clone, Copy)]
pub struct TreemapRect {
    pub node_id: NodeId,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color_rgb: u32,
    pub depth: u8,
    /// True when this directory rect has children laid out inside it below `header_h`.
    pub is_container: bool,
    /// Reserved top header strip height (in px) for container directories so labels never overlap children.
    pub header_h: f32,
}

#[derive(Debug, Clone, Default)]
pub struct TreemapLayout {
    pub rects: Vec<TreemapRect>,
}

const MAX_DEPTH: u8 = 3;
const MIN_RECT_DIM: f32 = 5.0;
const MIN_CONTAINER_W: f32 = 86.0;
const MIN_CONTAINER_H: f32 = 44.0;
const CONTAINER_HEADER_H: f32 = 18.0;
const CONTAINER_PAD: f32 = 2.0;
const SIBLING_GAP: f32 = 1.5;

impl TreemapLayout {
    pub fn compute(
        tree: &DiskTree,
        root: NodeId,
        width: f32,
        height: f32,
        max_rects: usize,
    ) -> Self {
        if width <= 0.0
            || height <= 0.0
            || max_rects == 0
            || root.is_none()
            || tree.node_count() == 0
            || root.index() >= tree.node_count()
        {
            return Self::default();
        }

        let mut rects = Vec::with_capacity(max_rects.min(4096));
        layout_children(
            tree,
            root,
            0.0,
            0.0,
            width,
            height,
            0,
            max_rects,
            &mut rects,
        );
        Self { rects }
    }

    /// Returns the deepest / most specific `NodeId` containing `(x, y)`.
    pub fn hit_test(&self, x: f32, y: f32) -> Option<NodeId> {
        for r in self.rects.iter().rev() {
            if x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h {
                return Some(r.node_id);
            }
        }
        None
    }
}

#[inline]
fn node_weight(tree: &DiskTree, id: NodeId) -> f64 {
    let n = tree.node(id);
    if n.allocated_size > 0 {
        n.allocated_size as f64
    } else {
        n.logical_size as f64
    }
}

#[allow(clippy::too_many_arguments)]
fn layout_children(
    tree: &DiskTree,
    parent: NodeId,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    depth: u8,
    max_rects: usize,
    out: &mut Vec<TreemapRect>,
) {
    if w < MIN_RECT_DIM || h < MIN_RECT_DIM || out.len() >= max_rects {
        return;
    }

    let mut items: Vec<(NodeId, f64)> = tree
        .children(parent)
        .into_iter()
        .filter_map(|id| {
            let weight = node_weight(tree, id);
            if weight > 0.0 {
                Some((id, weight))
            } else {
                None
            }
        })
        .collect();

    if items.is_empty() {
        return;
    }

    // Sort descending by weight for optimal squarified aspect ratios.
    items.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));

    let total_weight: f64 = items.iter().map(|(_, wt)| *wt).sum();
    if total_weight <= 0.0 {
        return;
    }

    let total_area = (w as f64) * (h as f64);
    let scale = total_area / total_weight;

    // Convert weights to target areas in px^2.
    for (_, wt) in &mut items {
        *wt *= scale;
    }

    let mut rx = x as f64;
    let mut ry = y as f64;
    let mut rw = w as f64;
    let mut rh = h as f64;

    let mut idx = 0usize;
    let mut row: Vec<(NodeId, f64)> = Vec::new();
    let mut laid_out: Vec<(NodeId, f32, f32, f32, f32)> = Vec::with_capacity(items.len());

    while idx < items.len() && rw >= 1.0 && rh >= 1.0 {
        row.clear();
        let short_side = rw.min(rh);
        if short_side <= 0.0 {
            break;
        }

        let mut row_sum = items[idx].1;
        let mut row_max = items[idx].1;
        let mut row_min = items[idx].1;
        row.push(items[idx]);
        idx += 1;

        while idx < items.len() {
            let cand = items[idx].1;
            let cur_worst = worst_ratio(row_sum, row_max, row_min, short_side);
            let next_sum = row_sum + cand;
            let next_max = row_max.max(cand);
            let next_min = row_min.min(cand);
            let next_worst = worst_ratio(next_sum, next_max, next_min, short_side);

            if next_worst <= cur_worst {
                row.push(items[idx]);
                row_sum = next_sum;
                row_max = next_max;
                row_min = next_min;
                idx += 1;
            } else {
                break;
            }
        }

        if row_sum <= 0.0 {
            continue;
        }

        if rw >= rh {
            // Vertical strip along the left edge.
            let strip_w = (row_sum / rh).min(rw);
            let mut cy = ry;
            for (k, &(nid, area)) in row.iter().enumerate() {
                let item_h = if k + 1 == row.len() {
                    (ry + rh - cy).max(0.0)
                } else {
                    (area / strip_w).min((ry + rh - cy).max(0.0))
                };
                if let Some((px, py, pw, ph)) = inset_rect(rx, cy, strip_w, item_h, x, y, w, h) {
                    laid_out.push((nid, px, py, pw, ph));
                }
                cy += item_h;
            }
            rx += strip_w;
            rw = (rw - strip_w).max(0.0);
        } else {
            // Horizontal strip along the top edge.
            let strip_h = (row_sum / rw).min(rh);
            let mut cx = rx;
            for (k, &(nid, area)) in row.iter().enumerate() {
                let item_w = if k + 1 == row.len() {
                    (rx + rw - cx).max(0.0)
                } else {
                    (area / strip_h).min((rx + rw - cx).max(0.0))
                };
                if let Some((px, py, pw, ph)) = inset_rect(cx, ry, item_w, strip_h, x, y, w, h) {
                    laid_out.push((nid, px, py, pw, ph));
                }
                cx += item_w;
            }
            ry += strip_h;
            rh = (rh - strip_h).max(0.0);
        }
    }

    for (nid, cx, cy, cw, ch) in laid_out {
        if out.len() >= max_rects {
            break;
        }
        if cw < MIN_RECT_DIM || ch < MIN_RECT_DIM {
            continue;
        }

        let node = tree.node(nid);
        let color_rgb = tree.color_for_node(nid);
        let will_subdivide = node.is_dir
            && !node.first_child.is_none()
            && depth + 1 < MAX_DEPTH
            && cw >= MIN_CONTAINER_W
            && ch >= MIN_CONTAINER_H
            && out.len() + 1 < max_rects;

        let header_h = if will_subdivide {
            CONTAINER_HEADER_H
        } else {
            0.0
        };

        out.push(TreemapRect {
            node_id: nid,
            x: cx,
            y: cy,
            w: cw,
            h: ch,
            color_rgb,
            depth,
            is_container: will_subdivide,
            header_h,
        });

        if will_subdivide {
            let inner_x = cx + CONTAINER_PAD;
            let inner_y = cy + header_h + 1.0;
            let inner_w = cw - CONTAINER_PAD * 2.0;
            let inner_h = ch - header_h - CONTAINER_PAD - 1.0;
            if inner_w >= MIN_RECT_DIM && inner_h >= MIN_RECT_DIM {
                layout_children(
                    tree,
                    nid,
                    inner_x,
                    inner_y,
                    inner_w,
                    inner_h,
                    depth + 1,
                    max_rects,
                    out,
                );
            }
        }
    }
}

#[inline]
fn worst_ratio(sum: f64, max_a: f64, min_a: f64, side: f64) -> f64 {
    if min_a <= 0.0 || sum <= 0.0 || side <= 0.0 {
        return f64::INFINITY;
    }
    let s2 = side * side;
    let sum2 = sum * sum;
    ((s2 * max_a) / sum2).max(sum2 / (s2 * min_a))
}

/// Applies subtle 1px sibling separation (0.5px per side) while strictly keeping
/// the rect inside the container bounds `[bx, bx + bw] x [by, by + bh]`.
#[inline]
#[allow(clippy::too_many_arguments)]
fn inset_rect(
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    bx: f32,
    by: f32,
    bw: f32,
    bh: f32,
) -> Option<(f32, f32, f32, f32)> {
    let half = (SIBLING_GAP * 0.5) as f64;
    let mut x0 = x + half;
    let mut y0 = y + half;
    let mut x1 = x + w - half;
    let mut y1 = y + h - half;

    let min_x = bx as f64;
    let min_y = by as f64;
    let max_x = (bx + bw) as f64;
    let max_y = (by + bh) as f64;

    x0 = x0.clamp(min_x, max_x);
    y0 = y0.clamp(min_y, max_y);
    x1 = x1.clamp(x0, max_x);
    y1 = y1.clamp(y0, max_y);

    let rw = (x1 - x0) as f32;
    let rh = (y1 - y0) as f32;
    if rw <= 0.0 || rh <= 0.0 {
        None
    } else {
        Some((x0 as f32, y0 as f32, rw, rh))
    }
}
