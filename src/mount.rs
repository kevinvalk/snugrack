//! One device's share of a rack: the nest it sits in, the collar on the faceplate, and the cage
//! that plugs into the collar and holds the rest of the device.
//!
//! Rack frame: X right seen from the front, Y up, Z towards the viewer with the panel front at
//! z = 0. Parts extend into negative z. The faceplate prints front down; its nest only grows away
//! from the front, so every layer rests on the one below, and it follows the device smoothly
//! (see [`pocket`]), whatever layer height it's printed at. The cage prints back down: a tube the
//! device slides into, open wherever it can be, ending in struts the device's back rests on.

use glam::{DVec2, DVec3};
use i_overlay::i_shape::float::area::Area;

use crate::csg::Solid;
use crate::mesh::{Tri, bounds};
use crate::poly::{self, Contour, P2, Shapes};
use crate::project::{Build, Fit, Project};
use crate::rack::{Front, Issue};
use crate::silhouette::Sweep;

mod latch;
mod nest;
mod vents;

use latch::Latch;
use nest::{looks, nest, pocket};
pub use vents::Vent;

/// Overlap between solids we union, so the kernel never sees faces that only touch.
pub const EPS: f64 = 0.5;
/// Below this the front opening is too close to the device's outline to hold it, so we set the
/// device back behind a lip instead of flush.
const MIN_RETENTION: f64 = 0.8;
const LIP_DEPTH: f64 = 1.2;
const LIP: f64 = 1.5;
/// We look for the device's front and back faces within FACE_REACH of its ends, and what stands out behind its back
/// face by more than two FACE_STEPs counts as a port or plug.
const FACE_REACH: f64 = 10.0;
const FACE_STEP: f64 = 0.05;
/// How much of the device a sweep takes in at once: a union's cost grows faster than its size.
const SLAB: f64 = 1.0;
/// The nest reaches this far past the plate's front, so its cut crosses that face instead of ending exactly on it.
const PAST: f64 = 0.05;
/// The cage's back is open, but for struts this wide that the device's back rests against, as near
/// SPACING apart as the width allows, and an even number of them, at least two: none stands in the middle, where
/// devices often have something on their back. How deep they are is the user's (`Build::back`). The cut that leaves
/// them standing stays SHY of the cavity's faces.
const STRUT: f64 = 6.0;
const SHY: f64 = 0.1;
const SPACING: f64 = 50.0;
/// The cage's walls are openings, with solid rails this wide round its back end, BAND wide behind the collar, where
/// the walls bend when squeezed, and beside the tongues' free ends, where they join that band, and COLUMN wide along
/// its edges and between openings side by side, which carry the cage as it stands. With air under the device, the
/// columns in the floor stand a ridge RIDGE wide and half as tall as the air into it.
const RAIL: f64 = 6.0;
const BAND: f64 = 10.0;
const COLUMN: f64 = 15.0;
const RIDGE: f64 = 5.0;
/// Notches in the outlines narrower than twice this are filled, and wobbles smaller than FAIR
/// straightened (see [`clean`]); the nest is only grown by FAIR (see [`nest`]).
const NOTCH: f64 = 0.5;
const FAIR: f64 = 0.05;
/// With air under the device, it rests on ledges this wide along the sides: far enough in to reach
/// past rounded bottom edges to where the underside is flat.
const LEDGE: f64 = 15.0;
/// Corners in the layer plane, which every part prints in, are rounded this much where there's room,
/// so the nozzle needn't stop dead at them.
pub(crate) const ROUND: f64 = 1.0;
/// Room for cables beside a device is lower than the device by this much at its floor and at its ceiling, or by a
/// quarter of a low device: steps the device's end stands against, with the cables' way between them. Room behind
/// it starts at shoulders as tall, where it's deep enough. Room in front starts at ridges that reach only SNAP into
/// the device, past its clearance: it's pushed in over them, and they give.
const STEP: f64 = 3.0;
const SNAP: f64 = 0.3;
/// The struts meet the cage's walls in fillets this big.
const FILLET: f64 = 5.0;
/// The tongues run where the device's top or underside is flat to within this.
const STRAIGHT: f64 = 0.2;
/// Each part says what made it where it's out of sight once it's together (see [`poly::text`]): figures this tall
/// where the wall leaves room, as small as fit otherwise, and nothing where they'd be smaller than MIN_TEXT, in
/// strokes STROKE wide, two lines of a nozzle, sunk SINK into the wall.
const TEXT: f64 = 3.0;
const MIN_TEXT: f64 = 2.5;
const STROKE: f64 = 0.6;
const SINK: f64 = 0.4;
/// The SnugRack that makes the parts, which they say: the app's version, as its build hands it to ours.
const VERSION: &str = match option_env!("SNUGRACK_VERSION") {
    Some(version) => version,
    None => "0000.00.00.0000",
};

