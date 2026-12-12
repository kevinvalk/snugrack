use super::*;

fn width(s: &Shapes) -> f64 {
    let (lo, hi) = poly::bounds(s).unwrap();
    hi[0] - lo[0]
}

/// Facets seen almost edge-on, as a rounded edge is along its length, project to slivers a millionth
/// of a millimeter wide along the same line. Hundreds of them took the union a second, and a real
/// model's design twenty.
#[test]
fn slivers_along_a_line_union_quickly() {
    let mut seed = 7u64;
    let mut random = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let at = |t: f64, off: f64, z: f64| DVec3::new(t * 0.8 - off * 0.6, t * 0.6 + off * 0.8, z);
    let tris: Vec<Tri> = (0..300)
        .map(|_| {
            let (t, len, off) = (random() * 0.6, 0.2 + random() * 0.6, (random() - 0.5) * 1e-6);
            [at(t, off, -0.2), at(t + len, off, -0.8), at(t + len, off + random() * 1e-6, -0.5)]
        })
        .collect();
    let started = std::time::Instant::now();
    front_silhouettes(&tris, &[1.0]);
    assert!(started.elapsed().as_secs_f64() < 0.25, "took {:?}", started.elapsed());
}

#[test]
fn silhouettes_grow_with_the_chamfer_from_either_end() {
    let depths = [0.0, 1.0, 2.5, 5.0, 30.0];
    // A device 100 wide, 20 tall and 60 deep whose four vertical edges are chamfered 5 mm at
    // 45 degrees, front and back: 90 wide at both faces, 100 from 5 mm in.
    let ring = |z: f64, w: f64| (z, poly::rounded_rect(-w, 0.0, w, 20.0, 0.0));
    let chamfered = crate::mesh::loft(&[ring(0.0, 45.0), ring(-5.0, 50.0), ring(-55.0, 50.0), ring(-60.0, 45.0)]);
    for mut sweep in [Sweep::front(&chamfered), Sweep::rear(&chamfered)] {
        let widths: Vec<f64> = depths.iter().map(|&d| width(sweep.to(d))).collect();
        for (w, expected) in widths.iter().zip([90.0, 92.0, 95.0, 100.0, 100.0]) {
            assert!((w - expected).abs() < 1e-6, "{widths:?}");
        }
    }
}
