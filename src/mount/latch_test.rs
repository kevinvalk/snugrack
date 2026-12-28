use super::*;
use crate::csg::Axis;
use crate::mount::tests::{extruded, full, vents};
use crate::mount::{Module, RELIEF};
use crate::poly::{Contour, P2};
use crate::rack::Issue;

/// The latch's pads are round where they stand out of the cage, but for their ends in the slits, which the
/// tongues' cuts take.
#[test]
fn the_pads_are_round() {
    let p = Settings::default();
    let m = crate::Device::boxed([150.0, 30.0, 100.0]).fit(p).unwrap().module(60.0);
    let pads = m.cage.profiles("latch pad");
    assert_eq!(pads.len(), 4);
    for ring in pads {
        // How far out it stands.
        let s = if ring[0][1] > m.shift.y { 1.0 } else { -1.0 };
        let out = ring.iter().map(|q| s * q[1]).fold(f64::NEG_INFINITY, f64::max);
        let end = ring.iter().map(|q| q[0].abs()).fold(f64::INFINITY, f64::min);
        let sharp = poly::sharp_corners(std::slice::from_ref(&ring));
        let round = sharp.iter().filter(|q| q[0].abs() - end > 0.1);
        assert!(
            round.clone().all(|q| out - s * q[1] > 0.5),
            "{:?} on a pad out to {}",
            round.collect::<Vec<_>>(),
            s * out
        );
    }
    // Nothing of them stands past the tongues' slits, behind or beyond their free ends: seen from above, in
    // (z, x), what's left of each beside its tongue's cut is only past its root.
    let cuts: Shapes = m.cage.profiles("tongue cut").into_iter().map(|c| vec![c]).collect();
    let ends: Shapes = m.cage.profiles("pad end").into_iter().map(|c| vec![c]).collect();
    for (lo, hi, rings) in m.cage.prisms("latch pad") {
        let (a, b) = poly::bounds(rings).unwrap();
        let pad = poly::difference(&poly::difference(&poly::rect(lo, a[0], hi, b[0]), &ends), &cuts);
        let inner = if a[0].abs() < b[0].abs() { a[0] } else { b[0] };
        let ending = |cut: &Vec<Contour>| poly::bounds(cut).is_some_and(|(c, d)| c[1] < inner && inner < d[1]);
        assert!(cuts.iter().any(ending), "a pad ending at {inner}, past its tongue's slit");
        for cut in &cuts {
            let (c, d) = poly::bounds(cut).unwrap();
            let beside = poly::intersection(&pad, &poly::rect(lo - 1.0, c[1] + 0.01, hi + 1.0, d[1] - 0.01));
            assert!(beside.area() < 1e-6, "{} mm² of pad beside a tongue", beside.area());
        }
    }
}

/// The tab's bounds across, up and along the cage.
fn tab(m: &Module) -> [f64; 6] {
    let [(y0, y1, [plan])] = m.cage.prisms("tab")[..] else { panic!("not one tab") };
    let ([z0, x0], [z1, x1]) = poly::bounds(plan).unwrap();
    [x0, x1, y0, y1, z0, z1]
}

