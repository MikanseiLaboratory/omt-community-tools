//! Property-based tests for layout editing, geometry and configuration.

use std::collections::BTreeSet;

use egui::{Pos2, Rect, Vec2};
use omt_multiviewer::layout::{self, LayoutHistory, TILE_ASPECT, Template};
use proptest::prelude::*;
use suite_core::{MultiviewerAxis, MultiviewerConfig, MultiviewerFit, MultiviewerLayout};

#[derive(Debug, Clone)]
enum Op {
    SplitNext {
        target: u16,
        axis: bool,
    },
    SplitExplicit {
        target: u16,
        new_id: u16,
        axis: bool,
    },
    Remove {
        target: u16,
    },
    Swap {
        a: u16,
        b: u16,
    },
    Update {
        target: u16,
        url_index: u8,
        label: u8,
        fill: bool,
    },
    Template {
        index: usize,
    },
    Undo,
    Redo,
}

fn axis(bit: bool) -> MultiviewerAxis {
    if bit {
        MultiviewerAxis::Columns
    } else {
        MultiviewerAxis::Rows
    }
}

fn op_strategy() -> BoxedStrategy<Op> {
    prop_oneof![
        (1_u16..100, any::<bool>()).prop_map(|(target, axis)| Op::SplitNext { target, axis }),
        (1_u16..100, 1_u16..100, any::<bool>()).prop_map(|(target, new_id, axis)| {
            Op::SplitExplicit {
                target,
                new_id,
                axis,
            }
        }),
        (1_u16..100).prop_map(|target| Op::Remove { target }),
        (1_u16..100, 1_u16..100).prop_map(|(a, b)| Op::Swap { a, b }),
        (1_u16..100, 0_u8..32, any::<u8>(), any::<bool>()).prop_map(
            |(target, url_index, label, fill)| Op::Update {
                target,
                url_index,
                label,
                fill,
            }
        ),
        (0_usize..Template::ALL.len()).prop_map(|index| Op::Template { index }),
        Just(Op::Undo),
        Just(Op::Redo),
    ]
    .boxed()
}

fn apply(history: &mut LayoutHistory, op: Op) {
    match op {
        Op::SplitNext { target, axis: bit } => {
            if layout::panes(&history.current).len() >= 64 {
                return;
            }
            let Some(new_id) = layout::next_pane_id(&history.current) else {
                return;
            };
            let mut next = history.current.clone();
            if layout::split_pane(&mut next, u64::from(target), axis(bit), new_id) {
                history.replace(next);
            }
        }
        Op::SplitExplicit {
            target,
            new_id,
            axis: bit,
        } => {
            let mut next = history.current.clone();
            if layout::split_pane(&mut next, u64::from(target), axis(bit), u64::from(new_id)) {
                history.replace(next);
            }
        }
        Op::Remove { target } => {
            if let Some(next) = layout::remove_pane(&history.current, u64::from(target)) {
                history.replace(next);
            }
        }
        Op::Swap { a, b } => {
            let mut next = history.current.clone();
            if layout::swap_panes(&mut next, u64::from(a), u64::from(b)) {
                history.replace(next);
            }
        }
        Op::Update {
            target,
            url_index,
            label,
            fill,
        } => {
            let mut next = history.current.clone();
            let url = Some(format!("omt://property/{url_index}"));
            let changed = layout::update_pane(
                &mut next,
                u64::from(target),
                |current_url, current_label, current_fit| {
                    *current_url = url.clone();
                    *current_label = format!("label-{label}");
                    *current_fit = if fill {
                        MultiviewerFit::Fill
                    } else {
                        MultiviewerFit::Fit
                    };
                },
            );
            if changed && next != history.current {
                history.replace(next);
            }
        }
        Op::Template { index } => {
            let template = Template::ALL[index % Template::ALL.len()];
            history.replace(template.build());
        }
        Op::Undo => {
            let _ = history.undo();
        }
        Op::Redo => {
            let _ = history.redo();
        }
    }
}

