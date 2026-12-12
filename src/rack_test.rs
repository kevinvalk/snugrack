use super::*;
use crate::mesh;
use crate::project::{Blank, Build, Fit, Hole, Override, Row};

/// A 150 x 30 x 100 box, one 50 tall, and one 100 x 20 x 60 with its upright edges chamfered
/// 5 mm at 45 degrees, front and back.
fn models() -> HashMap<String, Device> {
    let ring = |z: f64, w: f64| (z, poly::rounded_rect(-w, 0.0, w, 20.0, 0.0));
    let chamfered = mesh::loft(&[ring(0.0, 45.0), ring(-5.0, 50.0), ring(-55.0, 50.0), ring(-60.0, 45.0)]);
    HashMap::from([
        ("box".to_string(), Device::boxed([150.0, 30.0, 100.0])),
        ("tall".to_string(), Device::boxed([150.0, 50.0, 100.0])),
        ("chamfered".to_string(), Device::from(chamfered)),
    ])
}

fn rack(rows: &[&[&str]], split: bool) -> Assembly {
    let models = models();
    let mut p = Project::default();
    p.build.split = split;
    p.rows =
        rows.iter().map(|ids| Row { devices: ids.iter().map(|s| s.to_string()).collect(), ..Row::default() }).collect();
    generate(&p, &models)
}

/// The latch's test pieces latch with nubs right through their tongues, are no bigger than that takes, and follow
/// the settings.
#[test]
fn a_latch_test_is_the_smallest_box_that_latches() {
    let p = Project::default();
    let a = latch_test(&p);
    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
    assert_eq!(a.rows[0].devices[0].as_ref().unwrap().latch, Some(p.build.wall));
    // Even as narrow as it is, its tab stands clear of the tongues' cuts, a millimeter or more, and its fillets
    // clear of them too.
    let cage = &a.parts[1].solid;
    let across = |c: &[crate::poly::Contour]| crate::poly::bounds(&vec![c.to_vec()]).map(|(lo, hi)| (lo[1], hi[1]));
    let (lo, hi) = crate::poly::bounds(&vec![cage.profiles("tab")]).expect("a tab");
    for (_, _, c) in cage.prisms("tongue cut") {
        let (a, b) = across(c).unwrap();
        assert!(a >= hi[0] - ROUND + 1.0 - 1e-6 || b <= lo[0] + ROUND - 1.0 + 1e-6, "a tongue cut from {a} to {b}");
        assert!(a > hi[0] || b < lo[0], "a tongue cut from {a} to {b} on the tab's fillets, {} to {}", lo[0], hi[0]);
    }
    assert_eq!(a.parts.iter().map(|part| part.kind).collect::<Vec<_>>(), [PartKind::Faceplate, PartKind::Cage]);
    assert!(!a.parts[0].solid.find("latch nub").is_empty() && !a.parts[1].solid.find("tongue cut").is_empty());
    let width = a.rows[0].devices[0].as_ref().unwrap().size[0];
    let narrower = Device::boxed([width - 1.0, 20.0, 200.0]).fit(&p, None).unwrap().module(U);
    let through = narrower.latch.is_some_and(|depth| depth >= p.build.wall);
    assert!(!through, "{width} mm wide, and a millimeter less latches as well");
    let mut stiff = p.clone();
    stiff.fit.strain = 4.0;
    let stiff = latch_test(&stiff).rows[0].devices[0].as_ref().unwrap().size[0];
    assert!(stiff < width, "shorter tongues, and the box is {stiff} mm wide against {width}");
    let mut deep = p.clone();
    deep.build.wall = 6.0;
    let a = latch_test(&deep);
    assert!(a.warnings.is_empty() && a.rows[0].units > 1, "{:?} in {}U", a.warnings, a.rows[0].units);
}

#[test]
fn a_proud_led_does_not_close_the_opening() {
    // A box with a tiny LED standing 0.2 mm proud of its face: the face, not the LED, is the front.
    // In the device frame the frontmost point is at z = 0, so that's the LED; the face is behind it.
    let shift = |by: glam::DVec3| move |t: mesh::Tri| t.map(|p| p + by);
    let mut tris: Vec<mesh::Tri> =
        Device::boxed([150.0, 30.0, 100.0]).tris.into_iter().map(shift(glam::DVec3::new(0.0, 0.0, -0.2))).collect();
    tris.extend(Device::boxed([2.0, 2.0, 0.2]).tris.into_iter().map(shift(glam::DVec3::new(0.0, 14.0, 0.0))));
    let models = HashMap::from([("led".to_string(), Device::from(tris))]);
    let p = Project { rows: vec![Row { devices: vec!["led".into()], ..Row::default() }], ..Project::default() };
    let device = generate(&p, &models).rows[0].devices[0].clone().unwrap();
    // Boxed at the front, so behind a lip that overlaps it by the lip less the clearance.
    let lip = 1.5 - p.fit.nest;
    assert!(device.front == Front::Lip && (device.retention[0] - lip).abs() < 0.06, "{device:?}");
}

fn kinds(a: &Assembly) -> Vec<(PartKind, Option<usize>)> {
    a.parts.iter().map(|p| (p.kind, p.device)).collect()
}

#[test]
fn rounded_front_sits_flush_and_box_gets_a_lip() {
    let a = rack(&[&["chamfered", "box"]], true);
    assert_eq!(a.warnings, []);
    let [round, square] = [0, 1].map(|i| a.rows[0].devices[i].clone().unwrap());
    // The opening at the plate's front is the face, 90 mm, plus its clearance per side.
    let nest = Project::default().fit.nest;
    let flush = (100.0 - 90.0 - 2.0 * nest) / 2.0;
    assert!(round.front == Front::Flush && (round.retention[0] - flush).abs() < 0.06, "{round:?}");
    assert!(square.front == Front::Lip && (square.retention[0] - (1.5 - nest)).abs() < 0.06, "{square:?}");
}

