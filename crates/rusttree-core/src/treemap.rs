use std::cmp::Ordering;
use std::collections::BinaryHeap;

use crate::{DiskTree, NodeId};

#[derive(Debug, Clone, Copy)]
pub struct TreemapRect {
    pub node_id: NodeId,
    /// First folder of a joined chain such as `Users / name`; equals `node_id` when not joined.
    pub chain_head: NodeId,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub depth: u8,
    /// True when this directory rect has children laid out inside it below `header_h`.
    pub is_container: bool,
    /// Reserved top header strip height (in px) for container directories (`0.0` for tiles).
    pub header_h: f32,
    /// Non-zero when this tile aggregates tiny skipped items under `node_id` (the parent directory).
    pub other_count: u32,
}

#[derive(Debug, Clone, Default)]
pub struct TreemapLayout {
    pub rects: Vec<TreemapRect>,
}

// The map favors a few legible blocks over complete detail: zooming in reveals the rest.
const MAX_DEPTH: u8 = 4;
const MIN_RECT_DIM: f32 = 4.0;
/// A folder is only opened when its name and several readable children fit.
const MIN_SUBDIVIDE_W: f32 = 120.0;
const MIN_SUBDIVIDE_H: f32 = 84.0;
const CONTAINER_HEADER_H: f32 = 21.0;
const CONTAINER_PAD: f32 = 4.0;
const SIBLING_GAP: f32 = 2.0;
/// Items smaller than this many px^2 are merged into one "Other N items" tile.
const MIN_ITEM_AREA_PX2: f64 = 420.0;
/// A folder that is mostly tiny items says more as one solid tile than as a big "Other" block.
const MAX_OTHER_SHARE: f64 = 0.5;
/// A subfolder holding at least this share of its parent is joined with it into one header.
const CHAIN_SHARE: f64 = 0.98;

#[derive(Debug, Clone, Copy)]
struct ExpandJob {
    area: f32,
    rect_idx: usize,
    node_id: NodeId,
    inner_x: f32,
    inner_y: f32,
    inner_w: f32,
    inner_h: f32,
    depth: u8,
}

impl PartialEq for ExpandJob {
    fn eq(&self, other: &Self) -> bool {
        self.area.to_bits() == other.area.to_bits() && self.rect_idx == other.rect_idx
    }
}
impl Eq for ExpandJob {}

impl PartialOrd for ExpandJob {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ExpandJob {
    fn cmp(&self, other: &Self) -> Ordering {
        self.area
            .total_cmp(&other.area)
            .then_with(|| other.rect_idx.cmp(&self.rect_idx))
    }
}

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
        let mut heap: BinaryHeap<ExpandJob> = BinaryHeap::new();

        // Lay out root's direct children first.
        layout_children_into(
            tree, root, 0.0, 0.0, width, height, 0, max_rects, &mut rects, &mut heap,
        );

        // Best-first expansion by area: always expand the largest visible directory first
        // so the rect budget is distributed evenly across the entire disk.
        // Because parents are already pushed to `rects` before they enter `heap`,
        // every parent is strictly emitted before its children (preserving paint & hit_test order).
        while let Some(job) = heap.pop() {
            if rects.len() >= max_rects {
                break;
            }
            let before = rects.len();
            layout_children_into(
                tree,
                job.node_id,
                job.inner_x,
                job.inner_y,
                job.inner_w,
                job.inner_h,
                job.depth,
                max_rects,
                &mut rects,
                &mut heap,
            );
            // Only mark as container if children were actually emitted; otherwise leave it as a solid leaf tile.
            if rects.len() == before && job.rect_idx < rects.len() {
                rects[job.rect_idx].is_container = false;
                rects[job.rect_idx].header_h = 0.0;
            }
        }

