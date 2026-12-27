use i_overlay::i_shape::float::area::Area;

use super::*;
use crate::csg::Axis;
use crate::mount::tests::{along, extruded, vents};
use crate::mount::{EPS, RIDGE};
use crate::poly::Shapes;
use crate::project::Settings;

/// At this depth the old single side window left four independent corners growing through the long diagonals.
#[test]
fn the_brace_supports_the_diagonals_and_hides_the_seams() {
    let fit = crate::Device::boxed([185.0, 30.0, 135.0]).fit(Settings::default()).unwrap();
    let m = fit.module(44.0);
    let front = fit.build.z_collar() - BAND;
    let mut starts = Vec::new();
    for vent in vents(&m, "side openings") {
        let mut openings = vent.openings.iter().collect::<Vec<_>>();
        openings.sort_by(|a, b| along(a)[0].total_cmp(&along(b)[0]));
        assert_eq!(openings.len(), 2);
        let [lo, hi] = [along(openings[0])[1], along(openings[1])[0]];
        assert!((hi - lo - RAIL).abs() < 1e-5);
        for (opening, z) in openings.into_iter().zip([lo, hi]) {
            let ends = opening.iter().filter(|p| (p[1] - z).abs() < 1e-5).map(|p| p[0]).collect::<Vec<_>>();
            assert_eq!(ends.len(), 2);
            assert!((ends[1] - ends[0]).abs() <= 10.0, "wide bridge at the brace: {ends:?}");
        }
        starts.push(hi);
    }
    assert_eq!(starts.len(), 2);
    let first = vents(&m, "top openings")
        .chain(vents(&m, "bottom openings"))
        .map(|vent| {
            let edge = poly::bounds(&vent.openings).unwrap().0[0];
            vent.openings.iter().flatten().filter(|p| p[0] < edge + 0.01).map(|p| p[1]).fold(f64::MIN, f64::max)
        })
        .fold(front, f64::min);
    assert!(starts.iter().all(|&end| (0.0..RAIL).contains(&(first - end))), "brace ends {starts:?}, turn at {first}");
    let grooves = m.cage.prisms("seam grooves");
    let [(lo, hi, profiles)] = grooves.as_slice() else { panic!("no grooves") };
    assert!(*lo < starts[0] && *lo > starts[0] - RAIL && *hi < front);
    assert_eq!(profiles.len(), 4);
    let cavity = m.cage.prisms("cavity")[0].2;
    let outside = m.cage.prisms("cage shell")[0].2;
    for profile in *profiles {
        assert!(profile.iter().any(|&p| poly::inside(cavity, p)), "groove doesn't open into the cavity");
        let depth = profile
            .iter()
            .copied()
            .filter(|&p| !poly::inside(cavity, p))
            .map(|p| poly::distance(&cavity, p))
            .fold(0.0, f64::max);
        assert!((depth - 0.5).abs() < 0.01);
        assert!(profile.iter().all(|&p| poly::distance(&outside, p) >= 2.0));
    }
}

#[test]
fn grooves_need_a_tall_open_cage_and_wall_to_spare() {
    for (depth, wall, open) in [(100.0, 2.51, true), (135.0, 2.0, true), (135.0, 2.51, false)] {
        let mut p = Settings::default();
        p.build.wall = wall;
        p.build.vents = open;
        let m = crate::Device::boxed([185.0, 30.0, depth]).fit(p).unwrap().module(44.0);
        assert!(m.cage.find("seam grooves").is_empty());
    }
}