#[test]
fn split_rows_give_a_piece_per_device_and_ear() {
    use PartKind::*;
    let a = rack(&[&["box", "box"]], true);
    let expect = [
        (Faceplate, Some(0)),
        (Faceplate, Some(1)),
        (LeftEar, None),
        (RightEar, None),
        (Cage, Some(0)),
        (Cage, Some(1)),
    ];
    assert_eq!(kinds(&a), expect);
    let whole = [(Faceplate, None), (LeftEar, None), (RightEar, None), (Cage, Some(0)), (Cage, Some(1))];
    assert_eq!(kinds(&rack(&[&["box", "box"]], false)), whole);
}

/// The prisms labeled `name`: from, to, their outlines and the outlines' bounds.
fn prisms(s: &Solid, name: &str) -> Vec<(f64, f64, poly::Contour, (poly::P2, poly::P2))> {
    let each = s.prisms(name).into_iter().flat_map(|(lo, hi, cs)| cs.iter().map(move |c| (lo, hi, c.clone())));
    each.map(|(lo, hi, c)| (lo, hi, c.clone(), poly::bounds(&vec![vec![c]]).unwrap())).collect()
}

/// The highest point of an outline at `u`, if it reaches there.
fn top(c: &[poly::P2], u: f64) -> Option<f64> {
    let edges = c.iter().zip(c.iter().cycle().skip(1));
    edges
        .filter_map(|(a, b)| {
            let s = (u - a[0]) / (b[0] - a[0]);
            (0.0..=1.0).contains(&s).then(|| a[1] + s * (b[1] - a[1]))
        })
        .reduce(f64::max)
}

/// Nuts sit in device pieces: on their right, and on their left next to a bolted-on ear. Each
/// side is one block from the joint face on into the collar, with a trap per nut that opens at
/// the block's back end. Square nuts (DIN 562) and hex nuts (DIN 934) alike land on a screw's
/// axis there, and M3x8, M3x10 and M3x12 screws all reach through the nut and stop short of
/// where the cage slides.
#[test]
fn nuts_sit_in_traps_in_blocks_that_run_into_the_collar() {
    // Thickness and outline across the trap, flats against its walls: a hex nut stands on a corner.
    let (f, c) = (5.5 / 2.0, 6.35 / 2.0);
    let nuts = [
        (1.8, vec![[-f, -f], [f, -f], [f, f], [-f, f]]),
        (2.4, vec![[0.0, -c], [f, -c / 2.0], [f, c / 2.0], [0.0, c], [-f, c / 2.0], [-f, -c / 2.0]]),
    ];
    let a = rack(&[&["box", "box"]], true);
    let plates: Vec<&Part> = a.parts.iter().filter(|p| p.kind != PartKind::Cage).collect();
    let found: Vec<(PartKind, usize)> = plates.iter().map(|p| (p.kind, p.solid.find("joint block").len())).collect();
    use PartKind::*;
    assert_eq!(found, [(Faceplate, 2), (Faceplate, 1), (LeftEar, 0), (RightEar, 0)]);
    let t = Project::default().build.plate;
    for part in plates {
        // The cuts that hollow the collars reach past both their ends.
        let hollows = prisms(&part.solid, "collar").into_iter().filter(|(_, z1, ..)| *z1 > -t);
        let insides: Vec<f64> = hollows.flat_map(|(.., (lo, hi))| [lo[0], hi[0]]).collect();
        let (traps, holes) = (prisms(&part.solid, "nut traps"), prisms(&part.solid, "screw holes"));
        for (.., (lo, hi)) in prisms(&part.solid, "joint block") {
            // The block runs from the joint face to the collar's inside, with nothing between.
            let (inside, face) = if insides.contains(&lo[0]) { (lo[0], hi[0]) } else { (hi[0], lo[0]) };
            assert!(insides.contains(&inside), "the block stops short of the collar");
            // To the thousandth of a millimeter a piece's contents are placed to.
            assert!(((face - inside).abs() - BLOCK).abs() < 1e-3, "{} mm thick", (face - inside).abs());
            let within = |(x0, x1, ..): &&(f64, f64, _, _)| x0.max(lo[0]) < x1.min(hi[0]);
            let (traps, holes): (Vec<_>, Vec<_>) =
                (traps.iter().filter(within).collect(), holes.iter().filter(within).collect());
            assert_eq!((traps.len(), holes.len()), (3, 3));
            for &&(x0, x1, ref trap, (tlo, thi)) in &traps {
                assert!(tlo[1] < -t - RIB_DEPTH, "a trap stops at z = {}, short of the back end", tlo[1]);
                let y = (tlo[0] + thi[0]) / 2.0;
                let screw = holes.iter().find(|(.., (hlo, hhi))| ((hlo[0] + hhi[0]) / 2.0 - y).abs() < 1e-9);
                let &&(h0, h1, _, (_, hhi)) = screw.unwrap_or_else(|| panic!("no screw through the trap at {y}"));
                let axis = hhi[1] - BOLT / 2.0;
                // Pushed down to the trap's floor, either nut ends up on the screw's axis.
                for (_, nut) in &nuts {
                    let gaps = (-300..=300).filter_map(|i| {
                        let u = i as f64 / 100.0;
                        Some(top(trap, y + u)? - top(nut, u)?)
                    });
                    let center = gaps.fold(f64::INFINITY, f64::min);
                    assert!((center - axis).abs() < 0.01, "a nut lands {} mm off the axis", center - axis);
                }
                // The wall toward the joint face takes the clamp; either nut fits behind it.
                let (near, far) = ((x0 - face).abs().min((x1 - face).abs()), (x0 - face).abs().max((x1 - face).abs()));
                assert!(near > 1.2 - 1e-6 && far - near > 2.4, "a trap {near} to {far} mm from the joint face");
                // Past the head side's rib, each screw's tip reaches through either nut, and its
                // hole runs on past it, but stops short of where the cage slides.
                let end = if inside < face { h0 } else { h1 };
                let (depth, wall) = ((end - face).abs(), (inside - end).abs());
                assert!(wall > 0.8 - 1e-3, "a hole {wall} mm from the cage");
                for screw in [8.0, 10.0, 12.0] {
                    let tip = screw - RIB;
                    for (thick, _) in &nuts {
                        assert!(tip >= near + thick, "an M3x{screw} stops short of a nut's far face");
                    }
                    assert!(tip < depth, "an M3x{screw} in a hole {depth} mm deep");
                }
            }
        }
    }
}