        Self { rects }
    }

    /// Returns the deepest / most specific `NodeId` containing `(x, y)`.
    pub fn hit_test(&self, x: f32, y: f32) -> Option<NodeId> {
        self.hit_test_rect(x, y).map(|r| r.node_id)
    }

    /// Returns the deepest `TreemapRect` containing `(x, y)` (useful for detecting synthetic "other" tiles).
    pub fn hit_test_rect(&self, x: f32, y: f32) -> Option<&TreemapRect> {
        self.rects
            .iter()
            .rev()
            .find(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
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

/// Follows folders that hold little besides one subfolder down to where content branches out.
fn chain_tail(tree: &DiskTree, head: NodeId) -> NodeId {
    let mut tail = head;
    while tree.node(tail).is_dir {
        let largest = tree
            .children(tail)
            .into_iter()
            .max_by(|a, b| node_weight(tree, *a).total_cmp(&node_weight(tree, *b)));
        match largest {
            Some(child)
                if tree.node(child).is_dir
                    && node_weight(tree, child) >= node_weight(tree, tail) * CHAIN_SHARE
                    && node_weight(tree, child) > 0.0 =>
            {
                tail = child;
            }
            _ => break,
        }
    }
    tail
}

#[derive(Clone, Copy)]
struct LayoutItem {
    node_id: NodeId,
    area: f64,
    other_count: u32,
}

#[allow(clippy::too_many_arguments)]
fn layout_children_into(
    tree: &DiskTree,
    parent: NodeId,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    depth: u8,
    max_rects: usize,
    out: &mut Vec<TreemapRect>,
    heap: &mut BinaryHeap<ExpandJob>,
) {
    if w < MIN_RECT_DIM || h < MIN_RECT_DIM || out.len() >= max_rects {
        return;
    }

    let mut raw: Vec<(NodeId, f64)> = tree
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

    if raw.is_empty() {
        return;
    }

    // Sort descending by weight for optimal squarified aspect ratios.
    raw.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));

    let total_weight: f64 = raw.iter().map(|(_, wt)| *wt).sum();
    if total_weight <= 0.0 {
        return;
    }

    let total_area = (w as f64) * (h as f64);
    let scale = total_area / total_weight;

    // Convert weights to target areas in px^2 and merge tiny tail items into one
    // "Other N items" block so folders like WinSxS never leave unexplained empty holes.
    let remaining_budget = max_rects.saturating_sub(out.len());
    if remaining_budget == 0 {
        return;
    }

    let mut items: Vec<LayoutItem> = Vec::with_capacity(raw.len().min(remaining_budget));
    let mut tail_area = 0.0f64;
    let mut tail_count = 0u32;

    for (nid, wt) in raw {
        let area = wt * scale;
        let must_merge_for_budget = remaining_budget > 1 && items.len() + 1 >= remaining_budget;
        if (area < MIN_ITEM_AREA_PX2 && !items.is_empty()) || must_merge_for_budget {
            tail_area += area;
            tail_count = tail_count.saturating_add(1);
        } else {
            items.push(LayoutItem {
                node_id: nid,
                area,
                other_count: 0,
            });
        }
    }

    if tail_count > 0 && tail_area > 0.0 {
        // The map's root always opens; any other folder stays whole when little would be shown.
        if depth > 0 && tail_area > total_area * MAX_OTHER_SHARE {
            return;
        }
        let at = items.partition_point(|item| item.area >= tail_area);
        items.insert(
            at,
            LayoutItem {
                node_id: parent,
                area: tail_area,
                other_count: tail_count,
            },
        );
    }

    if items.is_empty() {
        return;
    }

    let mut rx = x as f64;
    let mut ry = y as f64;
    let mut rw = w as f64;
    let mut rh = h as f64;

    let mut idx = 0usize;
    let mut row: Vec<LayoutItem> = Vec::new();
    let mut laid_out: Vec<(LayoutItem, f32, f32, f32, f32)> = Vec::with_capacity(items.len());

    while idx < items.len() && rw >= 1.0 && rh >= 1.0 {
        row.clear();
        let short_side = rw.min(rh);
        if short_side <= 0.0 {
            break;
        }

        let mut row_sum = items[idx].area;
        let mut row_max = items[idx].area;
        let mut row_min = items[idx].area;
        row.push(items[idx]);
        idx += 1;

        while idx < items.len() {
            let cand = items[idx].area;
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
            let strip_w = (row_sum / rh).min(rw);
            let mut cy = ry;
            for (k, &item) in row.iter().enumerate() {
                let item_h = if k + 1 == row.len() {
                    (ry + rh - cy).max(0.0)
                } else {
                    (item.area / strip_w).min((ry + rh - cy).max(0.0))
                };
                if let Some((px, py, pw, ph)) = inset_rect(rx, cy, strip_w, item_h, x, y, w, h) {
                    laid_out.push((item, px, py, pw, ph));
                }
                cy += item_h;
            }
            rx += strip_w;
            rw = (rw - strip_w).max(0.0);
        } else {
            let strip_h = (row_sum / rw).min(rh);
            let mut cx = rx;
            for (k, &item) in row.iter().enumerate() {
                let item_w = if k + 1 == row.len() {
                    (rx + rw - cx).max(0.0)
                } else {
                    (item.area / strip_h).min((rx + rw - cx).max(0.0))
                };
                if let Some((px, py, pw, ph)) = inset_rect(cx, ry, item_w, strip_h, x, y, w, h) {
                    laid_out.push((item, px, py, pw, ph));
                }
                cx += item_w;
            }
            ry += strip_h;
            rh = (rh - strip_h).max(0.0);
        }
    }

    for (item, cx, cy, cw, ch) in laid_out {
        if out.len() >= max_rects {
            break;
        }
        if cw < 1.5 || ch < 1.5 {
            continue;
        }

        if item.other_count > 0 {
            out.push(TreemapRect {
                node_id: item.node_id,
                chain_head: item.node_id,
                x: cx,
                y: cy,
                w: cw,
                h: ch,
                depth,
                is_container: false,
                header_h: 0.0,
                other_count: item.other_count,
            });
            continue;
        }

        let big_enough = cw >= MIN_SUBDIVIDE_W && ch >= MIN_SUBDIVIDE_H;
        let tail = if big_enough {
            chain_tail(tree, item.node_id)
        } else {
            item.node_id
        };
        let node = tree.node(tail);
        let will_subdivide = big_enough
            && node.is_dir
            && !node.first_child.is_none()
            && depth + 1 < MAX_DEPTH
            && out.len() + 1 < max_rects;

        let inner_x = cx + CONTAINER_PAD;
        let inner_y = cy + CONTAINER_HEADER_H;
        let inner_w = cw - CONTAINER_PAD * 2.0;
        let inner_h = ch - CONTAINER_HEADER_H - CONTAINER_PAD;

        let rect_idx = out.len();
        out.push(TreemapRect {
            node_id: tail,
            chain_head: item.node_id,
            x: cx,
            y: cy,
            w: cw,
            h: ch,
            depth,
            is_container: will_subdivide,
            header_h: if will_subdivide {
                CONTAINER_HEADER_H
            } else {
                0.0
            },
            other_count: 0,
        });

        if will_subdivide {
            heap.push(ExpandJob {
                area: inner_w * inner_h,
                rect_idx,
                node_id: tail,
                inner_x,
                inner_y,
                inner_w,
                inner_h,
                depth: depth + 1,
            });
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
