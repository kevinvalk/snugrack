use super::{CORNER, SINK};
use crate::csg::Solid;
use crate::mount::{EPS, ROUND};
use crate::poly;
use crate::project::Project;

/// Neighboring pieces join without tools, for good: a seam only ever joins the two pieces made for it. Each has a rib
/// along the seam behind the plate, a wall thick and DEPTH deep, shallow so the clip on it stays stiff, chamfered ROOT
/// into the plate, where it would break. Beside each rib a keeper, a wall that leans, makes a slot, which runs from
/// the panel's bottom up to a wall STOP tall across its top. A clip slides up over both ribs from the bottom, its arms
/// filling the slots less SLIDE all round, except where they lie on the ribs: its channel is SQUEEZE narrower than the
/// two, so its arms press the seam shut. Leaning with the keepers, each arm is ARM thick at its back and SLANT more at
/// its end, so the clip can't come off backwards. Its lower end is closed, ARM tall, and the ribs start on it; near
/// the top a catch NUB high on each rib, a ramp leaning RAMP from the rib's face below and a face leaning HOLD above,
/// snaps into a groove in each arm that's SLIDE bigger but on that face, which it holds the clip by: so both pieces
/// stand on the clip's end, and their edges line up. The clip's top stops SLIDE short of the wall. Its back is ARM
/// thick, PLAY behind the ribs', and the ribs' lower ends are chamfered LEAD, so it finds its way on. The clip prints
/// lying on its back, so it slides along its layers rather than over them, as it would standing; its arms then bend
/// across them, which they do once. All of the joint leans DRAFT per millimeter back from the plate at the panel's top
/// and bottom, from the plate's front, so none of it stands past the panel there.
pub(super) const DEPTH: f64 = 8.0;
pub(super) const ARM: f64 = 3.0;
pub(super) const SQUEEZE: f64 = 0.2;
pub(super) const PLAY: f64 = 0.3;
pub(super) const NUB: f64 = 0.3;
const RAMP: f64 = 30.0;
const HOLD: f64 = 60.0;
const LEAD: f64 = 1.0;
pub(super) const SLANT: f64 = 1.5;
pub(super) const ROOT: f64 = 1.0;
pub(super) const STOP: f64 = 5.0;
pub(super) const SLIDE: f64 = 0.2;
pub(super) const DRAFT: f64 = 0.05;
/// The seam's tongue: how far it reaches past the joint face, and the gap its groove leaves.
pub(super) const TONGUE: f64 = 1.5;
pub(super) const TONGUE_GAP: f64 = 0.2;

/// Room either side of a joint, behind the panel, where a collar may start: its rib, the clip's arm, its slide and half
/// of the keeper, whose other half reaches on into the collar's wall to be one with it.
pub(super) fn joint_room(wall: f64) -> f64 {
    1.5 * wall + ARM + SLANT + SLIDE
}

/// A joint across, in how far from its seam things are at a height z: its plate `t` thick and the ribs' `back`.
struct Joint {
    t: f64,
    wall: f64,
    back: f64,
}

impl Joint {
    fn new(p: &Project) -> Joint {
        Joint { t: p.build.plate, wall: p.build.wall, back: -p.build.plate - DEPTH }
    }

    /// How thick a clip's arm is.
    fn arm(&self, z: f64) -> f64 {
        ARM + SLANT * (z - self.back) / (-self.t - self.back)
    }

    /// The keeper's face, past the rib, the arm and its slide.
    fn keeper(&self, z: f64) -> f64 {
        self.wall + self.arm(z) + SLIDE
    }

    /// The slot beside a rib, (distance from the seam, z), from its plate to a millimeter behind the clip's back: the
    /// rib's face, but SLIDE nearer, then its chamfer, the plate, the keeper's chamfer and its face, and on behind.
    fn slot(&self) -> poly::Contour {
        let (t, wall, root, end) = (self.t, self.wall, -self.t - ROOT, self.back - PLAY - ARM - 1.0);
        let face = self.keeper(self.back);
        let heel = self.keeper(-t) - ROOT;
        let at = [[wall - SLIDE, end], [wall - SLIDE, root - SLIDE], [wall + ROOT, -t], [heel, -t]];
        poly::counterclockwise([&at[..], &[[self.keeper(root), root], [face, self.back], [face, end]]].concat())
    }

    /// Where along a rib that ends at y1 its catch's tip is, and up to which height: the clip's last three millimeters
    /// ride over it, its arms' outer half, which bends most.
    fn nub(&self, y1: f64) -> (f64, f64) {
        (y1 - STOP - 3.0, -self.t - DEPTH / 2.0)
    }