/// The middle screw goes in through the gusset: a flanged button head (ISO 7380-2, 6.9 mm
/// across) passes its hole with half a millimeter to spare all round, and the hole is a tunnel
/// with its point 2 mm under the gusset's top, so it prints as an arch and leaves the gusset
/// whole above it, and 1 mm clear of the plate below.
#[test]
fn the_middle_screw_gets_through_its_gusset() {
    let a = rack(&[&["box", "box"]], true);
    let part = a.parts.iter().find(|p| !p.solid.find("middle screw clearance").is_empty()).unwrap();
    let [(.., (lo, hi))] = prisms(&part.solid, "middle screw clearance")[..] else { panic!("one hole") };
    let [Solid::Loft { rings }] = part.solid.find("joint rib")[..] else { panic!("one rib") };
    let mut levels: Vec<f64> = rings.iter().flatten().map(|v| v[2]).collect();
    levels.sort_by(f64::total_cmp);
    levels.dedup();
    let (plate, top) = (-Project::default().build.plate, levels[1]);
    assert!(hi[0] - lo[0] >= 6.9 + 1.0, "{} mm across", hi[0] - lo[0]);
    assert!(
        lo[1] - top >= 2.0 && plate - hi[1] >= 1.0,
        "a hole from {} to {} mm in a gusset {} mm high",
        plate - hi[1],
        plate - lo[1],
        plate - top
    );
}

/// Webs bridge from each collar's sides to what's beside them, either side of the middle screw, their middles
/// WEB_IN in from the row's top and bottom, or both in by as much as a collar that doesn't reach that far needs to
/// keep their fillets on its wall: to the rib of a joint whose screws go in there, out of the key's way to the
/// middle screw; the next collar; or bare plate, as far as a device may go, short of the ear's slots. A side a
/// joint's block runs into has none, nor one right by the rail.
#[test]
fn collars_are_webbed_to_what_is_beside_them() {
    let b = Project::default().build;
    // Its only sharp corners are buried: in a collar's wall, or at its ends, in the rib or on bare plate.
    let buried = |solid: &Solid, ring: &poly::Contour, (x0, x1): (f64, f64)| {
        let rings = solid.prisms("collar").into_iter().filter(|(_, hi, _)| *hi == -b.plate);
        let collars: Vec<poly::Contour> = rings.flat_map(|(.., c)| c.to_vec()).collect();
        poly::sharp_corners(std::slice::from_ref(ring))
            .into_iter()
            .all(|q| poly::inside(&collars, q) || (q[0] - x0).min(x1 - q[0]) < 1.0)
    };
    // Beside a rib, on collars whose sides run straight or round, in a row they reach past them in and a taller one.
    let side = poly::rounded_rect(-75.0, 0.0, 75.0, 30.0, 15.0);
    let round = Device::from(mesh::loft(&[(0.0, side.clone()), (-100.0, side)]));
    let models: HashMap<String, Device> = models().into_iter().chain([("round".to_string(), round)]).collect();
    for (id, units) in [("box", 1), ("round", 1), ("box", 2), ("round", 2)] {
        let row = Row { units, devices: vec![id.into(), id.into()], ..Row::default() };
        let a = generate(&Project { rows: vec![row], ..Project::default() }, &models);
        let faceplates: Vec<_> = a.parts.iter().filter(|p| p.kind == PartKind::Faceplate).collect();
        let webs: Vec<_> = faceplates.iter().map(|p| prisms(&p.solid, "collar web")).collect();
        assert_eq!(webs.iter().map(Vec::len).collect::<Vec<_>>(), [0, 2], "{id}");
        let piece = &faceplates[1].solid;
        let [(.., (edge, top))] = prisms(piece, "panel")[..] else { panic!("one panel") };
        let rings: Vec<_> = prisms(piece, "collar").into_iter().filter(|(_, hi, ..)| *hi == -b.plate).collect();
        let [(z_collar, _, ref collar, (face, far))] = rings[..] else { panic!("one collar") };
        let middle = (edge[1] + top[1]) / 2.0;
        // The collar's half towards the rib.
        let half = poly::rect(face[0], -100.0, (face[0] + far[0]) / 2.0, 100.0);
        let (lo, hi) = poly::bounds(&poly::intersection(&vec![vec![collar.clone()]], &half)).unwrap();
        let mut ys = Vec::new();
        for (z0, z1, ring, ([x0, _], [x1, _])) in &webs[1] {
            // WEB thick, halfway between the rib and the collar.
            let x = (edge[0] + RIB + face[0]) / 2.0;
            let across = poly::intersection(&vec![vec![ring.clone()]], &poly::rect(x - 0.01, -100.0, x + 0.01, 100.0));
            let (lo, hi) = poly::bounds(&across).unwrap();
            assert!((hi[1] - lo[1] - WEB).abs() < 2.0 * poly::RESOLUTION, "{id}: {} thick", hi[1] - lo[1]);
            ys.push((lo[1] + hi[1]) / 2.0);
            // Off the collar, it's more than its straight strip: it meets the collar's side in fillets.
            let off = |s: &poly::Shapes| {
                let rest = poly::difference(s, &vec![vec![collar.clone()]]);
                let edges = rest.iter().flatten().flat_map(|c| c.iter().zip(c.iter().cycle().skip(1)));
                edges.map(|(p, q)| p[0] * q[1] - q[0] * p[1]).sum::<f64>() / 2.0
            };
            let strip = poly::rect(*x0, lo[1], *x1, hi[1]);
            let fillets = off(&vec![vec![ring.clone()]]) - off(&strip);
            assert!(fillets > 0.2 * ROUND * ROUND, "{id}: {fillets} mm² of fillets");
            assert!(buried(piece, ring, (*x0, *x1)), "{id}: {:?}", poly::sharp_corners(std::slice::from_ref(ring)));
            // Into the plate, the collar's wall and the rib, and WEB_HEIGHT off the plate, short of the collar's end.
            assert!(*z1 > -b.plate && *x1 > face[0] && *x0 < edge[0] + RIB, "one with plate, wall and rib");
            assert!(*z0 == -b.plate - WEB_HEIGHT && *z0 > z_collar, "{z0} deep");
            // Out of the key's way to the middle screw.
            assert!(hi[1] + ROUND <= middle - CLEAR / 2.0 || lo[1] - ROUND >= middle + CLEAR / 2.0, "{id}: {ys:?}");
        }
        ys.sort_by(f64::total_cmp);
        let [low, high] = ys[..] else { unreachable!() };
        let near = |a: f64, b: f64| (a - b).abs() < 2.0 * poly::RESOLUTION;
        assert!(near(middle - low, high - middle), "{id}: {ys:?} about {middle}");
        // At WEB_IN where the collar reaches past them, with their fillets, otherwise as far out as it leaves room.
        let room = (middle - lo[1]).min(hi[1] - middle) - 3.0 * ROUND - WEB / 2.0;
        let reaches = units == 1;
        assert!(near(high, top[1] - WEB_IN) == reaches, "{id}: {high} from {}", top[1]);
        assert!(reaches || near(high - middle, room), "{id}: {} from the middle, room for {room}", high - middle);
    }
    // A collar too short for them to clear the key's way to the middle screw has none there.
    let models = HashMap::from(["a", "b"].map(|id| (id.to_string(), Device::boxed([150.0, 4.0, 100.0]))));
    let row = Row { units: 2, devices: vec!["a".into(), "b".into()], ..Row::default() };
    let a = generate(&Project { rows: vec![row], ..Project::default() }, &models);
    let second = a.parts.iter().find(|p| p.kind == PartKind::Faceplate && p.device == Some(1)).unwrap();
    assert!(prisms(&second.solid, "collar web").is_empty());
    // One piece with ears: beside each ear, where the row leaves room, and between the collars.
    // A collar that's nearly as tall as the panel, its sides leaning a few steps of the grid, takes them too.
    let models =
        HashMap::from([("box", 30.0), ("tall", 31.0)].map(|(id, h)| (id.into(), Device::boxed([150.0, h, 100.0]))));
    for (ids, align, count) in
        [(["box", "box"], Align::Spread, 6), (["box", "box"], Align::Left, 4), (["tall", "tall"], Align::Spread, 6)]
    {
        let devices = ids.map(String::from).to_vec();
        let row = Row { devices, left: Side::Ear, right: Side::Ear, align, ..Row::default() };
        let p = Project { rows: vec![row], build: Build { split: false, ..b }, ..Project::default() };
        let a = generate(&p, &models);
        let [plate] = &a.parts.iter().filter(|p| p.kind == PartKind::Faceplate).collect::<Vec<_>>()[..] else {
            panic!("one piece")
        };
        let slots: Vec<_> = prisms(&plate.solid, "ear slots").into_iter().map(|(.., b)| b).collect();
        let left = slots.iter().map(|(_, hi)| hi[0]).fold(f64::INFINITY, f64::min);
        let right = slots.iter().map(|(lo, _)| lo[0]).fold(f64::NEG_INFINITY, f64::max);
        let webs = prisms(&plate.solid, "collar web");
        assert_eq!(webs.len(), count, "{align:?}");
        for (.., ring, ([x0, _], [x1, _])) in &webs {
            assert!(buried(&plate.solid, ring, (*x0, *x1)), "{:?}", poly::sharp_corners(std::slice::from_ref(ring)));
            assert!(*x0 > left + 2.0 && *x1 < right - 2.0, "{align:?}: a web into the ear's slots");
        }
    }
}

