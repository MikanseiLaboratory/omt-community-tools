//! Split-tree layout operations, geometry and undo history.
//!
//! Every pane is a fixed 16:9 tile. The split position of a node is therefore
//! not stored: it follows from the shape of its two subtrees, so adding or
//! removing a tile always keeps every tile at 16:9.

use emath::{Pos2, Rect, Vec2};
use suite_core::{MultiviewerAxis, MultiviewerFit, MultiviewerLayout, MultiviewerPane};

/// Width / height of every pane. Tiles are fixed at 16:9.
pub const TILE_ASPECT: f32 = 16.0 / 9.0;

/// Tolerance in points when matching tile rectangles during layout edits.
const RECT_EPS: f32 = 0.05;

/// A tile rectangle paired with its pane content.
type TileItem = (Rect, MultiviewerPane);

/// A pane positioned on the current canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct PaneGeometry {
    /// Pane identifier.
    pub id: u64,
    /// Pixel rectangle on the canvas. Always has [`TILE_ASPECT`].
    pub rect: Rect,
}

/// Aspect ratio (width / height) of a layout subtree when every pane is a
/// 16:9 tile.
///
/// A leaf is exactly 16:9. Side-by-side children share the same height, so
/// their aspects add. Stacked children share the same width, so the reciprocal
/// aspects add.
pub fn node_aspect(node: &MultiviewerLayout) -> f32 {
    match node {
        MultiviewerLayout::Pane { .. } => TILE_ASPECT,
        MultiviewerLayout::Split {
            axis,
            first,
            second,
        } => {
            let a = node_aspect(first);
            let b = node_aspect(second);
            match axis {
                MultiviewerAxis::Columns => a + b,
                MultiviewerAxis::Rows => 1.0 / (1.0 / a + 1.0 / b),
            }
        }
    }
}

/// Fraction of a split's extent given to its first child so both children keep
/// 16:9 tiles.
pub fn split_ratio(
    axis: MultiviewerAxis,
    first: &MultiviewerLayout,
    second: &MultiviewerLayout,
) -> f32 {
    let a = node_aspect(first);
    let b = node_aspect(second);
    match axis {
        MultiviewerAxis::Columns => a / (a + b),
        MultiviewerAxis::Rows => b / (a + b),
    }
}

/// Fit a rectangle with the given aspect ratio inside `canvas`, centered.
pub fn fit_aspect(canvas: Rect, aspect: f32) -> Rect {
    if !aspect.is_finite() || aspect <= 0.0 || canvas.width() <= 0.0 || canvas.height() <= 0.0 {
        return canvas;
    }
    let canvas_aspect = canvas.width() / canvas.height();
    let size = if canvas_aspect > aspect {
        Vec2::new(canvas.height() * aspect, canvas.height())
    } else {
        Vec2::new(canvas.width(), canvas.width() / aspect)
    };
    Rect::from_center_size(canvas.center(), size)
}

/// Rectangle of the whole mosaic inside `canvas`. The mosaic keeps the aspect
/// implied by its tiles and is centered; unused canvas stays empty.
pub fn mosaic_rect(root: &MultiviewerLayout, canvas: Rect) -> Rect {
    fit_aspect(canvas, node_aspect(root))
}

/// Collect pane rectangles for a canvas. Tiles are always 16:9 and the whole
/// mosaic is fitted inside `canvas`.
pub fn geometry(root: &MultiviewerLayout, canvas: Rect) -> Vec<PaneGeometry> {
    let mut panes = Vec::new();
    collect(root, mosaic_rect(root, canvas), &mut panes);
    panes
}

fn collect(node: &MultiviewerLayout, rect: Rect, panes: &mut Vec<PaneGeometry>) {
    match node {
        MultiviewerLayout::Pane { id, .. } => panes.push(PaneGeometry { id: *id, rect }),
        MultiviewerLayout::Split {
            axis,
            first,
            second,
        } => {
            let ratio = split_ratio(*axis, first, second);
            let (first_rect, second_rect) = match axis {
                MultiviewerAxis::Columns => {
                    let x = rect.left() + rect.width() * ratio;
                    (
                        Rect::from_min_max(rect.min, Pos2::new(x, rect.bottom())),
                        Rect::from_min_max(Pos2::new(x, rect.top()), rect.max),
                    )
                }
                MultiviewerAxis::Rows => {
                    let y = rect.top() + rect.height() * ratio;
                    (
                        Rect::from_min_max(rect.min, Pos2::new(rect.right(), y)),
                        Rect::from_min_max(Pos2::new(rect.left(), y), rect.max),
                    )
                }
            };
            collect(first, first_rect, panes);
            collect(second, second_rect, panes);
        }
    }
}

