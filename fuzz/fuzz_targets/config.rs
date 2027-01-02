//! Parse arbitrary bytes as `multiviewer.json` and exercise valid layouts.

#![no_main]

use emath::{Pos2, Rect, Vec2};
use libfuzzer_sys::fuzz_target;
use multiviewer_core as layout;
use suite_core::MultiviewerConfig;

fn exercise(config: MultiviewerConfig) {
    if config.layout.validate().is_err() {
        return;
    }
    let json = serde_json::to_string(&config).expect("valid config serializes");
    let roundtrip: MultiviewerConfig =
        serde_json::from_str(&json).expect("serialized config deserializes");
    assert_eq!(roundtrip, config);

    for (width, height) in [
        (1600.0, 900.0),
        (320.0, 180.0),
        (1.0, 1.0),
        (0.0, 0.0),
        (900.0, 1600.0),
    ] {
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height));
        let panes = layout::geometry(&config.layout, canvas);
        let expected = layout::panes(&config.layout).len();
        assert_eq!(panes.len(), expected);
        let mosaic = layout::mosaic_rect(&config.layout, canvas);
        let mut area = 0.0_f32;
        for pane in &panes {
            assert!(pane.rect.width().is_finite() && pane.rect.height().is_finite());
            assert!(pane.rect.width() >= 0.0 && pane.rect.height() >= 0.0);
            if pane.rect.height() > 0.0 {
                assert!(
                    (pane.rect.width() / pane.rect.height() - layout::TILE_ASPECT).abs() < 0.01
                );
            }
            area += pane.rect.width() * pane.rect.height();
            for fit in [
                suite_core::MultiviewerFit::Fit,
                suite_core::MultiviewerFit::Fill,
            ] {
                let (target, uv) = layout::picture_rect(pane.rect, Vec2::new(1920.0, 1080.0), fit);
                assert!(target.width().is_finite() && target.height().is_finite());
                assert!(uv.width().is_finite() && uv.height().is_finite());
            }
        }
        let expected_area = mosaic.width() * mosaic.height();
        assert!((area - expected_area).abs() <= expected_area.max(1.0) * 0.005 + 0.1);
    }
}

fuzz_target!(|data: &[u8]| {
    if let Ok(config) = serde_json::from_slice::<MultiviewerConfig>(data) {
        exercise(config);
    }
});