    /// What a joint about its seam loses at the panel's top and bottom, from y0 to y1: from the plate's front on, as
    /// far as the clip's back and either side a millimeter past its keepers. From the front, and not from the plate's
    /// back, where the joint starts: the ends of the joint and of the plate behind it are one face then, which the
    /// rounds of the keepers' corners can end on, where they couldn't on two meeting almost flat.
    fn draft(&self, (y0, y1): (f64, f64)) -> Solid {
        let far = self.back - PLAY - ARM - 1.0;
        let end = |(y, out): (f64, f64)| {
            let at = |z: f64| [y + out * DRAFT * z, z];
            poly::counterclockwise(vec![at(1.0), [y + out, 1.0], [y + out, far], at(far)])
        };
        let wide = self.keeper(-self.t) + self.wall + 1.0;
        Solid::prism_x([(y0, -1.0), (y1, 1.0)].map(end).to_vec(), -wide, wide).labeled("joint draft")
    }
}

/// A catch `h` high on a face along y at x = `face`, standing out towards `out` (1 or -1), its tip at y = `c`: a ramp
/// leaning RAMP from the face below the tip and a face leaning HOLD above it, rounded NUB where it turns, on a block a
/// millimeter deep behind the face.
fn catch(face: f64, out: f64, c: f64, h: f64) -> poly::Contour {
    let run = |lean: f64| h / lean.to_radians().tan();
    let (below, above) = (c - run(RAMP), c + run(HOLD));
    let corners = [
        [face - 1.0, below - 1.0],
        [face, below - 1.0],
        [face, below],
        [face + h, c],
        [face, above],
        [face, above + 1.0],
        [face - 1.0, above + 1.0],
    ];
    // The rounds end on the face to the last digit, which a cosine wouldn't leave them.
    let on = |x: f64| if (x - face).abs() < 1e-9 { face } else { x };
    poly::counterclockwise(
        poly::fillet(&corners, NUB).into_iter().map(|[x, y]| [face + out * (on(x) - face), y]).collect(),
    )
}

/// A joint's clip, about its seam at x = 0, in a row from y0 to y1: a U over both ribs, closed at its lower end, up to
/// SLIDE short of their stop, each arm its slot shrunk by SLIDE but on the rib's face, which it lies on, and in by
/// SQUEEZE / 2, which the ribs push back; its back behind theirs. Each arm has a groove its rib's catch snaps into.
/// With how big it prints, on its back: across, along and up.
pub(super) fn clip(p: &Project, (y0, y1): (f64, f64)) -> (Solid, [f64; 3]) {
    let j = Joint::new(p);
    let (inner, back) = (j.back - PLAY, j.back - PLAY - ARM);
    let inside = j.wall - SQUEEZE / 2.0;
    let arm = poly::inset(&j.slot(), SLIDE);
    let arms = [-1.0, 1.0].map(|side| {
        let c = arm.iter().map(|&[d, z]| [z, side * (d - SQUEEZE / 2.0)]).collect();
        vec![vec![poly::counterclockwise(c)]]
    });
    let behind = poly::rect(back - 1.0, -inside - 1.0, inner, inside + 1.0);
    let u = poly::intersection(
        &poly::union(&poly::union(&arms[0], &arms[1]), &behind),
        &poly::rect(back, -100.0, 0.0, 100.0),
    );
    // The end the ribs stand on: from the middle of its back to as near the plate as its arms come, one face with
    // theirs, and into the middle of each arm.
    let reach = j.wall + ARM / 2.0;
    let end = poly::rect(inner - ARM / 2.0, -reach, -j.t - SLIDE, reach);
    // Each groove is a catch SLIDE higher, moved down until its upper face lies on its catch's, which holds it.
    let (y, top) = j.nub(y1);
    let y = y - SLIDE / HOLD.to_radians().tan();
    let grooves = [-1.0, 1.0].map(|out| catch(out * inside, out, y, NUB + SLIDE)).to_vec();
    let body = Solid::union(vec![
        Solid::prism_y(u.concat(), y0, y1 - STOP - SLIDE).labeled("clip"),
        Solid::prism_y(end.concat(), y0, y0 + ARM).labeled("clip end"),
    ]);
    let grooves = Solid::prism_z(grooves, top - SLIDE, -j.t + 1.0).labeled("clip grooves");
    let (lo, hi) = poly::bounds(&u).unwrap_or_default();
    let size = [hi[1] - lo[1], y1 - STOP - SLIDE - y0, hi[0] - lo[0]];
    (Solid::difference(body, vec![grooves, j.draft((y0, y1))]), size)
}

