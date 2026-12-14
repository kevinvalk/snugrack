use super::latch::Tongues;
use super::*;
use crate::mesh;

/// The tongues of a fit whose nubs reach through them.
pub(crate) fn full(fit: &DeviceFit) -> Tongues {
    fit.latch.tongues(fit.build.wall, &fit.fit, &fit.build)
}

/// A device 60 deep with this convex outline, front to back.
pub(crate) fn extruded(outline: Contour) -> Vec<Tri> {
    mesh::loft(&[(0.0, outline.clone()), (-60.0, outline)])
}

/// A device whose bottom edges are chamfered, as most are rounded: with air under it, something
/// must still be right under its flat underside to rest on.
#[test]
fn a_device_with_rounded_edges_rests_on_something() {
    let tris = extruded(vec![[-45.0, 0.0], [45.0, 0.0], [50.0, 5.0], [50.0, 20.0], [-50.0, 20.0], [-50.0, 5.0]]);
    let p = Project::default();
    let fit = crate::Device::from(tris).fit(&p, None).unwrap();
    // Just under the underside, past its clearance: somewhere there must be material.
    let below = (-45..=45).map(|x| x as f64).filter(|&x| {
        let probe = poly::rect(x - 0.05, -p.fit.cage - 0.3, x + 0.05, -p.fit.cage - 0.2);
        poly::difference(&probe, &fit.cavity).area() > 1e-4
    });
    assert!(below.count() > 0, "nothing under the device");
}