/// A deep device with room behind it has a long cage: its side openings run its length, behind where the device
/// rests too, closed only round the shoulders it rests on and over its back corners, and where they'd be taller than
/// their unsupported span, braces a rail wide split them. The top and bottom ones stay whole.
#[test]
fn long_side_openings_are_braced() {
    let p = Settings::default();
    let fit =
        crate::Device::boxed([60.0, 30.0, 200.0]).fit(Settings { room: Some([0.0, 100.0, 0.0, 0.0]), ..p }).unwrap();
    let m = fit.module(43.65);
    let held = [fit.z_rest - SHOULDER - LAND - RAIL, fit.z_rest + CLOSED * 200.0];
    assert_eq!(vents(&m, "side openings").count(), 2);
    for vent in vents(&m, "side openings") {
        // But for the slots on to the collar.
        let mut runs: Vec<[f64; 2]> = vent.openings.iter().map(along).filter(|r| r[1] < p.build.z_collar()).collect();
        runs.sort_by(|a, b| a[0].total_cmp(&b[0]));
        runs.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-6);
        let (behind, ahead): (Vec<[f64; 2]>, Vec<_>) = runs.iter().partition(|r| r[1] <= held[0]);
        assert!(behind.len() == 1 && ahead.len() >= 2 && ahead.iter().all(|r| r[0] >= held[1]), "{runs:?}");
        assert!(behind.iter().all(|[lo, hi]| hi - lo <= REAR_SPAN + 1e-6), "{runs:?}");
        assert!(ahead.iter().all(|[lo, hi]| hi - lo <= SIDE_SPAN + 1e-6), "{runs:?}");
        assert!(ahead.windows(2).all(|w| (w[1][0] - w[0][1] - RAIL).abs() < 1e-6), "{runs:?}");
    }
    for name in ["top openings", "bottom openings"] {
        let vent = vents(&m, name).next().unwrap();
        let first = along(&vent.openings[0]);
        assert!(vent.openings.iter().all(|o| (along(o)[0] - first[0]).abs() < 1e-6), "{name}");
    }
}

/// The device's back corners rest on the cage's side walls: over the back fifth of a 100 mm deep
/// device, give or take the clearance, the side openings leave them closed.
#[test]
fn the_side_walls_hold_the_back_corners() {
    let p = Settings::default();
    let fit = crate::Device::boxed([150.0, 30.0, 100.0]).fit(p).unwrap();
    let m = fit.module(44.0);
    let zs: Vec<f64> = vents(&m, "side openings").flat_map(|v| v.openings.iter().flatten().map(|q| q[1])).collect();
    let back = -fit.recess - fit.size.z;
    let nearest = zs.iter().copied().fold(f64::INFINITY, f64::min);
    assert!(!zs.is_empty() && nearest > back + 19.0, "open from {} mm off the back", nearest - back);
}