/// The seam's tongue prints with no support, front down: its front is chamfered, leaning `Build::overhang`, and the
/// groove it goes in is it grown by the gap, its chamfer TONGUE_GAP clear of the tongue's, square to it.
#[test]
fn the_seams_tongue_leans_as_far_as_it_may() {
    for overhang in [30.0, 45.0, 55.0, 75.0] {
        let mut p = Project::default();
        p.build.overhang = overhang;
        p.rows = vec![Row { devices: vec!["box".into(), "box".into()], ..Row::default() }];
        let a = generate(&p, &models());
        let lean = p.build.lean();
        let faceplates: Vec<_> = a.parts.iter().filter(|p| p.kind == PartKind::Faceplate).collect();
        // Each ring's z, and how far past the joint face it reaches.
        let rings = |part: &Part, name: &str, right: bool| -> Vec<(f64, f64)> {
            let [(.., (lo, hi))] = prisms(&part.solid, "panel")[..] else { panic!("one panel") };
            let edge = if right { hi[0] } else { lo[0] };
            let found = part.solid.find(name);
            let [Solid::Loft { rings }] = &found[..] else { panic!("one {name}") };
            rings.iter().map(|r| (r[0][2], r.iter().map(|q| q[0]).fold(f64::MIN, f64::max) - edge)).collect()
        };
        let (tongue, groove) = (rings(faceplates[0], "tongue", true), rings(faceplates[1], "groove", false));
        // Where the reach changes: its chamfer, as lean * reach + z.
        let chamfer = |r: &[(f64, f64)]| {
            let w = r.windows(2).find(|w| (w[0].1 - w[1].1).abs() > 1e-9).expect("a chamfer");
            let ((z0, o0), (z1, o1)) = (w[0], w[1]);
            assert!(((z1 - z0).abs() - lean * (o1 - o0).abs()).abs() < 1e-9, "{overhang}: {r:?}");
            lean * o0 + z0
        };
        let gap = (chamfer(&tongue) - chamfer(&groove)).abs() / lean.hypot(1.0);
        assert!((gap - TONGUE_GAP).abs() < 1e-9, "{overhang}: {gap} apart");
    }
}

/// Where a joint's block runs into the collar, the collar's outline has a shoulder round the block, a little
/// taller than it, and meets that in fillets: it has no sharp corners.
#[test]
fn the_joint_blocks_meet_the_collars_in_fillets() {
    let a = rack(&[&["box", "box"]], true);
    let t = Project::default().build.plate;
    for part in a.parts.iter().filter(|p| p.kind == PartKind::Faceplate) {
        let rings: Vec<_> = part.solid.prisms("collar").into_iter().filter(|(_, hi, _)| *hi == -t).collect();
        let [(.., ring)] = rings[..] else { panic!("one collar") };
        let blocks = part.solid.profiles("joint block");
        let sharp = poly::sharp_corners(ring);
        assert!(sharp.is_empty() && !blocks.is_empty(), "{sharp:?}");
        for block in blocks {
            let (lo, hi) = poly::bounds(&vec![vec![block]]).unwrap();
            let over = poly::rect(lo[0], hi[1], hi[0], hi[1] + 0.05);
            assert!(poly::bounds(&poly::intersection(&over, &vec![ring.to_vec()])).is_some(), "no shoulder");
        }
    }
}