fn assert_geometry(layout: &MultiviewerLayout, canvas: Rect) {
    let panes = layout::panes(layout);
    let geometries = layout::geometry(layout, canvas);
    assert_eq!(geometries.len(), panes.len());
    assert_eq!(
        panes.iter().map(|pane| pane.id).collect::<Vec<_>>(),
        geometries.iter().map(|pane| pane.id).collect::<Vec<_>>()
    );
    let tolerance = 0.05;
    let mosaic = layout::mosaic_rect(layout, canvas);
    assert!(mosaic.width().is_finite() && mosaic.height().is_finite());
    assert!(mosaic.width() > 0.0 && mosaic.height() > 0.0);
    assert!(canvas.expand(tolerance).contains_rect(mosaic));
    let mut area = 0.0_f32;
    for (index, geometry) in geometries.iter().enumerate() {
        let rect = geometry.rect;
        assert!(rect.left().is_finite() && rect.right().is_finite());
        assert!(rect.top().is_finite() && rect.bottom().is_finite());
        assert!(rect.width() >= -tolerance);
        assert!(rect.height() >= -tolerance);
        assert!(canvas.expand(tolerance).contains_rect(rect));
        assert!(
            (rect.width() / rect.height() - TILE_ASPECT).abs() < 0.01,
            "pane {} is not 16:9: {}x{}",
            geometry.id,
            rect.width(),
            rect.height()
        );
        area += rect.width().max(0.0) * rect.height().max(0.0);
        for other in &geometries[index + 1..] {
            let intersection = rect.intersect(other.rect);
            let overlap = intersection.width().max(0.0) * intersection.height().max(0.0);
            assert!(overlap <= 0.05, "panes overlap by {overlap} points^2");
        }
    }
    let expected = mosaic.width() * mosaic.height();
    let slack = expected.max(1.0) * 0.002 + 0.1;
    assert!(
        (area - expected).abs() <= slack,
        "area {area} != mosaic {expected}"
    );
}

