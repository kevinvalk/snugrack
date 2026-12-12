use super::*;

/// A teardrop's point leans as far from the vertical as it may, `lean` up per millimeter across, and its sides
/// meet the circle where they run on along it, so the hole is round up to them.
#[test]
fn a_teardrops_point_leans_as_far_as_it_may() {
    for lean in [0.5, 1.0, 1.0 / 55f64.to_radians().tan()] {
        let c = teardrop(0.0, 0.0, 2.0, lean);
        let tip = c[c.len() - 1];
        for side in [c[0], c[c.len() - 2]] {
            let (across, up) = ((side[0] - tip[0]).abs(), side[1] - tip[1]);
            assert!((up - lean * across).abs() < 1e-9, "{lean}: {side:?} from {tip:?}");
            // Square to the radius there: the side is tangent.
            assert!((side[0] * (side[0] - tip[0]) + side[1] * (side[1] - tip[1])).abs() < 1e-9, "{lean}");
        }
    }
}

/// Letters stand clear of each other, by more than a line a nozzle draws, even at the smallest size we cut.
#[test]
fn letters_stand_apart() {
    let (height, stroke) = (2.5, 0.6);
    let said = text(&["collar 0.2".to_string()], height, stroke);
    // c, o, l, l, a, r, 0, the point and 2: each a shape of its own, as far apart across as down.
    assert_eq!(said.len(), 9);
    let mut spans: Vec<(f64, f64)> =
        said.iter().map(|s| bounds(&vec![s.clone()]).map(|(a, b)| (a[0], b[0])).unwrap()).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(spans.windows(2).all(|w| w[1].0 - w[0].1 > 0.4), "{spans:?}");
    // The tail of the g clear of the l below it: the line under starts its letters' tops below 1.5 heights.
    let said = text(&["cage".to_string(), "collar".to_string()], height, stroke);
    let (upper, lower): (Shapes, Shapes) =
        said.into_iter().partition(|s| bounds(&vec![s.clone()]).unwrap().1[1] > 1.5 * height);
    let [upper, lower] = [upper, lower].map(|s| offset(&s, 0.2));
    assert!(intersection(&upper, &lower).area() < 1e-6, "lines less than 0.4 mm apart");
}

/// A square's corners are sharp; rounded by a millimeter, they aren't.
#[test]
fn sharp_corners_are_the_ones_under_a_radius() {
    assert_eq!(sharp_corners(&[rounded_rect(0.0, 0.0, 10.0, 5.0, 0.0)]).len(), 4);
    assert_eq!(sharp_corners(&[rounded_rect(0.0, 0.0, 10.0, 5.0, 1.0)]), Vec::<P2>::new());
    assert_eq!(sharp_corners(&[fillet(&rounded_rect(0.0, 0.0, 10.0, 5.0, 0.0), 1.0)]), Vec::<P2>::new());
}

#[test]
fn union_handles_mixed_winding() {
    let a = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]];
    let b = vec![[0.0, 10.0], [10.0, 10.0], [0.0, 0.0]];
    let u = union_polygons([a, b]);
    assert_eq!(u.len(), 1);
    assert!((u.area() - 100.0).abs() < 1e-6);
}

#[test]
fn offset_grows_and_shrinks() {
    let s = vec![vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]]];
    for (delta, lo, hi) in [(1.0, -1.0, 11.0), (-1.0, 1.0, 9.0)] {
        let (mn, mx) = bounds(&offset(&s, delta)).unwrap();
        assert!((mn[0] - lo).abs() < 1e-3 && (mx[0] - hi).abs() < 1e-3);
    }
}

/// A wobbly edge comes out straight, and nothing of the original is left outside.
#[test]
fn fairing_straightens_and_only_grows() {
    let mut c: Contour = (0..=100).map(|i| [i as f64 / 10.0, if i % 2 == 0 { 0.0 } else { 0.03 }]).collect();
    c.extend([[10.0, 10.0], [0.0, 10.0]]);
    let wobbly = vec![vec![c]];
    let fair = fair(&wobbly, 0.05);
    assert!(difference(&wobbly, &fair).area() < 1e-6, "it cut into the original");
    let points: usize = fair.iter().flatten().map(Vec::len).sum();
    assert!(points < 30, "{points} points");
}