/// A cage goes into its collar only the right way up: over the middle of its top, a tab goes into the slot in the
/// collar's rim at the end, the collar's gap clear of it all round. The collar's bottom has no slot: upside down,
/// the tab stops on the rim. Its back slopes up from the wall at `Build::overhang`, as the cage prints back down.
#[test]
fn a_cage_goes_in_only_the_right_way_up() {
    let p = Settings::default();
    let (g, z_collar) = (p.fit.collar, -p.build.plate - p.build.collar_depth);
    let fit = crate::Device::boxed([150.0, 30.0, 100.0]).fit(p).unwrap();
    let m = fit.module(60.0);
    let [x0, x1, y0, tip, z0, z1] = tab(&m);
    let [(_, reach, [slot])] = m.hollow.prisms("slot")[..] else { panic!("not one slot") };
    let top = poly::bounds(&fit.cavity).unwrap().1[1] + m.shift.y + p.build.wall;
    let ([left, _], [right, y1]) = poly::bounds(slot).unwrap();
    // One straight gap, with the same clearance all the way down to the cage.
    assert_eq!(slot.len(), 4, "{slot:?}");
    assert!((x0 - left - g).abs() < 1e-9 && (right - x1 - g).abs() < 1e-9, "{slot:?} around {x0} to {x1}");
    assert!(y0 < top && y1 > top + g, "a tab from {y0}, a slot to {y1}");
    // As high as the collar's wall over it.
    assert!((tip - (top + g + p.build.wall)).abs() <= poly::RESOLUTION, "a tab {} high", tip - top);
    // Where it's in the collar, the tab grown by the gap lies in the slot, in (x, y) and in z.
    let collar = poly::rect(-1e3, top + g, 1e3, 1e3);
    let grown = poly::intersection(&poly::offset(&poly::rect(x0, y0, x1, tip), g - 1e-3), &collar);
    let off = poly::difference(&grown, slot).area();
    assert!(off < 1e-6, "{off} mm² of the tab past the slot, less its gap");
    assert!(z1 > z_collar && z1 + g <= reach + 1e-9, "a tab to {z1}, a slot to {reach}");
    // Its back: a slope that leans `Build::overhang` as the cage prints, z rising `lean` per millimeter out.
    let [back] = &m.cage.profiles("tab back")[..] else { panic!("not one back") };
    let mut edges = back.iter().zip(back.iter().cycle().skip(1));
    let lean = p.build.lean();
    assert!(edges.any(|(a, b)| ((b[1] - a[1]).abs() - lean * (b[0] - a[0]).abs()).abs() < 1e-9), "{back:?}");
    assert!(z0 < z_collar, "a tab from {z0}");
    // The slot half of the way into the collar, where you'd notice it upside down.
    assert!((reach - (z_collar + p.build.collar_depth / 2.0)).abs() < 1e-9, "a slot to {reach}");
    // The tab's front corners cut back TAB_LEAD at 45 degrees, in (z, x).
    let [plan] = &m.cage.profiles("tab")[..] else { panic!("not one tab") };
    for (x, inward) in [(x0, 1.0), (x1, -1.0)] {
        assert!(plan.contains(&[z1 - TAB_LEAD, x]) && plan.contains(&[z1, x + inward * TAB_LEAD]), "{plan:?}");
    }
    // On a top that dips where it stands, it stands in the wall all the same, not a piece of its own over it.
    let dips = vec![
        [0.0, 0.0],
        [75.0, 0.0],
        [75.0, 30.0],
        [30.0, 30.0],
        [20.0, 28.5],
        [-20.0, 28.5],
        [-30.0, 30.0],
        [-75.0, 30.0],
        [-75.0, 0.0],
    ];
    let fit = crate::Device::from(extruded(dips)).fit(p).unwrap();
    let m = fit.module(60.0);
    let [a, b, y0, ..] = tab(&m);
    let wall = poly::intersection(&fit.outer, &poly::rect(a, -60.0, b, 60.0));
    let lowest = (0..=10).map(|i| a + (b - a) * i as f64 / 10.0).map(|x| {
        let strip = poly::intersection(&wall, &poly::rect(x - 0.01, -60.0, x + 0.01, 60.0));
        poly::bounds(&strip).unwrap().1[1] + m.shift.y
    });
    let lowest = lowest.fold(f64::INFINITY, f64::min);
    assert!(y0 < lowest, "a tab from {y0} over a top down to {lowest}");
    // On a top that falls away either side of its peak, the slot opens from under where the collar's inside is
    // lowest across it, so no collar stands in the tab's way.
    let roof = vec![[0.0, 0.0], [75.0, 0.0], [75.0, 30.0], [0.0, 50.0], [-75.0, 30.0], [-75.0, 0.0]];
    let fit = crate::Device::from(extruded(roof)).fit(p).unwrap();
    let m = fit.module(100.0);
    let [(.., [slot])] = m.hollow.prisms("slot")[..] else { panic!("not one slot") };
    let slot = poly::bounds(slot).unwrap().0[1];
    let [a, b, ..] = tab(&m);
    let side = |x: f64| {
        let strip = poly::intersection(&fit.outer, &poly::rect(x - 0.01, -100.0, x + 0.01, 100.0));
        poly::bounds(&strip).unwrap().1[1] + m.shift.y
    };
    let lowest = side(a).min(side(b)) + p.fit.collar;
    assert!(slot < lowest, "a slot from {slot}, the collar's inside down to {lowest}");
    // A cage too shallow to hold the tab in front of its back has none, nor its collar a slot.
    let m = crate::Device::boxed([150.0, 30.0, 12.0]).fit(p).unwrap().module(60.0);
    assert!(m.cage.prisms("tab").is_empty() && m.hollow.prisms("slot").is_empty(), "a tab past the cage's back");
    // Over a column between two openings in the top, the tab runs on along it to the cage's back; over one
    // opening, it ends in front of it.
    for (width, openings, column) in [(220.0, 2, true), (150.0, 1, false)] {
        let fit = crate::Device::boxed([width, 30.0, 150.0]).fit(p).unwrap();
        let m = fit.module(60.0);
        let tops = vents(&m, "top openings").map(|v| v.openings.len()).sum::<usize>();
        let [.., tab, _] = tab(&m);
        let back = m.cage.prisms("tab back").len();
        assert_eq!((tops, tab == fit.z_back, back), (openings, column, !column as usize), "{width}: a tab from {tab}");
    }
}