/// What a joint at a piece's left or right edge adds and cuts, in a row from y0 to y1: its rib, from the clip's end
/// up, with its catch and its lower end chamfered, its keeper and the stop across both at the top, all drafted at
/// the panel's top and bottom, and the keeper rounded into the `collars` where it comes out of their walls; and on
/// the right the tongue, on the left the groove.
pub(super) fn seam(
    p: &Project,
    (y0, y1): (f64, f64),
    edge: f64,
    right: bool,
    collars: &[poly::Shapes],
) -> (Vec<Solid>, Vec<Solid>) {
    let j = Joint::new(p);
    let (t, wall, back) = (j.t, j.wall, j.back);
    let (mut add, mut cut) = (Vec::new(), Vec::new());
    // From the joint face into the piece; a profile across, (depth, z), as the kernel takes one along y.
    let into = if right { -1.0 } else { 1.0 };
    let x = |d: f64| edge + into * d;
    let across = |c: Vec<poly::P2>| poly::counterclockwise(c.into_iter().map(|[d, z]| [z, x(d)]).collect());
    let (top, root) = (-t + EPS, -t - ROOT);
    let rib = vec![[0.0, top], [0.0, back], [wall, back], [wall, root], [wall + ROOT, -t], [wall + ROOT, top]];
    let heel = j.keeper(-t) - ROOT;
    let far = j.keeper(-t) + wall;
    let keeper = vec![[heel, top], [heel, -t], [j.keeper(root), root], [j.keeper(back), back], [far, back], [far, top]];
    let floor = y0 + ARM;
    add.push(Solid::prism_y(vec![across(rib)], floor, y1).labeled("joint rib"));
    add.push(Solid::prism_y(vec![across(keeper)], y0, y1).labeled("joint keeper"));
    let room = joint_room(wall);
    let stop = poly::rect(x(0.0).min(x(room)), y1 - STOP, x(0.0).max(x(room)), y1).concat();
    add.push(Solid::prism_z(stop, back, top).labeled("joint stop"));
    let (y, high) = j.nub(y1);
    add.push(Solid::prism_z(vec![catch(x(wall), into, y, NUB)], high, top).labeled("joint nub"));
    // The keeper's outer half lies in the wall of a collar beside it: where it comes out, rounds join the two, from
    // both sunk SINK, so that they cross their faces rather than run on along them, as a web's do, and not into the
    // collar further in than a quarter wall, short of its hollow.
    let zone = |a: f64, b: f64| poly::rect(x(a).min(x(b)), y0, x(a).max(x(b)), y1);
    let keeper = zone(far - wall, far - SINK);
    let near = collars.iter().filter(|c| !poly::intersection(c, &zone(far, far + ROUND)).is_empty());
    let near = near.fold(Vec::new(), |all, c| poly::union(&all, c));
    if !near.is_empty() {
        let sunk = poly::union(&keeper, &poly::offset(&near, -SINK));
        let reach = poly::intersection(&poly::closed(&sunk, ROUND), &zone(far - wall / 2.0, far + 3.0 * ROUND));
        let rounds = poly::difference(&reach, &poly::offset(&near, -wall / 4.0));
        let rounds = rounds.into_iter().filter(|shape| !poly::intersection(shape, &keeper).is_empty());
        add.push(Solid::prism_z(rounds.flatten().collect(), back, top).labeled("keeper rounds"));
    }
    add = vec![Solid::difference(Solid::union(add), vec![j.draft((y0, y1)).across(edge)])];
    // The lead the clip finds its way on by, as far down as the rib's root.
    let lead = vec![[wall - LEAD - 1.0, floor - 1.0], [wall + 1.0, floor + LEAD + 1.0], [wall + 1.0, floor - 1.0]];
    let lead = poly::counterclockwise(lead.into_iter().map(|[d, y]| [x(d), y]).collect());
    cut.push(Solid::prism_z(vec![lead], back - 1.0, root).labeled("joint lead"));
    // The tongue and its groove stop short of the plate's corners, blind as the slot is at the top.
    let (ty0, ty1) = (y0 + CORNER + 1.0, y1 - CORNER - 1.0);
    let at = |z: f64, c: poly::Contour| -> Vec<[f64; 3]> { c.into_iter().map(|[x, y]| [x, y, z]).collect() };
    // The tongue, in the middle of the plate's thickness, its front chamfered on into the plate, leaning
    // `Build::overhang`: the plate prints front down, and so the tongue needs no support.
    let (zb, zf, lean) = (-0.75 * t, -0.25 * t, p.build.lean());
    let reach = TONGUE.min((zf - zb) / lean);
    // How far past the joint face, at a height: the groove is the tongue grown by the gap, its chamfer `slope` further
    // along z.
    // Past the joint face its chamfer runs on into the plate an eighth of the plate's thickness, or less where it leans
    // so little that it would come nearer the front than that.
    let g = if right { 0.0 } else { TONGUE_GAP };
    let (slope, into) = (g * lean.hypot(1.0), -zf / 2.0 * lean.recip().min(1.0));
    let mut steps = vec![
        (zb - g, reach + g),
        (zf + slope - lean * (reach + g), reach + g),
        (zf + slope + lean * (into + g), -into - g),
    ];
    steps.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9);
    let rings = steps
        .into_iter()
        .map(|(z, out)| at(z, poly::sided_rect(edge - 4.0, ty0 - g, edge + out, ty1 + g, 0.0, ROUND + g)));
    if right {
        add.push(Solid::loft(rings.collect()).labeled("tongue"));
    } else {
        cut.push(Solid::loft(rings.collect()).labeled("groove"));
    }
    (add, cut)
}
