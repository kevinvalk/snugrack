use super::joint::*;
use super::*;
use crate::mesh;
use crate::project::{Blank, Build, Fit, Hole, Override, Rails, Row};
use std::array::from_fn;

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
    rack_on(rows, split, Build::default().bed)
}

/// As [`rack`], on a printer's bed of `bed`.
fn rack_on(rows: &[&[&str]], split: bool, bed: [f64; 3]) -> Assembly {
    let models = models();
    let mut p = Project::default();
    (p.build.split, p.build.bed) = (split, bed);
    p.rows =
        rows.iter().map(|ids| Row { devices: ids.iter().map(|s| s.to_string()).collect(), ..Row::default() }).collect();
    generate(&p, &models)
}

#[test]
fn a_fresh_import_of_the_same_model_keeps_the_export_ids() {
    let export = |id: &str, depth| {
        let mut p = Project::default();
        p.rows[0].devices.push(id.into());
        p.overrides.push(Override { model: id.into(), vents: Some(false), ..Override::default() });
        let models = HashMap::from([(id.to_string(), Device::boxed([150.0, 30.0, depth]))]);
        let a = generate(&p, &models);
        (a.settings, a.rows[0].devices[0].as_ref().unwrap().mark.as_ref().map(|m| m.code.clone()))
    };
    let (settings, mark) = export("first", 120.0);
    // Keep the code stable across builds until the joint itself changes.
    assert_eq!(mark, Some("ZJ00".to_string()));
    assert_ne!(export("first", 121.0).0, settings);
    assert_eq!(export("again", 120.0), (settings, mark));
}

#[test]
fn similar_joints_are_found_across_size_boundaries_and_sorted_by_the_actual_profiles() {
    let mut p = Project::default();
    let mut models = HashMap::new();
    p.rows = [150.0, 151.0, 170.0, 150.1, 150.0]
        .into_iter()
        .enumerate()
        .map(|(i, w)| {
            models.insert(i.to_string(), Device::boxed([w, 30.0, 120.0]));
            Row { devices: vec![i.to_string()], ..Row::default() }
        })
        .collect();
    let a = generate(&p, &models);
    let at = |r: usize| a.rows[r].devices[0].as_ref().unwrap().mark.as_ref().unwrap();
    let mark = at(0);
    assert!(a.warnings.iter().all(|w| !matches!(w.issue, Issue::SharedCode { .. })));
    assert_eq!(mark.similar.iter().map(|m| m.row).collect::<Vec<_>>(), [4, 3, 1]);
    assert_eq!(mark.joint, at(4).joint);
    assert_eq!(mark.code[..1], at(3).code[..1]);
    assert_ne!(mark.code, at(3).code);
    assert_ne!(mark.code[..1], at(1).code[..1]);
    assert!((mark.similar[1].offset.unwrap() - 0.05).abs() < 1e-4);
    assert!(at(2).similar.is_empty());
}

#[test]
fn a_repeated_code_warns_only_when_the_joints_differ() {
    // These two widths give the same four characters on different profiles.
    let devices = [("a", 149.44), ("b", 149.62)].map(|(id, w)| (id.to_string(), Device::boxed([w, 30.0, 120.0])));
    let mut p = Project::default();
    p.rows[0].devices = vec!["a".into(), "b".into()];
    let rack = generate(&p, &HashMap::from(devices));
    let marks = &rack.rows[0].devices;
    let [a, b] = [0, 1].map(|i| marks[i].as_ref().unwrap().mark.as_ref().unwrap());
    assert_eq!(a.code, b.code);
    assert_ne!(a.joint, b.joint);
    assert!(a.similar[0].offset.is_none() && b.similar[0].offset.is_none());
    assert_eq!(rack.warnings.iter().filter(|w| matches!(w.issue, Issue::SharedCode { .. })).count(), 2);
}

#[test]
fn each_faceplate_piece_carries_the_panel_code_beside_its_pairing_codes() {
    fn panel(a: &Assembly, row: usize, device: usize) -> &PanelCode {
        a.rows[row].devices[device].as_ref().unwrap().mark.as_ref().unwrap().panel.as_ref().unwrap()
    }
    fn bounds(solid: &Solid, name: &str) -> (f64, f64) {
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for stroke in solid.find(name) {
            let Solid::Loft { rings } = stroke else { panic!() };
            for &[x, ..] in rings.last().unwrap() {
                lo = lo.min(x);
                hi = hi.max(x);
            }
        }
        assert!(lo < hi, "missing {name}");
        (lo, hi)
    }
    let rows = [&["box", "chamfered"][..], &["chamfered", "box"], &["box", "chamfered"]];
    let a = rack(&rows, true);
    let first = panel(&a, 0, 0);
    assert_eq!(first.id, panel(&a, 0, 1).id);
    assert_eq!(first.id, panel(&a, 2, 0).id);
    assert_ne!(first.id, panel(&a, 1, 0).id);
    assert!(a.warnings.iter().all(|w| !matches!(w.issue, Issue::SharedPanelCode { .. })));
    let cage = |row, device| {
        let part =
            a.parts.iter().find(|p| p.row == row && p.device == Some(device) && p.kind == PartKind::Cage).unwrap();
        serde_json::to_string(&part.solid).unwrap()
    };
    assert_eq!(cage(0, 0), cage(1, 1));
    for part in &a.parts {
        if part.kind == PartKind::Faceplate {
            assert!(bounds(&part.solid, "match mark").0 - bounds(&part.solid, "panel code").1 >= 3.0);
        } else {
            assert!(part.solid.find("panel code").is_empty());
        }
    }
    let joined = rack_on(&rows[..1], false, [512.0; 3]);
    assert_ne!(first.id, panel(&joined, 0, 0).id);
    assert_eq!(panel(&joined, 0, 0).id, panel(&joined, 0, 1).id);
    let faces = joined.parts.iter().filter(|p| p.kind == PartKind::Faceplate).collect::<Vec<_>>();
    assert_eq!(faces.len(), 1);
    let (lo, hi) = bounds(&faces[0].solid, "panel code");
    assert!(hi - lo > 100.0, "missing a column on a shared plate");
}

#[test]
fn dashes_count_faceplate_pieces_from_the_front_left() {
    let rows = [&["chamfered", "chamfered", "chamfered"][..]];
    let a = rack(&rows, true);
    let mut piece = 0;
    for part in &a.parts {
        let dashes = part.solid.prisms("piece position");
        if part.kind != PartKind::Faceplate {
            assert!(dashes.is_empty());
            continue;
        }
        assert_eq!(dashes.len(), 3);
        for (i, (lo, hi, _)) in dashes.iter().enumerate() {
            assert_eq!(hi - lo, if i == piece { 2.0 } else { 1.0 });
            if i > 0 {
                assert_eq!(lo - dashes[i - 1].1, 1.0);
            }
        }
        piece += 1;
    }
    assert_eq!(piece, 3);
    // Two collars share the first print on a wider bed.
    let mixed = rack_on(&rows, false, [300.0, 160.0, 256.0]);
    let positions = mixed.rows[0].devices.iter().flatten().map(|d| {
        let p = d.mark.as_ref().unwrap().panel.as_ref().unwrap();
        (p.piece, p.pieces)
    });
    assert_eq!(positions.collect::<Vec<_>>(), [(1, 2), (1, 2), (2, 2)]);
    let widths = mixed.parts.iter().flat_map(|p| p.solid.prisms("piece position")).map(|(a, b, _)| b - a);
    assert_eq!(widths.collect::<Vec<_>>(), [2.0, 1.0, 2.0, 1.0, 1.0, 2.0]);
    let joined = rack_on(&rows, false, [512.0; 3]);
    assert!(joined.parts.iter().all(|p| p.solid.find("piece position").is_empty()));
}

#[test]
fn a_panel_code_collision_warns_on_both_rows_and_a_narrow_collar_keeps_its_pairing_code() {
    // Both wide panels read F9 even though their openings differ.
    let mut p = Project::default();
    let mut models = HashMap::new();
    p.rows = [143.0, 83.0, 15.0]
        .into_iter()
        .enumerate()
        .map(|(i, width)| {
            models.insert(i.to_string(), Device::boxed([width, 30.0, 100.0]));
            Row { devices: vec![i.to_string()], ..Row::default() }
        })
        .collect();
    let a = generate(&p, &models);
    let warnings = a.warnings.iter().filter(|w| matches!(w.issue, Issue::SharedPanelCode { .. }));
    assert_eq!(warnings.map(|w| w.row).collect::<Vec<_>>(), [Some(0), Some(1)]);
    let narrow = a.rows[2].devices[0].as_ref().unwrap().mark.as_ref().unwrap();
    assert!(narrow.panel.is_none());
    for part in a.parts.iter().filter(|p| p.row == 2 && matches!(p.kind, PartKind::Faceplate | PartKind::Cage)) {
        assert!(part.solid.find("panel code").is_empty() && !part.solid.find("match mark").is_empty());
    }
}