/// With less than a wall left either side of the slot, the collar runs level between the two latch pads.
#[test]
fn a_narrow_collar_has_no_lips_beside_the_slot() {
    let p = Settings { room: Some([30.0, 30.0, 0.0, 0.0]), ..Settings::default() };
    let fit = crate::Device::boxed([75.0, 30.0, 75.0]).fit(p).unwrap();
    for height in [43.65, 60.0] {
        let m = fit.module(height);
        let [(_, _, [slot])] = m.hollow.prisms("slot")[..] else { panic!("no slot") };
        let ([left, _], [right, _]) = poly::bounds(slot).unwrap();
        let [a, b, _, tip, ..] = tab(&m);
        let inner = m.hollow.profiles("collar");
        let ceiling = poly::bounds(&inner).unwrap().1[1];
        for x in [left - 0.5, right + 0.5] {
            let y = poly::crossings(&inner, 1, x).into_iter().map(|(y, _)| y).reduce(f64::max).unwrap();
            assert!((y - ceiling).abs() < poly::RESOLUTION, "lip at {x} drops from {ceiling} to {y}");
        }
        assert!((tip - (ceiling + p.build.wall).min(height / 2.0)).abs() < poly::RESOLUTION);
        assert!((a - left - p.fit.collar).abs() < 1e-9 && (right - b - p.fit.collar).abs() < 1e-9);
    }
}

#[test]
fn a_tab_on_a_stepped_top_stands_plain() {
    // Too narrow for the latch, or the top would run flat under its tongues, at the step's height (see `cavity`).
    let mut outline = vec![[-40.0, 0.0], [40.0, 0.0], [40.0, 30.0]];
    outline.extend([[-36.0, 30.0], [-36.0, 31.0], [-37.0, 31.0], [-37.0, 30.0], [-40.0, 30.0]]);
    let m = crate::Device::from(extruded(outline)).fit(Settings::default()).unwrap().module(60.0);
    let [a, b, ..] = tab(&m);
    assert!((b - a - 2.0 * (TAB - Settings::default().fit.collar)).abs() < 1e-6);
}

/// The U5G fits a 1U row by hundredths. Opening the holes along the pull must leave the pads and catches alone.
#[test]
fn latch_play_only_opens_the_holes() {
    let device = crate::Device::boxed([109.0, 34.005, 180.0]);
    let mut p = Settings::default();
    p.build.air = 0.0;
    assert_eq!(p.fit.play, 0.2);
    let before = device.fit(p).unwrap().module(43.65);
    assert_eq!(before.latch, Some(1.01));
    for play in [0.1, 0.4] {
        p.fit.play = play;
        let after = device.fit(p).unwrap().module(43.65);
        assert_eq!(after.latch, before.latch);
        assert_eq!(after.print, before.print);
        assert_eq!(after.holds.profiles("latch nub"), before.holds.profiles("latch nub"));
        assert_eq!(after.cage.profiles("tongue"), before.cage.profiles("tongue"));
        for (a, b) in before.cage.profiles("latch hole").iter().zip(after.cage.profiles("latch hole")) {
            let ([back, left], [front, right]) = poly::bounds(a).unwrap();
            let ([lo, l], [hi, r]) = poly::bounds(&b).unwrap();
            assert_eq!((l, r), (left, right));
            assert!((back - lo - (play - 0.2)).abs() < 1e-6 && (hi - front - (play - 0.2)).abs() < 1e-6);
        }
    }
}