/// Return an owned snapshot of a pane.
pub fn pane_snapshot(root: &MultiviewerLayout, id: u64) -> Option<MultiviewerPane> {
    match root {
        MultiviewerLayout::Pane {
            id: pane_id,
            url,
            label,
            fit,
        } => (*pane_id == id).then(|| MultiviewerPane {
            id: *pane_id,
            url: url.clone(),
            label: label.clone(),
            fit: *fit,
        }),
        MultiviewerLayout::Split { first, second, .. } => {
            pane_snapshot(first, id).or_else(|| pane_snapshot(second, id))
        }
    }
}

/// List panes in visual order (left/top before right/bottom).
pub fn panes(root: &MultiviewerLayout) -> Vec<MultiviewerPane> {
    let mut out = Vec::new();
    collect_panes(root, &mut out);
    out
}

fn collect_panes(node: &MultiviewerLayout, out: &mut Vec<MultiviewerPane>) {
    match node {
        MultiviewerLayout::Pane {
            id,
            url,
            label,
            fit,
        } => out.push(MultiviewerPane {
            id: *id,
            url: url.clone(),
            label: label.clone(),
            fit: *fit,
        }),
        MultiviewerLayout::Split { first, second, .. } => {
            collect_panes(first, out);
            collect_panes(second, out);
        }
    }
}

/// Replace a pane's fields while keeping its position and id.
pub fn update_pane(
    root: &mut MultiviewerLayout,
    id: u64,
    mut change: impl FnMut(&mut Option<String>, &mut String, &mut MultiviewerFit),
) -> bool {
    update_pane_dyn(root, id, &mut change)
}

fn update_pane_dyn(
    root: &mut MultiviewerLayout,
    id: u64,
    change: &mut dyn FnMut(&mut Option<String>, &mut String, &mut MultiviewerFit),
) -> bool {
    match root {
        MultiviewerLayout::Pane {
            id: pane_id,
            url,
            label,
            fit,
        } => {
            if *pane_id != id {
                return false;
            }
            change(url, label, fit);
            true
        }
        MultiviewerLayout::Split { first, second, .. } => {
            update_pane_dyn(first, id, change) || update_pane_dyn(second, id, change)
        }
    }
}

/// Split the target pane into a 2×2 grid of four 16:9 tiles.
///
/// The target keeps its id and content in the top-left tile. The three
/// `new_ids` become the top-right, bottom-left and bottom-right tiles.
pub fn split_pane_quad(root: &mut MultiviewerLayout, target: u64, new_ids: [u64; 3]) -> bool {
    if panes(root).len() + 3 > 64 {
        return false;
    }
    if new_ids.contains(&0)
        || new_ids[0] == new_ids[1]
        || new_ids[1] == new_ids[2]
        || new_ids[0] == new_ids[2]
    {
        return false;
    }
    if pane_snapshot(root, target).is_none() {
        return false;
    }
    if new_ids.iter().any(|id| pane_snapshot(root, *id).is_some()) {
        return false;
    }
    split_pane_quad_inner(root, target, new_ids)
}

fn split_pane_quad_inner(root: &mut MultiviewerLayout, target: u64, new_ids: [u64; 3]) -> bool {
    match root {
        MultiviewerLayout::Pane {
            id,
            url,
            label,
            fit,
        } => {
            if *id != target {
                return false;
            }
            let original = MultiviewerLayout::Pane {
                id: *id,
                url: url.take(),
                label: std::mem::take(label),
                fit: *fit,
            };
            let top = MultiviewerLayout::Split {
                axis: MultiviewerAxis::Columns,
                first: Box::new(original),
                second: Box::new(pane(new_ids[0])),
            };
            let bottom = MultiviewerLayout::Split {
                axis: MultiviewerAxis::Columns,
                first: Box::new(pane(new_ids[1])),
                second: Box::new(pane(new_ids[2])),
            };
            *root = MultiviewerLayout::Split {
                axis: MultiviewerAxis::Rows,
                first: Box::new(top),
                second: Box::new(bottom),
            };
            true
        }
        MultiviewerLayout::Split { first, second, .. } => {
            split_pane_quad_inner(first, target, new_ids)
                || split_pane_quad_inner(second, target, new_ids)
        }
    }
}

/// Remove a pane and give its area to its sibling. Returns `None` when the
/// target was the only pane.
pub fn remove_pane(root: &MultiviewerLayout, target: u64) -> Option<MultiviewerLayout> {
    match root {
        MultiviewerLayout::Pane { id, .. } => (*id != target).then(|| root.clone()),
        MultiviewerLayout::Split {
            axis,
            first,
            second,
        } => {
            let first = remove_pane(first, target);
            let second = remove_pane(second, target);
            match (first, second) {
                (Some(first), Some(second)) => Some(MultiviewerLayout::Split {
                    axis: *axis,
                    first: Box::new(first),
                    second: Box::new(second),
                }),
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            }
        }
    }
}

