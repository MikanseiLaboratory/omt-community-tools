//! Split-tree layout operations, geometry and undo history.

use emath::{Pos2, Rect, Vec2};
use suite_core::{MultiviewerAxis, MultiviewerFit, MultiviewerLayout, MultiviewerPane};

/// Minimum pane extent in points while dragging a divider.
///
/// Small enough that an 8×8 grid still fits at the minimum window size.
pub const MIN_PANE_EXTENT: f32 = 48.0;
/// Hit width of a divider in points.
pub const HANDLE_HIT: f32 = 9.0;

/// Which child of a split a path step enters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Branch {
    /// Left or top child.
    First,
    /// Right or bottom child.
    Second,
}

/// A pane positioned on the current canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct PaneGeometry {
    /// Pane identifier.
    pub id: u64,
    /// Pixel rectangle on the canvas.
    pub rect: Rect,
}

/// A draggable divider between the two children of a split node.
#[derive(Debug, Clone, PartialEq)]
pub struct SplitHandle {
    /// Path from the root to the split node.
    pub path: Vec<Branch>,
    /// Split direction.
    pub axis: MultiviewerAxis,
    /// Rectangle occupied by the split node.
    pub node_rect: Rect,
    /// Current ratio of the first child.
    pub ratio: f32,
    /// Interactive hit rectangle around the divider.
    pub hit_rect: Rect,
}

/// Collect pane rectangles and divider handles for a canvas.
pub fn geometry(root: &MultiviewerLayout, canvas: Rect) -> (Vec<PaneGeometry>, Vec<SplitHandle>) {
    let mut panes = Vec::new();
    let mut handles = Vec::new();
    collect(root, canvas, &mut Vec::new(), &mut panes, &mut handles);
    (panes, handles)
}

fn collect(
    node: &MultiviewerLayout,
    rect: Rect,
    path: &mut Vec<Branch>,
    panes: &mut Vec<PaneGeometry>,
    handles: &mut Vec<SplitHandle>,
) {
    match node {
        MultiviewerLayout::Pane { id, .. } => panes.push(PaneGeometry { id: *id, rect }),
        MultiviewerLayout::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let ratio = if ratio.is_finite() {
                ratio.clamp(0.01, 0.99)
            } else {
                0.5
            };
            let (first_rect, second_rect, hit_rect) = match axis {
                MultiviewerAxis::Columns => {
                    let x = rect.left() + rect.width() * ratio;
                    (
                        Rect::from_min_max(rect.min, Pos2::new(x, rect.bottom())),
                        Rect::from_min_max(Pos2::new(x, rect.top()), rect.max),
                        Rect::from_min_max(
                            Pos2::new(x - HANDLE_HIT / 2.0, rect.top()),
                            Pos2::new(x + HANDLE_HIT / 2.0, rect.bottom()),
                        ),
                    )
                }
                MultiviewerAxis::Rows => {
                    let y = rect.top() + rect.height() * ratio;
                    (
                        Rect::from_min_max(rect.min, Pos2::new(rect.right(), y)),
                        Rect::from_min_max(Pos2::new(rect.left(), y), rect.max),
                        Rect::from_min_max(
                            Pos2::new(rect.left(), y - HANDLE_HIT / 2.0),
                            Pos2::new(rect.right(), y + HANDLE_HIT / 2.0),
                        ),
                    )
                }
            };
            handles.push(SplitHandle {
                path: path.clone(),
                axis: *axis,
                node_rect: rect,
                ratio,
                hit_rect,
            });
            path.push(Branch::First);
            collect(first, first_rect, path, panes, handles);
            path.pop();
            path.push(Branch::Second);
            collect(second, second_rect, path, panes, handles);
            path.pop();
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

/// Split the target pane into two, putting an empty pane after it.
pub fn split_pane(
    root: &mut MultiviewerLayout,
    target: u64,
    axis: MultiviewerAxis,
    new_id: u64,
) -> bool {
    if new_id == 0 || panes(root).len() >= 64 || pane_snapshot(root, new_id).is_some() {
        return false;
    }
    split_pane_inner(root, target, axis, new_id)
}

fn split_pane_inner(
    root: &mut MultiviewerLayout,
    target: u64,
    axis: MultiviewerAxis,
    new_id: u64,
) -> bool {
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
            let old = MultiviewerLayout::Pane {
                id: *id,
                url: url.take(),
                label: std::mem::take(label),
                fit: *fit,
            };
            *root = MultiviewerLayout::Split {
                axis,
                ratio: 0.5,
                first: Box::new(old),
                second: Box::new(MultiviewerLayout::Pane {
                    id: new_id,
                    url: None,
                    label: String::new(),
                    fit: MultiviewerFit::Fit,
                }),
            };
            true
        }
        MultiviewerLayout::Split { first, second, .. } => {
            split_pane_inner(first, target, axis, new_id)
                || split_pane_inner(second, target, axis, new_id)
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
            ratio,
            first,
            second,
        } => {
            let first = remove_pane(first, target);
            let second = remove_pane(second, target);
            match (first, second) {
                (Some(first), Some(second)) => Some(MultiviewerLayout::Split {
                    axis: *axis,
                    ratio: *ratio,
                    first: Box::new(first),
                    second: Box::new(second),
                }),
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            }
        }
    }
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

/// Set the ratio at a split path.
pub fn set_ratio(root: &mut MultiviewerLayout, path: &[Branch], value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let value = value.clamp(0.01, 0.99);
    let mut node = root;
    for branch in path {
        let MultiviewerLayout::Split { first, second, .. } = node else {
            return false;
        };
        node = match branch {
            Branch::First => first,
            Branch::Second => second,
        };
    }
    if let MultiviewerLayout::Split { ratio, .. } = node {
        *ratio = value;
        return true;
    }
    false
}

/// Clamp a proposed ratio so both subtrees keep at least `min_extent` points
/// along the split axis.
pub fn ratio_bounds(
    root: &MultiviewerLayout,
    path: &[Branch],
    extent: f32,
    min_extent: f32,
) -> Option<(f32, f32)> {
    let node = node_at(root, path)?;
    let MultiviewerLayout::Split {
        axis,
        first,
        second,
        ..
    } = node
    else {
        return None;
    };
    if !extent.is_finite() || extent <= 0.0 || !min_extent.is_finite() || min_extent < 0.0 {
        return None;
    }
    let min_first = min_extent_along(first, *axis, min_extent);
    let min_second = min_extent_along(second, *axis, min_extent);
    let lo = (min_first / extent).clamp(0.0, 1.0);
    let hi = (1.0 - min_second / extent).clamp(0.0, 1.0);
    // The canvas may be too small for every pane to keep `min_extent`; the
    // caller falls back to the generic 0.01..=0.99 bounds in that case.
    (lo <= hi).then_some((lo, hi))
}

/// Minimum extent a subtree needs along an axis so every descendant pane can
/// keep at least `min_pane` points at the subtree's current split ratios.
///
/// A nested split on the same axis amplifies the requirement: if a child has
/// only `ratio` of its parent's extent, the parent needs `child / ratio` to
/// leave that child with its own minimum. Simply adding the children's minima
/// underestimates the space when the parent ratio is not 0.5.
pub fn min_extent_along(node: &MultiviewerLayout, axis: MultiviewerAxis, min_pane: f32) -> f32 {
    match node {
        MultiviewerLayout::Pane { .. } => min_pane,
        MultiviewerLayout::Split {
            axis: split_axis,
            ratio,
            first,
            second,
        } => {
            let a = min_extent_along(first, axis, min_pane);
            let b = min_extent_along(second, axis, min_pane);
            if *split_axis == axis {
                let ratio = if ratio.is_finite() {
                    ratio.clamp(0.01, 0.99)
                } else {
                    0.5
                };
                (a / ratio).max(b / (1.0 - ratio))
            } else {
                a.max(b)
            }
        }
    }
}

fn node_at<'a>(root: &'a MultiviewerLayout, path: &[Branch]) -> Option<&'a MultiviewerLayout> {
    let mut node = root;
    for branch in path {
        let MultiviewerLayout::Split { first, second, .. } = node else {
            return None;
        };
        node = match branch {
            Branch::First => first,
            Branch::Second => second,
        };
    }
    Some(node)
}