/// The center rises from the collar wall without a ledge. The tongue meets the square faces either side
/// after exactly `play` of travel, so a pull pushes the tongue neither in nor out.
#[test]
fn the_nubs_sit_in_their_holes_with_play_and_catch_square() {
    for (wall, overhang) in [(1.0, 45.0), (1.6, 45.0), (2.4, 60.0), (2.51, 55.0), (4.0, 65.0)] {
        let mut p = Settings::default();
        (p.build.wall, p.build.overhang) = (wall, overhang);
        let t = p.build.plate;
        let fit = crate::Device::boxed([150.0, 30.0, 100.0]).fit(p).unwrap();
        let m = fit.module(60.0);
        let nubs = m.holds.prisms("latch nub");
        let (catches, holes) = (m.holds.profiles("latch catch"), m.cage.profiles("latch hole"));
        assert_eq!((nubs.len(), catches.len(), holes.len(), m.issue.as_ref()), (8, 4, 4, None));
        let (lo, hi) = poly::bounds(&fit.cavity).unwrap();
        // Seen along y, a cut through it is in (z, x).
        let flip = |c: &Contour| -> Contour { c.iter().map(|p| [p[1], p[0]]).collect() };
        for ((pair, ahead), hole) in nubs.chunks(2).zip(catches).zip(holes) {
            let [(start, end, [outline]), (_, _, over)] = pair else { panic!() };
            let (ahead, hole) = (flip(&ahead), flip(&hole));
            for e in ahead.iter().zip(ahead.iter().cycle().skip(1)).map(|(a, b)| [b[0] - a[0], b[1] - a[1]]) {
                let lean = e[0].abs().atan2(e[1].abs()).to_degrees();
                assert!(e[0] == 0.0 || e[1] == 0.0 || (lean - overhang).abs() < 1e-6, "a half leaning {lean} degrees");
            }
            // Nubs seen along x, in (y, z).
            let s = if outline.iter().any(|v| v[1] > m.shift.y + 15.0) { 1.0 } else { -1.0 };
            let pad = full(&fit).pads[(s > 0.0) as usize];
            let out = m.shift.y + if s > 0.0 { hi[1] + wall + pad } else { lo[1] - wall - pad };
            let foot = out + s * p.fit.collar;
            let proud = wall + p.fit.collar;
            let (y0, y1) = span(foot, out - s * wall);
            let nub = poly::difference(&poly::rect(y0, *start, y1, *end), over);
            let (c, d) = poly::bounds(&nub).unwrap();
            assert!((d[0] - c[0] - proud).abs() < 1e-6, "{} mm proud of the collar", d[0] - c[0]);
            let tip = ahead[1][1];
            let lean = 1.0 / overhang.min(50.0).to_radians().tan();
            for h in [0.01, proud / 2.0, proud - 0.01] {
                let z = tip - h * lean;
                let y = foot - s * h;
                assert!(poly::inside(&nub[0], [y, z - 0.01]) && !poly::inside(&nub[0], [y, z + 0.01]));
            }
            // Just inside the tongue the slope trims the middle of the V. Only its sides can hold.
            let (y0, y1) = span(out - s * 0.01, out - s * 0.02);
            let (a, b) = poly::bounds(&poly::intersection(outline, &poly::rect(-1e3, y0, 1e3, y1))).unwrap();
            let (back, front) = poly::bounds(&poly::intersection(&nub, &poly::rect(y0, *start, y1, *end))).unwrap();
            let plan = poly::difference(&poly::rect(a[0], back[1], b[0], front[1]), &ahead);
            let tongue = poly::difference(&poly::rect(a[0] - 20.0, -t - 60.0, b[0] + 20.0, -t), &hole);
            let touch = |dz: f64| poly::intersection(&plan, &poly::translate(&tongue, 0.0, dz)).area();
            assert!(touch(0.0) < 1e-6, "the nub runs into the tongue");
            let play = p.fit.play;
            assert!(touch(-play + 0.02) < 1e-6 && touch(-play - 0.02) > 1e-4, "not {play} mm of play");
        }
    }
}