/// Where the nuts sit, a joint takes only its block, which the collar's wall is part of: a
/// split row of two with bolted-on ears is its collars, three blocks less their collars' walls,
/// and a rib with 20 mm of room for an M3x12 with its head, or a 2.5 mm L-key's short leg.
#[test]
fn a_row_is_its_collars_and_joints() {
    let a = rack(&[&["box", "box"]], true);
    let t = Project::default().build.plate;
    let collars: f64 = a
        .parts
        .iter()
        .filter(|p| p.kind == PartKind::Faceplate)
        .map(|p| prisms(&p.solid, "collar").into_iter().filter(|(_, z1, ..)| *z1 > -t))
        .map(|hollows| hollows.map(|(.., (lo, hi))| hi[0] - lo[0]).fold(0.0, f64::max))
        .sum();
    // Each collar is as wide as the cut that hollows it, which reaches past its ends, and a wall either side.
    let collars = collars + 4.0 * Project::default().build.wall;
    let joints = 3.0 * (BLOCK - Project::default().build.wall) + 20.0 + RIB;
    // To the hair an offset outline lands off its grid.
    assert!((a.rows[0].width - collars - joints).abs() < 1e-3, "{} mm", a.rows[0].width - collars);
}

#[test]
fn rows_stack_downwards_and_problems_are_reported_where_they_are() {
    let a = rack(&[&["box"], &["box", "tall", "gone"]], true);
    let y = |r: usize| a.rows[r].devices[0].as_ref().unwrap().matrix[13];
    assert!(y(1) < y(0) - 30.0);
    assert_eq!(a.warnings.len(), 2, "{:?}", a.warnings);
    assert!(matches!(a.warnings[0], Warning { row: 1, device: Some(1), issue: Issue::TooTall { .. } }));
    assert_eq!(a.warnings[1], Warning { row: 1, device: Some(2), issue: Issue::MissingModel { id: "gone".into() } });
    // What doesn't fit is left out: no report, no parts.
    assert!(a.rows[1].devices[1].is_none());
    assert!(!a.parts.iter().any(|p| p.row == 1 && p.device == Some(1)));
}

/// Three 150 mm devices don't fit a 19" row: the third is left out, and says so. It shows beside the rack instead,
/// at its row, front at the panel's, where it can be set right; the others show where they are.
#[test]
fn a_device_that_does_not_fit_is_left_out() {
    let a = rack(&[&["box", "box", "box"]], true);
    assert!(
        matches!(a.warnings[..], [Warning { device: Some(2), issue: Issue::TooWide { .. }, .. }]),
        "{:?}",
        a.warnings
    );
    assert!(a.rows[0].devices[2].is_none() && a.parts.iter().all(|p| p.device != Some(2)));
    let Some(m) = a.rows[0].aside[2] else { panic!("nowhere to show it") };
    let (x, front) = (m[12] - 75.0, m[14]);
    let edge = RackWidth::Inch19.dimensions().width / 2.0;
    assert!(x > edge && front == 0.0 && a.rows[0].aside[..2] == [None, None], "beside the rack from {x}");
}

/// A device can have its own settings: here too tall for its panel with the project's air, it fits
/// with none, while the same device next to it, without its own, still doesn't; and the third, with
/// no air either, has its cage walls closed.
#[test]
fn a_device_can_have_its_own_settings() {
    let models = HashMap::from(["a", "b", "c"].map(|id| (id.to_string(), Device::boxed([100.0, 36.0, 100.0]))));
    let row = Row { devices: vec!["a".into(), "b".into(), "c".into()], ..Row::default() };
    let own = |model: &str, vents| Override { model: model.into(), air: Some(0.0), vents, ..Override::default() };
    let overrides = vec![own("b", None), own("c", Some(false))];
    let a = generate(&Project { rows: vec![row], overrides, ..Project::default() }, &models);
    let tall: Vec<_> =
        a.warnings.iter().filter(|w| matches!(w.issue, Issue::TooTall { .. })).map(|w| w.device).collect();
    assert_eq!(tall, [Some(0)], "{:?}", a.warnings);
    assert!(a.rows[0].devices[0].is_none() && a.rows[0].devices[1].is_some() && a.rows[0].devices[2].is_some());
    let openings = |d: usize| {
        let cage = a.parts.iter().find(|p| p.kind == PartKind::Cage && p.device == Some(d)).unwrap();
        cage.solid.find("top openings").len()
    };
    assert!(openings(1) > 0 && openings(2) == 0);
}

/// A device with no room for the latch, across, up or deep: it stays, without a latch, and says
/// where it falls short. Too narrow for the tongues, too tall for them in a 1U row, too shallow.
/// A narrow one, whose ledges leave too little air between them for the bottom tongues, still
/// has room under the ledges.
#[test]
fn a_device_without_room_for_the_latch_is_left_unlatched() {
    let parts = |a: &Assembly, name: &str| a.parts.iter().map(|p| p.solid.find(name).len()).sum::<usize>();
    let design = |size: [f64; 3]| {
        let models = HashMap::from([("it".to_string(), Device::boxed(size))]);
        let row = Row { devices: vec!["it".into()], ..Row::default() };
        generate(&Project { rows: vec![row], ..Project::default() }, &models)
    };
    for (short, size) in [(0, [30.0, 30.0, 100.0]), (1, [150.0, 34.0, 100.0]), (2, [150.0, 30.0, 25.0])] {
        let a = design(size);
        let [Warning { device: Some(0), issue: Issue::Unlatched { need, room }, .. }] = a.warnings[..] else {
            panic!("{size:?}: {:?}", a.warnings);
        };
        assert!((0..3).all(|i| (need[i] > room[i]) == (i == short)), "{size:?}: {need:?} {room:?}");
        assert!(a.rows[0].devices[0].is_some());
        assert_eq!(["latch nub", "latch pad", "tongue cut"].map(|n| parts(&a, n)), [0; 3], "{size:?}");
    }
    // Four nubs, each an outline and what's cut over it.
    for a in [rack(&[&["box"]], true), design([72.0, 30.0, 100.0])] {
        assert!(a.warnings.is_empty() && parts(&a, "latch nub") == 8, "{:?}", a.warnings);
    }
}

