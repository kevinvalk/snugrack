use super::*;

use i_overlay::i_shape::float::area::Area;

/// A loft joins its rings point for point: rings with different numbers of points are a bug,
/// which would leave a solid with a piece missing.
#[test]
#[should_panic(expected = "different numbers of points")]
fn a_loft_needs_rings_of_one_size() {
    let ring = |z: f64, n: usize| (0..n).map(|i| [(i as f64).cos(), (i as f64).sin(), z]).collect();
    Solid::loft(vec![ring(0.0, 3), ring(1.0, 4)]);
}

/// Stacked outlines of other numbers of points, wound either way, become rings of one size, each still its
/// outline, point after point: here a square, an octagon round it, and a triangle round that.
#[test]
fn a_stack_joins_outlines_of_any_size() {
    let gon = |n: usize, r: f64| -> Contour {
        (0..n)
            .map(|i| (i as f64 + 0.5) * std::f64::consts::TAU / n as f64)
            .map(|a| [r * a.cos(), r * a.sin()])
            .collect()
    };
    let mut triangle = gon(3, 9.0);
    triangle.reverse();
    let layers = [(0.0, gon(4, 1.0)), (-1.0, gon(8, 2.0)), (-2.0, triangle)];
    let Solid::Loft { rings } = Solid::stack(&layers) else { panic!("expected a loft") };
    assert!(rings.iter().all(|r| r.len() == rings[0].len()));
    for (ring, (z, outline)) in rings.iter().zip(&layers) {
        let mut points: Vec<_> = ring.iter().map(|p| [p[0], p[1]]).collect();
        points.dedup();
        if points.first() == points.last() {
            points.pop();
        }
        assert!(ring.iter().all(|p| p[2] == *z) && points.len() == outline.len(), "{points:?}");
        assert!((points.area() - outline.area().abs()).abs() < 1e-9, "{points:?}");
    }
}
