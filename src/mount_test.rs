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
    let p = Settings::default();
    let fit = crate::Device::from(tris).fit(p).unwrap();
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
    let mut p = Settings::default();
    p.build.air = 0.0;
    let fit = crate::Device::from(tris).fit(p).unwrap();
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
    let p = Settings::default();
    let fit = crate::Device::boxed([150.0, 30.0, 100.0]).fit(p).unwrap();
    let m = fit.module(60.0);
    assert!(!m.cage.find("latch pad").is_empty());
    let ends: Vec<f64> = full(&fit).at.iter().flatten().map(|&(.., stop)| stop).collect();
    let ring = [m.hollow.profiles("collar"), m.outside.concat()].concat();
    let sharp = poly::sharp_corners(&ring);
    assert!(sharp.iter().all(|q| ends.iter().any(|e| (q[0] - e).abs() < 0.5)), "{sharp:?}, pads end at {ends:?}");
}

/// Every ramp must stay planar, even on a diagonal stroke, with no vertical edge folded back on itself.
#[test]
fn the_alphabet_leaves_room_for_both_print_directions() {
    let mut shapes = std::collections::HashSet::new();
    let mut mark = Joint::default().mark([0.0; 2], true, true);
    for c in mark::LETTERS.iter().copied().map(char::from).chain('0'..='9') {
        mark.code = c.to_string();
        let mut panel = PanelCode::new(0, 1, 3);
        panel.code = mark.code.clone();
        let glyph = mark::glyph(c, false);
        assert!(shapes.insert(serde_json::to_string(glyph).unwrap()), "repeated {c}");
        for indexed in [false, true] {
            let paths = mark::glyph(c, indexed);
            let (lo, hi) = poly::bounds(paths).unwrap();
            let half = if indexed { 2.25 } else { 2.7 };
            assert!(lo[0] >= -2.0 && hi[0] <= 2.0 && lo[1] >= -half && hi[1] <= half, "{c}: {lo:?} {hi:?}");
            let holes = if c == '8' { 2 } else { usize::from("ADPR069".contains(c)) };
            assert_eq!(paths.iter().map(|shape| shape.len() - 1).sum::<usize>(), holes, "lost opening in {c}");
            assert_eq!(paths.len(), if c == '0' { 2 } else { 1 }, "lost the dot in zero");
        }
        for (side, name, stamp) in [
            (1.0, "match mark", mark.stamp(0.0, 0.0, 0.0, Face::Right)),
            (-1.0, "match mark", mark.stamp(0.0, 0.0, 0.0, Face::Left)),
            (0.0, "match mark", mark.stamp(0.0, 0.0, 0.0, Face::Collar)),
            (0.0, "panel code", panel.stamp([0.0; 3], 10.0)),
        ] {
            let strokes = stamp.find(name);
            assert_eq!(strokes.len(), glyph.iter().map(Vec::len).sum::<usize>());
            for piece in strokes {
                let Solid::Loft { rings } = piece else { panic!() };
                let print = |[x, y, z]: [f64; 3]| {
                    if side == 0.0 { DVec3::new(-x, -z, -y) } else { DVec3::new(side * y, z, side * x) }
                };
                for pair in rings.windows(2) {
                    let (root, face) = (&pair[0], &pair[1]);
                    if print(face[0]).z <= 0.0 || print(root[0]).z >= RELIEF {
                        continue;
                    }
                    for i in 0..root.len() {
                        let j = (i + 1) % root.len();
                        let [a, b, d, e] = [root[i], root[j], face[i], face[j]].map(print);
                        // Faces looking up end square. Only those facing the bed need a 45° ramp.
                        for normal in [(b - a).cross(e - a), (e - a).cross(d - a)] {
                            assert!((normal.z - (-normal.y).max(0.0)).abs() < 1e-8, "{c} side {side}: {normal}");
                        }
                    }
                }
            }
        }
    }
}