/// A rack that fits its devices: narrower than 19" for one, wider for four, nothing left out.
/// Its rails are as far apart as its widest row needs, that row's ends included, whatever the
/// other rows' ends need.
#[test]
fn a_rack_that_fits_its_devices() {
    let (models, box_row) = (models(), |n: usize| Row { devices: vec!["box".into(); n], ..Row::default() });
    let fit = |rows: Vec<Row>| generate(&Project { rack: RackWidth::Fit, rows, ..Project::default() }, &models);
    let [one, four] = [fit(vec![box_row(1)]), fit(vec![box_row(4)])];
    assert!(one.warnings.is_empty() && four.warnings.is_empty(), "{:?} {:?}", one.warnings, four.warnings);
    assert!(one.panel.width < 254.0 && four.panel.width > 482.6, "{} {}", one.panel.width, four.panel.width);
    assert!(four.rows[0].devices.iter().all(Option::is_some));
    let rows = vec![Row { left: Side::Plain, right: Side::Plain, ..box_row(2) }, box_row(1)];
    let a = fit(rows.clone());
    let need = a.rows.iter().zip(&rows).map(|(r, row)| r.width + inset(row.left) + inset(row.right));
    let need = need.fold(0.0, f64::max) + 0.01;
    assert!((a.panel.rail_opening - need).abs() < 1e-6, "{} for {need}", a.panel.rail_opening);
}

/// A device with its own ears takes as many whole units as it's tall, give or take UNIT_SLACK, so a switch on
/// its feet is 1U still: centered, on the bottom of its units, its front at the panel's, and nothing is printed
/// for it. It needs the panel's width. Fitted, it gets the standard rack it's made for.
#[test]
fn a_device_with_its_own_ears_takes_its_units() {
    let mut models = models();
    models.insert("switch".into(), Device::boxed([442.4, 44.9, 285.6]));
    models.insert("2u".into(), Device::boxed([442.4, 88.0, 285.6]));
    let row = |id: &str, racked| Row { devices: vec![id.into()], racked, ..Row::default() };
    let mut p = Project {
        rows: vec![row("box", false), row("2u", true), row("switch", true), row("box", false)],
        ..Project::default()
    };
    let a = generate(&p, &models);
    assert_eq!(a.warnings, []);
    // Each device sits on its row's bottom, or a little above it in a cage.
    let device = |r: &RowReport| r.devices[0].clone().unwrap();
    let stack: Vec<_> = a.rows.iter().map(|r| (r.units, (device(r).origin[1] / U).round())).collect();
    assert_eq!(stack, [(1, -1.0), (2, -3.0), (1, -4.0), (1, -5.0)]);
    let switch = device(&a.rows[2]);
    assert_eq!(switch.matrix[12..15], [0.0, switch.origin[1], 0.0]);
    assert!((switch.origin[1] / U + 4.0).abs() < 1e-9, "{:?}", switch.origin);
    assert!(a.parts.iter().all(|p| p.row != 1 && p.row != 2), "{:?}", kinds(&a));
    p.rows = vec![row("switch", true)];
    p.rack = RackWidth::Inch10;
    let wide = Issue::TooWide { width: 442.4, room: RackWidth::Inch10.dimensions().width };
    assert_eq!(generate(&p, &models).warnings, [Warning { row: 0, device: Some(0), issue: wide }]);
    p.rack = RackWidth::Fit;
    assert_eq!(generate(&p, &models).panel.width, RackWidth::Inch19.dimensions().width);
    // With its model gone, it takes a unit.
    p.rows = vec![Row { units: 3, ..row("gone", true) }];
    assert_eq!(generate(&p, &models).rows[0].units, 1);
}

/// A hole goes where it's put on its device, through every piece of the row it reaches and all of each, collar and
/// ribs included: here in the middle of a split row's device, across the seam between its piece and the left ear,
/// and just past it, where the ear's tongue reaches. Holes are cut last, from a piece that is as it is without
/// them. And a piece is built in a frame of its own: with its device moved, the device's piece and cage, holes
/// and all, are what they were, somewhere else.
#[test]
fn holes_cut_straight_through() {
    let mut p = Project { rows: vec![Row { devices: vec!["box".into()], ..Row::default() }], ..Project::default() };
    let bare = generate(&p, &models());
    let ear = bare.parts.iter().find(|p| p.kind == PartKind::LeftEar).unwrap();
    let seam = ear.origin[0] + prisms(&ear.solid, "panel")[0].3.1[0];
    let o = bare.rows[0].devices[0].as_ref().unwrap().origin;
    let hole = |x: f64, y: f64, diameter| Hole { model: "box".into(), x: x - o[0], y: y - U - o[1], diameter };
    p.holes = vec![hole(0.0, 20.0, 10.0), hole(seam, 10.0, 6.0), hole(seam + 5.5, 25.0, 10.0)];
    let a = generate(&p, &models());
    let holes = |part: &Part| part.holes.as_ref().map_or(Vec::new(), |holes| prisms(holes, "cable holes"));
    let cut: Vec<_> = a.parts.iter().map(|part| (part.kind, holes(part))).collect();
    let [(PartKind::Faceplate, ref mine), (PartKind::LeftEar, ref ear), (PartKind::RightEar, ref none), _] = cut[..]
    else {
        panic!("{:?}", kinds(&a))
    };
    assert_eq!((mine.len(), ear.len(), none.len()), (3, 2, 0));
    let near = |a: f64, b: f64| (a - b).abs() < 0.01;
    let (z0, z1, _, (lo, hi)) = &mine[0];
    let [x, y] = a.parts[0].origin;
    assert!(
        near(x + lo[0], -5.0) && near(x + hi[0], 5.0) && near(y + lo[1], 15.0 - U) && near(y + hi[1], 25.0 - U),
        "{lo:?} {hi:?} from {x}, {y}"
    );
    assert!(*z0 < -Project::default().build.plate - RIB_DEPTH && *z1 > 0.0, "{z0} to {z1}");
    for part in &a.parts {
        well_formed(&part.solid).and(traced(&part.solid, false)).unwrap();
        part.holes.iter().for_each(|holes| well_formed(holes).and(traced(holes, false)).unwrap());
    }
    // Under its holes, a piece is as it is without them.
    let same = |a: &Part, b: &Part| format!("{:?}", (&a.solid, &a.holes)) == format!("{:?}", (&b.solid, &b.holes));
    assert!(
        bare.parts.iter().zip(&a.parts).all(|(bare, cut)| format!("{:?}", bare.solid) == format!("{:?}", cut.solid))
    );
    // With the device on the left, its piece and its cage go along as they are, holes and all.
    p.rows[0].align = Align::Left;
    let left = generate(&p, &models());
    let shift = left.rows[0].devices[0].as_ref().unwrap().origin[0] - o[0];
    assert!(shift < -10.0);
    for (was, is) in [(&a.parts[0], &left.parts[0]), (&a.parts[3], &left.parts[3])] {
        assert!(same(was, is) && near(is.origin[0], was.origin[0] + shift), "{:?} moved to {:?}", was.kind, is.origin);
    }
    // The ears make up for it.
    assert!(!same(&a.parts[1], &left.parts[1]) && !same(&a.parts[2], &left.parts[2]));
}

