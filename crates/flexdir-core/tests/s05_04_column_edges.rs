//! Spec 05 `## 마우스 동작` (4th `##` heading) `### 컬럼 경계 끌기와 더블클릭`: the drag width
//! and the autofit width, with the spec's examples.
use flexdir_core::layout::{autofit_width, column_drag_width};

#[test]
fn s05_04_column_drag_width() {
    #[rustfmt::skip]
    const CASES: &[(f32, f32, f32, f32)] = &[
        // (start width, start x, x, width)
        (120.0, 300.0, 320.0, 140.0),
        (120.0, 300.0, 280.0, 100.0),
        (60.0, 300.0, -200.0, 32.0),
        // derived: NaN falls to the minimum
        (f32::NAN, 0.0, 10.0, 32.0),
    ];
    for &(start, from, x, width) in CASES {
        assert_eq!(
            column_drag_width(start, from, x),
            width,
            "{start} from {from} to {x}"
        );
    }
}

#[test]
fn s05_04_autofit_width() {
    #[rustfmt::skip]
    let cases: &[(&[f32], Option<f32>)] = &[
        (&[120.0, 200.0, 80.0], Some(202.0)),
        (&[4.0, 10.0], Some(32.0)),
        (&[f32::NAN, f32::INFINITY, 100.0], Some(102.0)),
        (&[], None),
        (&[f32::NAN, 0.0, -5.0], None),
    ];
    for &(measured, width) in cases {
        assert_eq!(autofit_width(measured), width, "{measured:?}");
    }
}