/// Between the tongues, the openings in the top and bottom walls reach the band the collar grips, and further back the
/// outermost reach on out beside the tongues to a COLUMN short of the sides' openings, which stop half a rail short of
/// the top, or in the bottom wall to where the floor stops running flat, short of the ledges, and without them a COLUMN
/// short of the sides' openings, which start just above the floor: none stop short under the tongues. They take most of
/// that, bridge at most BRIDGE, and keep a rail, less the overlap, clear of all the latch cuts and adds.
#[test]
fn the_openings_pass_beside_the_tongues() {
    for air in [0.0, 2.0] {
        let mut p = Settings::default();
        p.build.air = air;
        // Deep enough for the openings to step out behind the tongues, all the way to the sides.
        let fit = crate::Device::boxed([150.0, 30.0, 150.0]).fit(p).unwrap();
        let m = fit.module(60.0);
        let (lo, hi) = poly::bounds(&fit.cavity).unwrap();
        let front = -p.build.plate - p.build.collar_depth - BAND;
        // What the latch cuts and adds in the walls' (z, x), with the y of their middle: through the wall as they
        // are, and each pad as a box, less its end.
        let ends: Vec<_> =
            m.cage.prisms("pad end").into_iter().map(|(lo, hi, cs)| (lo, hi, vec![cs.to_vec()])).collect();
        let latch = ["tongue cut", "latch pad", "latch hole"].map(|n| m.cage.find(n)).concat();
        // What's cut along x only trims a pad.
        let latch: Vec<(f64, Shapes)> = latch
            .into_iter()
            .filter_map(|s| match s {
                Solid::Extrude { axis: Axis::Y, contours, lo, hi } => Some(((lo + hi) / 2.0, vec![contours.clone()])),
                Solid::Extrude { axis: Axis::Z, contours, lo, hi } => {
                    let (a, b) = poly::bounds(contours).unwrap();
                    let y = (a[1] + b[1]) / 2.0;
                    let own = ends.iter().filter(|(l, h, _)| (*l..*h).contains(&y));
                    Some((y, own.fold(poly::rect(*lo, a[0], *hi, b[0]), |pad, (.., end)| poly::difference(&pad, end))))
                }
                _ => None,
            })
            .collect();
        for (name, top) in [("top openings", true), ("bottom openings", false)] {
            let vent = vents(&m, name).next().unwrap_or_else(|| panic!("{air}: no {name}"));
            let (a, b) = poly::bounds(&vent.openings).unwrap();
            let reach = |o: &Contour| o.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max);
            let all = vent.openings.iter();
            assert!(all.clone().all(|o| (reach(o) - front).abs() < 1e-6), "{air} {name}: one stops short");
            // In (z, x), as the latch's cuts are.
            let openings: Vec<Contour> = all.map(|o| o.iter().map(|&[s, z]| [z, on(vent, s).x]).collect()).collect();
            let (x0, x1) = span(on(vent, a[0]).x, on(vent, b[0]).x);
            if top {
                let ends = [x0 - lo[0] - (COLUMN - RAIL / 2.0), hi[0] - (COLUMN - RAIL / 2.0) - x1];
                assert!(ends.iter().all(|e| (0.0..1.0).contains(e)), "{air} {name}: {ends:?} short of the sides");
            } else if air > 0.0 {
                let floor = |s: f64| (on(vent, s).y - m.shift.y - lo[1]).abs() <= STRAIGHT;
                let (s0, s1) = (a[0] - ROUND, b[0] + ROUND);
                assert!(floor(s0) && floor(s1) && !floor(s0 - 1.0) && !floor(s1 + 1.0), "{air} {name}");
            } else {
                let round = vent.corners[vent.corners.len() - 1].0;
                // Up the right side, then down the left, round to the floor's start.
                let mut sides: Vec<_> =
                    vents(&m, "side openings").map(|v| poly::bounds(&v.openings).unwrap()).collect();
                sides.sort_by(|p, q| p.0[0].total_cmp(&q.0[0]));
                let [(right, _), (_, left)] = sides[..] else { panic!("{name}: {sides:?}") };
                let gaps = [right[0] - b[0], a[0] + round - left[0]];
                assert!(gaps.iter().all(|g| (g - COLUMN).abs() < 1e-6), "{name}: {gaps:?}");
            }
            let wall = (b[0] - a[0]) * (front - fit.z_struts - RAIL);
            let bridge = |o: &Contour| {
                let top = o.iter().map(|q| q[0]).fold(f64::NEG_INFINITY, f64::max);
                let xs = o.iter().filter(|q| (q[0] - top).abs() < 1e-9).map(|q| q[1]);
                xs.clone().fold(f64::NEG_INFINITY, f64::max) - xs.fold(f64::INFINITY, f64::min)
            };
            assert!(openings.iter().all(|o| bridge(o) <= BRIDGE + 1e-6), "{air} {name}: a longer bridge");
            // Whatever slants leans `Build::overhang`, to the grid: their corners, and their steps out beside
            // the tongues.
            let edges = openings.iter().flat_map(|o| o.iter().zip(o.iter().cycle().skip(1)));
            let slants: Vec<[f64; 2]> = edges
                .map(|(a, b)| [(b[0] - a[0]).abs(), (b[1] - a[1]).abs()])
                .filter(|e| e[0].min(e[1]) > 0.05)
                .collect();
            let lean = p.build.lean();
            assert!(slants.iter().all(|[dz, dx]| (dz - dx * lean).abs() < 0.05), "{air} {name}: {slants:?}");
            assert!(slants.iter().filter(|[_, dx]| *dx > COLUMN).count() >= 2, "{air} {name}: no steps out");
            let share = poly::union_polygons(vent.openings.clone()).area() / wall;
            assert!(share > 0.6, "{air} {name}: {share} open");
            let near = poly::offset(&poly::union_polygons(openings), RAIL - EPS - 0.01);
            for (y, part) in latch.iter().filter(|(y, _)| (*y > m.shift.y + 15.0) == top) {
                let hits = poly::intersection(&near, part).area();
                assert!(hits < 1e-6, "{air} {name}: within a rail of the latch at y {y}");
            }
        }
    }
}