/// A fixed 7 mm catch reduced the 75 mm power supply's engagement from 1.41 to 1.11 mm.
#[test]
fn catches_widen_only_into_spare_room() {
    let mut p = Settings::default();
    p.build.air = 0.0;
    for (width, collar, depth, expected) in
        [(75.0, 16.0, 1.41, 5.0), (84.0, 16.0, 2.51, 5.83), (150.0, 12.5, 2.51, 5.94), (150.0, 16.0, 2.51, 7.0)]
    {
        p.build.collar_depth = collar;
        let fit = crate::Device::boxed([width, 30.0, 75.0]).fit(p).unwrap();
        let m = fit.module(43.65);
        assert_eq!(m.latch, Some(depth));
        let holes = m.cage.profiles("latch hole");
        let tongues = fit.latch.tongues(depth, &p.fit, &p.build);
        assert_eq!(holes.len(), 4);
        for ((free, _, _), hole) in tongues.at.into_iter().flatten().zip(holes) {
            let ([_, left], [_, right]) = poly::bounds(&hole).unwrap();
            let nub = right - left - 2.0 * p.fit.collar;
            let edge = (left - free).abs().min((right - free).abs());
            assert!(edge > 2.9, "{width}: {edge} mm past the hole");
            assert!((nub - expected).abs() < 0.01, "{width}: {nub} mm catch");
        }
    }
}

/// Bent in all the way over the nub, less what the cage's walls flex, each tongue keeps the device's
/// clearance, however thick the walls and whatever the air under the device. The pads that make the room
/// stand proud only where the tongues are: the cage's shell stays as tall as the cavity and its
/// walls.
#[test]
fn the_tongues_bend_clear_of_the_device() {
    for (wall, air) in [(1.2, 0.0), (1.6, 2.0), (1.6, 0.5), (4.0, 0.0), (0.4, 3.0)] {
        let mut p = Settings::default();
        (p.build.wall, p.build.air) = (wall, air);
        let fit = crate::Device::boxed([150.0, 30.0, 100.0]).fit(p).unwrap();
        let m = fit.module(60.0);
        let c = p.fit.cage;
        // Each tongue as printed, in the rack frame: its inner face, bent in as far as the nub bends it.
        let tongues: Vec<&Contour> = m
            .cage
            .find("tongue")
            .into_iter()
            .filter_map(|t| match t {
                Solid::Extrude { axis: Axis::Z, contours, .. } => Some(&contours[0]),
                _ => None,
            })
            .collect();
        assert_eq!((tongues.len(), &m.issue), (4, &None));
        for (tongue, (free, root, _)) in tongues.into_iter().zip(full(&fit).at.into_iter().flatten()) {
            let (length, s) = ((root - free).abs(), if tongue[0][1] - m.shift.y > 15.0 { 1.0 } else { -1.0 });
            let on = tongue.iter().filter(|q| (q[0] - free).abs() < length - 1.0);
            // Straight, as the collar holds it before the nub bends it in.
            let bend = |q: &&P2| PROUD + p.fit.preload * ((length - (q[0] - free).abs()) / length).powi(2);
            let ys = on.map(|q| q[1] - m.shift.y - s * bend(&q));
            let (face, room) = if s > 0.0 {
                let face = ys.fold(f64::INFINITY, f64::min);
                (face, face - (30.0 + c))
            } else {
                let face = ys.fold(f64::NEG_INFINITY, f64::max);
                (face, -c - face)
            };
            assert!(room >= wall + 0.1 - FLEX - 1e-6, "{room} mm to bend into at {face}, for a {wall} mm nub");
        }
        let (lo, hi) = poly::bounds(&m.cage.profiles("cage shell")).unwrap();
        let (clo, chi) = poly::bounds(&fit.cavity).unwrap();
        assert!((hi[1] - lo[1] - (chi[1] - clo[1] + 2.0 * wall)).abs() < 0.05, "the shell is {} tall", hi[1] - lo[1]);
    }
}