/// Round a device with rounded corners, the cage's outside and the collar around it bend one way
/// only: no step a printer would have to stop at.
#[test]
fn the_cage_and_collar_are_smooth_round_a_rounded_device() {
    let tris = extruded(poly::rounded_rect(-50.0, 0.0, 50.0, 40.0, 10.0));
    let mut p = Project::default();
    p.build.air = 0.0;
    let fit = crate::Device::from(tris).fit(&p, None).unwrap();
    let collar = poly::offset(&fit.outer, p.fit.collar + p.build.wall);
    for (name, s) in [("cage", &fit.outer), ("collar", &collar)] {
        let ring = &s[0][0];
        let turns = (0..ring.len()).map(|i| {
            let [a, b, c] = [0, 1, 2].map(|k| ring[(i + k) % ring.len()]);
            (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
        });
        assert!(turns.clone().all(|t| t > -1e-6), "the {name} steps in: {ring:?}");
    }
}

/// What stands out of a wall is round in the layer plane, but where it reaches into the wall.
#[test]
fn a_bump_is_round() {
    for (s, fillet) in [(1.0, ROUND), (-1.0, FILLET)] {
        let bump = bump(0.0, 6.0, 0.0, s, 2.0, [(ROUND, fillet); 2]);
        let sharp = poly::sharp_corners(std::slice::from_ref(&bump));
        assert!(sharp.iter().all(|q| s * q[1] < 0.0), "{sharp:?}");
    }
}

/// Where the pads stand out of the cage, the collar's inside follows them in fillets, and is
/// round all along but where it follows their square ends in the slits, and the tab.
#[test]
fn the_collar_is_round_inside_and_out() {
    let p = Project::default();
    let fit = crate::Device::boxed([150.0, 30.0, 100.0]).fit(&p, None).unwrap();
    let m = fit.module(60.0);
    assert!(!m.cage.find("latch pad").is_empty());
    let ends: Vec<f64> = full(&fit).at.iter().flatten().map(|&(.., stop)| stop).collect();
    let ring = [m.hollow.profiles("collar"), m.outside.concat()].concat();
    let sharp = poly::sharp_corners(&ring);
    assert!(sharp.iter().all(|q| ends.iter().any(|e| (q[0] - e).abs() < 0.5)), "{sharp:?}, pads end at {ends:?}");
}

/// Each part says what made it, where it's out of sight once it's together, in front of the openings and clear of
/// the latch: the cage on its floor, between the bottom tongues and its ridges; the faceplate inside its collar's
/// bottom. Both in the same figures, TEXT tall where there's room, sunk SINK into the face, and reading from behind
/// as the cage goes in, the front up: seen from above, x runs to the left. Where there's less room, they're
/// smaller, and where they'd be smaller than MIN_TEXT, they say nothing.
#[test]
fn each_part_says_what_made_it() {
    let mut p = Project::default();
    (p.fit.cage, p.fit.nest) = (0.25, 0.4);
    let (t, z_collar) = (p.build.plate, -p.build.plate - p.build.collar_depth);
    let layouts = |a: &str, b: &str| {
        [vec![VERSION.to_string(), format!("{a} {b}")], vec![VERSION.to_string(), a.to_string(), b.to_string()]]
    };
    let cage_says = layouts("cage 0.25", "collar 0.2");
    let plate_says = layouts("nest 0.4", "collar 0.2");
    // At 220 mm, a floor ridge stands in the middle.
    for (width, said) in [(150.0, true), (220.0, true), (105.0, false)] {
        let fit = crate::Device::boxed([width, 30.0, 100.0]).fit(&p, None).unwrap();
        let m = fit.module(60.0);
        let floor = poly::bounds(&fit.cavity).unwrap().0[1] + m.shift.y;
        let collar = poly::bounds(&vec![m.hollow.profiles("collar")]).unwrap().0[1];
        // What the cage's label stands clear of, across: its floor's ridges, and its bottom tongues, in (z, x).
        let bounds = |r: &Contour| poly::bounds(&vec![vec![r.clone()]]).unwrap();
        let mut ridges: Vec<(P2, P2)> = m.cage.profiles("floor ridges").iter().map(bounds).collect();
        let below = m.cage.prisms("tongue cut").into_iter().filter(|(_, hi, _)| *hi < m.shift.y);
        ridges.extend(below.flat_map(|(.., c)| c.iter().map(bounds).map(|(lo, hi)| ([lo[1], lo[0]], [hi[1], hi[0]]))));
        for (what, solid, lines, face, (z0, z1)) in [
            ("cage", &m.cage, &cage_says, floor, (z_collar - BAND, -t)),
            ("faceplate", &m.hollow, &plate_says, collar, (z_collar, -t)),
        ] {
            let labels = solid.prisms("label");
            if !said {
                assert!(labels.is_empty(), "{width}: the {what} says something");
                continue;
            }
            // Cut along y: its outlines are (z, x).
            let [(y0, y1, text)] = labels[..] else { panic!("{width}: {} {what} labels", labels.len()) };
            assert!((y0 - (face - SINK)).abs() < 1e-6 && y1 > face, "{width}: {what} from {y0} to {y1} into {face}");
            let text: Shapes = text.iter().map(|c| vec![c.iter().map(|q| [q[1], q[0]]).collect()]).collect();
            let (lo, hi) = poly::bounds(&text).unwrap();
            assert!(lo[1] >= z0 + 1.0 - 1e-6 && hi[1] <= z1 - 1.0 + 1e-6, "{width}: {what} z {lo:?} {hi:?}");
            for (a, b) in ridges.iter().filter(|_| what == "cage") {
                assert!(
                    hi[0] < a[0] || lo[0] > b[0],
                    "{width}: the {what} over a ridge or tongue from {} to {}",
                    a[0],
                    b[0]
                );
            }
            // As the text is on one of its layouts, seen from above from behind: x mirrored, the front up. Its
            // size from how tall it is, which but for the strokes grows with it: full size where there's room.
            let tall = |s: &Shapes| poly::bounds(s).map_or(0.0, |(lo, hi)| hi[1] - lo[1]);
            let (off, size) = lines
                .iter()
                .map(|lines| {
                    let full = tall(&poly::text(lines, TEXT, STROKE));
                    let size = TEXT * (hi[1] - lo[1] - STROKE) / (full - STROKE);
                    let says = poly::text(lines, size, STROKE);
                    let (slo, shi) = poly::bounds(&says).unwrap();
                    let at = |p: &P2| [lo[0] + shi[0] - p[0], lo[1] + p[1] - slo[1]];
                    let says: Shapes =
                        says.iter().map(|s| s.iter().map(|c| c.iter().map(at).collect()).collect()).collect();
                    (poly::difference(&says, &text).area() + poly::difference(&text, &says).area(), size)
                })
                .fold((f64::INFINITY, 0.0), |a, b| if b.0 < a.0 { b } else { a });
            assert!(off < 1e-3, "{width}: the {what}'s text is {off} mm² off");
            assert!(width != 150.0 || (size - TEXT).abs() < 1e-6, "{width}: the {what}'s text {size} mm tall");
        }
    }
    // A collar no deeper than a label's margins says nothing, and still builds.
    p.build.collar_depth = 2.0;
    let m = crate::Device::boxed([150.0, 30.0, 100.0]).fit(&p, None).unwrap().module(60.0);
    assert!(m.hollow.prisms("label").is_empty(), "a label in a 2 mm collar");
}

/// Behind a blank faceplate a device sits its room past the collar and the band the collar grips, and the plate has
/// no opening. Ridges in the cage's floor and ceiling, near each end of the device and low enough to push it in over,
/// start at its face, and the cage's openings span the room in front of it, which its front cables bend out through.
#[test]
fn a_device_behind_a_blank_faceplate() {
    let (p, room) = (Project::default(), 30.0);
    let fit = crate::Device::boxed([150.0, 30.0, 100.0]).fit(&p, Some([room, 0.0, 0.0, 0.0])).unwrap();
    let m = fit.module(60.0);
    let (t, band) = (p.build.plate, p.build.collar_depth + BAND);
    assert_eq!(fit.front, Front::Blank);
    assert!((fit.recess - (t + band + room)).abs() < 1e-9, "{}", fit.recess);
    assert!(m.nest.find("nest").is_empty());
    let (face, c) = (-fit.recess, p.fit.cage);
    assert_eq!(fit.shoulders.len(), 4);
    for (shape, wall, s, tips) in &fit.shoulders {
        let (a, b) = poly::bounds(&vec![vec![shape.clone()]]).unwrap();
        // How far it reaches into the device, which lies from 0 to 30: the cavity is its clearance and FAIR roomier.
        let into = if *s > 0.0 { b[1] } else { 30.0 - a[1] };
        assert!(
            (into - SNAP).abs() < FAIR + 0.01 && (wall - if *s > 0.0 { -c } else { 30.0 + c }).abs() < FAIR + 0.01,
            "{into}"
        );
        assert!(a[0].abs().min(b[0].abs()) > 75.0 - COLUMN && a[0].abs().max(b[0].abs()) < 75.0, "{a:?} {b:?}");
        let [(z0, h0), (z1, h1), (z2, h2)] = tips[..] else { panic!("{tips:?}") };
        assert!((z0 - face).abs() < 1e-3 && h0 == 0.0 && h2 == 0.0 && h1 == c + SNAP, "{tips:?}");
        // Leaning 45 degrees both ways: up to it as the cage prints, and for the device to ride in over.
        assert!((z1 - z0 - h1).abs() < 1e-9 && (z2 - z1 - h1).abs() < 1e-9 && z2 < -t - band, "{tips:?}");
    }
    let open = vents(&m, "side openings").flat_map(|v| v.openings.iter());
    let spans =
        open.map(|o| o.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q[1]), hi.max(q[1]))));
    let front = -t - band;
    assert!(spans.into_iter().any(|(lo, hi)| lo < face && hi > front - 1.0), "no way out in front of the device");
}