/// Round a device's rounded edges, or where a bevel meets a side, the walls turn, and a bridge that
/// turned with them would sag: the openings follow the walls round, but only bridge where a wall
/// runs straight. Everywhere else, followed along the wall, their tops lean down no further from
/// vertical than the overhang the user allows.
#[test]
fn the_openings_lean_no_further_than_the_overhang() {
    // Beveled underneath, like the UCG-Fiber, its top edges rounded.
    let mut outline = vec![[-85.0, 0.0], [85.0, 0.0], [100.0, 15.0]];
    outline.extend(poly::arc([88.0, 28.0], 12.0, 0.0, 90.0));
    outline.extend(poly::arc([-88.0, 28.0], 12.0, 90.0, 90.0));
    outline.push([-100.0, 15.0]);
    let device = crate::Device::from(extruded(outline));
    for overhang in [45.0, 60.0] {
        let mut p = Settings::default();
        p.build.overhang = overhang;
        let m = device.fit(p).unwrap().module(60.0);
        let lean = 1.0 / overhang.to_radians().tan();
        let mut round = 0;
        for vent in &m.vents {
            // The bridge's stretch of wall runs straight.
            let [b0, b1] = vent.bridge;
            let (p0, p1) = (on(vent, b0), on(vent, b1));
            let off = (0..=50)
                .map(|i| on(vent, b0 + (b1 - b0) * i as f64 / 50.0))
                .map(|q| (q - p0).perp_dot((p1 - p0).normalize()).abs());
            assert!(off.fold(0.0, f64::max) <= STRAIGHT + 1e-6, "{}: its bridge's wall bends", vent.name);
            for o in &vent.openings {
                round += o.iter().any(|q| q[0] < b0 - RAIL || q[0] > b1 + RAIL) as usize;
                // Counterclockwise, with the opening to their left: a top edge runs back along the wall.
                let ccw = o.area() > 0.0;
                for (a, b) in o.iter().zip(o.iter().cycle().skip(1)) {
                    let (ds, dv) = (b[0] - a[0], b[1] - a[1]);
                    if (ds < 0.0) != ccw || ds.abs() < 1e-9 {
                        continue;
                    }
                    let flat = dv.abs() / ds.abs() < lean - 1e-6;
                    let bridged = a[0].min(b[0]) >= b0 - 1e-6 && a[0].max(b[0]) <= b1 + 1e-6 && dv.abs() < 1e-9;
                    assert!(
                        !flat || bridged,
                        "{} at {overhang}°: from {a:?} to {b:?}, off the bridge {:?}",
                        vent.name,
                        vent.bridge
                    );
                }
            }
        }
        assert!(round >= 2, "at {overhang}°, {round} openings follow the walls round");
    }
}

/// Next to the tongues, what's left of a wall can be a hair wider or taller than a rail: still an opening, with
/// chamfers that fit.
#[test]
fn a_wall_just_wider_than_a_rail_opens() {
    for (u1, v1) in [(RAIL + 0.01, 50.0), (50.0, RAIL + 0.01)] {
        assert!(!openings([0.0, u1], [0.0, v1], [0.0, u1], v1, [0.0, u1], 1.0, [false; 2]).is_empty());
    }
}