/// Seen from the side of the rack, letters sit above digits. Under the collar the letters face front.
#[test]
fn the_cage_and_collar_carry_the_same_mark() {
    let blank = Some([40.0, 40.0, 0.0, 0.0]);
    for (width, depth, room) in
        [(150.0, 100.0, None), (220.0, 100.0, None), (105.0, 60.0, None), (105.0, 40.0, None), (75.0, 75.0, blank)]
    {
        let fit = crate::Device::boxed([width, 30.0, depth]).fit(Settings { room, ..Settings::default() }).unwrap();
        let m = fit.module(60.0);
        let lettering = m.lettering.as_ref().unwrap_or_else(|| panic!("no mark at {width} mm"));
        let (lo, hi) = poly::bounds(&fit.outer).unwrap();
        let bottom = poly::bounds(&m.outside).unwrap().0[1];
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a} vs {b}");
        near(m.print[0], hi[0] - lo[0] + 2.0 * RELIEF);
        assert!(m.hollow.find("match mark").is_empty());
        let mut sides = m.cage.find("match mark").into_iter();
        let mut collar = lettering.square.find("match mark").into_iter();
        for (side, face) in [(1.0, hi[0]), (-1.0, lo[0]), (0.0, bottom)] {
            let cage = side != 0.0;
            let strokes = if cage { &mut sides } else { &mut collar };
            let mut origin = None;
            for (i, c) in lettering.mark.code.chars().enumerate() {
                let x = if i % 2 == 0 { -2.75 } else { 2.75 };
                let y = if i < 2 { 3.35 } else { -3.35 };
                for shape in mark::glyph(c, false) {
                    for (j, path) in shape.iter().enumerate() {
                        let Some(Solid::Loft { rings }) = strokes.next() else { panic!("missing stroke") };
                        let at = |[x, y, z]: [f64; 3]| {
                            if cage { [-side * z, y, side * (x - face)] } else { [x, z, face - y] }
                        };
                        let extra = if j == 0 { 0.0 } else { 0.1 };
                        for &base in &rings[0] {
                            let t = at(base)[2];
                            assert!(t < -FAIR && t > -RELIEF);
                        }
                        let mut tips = rings.last().unwrap().clone();
                        tips.dedup();
                        assert_eq!(tips.len(), path.len());
                        for (tip, &[u, v]) in tips.into_iter().zip(path) {
                            let [a, b, d] = at(tip);
                            near(d, 0.4 + extra);
                            let (dx, dy) = (a - u - x, b - v - y);
                            let (ox, oy) = *origin.get_or_insert((dx, dy));
                            near(dx, ox);
                            near(dy, oy);
                        }
                    }
                }
            }
            let (x, y) = origin.unwrap();
            if cage {
                let z = -side * x;
                assert!(z > fit.z_back + 5.15 && (z - fit.z_rest).abs() < depth * 0.2);
                for v in m.vents.iter().filter(|v| v.name == "side openings") {
                    for opening in &v.openings {
                        let (lo, hi) = poly::bounds(opening).unwrap();
                        assert!(hi[1] < z - 5.15 || lo[1] > z + 5.15, "mark over a vent at {width} mm");
                    }
                }
            } else {
                assert!(y - 6.05 > fit.build.z_collar() && y + 6.45 < -fit.build.plate);
            }
        }
        assert!(sides.next().is_none() && collar.next().is_none());
    }
    let mut p = Settings::default();
    p.build.collar_depth = 2.0;
    let m = crate::Device::boxed([150.0, 30.0, 100.0]).fit(p).unwrap().module(60.0);
    assert!(m.lettering.is_none() && m.cage.find("match mark").is_empty());
}