/// Under a box, the gussets are as tall as the air and what the cavity is faired by, up to the rail along the
/// back.
#[test]
fn gussets_grow_with_the_air() {
    let device = crate::Device::boxed([150.0, 30.0, 100.0]);
    for air in [1.0, 3.0, 6.0, 9.0] {
        let mut p = Project::default();
        p.build.air = air;
        let fit = device.fit(&p, None).unwrap();
        let below: Vec<f64> = fit.gussets.iter().filter(|g| g.2 > 0.0).map(|g| g.3[0].1).collect();
        let n = fit.struts.len();
        let tall = (air + FAIR).min(RAIL);
        assert!(below.len() == n && below.iter().all(|h| (h - tall).abs() < 1e-6), "{air}: {below:?}");
    }
}

/// Air under the device makes its cage that much taller; the device rests on ledges instead.
#[test]
fn air_under_the_device_raises_the_cage() {
    let device = crate::Device::boxed([150.0, 30.0, 100.0]);
    let mut p = Project::default();
    let (tall, air) = (device.fit(&p, None).unwrap().height(), p.build.air);
    p.build.air = 0.0;
    assert!((tall - device.fit(&p, None).unwrap().height() - air).abs() < 0.05, "{tall}");
}

/// A flat back has nothing standing out behind it: an even number of struts, none in the middle, as near SPACING
/// apart as the width allows, each floor to ceiling, meeting both in fillets FILLET big.
#[test]
fn a_flat_back_gets_evenly_spaced_struts_in_fillets() {
    let widths = [(60.0, 2), (110.0, 2), (140.0, 2), (150.0, 4), (215.0, 4), (230.0, 4), (310.0, 6)];
    for ((width, n), air) in widths.into_iter().flat_map(|w| [0.0, 2.0, 3.0].map(|a| (w, a))) {
        let mut p = Project::default();
        p.build.air = air;
        let fit = crate::Device::boxed([width, 30.0, 100.0]).fit(&p, None).unwrap();
        assert_eq!(fit.struts.len(), n, "{width}");
        // Evenly, in the middle of equal shares of the width. On a narrow device a strut's fillets
        // also fill the cavity's corners nearby, so we measure each across a line through it: the
        // pieces of the strut there, and how wide the one round `mid` is.
        let (lo, hi) = poly::bounds(&fit.cavity).unwrap();
        let line = |strut: &Shapes, y: f64| poly::intersection(strut, &poly::rect(lo[0], y - 0.01, hi[0], y + 0.01));
        let wide = |strut: &Shapes, y: f64, mid: f64| {
            let pieces = line(strut, y).into_iter().map(|p| vec![p]);
            let round = pieces.filter(|p| poly::bounds(p).is_some_and(|(a, b)| a[0] < mid && b[0] > mid));
            round.map(|p| p.area()).sum::<f64>() / 0.02
        };
        let middle = |strut: &Shapes| {
            let (a, b) = poly::bounds(&line(strut, (lo[1] + hi[1]) / 2.0)).unwrap();
            (a[0] + b[0]) / 2.0
        };
        let mut mids: Vec<f64> = fit.struts.iter().map(|s| middle(&vec![s.clone()])).collect();
        mids.sort_by(f64::total_cmp);
        let share = (hi[0] - lo[0]) / n as f64;
        assert!(
            mids.iter().enumerate().all(|(i, m)| (m - lo[0] - (i as f64 + 0.5) * share).abs() < 0.01),
            "{width}: {mids:?}"
        );
        for strut in fit.struts.iter().map(|s| vec![s.clone()]) {
            // From the walls where the strut stands: fairing leaves them a few hundredths off level.
            let mid = middle(&strut);
            // With air, the outermost run into the ledges' chamfers along the floor instead.
            let outer = air > 0.0 && [mids[0], mids[n - 1]].iter().any(|m| (m - mid).abs() < 0.01);
            let walls = poly::crossings(&fit.cavity.concat(), 1, mid);
            let [floor, ceiling] = [f64::min, f64::max].map(|m| walls.iter().map(|w| w.0).reduce(m).unwrap());
            for h in [0.5, FILLET / 2.0, FILLET, (ceiling - floor) / 2.0] {
                let fillet = if h < FILLET { FILLET - (FILLET * FILLET - (FILLET - h).powi(2)).sqrt() } else { 0.0 };
                for y in [floor + h, ceiling - h].into_iter().skip(outer as usize) {
                    let width = wide(&strut, y, mid);
                    assert!(
                        (width - STRUT - 2.0 * fillet).abs() < 0.1,
                        "{n} struts, {air}: {width} mm wide {h} mm from a wall"
                    );
                }
            }
        }
    }
}