/// Everything about a device's mount that doesn't depend on where it sits in the rack. Layers are in the device frame
/// across and in the rack frame along z, since the panel front is z = 0 wherever the device sits.
pub struct DeviceFit {
    pub size: DVec3,
    /// How far the front opening is inset from the device's outline, sideways and vertically.
    pub retention: [f64; 2],
    /// How far the device's frontmost point sits behind the panel front: its face is flush, or
    /// behind a lip for box-shaped devices, and whatever stands proud of the face sticks out; or
    /// behind a blank faceplate, against it or past the collar.
    pub recess: f64,
    pub front: Front,
    /// The nest's outline at depths through the plate, front first: each with its z.
    nest: Vec<(f64, Shapes)>,
    /// The cavity's outline: the device's, plus clearance.
    cavity: Shapes,
    /// What it was fitted with: the project's settings, or the device's own where it has them.
    build: Build,
    fit: Fit,
    /// The cage's outside: the cavity and a wall all round.
    outer: Shapes,
    /// The struts in the cage's open back, the gussets in front of them, the shoulders that keep a device with room
    /// in front of it or behind where it is (see [`cavity`]), the z where the cavity ends in front of the struts, and the z of the cage's back.
    struts: Shapes,
    gussets: Vec<Rise>,
    shoulders: Vec<Rise>,
    z_struts: f64,
    z_back: f64,
    latch: Latch,
}

/// What stands out of a wall along the cage, as a gusset in front of a strut does: its outline at its tallest, the
/// wall's face it stands on, which way it stands out of it, and how far at each z (see [`rise`]).
type Rise = (Contour, f64, f64, Vec<(f64, f64)>);

/// What the device looks like end-on, which no setting changes: its size, how deep its front and back
/// faces lie (see [`face`]), its outline, the outline of what stands out behind its back face, and
/// of all that's behind each millimeter up to RAIL in front of it.
pub struct Profile {
    pub size: DVec3,
    face: f64,
    back: f64,
    outline: Shapes,
    behind: Shapes,
    near: Vec<Shapes>,
}

impl Profile {
    pub fn new(tris: &[Tri]) -> Profile {
        let (lo, hi) = bounds(tris.iter().flatten().copied());
        let size = hi - lo;
        let mut rear = Sweep::rear(tris);
        let back = face(&rear);
        // What stands out behind the back face by more than a step: on a flat back, nothing. Then the outline,
        // a slab at a time.
        let depths = std::iter::once(back - 2.0 * FACE_STEP).chain(samples(size.z, SLAB).into_iter().map(|d| back + d));
        let mut silhouettes: Vec<Shapes> = depths.map(|depth| poly::tidy(rear.to(depth))).collect();
        let outline = silhouettes.last().cloned().unwrap_or_default();
        let near = silhouettes.drain(1..).take(RAIL as usize + 1).collect();
        let behind = silhouettes.pop().unwrap_or_default();
        Profile { size, face: face(&Sweep::front(tris)), back, outline, behind, near }
    }
}

impl DeviceFit {
    /// None where there's nothing to fit: no outline, or none left inside the clearance. With `room` for its cables in
    /// front, behind, left and right, it's behind a blank faceplate.
    pub fn new(tris: &[Tri], profile: &Profile, p: &Project, room: Option<[f64; 4]>) -> Option<DeviceFit> {
        let (size, face) = (profile.size, profile.face);
        // How far the front opening is inset from the device's outline: what holds it.
        let margin = |opening: &Shapes| {
            let across = poly::bounds(opening).map(|(a, b)| DVec2::new(b[0] - a[0], b[1] - a[1]));
            across.map_or(DVec2::ZERO, |across| (size.truncate() - across) / 2.0)
        };
        let (recess, nest, front) = match room {
            // Past the collar and the band of the cage it grips, which are closed all round, so the room is all
            // opening, which the cables bend out through. With none, the plate itself holds the device.
            // No less of it than the ridges that hold the device there are long, which so stay behind the band.
            Some([front, ..]) if front > 0.0 => {
                let front = front.max(2.0 * (p.fit.cage + SNAP) + ROUND);
                (p.build.plate + p.build.collar_depth + BAND + front, Vec::new(), Front::Blank)
            }
            Some(_) => (p.build.plate, Vec::new(), Front::Blank),
            None => {
                let (front, flush) = looks(tris, p, -face, face, 0.0);
                if margin(&flush(&mut front.clone(), 0.0).1).max_element() < MIN_RETENTION {
                    let (front, behind) = looks(tris, p, LIP_DEPTH - face, face, LIP);
                    (LIP_DEPTH - face, nest(front, behind, p.build.plate), Front::Lip)
                } else {
                    (-face, nest(front, flush, p.build.plate), Front::Flush)
                }
            }
        };
        let retention = nest.first().map_or(DVec2::ZERO, |(_, opening)| margin(opening)).to_array();
        let (cavity, struts, gussets, shoulders, z_struts) =
            cavity(profile, p, -size.z - recess, room.unwrap_or_default());
        let z_back = z_struts - p.build.back.max(p.build.wall);
        let outer = poly::rounded(&poly::offset(&cavity, p.build.wall), ROUND);
        let latch = Latch::new(&cavity, size.y, p)?;
        Some(DeviceFit {
            size,
            retention,
            recess,
            front,
            nest,
            cavity,
            build: p.build,
            fit: p.fit,
            outer,
            struts,
            gussets,
            shoulders,
            z_struts,
            z_back,
            latch,
        })
    }

