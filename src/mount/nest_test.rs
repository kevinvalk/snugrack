use glam::DVec3;
use i_overlay::i_shape::float::area::Area;
use std::f64::consts::TAU;

use super::*;
use crate::mesh;
use crate::mount::tests::lofted;
use crate::silhouette::front_silhouettes;

/// A face just off the grid we look for it on, behind an LED, with edges rounding back as gently
/// as a big radius does at first, 5 mm in the first half millimeter: the opening at the front is
/// the face's own outline, not a cut through the rounding a step behind it.
#[test]
fn the_opening_at_the_front_is_the_face() {
    let mut tris = lofted(&[(-0.23, 40.0, 10.0), (-0.73, 45.0, 10.0), (-60.0, 45.0, 10.0)]);
    let led = crate::Device::boxed([2.0, 2.0, 0.23]).tris.into_iter().map(|t| t.map(|p| p + DVec3::Y * 4.0));
    tris.extend(led);
    let p = Project::default();
    let fit = crate::Device::from(tris).fit(&p, None).unwrap();
    let (lo, hi) = poly::bounds(&fit.nest[0].1).unwrap();
    let extra = (hi[0] - lo[0] - 80.0) / 2.0 - p.fit.nest;
    assert!((0.0..=FAIR + 1e-6).contains(&extra), "{extra} mm wider than the face and its clearance");
}

/// A device whose front edges round over, as most do, here with a 6 mm radius. Running straight
/// between looks half a millimeter apart, the surface cut a millimeter into the rounding near
/// the front.
#[test]
fn the_nest_follows_a_rounded_front() {
    let round = |d: f64| (36.0 - (6.0 - d.min(6.0)).powi(2)).sqrt();
    let depths = [0.0, 0.01, 0.03, 0.06, 0.1, 0.16, 0.25, 0.4, 0.6, 0.9, 1.3, 1.8, 2.4, 3.2, 4.2, 6.0, 60.0];
    follows(&lofted(&depths.map(|d| (-d, 44.0 + round(d), 9.0 + round(d)))));
}

/// A device that runs straight, then steps out: the surface runs straight along it, so the
/// nest only slopes where the device does.
#[test]
fn the_nest_follows_a_step() {
    follows(&lofted(&[(0.0, 40.0, 10.0), (-1.3, 40.0, 10.0), (-1.35, 42.0, 10.0), (-60.0, 42.0, 10.0)]));
}

/// A device whose faceted sides are drafted, as the fronts of many are, between a flat top and
/// bottom. Each look lies straight between its neighbors, so the nest needs no more than the
/// regular ones; and each is the device's outline grown evenly, not simplified its own way,
/// which on such a slope left the surface creased every few tenths of a millimeter.
#[test]
fn the_nest_runs_straight_along_a_drafted_side() {
    let oval = |w: f64| {
        (0..48).map(|i| i as f64 * TAU / 48.0).map(|a| [w * a.cos(), 20.0 * a.sin().clamp(-0.5, 0.5)]).collect()
    };
    let tris = mesh::loft(&[(0.0, oval(40.0)), (-5.0, oval(54.0)), (-60.0, oval(54.0))]);
    follows(&tris);
    let p = Project::default();
    let fit = crate::Device::from(tris.clone()).fit(&p, None).unwrap();
    assert!(fit.nest.len() <= samples(p.build.plate, NEST_STEP).len(), "{} looks", fit.nest.len());
    for (z, look) in &fit.nest {
        let even = poly::offset(&front_silhouettes(&tris, &[-z - fit.recess])[0], p.fit.nest + FAIR);
        let off =
            |a: &Shapes, b: &Shapes| a.iter().flatten().flatten().map(|&q| poly::distance(b, q)).fold(0.0, f64::max);
        let off = off(look, &even).max(off(&even, look));
        assert!(off < 1.5 * poly::RESOLUTION, "the look {z} mm in is {off} mm off the outline grown evenly");
    }
}

/// All through the plate, the nest clears the device by most of its clearance, and by little
/// more than that: the device as it is SEAT shallower and deeper, which is how far from home it may sit.
fn follows(tris: &[Tri]) {
    let p = Project::default();
    let fit = crate::Device::from(tris.to_vec()).fit(&p, None).unwrap();
    let m = fit.module(60.0);
    let depths: Vec<f64> = (0..=(p.build.plate / 0.02).round() as usize).map(|i| i as f64 * 0.02).collect();
    let at = |by: f64| {
        let sweep = front_silhouettes(tris, &depths.iter().map(|d| d + by - fit.recess).collect::<Vec<_>>());
        sweep.into_iter().map(|s| vec![poly::translate(&s, m.shift.x, m.shift.y)]).collect::<Vec<_>>()
    };
    for ((d, shallower), deeper) in depths.iter().zip(at(-SEAT)).zip(at(SEAT)) {
        let nest = section(&m.nest, -d - 1e-9);
        let hits = poly::difference(&poly::offset(&shallower, p.fit.nest - FOLLOW), &nest).area();
        assert!(hits < 1e-3, "{hits} mm² of the device and most of its clearance outside the nest {d} mm in");
        let slack = poly::difference(&nest, &poly::offset(&deeper, p.fit.nest + FAIR + FOLLOW)).area();
        assert!(slack < 1e-3, "{slack} mm² of the nest {d} mm in further from the device than it need be");
    }
}

/// Where the nest is open at `z`, seen from the front.
fn section(nest: &Solid, z: f64) -> Shapes {
    let at = |rings: &Vec<Vec<[f64; 3]>>| {
        let pair = rings.windows(2).find(|w| w[0][0][2] >= z && w[1][0][2] <= z)?;
        let f = (pair[0][0][2] - z) / (pair[0][0][2] - pair[1][0][2]);
        Some(pair[0].iter().zip(&pair[1]).map(|(p, q)| [p[0] + f * (q[0] - p[0]), p[1] + f * (q[1] - p[1])]).collect())
    };
    let lofts = nest.find("nest").into_iter().filter_map(|s| match s {
        Solid::Loft { rings } => at(rings),
        _ => None,
    });
    poly::union_polygons(lofts)
}