/// However close a strut stands to a ledge's chamfer, it meets the walls round it smoothly: no
/// notch sharper than its fillets within their reach, where its fillet and the chamfer meet.
#[test]
fn the_struts_meet_the_walls_smoothly() {
    for (width, air) in [(212.8, 3.0), (150.0, 2.0), (110.0, 3.0), (230.0, 2.0)] {
        let mut p = Project::default();
        p.build.air = air;
        let fit = crate::Device::boxed([width, 30.0, 100.0]).fit(&p, None).unwrap();
        let (lo, hi) = poly::bounds(&fit.cavity).unwrap();
        let walls = poly::difference(&poly::rect(lo[0] - 10.0, lo[1] - 10.0, hi[0] + 10.0, hi[1] + 10.0), &fit.cavity);
        let solid = poly::union(&walls, &fit.struts);
        let notches = poly::difference(&poly::closed(&solid, 0.9 * FILLET), &solid);
        for strut in &fit.struts {
            let (a, b) = poly::bounds(&vec![strut.clone()]).unwrap();
            let mid = (a[0] + b[0]) / 2.0;
            let reach = poly::rect(mid - STRUT / 2.0 - 2.0 * FILLET, lo[1], mid + STRUT / 2.0 + 2.0 * FILLET, hi[1]);
            // Arcs, drawn in straight pieces, leave slivers of a few hundredths.
            let pieces = poly::intersection(&notches, &reach).into_iter().map(|n| n.area());
            let area = pieces.fold(0.0, f64::max);
            assert!(area < 0.1, "{width} {air}: a notch of {area} mm² by the strut at {mid}");
        }
    }
}