/// On a tight panel the collar's top and bottom thin to what it leaves, so the cage still latches,
/// but no thinner than COLLAR, which holds the nubs. Tighter still, the nubs reach less far into the tongues,
/// as far as there's room for to a hundredth, but no less than HOOK: tighter than that, it isn't latched.
#[test]
fn a_tight_panel_thins_the_collar() {
    let p = Settings::default();
    let fit = crate::Device::boxed([150.0, 30.0, 100.0]).fit(p).unwrap();
    let around = |depth: f64| {
        let pads = fit.latch.tongues(depth, &fit.fit, &fit.build).pads;
        fit.height() + pads[0] + pads[1] + 2.0 * p.fit.collar
    };
    let cage = around(p.build.wall);
    for each in [1.2, COLLAR] {
        let half = cage / 2.0 + each;
        let m = fit.module(2.0 * half);
        assert_eq!(m.issue, None, "{each} mm round the cage");
        let (lo, hi) = poly::bounds(&m.outside).unwrap();
        assert!((lo[1] + half).abs() < 1e-6 && (hi[1] - half).abs() < 1e-6, "{lo:?} {hi:?}");
    }
    let height = cage + 2.0 * COLLAR - 0.3;
    let m = fit.module(height);
    let (Some(depth), None) = (m.latch, &m.issue) else { panic!("{:?}", m.issue) };
    let fits = |depth: f64| around(depth) + 2.0 * COLLAR <= height;
    assert!(depth >= HOOK && depth < p.build.wall && fits(depth) && !fits(depth + 0.01), "{depth} mm deep");
    let least = around(HOOK) + 2.0 * COLLAR;
    assert!(matches!(fit.module(least - 0.01).issue, Some(Issue::Unlatched { .. })));
    // Even on a thin collar the roots of the raised letters must stay out of the latch.
    let fit = crate::Device::boxed([160.0, 50.0, 100.0]).fit(p).unwrap();
    let m = fit.module(60.0);
    assert!(m.lettering.is_none());
    // Nor does its tab stand past the panel, into the next.
    assert!(m.cage.prisms("tab").iter().all(|(_, hi, _)| *hi <= 30.0 + 1e-9), "a tab past the panel");
    // A slot only for a tab.
    assert_eq!(m.hollow.prisms("slot").len(), m.cage.prisms("tab").len());

    // Another 0.2 mm per side gives the lettering just enough wall to stand on.
    let m = fit.module(60.4);
    let bottom = poly::bounds(&poly::intersection(&m.outside, &poly::rect(-1.0, -60.0, 1.0, 60.0))).unwrap().0[1];
    let rim = poly::bounds(&fit.cavity).unwrap().0[1] + m.shift.y - p.build.wall - p.fit.collar;
    let thick = rim - bottom;
    assert!(thick < 2.0 * RELIEF && m.hollow.find("match mark").is_empty());
    let letters = m.lettering.as_ref().unwrap().square.find("match mark");
    assert!(!letters.is_empty());
    for letter in letters {
        let Solid::Loft { rings } = letter else { panic!() };
        assert!(rings[0].iter().all(|p| p[1] < rim), "a mark through {thick} mm of collar");
        assert!(rings.last().unwrap().iter().all(|p| p[1] < bottom));
    }
}

/// Each tongue is as short as it can be without straining more than `Fit::strain` at its root as the
/// nub bends it in from its preload, to a millimeter.
#[test]
fn the_tongues_are_as_short_as_their_strain_allows() {
    for (preload, most, wall) in
        [(0.0, 2.5, 0.4), (0.0, 2.5, 1.2), (1.0, 1.5, 2.51), (1.0, 2.5, 2.51), (2.0, 3.0, 2.51)]
    {
        let mut p = Settings::default();
        (p.fit.preload, p.fit.strain, p.build.wall) = (preload, most, wall);
        let fit = crate::Device::boxed([150.0, 30.0, 100.0]).fit(p).unwrap();
        let bend = 1.5 * (preload + wall + 0.1) * wall;
        let holes = fit.module(60.0).cage.profiles("latch hole");
        assert_eq!(holes.len(), 4);
        for ((free, root, _), hole) in full(&fit).at.into_iter().flatten().zip(holes) {
            let ([_, left], [_, right]) = poly::bounds(&hole).unwrap();
            let edge = (left - free).abs().min((right - free).abs());
            assert!((edge - (wall * 2.0).min(3.0)).abs() < 1e-6, "{edge} mm past the hole");
            assert!((left - root).abs().min((right - root).abs()) >= edge - 1e-6, "too little wall at the root");
            let reach = (root - (left + right) / 2.0).abs();
            let strain = |reach: f64| bend / (reach * reach);
            let most = most / 100.0;
            assert!(strain(reach) <= most && strain(reach - 1.0) > most, "{preload}: {reach} mm");
        }
    }
}

