//! Mutate layouts with arbitrary operation sequences and check invariants.

#![no_main]

use arbitrary::Arbitrary;
use emath::{Pos2, Rect, Vec2};
use libfuzzer_sys::fuzz_target;
use multiviewer_core::{self as layout, LayoutHistory, TILE_ASPECT, Template};
use suite_core::{MultiviewerAxis, MultiviewerFit, MultiviewerLayout};

#[derive(Debug, Arbitrary)]
struct Input {
    seed: u64,
    ops: Vec<Op>,
}

#[derive(Debug, Arbitrary)]
enum Op {
    SplitNext {
        target: u16,
        columns: bool,
    },
    SplitExplicit {
        target: u16,
        new_id: u16,
        columns: bool,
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
        fill: bool,
    },
    Template {
        index: u8,
    },
    Undo,
    Redo,
}

fn axis(columns: bool) -> MultiviewerAxis {
    if columns {
        MultiviewerAxis::Columns
    } else {
        MultiviewerAxis::Rows
    }
}

fn check(layout: &MultiviewerLayout) {
    layout
        .validate()
        .expect("operation must keep the layout valid");
    for canvas in [
        Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 900.0)),
        Rect::from_min_size(Pos2::ZERO, Vec2::new(320.0, 180.0)),
        Rect::from_min_size(Pos2::ZERO, Vec2::new(1.0, 1.0)),
    ] {
        let panes = layout::panes(layout);
        let geometries = layout::geometry(layout, canvas);
        assert_eq!(geometries.len(), panes.len());
        let mosaic = layout::mosaic_rect(layout, canvas);
        let mut area = 0.0_f32;
        for (index, geometry) in geometries.iter().enumerate() {
            let rect = geometry.rect;
            assert!(rect.width().is_finite() && rect.height().is_finite());
            assert!(rect.width() >= -0.05 && rect.height() >= -0.05);
            assert!(canvas.expand(0.05).contains_rect(rect));
            if rect.height() > 0.0 {
                assert!((rect.width() / rect.height() - TILE_ASPECT).abs() < 0.01);
            }
            area += rect.width().max(0.0) * rect.height().max(0.0);
            for other in &geometries[index + 1..] {
                let intersection = rect.intersect(other.rect);
                let overlap = intersection.width().max(0.0) * intersection.height().max(0.0);
                assert!(overlap <= 0.05);
            }
        }
        let expected = mosaic.width() * mosaic.height();
        assert!((area - expected).abs() <= expected.max(1.0) * 0.003 + 0.1);
    }
}

fn apply(history: &mut LayoutHistory, op: Op) {
    match op {
        Op::SplitNext { target, columns } => {
            if layout::panes(&history.current).len() >= 64 {
                return;
            }
            let Some(new_id) = layout::next_pane_id(&history.current) else {
                return;
            };
            let mut next = history.current.clone();
            if layout::split_pane(&mut next, u64::from(target), axis(columns), new_id) {
                history.replace(next);
            }
        }
        Op::SplitExplicit {
            target,
            new_id,
            columns,
        } => {
            let mut next = history.current.clone();
            if layout::split_pane(
                &mut next,
                u64::from(target),
                axis(columns),
                u64::from(new_id),
            ) {
                history.replace(next);
            }
        }
        Op::Remove { target } => {
            if let Some(next) = layout::remove_pane(&history.current, u64::from(target))
                && next != history.current
            {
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
            fill,
        } => {
            let mut next = history.current.clone();
            let url = Some(format!("omt://fuzz/{}", url_index % 32));
            let changed = layout::update_pane(
                &mut next,
                u64::from(target),
                |current_url, current_label, current_fit| {
                    *current_url = url.clone();
                    *current_label = "fuzz".into();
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
            let template = Template::ALL[index as usize % Template::ALL.len()];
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

fuzz_target!(|data: &[u8]| {
    let Ok(input) = Input::arbitrary(&mut arbitrary::Unstructured::new(data)) else {
        return;
    };
    let initial = Template::ALL[input.seed as usize % Template::ALL.len()].build();
    let mut history = LayoutHistory::new(initial);
    for op in input.ops.into_iter().take(48) {
        apply(&mut history, op);
        check(&history.current);
    }
    let mut probe = history.clone();
    if probe.can_undo() {
        let before = probe.current.clone();
        assert!(probe.undo());
        check(&probe.current);
        assert!(probe.redo());
        assert_eq!(probe.current, before);
    }
});