/// Behind a blank faceplate a device sits its room in front behind the plate, which has no opening, against two posts
/// on it: cones on the device's centerline, their feet a millimeter inside its ends, POST across where they meet the
/// device, POST wider each way at the plate, which they meet in a fillet FILLET big, tangent to both. With no room, the
/// plate itself holds it, and there are none. The cage's side openings stop a band behind the collar, as every cage's
/// do, and a slot as wide as a cable runs on from each to it, its end chamfered, flaring out at its start to the
/// opening's top, so the band beside it doesn't hang free as the cage prints.
#[test]
fn a_device_behind_a_blank_faceplate() {
    let (p, room) = (Settings::default(), 30.0);
    let device = crate::Device::boxed([150.0, 30.0, 100.0]);
    let fit = device.fit(Settings { room: Some([room, 0.0, 0.0, 0.0]), ..p }).unwrap();
    let m = fit.module(60.0);
    let t = p.build.plate;
    assert_eq!(fit.front, Front::Blank);
    assert!((fit.recess - (t + room)).abs() < 1e-9 && fit.shoulders.is_empty(), "{}", fit.recess);
    assert!(m.nest.find("nest").is_empty());
    let (face, mid) = (-fit.recess, 15.0 + m.shift.y);
    let posts = m.holds.find("post");
    assert_eq!(posts.len(), 2);
    for post in posts {
        let Solid::Revolve { contour, at } = post else { panic!("a post that's no cone: {post:?}") };
        // How far out it reaches at a z, and where the fillet meets the cone, leaning POST out over its height.
        let r = |z: f64| contour.iter().filter(|q| (q[1] - z).abs() < 1e-9).map(|q| q[0]).fold(0.0, f64::max);
        let (lean, wide) = (POST / room, r(-t + EPS));
        assert!(at[0].abs() == 75.0 - 1.0 - wide && (at[1] - mid).abs() < 1e-9, "a post at {at:?}");
        assert!(r(face) == POST / 2.0 && r(-t) == wide, "{contour:?}");
        assert!((wide - (1.5 * POST - lean * FILLET + FILLET * lean.hypot(1.0))).abs() < 1e-9, "{wide}");
        let arc: Vec<&P2> = contour.iter().filter(|q| q[1] <= -t && q[1] > face).collect();
        let round = |q: &&P2| ((q[0] - wide).hypot(q[1] + t + FILLET) - FILLET).abs() < 1e-9;
        assert!(arc.len() > 2 && arc.iter().all(round), "{arc:?}");
        let end = arc[arc.len() - 1];
        assert!(((end[0] - POST / 2.0) / (end[1] - face) - lean).abs() < 1e-9, "a cone from {end:?}");
    }
    assert_eq!(m.posts, room);
    // A device too small for them has none.
    let small = crate::Device::boxed([8.0, 30.0, 100.0])
        .fit(Settings { room: Some([room, 0.0, 0.0, 0.0]), ..p })
        .unwrap()
        .module(60.0);
    assert!(small.holds.find("post").is_empty() && small.posts == 0.0);
    let against = device.fit(Settings { room: Some([0.0; 4]), ..p }).unwrap();
    assert!(against.recess == t && against.module(60.0).holds.find("post").is_empty());
    assert!(device.fit(p).unwrap().module(60.0).holds.find("post").is_empty());
    let collar = p.build.z_collar();
    // The brace stays behind the device's face. Only the opening in front of it feeds a cable slot.
    let (rear, front): (Vec<_>, Vec<_>) =
        vents(&m, "side openings").flat_map(|v| &v.openings).partition(|o| along(o)[1] <= face);
    assert_eq!(rear.len(), 2);
    let (slots, open): (Vec<_>, Vec<_>) = front.into_iter().partition(|o| along(o)[1] == collar);
    assert_eq!(open.len(), 2);
    assert!(open.iter().all(|o| along(o)[0] < face && along(o)[1] == collar - BAND), "{open:?}");
    // How wide one is at a v: where it leaves its opening, and at its end, chamfered RAIL / 2 * lean up from there.
    let wide = |o: &Contour, v: f64| {
        let us: Vec<f64> = o.iter().filter(|q| (q[1] - v).abs() < 1e-9).map(|q| q[0]).collect();
        us.iter().copied().fold(f64::MIN, f64::max) - us.iter().copied().fold(f64::MAX, f64::min)
    };
    // Where it leaves an opening whose flat top is wider, it flares out to that top's ends, leaning as its chamfers.
    let (lean, v1) = (p.build.lean(), collar - BAND);
    let h = RAIL / 2.0 * lean;
    let chamfered = |(o, top): (&&Contour, f64)| {
        let flare = v1 + (top - 10.0) / 2.0 * lean;
        [(v1, top), (flare, 10.0), (collar - h, 10.0), (collar, 10.0 - RAIL)]
            .iter()
            .all(|&(v, w)| (wide(o, v) - w).abs() < 1e-9)
    };
    let tops: Vec<f64> = open.iter().map(|o| wide(o, v1)).collect();
    assert!(tops.iter().any(|&w| w > 10.0 + 1.0), "{tops:?}: no slot narrower than its opening's top");
    assert!(slots.len() == open.len() && slots.iter().zip(tops).all(chamfered), "{slots:?}");
}