/// A device's outline, 180 by 32, its corners rounded `r` or cut off as far.
fn cornered(r: f64, cut: bool) -> Contour {
    let mut outline = vec![[-90.0 + r, 0.0], [90.0 - r, 0.0]];
    for (center, from) in
        [([90.0 - r, r], 270.0), ([90.0 - r, 32.0 - r], 0.0), ([-90.0 + r, 32.0 - r], 90.0), ([-90.0 + r, r], 180.0)]
    {
        let arc = poly::arc(center, r, from, 90.0);
        outline.extend(if cut { vec![arc[0], arc[arc.len() - 1]] } else { arc });
    }
    outline
}

/// However a device's edges round or are cut off, each opening is cut in one closed piece round the wall's
/// corners: where two stretches' shares of it meet, they meet in the same points, inside the wall and out.
#[test]
fn the_openings_are_closed_round_any_corner() {
    let mut crossings = 0;
    let cases = [(2.0, false, 0.0, 55.0), (5.0, false, 3.0, 55.0), (8.0, false, 2.0, 60.0), (12.0, false, 3.0, 45.0)];
    for (r, cut, air, overhang) in cases.into_iter().chain([(10.0, true, 0.0, 55.0), (14.0, true, 3.0, 45.0)]) {
        let outline = cornered(r, cut);
        let mut p = Settings::default();
        (p.build.air, p.build.overhang) = (air, overhang);
        let m = crate::Device::from(extruded(outline)).fit(p).unwrap().module(80.0);
        for vent in &m.vents {
            let Solid::Union { children } = vent.cut(p.build.wall) else { panic!("a cut in one piece") };
            let mut ends = Vec::new();
            for (i, piece) in children.iter().enumerate() {
                let Solid::Loft { rings } = piece else { panic!("a share that is no loft") };
                assert_eq!(rings.len(), 2, "{r} {}", vent.name);
                ends.push((i, rings.clone()));
            }
            // To the last digit: a hair apart, the kernel takes them for two, and stretches what's between.
            let key = |v: &[f64; 3]| v.map(f64::to_bits);
            let mut shared = std::collections::HashMap::new();
            for (i, rings) in &ends {
                for v in rings.iter().flatten() {
                    shared.entry(key(v)).or_insert_with(std::collections::HashSet::new).insert(*i);
                }
            }
            // Where the openings run on round a corner, the shares either side have points in common, inside the
            // wall and out.
            let spans = vent.openings.iter().filter_map(poly::bounds);
            let spans: Vec<_> = spans.map(|(a, b)| (a[0] + 1e-6, b[0] - 1e-6)).collect();
            let crossed = vent.corners.iter().filter(|c| spans.iter().any(|(a, b)| c.0 > *a && c.0 < *b)).count();
            let joins = shared.values().filter(|of| of.len() > 1).count();
            assert!(joins >= 2 * crossed, "{r} {air} {}: {joins} points shared at {crossed} corners", vent.name);
            crossings += crossed;
        }
    }
    assert!(crossings > 0, "no opening runs round a corner");
}

/// An opening's ends are square to the wall where they are: round a curve they'd lean one way and another,
/// so they keep to a stretch, clear of its corners, where a cut square to one stretch meets the next's and the
/// kernel can't tell them apart.
#[test]
fn the_openings_end_where_the_wall_runs_straight() {
    for r in [5.0, 8.0, 12.0] {
        let m = crate::Device::from(extruded(cornered(r, false))).fit(Settings::default()).unwrap().module(80.0);
        assert!(!m.vents.is_empty());
        for vent in &m.vents {
            let straight = |u: f64| {
                let within = |w: &[(f64, P2)]| u >= w[0].0 + ROUND - 1e-6 && u <= w[1].0 - ROUND + 1e-6;
                vent.corners.windows(2).any(|w| w[1].0 - w[0].0 >= 2.0 * ROUND && within(w))
            };
            for o in &vent.openings {
                let (a, b) = poly::bounds(o).unwrap();
                assert!(straight(a[0]) && straight(b[0]), "{r} {}: an opening from {} to {}", vent.name, a[0], b[0]);
            }
        }
    }
}