/// A model with nothing to fit, scaled to nothing or a box with no width, is left out, and says
/// so, rather than bringing the design down.
#[test]
fn a_device_with_no_outline_is_left_out() {
    let nothing = mesh::Orientation { front: mesh::Direction::PosZ, up: mesh::Direction::PosY, scale: 0.0 };
    let flat = Device::new(&[0.0, 0.0, 0.0, 0.1, 0.0, 0.0, 0.0, 0.1, 0.0], &nothing);
    let thin = Device::boxed([0.0, 30.0, 100.0]);
    let models = HashMap::from([("flat".to_string(), flat), ("thin".to_string(), thin)]);
    let row = Row { devices: vec!["flat".into(), "thin".into()], ..Row::default() };
    let a = generate(&Project { rows: vec![row], ..Project::default() }, &models);
    let left_out = |i| Warning { row: 0, device: Some(i), issue: Issue::NoOutline };
    assert_eq!(a.warnings, [left_out(0), left_out(1)]);
    assert!(a.rows[0].devices.iter().all(Option::is_none) && a.parts.iter().all(|p| p.device.is_none()));
}

/// Next to an ear that's part of the piece, the collar comes right up to the rail, short of it
/// by RAIL_GAP.
#[test]
fn a_collar_sits_right_by_the_rail() {
    let device = Device::boxed([150.0, 30.0, 100.0]);
    let p = Project {
        rows: vec![Row { devices: vec!["box".into()], left: Side::Ear, align: Align::Left, ..Row::default() }],
        ..Project::default()
    };
    let edge = device.fit(&p, None).unwrap().half_width();
    let models = HashMap::from([("box".to_string(), device)]);
    let center = generate(&p, &models).rows[0].devices[0].as_ref().unwrap().matrix[12];
    let rails = RackWidth::Inch19.dimensions().rail_opening;
    assert!((center - edge - (-rails / 2.0 + RAIL_GAP)).abs() < 1e-6, "{}", center - edge);
}

/// An ear that's part of the row makes the end pieces reach the panel's edge, with no joint.
#[test]
fn ears_join_the_row_or_bolt_on() {
    use PartKind::*;
    let mut p = Project { rows: vec![Row { devices: vec!["box".into()], ..Row::default() }], ..Project::default() };
    p.rows[0].left = Side::Ear;
    assert_eq!(kinds(&generate(&p, &models())), [(Faceplate, Some(0)), (RightEar, None), (Cage, Some(0))]);
}

/// Spread out, the spare width goes equally into every gap, the ends included; one device sits
/// as if centered on the panel. Aligned to a side or centered, the gaps are at the ends. Either
/// way they add up to what the devices leave of the row, and each device starts where its gap ends.
#[test]
fn gaps_share_the_spare_width() {
    let models = HashMap::from([("box".to_string(), Device::boxed([95.0, 30.0, 100.0]))]);
    let row = |n: usize, align: Align| {
        let row = Row { devices: vec!["box".into(); n], align, ..Row::default() };
        generate(&Project { rows: vec![row], ..Project::default() }, &models).rows.remove(0)
    };
    // With an ear that's part of the row on the left, the row has more room on that side, but
    // it's centered on the panel still.
    let lopsided = |align: Align| {
        let row = Row { devices: vec!["box".into()], align, left: Side::Ear, ..Row::default() };
        generate(&Project { rows: vec![row], ..Project::default() }, &models).rows.remove(0)
    };
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    for n in 1..=3 {
        for align in [Align::Spread, Align::Left, Align::Center, Align::Right] {
            let r = row(n, align);
            assert_eq!(r.gaps.len(), n + 1, "{align:?}");
            assert!(near(r.gaps.iter().sum(), r.room - r.width), "{align:?}: {:?}", r.gaps);
            let (ends, between) = ([r.gaps[0], r.gaps[n]], &r.gaps[1..n]);
            match align {
                Align::Spread => assert!(r.gaps.iter().all(|&g| near(g, r.gaps[0]) && g > 10.0), "{:?}", r.gaps),
                _ => assert!(between.iter().all(|&g| g == 0.0), "{align:?}: {:?}", r.gaps),
            }
            match align {
                Align::Left => assert!(near(ends[0], 0.0), "{ends:?}"),
                Align::Right => assert!(near(ends[1], 0.0), "{ends:?}"),
                _ => assert!(near(ends[0], ends[1]), "{align:?}: {ends:?}"),
            }
        }
    }
    let x = |r: &RowReport, i: usize| r.devices[i].as_ref().unwrap().matrix[12];
    assert!(near(x(&row(1, Align::Spread), 0), x(&row(1, Align::Center), 0)));
    assert!(near(x(&lopsided(Align::Spread), 0), x(&lopsided(Align::Center), 0)));
    // The gap between two devices moves the second one over by as much.
    let (spread, packed) = (row(2, Align::Spread), row(2, Align::Center));
    let apart = |r: &RowReport| x(r, 1) - x(r, 0);
    assert!(near(apart(&spread) - apart(&packed), spread.gaps[1]), "{} {}", apart(&spread), apart(&packed));
}