/// From the struts' fronts gussets run up the walls, at 45 degrees, as far as the device leaves
/// room and never nearer it than its clearance: under a box, as tall as the air under it, over it
/// none, as its back edges are square. Over a device whose back edges round over 6 mm, some. They
/// stay on the rail along the back.
#[test]
fn gussets_run_up_the_walls_where_the_device_leaves_room() {
    let round = |d: f64| 6.0 - (36.0 - (6.0 - d).powi(2)).sqrt();
    let mut rings = vec![(0.0, 75.0, 15.0)];
    rings.extend((0..=12).map(|i| 6.0 - i as f64 / 2.0).map(|e| (e - 60.0, 75.0 - round(e), 15.0 - round(e))));
    for (tris, top) in [(crate::Device::boxed([150.0, 30.0, 100.0]).tris, false), (lofted(&rings), true)] {
        let p = Project::default();
        let fit = crate::Device::from(tris.clone()).fit(&p, None).unwrap();
        let (below, above): (Vec<_>, Vec<_>) = fit.gussets.iter().partition(|g| g.2 > 0.0);
        let n = fit.struts.len();
        assert!(below.len() == n && below.iter().all(|g| g.3[0].1 >= p.build.air - 0.01), "{:?}", fit.gussets);
        assert!(fit.gussets.iter().all(|g| g.3[0].1 <= RAIL + 1e-9), "{:?}", fit.gussets);
        assert_eq!(above.len(), if top { n } else { 0 }, "{:?}", fit.gussets);
        let rear = -fit.size.z - fit.recess;
        for (shape, face, s, tips) in &fit.gussets {
            let h = tips[0].1;
            for u in (0..=(h / 0.05) as usize).map(|i| i as f64 * 0.05) {
                let base = face - s * EPS;
                let k = (h - u + EPS) / (h + EPS);
                let section = vec![vec![shape.iter().map(|q| [q[0], base + (q[1] - base) * k]).collect()]];
                let device = poly::offset(&poly::tidy(Sweep::rear(&tris).to(fit.z_struts + u - rear)), p.fit.cage);
                let hits = poly::intersection(&section, &device).area();
                assert!(hits < 1e-3, "{top}: {hits} mm² of a gusset {h} tall in the device {u} mm in");
            }
        }
    }
}

