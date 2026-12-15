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

/// Behind a blank faceplate a device sits its room in front behind the plate, which has no opening, against two
/// posts on it: on the device's centerline, a quarter of its width in from each end, two fins crossed, a wall thick,
/// POST long where they meet the device and leaning out to the plate. With no room, the plate itself holds it, and
/// there are none. The cage's side openings run on to the collar, for its cables.
#[test]
fn a_device_behind_a_blank_faceplate() {
    let (p, room) = (Project::default(), 30.0);
    let device = crate::Device::boxed([150.0, 30.0, 100.0]);
    let fit = device.fit(&p, Some([room, 0.0, 0.0, 0.0])).unwrap();
    let m = fit.module(60.0);
    let (t, wall) = (p.build.plate, p.build.wall);
    assert_eq!(fit.front, Front::Blank);
    assert!((fit.recess - (t + room)).abs() < 1e-9 && fit.shoulders.is_empty(), "{}", fit.recess);
    assert!(m.nest.find("nest").is_empty());
    let (face, mid) = (-fit.recess, 15.0 + m.shift.y);
    let fins = m.holds.prisms("post");
    assert_eq!(fins.len(), 4);
    for (lo, hi, profile) in fins {
        assert!((hi - lo - wall).abs() < 1e-9, "a fin {} thick", hi - lo);
        // In (z, along it): across, through the centerline, or upright, through a quarter of the width.
        let across = ((lo + hi) / 2.0 - mid).abs() < 1e-9;
        assert!(across || ((lo + hi) / 2.0).abs() == 37.5, "a fin at {}", (lo + hi) / 2.0);
        let fin: Contour = profile[0].iter().map(|&[u, v]| if across { [u, v] } else { [v, u] }).collect();
        let (a, b) = poly::bounds(&vec![vec![fin.clone()]]).unwrap();
        let at = if !across {
            mid
        } else if a[1] < 0.0 {
            -37.5
        } else {
            37.5
        };
        assert!((a[0] - face).abs() < 1e-9 && b[0] == -t + EPS, "from {} to {}", a[0], b[0]);
        // POST longer each way at the plate's back, and leaning on into the plate.
        let foot = POST / 2.0 + POST * (room + EPS) / room;
        assert!((a[1] - at + foot).abs() < 1e-9 && (b[1] - at - foot).abs() < 1e-9, "{a:?} {b:?}");
        let tip: Vec<f64> = fin.iter().filter(|q| q[0] == a[0]).map(|q| (q[1] - at).abs()).collect();
        assert!(tip.len() == 2 && tip.iter().all(|u| (u - POST / 2.0).abs() < 1e-9), "{tip:?}");
    }
    assert_eq!(m.posts, room);
    // A device too small for them has none.
    let small = crate::Device::boxed([8.0, 30.0, 100.0]).fit(&p, Some([room, 0.0, 0.0, 0.0])).unwrap().module(60.0);
    assert!(small.holds.prisms("post").is_empty() && small.posts == 0.0);
    let against = device.fit(&p, Some([0.0; 4])).unwrap();
    assert!(against.recess == t && against.module(60.0).holds.prisms("post").is_empty());
    assert!(device.fit(&p, None).unwrap().module(60.0).holds.prisms("post").is_empty());
    let open: Vec<[f64; 2]> = vents(&m, "side openings").flat_map(|v| v.openings.iter()).map(along).collect();
    let collar = p.build.z_collar();
    assert!(!open.is_empty() && open.iter().all(|[lo, hi]| *lo < face && *hi == collar), "no way out: {open:?}");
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

/// From where along the cage an unrolled opening runs, and to where.
pub(crate) fn along(o: &Contour) -> [f64; 2] {
    o.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], q| [lo.min(q[1]), hi.max(q[1])])
}