/// Random racks, including silly ones: designing must never panic, and every part must have
/// something in it. Seeded, so a failure always comes back the same.
#[test]
fn random_racks_always_design() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut rand = move |lo: f64, hi: f64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        lo + (hi - lo) * (seed % 10_000) as f64 / 10_000.0
    };
    for case in 0..60 {
        let models: HashMap<String, Device> = (0..3)
            .map(|i| (format!("m{i}"), Device::boxed([rand(5.0, 400.0), rand(5.0, 120.0), rand(5.0, 300.0)])))
            .collect();
        let side = |x: f64| [Side::Ear, Side::BoltedEar, Side::Joiner, Side::Plain][(x * 4.0) as usize % 4];
        let p = Project {
            rack: [RackWidth::Inch19, RackWidth::Inch10, RackWidth::Fit][rand(0.0, 3.0) as usize % 3],
            build: Build {
                split: rand(0.0, 1.0) < 0.5,
                vents: rand(0.0, 1.0) < 0.7,
                plate: rand(0.5, 8.0),
                wall: rand(0.4, 4.0),
                collar_depth: rand(2.0, 30.0),
                back: rand(0.0, 10.0),
                air: rand(0.0, 5.0),
                overhang: rand(30.0, 75.0),
                round: rand(0.0, 1.0) < 0.5,
            },
            fit: Fit { nest: rand(0.0, 1.0), cage: rand(0.0, 1.0), preload: rand(0.0, 2.0), ..Fit::default() },
            rows: (0..rand(1.0, 4.0) as usize)
                .map(|_| Row {
                    units: rand(1.0, 4.0) as u32,
                    left: side(rand(0.0, 1.0)),
                    right: side(rand(0.0, 1.0)),
                    align: [Align::Center, Align::Left, Align::Right, Align::Spread][rand(0.0, 4.0) as usize % 4],
                    devices: (0..rand(0.0, 4.0) as usize).map(|_| format!("m{}", rand(0.0, 3.0) as usize)).collect(),
                    racked: rand(0.0, 1.0) < 0.2,
                })
                .collect(),
            holes: (0..rand(0.0, 6.0) as usize)
                .map(|_| Hole {
                    model: format!("m{}", rand(0.0, 3.0) as usize),
                    x: rand(-300.0, 300.0),
                    y: rand(-10.0, 100.0),
                    diameter: rand(0.0, 40.0),
                })
                .collect(),
            blanks: (0..3)
                .map(|i| (rand(0.0, 1.0), Blank { model: format!("m{i}"), room: rand(-5.0, 80.0) }))
                .filter(|(chance, _)| *chance < 0.3)
                .map(|(_, blank)| blank)
                .collect(),
            overrides: (0..3)
                .map(|i| {
                    (
                        rand(0.0, 1.0),
                        Override {
                            model: format!("m{i}"),
                            air: Some(rand(0.0, 5.0)),
                            wall: Some(rand(0.4, 4.0)),
                            vents: Some(rand(0.0, 1.0) < 0.5),
                            cage: Some(rand(0.0, 1.0)),
                        },
                    )
                })
                .filter(|(chance, _)| *chance < 0.3)
                .map(|(_, o)| o)
                .collect(),
        };
        let a = generate(&p, &models);
        for part in &a.parts {
            for solid in [Some(&part.solid), part.holes.as_ref()].into_iter().flatten() {
                well_formed(solid)
                    .and(traced(solid, false))
                    .unwrap_or_else(|e| panic!("case {case}, {:?} {:?}: {e}", part.kind, part.device));
            }
        }
    }
}

/// Every prism has a positive size and real outlines, so the kernel gets no surprises.
fn well_formed(s: &Solid) -> Result<(), String> {
    match s {
        Solid::Extrude { lo, hi, .. } if lo >= hi => Err(format!("prism from {lo} to {hi}")),
        // A lone outline running clockwise is a box drawn from right to left: a piece with no room.
        Solid::Extrude { axis: crate::csg::Axis::Z, contours, .. }
            if contours.len() == 1 && i_overlay::i_shape::float::area::Area::area(contours[0].as_slice()) <= 0.0 =>
        {
            Err("inside-out outline".into())
        }
        Solid::Extrude { contours, .. }
            if contours.is_empty()
                || contours.iter().any(|c| c.len() < 3 || c.iter().flatten().any(|v| !v.is_finite())) =>
        {
            Err("broken outline".into())
        }
        Solid::Loft { rings } if rings.len() < 2 || rings.iter().flatten().flatten().any(|v| !v.is_finite()) => {
            Err("broken loft".into())
        }
        Solid::Union { children } => children.iter().try_for_each(well_formed),
        Solid::Difference { base, cut } => well_formed(base).and(cut.iter().try_for_each(well_formed)),
        Solid::Label { solid, .. } => well_formed(solid),
        _ => Ok(()),
    }
}

/// Every piece of geometry sits under a label, so any face of a part traces back to its code,
/// and labels don't nest, since an outer one would take the inner one's place.
fn traced(s: &Solid, labeled: bool) -> Result<(), String> {
    match s {
        Solid::Extrude { .. } | Solid::Loft { .. } if !labeled => Err("geometry without a label".into()),
        Solid::Label { name, .. } if labeled => Err(format!("label {name} inside another")),
        Solid::Label { solid, .. } => traced(solid, true),
        Solid::Union { children } => children.iter().try_for_each(|c| traced(c, labeled)),
        Solid::Difference { base, cut } => traced(base, labeled).and(cut.iter().try_for_each(|c| traced(c, labeled))),
        _ => Ok(()),
    }
}