/// Merge four equal tiles that form a 2×2 block into one tile.
///
/// The top-left tile keeps its id, source, label and fit. The other three
/// tiles are removed. Surrounding tiles keep their positions and sizes.
/// Returns the new layout and the kept tile id.
pub fn merge_quad(root: &MultiviewerLayout, ids: &[u64]) -> Option<(MultiviewerLayout, u64)> {
    if ids.len() != 4 {
        return None;
    }
    let mut selected_ids = ids.to_vec();
    selected_ids.sort_unstable();
    selected_ids.dedup();
    if selected_ids.len() != 4 {
        return None;
    }
    let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 900.0));
    let geometries = geometry(root, canvas);
    let mut selected_rects = Vec::with_capacity(4);
    for id in &selected_ids {
        selected_rects.push(geometries.iter().find(|pane| pane.id == *id)?.rect);
    }
    let first = selected_rects[0];
    let width = first.width();
    let height = first.height();
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let eps_x = (width * 1e-3).max(RECT_EPS);
    let eps_y = (height * 1e-3).max(RECT_EPS);
    let x0 = selected_rects
        .iter()
        .map(|rect| rect.left())
        .fold(f32::INFINITY, f32::min);
    let y0 = selected_rects
        .iter()
        .map(|rect| rect.top())
        .fold(f32::INFINITY, f32::min);
    let mut occupied = [false; 4];
    let mut kept_id = None;
    for (rect, id) in selected_rects.iter().zip(&selected_ids) {
        if (rect.width() - width).abs() > eps_x || (rect.height() - height).abs() > eps_y {
            return None;
        }
        let column = if (rect.left() - x0).abs() <= eps_x {
            0
        } else if (rect.left() - (x0 + width)).abs() <= eps_x {
            1
        } else {
            return None;
        };
        let row = if (rect.top() - y0).abs() <= eps_y {
            0
        } else if (rect.top() - (y0 + height)).abs() <= eps_y {
            1
        } else {
            return None;
        };
        let index = row * 2 + column;
        if occupied[index] {
            return None;
        }
        occupied[index] = true;
        if row == 0 && column == 0 {
            kept_id = Some(*id);
        }
    }
    if !occupied.iter().all(|value| *value) {
        return None;
    }
    let kept_id = kept_id?;
    let kept_pane = pane_snapshot(root, kept_id)?;
    let merged_rect = Rect::from_min_max(
        Pos2::new(x0, y0),
        Pos2::new(x0 + width * 2.0, y0 + height * 2.0),
    );
    let mut items = Vec::new();
    for geometry in &geometries {
        if selected_ids.contains(&geometry.id) {
            continue;
        }
        let pane = pane_snapshot(root, geometry.id)?;
        items.push((geometry.rect, pane));
    }
    items.push((merged_rect, kept_pane));
    let tree = build_tree(&items)?;
    tree.validate().ok()?;
    Some((tree, kept_id))
}

fn build_tree(items: &[TileItem]) -> Option<MultiviewerLayout> {
    if items.is_empty() {
        return None;
    }
    if items.len() == 1 {
        let (_, pane) = &items[0];
        return Some(MultiviewerLayout::Pane {
            id: pane.id,
            url: pane.url.clone(),
            label: pane.label.clone(),
            fit: pane.fit,
        });
    }
    let mut ys: Vec<f32> = items
        .iter()
        .flat_map(|(rect, _)| [rect.top(), rect.bottom()])
        .collect();
    ys.sort_by(f32::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() <= RECT_EPS);
    for y in ys {
        if let Some((top, bottom)) = split_horizontal(items, y)
            && let Some(first) = build_tree(&top)
            && let Some(second) = build_tree(&bottom)
        {
            return Some(MultiviewerLayout::Split {
                axis: MultiviewerAxis::Rows,
                first: Box::new(first),
                second: Box::new(second),
            });
        }
    }
    let mut xs: Vec<f32> = items
        .iter()
        .flat_map(|(rect, _)| [rect.left(), rect.right()])
        .collect();
    xs.sort_by(f32::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() <= RECT_EPS);
    for x in xs {
        if let Some((left, right)) = split_vertical(items, x)
            && let Some(first) = build_tree(&left)
            && let Some(second) = build_tree(&right)
        {
            return Some(MultiviewerLayout::Split {
                axis: MultiviewerAxis::Columns,
                first: Box::new(first),
                second: Box::new(second),
            });
        }
    }
    None
}

fn split_vertical(items: &[TileItem], x: f32) -> Option<(Vec<TileItem>, Vec<TileItem>)> {
    let mut left = Vec::new();
    let mut right = Vec::new();
    for item in items {
        let rect = item.0;
        if rect.left() < x - RECT_EPS && rect.right() > x + RECT_EPS {
            return None;
        }
        if rect.right() <= x + RECT_EPS {
            left.push(item.clone());
        } else if rect.left() >= x - RECT_EPS {
            right.push(item.clone());
        } else {
            return None;
        }
    }
    (!left.is_empty() && !right.is_empty()).then_some((left, right))
}