#[test]
fn marks_follow_the_joint_and_the_export_tracks_the_whole_rack() {
    let models = models();
    let mut p = Project::default();
    p.rows[0].devices = vec!["box".into(), "chamfered".into()];
    let marks = |p: &Project| {
        let a = generate(p, &models);
        assert_eq!(a.parts.iter().filter(|part| part.kind == PartKind::Cage).count(), 2);
        [0, 1].map(|i| a.rows[0].devices[i].as_ref().unwrap().mark.as_ref().unwrap().code.clone())
    };
    let [a, b] = marks(&p);
    assert_ne!(a, b);
    let before = generate(&p, &models);
    p.build.vents = false;
    p.build.plate += 0.5;
    p.build.round = false;
    p.build.back += 1.0;
    assert_eq!(marks(&p), [a.clone(), b.clone()]);
    let after = generate(&p, &models);
    assert_ne!(before.settings, after.settings);
    assert_eq!(before.source, after.source);
    p.rows[0].devices.reverse();
    p.build.bed = [512.0; 3];
    p.build.split = false;
    p.fit.rail = 1.0;
    assert_eq!(marks(&p), [b.clone(), a.clone()]);
    p.overrides.push(Override { model: "box".into(), cage: Some(p.fit.cage), ..Override::default() });
    assert_eq!(marks(&p)[1], a);
    p.fit.cage += 0.1;
    let [changed, same] = marks(&p);
    assert_ne!(changed, b);
    assert_eq!(same, a);
    for edit in [
        |p: &mut Project| p.fit.play += 0.1,
        |p: &mut Project| p.fit.preload += 0.1,
        |p: &mut Project| p.fit.strain += 0.1,
        |p: &mut Project| p.fit.collar += 0.1,
        |p: &mut Project| p.build.collar_depth += 1.0,
        |p: &mut Project| p.build.overhang -= 1.0,
    ] {
        let mut next = p.clone();
        edit(&mut next);
        assert_ne!(marks(&next)[1], a);
    }
}