/// Under a box, the gussets are as tall as the air and what the cavity is faired by, up to the rail along the
/// back.
#[test]
fn gussets_grow_with_the_air() {
    let device = crate::Device::boxed([150.0, 30.0, 100.0]);
    for air in [1.0, 3.0, 6.0, 9.0] {
        let mut p = Settings::default();
        p.build.air = air;
        let fit = device.fit(p).unwrap();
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
    let mut p = Settings::default();
    let (tall, air) = (device.fit(p).unwrap().height(), p.build.air);
    p.build.air = 0.0;
    assert!((tall - device.fit(p).unwrap().height() - air).abs() < 0.05, "{tall}");
}

/// A flat back has nothing standing out behind it: an even number of struts, none in the middle, as near SPACING
/// apart as the width allows, each floor to ceiling, meeting both in fillets FILLET big.
#[test]
fn a_flat_back_gets_evenly_spaced_struts_in_fillets() {
    let widths = [(60.0, 2), (110.0, 2), (140.0, 2), (150.0, 4), (215.0, 4), (230.0, 4), (310.0, 6)];
    for ((width, n), air) in widths.into_iter().flat_map(|w| [0.0, 2.0, 3.0].map(|a| (w, a))) {
        let mut p = Settings::default();
        p.build.air = air;
        let fit = crate::Device::boxed([width, 30.0, 100.0]).fit(p).unwrap();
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
        let mut p = Settings::default();
        p.build.air = air;
        let fit = crate::Device::boxed([width, 30.0, 100.0]).fit(p).unwrap();
        let (lo, hi) = poly::bounds(&fit.cavity).unwrap();
        let walls = poly::difference(&poly::rect(lo[0] - 10.0, lo[1] - 10.0, hi[0] + 10.0, hi[1] + 10.0), &fit.cavity);
        let solid = poly::union(&walls, &fit.struts);
        let notches = poly::difference(&poly::closed(&solid, 0.9 * FILLET), &solid);
        for strut in &fit.struts {
            let (a, b) = poly::bounds(strut).unwrap();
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
    for (tris, top) in [(mesh::cuboid([150.0, 30.0, 100.0]), false), (lofted(&rings), true)] {
        let p = Settings::default();
        let fit = crate::Device::from(tris.clone()).fit(p).unwrap();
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
                let section: Contour = shape.iter().map(|q| [q[0], base + (q[1] - base) * k]).collect();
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
    let p = Settings::default();
    let (c, wall, t) = (p.fit.cage, p.build.wall, p.build.plate);
    let supply = crate::Device::boxed([150.0, 30.0, 60.0]);
    let fit = supply.fit(Settings { room: Some([0.0, 0.0, 40.0, 80.0]), ..p }).unwrap();
    let m = fit.module(43.65);
    assert!(fit.front == Front::Blank && fit.recess == t && fit.shoulders.is_empty());
    assert!(m.nest.find("nest").is_empty() && m.issue.is_none(), "{:?}", m.issue);
    // The device's end, with its clearance, as the cage has it with no room there.
    let plain = supply.fit(Settings { room: Some([0.0; 4]), ..p }).unwrap();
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
    let both = supply.fit(Settings { room: Some([30.0, 0.0, 40.0, 80.0]), ..p }).unwrap();
    assert!(both.recess == t + 30.0 && both.bounds() == fit.bounds() && both.reach() == fit.reach());
    // With room behind, the struts are that much further back, and where they were, a shoulder at each end of the
    // device's floor and ceiling reaches SHOULDER into it, leaning out to that from behind at 45 degrees, then LAND
    // flat. Each runs from half into the side wall to short of the openings; beside room for cables, where there's no
    // wall, it stands free a rail's half in from the device's end, rounded.
    let deep = supply.fit(Settings { room: Some([0.0, 20.0, 0.0, 40.0]), ..p }).unwrap();
    assert!((fit.z_struts - deep.z_struts - 20.0).abs() < 1e-9 && deep.z_rest == fit.z_struts);
    let rests = |z: f64, h: f64| vec![(z - LAND - h, 0.0), (z - LAND, h), (z, h)];
    for (shape, _, s, tips) in &deep.shoulders {
        let (a, b) = poly::bounds(shape).unwrap();
        let into = if *s > 0.0 { b[1] } else { 30.0 - a[1] };
        let (inner, outer) = if a[0] < 0.0 { (b[0], -a[0]) } else { (-a[0], b[0]) };
        let reach = if a[0] < 0.0 { end + wall / 2.0 } else { end - RAIL / 2.0 + ROUND };
        assert!((into - SHOULDER + c).abs() < FAIR + 0.01, "{into} into it");
        assert!((outer - reach).abs() < FAIR + 0.01 && inner.abs() > end - (COLUMN - RAIL / 2.0), "{a:?} {b:?}");
        assert_eq!(tips[..], rests(fit.z_struts, SHOULDER));
    }
    // In shallow room they're no taller than half its depth less LAND, so they start in front of the struts, and
    // lower than half a millimeter there are none.
    let shallow =
        |room: f64| supply.fit(Settings { room: Some([0.0, room, 0.0, 0.0]), ..p }).unwrap().shoulders.clone();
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
    let mut flat = Settings::default();
    flat.build.air = 0.0;
    for (p, fit) in
        [(&p, &deep), (&flat, &supply.fit(Settings { room: Some([30.0, 20.0, 40.0, 80.0]), ..flat }).unwrap())]
    {
        let m = fit.module(43.65);
        // In the cage each is its outline and what's cut over its slopes.
        assert!(fit.shoulders.len() == 4 && m.cage.find("device shoulders").len() == 8, "{:?}", fit.shoulders);
        for (shape, _, s, _) in &fit.shoulders {
            let (a, b) = poly::bounds(shape).unwrap();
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
        let m = supply.fit(Settings { room: Some(room), ..p }).unwrap().module(43.65);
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
/// gives way to the device again, the side openings start: both sides have theirs, and the floor its own, either side
/// of a column under the device's lowest line, which it rests on rather than sinking into an opening, and which carries
/// it all, so it's braced and has a rib under it.
#[test]
fn a_round_underside_gets_a_flat_for_its_tongues() {
    let mut p = Settings::default();
    p.build.air = 0.0;
    let fit = crate::Device::from(extruded(round_below(110.0, 34.0, 17.0))).fit(p).unwrap();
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
    let floor = vents(&m, "bottom openings").next().unwrap();
    let [(s0, from), (_, to)] = [floor.corners[0], floor.corners[1]];
    let x = |u: f64| from[0] + (u - s0) * (to[0] - from[0]).signum();
    for o in &floor.openings {
        let (a, b) = poly::bounds(o).unwrap();
        let (a, b) = span(x(a[0]), x(b[0]));
        assert!(a > RAIL || b < -RAIL, "an opening from {a} to {b} under the device's lowest line");
    }
    // Deep, so its column runs long: it's braced to the floor either side every SPAN at most, and a rib stands under
    // it outside, as deep as the collar's bottom in front of it, from the back to a collar's clearance short of that,
    // or where a tongue runs over it, as on a taller panel, to where the floor's openings stop.
    let deep = |d: f64| (d, round_below(110.0, 34.0, 17.0));
    let fit = crate::Device::from(mesh::loft(&[deep(0.0), deep(-200.0)])).fit(p).unwrap();
    let keel = fit.keel.unwrap();
    for (height, clear) in [(43.65, true), (60.0, false)] {
        let m = fit.module(height);
        let mut runs: Vec<[f64; 2]> = vents(&m, "bottom openings").flat_map(|v| v.openings.iter().map(along)).collect();
        runs.sort_by(|a, b| a[0].total_cmp(&b[0]));
        runs.dedup();
        assert!(runs.len() >= 4 && runs.iter().all(|r| r[1] - r[0] <= vents::SPAN + 1e-6), "{runs:?}");
        assert!(runs.windows(2).all(|w| (w[1][0] - w[0][1] - RAIL).abs() < 1e-6), "{runs:?}");
        let Solid::Extrude { contours, lo, hi, .. } = m.cage.find("floor ribs")[0] else { panic!("no rib") };
        let end = if clear { p.build.z_collar() - p.fit.collar } else { runs[runs.len() - 1][1] };
        assert!(*lo == fit.z_back && (hi - end).abs() < 1e-6, "{height}: from {lo} to {hi}");
        let reach = RIDGE / 2.0 + ROUND;
        let collar = poly::intersection(&m.outside, &poly::rect(keel - reach, -height, keel + reach, height));
        let ((a, b), (c, _)) = (poly::bounds(contours).unwrap(), poly::bounds(&collar).unwrap());
        let face = fit.bounds().0[1] + m.shift.y - p.build.wall;
        let near = |x: f64, y: f64| (x - y).abs() < 1e-6;
        assert!(near(a[0], keel - reach) && near(b[0], keel + reach), "{a:?} {b:?}");
        assert!(near(a[1], c[1]) && near(b[1], face + EPS), "{a:?} {b:?}, the collar down to {}", c[1]);
    }
}

/// Without a flat floor to start from, an outline is unrolled from its lowest corner, so each side still has its
/// openings: a device round below that's too narrow for the latch, whose floor stays round.
#[test]
fn a_round_floor_has_openings_in_both_sides() {
    let mut p = Settings::default();
    p.build.air = 0.0;
    let m = crate::Device::from(extruded(round_below(60.0, 40.0, 20.0))).fit(p).unwrap().module(88.1);
    assert!(m.issue.is_some());
    let sides: Vec<&Vent> = vents(&m, "side openings").collect();
    let across = |v: &Vent| poly::bounds(&v.openings).map(|(a, b)| b[0] - a[0]).unwrap();
    let wide: Vec<f64> = sides.into_iter().map(across).collect();
    assert!(wide.len() == 2 && wide.iter().all(|w| *w > 2.0 * RAIL), "{wide:?}");
}

/// Under a device that's round below and narrows towards its back, the gussets in front of the struts stand on a
/// wall that falls away to one side: they follow it, their feet on it all the way, rather than hang over it.
#[test]
fn gussets_follow_a_round_wall() {
    let mut p = Settings::default();
    p.build.air = 0.0;
    // Too narrow for the latch, so its floor stays round under its struts.
    let outline = round_below(60.0, 40.0, 20.0);
    let back: Contour = outline.iter().map(|[x, y]| [x * 0.8, 20.0 + (y - 20.0) * 0.8]).collect();
    let tris = mesh::loft(&[(0.0, outline.clone()), (-50.0, outline), (-60.0, back)]);
    let fit = crate::Device::from(tris).fit(p).unwrap();
    let below: Vec<&Rise> = fit.gussets.iter().filter(|g| g.2 > 0.0).collect();
    assert_eq!(below.len(), 2);
    for (shape, ..) in below {
        let (a, b) = poly::bounds(shape).unwrap();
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
    let mut p = Settings::default();
    p.build.air = 3.0;
    let fit = crate::Device::from(extruded(round_below(86.0, 34.0, 17.0))).fit(p).unwrap();
    let lowest =
        |x: f64| poly::crossings(&fit.cavity.concat(), 1, x).into_iter().map(|(y, _)| y).fold(f64::MAX, f64::min);
    let ledge = LEDGE / 2.0 - 43.0;
    assert!(lowest(ledge) > 5.0 && lowest(-ledge) > 5.0, "no ledges: {} {}", lowest(ledge), lowest(-ledge));

    p.build.air = 0.0;
    let chamfered = vec![[-50.0, 0.0], [50.0, 0.0], [50.0, 19.0], [39.0, 30.0], [-39.0, 30.0], [-50.0, 19.0]];
    let fit = crate::Device::from(extruded(chamfered)).fit(p).unwrap();
    let (_, hi) = fit.bounds();
    let top = poly::bounds(&poly::intersection(&fit.cavity, &poly::rect(-500.0, hi[1] - 0.01, 500.0, hi[1] + 1.0)));
    let (wide, latch) = (top.map(|(a, b)| b[0] - a[0]).unwrap(), fit.module(88.1).latch.unwrap());
    assert!(wide < 80.0 && latch < p.build.wall, "a top {wide} wide, nubs {latch} deep");
}

/// Shoulders behind a device that's round below stay within its cage, whose side walls lean in over them.
#[test]
fn shoulders_stay_within_a_round_cage() {
    let mut p = Settings::default();
    p.build.air = 0.0;
    let device = crate::Device::from(extruded(round_below(110.0, 34.0, 17.0)));
    let fit = device.fit(Settings { room: Some([0.0, 30.0, 0.0, 0.0]), ..p }).unwrap();
    assert_eq!(fit.shoulders.len(), 4);
    for (shape, ..) in &fit.shoulders {
        let outside = poly::difference(shape, &fit.outer).area();
        assert!(outside < 0.01, "{outside} mm2 of it outside the cage");
    }
}

/// A gusset beside a ledge, where the cage's outside steps up, stays within it.
#[test]
fn gussets_stay_within_the_cage_beside_a_ledge() {
    let mut p = Settings::default();
    p.build.air = 6.0;
    let fit = crate::Device::boxed([150.0, 30.0, 100.0]).fit(p).unwrap();
    assert_eq!(fit.gussets.len(), 4);
    for (shape, ..) in &fit.gussets {
        let outside = poly::difference(shape, &fit.outer).area();
        assert!(outside < 0.01, "{outside} mm2 of it outside the cage");
    }
}

/// A strut on a ledge has no room for a gusset, however near the air beside it is: that's not under it. And one on
/// a ledge's chamfer has a plain one, from the chamfer under it: only a device that slopes makes it follow the wall.
#[test]
fn a_strut_on_a_ledge_has_no_gusset() {
    let p = Settings::default();
    let fit = crate::Device::boxed([44.0, 30.0, 100.0]).fit(p).unwrap();
    assert!(fit.gussets.is_empty(), "{:?}", fit.gussets);
    let fit = crate::Device::boxed([54.0, 30.0, 100.0]).fit(p).unwrap();
    let ((lo, _), faces) = (fit.bounds(), fit.gussets.iter().map(|g| g.1));
    let over: Vec<f64> = faces.map(|face| face - lo[1]).collect();
    assert!(over.len() == 2 && over.iter().all(|d| *d > STRAIGHT), "{over:?}");
}

/// A top that falls just STRAIGHT across its width is level still: its cage has all its openings, whichever end is
/// the high one, and with room beside it too. And none of them is a pinhole, as the roof left beyond the bridge.
#[test]
fn a_top_a_hair_off_level_keeps_its_openings() {
    let mut p = Settings::default();
    p.build.air = 0.0;
    for (left, right) in [(34.0, 34.0 + STRAIGHT), (34.0 + STRAIGHT, 34.0)] {
        let device = crate::Device::from(extruded(vec![[-55.0, 0.0], [55.0, 0.0], [55.0, right], [-55.0, left]]));
        for room in [None, Some([0.0, 0.0, 20.0, 0.0]), Some([0.0, 0.0, 0.0, 20.0])] {
            let m = device.fit(Settings { room, ..p }).unwrap().module(88.1);
            let count = |name| vents(&m, name).filter(|v| !v.openings.is_empty()).count();
            let counts = (count("bottom openings"), count("side openings"), count("top openings"));
            assert_eq!(counts, (1, 2, 1), "{left} {right} {room:?}");
        }
    }
    let device = crate::Device::from(extruded(poly::rounded_rect(-50.0, 0.0, 50.0, 30.0, 5.0)));
    let m = device.fit(Settings { room: Some([0.0, 24.0, 30.0, 0.0]), ..p }).unwrap().module(88.1);
    for o in m.vents.iter().flat_map(|v| &v.openings) {
        let (a, b) = poly::bounds(o).unwrap();
        assert!((b[0] - a[0]).min(b[1] - a[1]) >= RAIL, "a pinhole from {a:?} to {b:?}");
    }
}