fn split_horizontal(items: &[TileItem], y: f32) -> Option<(Vec<TileItem>, Vec<TileItem>)> {
    let mut top = Vec::new();
    let mut bottom = Vec::new();
    for item in items {
        let rect = item.0;
        if rect.top() < y - RECT_EPS && rect.bottom() > y + RECT_EPS {
            return None;
        }
        if rect.bottom() <= y + RECT_EPS {
            top.push(item.clone());
        } else if rect.top() >= y - RECT_EPS {
            bottom.push(item.clone());
        } else {
            return None;
        }
    }
    (!top.is_empty() && !bottom.is_empty()).then_some((top, bottom))
}

/// Swap the content of two panes, including their stable ids.
pub fn swap_panes(root: &mut MultiviewerLayout, a: u64, b: u64) -> bool {
    if a == b {
        return false;
    }
    let Some(pa) = pane_snapshot(root, a) else {
        return false;
    };
    let Some(pb) = pane_snapshot(root, b) else {
        return false;
    };
    let mut ok_a = false;
    let mut ok_b = false;
    ok_a |= update_pane(root, a, |url, label, fit| {
        *url = pb.url.clone();
        *label = pb.label.clone();
        *fit = pb.fit;
    });
    ok_b |= update_pane(root, b, |url, label, fit| {
        *url = pa.url.clone();
        *label = pa.label.clone();
        *fit = pa.fit;
    });
    ok_a && ok_b
}

/// Named starting points. The resulting trees are ordinary editable layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Template {
    /// 1×1 grid (a single tile).
    Single,
    /// 2×2 grid.
    Grid2,
    /// 3×3 grid.
    Grid3,
    /// 4×4 grid.
    Grid4,
    /// 5×5 grid.
    Grid5,
    /// 6×6 grid.
    Grid6,
    /// 7×7 grid.
    Grid7,
    /// 8×8 grid (the 64-pane layout limit).
    Grid8,
    /// Large left pane with two stacked panes on the right.
    MainSide,
}

impl Template {
    /// All templates in toolbar order.
    pub const ALL: [Template; 9] = [
        Template::Single,
        Template::Grid2,
        Template::Grid3,
        Template::Grid4,
        Template::Grid5,
        Template::Grid6,
        Template::Grid7,
        Template::Grid8,
        Template::MainSide,
    ];

    /// Short English/Japanese label.
    pub fn label(self, japanese: bool) -> &'static str {
        match (self, japanese) {
            (Template::Single, false) => "1×1",
            (Template::Single, true) => "1×1",
            (Template::Grid2, false) => "2×2",
            (Template::Grid2, true) => "2×2",
            (Template::Grid3, false) => "3×3",
            (Template::Grid3, true) => "3×3",
            (Template::Grid4, false) => "4×4",
            (Template::Grid4, true) => "4×4",
            (Template::Grid5, false) => "5×5",
            (Template::Grid5, true) => "5×5",
            (Template::Grid6, false) => "6×6",
            (Template::Grid6, true) => "6×6",
            (Template::Grid7, false) => "7×7",
            (Template::Grid7, true) => "7×7",
            (Template::Grid8, false) => "8×8",
            (Template::Grid8, true) => "8×8",
            (Template::MainSide, false) => "Main + side",
            (Template::MainSide, true) => "メイン＋右列",
        }
    }

    /// Build the template with fresh ids starting at 1.
    pub fn build(self) -> MultiviewerLayout {
        match self {
            Template::Single => pane(1),
            Template::Grid2 => grid(2, 2),
            Template::Grid3 => grid(3, 3),
            Template::Grid4 => grid(4, 4),
            Template::Grid5 => grid(5, 5),
            Template::Grid6 => grid(6, 6),
            Template::Grid7 => grid(7, 7),
            Template::Grid8 => grid(8, 8),
            Template::MainSide => MultiviewerLayout::Split {
                axis: MultiviewerAxis::Columns,
                first: Box::new(pane(1)),
                second: Box::new(MultiviewerLayout::Split {
                    axis: MultiviewerAxis::Rows,
                    first: Box::new(pane(2)),
                    second: Box::new(pane(3)),
                }),
            },
        }
    }
}

fn pane(id: u64) -> MultiviewerLayout {
    MultiviewerLayout::Pane {
        id,
        url: None,
        label: String::new(),
        fit: MultiviewerFit::Fit,
    }
}

fn grid(rows: usize, columns: usize) -> MultiviewerLayout {
    let mut next = 1_u64;
    let row_nodes: Vec<MultiviewerLayout> = (0..rows).map(|_| row(columns, &mut next)).collect();
    stack(MultiviewerAxis::Rows, row_nodes)
}