/// A device's lower edges often curve in facets of a few millimeters, as the USW-Flex-2.5G-5's do: its side
/// openings run on down round them, to just above the ledges it rests on, rather than stopping where its side
/// stops running flat.
#[test]
fn the_side_openings_run_down_round_a_faceted_curve() {
    let curve = [[78.0, 0.0], [82.0, 0.8], [85.5, 2.6], [88.0, 5.2], [89.6, 8.5], [90.0, 12.0]];
    let mut outline: Contour = curve.iter().map(|q| [-q[0], q[1]]).rev().collect();
    outline.extend(curve);
    outline.extend([[90.0, 32.0], [-90.0, 32.0]]);
    let p = Settings::default();
    let m = crate::Device::from(extruded(outline)).fit(p).unwrap().module(80.0);
    let sides: Vec<&Vent> = m.vents.iter().filter(|v| v.name == "side openings").collect();
    assert_eq!(sides.len(), 2);
    for vent in sides {
        // Its flat side: the longest stretch that runs straight up.
        let flat = vent
            .corners
            .windows(2)
            .filter(|w| (w[0].1[0] - w[1].1[0]).abs() <= STRAIGHT)
            .max_by(|a, b| (a[1].0 - a[0].0).total_cmp(&(b[1].0 - b[0].0)))
            .map(|w| (w[0].0, w[1].0))
            .unwrap();
        let (lo, hi) = vent
            .openings
            .iter()
            .filter_map(poly::bounds)
            .fold((f64::MAX, f64::MIN), |(lo, hi), (a, b)| (lo.min(a[0]), hi.max(b[0])));
        assert!(lo < flat.0 - 5.0 || hi > flat.1 + 5.0, "{flat:?}: openings from {lo} to {hi}");
    }
}

/// Past the bridge an opening's top leans down at the overhang, all the way to its side: no
/// 45-degree chamfer meets the lean in a kink.
#[test]
fn past_the_bridge_the_tops_lean_without_a_kink() {
    let (v1, lean) = (60.0, 0.7);
    for (u1, bridge) in [(60.0, [0.0, 44.0]), (60.0, [0.0, 20.0]), (120.0, [30.0, 80.0]), (90.0, [0.0, 90.0])] {
        for o in openings([0.0, u1], [0.0, v1], [0.0, u1], v1, bridge, lean, [false; 2]) {
            for k in 0..o.len() {
                let (p, q) = (o[k], o[(k + 1) % o.len()]);
                let past = [p, q].iter().all(|e| e[0] < bridge[0] - 1e-6 || e[0] > bridge[1] + 1e-6);
                let high = p[1].min(q[1]) > v1 / 2.0;
                let slope = (q[1] - p[1]).abs() / (q[0] - p[0]).abs();
                assert!(!(past && high && (slope - 1.0).abs() < 1e-6), "{u1} {bridge:?}: {p:?} {q:?} in {o:?}");
            }
        }
    }
}

/// Where an opening doesn't reach out, the two points of its knee are one, though rounding can
/// leave them a hair apart: an edge that short means nothing, and only gives the kernel trouble.
#[test]
fn openings_have_no_points_a_hair_apart() {
    for i in 0..2000 {
        let (u0, u1) = (0.1 * i as f64, 40.0 + 0.37 * i as f64);
        for o in openings([u0, u1], [0.0, 50.0], [u0, u1], 20.0, [u0, u1], 1.0, [false; 2]) {
            let gap = |k: usize| (o[k][0] - o[(k + 1) % o.len()][0]).hypot(o[k][1] - o[(k + 1) % o.len()][1]);
            assert!((0..o.len()).all(|k| gap(k) >= poly::RESOLUTION), "{u0} {u1}: {o:?}");
        }
    }
}