    /// How far the device's mount reaches behind the panel, collar included, left and right of the device's middle:
    /// with room for cables on one side, further on that one.
    pub fn reach(&self) -> [f64; 2] {
        let (lo, hi) = poly::bounds(&self.outer).expect("a fit has an outline");
        [-lo[0], hi[0]].map(|x| x + self.fit.collar + self.build.wall)
    }

    /// Where the cavity reaches to, low and high.
    fn bounds(&self) -> (P2, P2) {
        poly::bounds(&self.cavity).expect("a fit has an outline")
    }

    /// How tall the cage is.
    pub fn height(&self) -> f64 {
        let (lo, hi) = self.bounds();
        hi[1] - lo[1] + 2.0 * self.build.wall
    }

    /// The device's mount on a panel `height` tall, in a frame of its own: the device's middle at x = 0, the
    /// panel's at y = 0, which the cage is centered on, and its front at z = 0. Where the panel is in the rack is
    /// the rack's to say: the same device on as tall a panel is the same mount.
    pub fn module(&self, height: f64) -> Module {
        let (b, fit) = (&self.build, &self.fit);
        let (t, wall, g) = (b.plate, b.wall, fit.collar);
        let (clo, chi) = self.bounds();
        let depth = self.depth(height);
        let ts = self.latch.tongues(depth, fit, b);
        let (need, room) = self.latch_room(depth, height);
        let latched = need.iter().zip(room).all(|(n, r)| *n <= r);
        let issue = (!latched).then_some(Issue::Unlatched { need, room });
        let [below, above] = if latched { ts.pads } else { [0.0; 2] };
        // Centered on the panel, pads and all.
        let shift = DVec3::new(0.0, (below - above - clo[1] - chi[1]) / 2.0, -self.recess);
        let (olo, ohi) = poly::bounds(&self.outer).expect("a fit has an outline");
        // The front outline runs straight up past the front, so the nest meets the front at it.
        let front = self.nest.first().map(|(_, s)| (PAST, s));
        let nest: Vec<(f64, Vec<Contour>)> = front
            .into_iter()
            .chain(self.nest.iter().map(|(z, s)| (*z, s)))
            .map(|(z, s)| (z, poly::translate(s, 0.0, shift.y)))
            .collect();

        let cavity = poly::translate(&self.cavity, 0.0, shift.y);

        let z_collar = b.z_collar();
        let shell = Solid::prism_z(poly::translate(&self.outer, 0.0, shift.y), self.z_back, -t).labeled("cage shell");
        // The cavity, right through the back, but for the struts there, which its cut leaves standing: SHY of the
        // cavity's own faces all round, and so on none of them.
        let open = poly::offset(&poly::difference(&self.cavity, &self.struts), -SHY);
        let mut cut = vec![
            Solid::prism_z(cavity.clone(), self.z_struts, -t + 1.0).labeled("cavity"),
            Solid::prism_z(poly::translate(&open, 0.0, shift.y), self.z_back - 1.0, self.z_struts + EPS)
                .labeled("back struts"),
        ];
        let latch::Parts { shell: pads, cut: slits, mut tongues, nubs: collar, outline } = if latched {
            self.latch(&ts, depth, shift)
        } else {
            latch::Parts { outline: self.outer.clone(), ..Default::default() }
        };
        let mut shell = [vec![shell], pads].concat();
        cut.extend(slits);

        // Collar: hollowed on its own with the cut running past both ends, then set exactly on the plate (see
        // `generate` in rack.rs). It follows the cage's outside, filleted where the pads stand out of it. On a tight
        // panel its top and bottom thin to what the panel leaves: with the latch, at least COLLAR.
        let outline = poly::closed(&outline, ROUND);
        let reach = g + wall + 1.0;
        let panel = poly::rect(olo[0] - reach, -height / 2.0 - shift.y, ohi[0] + reach, height / 2.0 - shift.y);
        let outer = poly::rounded(&poly::intersection(&poly::offset(&outline, g + wall), &panel), ROUND);
        let inside = poly::offset(&outline, g);
        let inside_x = poly::bounds(&inside).map_or([0.0; 2], |(lo, hi)| [lo[0], hi[0]]);
        let hollow = Solid::prism_z(poly::translate(&inside, 0.0, shift.y), z_collar - 1.0, -t + 1.0).labeled("collar");
        let outside = poly::union_polygons(poly::translate(&outer, 0.0, shift.y));
        let ilo = clo[1] + shift.y;
        let behind = if latched { latch::behind(z_collar) } else { z_collar };
        let stops = [0, 1].map(|w| latched.then(|| ts.stops(w)));
        let vents = if b.vents { self.vents(&cavity, shift, stops, behind) } else { Vec::new() };
        cut.extend(vents.iter().map(|v| v.cut(wall).labeled(v.name)));
        // Where the floor's ridges stand, across: between its openings, with air under the device (see below).
        let ridge = b.air / 2.0;
        let ridges = vents::ridges(&vents, ridge);
        let between = |w: usize| ts.between(w, latched);

        // What each part was made with, which the next fit is tuned from, where it's out of sight once it's
        // together: between the bottom tongues, in front of the openings, on the cage's floor, between its ridges,
        // and inside the collar's bottom. Both read from behind, as the cage goes in, the front up.
        let (x0, x1) = between(0);
        // The widest gap between the ridges, their fillets and a millimeter.
        let reach = RIDGE / 2.0 + 2.0 * ROUND + 1.0;
        let mut edges = vec![x0];
        edges.extend(ridges.iter().filter(|m| (x0..x1).contains(*m)).flat_map(|m| [m - reach, m + reach]));
        edges.push(x1);
        let widest = |a: &[f64], b: &[f64]| (a[1] - a[0]).total_cmp(&(b[1] - b[0]));
        let gap =
            edges.chunks(2).filter(|c| c.len() == 2).max_by(|a, b| widest(a, b)).map_or((x0, x1), |c| (c[0], c[1]));
        let fits = [format!("cage {}", said(fit.cage)), format!("collar {}", said(g))];
        let floor = (clo[1] + shift.y, wall, flat(&self.cavity, gap, clo[1]));
        cut.extend(label(fits, gap, (z_collar - BAND, -t), floor).map(|l| l.labeled("label")));
        // The collar's inside follows the pads round, its gap further out, and its bottom is flat in from there.
        let (x0, x1) = (x0 + g + ROUND, x1 - g - ROUND);
        let strip = |s: &Shapes| poly::bounds(&poly::intersection(s, &poly::rect(x0, -height, x1, height)));
        let bottom = strip(&inside).map_or(clo[1], |(lo, _)| lo[1]);
        let thick = bottom + shift.y - strip(&outside).map_or(bottom + shift.y, |(lo, _)| lo[1]);
        let fits = [format!("nest {}", said(fit.nest)), format!("collar {}", said(g))];
        let mut hollow = vec![hollow];
        let collar_floor = (bottom + shift.y, thick, flat(&inside, (x0, x1), bottom));
        hollow.extend(label(fits, (x0, x1), (z_collar, -t), collar_floor).map(|l| l.labeled("label")));

        if let Some((slot, tab)) = self.tab(between(1), shift, height, &vents) {
            hollow.push(slot);
            shell.push(tab);
        }
        let hollow = Solid::union(hollow);

        // The tongues go in bent after the cuts.
        tongues.insert(0, Solid::difference(Solid::union(shell), cut));
        let mut cage = vec![Solid::union(tongues)];
        // The floor's columns' ridges run from the cage's back to its front, meeting the floor in
        // fillets: under a tongue, which they'd keep from bending in, only to where the openings
        // beside it stop.
        for &mid in &ridges {
            let half = RIDGE / 2.0 + ROUND;
            let rib = poly::rounded_rect(
                mid - RIDGE / 2.0,
                ilo - EPS,
                mid + RIDGE / 2.0,
                ilo + ridge,
                ROUND.min(ridge / 2.0),
            );
            // The fillets end on the floor's face, along a line: none of their faces lies on it.
            let foot = poly::rect(mid - half - ROUND, ilo - EPS, mid + half + ROUND, ilo);
            let rib = poly::closed(&poly::union(&vec![vec![rib]], &foot), ROUND);
            let rib = poly::intersection(&rib, &poly::rect(mid - half, ilo - EPS, mid + half, ilo + ridge + 1.0));
            let under =
                latched && ts.pad_spans(0, wall).iter().any(|&(a, b)| a < mid + half + RAIL && b > mid - half - RAIL);
            let z1 = if under { behind } else { -t };
            cage.extend(rib.into_iter().map(|r| Solid::prism_z(r, self.z_back, z1).labeled("floor ridges")));
        }
        for (name, rises) in [("strut gussets", &self.gussets), ("device shoulders", &self.shoulders)] {
            for (shape, face, s, tips) in rises {
                let shape: Contour = shape.iter().map(|q| [q[0], q[1] + shift.y]).collect();
                cage.push(rise(&shape, face + shift.y, *s, tips).labeled(name));
            }
        }

        let (holds, nest) = (Solid::union(collar), pocket(&nest, -t - 1.0).labeled("nest"));
        let latch = latched.then_some(depth);
        Module { holds, hollow, inside: inside_x, outside, nest, cage: Solid::union(cage), shift, issue, latch, vents }
    }
}