/// Named starting points. The resulting trees are ordinary editable layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Template {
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
    pub const ALL: [Template; 8] = [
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
            Template::Grid2 => grid(2, 2),
            Template::Grid3 => grid(3, 3),
            Template::Grid4 => grid(4, 4),
            Template::Grid5 => grid(5, 5),
            Template::Grid6 => grid(6, 6),
            Template::Grid7 => grid(7, 7),
            Template::Grid8 => grid(8, 8),
            Template::MainSide => MultiviewerLayout::Split {
                axis: MultiviewerAxis::Columns,
                ratio: 0.72,
                first: Box::new(pane(1)),
                second: Box::new(MultiviewerLayout::Split {
                    axis: MultiviewerAxis::Rows,
                    ratio: 0.5,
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
    // Split at the midpoint and give the first subtree the fraction of panes
    // it contains. Folding `ratio: 0.5` instead would produce 1/2, 1/4, 1/8
    // columns (a 3×3 template became 50%/25%/25%) instead of equal tiles.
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
        ratio: left_len as f32 / (left_len + right_len) as f32,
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

/// Whether a point is near an edge of a rectangle. Returns which half to split
/// for source drag-and-drop.
pub fn edge_drop_axis(rect: Rect, point: Pos2) -> Option<(MultiviewerAxis, bool)> {
    if !rect.contains(point) {
        return None;
    }
    let edge = (rect.width().min(rect.height()) * 0.22).clamp(18.0, 96.0);
    let left = point.x - rect.left();
    let right = rect.right() - point.x;
    let top = point.y - rect.top();
    let bottom = rect.bottom() - point.y;
    let minimum = left.min(right).min(top).min(bottom);
    if minimum > edge {
        return None;
    }
    if minimum == left {
        Some((MultiviewerAxis::Columns, false))
    } else if minimum == right {
        Some((MultiviewerAxis::Columns, true))
    } else if minimum == top {
        Some((MultiviewerAxis::Rows, false))
    } else {
        Some((MultiviewerAxis::Rows, true))
    }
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

/// Rectangular union used only in tests to prove tiling invariants.
#[cfg(test)]
fn approximate_area(rects: &[Rect]) -> f32 {
    rects.iter().map(|rect| rect.width() * rect.height()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas() -> Rect {
        Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 900.0))
    }

    #[test]
    fn default_grid_has_four_panes_and_tiles_canvas() {
        let root = MultiviewerLayout::default_grid();
        let (panes, _) = geometry(&root, canvas());
        assert_eq!(panes.len(), 4);
        assert!(
            (approximate_area(&panes.iter().map(|p| p.rect).collect::<Vec<_>>())
                - canvas().width() * canvas().height())
            .abs()
                < 0.1
        );
    }

    #[test]
    fn split_and_remove_keep_partition() {
        let mut root = MultiviewerLayout::default_grid();
        assert!(split_pane(&mut root, 2, MultiviewerAxis::Rows, 9));
        let (geometries, _) = geometry(&root, canvas());
        assert_eq!(geometries.len(), 5);
        assert!(geometries.iter().any(|pane| pane.id == 9));
        root = remove_pane(&root, 9).expect("sibling remains");
        assert_eq!(panes(&root).len(), 4);
        let (geometries, _) = geometry(&root, canvas());
        assert!(
            (approximate_area(&geometries.iter().map(|p| p.rect).collect::<Vec<_>>())
                - canvas().width() * canvas().height())
            .abs()
                < 0.1
        );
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
    fn ratio_bounds_respect_minimum_panes() {
        let root = MultiviewerLayout::default_grid();
        let (_, handles) = geometry(&root, canvas());
        let handle = &handles[0];
        let (lo, hi) = ratio_bounds(&root, &handle.path, 1600.0, MIN_PANE_EXTENT).unwrap();
        assert!(lo > 0.0 && hi < 1.0 && lo < hi);
        let mut copy = root.clone();
        assert!(set_ratio(&mut copy, &handle.path, lo));
        let (panes, _) = geometry(&copy, canvas());
        assert!(
            panes
                .iter()
                .all(|pane| pane.rect.width() >= MIN_PANE_EXTENT - 0.01)
        );
    }

    #[test]
    fn grid_templates_divide_evenly() {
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
            let (geometries, _) = geometry(&root, canvas());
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
            }
        }
    }

    #[test]
    fn eight_by_eight_grid_reaches_the_64_pane_limit() {
        let root = Template::Grid8.build();
        assert_eq!(panes(&root).len(), 64);
        root.validate().unwrap();
        let (geometries, _) = geometry(&root, canvas());
        assert_eq!(geometries.len(), 64);
        assert!(
            (approximate_area(&geometries.iter().map(|p| p.rect).collect::<Vec<_>>())
                - canvas().width() * canvas().height())
            .abs()
                < 0.1
        );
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
        let (panes, _) = geometry(&root, canvas());
        for (i, a) in panes.iter().enumerate() {
            assert!(canvas().contains_rect(a.rect));
            for b in &panes[i + 1..] {
                let intersection = a.rect.intersect(b.rect);
                assert!(intersection.width() <= 0.01 || intersection.height() <= 0.01);
            }
        }
    }

    #[test]
    fn nested_divider_edit_changes_the_nested_node_only() {
        let mut root = MultiviewerLayout::default_grid();
        assert!(set_ratio(&mut root, &[Branch::First], 0.25));
        let (_, handles) = geometry(&root, canvas());
        let root_handle = handles
            .iter()
            .find(|handle| handle.path.is_empty())
            .unwrap();
        let nested = handles
            .iter()
            .find(|handle| handle.path == [Branch::First])
            .unwrap();
        assert!((root_handle.ratio - 0.5).abs() < 0.001);
        assert!((nested.ratio - 0.25).abs() < 0.001);
    }

    #[test]
    fn nested_ratio_minimum_is_larger_than_the_sum_of_leaf_minima() {
        let mut root = Template::Grid4.build();
        let new_id = next_pane_id(&root).unwrap();
        assert!(split_pane(&mut root, 1, MultiviewerAxis::Rows, new_id));
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 900.0));
        let (_, handles) = geometry(&root, canvas);
        let root_handle = handles
            .iter()
            .find(|handle| handle.path.is_empty())
            .unwrap();
        let (lo, _) = ratio_bounds(
            &root,
            &root_handle.path,
            root_handle.node_rect.height(),
            MIN_PANE_EXTENT,
        )
        .unwrap();
        let mut at_minimum = root.clone();
        assert!(set_ratio(&mut at_minimum, &root_handle.path, lo));
        let (panes, _) = geometry(&at_minimum, canvas);
        assert!(
            panes
                .iter()
                .all(|pane| pane.rect.height() >= MIN_PANE_EXTENT - 0.05)
        );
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