#[test]
fn a_proud_led_does_not_close_the_opening() {
    // A box with a tiny LED standing 0.2 mm proud of its face: the face, not the LED, is the front.
    // In the device frame the frontmost point is at z = 0, so that's the LED; the face is behind it.
    let shift = |by: glam::DVec3| move |t: mesh::Tri| t.map(|p| p + by);
    let mut tris: Vec<mesh::Tri> =
        mesh::cuboid([150.0, 30.0, 100.0]).into_iter().map(shift(glam::DVec3::new(0.0, 0.0, -0.2))).collect();
    tris.extend(mesh::cuboid([2.0, 2.0, 0.2]).into_iter().map(shift(glam::DVec3::new(0.0, 14.0, 0.0))));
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

/// The prisms labeled `name`: from, to, their outlines and the outlines' bounds.
fn prisms(s: &Solid, name: &str) -> Vec<(f64, f64, poly::Contour, (poly::P2, poly::P2))> {
    let each = s.prisms(name).into_iter().flat_map(|(lo, hi, cs)| cs.iter().map(move |c| (lo, hi, c)));
    each.map(|(lo, hi, c)| (lo, hi, c.clone(), poly::bounds(c).unwrap())).collect()
}

/// Every joint is two ribs, one either side of the seam, meeting at it, DEPTH deep and a wall thick, chamfered into
/// the plate, each with a keeper beside it, from the panel's bottom to its top, where a stop closes the slots between
/// them; and a clip left of them, lying on its back, which slides up them to SLIDE short of the stop. Its channel is
/// SQUEEZE narrower than the ribs, its arms each its slot less SLIDE all round but on the rib's face, down to the
/// plate, leaning as the keepers do: the clip can't rock back two millimeters, let alone come off. Its lower end is
/// closed ARM tall, and the ribs start on it. Home, a catch on each rib sits in a groove in each arm, SLIDE off it but
/// where it holds, on its upper face, so both pieces are held down on the clip's end; both meet their faces in
/// nothing but rounds. The ribs' lower ends are narrower than the channel, so the clip slides on. All of it leans in
/// DRAFT at the panel's top and bottom, from the plate's back on.
#[test]
fn joints_are_two_ribs_and_a_clip_that_squeezes_them() {
    use PartKind::*;
    let a = rack(&[&["box", "box"]], true);
    let b = Project::default().build;
    let expect = [
        (Faceplate, Some(0)),
        (Clip, Some(1)),
        (Faceplate, Some(1)),
        (Clip, None),
        (LeftEar, None),
        (Clip, Some(0)),
        (RightEar, None),
        (Cage, Some(0)),
        (Cage, Some(1)),
    ];
    assert_eq!(kinds(&a), expect);
    let whole = [
        (Faceplate, None),
        (Clip, None),
        (LeftEar, None),
        (Clip, Some(0)),
        (RightEar, None),
        (Cage, Some(0)),
        (Cage, Some(1)),
    ];
    assert_eq!(kinds(&rack_on(&[&["box", "box"]], false, [1000.0; 3])), whole);
    // What a joint is made of, in the rack's frame, about a seam: each outline of the prisms labeled `name` that has x
    // as its coordinate `x` (0 or 1), with where it runs from and to, sorted left to right.
    let found = |name: &str, x: usize, seam: f64| -> Vec<(f64, f64, poly::Contour)> {
        let each = a.parts.iter().filter(|p| p.kind != Clip);
        let moved = each.flat_map(|p| {
            let moved = move |c: &poly::Contour| {
                c.iter().map(|&q| from_fn(|i| q[i] + if i == x { p.origin[0] } else { 0.0 })).collect()
            };
            let prisms = p.solid.prisms(name).into_iter();
            prisms.flat_map(move |(lo, hi, cs)| cs.iter().map(move |c| (lo, hi, moved(c))))
        });
        let middle = |c: &poly::Contour| c.iter().map(|q| q[x]).sum::<f64>() / c.len() as f64;
        let mut near: Vec<_> = moved.filter(|(.., c)| (middle(c) - seam).abs() < 12.0).collect();
        near.sort_by(|a, b| middle(&a.2).total_cmp(&middle(&b.2)));
        near
    };
    // Where an outline crosses a height z, sideways.
    let at = |c: &poly::Contour, z: f64| -> Vec<f64> {
        let mut xs: Vec<f64> = poly::crossings(std::slice::from_ref(c), 1, z).into_iter().map(|(x, _)| x).collect();
        xs.sort_by(f64::total_cmp);
        xs
    };
    let back = -b.plate - DEPTH;
    let root = -b.plate - ROOT;
    let nub_end = -b.plate - DEPTH / 2.0;
    let near = |a: f64, b: f64| (a - b).abs() < 1e-3;
    let [(.., (plo, phi))] = prisms(&a.parts[0].solid, "panel")[..] else { panic!("one panel") };
    for clip in a.parts.iter().filter(|p| p.kind == Clip) {
        assert_eq!(clip.bed, Bed::Back);
        let seam = clip.origin[0];
        let [(y0, y1, left), (_, _, right)] = &found("joint rib", 1, seam)[..] else { panic!("two ribs at {seam}") };
        assert!(
            *y0 == plo[1] + ARM && *y1 == phi[1],
            "ribs from {y0} to {y1}, the panel from {} to {}",
            plo[1],
            phi[1]
        );
        let y0 = &plo[1];
        // Each rib's thickness from the seam, at a height.
        let thick = |z: f64| [left, right].map(|c| at(c, z)).map(|xs| xs[xs.len() - 1] - xs[0]);
        for z in [back + 0.01, root - 0.01] {
            assert!(thick(z).iter().all(|&w| near(w, b.wall)), "ribs {:?} thick at {z}", thick(z));
            assert!(near(at(left, z)[1], seam) && near(at(right, z)[0], seam), "the ribs don't meet at the seam");
        }
        assert!(near(left.iter().map(|q| q[0]).fold(0.0, f64::min), back), "ribs to {back}");
        assert!(thick(-b.plate + 0.01)[0] > b.wall + ROOT - 0.05, "no chamfer at the rib's root");
        // The stop closes the slots at the top, as tall as STOP, over both keepers.
        let keepers = found("joint keeper", 1, seam);
        let [(k0, k1, kl), (.., kr)] = &keepers[..] else { panic!("{} keepers", keepers.len()) };
        assert!(k0 == y0 && k1 == y1, "keepers from {k0} to {k1}");
        let stops = found("joint stop", 0, seam);
        let (lo, hi) = poly::bounds(&stops.iter().map(|(.., c)| c.clone()).collect::<Vec<_>>()).unwrap();
        let far = |c: &poly::Contour| c.iter().map(|q| (q[1] - seam).abs()).fold(0.0, f64::max);
        assert!(lo[1] == y1 - STOP && hi[1] == *y1, "a stop from {} to {}", lo[1], hi[1]);
        assert!(
            seam - lo[0] >= far(kl) - b.wall / 2.0 && hi[0] - seam >= far(kr) - b.wall / 2.0,
            "a stop short of the keepers"
        );
        // Its profile is (z, x), about the seam: arms either side of its channel, and its back behind the ribs'.
        let [(c0, c1, ref u, (lo, hi))] = prisms(&clip.solid, "clip")[..] else { panic!("one clip") };
        assert!(c0 == *y0 && c1 == y1 - STOP - SLIDE, "a clip from {c0} to {c1}, the panel from {y0} to {y1}");
        // Its closed end reaches across both ribs, from behind their backs to as near the plate as the arms, up to
        // where the ribs start.
        let [(e0, e1, _, (elo, ehi))] = prisms(&clip.solid, "clip end")[..] else { panic!("one closed end") };
        assert!(e0 == *y0 && e1 == y0 + ARM, "an end from {e0} to {e1}");
        assert!(
            elo[0] < back
                && near(ehi[0], -b.plate - SLIDE)
                && near(ehi[0], hi[0])
                && -elo[1] > b.wall
                && ehi[1] > b.wall,
            "an end {elo:?} to {ehi:?}"
        );
        // The joint's ends lean in DRAFT from the plate's front at the panel's top and bottom, the clip's as the ribs'.
        for solid in [&clip.solid, &a.parts.iter().find(|p| p.kind == Faceplate).unwrap().solid] {
            let ends = solid.prisms("joint draft");
            assert!(!ends.is_empty(), "no draft");
            for (.., ends) in ends {
                let [low, high] = ends else { panic!("{} draft ends", ends.len()) };
                let lean = |c: &poly::Contour, y: f64, z: f64| c.iter().any(|q| near(q[0], y) && near(q[1], z));
                let far = low.iter().map(|q| q[1]).fold(0.0, f64::min);
                let (y0, y1) = (*y0, *y1);
                assert!(
                    far < lo[0] && lean(low, y0 - DRAFT, 1.0) && lean(high, y1 + DRAFT, 1.0),
                    "a draft from elsewhere"
                );
                assert!(lean(low, y0 - DRAFT * far, far), "a draft leaning otherwise");
                assert!(lean(high, y1 + DRAFT * far, far), "a draft leaning otherwise");
            }
        }
        assert!(near(lo[0], back - PLAY - ARM), "its back ends at {}", lo[0]);
        // How far from the seam the keepers' faces are, at a height; and how far an arm is off its keeper, pushed out by
        // the ribs.
        let face = |z: f64| (seam - at(kl, z)[1]).min(at(kr, z)[0] - seam);
        let gap = |z: f64| face(z) - (-at(u, z)[0] + SQUEEZE / 2.0);
        for z in [back + 0.5, root - 0.5] {
            let [outer, inner, ..] = at(u, z)[..] else { panic!("{:?} at {z}", at(u, z)) };
            assert!(near(-2.0 * inner, 2.0 * b.wall - SQUEEZE), "a channel {} wide", -2.0 * inner);
            // SLIDE off the leaning keeper, square to it, is a little more across.
            let across = SLIDE * (SLANT / DEPTH).hypot(1.0);
            let arm = ARM + SLANT * (z - back) / (-b.plate - back) - (across - SLIDE);
            assert!(
                near(inner - outer, arm) && near(gap(z), across),
                "an arm {} thick, {} off at {z}",
                inner - outer,
                gap(z)
            );
        }
        // Each arm follows its slot down to the plate, SLIDE off it, the keeper and the rib's chamfer, and lies on the
        // rib's face; its channel's floor is PLAY behind the ribs' backs.
        assert!((hi[0] + b.plate + SLIDE).abs() < 0.01, "arms end at {}", hi[0]);
        let floor =
            poly::crossings(std::slice::from_ref(u), 0, 0.0).into_iter().map(|(z, _)| z).fold(f64::MIN, f64::max);
        assert!(near(floor, back - PLAY), "a channel's floor at {floor}");
        use i_overlay::i_shape::float::area::Area;
        let area = |s: poly::Shapes| s.concat().iter().map(|c| c.area().abs()).sum::<f64>();
        for (side, rib, keeper) in [(-1.0, left, kl), (1.0, right, kr)] {
            let shape = |c: &poly::Contour| vec![vec![c.clone()]];
            let arm: poly::Contour =
                u.iter().filter(|q| side * q[1] > 0.0).map(|&[z, x]| [z, x + seam + side * SQUEEZE / 2.0]).collect();
            let beyond = poly::rect(
                -100.0,
                (seam + side * b.wall).min(seam + side * 100.0),
                0.0,
                (seam + side * b.wall).max(seam + side * 100.0),
            );
            let chamfer = poly::intersection(&shape(rib), &beyond);
            for (what, near_by) in [
                ("keeper", poly::offset(&shape(keeper), SLIDE - 0.01)),
                ("chamfer", poly::offset(&chamfer, SLIDE - 0.01)),
            ] {
                let into = area(poly::intersection(&shape(&poly::counterclockwise(arm.clone())), &near_by));
                assert!(into < 1e-4, "an arm {into} mm² into its {what}'s SLIDE");
            }
            // The slot: between the rib's face and the keeper's far side, from the ribs' back to the plate.
            let (x0, x1) = (seam + side * b.wall, seam + side * far(keeper));
            let around = poly::rect(back, x0.min(x1), -b.plate, x0.max(x1));
            let slot = poly::difference(&poly::difference(&around, &shape(rib)), &shape(keeper));
            let left_over = area(poly::difference(
                &slot,
                &poly::offset(&shape(&poly::counterclockwise(arm.clone())), SLIDE + 0.02),
            ));
            assert!(left_over < 0.01, "{left_over} mm² of the slot not filled");
        }
        // Rocked back two millimeters, an arm would be in its keeper where that ends.
        assert!(-at(u, back + 2.01)[0] + SQUEEZE / 2.0 > face(back + 0.01), "the clip rocks back");
        // Home, each catch sits in a groove, which opens at the arm's end; both stand out of their faces in nothing
        // but rounds.
        let grooves = prisms(&clip.solid, "clip grooves");
        let nubs = found("joint nub", 0, seam);
        assert_eq!((grooves.len(), nubs.len()), (2, 2));
        let nub_y = y1 - STOP - 3.0;
        // Where the outlines round a nub turn sharply from one segment to the next.
        let kinks = |s: poly::Shapes| {
            let turns = s.concat().into_iter().flat_map(|c| {
                let n = c.len();
                (0..n).map(move |i| {
                    let (a, q, b) = (c[(i + n - 1) % n], c[i], c[(i + 1) % n]);
                    let (u, v) = ([q[0] - a[0], q[1] - a[1]], [b[0] - q[0], b[1] - q[1]]);
                    (q, (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]).to_degrees().abs())
                })
            });
            turns.filter(|(q, turn)| (q[1] - nub_y).abs() < 2.0 && *turn > 45.0).map(|(q, _)| q).collect::<Vec<_>>()
        };
        for ((g0, g1, groove, _), (n0, n1, nub)) in grooves.iter().zip(&nubs) {
            let out = (nub.iter().map(|q| q[0]).sum::<f64>() / nub.len() as f64 - seam).signum();
            let home: poly::Contour = groove.iter().map(|q| [q[0] + seam + out * SQUEEZE / 2.0, q[1]]).collect();
            // The faces the nub and the groove stand on, each where its part has it: pieces are placed to 1/1024 mm.
            let face = if out < 0.0 { at(left, back + 0.01)[0] } else { *at(right, back + 0.01).last().unwrap() };
            let arm_face = seam + out * b.wall;
            // How far each point of the catch that stands out of its rib is from the arm about it: in the groove,
            // nowhere in the arm, and below its tip, where the clip comes from, well off it; on its upper face, which
            // holds the clip, it lies on the arm.
            let home = vec![vec![home]];
            let tip = nub.iter().copied().max_by(|p, q| (out * p[0]).total_cmp(&(out * q[0]))).unwrap();
            let high = out * (tip[0] - face);
            assert!((tip[1] - nub_y).abs() < 0.2 && high > NUB / 2.0 && high < NUB + 1e-9, "a catch {high} high");
            let mut holds = false;
            for &q in nub.iter().filter(|q| out * (q[0] - face) > 0.01) {
                let off = poly::distance(&home, q);
                assert!(poly::inside(&home[0], q) || off < 1e-6, "a catch {off} into the arm at {q:?}");
                assert!(q[1] >= tip[1] || off > SLIDE / 2.0, "a catch only {off} off at {q:?}");
                holds |= q[1] > tip[1] && off < 1e-3;
            }
            assert!(holds, "a catch that doesn't hold the clip");
            assert!(
                *g0 < *n0 && *g1 > -b.plate && near(*n0, nub_end) && *n1 > -b.plate,
                "a groove from {g0} to {g1}, a nub from {n0} to {n1}"
            );
            let beside = |f: f64, d: f64| poly::rect(f.min(f + d), nub_y - 3.0, f.max(f + d), nub_y + 3.0);
            let rib = poly::union(nub, &beside(face, -out));
            let arm = poly::difference(&beside(arm_face, out * 2.0), &home);
            assert_eq!((kinks(rib), kinks(arm)), (vec![], vec![]), "sharp where a nub meets its face");
        }
        // At their lower ends the ribs' faces are chamfered narrower than the channel, so it slides on.
        let leads: Vec<_> = found("joint lead", 0, seam).into_iter().map(|(.., c)| c).collect();
        let from: Vec<f64> = poly::crossings(&leads, 0, y0 + ARM + 0.01).into_iter().map(|(x, _)| x - seam).collect();
        for side in [-1.0, 1.0] {
            let lead = from.iter().any(|x| side * x > 0.0 && side * x < b.wall - SQUEEZE / 2.0 - 0.5);
            assert!(lead, "no lead on the {side} side: {from:?}");
        }
    }
}

