use glam::DVec3;
use i_overlay::i_shape::float::area::Area;
use std::f64::consts::TAU;

use super::*;
use crate::mesh;
use crate::mount::tests::lofted;
use crate::silhouette::front_silhouettes;

/// A face just off the grid we look for it on, behind an LED, with edges rounding back as gently
/// as a big radius does at first, 5 mm in the first half millimeter: the opening at the front is
/// the face's own outline, looked at FLAT behind it, not a cut through the rounding a step behind it.
#[test]
fn the_opening_at_the_front_is_the_face() {
    let mut tris = lofted(&[(-0.23, 40.0, 10.0), (-0.73, 45.0, 10.0), (-60.0, 45.0, 10.0)]);
    let led = crate::Device::boxed([2.0, 2.0, 0.23]).tris.into_iter().map(|t| t.map(|p| p + DVec3::Y * 4.0));
    tris.extend(led);
    let p = Project::default();
    let fit = crate::Device::from(tris).fit(&p, None).unwrap();
    let (lo, hi) = poly::bounds(&fit.nest[0].1).unwrap();
    let extra = (hi[0] - lo[0] - 80.0) / 2.0 - p.fit.nest;
    assert!((0.0..=FAIR + 10.0 * FLAT + 1e-6).contains(&extra), "{extra} mm wider than the face and its clearance");
}

/// A face a hair out of flat, as real models' are, here a corner 0.0003 mm behind the rest: the opening at the front
/// is all of it, as of a flat one, not cut off across that corner, which left plate a hair thin in the opening.
#[test]
fn the_opening_at_the_front_is_all_of_a_face_a_hair_out_of_flat() {
    let face = poly::rounded_rect(-40.0, 0.0, 40.0, 20.0, 0.0);
    let flat = mesh::loft(&[(0.0, face.clone()), (-60.0, face)]);
    let off =
        flat.iter().map(|t| t.map(|q| if q.z == 0.0 && q.x > 0.0 && q.y == 0.0 { q - 3e-4 * DVec3::Z } else { q }));
    let p = Project::default();
    let opening = |tris: Vec<Tri>| crate::Device::from(tris).fit(&p, None).unwrap().nest[0].1.area();
    let (a, b) = (opening(off.collect()), opening(flat));
    assert!((a - b).abs() < 1e-3, "{a} mm² open at the front, {b} mm² in front of a flat face");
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

/// A port at the right edge of a face, whose mouth the device's edges, rounding over behind the face with a 6 mm
/// radius, close round there, as round the Flex 2.5G-5's USB-C port. Where that's within a LAYER of the front, the
/// opening at the front clears its mouth too, rather than leaving a skin of plate a hair thick in front of it; where
/// it's deeper, the plate stands in the mouth as a rim that prints.
#[test]
fn the_opening_at_the_front_clears_a_port_at_the_edge_of_the_face() {
    for (deep, clear) in [(0.1, true), (0.5, false)] {
        let block = |x0, y0, x1, y1| {
            let face = poly::rounded_rect(x0, y0, x1, y1, 0.0);
            mesh::loft(&[(0.0, face.clone()), (-deep, face)])
        };
        let mut tris =
            [block(-44.0, -9.0, 40.0, 9.0), block(40.0, 2.0, 44.0, 9.0), block(40.0, -9.0, 44.0, -2.0)].concat();
        // Open in front, so that the port runs all the way back.
        let round = |d: f64| (36.0 - (6.0 - d.min(6.0)).powi(2)).sqrt();
        let depths = [0.0, 0.01, 0.03, 0.06, 0.1, 0.16, 0.25, 0.4, 0.6, 0.9, 1.3, 1.8, 2.4, 3.2, 4.2, 6.0, 60.0];
        let shell = lofted(&depths.map(|d| (-deep - d, 44.0 + round(d), 9.0 + round(d))));
        tris.extend(shell.into_iter().filter(|t| t.iter().any(|v| v.z != t[0].z)));

        let fit = crate::Device::from(tris).fit(&Project::default(), None).unwrap();
        let plate = poly::difference(&poly::rect(40.0, -2.0, 44.0, 2.0), &fit.nest[0].1).area();
        assert!((plate < 1e-3) == clear, "{deep}: {plate} mm² of plate in front of the port's mouth");
        let (lo, hi) = poly::bounds(&fit.nest[0].1).unwrap();
        assert!(
            hi[0] < 44.5 && hi[1] < 9.5 && lo[1] > -9.5,
            "{deep}: the opening at the front reaches {lo:?} to {hi:?}, past the face"
        );
    }
}

/// A device open in front, a tube whose walls only meet a little behind the face, too tight a fit to hold flush, so
/// it sits behind a lip: in front of its face the opening is its outline less the lip, not a sliver of the rim that
/// the lip didn't quite take, which the nest ran out from to the whole outline in a few hundredths of a millimeter.
#[test]
fn the_lip_runs_round_a_face_that_is_only_a_rim() {
    let slab = |x0, y0, x1, y1| {
        let face = poly::rounded_rect(x0, y0, x1, y1, 0.0);
        mesh::loft(&[(0.0, face.clone()), (-60.0, face)])
    };
    let walls = [slab(-50.0, 0.0, 50.0, 1.0), slab(-50.0, 19.0, 50.0, 20.0)];
    let sides = [slab(-50.0, 1.1, -49.0, 18.9), slab(49.0, 1.1, 50.0, 18.9)];
    let p = Project::default();
    let fit = crate::Device::from([walls, sides].concat().concat()).fit(&p, None).unwrap();
    assert_eq!(fit.front, crate::rack::Front::Lip);
    let grown = p.fit.nest + FAIR - super::super::LIP;
    let (lo, hi) = poly::bounds(&fit.nest[0].1).unwrap();
    assert!(
        (lo[0] + 50.0 + grown).abs() < 0.01 && (hi[1] - 20.0 - grown).abs() < 0.01,
        "the opening at the front runs from {lo:?} to {hi:?}"
    );
}

/// An outline that grows deeper down while a side stays put, as a device's straight sides do, to within the hair that
/// sums leave points apart: the nest runs on through it as one surface, not as a second one starting a layer early
/// over the first, whose faces a hair apart the CAD kernel stretches to close.
#[test]
fn the_nest_runs_on_past_a_side_that_stays_put() {
    let layer = |d: f64| (-d, vec![poly::rounded_rect(-10.0 - d, -d, 10.0 - d * 1e-7, 10.0, 0.0)]);
    let lofts = match pocket(&[layer(0.0), layer(1.0), layer(2.0)], -3.0) {
        Solid::Union { children } => children.len(),
        _ => 1,
    };
    assert_eq!(lofts, 1);
}