/// An opening's cut runs square through its wall but within ROUND of a corner, where it leans to meet its
/// neighbor's along their mitre: its own ends stand square, however near a corner they are, round a device
/// chamfered or sloped.
#[test]
fn openings_end_square_to_their_wall() {
    let chamfered = [
        [-95.0, 0.0],
        [95.0, 0.0],
        [100.0, 5.0],
        [100.0, 25.0],
        [95.0, 30.0],
        [-95.0, 30.0],
        [-100.0, 25.0],
        [-100.0, 5.0],
    ];
    let sloped = [[-100.0, 0.0], [100.0, 0.0], [100.0, 22.0], [80.0, 30.0], [-80.0, 30.0], [-100.0, 22.0]];
    let p = Settings::default();
    for outline in [chamfered.to_vec(), sloped.to_vec()] {
        let m = crate::Device::from(extruded(outline)).fit(p).unwrap().module(60.0);
        for vent in &m.vents {
            let corners: Vec<DVec2> = vent.corners.iter().map(|c| DVec2::from(c.1)).collect();
            for piece in vent.cut(p.build.wall).labeled("cut").find("cut") {
                let Solid::Loft { rings } = piece else { panic!("{}: not a loft", vent.name) };
                for (inside, outside) in rings[0].iter().zip(&rings[1]) {
                    let (inside, outside) = (DVec3::from(*inside).truncate(), DVec3::from(*outside).truncate());
                    // Where it crosses the cavity's outline: each ring stands a millimeter clear of the wall.
                    let on = inside + (outside - inside) / (p.build.wall + 2.0);
                    let near_corner = corners.iter().any(|c| c.distance(on) < ROUND - 1e-6);
                    let square = corners.windows(2).any(|w| {
                        let d = (w[1] - w[0]).normalize();
                        let along = (on - w[0]).dot(d);
                        (on - w[0] - d * along).length() < 1e-4
                            && (-1e-4..=w[0].distance(w[1]) + 1e-4).contains(&along)
                            && (outside - inside).normalize().dot(d).abs() < 1e-6
                    });
                    assert!(near_corner || square, "{}: through {on} at a lean", vent.name);
                }
            }
        }
    }
}