fn row(columns: usize, next: &mut u64) -> MultiviewerLayout {
    let nodes: Vec<MultiviewerLayout> = (0..columns)
        .map(|_| {
            let node = pane(*next);
            *next += 1;
            node
        })
        .collect();
    stack(MultiviewerAxis::Columns, nodes)
}

fn stack(axis: MultiviewerAxis, mut nodes: Vec<MultiviewerLayout>) -> MultiviewerLayout {
    // Balance the tree so the derived split ratios stay near 0.5. The exact
    // ratios are computed from the subtree aspects at render time.
    let right_len = nodes.len() / 2;
    let left_len = nodes.len() - right_len;
    if right_len == 0 {
        return nodes.pop().expect("at least one node");
    }
    let right = nodes.split_off(left_len);
    let first = stack(axis, nodes);
    let second = stack(axis, right);
    MultiviewerLayout::Split {
        axis,
        first: Box::new(first),
        second: Box::new(second),
    }
}

/// Undo/redo history for layout edits.
#[derive(Debug, Clone)]
pub struct LayoutHistory {
    /// Current layout.
    pub current: MultiviewerLayout,
    undo: Vec<MultiviewerLayout>,
    redo: Vec<MultiviewerLayout>,
}

impl LayoutHistory {
    /// Start with a layout and empty history.
    pub fn new(current: MultiviewerLayout) -> Self {
        Self {
            current,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// Save the current layout before a mutation.
    pub fn checkpoint(&mut self) {
        self.undo.push(self.current.clone());
        if self.undo.len() > 64 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Replace the layout and record an undo step.
    pub fn replace(&mut self, next: MultiviewerLayout) {
        self.checkpoint();
        self.current = next;
    }

    /// Undo one step.
    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.current.clone());
        self.current = previous;
        true
    }

    /// Redo one step.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(self.current.clone());
        self.current = next;
        true
    }

    /// Whether an undo step exists.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether a redo step exists.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Drop a checkpoint that produced no visible change (for example a click
    /// on a divider without movement).
    pub fn discard_noop_checkpoint(&mut self) {
        if self.undo.last() == Some(&self.current) {
            self.undo.pop();
        }
    }
}

/// Next unused pane id, or `None` when the id space is exhausted.
pub fn next_pane_id(root: &MultiviewerLayout) -> Option<u64> {
    panes(root)
        .iter()
        .map(|pane| pane.id)
        .max()
        .unwrap_or(0)
        .checked_add(1)
}

/// Next `N` pane ids after the highest used id, or `None` when the id space is exhausted.
pub fn next_pane_ids<const N: usize>(root: &MultiviewerLayout) -> Option<[u64; N]> {
    let first = next_pane_id(root)?;
    let mut ids = [0_u64; N];
    for (index, id) in ids.iter_mut().enumerate() {
        *id = first.checked_add(index as u64)?;
    }
    Some(ids)
}

/// Find the first pane without a source.
pub fn first_empty_pane(root: &MultiviewerLayout) -> Option<u64> {
    panes(root)
        .into_iter()
        .find(|pane| pane.url.is_none())
        .map(|pane| pane.id)
}

/// Unique source URLs referenced by panes, in visual order.
pub fn panes_for_sources(root: &MultiviewerLayout) -> Vec<String> {
    let mut urls = Vec::new();
    for pane in panes(root) {
        if let Some(url) = pane.url
            && !urls.contains(&url)
        {
            urls.push(url);
        }
    }
    urls
}