/// A module's openings named `name`.
pub(crate) fn vents<'a>(m: &'a Module, name: &'a str) -> impl Iterator<Item = &'a Vent> {
    m.vents.iter().filter(move |v| v.name == name)
}

/// A power supply with cables at its ends and none at its front sits against its blank faceplate, with nothing to
/// hold it there but the plate. Its cage is wider by the room each end has, lower than the device there, at floor and
/// ceiling: steps the device stands between, a cable's way between them. The struts stay behind the device, the
/// rooms' backs open, and the latch where it is without the rooms. With room in front, ridges hold it instead of the
/// plate; with room behind, the cage is that much deeper, and shoulders hold it instead of the struts.
#[test]
fn a_power_supply_has_room_for_its_cables() {
    let p = Project::default();
    let (c, wall, t) = (p.fit.cage, p.build.wall, p.build.plate);
    let supply = crate::Device::boxed([150.0, 30.0, 60.0]);
    let fit = supply.fit(&p, Some([0.0, 0.0, 40.0, 80.0])).unwrap();
    let m = fit.module(43.65);
    assert!(fit.front == Front::Blank && fit.recess == t && fit.shoulders.is_empty());
    assert!(m.nest.find("nest").is_empty() && m.issue.is_none(), "{:?}", m.issue);
    // The device's end, with its clearance, as the cage has it with no room there.
    let plain = supply.fit(&p, Some([0.0; 4])).unwrap();
    let ((lo, hi), end) = (fit.bounds(), plain.bounds().1[0]);
    assert!((lo[0] + end + 40.0).abs() < 1e-3 && (hi[0] - end - 80.0).abs() < 1e-3, "{lo:?} {hi:?}");
    let reach = fit.reach();
    assert!((reach[1] - reach[0] - 40.0).abs() < 1e-3 && reach[0] > end + 40.0 + wall, "{reach:?}");
    // Just over the device's ledges and just under its ceiling, clear of the steps' round noses.
    for (y0, y1) in [(-c + 0.1, -c + STEP - ROUND - 0.1), (30.0 + c - STEP + ROUND + 0.1, 30.0 + c - 0.1)] {
        let (a, b) = poly::bounds(&poly::intersection(&fit.cavity, &poly::rect(-500.0, y0, 500.0, y1))).unwrap();
        assert!((a[0] + end).abs() < 0.05 && (b[0] - end).abs() < 0.05, "at {y0}: from {} to {}", a[0], b[0]);
    }
    let (a, b) = poly::bounds(&fit.struts).unwrap();
    assert!(a[0] > -end && b[0] < end && end < 75.0 + c + 0.1, "struts from {} to {}", a[0], b[0]);
    let straight = |f: &DeviceFit| f.latch_room(wall, 40.0).1[0];
    assert!((straight(&fit) - straight(&plain)).abs() < 0.01, "{} for {}", straight(&fit), straight(&plain));
    // With room in front too, it's off the plate, the rooms beside it as they were.
    let both = supply.fit(&p, Some([30.0, 0.0, 40.0, 80.0])).unwrap();
    assert!(both.recess > t + 30.0 && both.bounds() == fit.bounds() && both.reach() == fit.reach());
    // With room behind, the struts are that much further back, and where they were, a shoulder at each end of the
    // device's floor and ceiling reaches a step into it, leaning out to that from behind at 45 degrees.
    let deep = supply.fit(&p, Some([0.0, 20.0, 40.0, 80.0])).unwrap();
    assert!((fit.z_struts - deep.z_struts - 20.0).abs() < 1e-9);
    for (shape, _, s, tips) in &deep.shoulders {
        let (a, b) = poly::bounds(&vec![vec![shape.clone()]]).unwrap();
        let into = if *s > 0.0 { b[1] } else { 30.0 - a[1] };
        assert!((into - STEP + c).abs() < FAIR + 0.01 && a[0] > -end && b[0] < end, "{into} into it, {a:?} {b:?}");
        assert_eq!(tips[..], [(fit.z_struts - STEP, 0.0), (fit.z_struts, STEP)]);
    }
    // In shallow room they're half as tall as it's deep, so they start in front of the struts, and in less than a
    // millimeter of it there are none.
    let shallow = |room: f64| supply.fit(&p, Some([0.0, room, 0.0, 0.0])).unwrap().shoulders.clone();
    assert!(shallow(2.0).iter().all(|(.., tips)| tips[..] == [(fit.z_struts - 1.0, 0.0), (fit.z_struts, 1.0)]));
    assert!(shallow(2.0).len() == 4 && shallow(0.9).is_empty());
    // Whatever keeps the device, in front or behind, is part of the cage, at each end of its floor and ceiling, on
    // the wall the openings leave there: with air under the device, on its ledges, and without, on its floor.
    let mut flat = Project::default();
    flat.build.air = 0.0;
    for (p, fit) in [(&p, &both), (&p, &deep), (&flat, &supply.fit(&flat, Some([30.0, 20.0, 40.0, 80.0])).unwrap())] {
        let m = fit.module(43.65);
        let n = if p.build.air > 0.0 { 4 } else { 8 };
        // In the cage each is its outline and what's cut over its slopes.
        assert!(fit.shoulders.len() == n && m.cage.find("device shoulders").len() == 2 * n, "{:?}", fit.shoulders);
        for (shape, _, s, _) in &fit.shoulders {
            let (a, b) = poly::bounds(&vec![vec![shape.clone()]]).unwrap();
            let name = if *s > 0.0 { "bottom openings" } else { "top openings" };
            let vents: Vec<_> = vents(&m, name).collect();
            assert!(!vents.is_empty(), "no {name}");
            for vent in vents {
                // Where across the cage a point that far along its outline is.
                let x = |u: f64| {
                    let [(u0, p), (u1, q)] = vent.corners.windows(2).find(|w| u <= w[1].0).unwrap()[..] else {
                        panic!()
                    };
                    p[0] + (q[0] - p[0]) * (u - u0) / (u1 - u0)
                };
                let mut open = vent.openings.iter().flatten().map(|q| x(q[0]));
                assert!(open.all(|x| x < a[0] - 0.5 || x > b[0] + 0.5), "{name} under a shoulder, air {}", p.build.air);
            }
        }
    }
    // Each room's walls are open, as is a side with no room: for the device's heat.
    let rooms = [
        [0.0, 0.0, 40.0, 80.0],
        [0.0, 0.0, 40.0, 40.0],
        [0.0, 0.0, 0.0, 40.0],
        [0.0, 20.0, 40.0, 0.0],
        [30.0, 0.0, 40.0, 40.0],
    ];
    for room in rooms {
        let m = supply.fit(&p, Some(room)).unwrap().module(43.65);
        assert_eq!(vents(&m, "side openings").count(), 2, "with room {room:?}");
    }
}

/// A device lofted through rectangles, each `(z, half its width, half its height)`, front first.
pub(crate) fn lofted(rings: &[(f64, f64, f64)]) -> Vec<Tri> {
    let rings: Vec<_> = rings.iter().map(|&(z, w, h)| (z, poly::rounded_rect(-w, -h, w, h, 0.0))).collect();
    mesh::loft(&rings)
}