/// What a part was made with, `v`, as it says it: to a hundredth, no trailing zeros.
fn said(v: f64) -> String {
    format!("{v:.2}").trim_end_matches('0').trim_end_matches('.').to_string()
}

/// On a face at y `face`, facing up, over a wall `thick`: across `x0..x1` and along `z0..z1`, a millimeter clear all
/// round, the version over its two `fits`, on a line or two, whichever is bigger in the room there is, up to TEXT; and
/// only where the face is `flat` all across and the wall holds it.
fn label(
    [a, b]: [String; 2],
    (x0, x1): (f64, f64),
    (z0, z1): (f64, f64),
    (face, thick, flat): (f64, f64, bool),
) -> Option<Solid> {
    let size = |lines: &[String]| {
        let (lo, hi) = poly::bounds(&poly::text(lines, TEXT, STROKE)).expect("a label says something");
        // The stroke is as wide at any size: only what it follows scales.
        let scale = |room: f64, run: f64| TEXT * (room - 2.0 - STROKE) / (run - STROKE);
        TEXT.min(scale(x1 - x0, hi[0] - lo[0])).min(scale(z1 - z0, hi[1] - lo[1]))
    };
    // Two lines where both come out as big: the last of the biggest.
    let layouts = [vec![VERSION.to_string(), a.clone(), b.clone()], vec![VERSION.to_string(), format!("{a} {b}")]];
    let lines = layouts.iter().max_by(|p, q| size(p).total_cmp(&size(q))).expect("a layout");
    let size = size(lines);
    if !(flat && size >= MIN_TEXT && thick >= 2.0 * SINK) {
        return None;
    }
    let says = poly::text(lines, size, STROKE);
    let (lo, hi) = poly::bounds(&says).expect("a label says something");
    // Seen from above, from behind, x runs to the left.
    let (center, at) = ([(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0], [(x0 + x1) / 2.0, (z0 + z1) / 2.0]);
    let place = |p: &P2| [at[0] - (p[0] - center[0]), at[1] + (p[1] - center[1])];
    let text = says.iter().flatten().map(|c| c.iter().map(place).collect()).collect();
    Some(Solid::through(text, (face - SINK, face + 1.0)))
}

/// Whether a face at y is flat to within STRAIGHT, as the latch's stretches are, less than a label sinks, across
/// `x0..x1`: all of the strip over it is in what's `open` over the face.
fn flat(open: &Shapes, (x0, x1): (f64, f64), y: f64) -> bool {
    let over = poly::rect(x0, y + STRAIGHT, x1, y + STRAIGHT + poly::RESOLUTION);
    poly::difference(&over, open).area() < 1e-6
}

/// A device's mount, in its own frame (see [`DeviceFit::module`]).
pub struct Module {
    /// What holds the cage in the collar: the latch's nubs.
    pub holds: Solid,
    /// The collar's outside, which what stands next to it on the faceplate joins, and what's cut from it: its
    /// inside, the slot in its rim over the middle of the cage's top, and its label.
    pub outside: Shapes,
    pub hollow: Solid,
    /// Where the collar's inside, which the cage slides into, ends left and right: what stands next to the collar on
    /// the faceplate runs on into it up to there.
    pub inside: [f64; 2],
    /// Cut from the faceplate.
    pub nest: Solid,
    pub cage: Solid,
    /// Device frame to the mount's.
    pub shift: DVec3,
    /// Why the cage isn't latched, if it isn't.
    pub issue: Option<Issue>,
    /// How far its nubs reach into its tongues, if it's latched.
    pub latch: Option<f64>,
    /// What the cage's openings are cut from.
    pub vents: Vec<Vent>,
}

/// How deep the device's face is behind the frontmost point a sweep starts from: where its silhouette first covers
/// half of what it does [`FACE_REACH`] in. LEDs and buttons standing proud of the face don't count. From the rear,
/// the same for its back face, behind which ports and plugs stand.
fn face(start: &Sweep) -> f64 {
    let mut whole = start.clone();
    let full = samples(FACE_REACH, SLAB).into_iter().map(|depth| whole.to(depth).area()).last().unwrap_or(0.0);
    // By steps to the one it happens in, then by halves onto the face itself: a step past it, the plane already
    // cuts into the rounding of the device's edges, where it runs so nearly flat that the mesh's facets kink the
    // outline. Each look goes on from the last that fell short.
    let (mut lo, mut hi, mut short) = (0.0, FACE_REACH, start.clone());
    while hi - lo > 1e-4 {
        let depth = if hi - lo > SLAB { lo + SLAB } else { (lo + hi) / 2.0 };
        let mut next = short.clone();
        if next.to(depth).area() >= full / 2.0 {
            hi = depth;
        } else {
            (lo, short) = (depth, next);
        }
    }
    hi
}

/// The cavity: the device's outline plus clearance, from the plate to its back face. The device's rearmost point is at
/// z = `rear`. Below it, air under all but the device's sides. Round it, `room` for its cables: in front, behind, left
/// and right. Returns the outline, where the struts in the open back stand, clear of whatever stands out behind the
/// device's back face, the gussets in front of them, the shoulders that keep the device where it has room in front or
/// behind, and the z where the cavity ends.
fn cavity(profile: &Profile, p: &Project, rear: f64, room: [f64; 4]) -> (Shapes, Shapes, Vec<Rise>, Vec<Rise>, f64) {
    let c = p.fit.cage;
    let [front, behind, sides @ ..] = room.map(|r| r.max(0.0));
    // Where the cavity ends: behind the device's back face, and its room there.
    let back = rear + profile.back - c;
    let end = back - behind;
    let mut outline = clean(&profile.outline, c);
    let device = poly::bounds(&outline);
    // With air under the device, the floor drops away between ledges along its sides, which it
    // rests on, their inner edges chamfered at 45 degrees. The channel reaches up into the outline,
    // so that wherever the underside lies, nothing is left between it and the air.
    let air = p.build.air;
    if let Some((lo, hi)) = device.filter(|(lo, hi)| air > 0.0 && hi[0] - lo[0] > 2.0 * (LEDGE + air)) {
        let (x0, x1, floor, mid) = (lo[0] + LEDGE, hi[0] - LEDGE, lo[1] - air, (lo[1] + hi[1]) / 2.0);
        let channel = vec![[x0 + air, floor], [x1 - air, floor], [x1, lo[1]], [x1, mid], [x0, mid], [x0, lo[1]]];
        outline = poly::union(&outline, &poly::rounded(&vec![vec![channel]], ROUND));
    }
    // Room for cables is more of the same outline, so one tube holds both: out past the device's end, lower than the
    // device at floor and ceiling, which leaves steps its end stands against. It starts half the device's height in,
    // as far as a round end reaches, and is as tall as the device is from there on, less the steps: one that's
    // lower at that end has no hollow over it.
    if let Some((lo, hi)) = device {
        let (height, half) = (hi[1] - lo[1], (hi[0] - lo[0]) / 2.0);
        let (step, inset) = (STEP.min(height / 4.0), (height / 2.0).min(half));
        let rooms = [(lo[0] + inset, lo[0] - sides[0]), (hi[0] - inset, hi[0] + sides[1])];
        for ((from, to), _) in rooms.into_iter().zip(sides).filter(|(_, room)| *room > 0.0) {
            let (x0, x1) = span(from, to);
            let nose = poly::intersection(&outline, &poly::rect(x0, lo[1] + step, x1, hi[1] - step));
            if let Some((a, b)) = poly::bounds(&nose) {
                outline = poly::union(&outline, &poly::rect(x0, a[1], x1, b[1]));
            }
        }
    }
    // Its inside corners rounded too, the only way that leaves the device all its room: by growing.
    let outline = poly::tidy(&poly::closed(&outline, ROUND));
    // Struts evenly across the device's width, in the middle of equal shares of it, from floor to ceiling,
    // meeting both in fillets FILLET big. Where a port or plug stands out behind the device, a strut
    // moves aside, a millimeter at a time and at most a quarter of its share, to where it's least in the
    // way, and is cut back around it, clear by at least ROUND, so the corners that leaves are round. Behind the room
    // for cables there are none: they leave through there.
    let ports = poly::offset(&profile.behind, c.max(ROUND));
    let (mut struts, mut gussets) = (Shapes::new(), Vec::new());
    if let (Some((lo, hi)), Some((left, right))) = (poly::bounds(&outline), device) {
        let width = right[0] - left[0];
        let bar = |x: f64| poly::rect(x - STRUT / 2.0, lo[1] - EPS, x + STRUT / 2.0, hi[1] + EPS);
        let blocked = |x: f64| poly::intersection(&bar(x), &ports).area();
        let n = 2.0 * (width / SPACING / 2.0).round().max(1.0);
        for i in 0..n as usize {
            let mid = left[0] + (i as f64 + 0.5) * width / n;
            let tries = (0..=(width / n / 4.0) as i32).flat_map(|d| [d, -d]).map(|d| mid + d as f64);
            let x = tries.min_by(|a, b| blocked(*a).total_cmp(&blocked(*b))).unwrap_or(mid);
            let (a, b) = (x - STRUT / 2.0, x + STRUT / 2.0);
            let around = |d: f64| poly::rect(a - d, lo[1] - d, b + d, hi[1] + d);
            // Kept as far as a fillet can fill between it and the walls, where they rise, as by a ledge.
            let walls = poly::difference(&around(3.0 * FILLET), &outline);
            let strut =
                poly::rounded(&poly::difference(&poly::closed(&poly::union(&bar(x), &walls), FILLET), &ports), ROUND);
            let keep = poly::intersection(&poly::offset(&outline, EPS), &around(2.0 * FILLET + 1.0));
            struts = poly::union(&struts, &poly::intersection(&strut, &keep));
            // From its front, a gusset up each wall at 45 degrees, as tall where it starts as the
            // device leaves room: from the wall's face under the strut to the device, with its
            // clearance, behind each millimeter in front of its back face. Under the device that's the
            // air and however much its back edge rounds off. It stays on the rail along the back,
            // clear of the openings.
            let Some((slo, shi)) = poly::bounds(&poly::intersection(&outline, &bar(x))) else { continue };
            for (s, face) in [(1.0, slo[1]), (-1.0, shi[1])] {
                let room = |k: usize| {
                    let device =
                        poly::intersection(&profile.near[k.min(profile.near.len() - 1)], &around(FILLET + 1.0));
                    poly::bounds(&poly::offset(&device, c))
                        .map_or(RAIL, |(dlo, dhi)| s * ([dlo, dhi][(s < 0.0) as usize][1] - face))
                };
                let mut h = RAIL.min(room(0));
                for k in 1..profile.near.len() {
                    if (k - 1) as f64 >= h {
                        break;
                    }
                    h = h.min(room(k) + (k - 1) as f64);
                }
                if h >= 0.5 {
                    let tips = vec![(end - EPS, h), (end, h), (end + h, 0.0)];
                    gussets.push((bump(a, b, face, s, h, [(ROUND, FILLET); 2]), face, s, tips));
                }
            }
        }
    }
    // With room behind the device, or in front, neither the struts nor the plate holds it there: the walls do,
    // thicker by a chamfer where its room starts, at each end of its floor and of its ceiling, on the columns the
    // openings leave there (see `vents`). Behind, shoulders it stands on, which as the cage prints lean out to their
    // full height: half the room at most, so they start in front of the struts, and none lower than a gusset may be,
    // where the struts are that near anyway. In front, ridges low enough to push it in over, which lean both ways.
    // Each stands a rail's half in from the device's end, clear of the corner, and ends short of the openings.
    let mut shoulders = Vec::new();
    if let Some((lo, hi)) = device {
        let (step, snap) = (STEP.min((hi[1] - lo[1]) / 4.0).min(behind / 2.0), c + SNAP);
        let face = rear + profile.size.z - profile.face;
        let behind = (step >= 0.5).then(|| (step, vec![(back - step, 0.0), (back, step)]));
        let ahead = (front > 0.0).then(|| (snap, vec![(face, 0.0), (face + snap, snap), (face + 2.0 * snap, 0.0)]));
        let (near, far) = (RAIL / 2.0, (COLUMN - RAIL / 2.0 - 2.0 * ROUND).min((hi[0] - lo[0]) / 2.0 - 2.0 * ROUND));
        let bars = [(lo[0] + near, lo[0] + far), (hi[0] - far, hi[0] - near)];
        for (x0, x1) in bars.into_iter().filter(|_| far - near >= 2.0 * ROUND) {
            let bar = poly::rect(x0, lo[1] - p.build.air - EPS, x1, hi[1] + EPS);
            let Some((blo, bhi)) = poly::bounds(&poly::intersection(&outline, &bar)) else { continue };
            for (s, wall) in [(1.0, blo[1]), (-1.0, bhi[1])] {
                for (h, tips) in [&behind, &ahead].into_iter().flatten() {
                    shoulders.push((bump(x0, x1, wall, s, *h, [(ROUND, ROUND); 2]), wall, s, tips.clone()));
                }
            }
        }
    }
    (outline, struts, gussets, shoulders, end)
}

/// Depths from 0 to `depth`, `step` apart, both ends included.
fn samples(depth: f64, step: f64) -> Vec<f64> {
    let n = (depth / step).ceil().max(1.0) as usize;
    (0..=n).map(|i| (i as f64 * step).min(depth)).collect()
}

/// The outline grown by `clearance` and a little further and shrunk back, which fills notches
/// narrower than 2 NOTCH, then faired: it runs clean, and only ever gets roomier.
fn clean(s: &Shapes, clearance: f64) -> Shapes {
    poly::fair(&poly::offset(&poly::offset(s, clearance + NOTCH), -NOTCH), FAIR)
}

/// From the lower of two numbers to the higher.
fn span(a: f64, b: f64) -> (f64, f64) {
    (a.min(b), a.max(b))
}

/// What stands `height` out of a wall's face at y = `face`, towards `s`, across `x0` to `x1`, in
/// the layer plane, each of its `ends` with its corners rounded and meeting the face in a fillet,
/// by the radii given. It reaches EPS into the wall, short of its face, so no edge runs along it.
fn bump(x0: f64, x1: f64, face: f64, s: f64, height: f64, ends: [(f64, f64); 2]) -> Contour {
    let (y0, y1) = span(face - s * 2.0 * EPS, face + s * height);
    let (w0, w1) = span(face - s * 2.0 * EPS, face - s * EPS / 2.0);
    let (b0, b1) = span(face - s * EPS, face + s * (height + 1.0));
    let [(left, l), (right, r)] = ends;
    let (u0, u1, fillet) = (x0 - l, x1 + r, l.max(r));
    let body = poly::sided_rect(x0, y0, x1, y1, left, right);
    let body = poly::union(&vec![vec![body]], &poly::rect(u0, w0, u1, w1));
    let shape = poly::tidy(&poly::intersection(&poly::closed(&body, fillet), &poly::rect(u0, b0, u1, b1)));
    shape.into_iter().map(|mut s| s.swap_remove(0)).max_by(|a, b| a.area().total_cmp(&b.area())).unwrap_or_default()
}

/// A [`bump`] through z, at each z of `tips` as tall as given, and straight between them: its outline through
/// all of them, less what lies over its top, cut along x. Where it ends at no height, it runs on down its slope to
/// under the wall's face, half as far as the bump reaches, so no edge of it lies on the face or on the bump's foot.
fn rise(shape: &Contour, face: f64, s: f64, tips: &[(f64, f64)]) -> Solid {
    const UNDER: f64 = EPS / 2.0;
    let (lo, hi) = poly::bounds(&vec![vec![shape.clone()]]).expect("a bump has an outline");
    // It came out of the tidying, which snaps it to the grid, a hair taller or shorter than the tips at their
    // tallest: squashed to just that, its top is theirs.
    let height = tips.iter().map(|t| t.1).fold(0.0, f64::max);
    let (base, tip) = if s > 0.0 { (lo[1], hi[1]) } else { (hi[1], lo[1]) };
    let squash = (face + s * height - base) / (tip - base);
    let shape: Contour = shape.iter().map(|q| [q[0], base + (q[1] - base) * squash]).collect();
    let (mut top, last) = (tips.to_vec(), tips.len() - 1);
    for (end, next) in [(0, 1), (last, last - 1)] {
        let ((z, h), (zn, hn)) = (top[end], top[next]);
        if h == 0.0 {
            top[end] = (z + (z - zn) * UNDER / hn, -UNDER);
        }
    }
    // What's over each run of slopes, out to a millimeter past the top: over a flat top there's nothing to cut, nor
    // over a step straight up.
    let far = face + s * (height + 1.0);
    let mut over: Vec<Contour> = Vec::new();
    for pair in top.windows(2) {
        let [(z0, h0), (z1, h1)] = [pair[0], pair[1]];
        if (h0 < height || h1 < height) && z0 != z1 {
            match over.last_mut().filter(|run| run[run.len() - 1] == [face + s * h0, z0]) {
                Some(run) => run.push([face + s * h1, z1]),
                None => over.push(vec![[face + s * h0, z0], [face + s * h1, z1]]),
            }
        }
    }
    for run in &mut over {
        run.extend([[far, run[run.len() - 1][1]], [far, run[0][1]]]);
    }
    let body = Solid::prism_z(vec![shape], top[0].0, top[last].0);
    Solid::difference(body, vec![Solid::prism_x(over, lo[0] - 1.0, hi[0] + 1.0)])
}

#[cfg(test)]
#[path = "mount_test.rs"]
mod tests;