/// Compute the destination rectangle and source UV rectangle for a pane.
///
/// `Fit` keeps the whole source and letterboxes/pillarboxes as needed. `Fill`
/// keeps the aspect ratio and crops the overflowing edges. Both return a UV
/// rectangle inside `0..=1` and a destination inside `pane`.
pub fn picture_rect(pane: Rect, source: Vec2, fit: MultiviewerFit) -> (Rect, Rect) {
    let full_uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    if !pane.width().is_finite()
        || !pane.height().is_finite()
        || !source.x.is_finite()
        || !source.y.is_finite()
        || pane.width() <= 0.0
        || pane.height() <= 0.0
        || source.x <= 0.0
        || source.y <= 0.0
    {
        return match fit {
            MultiviewerFit::Fit => (Rect::from_center_size(pane.center(), Vec2::ZERO), full_uv),
            MultiviewerFit::Fill => (pane, full_uv),
        };
    }
    let pane_aspect = pane.width() / pane.height();
    let source_aspect = source.x / source.y;
    match fit {
        MultiviewerFit::Fit => {
            let (width, height) = if source_aspect > pane_aspect {
                (pane.width(), pane.width() / source_aspect)
            } else {
                (pane.height() * source_aspect, pane.height())
            };
            let target = Rect::from_center_size(pane.center(), Vec2::new(width, height));
            (target, full_uv)
        }
        MultiviewerFit::Fill => {
            let (u0, v0, u1, v1) = if source_aspect > pane_aspect {
                let width = pane_aspect / source_aspect;
                ((1.0 - width) / 2.0, 0.0, (1.0 + width) / 2.0, 1.0)
            } else {
                let height = source_aspect / pane_aspect;
                (0.0, (1.0 - height) / 2.0, 1.0, (1.0 + height) / 2.0)
            };
            (
                pane,
                Rect::from_min_max(Pos2::new(u0, v0), Pos2::new(u1, v1)),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas() -> Rect {
        Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 900.0))
    }

    #[test]
    fn default_grid_has_four_panes_and_every_tile_is_16_9() {
        let root = MultiviewerLayout::default_grid();
        let panes = geometry(&root, canvas());
        assert_eq!(panes.len(), 4);
        for pane in &panes {
            let aspect = pane.rect.width() / pane.rect.height();
            assert!(
                (aspect - TILE_ASPECT).abs() < 0.001,
                "pane {} aspect {aspect}",
                pane.id
            );
        }
    }

    #[test]
    fn mosaic_is_fitted_and_centered() {
        let root = MultiviewerLayout::default_grid();
        let panes = geometry(&root, canvas());
        let mosaic = mosaic_rect(&root, canvas());
        assert!((mosaic.width() / mosaic.height() - TILE_ASPECT).abs() < 0.001);
        assert!((mosaic.center() - canvas().center()).length() < 0.01);
        assert!(canvas().contains_rect(mosaic));
        for pane in &panes {
            assert!(mosaic.expand(0.01).contains_rect(pane.rect));
        }
    }

    #[test]
    fn quad_split_and_remove_keep_tiles_16_9() {
        let mut root = MultiviewerLayout::default_grid();
        let new_ids = next_pane_ids::<3>(&root).unwrap();
        assert!(split_pane_quad(&mut root, 2, new_ids));
        let geometries = geometry(&root, canvas());
        assert_eq!(geometries.len(), 7);
        for id in new_ids {
            assert!(geometries.iter().any(|pane| pane.id == id));
        }
        for pane in &geometries {
            let aspect = pane.rect.width() / pane.rect.height();
            assert!((aspect - TILE_ASPECT).abs() < 0.001);
        }
        root = remove_pane(&root, new_ids[0]).expect("sibling remains");
        assert_eq!(panes(&root).len(), 6);
        for pane in geometry(&root, canvas()) {
            let aspect = pane.rect.width() / pane.rect.height();
            assert!((aspect - TILE_ASPECT).abs() < 0.001);
        }
    }

    #[test]
    fn quad_split_keeps_target_content_and_adds_empty_tiles() {
        let mut root = MultiviewerLayout::default_grid();
        update_pane(&mut root, 2, |url, label, _| {
            *url = Some("omt://host/a".into());
            *label = "A".into();
        });
        let new_ids = next_pane_ids::<3>(&root).unwrap();
        assert!(split_pane_quad(&mut root, 2, new_ids));
        let target = pane_snapshot(&root, 2).unwrap();
        assert_eq!(target.url.as_deref(), Some("omt://host/a"));
        assert_eq!(target.label, "A");
        for id in new_ids {
            let added = pane_snapshot(&root, id).unwrap();
            assert!(added.url.is_none());
            assert!(added.label.is_empty());
        }
        // The target stays in the top-left of the new 2×2 group.
        let ids: Vec<u64> = panes(&root).iter().map(|pane| pane.id).collect();
        let start = ids.iter().position(|id| *id == 2).unwrap();
        assert_eq!(
            &ids[start..start + 4],
            &[2, new_ids[0], new_ids[1], new_ids[2]]
        );
    }

    #[test]
    fn quad_split_rejects_limits_and_bad_ids() {
        let mut grid = Template::Grid8.build();
        assert!(!split_pane_quad(&mut grid, 1, [100, 101, 102]));

        let mut root = MultiviewerLayout::default_grid();
        assert!(!split_pane_quad(&mut root, 1, [10, 10, 11]));
        assert!(!split_pane_quad(&mut root, 1, [0, 11, 12]));
        assert!(!split_pane_quad(&mut root, 1, [2, 11, 12]));
        assert!(!split_pane_quad(&mut root, 99, [10, 11, 12]));
        assert_eq!(panes(&root).len(), 4);
    }

    #[test]
    fn next_pane_ids_are_consecutive_and_checked() {
        let root = MultiviewerLayout::default_grid();
        assert_eq!(next_pane_ids::<3>(&root), Some([5, 6, 7]));
        let max = MultiviewerLayout::Split {
            axis: MultiviewerAxis::Columns,
            first: Box::new(MultiviewerLayout::Pane {
                id: u64::MAX - 1,
                url: None,
                label: String::new(),
                fit: MultiviewerFit::Fit,
            }),
            second: Box::new(MultiviewerLayout::Pane {
                id: 1,
                url: None,
                label: String::new(),
                fit: MultiviewerFit::Fit,
            }),
        };
        assert_eq!(next_pane_ids::<1>(&max), Some([u64::MAX]));
        assert_eq!(next_pane_ids::<2>(&max), None);
    }

    #[test]
    fn merge_quad_keeps_top_left_and_removes_the_other_three() {
        let mut root = MultiviewerLayout::default_grid();
        update_pane(&mut root, 1, |url, label, _| {
            *url = Some("omt://host/a".into());
            *label = "A".into();
        });
        update_pane(&mut root, 2, |url, label, _| {
            *url = Some("omt://host/b".into());
            *label = "B".into();
        });
        let (merged, kept) = merge_quad(&root, &[4, 2, 1, 3]).unwrap();
        assert_eq!(kept, 1);
        assert_eq!(panes(&merged).len(), 1);
        let pane = pane_snapshot(&merged, 1).unwrap();
        assert_eq!(pane.url.as_deref(), Some("omt://host/a"));
        assert_eq!(pane.label, "A");
        merged.validate().unwrap();
    }

    #[test]
    fn merge_quad_is_the_inverse_of_split_quad() {
        let mut root = MultiviewerLayout::default_grid();
        update_pane(&mut root, 2, |url, label, _| {
            *url = Some("omt://host/a".into());
            *label = "A".into();
        });
        let before = root.clone();
        let new_ids = next_pane_ids::<3>(&root).unwrap();
        assert!(split_pane_quad(&mut root, 2, new_ids));
        let (merged, kept) = merge_quad(&root, &[2, new_ids[0], new_ids[1], new_ids[2]]).unwrap();
        assert_eq!(kept, 2);
        // The tree may be rebuilt with a different split order, but the tiles
        // must occupy the same rectangles with the same content.
        let mut before_panes = panes(&before);
        let mut after_panes = panes(&merged);
        before_panes.sort_by_key(|pane| pane.id);
        after_panes.sort_by_key(|pane| pane.id);
        assert_eq!(before_panes, after_panes);
        let before_geometry = geometry(&before, canvas());
        let after_geometry = geometry(&merged, canvas());
        for pane in before_geometry {
            let other = after_geometry
                .iter()
                .find(|candidate| candidate.id == pane.id)
                .unwrap();
            assert!((other.rect.min - pane.rect.min).length() < 0.01);
            assert!((other.rect.max - pane.rect.max).length() < 0.01);
        }
    }

    #[test]
    fn merge_quad_rejects_non_2x2_selections() {
        let root = MultiviewerLayout::default_grid();
        assert!(merge_quad(&root, &[1, 2, 3]).is_none());
        assert!(merge_quad(&root, &[1, 2, 3, 3]).is_none());
        assert!(merge_quad(&root, &[1, 2, 3, 99]).is_none());

        let grid = Template::Grid4.build();
        // The top row of a 4×4 grid is not a 2×2 block.
        assert!(merge_quad(&grid, &[1, 2, 3, 4]).is_none());
        // A 2×2 block inside a larger grid merges; everything else keeps its
        // rectangle.
        let (merged, kept) = merge_quad(&grid, &[1, 2, 5, 6]).unwrap();
        assert_eq!(kept, 1);
        assert_eq!(panes(&merged).len(), 13);
        let before = geometry(&grid, canvas());
        let after = geometry(&merged, canvas());
        let merged_rect = before
            .iter()
            .filter(|pane| [1, 2, 5, 6].contains(&pane.id))
            .map(|pane| pane.rect)
            .reduce(|a, b| a.union(b))
            .unwrap();
        let kept_rect = after.iter().find(|pane| pane.id == 1).unwrap().rect;
        assert!((kept_rect.min - merged_rect.min).length() < 0.01);
        assert!((kept_rect.max - merged_rect.max).length() < 0.01);
        for pane in before
            .iter()
            .filter(|pane| ![1, 2, 5, 6].contains(&pane.id))
        {
            let other = after
                .iter()
                .find(|candidate| candidate.id == pane.id)
                .unwrap();
            assert!((other.rect.min - pane.rect.min).length() < 0.01);
            assert!((other.rect.max - pane.rect.max).length() < 0.01);
        }
    }

    #[test]
    fn merge_quad_works_in_a_three_by_three_grid() {
        let grid = Template::Grid3.build();
        let before = geometry(&grid, canvas());
        let (merged, kept) = merge_quad(&grid, &[1, 2, 4, 5]).unwrap();
        assert_eq!(kept, 1);
        assert_eq!(panes(&merged).len(), 6);
        let after = geometry(&merged, canvas());
        let merged_rect = before
            .iter()
            .filter(|pane| [1, 2, 4, 5].contains(&pane.id))
            .map(|pane| pane.rect)
            .reduce(|a, b| a.union(b))
            .unwrap();
        let kept_rect = after.iter().find(|pane| pane.id == 1).unwrap().rect;
        assert!((kept_rect.min - merged_rect.min).length() < 0.01);
        assert!((kept_rect.max - merged_rect.max).length() < 0.01);
        for pane in before
            .iter()
            .filter(|pane| ![1, 2, 4, 5].contains(&pane.id))
        {
            let other = after
                .iter()
                .find(|candidate| candidate.id == pane.id)
                .unwrap();
            assert!((other.rect.min - pane.rect.min).length() < 0.01);
            assert!((other.rect.max - pane.rect.max).length() < 0.01);
        }
    }

    #[test]
    fn single_pane_cannot_be_removed() {
        let root = pane(1);
        assert!(remove_pane(&root, 1).is_none());
    }

    #[test]
    fn swap_moves_content_and_id_together() {
        let mut root = MultiviewerLayout::default_grid();
        update_pane(&mut root, 1, |url, label, _| {
            *url = Some("omt://host/a".into());
            *label = "A".into();
        });
        update_pane(&mut root, 2, |url, label, _| {
            *url = Some("omt://host/b".into());
            *label = "B".into();
        });
        assert!(swap_panes(&mut root, 1, 2));
        assert_eq!(
            pane_snapshot(&root, 1).unwrap().url.as_deref(),
            Some("omt://host/b")
        );
        assert_eq!(pane_snapshot(&root, 2).unwrap().label, "A");
    }

    #[test]
    fn grid_templates_divide_evenly_and_keep_16_9() {
        for template in [
            Template::Grid2,
            Template::Grid3,
            Template::Grid4,
            Template::Grid5,
            Template::Grid6,
            Template::Grid7,
            Template::Grid8,
        ] {
            let root = template.build();
            let geometries = geometry(&root, canvas());
            let first = geometries[0].rect;
            for pane in &geometries {
                assert!(
                    (pane.rect.width() - first.width()).abs() < 0.01,
                    "{template:?}: width {} != {}",
                    pane.rect.width(),
                    first.width()
                );
                assert!(
                    (pane.rect.height() - first.height()).abs() < 0.01,
                    "{template:?}: height {} != {}",
                    pane.rect.height(),
                    first.height()
                );
                let aspect = pane.rect.width() / pane.rect.height();
                assert!((aspect - TILE_ASPECT).abs() < 0.001);
            }
        }
    }

    #[test]
    fn main_side_tiles_are_16_9() {
        let root = Template::MainSide.build();
        let panes = geometry(&root, canvas());
        assert_eq!(panes.len(), 3);
        for pane in &panes {
            let aspect = pane.rect.width() / pane.rect.height();
            assert!((aspect - TILE_ASPECT).abs() < 0.001);
        }
    }

    #[test]
    fn eight_by_eight_grid_reaches_the_64_pane_limit() {
        let root = Template::Grid8.build();
        assert_eq!(panes(&root).len(), 64);
        root.validate().unwrap();
        let geometries = geometry(&root, canvas());
        assert_eq!(geometries.len(), 64);
    }

    #[test]
    fn templates_validate_and_undo_restores() {
        for template in Template::ALL {
            let root = template.build();
            root.validate().unwrap();
        }
        let mut history = LayoutHistory::new(MultiviewerLayout::default_grid());
        history.replace(Template::Grid3.build());
        assert_eq!(panes(&history.current).len(), 9);
        assert!(history.undo());
        assert_eq!(panes(&history.current).len(), 4);
        assert!(history.redo());
        assert_eq!(panes(&history.current).len(), 9);
    }

    #[test]
    fn every_pane_is_inside_canvas_and_disjoint() {
        let root = Template::MainSide.build();
        let panes = geometry(&root, canvas());
        for (i, a) in panes.iter().enumerate() {
            assert!(canvas().contains_rect(a.rect));
            for b in &panes[i + 1..] {
                let intersection = a.rect.intersect(b.rect);
                assert!(intersection.width() <= 0.01 || intersection.height() <= 0.01);
            }
        }
    }

    #[test]
    fn fit_letterboxes_without_cropping() {
        let pane = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
        let (target, uv) = picture_rect(pane, Vec2::new(1920.0, 1080.0), MultiviewerFit::Fit);
        assert!((target.width() - 400.0).abs() < 0.01);
        assert!((target.height() - 225.0).abs() < 0.01);
        assert!((target.center().y - 150.0).abs() < 0.01);
        assert_eq!(uv, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)));
    }

    #[test]
    fn fill_crops_wide_source_at_the_sides() {
        let pane = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
        let (target, uv) = picture_rect(pane, Vec2::new(1920.0, 1080.0), MultiviewerFit::Fill);
        assert_eq!(target, pane);
        assert!(uv.left() > 0.0 && uv.right() < 1.0);
        assert!((uv.width() / uv.height() - (4.0 / 3.0) / (16.0 / 9.0)).abs() < 0.001);
    }
}