/// Webs bridge from each collar's sides to what's beside them, their middles WEB_IN in from the row's top and bottom,
/// or both in by as much as a collar that doesn't reach that far needs to keep their fillets on its wall: to bare
/// plate, out of a joint's clip's way or as far as a device may go, short of the ear's slots; or the next collar. A
/// side with no room for them has none, as beside a joint the row isn't spread out at, or right by the rail.
#[test]
fn collars_are_webbed_to_what_is_beside_them() {
    let b = Project::default().build;
    // Its only sharp corners are buried: in a collar's wall, or at its ends, on bare plate.
    let buried = |solid: &Solid, ring: &poly::Contour, (x0, x1): (f64, f64)| {
        let rings = solid.prisms("collar").into_iter().filter(|(_, hi, _)| *hi == -b.plate);
        let collars: Vec<poly::Contour> = rings.flat_map(|(.., c)| c.to_vec()).collect();
        poly::sharp_corners(std::slice::from_ref(ring))
            .into_iter()
            .all(|q| poly::inside(&collars, q) || (q[0] - x0).min(x1 - q[0]) < 1.0)
    };
    // Beside a joint, on collars whose sides run straight or round, in a row they reach past them in and a taller one.
    let side = poly::rounded_rect(-75.0, 0.0, 75.0, 30.0, 15.0);
    let round = Device::from(mesh::loft(&[(0.0, side.clone()), (-100.0, side)]));
    let models: HashMap<String, Device> = models().into_iter().chain([("round".to_string(), round)]).collect();
    for (id, units) in [("box", 1), ("round", 1), ("box", 2), ("round", 2)] {
        let row = Row { units, devices: vec![id.into(), id.into()], align: Align::Spread, ..Row::default() };
        let a = generate(&Project { rows: vec![row], ..Project::default() }, &models);
        let faceplates: Vec<_> = a.parts.iter().filter(|p| p.kind == PartKind::Faceplate).collect();
        let webs: Vec<_> = faceplates.iter().map(|p| prisms(&p.solid, "collar web")).collect();
        assert_eq!(webs.iter().map(Vec::len).collect::<Vec<_>>(), [0, 2], "{id}");
        let piece = &faceplates[1].solid;
        let [(.., (edge, top))] = prisms(piece, "panel")[..] else { panic!("one panel") };
        let rings: Vec<_> = prisms(piece, "collar").into_iter().filter(|(_, hi, ..)| *hi == -b.plate).collect();
        let [(z_collar, _, ref collar, (face, far))] = rings[..] else { panic!("one collar") };
        let middle = (edge[1] + top[1]) / 2.0;
        // The collar's half towards the joint.
        let half = poly::rect(face[0], -100.0, (face[0] + far[0]) / 2.0, 100.0);
        let (lo, hi) = poly::bounds(&poly::intersection(collar, &half)).unwrap();
        let mut ys = Vec::new();
        for (z0, z1, ring, ([x0, _], [x1, _])) in &webs[1] {
            // WEB thick, halfway between the clip's way and the collar.
            let x = (edge[0] + joint_room(b.wall) + face[0]) / 2.0;
            let across = poly::intersection(ring, &poly::rect(x - 0.01, -100.0, x + 0.01, 100.0));
            let (lo, hi) = poly::bounds(&across).unwrap();
            assert!((hi[1] - lo[1] - WEB).abs() < 2.0 * poly::RESOLUTION, "{id}: {} thick", hi[1] - lo[1]);
            ys.push((lo[1] + hi[1]) / 2.0);
            // Off the collar, it's more than its straight strip: it meets the collar's side in fillets.
            let off = |s: &poly::Shapes| {
                let rest = poly::difference(s, collar);
                let edges = rest.iter().flatten().flat_map(|c| c.iter().zip(c.iter().cycle().skip(1)));
                edges.map(|(p, q)| p[0] * q[1] - q[0] * p[1]).sum::<f64>() / 2.0
            };
            let strip = poly::rect(*x0, lo[1], *x1, hi[1]);
            let fillets = off(&vec![vec![ring.clone()]]) - off(&strip);
            assert!(fillets > 0.2 * ROUND * ROUND, "{id}: {fillets} mm² of fillets");
            assert!(buried(piece, ring, (*x0, *x1)), "{id}: {:?}", poly::sharp_corners(std::slice::from_ref(ring)));
            // Into the plate and the collar's wall, clear of the clip, and WEB_HEIGHT off the plate, short of the
            // collar's end.
            assert!(
                *z1 > -b.plate && *x1 > face[0] && *x0 > edge[0] + joint_room(b.wall) - poly::RESOLUTION,
                "from {x0}, {} past the clip",
                *x0 - edge[0]
            );
            assert!(*z0 == -b.plate - WEB_HEIGHT && *z0 > z_collar, "{z0} deep");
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
    // One piece with ears: beside each ear, where the row leaves room, and between the collars.
    // A collar that's nearly as tall as the panel, its sides leaning a few steps of the grid, takes them too.
    let models =
        HashMap::from([("box", 30.0), ("tall", 31.0)].map(|(id, h)| (id.into(), Device::boxed([150.0, h, 100.0]))));
    for (ids, align, count) in
        [(["box", "box"], Align::Spread, 6), (["box", "box"], Align::Left, 4), (["tall", "tall"], Align::Spread, 6)]
    {
        let devices = ids.map(String::from).to_vec();
        let row = Row { devices, left: Side::Ear, right: Side::Ear, align, ..Row::default() };
        let p = Project { rows: vec![row], build: Build { split: false, bed: [1000.0; 3], ..b }, ..Project::default() };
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

#[test]
fn separate_ears_are_webbed_from_the_joint_to_the_rail() {
    let mut p = Project::default();
    p.rows[0].devices.push("box".into());
    p.rows.push(Row::default());
    p.fit.rail = 1.0;
    let b = p.build;
    let a = generate(&p, &models());
    let end = a.panel.rail_opening / 2.0 - p.fit.rail - 1.0;
    let offset = (U - PANEL_GAP) / 2.0 - WEB_IN;
    let near = |x: f64, expected: f64| assert!((x - expected).abs() < 1e-3, "{x} instead of {expected}");
    for kind in [PartKind::LeftEar, PartKind::RightEar] {
        let ear = a.parts.iter().find(|part| part.kind == kind).unwrap();
        let webs = prisms(&ear.solid, "ear web");
        assert_eq!(webs.len(), 2, "{kind:?}");
        for ((z0, z1, _, ([x0, y0], [x1, y1])), y) in webs.into_iter().zip([-offset, offset]) {
            let (inner, outer) = if kind == PartKind::LeftEar { (-x1, -x0) } else { (x0, x1) };
            near(inner, joint_room(b.wall));
            near(ear.origin[0].abs() + outer, end);
            near((y0 + y1) / 2.0, y);
            near(y1 - y0, WEB);
            assert!(z0 == -b.plate - WEB_HEIGHT && z1 > -b.plate);
        }
    }
    // A blank plate stays flat. An ear just wide enough for the joint has no room for webs either.
    assert!(a.parts.iter().find(|p| p.row == 1).unwrap().solid.find("ear web").is_empty());
    let row = Row { devices: vec!["box".into()], align: Align::Left, ..Row::default() };
    let tight = generate(&Project { rows: vec![row], ..Project::default() }, &models());
    let left = tight.parts.iter().find(|p| p.kind == PartKind::LeftEar).unwrap();
    assert!(left.solid.find("ear web").is_empty());
}

/// A full-height seam needs an overhang of at most 55° on both slopes. The same gap on each slope, at the tip
/// and at the two closed ends lets the tongue seat and limits movement both through the plate and along the seam.
#[test]
fn the_seams_tongue_and_groove_match() {
    for (units, plate, overhang) in [(1, 3.0, 30.0), (1, 2.0, 45.0), (2, 3.0, 55.0), (4, 4.0, 75.0)] {
        let mut p = Project::default();
        p.build.plate = plate;
        p.build.overhang = overhang;
        p.rows = vec![Row { units, devices: vec!["box".into(), "box".into()], ..Row::default() }];
        let a = generate(&p, &models());
        let panels: Vec<_> = a.parts.iter().filter(|part| part.kind == PartKind::Faceplate).collect();
        let lean = 1.0 / overhang.min(55.0).to_radians().tan();
        let profile = |part: &Part, name: &str, right: bool| {
            let [(.., (lo, hi))] = prisms(&part.solid, "panel")[..] else { panic!("one panel") };
            let edge = if right { hi[0] } else { lo[0] };
            let [(bottom, top, shape)] = part.solid.prisms(name)[..] else { panic!("one {name}") };
            let mut sides = poly::crossings(shape, 0, edge);
            sides.sort_by(|a, b| a.0.total_cmp(&b.0));
            let [(back, rise), (front, fall)] = sides[..] else { panic!("two slopes on {name}") };
            assert!((rise - lean).abs() < 1e-9 && (fall + lean).abs() < 1e-9, "{overhang}°: {sides:?}");
            let reach = poly::bounds(shape).unwrap().1[1] - edge;
            assert!(front < 0.0 && front - back - 2.0 * reach * lean >= plate / 4.0 - 1e-9);
            (bottom, top, reach, back, front)
        };
        let (y0, y1, reach, back, front) = profile(panels[0], "tongue", true);
        let (lo, hi, depth, rear, face) = profile(panels[1], "groove", false);
        let half = (units as f64 * U - PANEL_GAP) / 2.0;
        assert!(lo > -half + ARM && hi < half);
        assert!(y1 - y0 >= 2.0 * half - 8.0 - 1e-9);
        assert!((reach - TONGUE.min(0.375 * plate / lean)).abs() < 1e-9);
        let normal = lean.hypot(1.0);
        for gap in [y0 - lo, hi - y1, depth - reach, (back - rear) / normal, (face - front) / normal] {
            assert!((gap - TONGUE_GAP).abs() < 1e-9, "{overhang}°: {gap} mm");
        }
    }
}

/// A split row of two with clipped-on ears is its collars and, either side of each of its three joints but the ears',
/// its rib, the clip's arm and a millimeter.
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
    let joints = 4.0 * joint_room(Project::default().build.wall);
    // To the hair an offset outline lands off its grid.
    assert!((a.rows[0].width - collars - joints).abs() < 1e-3, "{} mm", a.rows[0].width - collars);
}

#[test]
fn rows_stack_downwards_and_problems_are_reported_where_they_are() {
    let a = rack(&[&["box"], &["box", "tall", "gone"]], true);
    let y = |r: usize| a.rows[r].devices[0].as_ref().unwrap().matrix[13];
    assert!(y(1) < y(0) - 30.0);
    assert_eq!(a.warnings.len(), 2, "{:?}", a.warnings);
    assert!(matches!(a.warnings[0], Warning { row: Some(1), device: Some(1), issue: Issue::TooTall { .. } }));
    assert_eq!(
        a.warnings[1],
        Warning { row: Some(1), device: Some(2), issue: Issue::MissingModel { id: "gone".into() } }
    );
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
    let edge = 482.6 / 2.0;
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
    for a in [rack(&[&["box"]], true), design([72.0, 30.0, 100.0]), design([82.0, 20.0, 30.0])] {
        assert!(a.warnings.is_empty() && parts(&a, "latch nub") == 8, "{:?}", a.warnings);
        // Even on a narrow device the tab needs a millimeter of wall between it and each tongue cut.
        let cage = &a.parts.iter().find(|p| p.kind == PartKind::Cage).unwrap().solid;
        let ([_, left], [_, right]) = poly::bounds(&cage.profiles("tab")).unwrap();
        let cuts = prisms(cage, "tongue cut");
        assert_eq!(cuts.len(), 4);
        for (_, _, _, ([_, lo], [_, hi])) in cuts {
            assert!(lo >= right + 1.0 - 1e-6 || hi <= left - 1.0 + 1e-6, "a tongue cut from {lo} to {hi}");
        }
    }
}

#[test]
fn a_skipped_device_does_not_hide_the_next_plates_posts() {
    let models = HashMap::from(["a", "b"].map(|id| (id.into(), Device::boxed([80.0, 20.0, 60.0]))));
    let mut p = Project::default();
    p.build.split = false;
    p.build.bed = [500.0, 500.0, 60.0];
    p.blanks.push(Blank { model: "b".into(), front: 80.0, back: 0.0, left: 0.0, right: 0.0 });
    p.rows[0].devices = vec!["missing".into(), "a".into(), "b".into()];
    let a = generate(&p, &models);
    let plates = a.parts.iter().filter(|part| part.kind == PartKind::Faceplate);
    assert_eq!(plates.map(|part| part.device).collect::<Vec<_>>(), [Some(1), Some(2)]);
    assert!(
        a.warnings
            .iter()
            .any(|w| w.device == Some(2) && matches!(w.issue, Issue::TooBig { part: PartKind::Faceplate, .. }))
    );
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
    let a = fit(rows);
    let need = a.rows[0].width + 0.01;
    assert!((a.panel.rail_opening - need).abs() < 1e-6, "{} for {need}", a.panel.rail_opening);
}

/// A device standing on its own takes as many whole units as it's tall, give or take UNIT_SLACK, so a switch on
/// its feet is 1U still: centered, on the bottom of its units, its front at the panel's, and nothing is printed
/// for it. Its width goes between the rails, so a fitted rack is as wide as that or its widest panel needs, and a 19"
/// rack when that's up to a centimeter narrower than one.
#[test]
fn a_device_with_its_own_ears_takes_its_units() {
    let mut models = models();
    models.insert("switch".into(), Device::boxed([442.4, 44.9, 285.6]));
    models.insert("2u".into(), Device::boxed([442.4, 88.0, 285.6]));
    models.insert("small".into(), Device::boxed([325.0, 43.7, 200.0]));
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
    let wide = Issue::TooWide { width: 442.4, room: 222.25 };
    assert_eq!(generate(&p, &models).warnings, [Warning { row: Some(0), device: Some(0), issue: wide }]);
    p.rack = RackWidth::Fit;
    let fitted = |p: &Project| generate(p, &models).panel.rail_opening;
    assert_eq!(fitted(&p), 450.85);
    p.rows = vec![row("small", true)];
    assert!((fitted(&p) - 325.01).abs() < 1e-9, "{}", fitted(&p));
    let four = Row { devices: vec!["box".into(); 4], ..Row::default() };
    let panel = fitted(&Project { rows: vec![four.clone()], ..p.clone() });
    p.rows = vec![row("switch", true), four];
    assert!(panel > 442.41 && fitted(&p) == panel, "{} for {panel}", fitted(&p));
    // With its model gone, it takes a unit.
    p.rows = vec![Row { units: 3, ..row("gone", true) }];
    assert_eq!(generate(&p, &models).rows[0].units, 1);
}

#[test]
fn coverage_moves_only_the_outer_edges_of_the_panels() {
    let models = models();
    let row = Row { devices: vec!["box".into()], left: Side::Ear, right: Side::BoltedEar, ..Row::default() };
    let mut p = Project { rows: vec![row], ..Project::default() };
    for rack in [RackWidth::Inch10, RackWidth::Inch19, RackWidth::Fit, RackWidth::Custom { rail_opening: 338.0 }] {
        p.rack = rack;
        p.rails = Rails { width: 21.0, full: false };
        let standard = generate(&p, &models);
        p.rails.full = true;
        let full = generate(&p, &models);
        assert_eq!(standard.panel.rail_opening, full.panel.rail_opening);
        assert_eq!(standard.panel.hole_spacing, full.panel.hole_spacing);
        assert_eq!(full.panel.width, standard.panel.rail_opening + 42.0);
        assert_eq!(standard.rows[0].seams, full.rows[0].seams);
        for (old, new) in standard.parts.iter().zip(&full.parts) {
            assert_eq!(old.origin, new.origin);
            assert_eq!(prisms(&old.solid, "ear slots"), prisms(&new.solid, "ear slots"));
        }
        let panels = full
            .parts
            .iter()
            .flat_map(|part| prisms(&part.solid, "panel").into_iter().map(|(.., ([x0, _], [x1, _]))| x1 - x0));
        assert!((panels.sum::<f64>() - full.panel.width).abs() < 0.002);
    }
}

#[test]
fn machined_ears_fit_the_rails_and_follow_the_device() {
    let models = models();
    let ears = RackEars {
        model: "tall".into(),
        enabled: true,
        fdm: false,
        thickness: 3.0,
        radius: 2.5,
        first: 20.0,
        pitch: 30.0,
        row_spacing: 0.0,
        offset: 0.0,
        bore: 4.5,
        flat: true,
        countersink: 8.4,
        head: 4.0,
        pad_depth: 0.0,
        pad_width: 9.0,
        pad_length: 0.0,
        pad_radius: 0.0,
    };
    let row = Row { devices: vec![ears.model.clone()], racked: true, ..Row::default() };
    let mut p = Project { rack: RackWidth::Fit, rows: vec![row.clone(), row], ears: vec![ears], ..Project::default() };
    p.fit.rail = 1.0;
    p.build.bed = [1.0; 3];
    p.build.plate = 4.0;
    let a = generate(&p, &models);
    assert_eq!(a.warnings, []);
    assert_eq!(a.parts.len(), 4);
    assert!((a.panel.rail_opening - 164.51).abs() < 1e-8);
    for (i, part) in a.parts.iter().enumerate() {
        let middle = -U * (1.0 + 2.0 * part.row as f64);
        assert_eq!(part.origin, [if i % 2 == 0 { -75.0 } else { 75.0 }, middle, -1.0]);
        assert_eq!(part.bed, Bed::Mill);
        assert_eq!(part.device, Some(0));
        let device = a.rows[part.row].devices[0].as_ref().unwrap();
        assert_eq!(device.origin[2], part.origin[2] + models["tall"].profile.face);
        assert_eq!(part.origin[2] - p.ears[0].thickness, -p.build.plate);
        assert!((device.origin[1] + 25.0 - middle).abs() < 1e-8);
        assert_eq!(serde_json::to_string(&part.solid).unwrap(), serde_json::to_string(&a.parts[0].solid).unwrap());
        well_formed(&part.solid).unwrap();
        traced(&part.solid, false).unwrap();
        let slots = prisms(&part.solid, "ear slots");
        assert_eq!(slots.len(), 4);
        let holes = part.solid.find("device hole");
        assert_eq!(holes.len(), 2);
        for (hole, x) in holes.into_iter().zip([20.0, 50.0]) {
            let Solid::Revolve { contour, at } = hole else { panic!("expected a round bore") };
            assert_eq!(*at, [x, 0.0]);
            assert_eq!(contour[1][0], 2.25);
            assert_eq!(contour[2][0], 2.25);
        }
        for ((.., ([y0, z0], [y1, z1])), y) in slots.iter().zip([38.1, 6.35, -6.35, -38.1]) {
            assert!(((y0 + y1) / 2.0 - y).abs() < 1e-8);
            assert!((z0 + z1 + 150.0 - a.panel.hole_spacing).abs() < 1e-8);
        }
    }

    p.rows.pop();
    let mut print = p.clone();
    print.ears[0].fdm = true;
    let a = generate(&print, &models);
    let b = a.rows[0].bracket.unwrap();
    assert!((b.rib - 4.005).abs() < 1e-8 && b.chamfer == b.rib);
    assert_eq!(a.warnings.len(), 2);
    for (part, warning) in a.parts.iter().zip(&a.warnings) {
        assert_eq!(part.bed, Bed::Side);
        assert_eq!(prisms(&part.solid, "arm ribs").len(), 2);
        let Issue::TooBig { part: kind, size, .. } = warning.issue else { panic!("expected a bed warning") };
        assert_eq!(kind, part.kind);
        assert_eq!(size[2], 2.0 * U - PANEL_GAP);
        well_formed(&part.solid).unwrap();
    }
    // On wide rails, screw access limits both the sloping ribs and the length of the inside chamfer.
    print.rack = RackWidth::Inch19;
    print.build.bed = [256.0; 3];
    print.ears[0].offset = 15.0;
    let a = generate(&print, &models);
    assert_eq!(a.warnings, []);
    let b = a.rows[0].bracket.unwrap();
    assert!((b.rib - 21.05).abs() < 1e-8 && b.chamfer == 12.0);

    p.rack = RackWidth::Custom { rail_opening: 163.0 };
    let rejected = |p: &Project, issue| {
        let a = generate(p, &models);
        assert!(a.parts.is_empty() && a.rows[0].devices[0].is_some());
        assert_eq!(a.warnings, [Warning { row: Some(0), device: Some(0), issue }]);
    };
    let fitted = generate(&p, &models);
    assert_eq!(fitted.warnings, []);
    let bracket = fitted.rows[0].bracket.unwrap();
    assert_eq!((bracket.thickness, bracket.radius), (2.25, 2.5));
    assert_eq!(fitted.parts[0].origin[2], 2.25 - p.build.plate);
    assert_eq!(p.ears[0].thickness, 3.0);
    p.ears[0].head = 6.0;
    rejected(&p, Issue::EarClearance { need: 6.75, room: 6.5 });
    p.ears[0].flat = false;
    let restored = generate(&p, &models);
    assert_eq!(restored.parts.len(), 2);
    assert_eq!(restored.rows[0].bracket.unwrap().thickness, 3.0);
    p.ears[0].first = 9.0;
    let tight = generate(&p, &models).rows[0].bracket.unwrap();
    assert_eq!((tight.thickness, tight.radius), (3.0, 1.3));
    p.ears[0].first = 20.0;
    p.ears[0].row_spacing = 5.0;
    rejected(&p, Issue::EarRows { min: 8.9 });
    p.ears[0].row_spacing = 0.0;
    p.ears[0].countersink = 11.0;
    assert_eq!(generate(&p, &models).rows[0].bracket.unwrap().thickness, 3.5);
    p.ears[0].countersink = 4.5;
    rejected(&p, Issue::EarSink { min: 4.7 });
    p.ears[0].countersink = 8.4;
    p.ears[0].pitch = 5.0;
    rejected(&p, Issue::EarPitch { min: 8.9 });
    p.ears[0].pad_depth = 1.0;
    p.ears[0].pad_width = 4.0;
    rejected(&p, Issue::EarPadWidth { min: 5.5 });
    p.ears[0].pad_depth = -1.0;
    rejected(&p, Issue::EarPads);
    p.ears[0].enabled = false;
    let bare = generate(&p, &models);
    assert!(bare.parts.is_empty() && bare.warnings.is_empty());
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
    let hole =
        |x: f64, y: f64, width, height| Hole { model: "box".into(), x: x - o[0], y: y - U - o[1], width, height };
    p.holes = vec![hole(0.0, 20.0, 10.0, 10.0), hole(seam, 10.0, 6.0, 12.0), hole(seam + 5.5, 25.0, 10.0, 4.0)];
    let a = generate(&p, &models());
    let holes = |part: &Part| part.holes.as_ref().map_or(Vec::new(), |holes| prisms(holes, "cable holes"));
    let cut: Vec<_> = a.parts.iter().map(|part| (part.kind, holes(part))).collect();
    let cut: Vec<_> = cut.into_iter().filter(|(kind, _)| *kind != PartKind::Clip).collect();
    let [(PartKind::Faceplate, ref mine), (PartKind::LeftEar, ref ear), (PartKind::RightEar, ref none), _] = cut[..]
    else {
        panic!("{:?}", kinds(&a))
    };
    assert_eq!((mine.len(), ear.len(), none.len()), (3, 2, 0));
    let near = |a: f64, b: f64| (a - b).abs() < 0.01;
    for (hole, (.., outline, (lo, hi))) in p.holes.iter().zip(mine) {
        assert!(near((hi[0] - lo[0]) / 2.0, hole.width / 2.0) && near((hi[1] - lo[1]) / 2.0, hole.height / 2.0));
        let r = hole.width.min(hole.height) / 2.0;
        for &[x, y] in outline {
            let dx = (x - (lo[0] + hi[0]) / 2.0).abs() - (hole.width / 2.0 - r);
            let dy = (y - (lo[1] + hi[1]) / 2.0).abs() - (hole.height / 2.0 - r);
            assert!(near(dx.max(0.0).hypot(dy.max(0.0)), r));
        }
    }
    let (z0, z1, _, (lo, hi)) = &mine[0];
    let [x, y, _] = a.parts[0].origin;
    assert!(
        near(x + lo[0], -5.0) && near(x + hi[0], 5.0) && near(y + lo[1], 15.0 - U) && near(y + hi[1], 25.0 - U),
        "{lo:?} {hi:?} from {x}, {y}"
    );
    assert!(*z0 < Project::default().build.z_collar() && *z1 > 0.0, "{z0} to {z1}");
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
    for (was, is) in [(&a.parts[0], &left.parts[0]), (&a.parts[5], &left.parts[5])] {
        assert!(same(was, is) && near(is.origin[0], was.origin[0] + shift), "{:?} moved to {:?}", was.kind, is.origin);
    }
    // The ears make up for it.
    assert!(!same(&a.parts[2], &left.parts[2]) && !same(&a.parts[4], &left.parts[4]));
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
    let left_out = |i| Warning { row: Some(0), device: Some(i), issue: Issue::NoOutline };
    assert_eq!(a.warnings, [left_out(0), left_out(1)]);
    assert!(a.rows[0].devices.iter().all(Option::is_none) && a.parts.iter().all(|p| p.device.is_none()));
}

#[test]
fn rail_clearance_sets_collar_position_and_fitted_width() {
    let device = Device::boxed([150.0, 30.0, 100.0]);
    let row =
        Row { devices: vec!["box".into()], left: Side::Ear, right: Side::Ear, align: Align::Left, ..Row::default() };
    let mut p = Project { rows: vec![row], ..Project::default() };
    let edge = device.fit(p.settings("box")).unwrap().reach()[0];
    let models = HashMap::from([("box".to_string(), device)]);
    let center = |p: &Project| generate(p, &models).rows[0].devices[0].as_ref().unwrap().matrix[12];
    for gap in [0.0, 1.0, 2.0, 3.5] {
        p.fit.rail = gap;
        assert!((center(&p) - edge + 450.85 / 2.0 - gap).abs() < 1e-6, "{gap}");
        let a = generate(&Project { rack: RackWidth::Fit, ..p.clone() }, &models);
        assert!((a.panel.rail_opening - a.rows[0].width - 2.0 * gap - 0.01).abs() < 1e-6, "{gap}");
    }
    // With room for cables on its left, the cage's end is there still, and the device that much further in.
    let blanks = vec![Blank { model: "box".into(), front: 0.0, back: 0.0, left: 40.0, right: 0.0 }];
    let roomy = center(&Project { blanks, ..p.clone() });
    assert!((roomy - center(&p) - 40.0).abs() < 1e-3, "{roomy} after {}", center(&p));
}

/// An ear that's part of the row makes the end pieces reach the panel's edge, with no joint.
#[test]
fn ears_join_the_row_or_clip_on() {
    use PartKind::*;
    let mut p = Project { rows: vec![Row { devices: vec!["box".into()], ..Row::default() }], ..Project::default() };
    p.rows[0].left = Side::Ear;
    assert_eq!(
        kinds(&generate(&p, &models())),
        [(Faceplate, Some(0)), (Clip, None), (RightEar, None), (Cage, Some(0))]
    );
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
            rails: Rails { width: 14.0 + f64::from(case % 10), full: case % 2 == 0 },
            build: Build {
                split: rand(0.0, 1.0) < 0.5,
                bed: [rand(50.0, 400.0), rand(50.0, 400.0), rand(10.0, 400.0)],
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
                    width: rand(0.0, 40.0),
                    height: rand(0.0, 40.0),
                })
                .collect(),
            blanks: (0..3)
                .map(|i| {
                    (
                        rand(0.0, 1.0),
                        Blank {
                            model: format!("m{i}"),
                            front: rand(-5.0, 80.0),
                            back: rand(-5.0, 60.0),
                            left: rand(-5.0, 60.0),
                            right: rand(-5.0, 60.0),
                        },
                    )
                })
                .filter(|(chance, _)| *chance < 0.3)
                .map(|(_, blank)| blank)
                .collect(),
            ears: Vec::new(),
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

/// Where a keeper comes out of the wall of a collar beside it, they meet in rounds, joined in 2D: off both, the rounds
/// are more than the strip of keeper they start from, and their own corners are all buried in one or the other.
#[test]
fn keepers_come_out_of_collars_in_rounds() {
    let b = Project::default().build;
    let side = poly::rounded_rect(-75.0, 0.0, 75.0, 30.0, 15.0);
    let round = Device::from(mesh::loft(&[(0.0, side.clone()), (-100.0, side)]));
    let models: HashMap<String, Device> = models().into_iter().chain([("round".to_string(), round)]).collect();
    let far = 2.0 * b.wall + ARM + SLANT + SLIDE;
    for id in ["box", "round"] {
        let row = Row { devices: vec![id.into(), id.into()], align: Align::Left, ..Row::default() };
        let a = generate(&Project { rows: vec![row], ..Project::default() }, &models);
        for piece in a.parts.iter().filter(|p| p.kind == PartKind::Faceplate) {
            let [(.., (lo, hi))] = prisms(&piece.solid, "panel")[..] else { panic!("one panel") };
            let rings = piece.solid.prisms("collar").into_iter().filter(|(_, hi, _)| *hi == -b.plate);
            let collars: Vec<poly::Contour> = rings.flat_map(|(.., c)| c.to_vec()).collect();
            let rounds = prisms(&piece.solid, "keeper rounds");
            assert!(!rounds.is_empty(), "{id}: no rounds");
            for (z0, z1, ring, (rlo, _)) in &rounds {
                assert!(*z0 == -b.plate - DEPTH && *z1 > -b.plate, "{id}: from {z0} to {z1}");
                // The keeper beside the seam nearest.
                let seam = if rlo[0] - lo[0] < hi[0] - rlo[0] { lo[0] } else { hi[0] };
                let (k0, k1) = ((seam - far).min(seam + far), (seam - far).max(seam + far));
                let keeper = poly::difference(
                    &poly::rect(k0, lo[1], k1, hi[1]),
                    &poly::rect(seam - far + b.wall, lo[1], seam + far - b.wall, hi[1]),
                );
                let both = poly::union(&keeper, &collars);
                let off = poly::difference(ring, &both);
                let area: f64 = off
                    .iter()
                    .flatten()
                    .map(|c| {
                        c.iter().zip(c.iter().cycle().skip(1)).map(|(p, q)| p[0] * q[1] - q[0] * p[1]).sum::<f64>()
                            / 2.0
                    })
                    .sum();
                assert!(area > 0.2 * ROUND * ROUND, "{id}: {area} mm² of rounds");
                let buried = |q: poly::P2| poly::inside(&both.concat(), q) || poly::distance(&both, q) < 1e-3;
                let sharp = poly::sharp_corners(std::slice::from_ref(ring));
                let bare: Vec<_> = sharp.into_iter().filter(|&q| !buried(q)).collect();
                assert!(bare.is_empty(), "{id}: {bare:?}");
            }
        }
    }
}

/// A part fits the bed as it is, turned, or across it at an angle, and not when it's taller than the bed.
#[test]
fn parts_fit_the_bed_turned_or_across_it() {
    let bed = [256.0; 3];
    assert!(fits([256.0, 256.0, 256.0], bed) && fits([250.0, 100.0, 10.0], [200.0, 256.0, 20.0]));
    // Along the diagonal, a 300 mm stick 20 wide has its corners 241 mm out, a 350 mm one 278.
    assert!(fits([300.0, 20.0, 10.0], bed) && !fits([350.0, 20.0, 10.0], bed));
    // A 120 by 10 stick fits a 100 mm square across, its corners at 96 mm; 140 by 10, at 103, doesn't.
    assert!(fits([10.0, 120.0, 1.0], [100.0; 3]) && !fits([10.0, 140.0, 1.0], [100.0; 3]));
    // A square no way fits a smaller one, and nothing fits a bed lower than it is.
    assert!(!fits([101.0, 101.0, 1.0], [100.0; 3]) && !fits([10.0, 10.0, 257.0], bed));
}

/// Split, every device's share is a piece of its own, whatever the bed. Otherwise neighbors share one, with no
/// joint between them, as long as it fits the bed, and get a joint where it doesn't. The devices sit where they do
/// either way.
#[test]
fn faceplates_are_as_few_pieces_as_fit_the_bed() {
    let count = |a: &Assembly, kind: PartKind| a.parts.iter().filter(|p| p.kind == kind).count();
    let pieces = |split: bool, bed: [f64; 3]| {
        let a = rack_on(&[&["chamfered", "chamfered"]], split, bed);
        assert_eq!(a.warnings, [], "{split} on {bed:?}");
        // A clip per joint: one for each clipped-on ear, and one between pieces.
        assert_eq!(count(&a, PartKind::Clip), count(&a, PartKind::Faceplate) + 1, "{split} on {bed:?}");
        let mut seams: Vec<_> = a.parts.iter().filter(|p| p.kind == PartKind::Clip).map(|p| p.origin[0]).collect();
        seams.sort_by(f64::total_cmp);
        assert_eq!(a.rows[0].seams, seams);
        let at: Vec<_> = a.rows[0].devices.iter().map(|d| d.as_ref().unwrap().origin).collect();
        (count(&a, PartKind::Faceplate), at)
    };
    let (big, small) = ([1000.0; 3], [200.0, 200.0, 256.0]);
    let all = [pieces(false, big), pieces(false, small), pieces(true, big), pieces(true, small)];
    assert_eq!(all.each_ref().map(|(n, _)| *n), [1, 2, 2, 2]);
    assert!(all.iter().all(|(_, at)| *at == all[0].1), "{all:?}");
}

/// A part bigger than the bed, here a cage longer than the bed is high, and a faceplate piece too wide for it even
/// across, is a problem of its device's, with its size as it prints; when everything fits, there's none. A new rack's
/// empty row is one plate, which isn't checked.
#[test]
fn a_part_bigger_than_the_bed_says_so() {
    assert_eq!(generate(&Project::default(), &HashMap::new()).warnings, []);
    assert_eq!(rack_on(&[&["box"]], true, [400.0, 400.0, 200.0]).warnings, []);
    let a = rack_on(&[&["box"]], true, [400.0, 400.0, 60.0]);
    let [Warning { row: Some(0), device: Some(0), issue: Issue::TooBig { part: PartKind::Cage, size, bed, .. } }] =
        a.warnings[..]
    else {
        panic!("{:?}", a.warnings)
    };
    assert!(size[2] > 100.0 && size[2] < 120.0 && bed == [400.0, 400.0, 60.0], "{size:?}");
    let a = rack_on(&[&["box"]], true, [150.0, 150.0, 256.0]);
    let wide = a.warnings.iter().find_map(|w| match w.issue {
        Issue::TooBig { part: PartKind::Faceplate, size, .. } if w.device == Some(0) => Some(size),
        _ => None,
    });
    let b = Build::default();
    // The collar's raised letters count against the bed and must leave room for the next row.
    let plate = a.parts.iter().find(|p| p.kind == PartKind::Faceplate).unwrap();
    let Solid::Loft { rings } = plate.solid.find("match mark")[0] else { panic!() };
    let bottom = rings.last().unwrap()[0][1];
    let rim = plate.solid.profiles("collar");
    let top = poly::bounds(&rim).unwrap().1[1].max((U - PANEL_GAP) / 2.0);
    let height = top - bottom;
    assert!(height > U - PANEL_GAP && height <= U - PANEL_GAP + RELIEF + poly::RESOLUTION + 1e-6);
    assert!(wide.is_some_and(|s| s[0] > 150.0 && s[1] == height && s[2] == b.plate + b.collar_depth), "{wide:?}");
    // A row's clips are all alike, and say so once.
    let a = rack_on(&[&["box", "box"]], true, [400.0, 400.0, 10.0]);
    let clips = a.warnings.iter().filter(|w| matches!(w.issue, Issue::TooBig { part: PartKind::Clip, .. }));
    assert_eq!(clips.count(), 1, "{:?}", a.warnings);
}

#[test]
fn lettering_keeps_the_panel_identity_and_rack_fit() {
    let mut p = Project::default();
    p.rows[0].devices.push("box".into());
    let models = HashMap::from([("box".to_string(), Device::boxed([104.0, 30.0, 100.0]))]);
    let a = generate(&p, &models);
    let mark = a.rows[0].devices[0].as_ref().unwrap().mark.as_ref().unwrap();
    // We identify the joint and the panel before adding either inscription.
    assert_eq!(mark.code, "PE36");
    assert_eq!(mark.panel.as_ref().unwrap().code, "M4");
    assert_eq!(a.rows[0].units, 1);
    let plate = a.parts.iter().find(|p| p.kind == PartKind::Faceplate).unwrap();
    let (_, top) = poly::bounds(&plate.solid.profiles("panel")).unwrap();
    assert_eq!(top[1], (U - PANEL_GAP) / 2.0);
}

/// Full IDs from existing parts. A different toolchain must still recognize the joint on a printed cage.
#[test]
fn printed_codes_survive_rebuilding_a_split_panel_and_a_blank() {
    let split = rack(&[&["box", "chamfered"]], true);
    let mut p = Project::default();
    p.rows[0].devices.push("box".into());
    p.blanks.push(Blank { model: "box".into(), front: 10.0, back: 0.0, left: 0.0, right: 0.0 });
    let blank = generate(&p, &models());
    for (a, i, joint, panel) in [
        (&split, 0, "e147447d22f57d5c", "c40345d93a757114"),
        (&split, 1, "96df5a1b6f13d7be", "c40345d93a757114"),
        (&blank, 0, "e147447d22f57d5c", "10745efacaf2ee8e"),
    ] {
        let mark = a.rows[0].devices[i].as_ref().unwrap().mark.as_ref().unwrap();
        assert_eq!(mark.joint, joint);
        let id = mark.panel.as_ref().unwrap();
        assert_eq!((id.id.as_str(), id.piece), (panel, i + 1));
    }
}

/// A piece too big for the bed says what of it could go: the ends that run on to the panel's edge as rack ears, and
/// the room beside its device, spread out or for cables; of an ear, the room between it and the devices.
#[test]
fn a_part_too_big_says_what_could_go() {
    let models = models();
    let too_big = |left: Side, right: Side, blanks: Vec<Blank>, bed: [f64; 3]| {
        let devices = vec!["box".to_string(), "box".to_string()];
        let rows = vec![Row { devices, left, right, ..Row::default() }];
        let p = Project { rows, blanks, build: Build { bed, ..Build::default() }, ..Project::default() };
        let a = generate(&p, &models);
        let gaps = a.rows[0].gaps.clone();
        let issues = a.warnings.into_iter().filter_map(|w| match w.issue {
            Issue::TooBig { part, ears, room, .. } => Some((part, w.device, ears, room)),
            _ => None,
        });
        (issues.collect::<Vec<_>>(), gaps)
    };
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    // Rack ears that are part of the end pieces. Spread out, the second device's piece takes its share of the spare
    // width too.
    let (issues, gaps) = too_big(Side::Ear, Side::Ear, vec![], [150.0, 150.0, 256.0]);
    let [(PartKind::Faceplate, Some(0), [true, false], first), (PartKind::Faceplate, Some(1), [false, true], second)] =
        issues[..]
    else {
        panic!("{issues:?}")
    };
    assert!(first == 0.0 && near(second, gaps[1]) && gaps[1] > 0.0, "{issues:?} {gaps:?}");
    // With room for cables, ears clipped on: only the second device's piece, wider by its share of the spare width,
    // is too big.
    let blanks = vec![Blank { model: "box".into(), front: 0.0, back: 0.0, left: 5.0, right: 10.0 }];
    let (issues, gaps) = too_big(Side::BoltedEar, Side::BoltedEar, blanks, [195.0, 50.0, 256.0]);
    let [(PartKind::Faceplate, Some(1), [false, false], room)] = issues[..] else { panic!("{issues:?}") };
    assert!(near(room, gaps[1] + 15.0), "{issues:?} {gaps:?}");
}

#[test]
fn cable_holes_warn_before_cutting_a_catch_or_missing_the_plate() {
    let models = HashMap::from([("box".into(), Device::boxed([200.0, 30.0, 120.0]))]);
    let mut p = Project::default();
    p.rows[0].devices.push("box".into());
    let hole = |x, y| Hole { model: "box".into(), x, y, width: 12.0, height: 12.0 };
    let base = generate(&p, &models);
    let seam = base.rows[0].seams[0];
    // Both slots start in the opening. Only the longer one reaches a catch.
    // The last two are intentional, one inside the plate and one open at the top edge.
    p.holes = vec![
        hole(71.0, 36.0),
        hole(0.0, 100.0),
        hole(0.0, 15.0),
        hole(0.0, 36.0),
        hole(seam, 15.0),
        Hole { width: 4.0, height: 26.0, ..hole(-71.0, 24.0) },
        Hole { width: 4.0, height: 8.0, ..hole(71.0, 24.0) },
        hole(150.0, 15.0),
        hole(150.0, 36.0),
    ];
    let a = generate(&p, &models);
    use CableConflict::*;
    let expected = [Catch, Miss, Miss, Slot, Joint, Catch, Miss];
    let actual = a.warnings.iter().map(|w| &w.issue).collect::<Vec<_>>();
    assert_eq!(actual.len(), expected.len(), "{actual:?}");
    for (hole, conflict) in expected.into_iter().enumerate() {
        assert_eq!(actual[hole], &Issue::CableHole { hole, conflict });
    }
}

/// A hole stays between the rails, whatever the rack: put past one, all of it moves in to meet it, and no further.
#[test]
fn holes_stay_between_the_rails() {
    for rack in [RackWidth::Inch19, RackWidth::Inch10, RackWidth::Custom { rail_opening: 300.0 }] {
        let rows = vec![Row { devices: vec!["box".into()], ..Row::default() }];
        let mut p = Project { rack, rows, ..Project::default() };
        let rails = rack.dimensions(Project::default().rails).rail_opening / 2.0;
        let o = generate(&p, &models()).rows[0].devices[0].as_ref().unwrap().origin;
        let hole = |x: f64| Hole { model: "box".into(), x: x - o[0], y: 15.0, width: 10.0, height: 4.0 };
        p.holes = vec![hole(rails), hole(-rails - 20.0), hole(0.0)];
        let a = generate(&p, &models());
        let cut =
            a.parts.iter().filter_map(|part| part.holes.as_ref().map(|h| (part.origin[0], prisms(h, "cable holes"))));
        let mut xs: Vec<_> =
            cut.flat_map(|(x, holes)| holes.into_iter().map(move |(.., (lo, hi))| (x + lo[0], x + hi[0]))).collect();
        xs.sort_by(|a, b| a.0.total_cmp(&b.0));
        xs.dedup_by(|a, b| (a.0 - b.0).abs() < 0.01);
        let near = |a: f64, b: f64| (a - b).abs() < 0.01;
        let within = xs.len() == 3 && near(xs[0].0, -rails) && near(xs[1].0, -5.0) && near(xs[2].1, rails);
        assert!(within, "{rack:?}: {xs:?} within ±{rails}");
    }
}