/// The tongues' free ends reach about 9 mm past the collar, to squeeze them in there, and each is cut free
/// SLIT wide all round but at its root, its back edge flat: a bridge from its root to a tie across the slit beyond
/// its free end, TIE_HEIGHT high and as wide as the tongue's end as it's bent out, from the wall to that end.
#[test]
fn the_tongues_reach_past_the_collar_cut_free_to_their_roots() {
    let p = Settings::default();
    let fit = crate::Device::boxed([150.0, 30.0, 100.0]).fit(p).unwrap();
    let cage = &fit.module(60.0).cage;
    // (z, x), as in the wall.
    let cuts = cage.profiles("tongue cut");
    let collar = -p.build.plate - p.build.collar_depth;
    let tongues = full(&fit).at.concat();
    let bent = cage.prisms("tongue");
    let (ties, posts) = (cage.prisms("tongue tie"), cage.prisms("tie post"));
    assert_eq!((cuts.len(), bent.len(), ties.len(), posts.len()), (4, 4, 4, 4));
    for cut in &cuts {
        let (a, b) = poly::bounds(cut).unwrap();
        let (free, root, _) = tongues.iter().find(|t| [a[1], b[1]].iter().any(|x| (x - t.1).abs() < 1e-9)).unwrap();
        let d = (root - free).signum();
        let outer = if d > 0.0 { a[1] } else { b[1] };
        let z_free = a[0] + SLIT;
        assert!((outer - (free - d * SLIT)).abs() < 1e-9, "{cut:?}: not SLIT past its free end");
        assert!((8.0..=10.0).contains(&(collar - z_free)), "{cut:?}: {} mm past the collar", collar - z_free);
        // Flat all round, the tongue standing on the slit.
        assert!(cut.iter().all(|q| q[0] == a[0] || q[0] == b[0]), "{cut:?}: a slit that leans");
        let (_, _, tie) = ties
            .iter()
            .find(|(lo, hi, c)| {
                // Its own tongue's: a top and a bottom one may end a hair apart.
                let (l, h) = poly::bounds(c).unwrap();
                let end = if d > 0.0 { h[0] } else { l[0] };
                *lo == z_free
                    && *hi == z_free + TIE_HEIGHT
                    && (end - free).abs() < 1e-9
                    && l[0] <= outer.min(*free)
                    && h[0] >= outer.max(*free)
            })
            .unwrap_or_else(|| panic!("{cut:?}: no tie across its slit"));
        // Straight across, one end that of a tongue standing on the slit, as bent, in its very points, the other
        // on a post standing out of the wall as far as the tongue's end does, from the slit's side on past the tie,
        // and from under the slit to the tie's top: no higher, nor into the slit, where it caught on the snapped tie.
        let (l, h) = poly::bounds(tie).unwrap();
        let ends: Vec<_> = tie[0].iter().filter(|q| q[0] == if d > 0.0 { h[0] } else { l[0] }).collect();
        let theirs = |c: &[Contour]| ends.iter().all(|q| c[0].contains(q));
        assert!(tie[0].len() == 4 && ends.len() == 2, "{tie:?}");
        assert!(bent.iter().any(|(lo, _, c)| *lo == z_free && theirs(c)), "{tie:?}: not the tongue's end");
        let (end, out) = (if d > 0.0 { l[0] } else { h[0] }, if l[1] > 0.0 { h[1] } else { l[1] });
        let landed = posts.iter().any(|(x0, x1, c)| {
            let (a, b) = poly::bounds(c).unwrap();
            let far = if l[1] > 0.0 { b[0] } else { a[0] };
            // Fully out by the slit's bottom, its underside leaning no more than `Build::overhang`.
            let inward = if l[1] > 0.0 { -0.01 } else { 0.01 };
            let edges = c[0].iter().zip(c[0].iter().cycle().skip(1));
            let leans = edges.filter(|(u, v)| (u[0] - v[0]).abs() > 1e-9 && (u[1] - v[1]).abs() > 1e-9);
            *x0 < end
                && end < *x1
                && far == out
                && b[1] == z_free + TIE_HEIGHT
                && (if d > 0.0 { *x1 } else { *x0 }) == outer
                && poly::inside(c, [far + inward, z_free])
                && poly::inside(c, [far + inward, z_free - SLIT + 0.01])
                && leans.into_iter().all(|(u, v)| (u[1] - v[1]).abs() >= p.build.lean() * (u[0] - v[0]).abs() - 1e-9)
        });
        assert!(landed, "{tie:?}: lands on no post");
    }
}