/// A power supply with cables at its ends and none at its front sits against its blank faceplate, with nothing to
/// hold it there but the plate. Its cage is wider by the room each end has, lower than the device there, at floor and
/// ceiling: steps the device stands between, a cable's way between them. The struts stay behind the device, the
/// rooms' backs open, and the latch where it is without the rooms. With room in front, posts on the plate hold it
/// instead of the plate itself; with room behind, the cage is that much deeper, and shoulders hold it instead of the
/// struts.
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
    assert!(both.recess == t + 30.0 && both.bounds() == fit.bounds() && both.reach() == fit.reach());
    // With room behind, the struts are that much further back, and where they were, a shoulder at each end of the
    // device's floor and ceiling reaches SHOULDER into it, leaning out to that from behind at 45 degrees, then LAND
    // flat. Each runs from half into the side wall to short of the openings; beside room for cables, where there's no
    // wall, it stands free a rail's half in from the device's end, rounded.
    let deep = supply.fit(&p, Some([0.0, 20.0, 0.0, 40.0])).unwrap();
    assert!((fit.z_struts - deep.z_struts - 20.0).abs() < 1e-9 && deep.z_rest == fit.z_struts);
    let rests = |z: f64, h: f64| vec![(z - LAND - h, 0.0), (z - LAND, h), (z, h)];
    for (shape, _, s, tips) in &deep.shoulders {
        let (a, b) = poly::bounds(&vec![vec![shape.clone()]]).unwrap();
        let into = if *s > 0.0 { b[1] } else { 30.0 - a[1] };
        let (inner, outer) = if a[0] < 0.0 { (b[0], -a[0]) } else { (-a[0], b[0]) };
        let reach = if a[0] < 0.0 { end + wall / 2.0 } else { end - RAIL / 2.0 + ROUND };
        assert!((into - SHOULDER + c).abs() < FAIR + 0.01, "{into} into it");
        assert!((outer - reach).abs() < FAIR + 0.01 && inner.abs() > end - (COLUMN - RAIL / 2.0), "{a:?} {b:?}");
        assert_eq!(tips[..], rests(fit.z_struts, SHOULDER));
    }
    // In shallow room they're no taller than half its depth less LAND, so they start in front of the struts, and
    // lower than half a millimeter there are none.
    let shallow = |room: f64| supply.fit(&p, Some([0.0, room, 0.0, 0.0])).unwrap().shoulders.clone();
    assert!(shallow(4.0).iter().all(|(.., tips)| tips[..] == rests(fit.z_struts, 1.0)));
    assert!(shallow(4.0).len() == 4 && shallow(2.9).is_empty());
    // The side walls stay closed round them, as they do behind the device with no room there.
    let closed = |f: &DeviceFit| {
        let m = f.module(43.65);
        let v = vents(&m, "side openings").flat_map(|v| v.openings.iter().flatten().map(|q| q[1]));
        v.fold(f64::INFINITY, f64::min) - f.z_rest
    };
    assert!((closed(&deep) - closed(&fit)).abs() < 1e-6 && closed(&deep) > 0.0, "{}", closed(&deep));
    // The shoulders are part of the cage, at each end of its floor and ceiling, on the wall the openings leave there:
    // with air under the device, on its ledges, and without, on its floor.
    let mut flat = Project::default();
    flat.build.air = 0.0;
    for (p, fit) in [(&p, &deep), (&flat, &supply.fit(&flat, Some([30.0, 20.0, 40.0, 80.0])).unwrap())] {
        let m = fit.module(43.65);
        // In the cage each is its outline and what's cut over its slopes.
        assert!(fit.shoulders.len() == 4 && m.cage.find("device shoulders").len() == 8, "{:?}", fit.shoulders);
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

/// An outline `width` wide and `height` tall, flat on top and round below: half an ellipse `deep`, from its top
/// left corner round.
fn round_below(width: f64, height: f64, deep: f64) -> Contour {
    let under = (0..=48).map(|i| std::f64::consts::PI * i as f64 / 48.0).map(|t| [-t.cos(), 1.0 - t.sin()]);
    let under = under.map(|[x, y]| [x * width / 2.0, y * deep]);
    [vec![[-width / 2.0, height]], under.collect(), vec![[width / 2.0, height]]].concat()
}

/// A device that's round below has no flat stretch for the latch's bottom tongues: lying on the cage's floor, its
/// floor runs flat under it anyway, just as far as they need, and it latches. Beside that flat, where the floor
/// gives way to the device again, the side openings start: both sides have theirs, and the floor its own.
#[test]
fn a_round_underside_gets_a_flat_for_its_tongues() {
    let mut p = Project::default();
    p.build.air = 0.0;
    let fit = crate::Device::from(extruded(round_below(110.0, 34.0, 17.0))).fit(&p, None).unwrap();
    let m = fit.module(60.0);
    assert_eq!((&m.issue, m.latch), (&None, Some(p.build.wall)));
    let ((lo, _), (_, need)) = (fit.bounds(), latch::flats(&p.fit, &p.build));
    let floor = poly::bounds(&poly::intersection(&fit.cavity, &poly::rect(-500.0, lo[1] - 1.0, 500.0, lo[1] + 0.01)));
    let (a, b) = floor.map(|(a, b)| (a[0], b[0])).unwrap();
    assert!((b - a - need).abs() < 0.1 && (a + b).abs() < 0.1, "flat from {a} to {b}, for {need}");
    // No deeper than the device is round: nowhere below it.
    assert!((lo[1] + p.fit.cage).abs() < FAIR + 0.01, "the floor at {}", lo[1]);
    let count = |name| vents(&m, name).filter(|v| !v.openings.is_empty()).count();
    assert_eq!((count("bottom openings"), count("side openings"), count("top openings")), (1, 2, 1));
}

/// Without a flat floor to start from, an outline is unrolled from its lowest corner, so each side still has its
/// openings: a device round below that's too narrow for the latch, whose floor stays round.
#[test]
fn a_round_floor_has_openings_in_both_sides() {
    let mut p = Project::default();
    p.build.air = 0.0;
    let m = crate::Device::from(extruded(round_below(60.0, 40.0, 20.0))).fit(&p, None).unwrap().module(88.1);
    assert!(m.issue.is_some());
    let sides: Vec<&Vent> = vents(&m, "side openings").collect();
    let across = |v: &Vent| poly::bounds(&vec![v.openings.clone()]).map(|(a, b)| b[0] - a[0]).unwrap();
    let wide: Vec<f64> = sides.into_iter().map(across).collect();
    assert!(wide.len() == 2 && wide.iter().all(|w| *w > 2.0 * RAIL), "{wide:?}");
}

/// Under a device that's round below and narrows towards its back, the gussets in front of the struts stand on a
/// wall that falls away to one side: they follow it, their feet on it all the way, rather than hang over it.
#[test]
fn gussets_follow_a_round_wall() {
    let mut p = Project::default();
    p.build.air = 0.0;
    // Too narrow for the latch, so its floor stays round under its struts.
    let outline = round_below(60.0, 40.0, 20.0);
    let back: Contour = outline.iter().map(|[x, y]| [x * 0.8, 20.0 + (y - 20.0) * 0.8]).collect();
    let tris = mesh::loft(&[(0.0, outline.clone()), (-50.0, outline), (-60.0, back)]);
    let fit = crate::Device::from(tris).fit(&p, None).unwrap();
    let below: Vec<&Rise> = fit.gussets.iter().filter(|g| g.2 > 0.0).collect();
    assert_eq!(below.len(), 2);
    for (shape, ..) in below {
        let (a, b) = poly::bounds(&vec![vec![shape.clone()]]).unwrap();
        let lowest =
            |s: &[Contour], x: f64| poly::crossings(s, 1, x).into_iter().map(|(y, _)| y).fold(f64::MAX, f64::min);
        for x in (1..10).map(|i| a[0] + (b[0] - a[0]) * i as f64 / 10.0) {
            let (foot, wall) = (lowest(std::slice::from_ref(shape), x), lowest(&fit.cavity.concat(), x));
            assert!(foot < wall, "at {x} it ends {} over the wall", foot - wall);
        }
    }
}

/// The flat is only for a latch that has none: over air the ledges hold a device that's round below, so its floor
/// stays round on them; and a top that's flat for as far as short nubs need keeps its corners, and gets those.
#[test]
fn a_wall_the_latch_can_do_with_stays_as_it_is() {
    let mut p = Project::default();
    p.build.air = 3.0;
    let fit = crate::Device::from(extruded(round_below(86.0, 34.0, 17.0))).fit(&p, None).unwrap();
    let lowest =
        |x: f64| poly::crossings(&fit.cavity.concat(), 1, x).into_iter().map(|(y, _)| y).fold(f64::MAX, f64::min);
    let ledge = LEDGE / 2.0 - 43.0;
    assert!(lowest(ledge) > 5.0 && lowest(-ledge) > 5.0, "no ledges: {} {}", lowest(ledge), lowest(-ledge));

    p.build.air = 0.0;
    let chamfered = vec![[-50.0, 0.0], [50.0, 0.0], [50.0, 19.0], [39.0, 30.0], [-39.0, 30.0], [-50.0, 19.0]];
    let fit = crate::Device::from(extruded(chamfered)).fit(&p, None).unwrap();
    let (_, hi) = fit.bounds();
    let top = poly::bounds(&poly::intersection(&fit.cavity, &poly::rect(-500.0, hi[1] - 0.01, 500.0, hi[1] + 1.0)));
    let (wide, latch) = (top.map(|(a, b)| b[0] - a[0]).unwrap(), fit.module(88.1).latch.unwrap());
    assert!(wide < 80.0 && latch < p.build.wall, "a top {wide} wide, nubs {latch} deep");
}

/// Shoulders behind a device that's round below stay within its cage, whose side walls lean in over them.
#[test]
fn shoulders_stay_within_a_round_cage() {
    let mut p = Project::default();
    p.build.air = 0.0;
    let device = crate::Device::from(extruded(round_below(110.0, 34.0, 17.0)));
    let fit = device.fit(&p, Some([0.0, 30.0, 0.0, 0.0])).unwrap();
    assert_eq!(fit.shoulders.len(), 4);
    for (shape, ..) in &fit.shoulders {
        let outside = poly::difference(&vec![vec![shape.clone()]], &fit.outer).area();
        assert!(outside < 0.01, "{outside} mm2 of it outside the cage");
    }
}

/// A gusset beside a ledge, where the cage's outside steps up, stays within it.
#[test]
fn gussets_stay_within_the_cage_beside_a_ledge() {
    let mut p = Project::default();
    p.build.air = 6.0;
    let fit = crate::Device::boxed([150.0, 30.0, 100.0]).fit(&p, None).unwrap();
    assert_eq!(fit.gussets.len(), 4);
    for (shape, ..) in &fit.gussets {
        let outside = poly::difference(&vec![vec![shape.clone()]], &fit.outer).area();
        assert!(outside < 0.01, "{outside} mm2 of it outside the cage");
    }
}

/// A strut on a ledge has no room for a gusset, however near the air beside it is: that's not under it. And one on
/// a ledge's chamfer has a plain one, from the chamfer under it: only a device that slopes makes it follow the wall.
#[test]
fn a_strut_on_a_ledge_has_no_gusset() {
    let p = Project::default();
    let fit = crate::Device::boxed([44.0, 30.0, 100.0]).fit(&p, None).unwrap();
    assert!(fit.gussets.is_empty(), "{:?}", fit.gussets);
    let fit = crate::Device::boxed([54.0, 30.0, 100.0]).fit(&p, None).unwrap();
    let ((lo, _), faces) = (fit.bounds(), fit.gussets.iter().map(|g| g.1));
    let over: Vec<f64> = faces.map(|face| face - lo[1]).collect();
    assert!(over.len() == 2 && over.iter().all(|d| *d > STRAIGHT), "{over:?}");
}

/// A top that falls just STRAIGHT across its width is level still: its cage has all its openings, whichever end is
/// the high one, and with room beside it too. And none of them is a pinhole, as the roof left beyond the bridge.
#[test]
fn a_top_a_hair_off_level_keeps_its_openings() {
    let mut p = Project::default();
    p.build.air = 0.0;
    for (left, right) in [(34.0, 34.0 + STRAIGHT), (34.0 + STRAIGHT, 34.0)] {
        let device = crate::Device::from(extruded(vec![[-55.0, 0.0], [55.0, 0.0], [55.0, right], [-55.0, left]]));
        for room in [None, Some([0.0, 0.0, 20.0, 0.0]), Some([0.0, 0.0, 0.0, 20.0])] {
            let m = device.fit(&p, room).unwrap().module(88.1);
            let count = |name| vents(&m, name).filter(|v| !v.openings.is_empty()).count();
            let counts = (count("bottom openings"), count("side openings"), count("top openings"));
            assert_eq!(counts, (1, 2, 1), "{left} {right} {room:?}");
        }
    }
    let device = crate::Device::from(extruded(poly::rounded_rect(-50.0, 0.0, 50.0, 30.0, 5.0)));
    let m = device.fit(&p, Some([0.0, 24.0, 30.0, 0.0])).unwrap().module(88.1);
    for o in m.vents.iter().flat_map(|v| &v.openings) {
        let (a, b) = poly::bounds(&vec![vec![o.clone()]]).unwrap();
        assert!((b[0] - a[0]).min(b[1] - a[1]) >= RAIL, "a pinhole from {a:?} to {b:?}");
    }
}