/// Openings side by side in the top and bottom walls stand a COLUMN apart. Under each column in the floor stands a
/// rib, outside, as deep as the collar's bottom, from the cage's back to a collar's clearance short of the collar,
/// and with air under the device, a ridge RIDGE wide and half as tall on it, inside, from the cage's back to its
/// front, meeting the floor in fillets.
#[test]
fn the_columns_between_openings_are_wide_and_ridged() {
    for air in [0.0, 2.0, 3.0] {
        let mut p = Settings::default();
        p.build.air = air;
        let fit = crate::Device::boxed([300.0, 30.0, 100.0]).fit(p).unwrap();
        let m = fit.module(60.0);
        // Each ridge: its outline's bounds, from where to where along the cage, and how wide it is
        // a quarter of a fillet above the floor.
        let floor = poly::bounds(&fit.cavity).unwrap().0[1] + m.shift.y;
        let ridges: Vec<_> = m
            .cage
            .find("floor ridges")
            .into_iter()
            .map(|r| match r {
                Solid::Extrude { axis: Axis::Z, contours, lo, hi } => {
                    let (a, b) = poly::bounds(contours).unwrap();
                    let line = poly::rect(a[0], floor + ROUND / 4.0 - 0.01, b[0], floor + ROUND / 4.0 + 0.01);
                    ((a, b), *lo, *hi, poly::intersection(contours, &line).area() / 0.02)
                }
                _ => panic!("a ridge is a prism"),
            })
            .collect();
        let ribs: Vec<_> = m
            .cage
            .find("floor ribs")
            .into_iter()
            .map(|r| match r {
                Solid::Extrude { axis: Axis::Z, contours, lo, hi } => (poly::bounds(contours).unwrap(), *lo, *hi),
                _ => panic!("a rib is a prism"),
            })
            .collect();
        for name in ["top openings", "bottom openings"] {
            let vent = vents(&m, name).next().unwrap();
            let mut spans: Vec<(P2, P2)> = vent.openings.iter().map(|o| poly::bounds(o).unwrap()).collect();
            spans.sort_by(|p, q| p.0[0].total_cmp(&q.0[0]));
            assert!(spans.len() > 1, "{air} {name}: one opening");
            for w in spans.windows(2) {
                let [(_, hi), (next_lo, _)] = w else { unreachable!() };
                assert!((next_lo[0] - hi[0] - COLUMN).abs() < 1e-6, "{air} {name}: {w:?}");
                if name == "top openings" {
                    continue;
                }
                let mid = on(vent, (hi[0] + next_lo[0]) / 2.0).x;
                let reach = RIDGE / 2.0 + ROUND;
                let rib = ribs.iter().find(|((a, b), ..)| a[0] < mid && b[0] > mid);
                let Some(((a, b), z0, z1)) = rib else { panic!("{air}: no rib under {mid}") };
                let collar = poly::intersection(&m.outside, &poly::rect(mid - reach, -60.0, mid + reach, 60.0));
                let (low, near) = (poly::bounds(&collar).unwrap().0[1], |x: f64, y: f64| (x - y).abs() < 1e-6);
                let centered = (a[0] + b[0] - 2.0 * mid).abs() < 0.01;
                assert!(near(b[0] - a[0], 2.0 * reach) && centered, "{air}: {a:?} {b:?} round {mid}");
                assert!(near(a[1], low) && near(b[1], floor - p.build.wall + EPS), "{air}: {a:?} {b:?} to {low}");
                assert!(*z0 == fit.z_back && *z1 == p.build.z_collar() - p.fit.collar, "{air}: {z0} {z1}");
                if air == 0.0 {
                    continue;
                }
                let ridge = ridges.iter().find(|((a, b), ..)| a[0] < mid && b[0] > mid);
                let Some(((a, b), z0, z1, foot)) = ridge else { panic!("{air}: no ridge at {mid}") };
                let fillet = ROUND - (ROUND * ROUND - (0.75 * ROUND).powi(2)).sqrt();
                assert!((foot - RIDGE - 2.0 * fillet).abs() < 0.2, "{air}: {foot} wide at its foot");
                assert!((b[1] - floor - air / 2.0).abs() < 1e-6 && a[1] < floor, "{air}: {a:?} {b:?}");
                assert!(
                    (b[0] - a[0] - RIDGE - 2.0 * ROUND).abs() < 1e-6 && (a[0] + b[0] - 2.0 * mid).abs() < 0.01,
                    "{air}: {a:?} {b:?} round {mid}"
                );
                assert!(*z0 == fit.z_back && *z1 == -p.build.plate, "{air}: {z0} {z1}");
            }
            if name == "bottom openings" {
                assert_eq!(ridges.len(), if air > 0.0 { spans.len() - 1 } else { 0 }, "{air}");
                assert_eq!(ribs.len(), spans.len() - 1, "{air}");
            }
        }
    }
}

/// A device whose bottom corners are bevelled, one a hair more than the other, as a scanned one's are: its two sides'
/// openings mirror each other, each bridging over the side itself, however long the bevel below it.
#[test]
fn the_side_openings_mirror_each_other() {
    let mut p = Settings::default();
    p.build.air = 0.0;
    let face = vec![[-36.2, 0.0], [35.5, 0.0], [50.0, 14.5], [50.0, 34.0], [-50.0, 34.0], [-50.0, 13.8]];
    let m = crate::Device::from(extruded(face)).fit(p).unwrap().module(43.65);
    let sides: Vec<&Vent> = vents(&m, "side openings").collect();
    assert_eq!(sides.len(), 2);
    for vent in sides {
        let i = vent.corners.iter().rposition(|c| c.0 <= vent.bridge[0]).unwrap();
        let [a, b] = [vent.corners[i].1, vent.corners[i + 1].1];
        assert!((b[1] - a[1]).abs() > 10.0 * (b[0] - a[0]).abs(), "bridges from {a:?} to {b:?}");
    }
}