fn assert_layout(layout: &MultiviewerLayout) {
    layout.validate().unwrap();
    let urls = layout::panes_for_sources(layout);
    let unique: BTreeSet<&str> = urls.iter().map(String::as_str).collect();
    assert_eq!(unique.len(), urls.len());
    let panes = layout::panes(layout);
    let ids: BTreeSet<u64> = panes.iter().map(|pane| pane.id).collect();
    assert_eq!(ids.len(), panes.len());
    for canvas in [
        Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 900.0)),
        Rect::from_min_size(Pos2::ZERO, Vec2::new(320.0, 180.0)),
        Rect::from_min_size(Pos2::ZERO, Vec2::new(1.0, 1.0)),
    ] {
        assert_geometry(layout, canvas);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn arbitrary_operations_preserve_layout_geometry_and_history(
        ops in prop::collection::vec(op_strategy(), 0..48),
        show_meters in any::<bool>(),
    ) {
        let mut history = LayoutHistory::new(MultiviewerLayout::default_grid());
        for op in ops {
            apply(&mut history, op);
            assert_layout(&history.current);

            let config = MultiviewerConfig {
                schema_version: suite_core::MULTIVIEWER_SCHEMA_VERSION,
                layout: history.current.clone(),
                show_meters,
            };
            let json = serde_json::to_string(&config).unwrap();
            let roundtrip: MultiviewerConfig = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(roundtrip, config);

            let current = history.current.clone();
            let mut probe = history.clone();
            if probe.can_undo() {
                prop_assert!(probe.undo());
                assert_layout(&probe.current);
                prop_assert!(probe.redo());
                prop_assert_eq!(&probe.current, &current);
            }
            if history.can_redo() {
                let mut probe = history.clone();
                prop_assert!(probe.redo());
                assert_layout(&probe.current);
                prop_assert!(probe.undo());
                prop_assert_eq!(&probe.current, &current);
            }
        }
    }

    #[test]
    fn every_tile_stays_16_9(
        ops in prop::collection::vec(op_strategy(), 0..48),
    ) {
        let mut history = LayoutHistory::new(MultiviewerLayout::default_grid());
        for op in ops {
            apply(&mut history, op);
        }
        for canvas in [
            Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 900.0)),
            Rect::from_min_size(Pos2::ZERO, Vec2::new(320.0, 180.0)),
            Rect::from_min_size(Pos2::ZERO, Vec2::new(1.0, 1.0)),
        ] {
            for pane in layout::geometry(&history.current, canvas) {
                prop_assert!((pane.rect.width() / pane.rect.height() - TILE_ASPECT).abs() < 0.01);
            }
        }
    }

    #[test]
    fn picture_rect_stays_inside_pane_and_preserves_aspect(
        pane_w in 0.01_f32..10_000.0,
        pane_h in 0.01_f32..10_000.0,
        source_w in 0.01_f32..10_000.0,
        source_h in 0.01_f32..10_000.0,
        fill in any::<bool>(),
    ) {
        let pane = Rect::from_min_size(Pos2::new(-50.0, 20.0), Vec2::new(pane_w, pane_h));
        let source = Vec2::new(source_w, source_h);
        let fit = if fill { MultiviewerFit::Fill } else { MultiviewerFit::Fit };
        let (target, uv) = layout::picture_rect(pane, source, fit);
        prop_assert!(target.width().is_finite() && target.height().is_finite());
        prop_assert!(uv.width().is_finite() && uv.height().is_finite());
        prop_assert!(pane.expand(0.05).contains_rect(target));
        prop_assert!(uv.left() >= -0.001 && uv.right() <= 1.001);
        prop_assert!(uv.top() >= -0.001 && uv.bottom() <= 1.001);
        let pane_aspect = pane.width() / pane.height();
        let source_aspect = source.x / source.y;
        match fit {
            MultiviewerFit::Fit => {
                prop_assert!((uv.left() - 0.0).abs() < 0.001);
                prop_assert!((uv.right() - 1.0).abs() < 0.001);
                prop_assert!((target.width() / target.height() - source_aspect).abs()
                    <= source_aspect * 0.002 + 0.001);
            }
            MultiviewerFit::Fill => {
                prop_assert_eq!(target, pane);
                let uv_aspect = uv.width() / uv.height();
                let expected = pane_aspect / source_aspect;
                prop_assert!((uv_aspect - expected).abs() <= expected * 0.002 + 0.001);
            }
        }
    }

    #[test]
    fn edge_drop_never_reports_an_outside_point(
        x in -100.0_f32..1100.0,
        y in -100.0_f32..1100.0,
        width in 0.0_f32..1000.0,
        height in 0.0_f32..1000.0,
    ) {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height));
        let point = Pos2::new(x, y);
        let result = layout::edge_drop_axis(rect, point);
        if !rect.contains(point) {
            prop_assert!(result.is_none());
        }
        if let Some((axis, _)) = result {
            prop_assert!(rect.contains(point));
            let _ = axis;
        }
    }
}

#[test]
fn pane_id_allocation_does_not_overflow() {
    let layout = MultiviewerLayout::default_grid();
    assert_eq!(layout::next_pane_id(&layout), Some(5));
    let max = MultiviewerLayout::Split {
        axis: MultiviewerAxis::Columns,
        first: Box::new(MultiviewerLayout::Pane {
            id: u64::MAX,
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
    assert_eq!(layout::next_pane_id(&max), None);
}

#[test]
fn split_rejects_duplicate_and_zero_ids() {
    let mut layout = MultiviewerLayout::default_grid();
    let before = layout.clone();
    assert!(!layout::split_pane(
        &mut layout,
        1,
        MultiviewerAxis::Rows,
        1
    ));
    assert!(!layout::split_pane(
        &mut layout,
        1,
        MultiviewerAxis::Rows,
        0
    ));
    assert_eq!(layout, before);
}

#[test]
fn picture_rect_rejects_degenerate_inputs_without_nan() {
    let pane = Rect::from_min_size(Pos2::ZERO, Vec2::new(0.0, 100.0));
    for fit in [MultiviewerFit::Fit, MultiviewerFit::Fill] {
        let (target, uv) = layout::picture_rect(pane, Vec2::new(1920.0, 1080.0), fit);
        assert!(!target.width().is_nan() && !target.height().is_nan());
        assert!(!uv.width().is_nan() && !uv.height().is_nan());
    }
}