/// Each tongue sits at an end of its wall, its root as far out as the device's top or underside runs flat, by the
/// corner, where the wall holds it best, whatever air it rests on: here edges rounding over 8 mm leave both flat for 84
/// mm, a little more with the clearance.
#[test]
fn the_tongues_sit_at_the_ends_of_their_walls() {
    let device = crate::Device::from(extruded(poly::rounded_rect(-50.0, 0.0, 50.0, 30.0, 8.0)));
    for air in [0.0, 2.0, 3.0] {
        let mut p = Settings::default();
        p.build.air = air;
        let fit = device.fit(p).unwrap();
        assert_eq!(fit.module(60.0).issue, None);
        for (free, root, _) in full(&fit).at.into_iter().flatten() {
            let end = root.abs() + p.build.wall;
            assert!((42.0..=44.5).contains(&end) && root.abs() > free.abs(), "{air}: flat to {end}");
        }
    }
}

/// Under the ledges the wall runs higher than the bottom tongues, which run with the wall over the
/// air. However short they are, the pad under each runs on past its root until it meets that wall,
/// so the root holds on to wall all along.
#[test]
fn the_tongues_roots_hold() {
    for thick in [1.2, 1.6, 2.4] {
        let mut p = Settings::default();
        p.build.wall = thick;
        let fit = crate::Device::boxed([150.0, 30.0, 100.0]).fit(p).unwrap();
        let m = fit.module(60.0);
        let pads = m.cage.profiles("latch pad").into_iter().filter(|v| v[0][1] < m.shift.y);
        let span =
            |v: Contour| v.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q[0]), b.max(q[0])));
        let pads: Vec<_> = pads.map(span).collect();
        let (lo, _) = poly::bounds(&fit.cavity).unwrap();
        // The tongue's outermost layer, in the device frame.
        let y = lo[1] - p.build.wall - full(&fit).pads[0] + 0.1;
        let wall = |x: f64| {
            let probe = poly::rect(x - 0.01, y - 0.01, x + 0.01, y + 0.01);
            pads.iter().any(|&(a, b)| (a..=b).contains(&x)) || poly::difference(&probe, &fit.outer).area() < 1e-9
        };
        for (_, root, _) in full(&fit).at[0] {
            let d = -root.signum();
            assert!((0..=200).map(|i| root + d * i as f64 * 0.1).all(wall), "{thick}: a root hangs on less");
        }
    }
}

/// A tongue's outer edge at the front leans in at 45 degrees, leaving a millimeter of it at its free end, or half a
/// thinner wall, where it stands out the most, to ride into the collar's rim on.
#[test]
fn a_tongue_leads_in_at_its_front() {
    for wall in [2.51, 1.0] {
        let mut p = Settings::default();
        p.build.wall = wall;
        let fit = crate::Device::boxed([150.0, 30.0, 100.0]).fit(p).unwrap();
        let m = fit.module(60.0);
        let leads = m.cage.find("tongue lead-in");
        let tongues = m.cage.profiles("tongue");
        assert_eq!((leads.len(), tongues.len()), (4, 4));
        for (lead, tongue) in leads.into_iter().zip(tongues) {
            let Solid::Extrude { axis: Axis::X, contours, .. } = lead else { panic!("a lead-in along x") };
            // In (y, z): where its slope crosses the front, and that it leans at 45 degrees.
            let slope = &contours[0];
            let front = -p.build.plate;
            let crossing = slope.windows(2).find_map(|w| {
                let ([y0, z0], [y1, z1]) = (w[0], w[1]);
                let lean = ((y1 - y0).abs() - (z1 - z0).abs()).abs() < 1e-9 && y0 != y1;
                (lean && (z0 - front) * (z1 - front) <= 0.0).then(|| y0 + (y1 - y0) * (front - z0) / (z1 - z0))
            });
            let y = crossing.expect("a 45-degree slope across the front");
            // The tongue's free end: its inner face there is the one nearest the device.
            let s = if tongue[0][1] > m.shift.y + 15.0 { 1.0 } else { -1.0 };
            let at = full(&fit).at.concat();
            let (free, _, _) = at.iter().find(|t| tongue.iter().any(|q| (q[0] - t.0).abs() < 1e-6)).unwrap();
            let tip = tongue.iter().filter(|q| (q[0] - free).abs() < 1e-6).map(|q| s * q[1]);
            let inner = s * tip.fold(f64::INFINITY, f64::min);
            let left = (wall / 2.0).min(1.0);
            assert!(((y - inner) * s - left).abs() < 1e-6, "{} mm left at the free end", (y - inner) * s);
        }
    }
}
