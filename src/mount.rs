//! One device's share of a rack: the nest it sits in, the collar on the faceplate, and the cage
//! that plugs into the collar and holds the rest of the device.
//!
//! Rack frame: X right seen from the front, Y up, Z towards the viewer with the panel front at
//! z = 0. Parts extend into negative z. The faceplate prints front down; its nest only grows away
//! from the front, so every layer rests on the one below, and it follows the device smoothly
//! (see [`pocket`]), whatever layer height it's printed at. The cage prints back down: a tube the
//! device slides into, open wherever it can be, ending in struts the device's back rests on.

use std::hash::{DefaultHasher, Hasher};
use std::rc::Rc;

use glam::{DVec2, DVec3};
use i_overlay::i_shape::float::area::Area;

use crate::csg::Solid;
use crate::mesh::{Tri, bounds};
use crate::poly::{self, Contour, P2, Shapes};
use crate::project::{Build, Fit, Settings};
use crate::rack::{CableConflict, Front, Issue};
use crate::silhouette::Sweep;
use crate::{Last, cached};

mod latch;
mod mark;
mod nest;
mod vents;

use latch::Latch;
pub use mark::Mark;
use mark::{Face, Joint};
pub(crate) use mark::{PanelCode, compare};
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
/// the walls bend when squeezed (but for a slot for cables behind a blank faceplate), and beside the tongues' free
/// ends, where they join that band, and COLUMN wide along its edges and between openings side by side, which carry the
/// cage as it stands. With air under the device, the columns in the floor stand a ridge RIDGE wide and half as tall as
/// the air into it.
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
/// quarter of a low device: steps the device's end stands against, with the cables' way between them.
const STEP: f64 = 3.0;
/// Room behind a device starts at shoulders this tall, or a quarter of a low device, that its back rests on. They run
/// on LAND flat at their full height, rather than ending in a point that prints lower than drawn, and breaks.
const SHOULDER: f64 = 5.0;
const LAND: f64 = 1.0;
/// Room in front of a device ends at posts on the faceplate, cones this wide at their tips, and at most as much wider
/// again each way where they stand on the plate.
const POST: f64 = 5.0;
/// The struts meet the cage's walls in fillets this big.
const FILLET: f64 = 5.0;
/// The tongues run where the device's top or underside is flat to within this.
const STRAIGHT: f64 = 0.2;
/// Half the gap between panels, so even the lowest collar clears the row below.
pub(crate) const RELIEF: f64 = 0.4;
/// Leave a margin around the 9.5 × 12.1 mm code and its 45° ramps.
const PAIR_WIDTH: f64 = 9.5;
const MARK_WIDTH: f64 = PAIR_WIDTH + 3.0;
const MARK_DEPTH: f64 = 14.5;
const CODE_GAP: f64 = 3.5;
const PANEL_COLUMN: f64 = 4.0 + CODE_GAP;

/// Everything about a device's mount that doesn't depend on where it sits in the rack. Layers are in the device frame
/// across and in the rack frame along z, since the panel front is z = 0 wherever the device sits.
pub struct DeviceFit {
    pub size: DVec3,
    /// How far the front opening is inset from the device's outline, sideways and vertically.
    pub retention: [f64; 2],
    /// How far the device's frontmost point sits behind the panel front: its face is flush, or
    /// behind a lip for box-shaped devices, and whatever stands proud of the face sticks out; or
    /// behind a blank faceplate, against it or its room in front behind it.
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
    /// The struts in the cage's open back, the gussets in front of them, the shoulders a device with room behind it
    /// rests on (see [`cavity`]), the z where the cavity ends in front of the struts, where the device's back rests,
    /// on them or on its shoulders, and the z of the cage's back.
    struts: Shapes,
    gussets: Vec<Rise>,
    shoulders: Vec<Rise>,
    z_struts: f64,
    z_rest: f64,
    z_back: f64,
    latch: Latch,
    /// Where a device that's round below rests on the floor run flat under it (see [`cavity`]): its lowest line,
    /// across, which the floor's openings leave a column under.
    keel: Option<f64>,
    /// Moving a hole or a whole row leaves the mount at this panel height unchanged.
    module: Last<f64, Rc<Module>>,
}

/// What stands out of a wall along the cage, as a gusset in front of a strut does: its outline at its tallest, the
/// wall's face it stands on, which way it stands out of it, and how far at each z (see [`rise`]).
type Rise = (Contour, f64, f64, Vec<(f64, f64)>);

/// What the device looks like end-on, which no setting changes: its size, how deep its front and back
/// faces lie (see [`face`]), its outline, the outline of what stands out behind its back face, and
/// of all that's behind each millimeter up to RAIL in front of it.
pub struct Profile {
    pub mesh_id: u64,
    pub size: DVec3,
    front: Sweep,
    pub(crate) face: f64,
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
        let behind = poly::tidy(rear.to(back - 2.0 * FACE_STEP));
        // We still sweep every slab, but only the ones near the rails and the final outline need tidying.
        let depths = samples(size.z, SLAB);
        let mut near = Vec::new();
        for &depth in &depths[..depths.len() - 1] {
            let seen = rear.to(back + depth);
            if depth <= RAIL {
                near.push(poly::tidy(seen));
            }
        }
        let outline = poly::tidy(rear.to(back + size.z));
        if size.z <= RAIL {
            near.push(outline.clone());
        }
        let front = Sweep::front(tris);
        // Hash normalized geometry once per import, independent of file name and rack position.
        let mut mesh = DefaultHasher::new();
        for point in tris.iter().flatten() {
            for v in point.to_array() {
                mesh.write(&v.to_le_bytes());
            }
        }
        Profile { mesh_id: mesh.finish(), size, face: face(&front), front, back, outline, behind, near }
    }
}

impl DeviceFit {
    /// None where there's nothing to fit: no outline, or none left inside the clearance. With `room` for its cables in
    /// front, behind, left and right, it's behind a blank faceplate.
    pub fn new(profile: &Profile, p: &Settings) -> Option<DeviceFit> {
        let room = p.room;
        let (size, face) = (profile.size, profile.face);
        // How far the front opening is inset from the device's outline: what holds it.
        let margin = |opening: &Shapes| {
            let across = poly::bounds(opening).map(|(a, b)| DVec2::new(b[0] - a[0], b[1] - a[1]));
            across.map_or(DVec2::ZERO, |across| (size.truncate() - across) / 2.0)
        };
        let (recess, nest, front) = match room {
            // Against the plate, which holds it, or as far behind it as it has room in front, where the plate's posts
            // do (see `posts`).
            Some([front, ..]) => (p.build.plate + front.max(0.0), Vec::new(), Front::Blank),
            None => {
                let (front, flush) = looks(&profile.front, p, -face, face, 0.0);
                if margin(&flush(&mut front.clone(), 0.0).1).max_element() < MIN_RETENTION {
                    let (front, behind) = looks(&profile.front, p, LIP_DEPTH - face, face, LIP);
                    (LIP_DEPTH - face, nest(front, behind, p.build.plate), Front::Lip)
                } else {
                    (-face, nest(front, flush, p.build.plate), Front::Flush)
                }
            }
        };
        let retention = nest.first().map_or(DVec2::ZERO, |(_, opening)| margin(opening)).to_array();
        let (cavity, struts, gussets, shoulders, [z_struts, z_rest], keel) =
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
            z_rest,
            z_back,
            latch,
            keel,
            module: Last::default(),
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
    pub fn module(&self, height: f64) -> Rc<Module> {
        cached(&self.module, height, || Rc::new(self.build_module(height)))
    }

    fn build_module(&self, height: f64) -> Module {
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
        let mut joint = Joint::default();
        let latch::Parts { shell: pads, cut: slits, mut tongues, nubs: collar, catches, outline } = if latched {
            self.latch(&ts, depth, shift, &mut joint)
        } else {
            latch::Parts { outline: self.outer.clone(), ..Default::default() }
        };
        let mut shell = [vec![shell], pads].concat();
        cut.extend(slits);

        // Collar: hollowed on its own with the cut running past both ends, then set exactly on the plate (see
        // `generate` in rack.rs). It follows the cage's outside, filleted where the pads stand out of it. On a tight
        // panel its top and bottom thin to what the panel leaves: with the latch, at least COLLAR.
        let outline = poly::closed(&outline, ROUND);
        let (plo, phi) = poly::bounds(&outline).unwrap_or((olo, ohi));
        let bent = if latched { 2.0 * fit.preload.max(0.0) } else { 0.0 };
        let mut print = [phi[0] - plo[0], phi[1] - plo[1] + bent, -t - self.z_back];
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
        let vents = self.vent(&cavity, shift, stops, behind, &mut cut);
        let mut hollow = vec![hollow];
        let tab = self.tab(ts.between(1, latched), shift, height, &outside, &vents, &mut joint);
        let has_tab = tab.is_some();
        let slot = tab.map(|(cut, tab, slot)| {
            hollow.push(cut);
            shell.push(tab);
            slot
        });
        let hollow = Solid::union(hollow);

        // At the device's rear support the side stays solid, even with a cable opening behind it.
        let lettering = (|| {
            let [back, front] = self.side_land();
            let back = back.max(self.z_back);
            let open = vents.iter().any(|v| v.name == "side openings");
            let front = if open { front } else { front.max(back + MARK_DEPTH) }.min(z_collar - g);
            if b.collar_depth < MARK_DEPTH || front - back < MARK_DEPTH || wall < RELIEF {
                return None;
            }
            let right = flat(&self.outer, [ohi[0] - FAIR, olo[1]], ohi, 1);
            let left = flat(&self.outer, olo, [olo[0] + FAIR, ohi[1]], 1);
            if right.is_none() && left.is_none() {
                return None;
            }
            let (lo, hi) = poly::bounds(&outside)?;
            let (mut x, width) = flat(&outside, lo, [hi[0], lo[1] + FAIR], 0)?;
            // Keep the roots of the raised letters out of the collar's bore, even on a thin rim.
            let fits = |needed: f64| {
                let span = needed / 2.0;
                let over = poly::intersection(&inside, &poly::rect(x - span, -height, x + span, height));
                poly::bounds(&over).is_some_and(|(a, _)| a[1] + shift.y - lo[1] >= RELIEF)
            };
            let z = (z_collar - t) / 2.0;
            let both = MARK_WIDTH + PANEL_COLUMN;
            let panel_at = if let Some(flat) = [width, both].into_iter().find(|&w| width >= both && fits(w)) {
                let offset = (PAIR_WIDTH + CODE_GAP) / 2.0;
                let at = [x - offset, lo[1], z];
                x += PANEL_COLUMN / 2.0;
                Some((at, flat / 2.0 - offset))
            } else if fits(MARK_WIDTH) {
                None
            } else {
                return None;
            };
            joint.trace(&[[b.collar_depth, g]]);
            for ring in outline.iter().chain(&inside).flatten() {
                joint.trace(ring);
            }
            let mark = joint.mark([phi[0] - plo[0], phi[1] - plo[1]], latched, has_tab);
            // A scanned device can have a flat side on just one wall.
            for (land, face, side) in [(right, ohi[0], Face::Right), (left, olo[0], Face::Left)] {
                if let Some((mid, _)) = land {
                    shell.push(mark.stamp(mid + shift.y, face, (back + front) / 2.0, side));
                }
            }
            let square = mark.stamp(x, lo[1], z, Face::Collar);
            let xmax = if right.is_some() { phi[0].max(ohi[0] + RELIEF) } else { phi[0] };
            let xmin = if left.is_some() { plo[0].min(olo[0] - RELIEF) } else { plo[0] };
            print[0] = xmax - xmin;
            Some(Lettering { mark, square, panel_at })
        })();

        // The tongues go in bent after the cuts.
        tongues.insert(0, Solid::difference(Solid::union(shell), cut));
        let mut cage = vec![Solid::union(tongues)];
        // The floor's columns carry the cage as it stands, and under a device that's round below, the device too. A
        // rib under each, outside, as deep as the collar's bottom in front of it, which the panel leaves room for,
        // stiffens it, and with air under the device, a ridge on it inside, RIDGE wide and half as tall as the air.
        // Under a tongue, which they'd keep from bending in, both run only to where the openings beside it stop.
        // Elsewhere the ridge runs on into the collar, and the rib stops a collar's clearance short of it, which it
        // would stand against before the cage meets the plate.
        let raised = b.air / 2.0;
        let columns = vents::columns(&vents);
        let under = |mid: f64| {
            let half = RIDGE / 2.0 + ROUND;
            latched && ts.pad_spans(0, wall).iter().any(|&(a, b)| a < mid + half + RAIL && b > mid - half - RAIL)
        };
        let (face, reach, mut low) = (ilo - wall, RIDGE / 2.0 + ROUND, plo[1] + shift.y);
        for &mid in &columns {
            let end = |clear: f64| if under(mid) { behind } else { clear };
            if raised > 0.0 {
                let rib = ridge(mid, ilo, raised, false);
                cage.extend(rib.into_iter().map(|r| Solid::prism_z(r, self.z_back, end(-t)).labeled("floor ridges")));
            }
            let below = poly::intersection(&outside, &poly::rect(mid - reach, -height, mid + reach, height));
            if let Some((lo, _)) = poly::bounds(&below).filter(|(lo, _)| lo[1] < face) {
                let rib = ridge(mid, face, face - lo[1], true);
                let z1 = end(z_collar - g);
                cage.extend(rib.into_iter().map(|r| Solid::prism_z(r, self.z_back, z1).labeled("floor ribs")));
                low = low.min(lo[1]);
            }
        }
        print[1] += plo[1] + shift.y - low;
        for (name, rises) in [("strut gussets", &self.gussets), ("device shoulders", &self.shoulders)] {
            for (shape, face, s, tips) in rises {
                let shape: Contour = shape.iter().map(|q| [q[0], q[1] + shift.y]).collect();
                cage.push(rise(&shape, face + shift.y, *s, tips).labeled(name));
            }
        }

        let posts = self.posts(shift.y);
        let stand = if posts.is_empty() { 0.0 } else { self.recess - t };
        let holds = Solid::union([collar, posts].concat());
        let pocket = pocket(&nest, -t - 1.0).labeled("nest");
        let opening = nest.into_iter().next().map(|(_, contours)| contours).unwrap_or_default();
        let latch = latched.then_some(depth);
        let cage = Solid::union(cage);
        Module {
            lettering,
            holds,
            catches,
            slot,
            opening,
            posts: stand,
            hollow,
            inside: inside_x,
            outside,
            nest: pocket,
            cage,
            print,
            shift,
            issue,
            latch,
            vents,
        }
    }
}

impl DeviceFit {
    /// What keeps a device behind a blank faceplate out of its room in front: two posts on the plate, on the device's
    /// centerline, as far out as leaves their feet a millimeter inside its ends, and at least that inside its top and
    /// bottom, clear of the cage's walls; reaching back to it. Each is a cone, POST across at its tip, widening to the
    /// plate by as much each way as it's tall, POST at most: broad for its height, so it doesn't snap off, and
    /// narrowing as it prints. It meets the plate in a fillet FILLET big, tangent to both, where the device leaves room
    /// for it, which it leaves the cone first, and a device that leaves no room has none. They run on EPS into the
    /// plate, so no edge of theirs lies on its back but the fillet's, which meets it flat. The device's middle is `up`
    /// from the mount's.
    fn posts(&self, up: f64) -> Vec<Solid> {
        let (base, top, mid) = (-self.build.plate, -self.recess, self.size.y / 2.0 + up);
        let (room, tall) = ((self.size.x / 4.0).min(self.size.y / 2.0) - 1.0, base - top);
        if self.front != Front::Blank || tall <= 0.0 || room <= self.build.wall / 2.0 {
            return Vec::new();
        }
        let tip = (POST / 2.0).min(room);
        let foot = tip + tall.min(POST).min(room - tip);
        let (lean, slant) = ((foot - tip) / tall, ((foot - tip) / tall).hypot(1.0));
        let fillet = FILLET.min((room - foot) / (slant - lean));
        // In (from the axis, z): the fillet's arc from the plate on round to the cone, or the cone on into the plate.
        let feet = if fillet > ROUND {
            let wide = foot - lean * fillet + fillet * slant;
            let mut arc = poly::arc([wide, base - fillet], fillet, 90.0, 90.0 - lean.atan().to_degrees());
            arc[0] = [wide, base];
            [vec![[wide, base + EPS]], arc].concat()
        } else {
            vec![[foot + lean * EPS, base + EPS]]
        };
        let x = self.size.x / 2.0 - 1.0 - feet[0][0];
        let outline = [vec![[0.0, base + EPS]], feet, vec![[tip, top], [0.0, top]]].concat();
        let post = |x: f64| Solid::Revolve { contour: outline.clone(), at: [x, mid] }.labeled("post");
        [-x, x].map(post).into()
    }
}

/// Center on the widest flat run of the outside wall, clear of the corners.
fn flat(wall: &Shapes, lo: P2, hi: P2, axis: usize) -> Option<(f64, f64)> {
    let strip = poly::intersection(wall, &poly::rect(lo[0], lo[1], hi[0], hi[1]));
    let (a, b) = strip
        .iter()
        .filter_map(poly::bounds)
        .map(|(a, b)| (a[axis], b[axis]))
        .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))?;
    (b - a >= MARK_WIDTH).then_some(((a + b) / 2.0, b - a))
}

/// A ridge RIDGE wide along z, `tall` off a floor's face at `face`, up from its inside or `down` from its outside: it
/// meets the face in fillets that end on it along a line, so none of their faces lies on it, and runs EPS on into the
/// floor.
fn ridge(mid: f64, face: f64, tall: f64, down: bool) -> Shapes {
    let s = if down { -1.0 } else { 1.0 };
    let (near, far, half) = (face - s * EPS, face + s * tall, RIDGE / 2.0 + ROUND);
    let (y0, y1) = span(near, far);
    let rib = poly::rounded_rect(mid - RIDGE / 2.0, y0, mid + RIDGE / 2.0, y1, ROUND.min(tall / 2.0));
    let (y0, y1) = span(near, face);
    let rib = poly::closed(&poly::union(&rib, &poly::rect(mid - half - ROUND, y0, mid + half + ROUND, y1)), ROUND);
    let (y0, y1) = span(near, far + s);
    poly::intersection(&rib, &poly::rect(mid - half, y0, mid + half, y1))
}

/// We add both codes after identifying the panel, so the lettering can't change its ID.
pub struct Lettering {
    pub mark: Mark,
    pub square: Solid,
    /// Center of the panel code and how far its position dashes can run to the left on solid wall.
    pub panel_at: Option<([f64; 3], f64)>,
}

/// A device's mount, in its own frame (see [`DeviceFit::module`]).
pub struct Module {
    pub lettering: Option<Lettering>,
    /// What stands on the faceplate for it besides the collar: the latch's nubs, and
    /// behind a blank faceplate the posts that keep the device out of its room in front, and how far off the plate
    /// those stand.
    pub holds: Solid,
    pub posts: f64,
    /// A cable cut goes through the whole collar, even where we can only see the opening from the front.
    catches: Vec<Contour>,
    slot: Option<Contour>,
    opening: Vec<Contour>,
    /// The collar's outside, which what stands next to it on the faceplate joins, and what's cut from it: its
    /// inside and the slot in its rim over the middle of the cage's top.
    pub outside: Shapes,
    pub hollow: Solid,
    /// Where the collar's inside, which the cage slides into, ends left and right: what stands next to the collar on
    /// the faceplate runs on into it up to there.
    pub inside: [f64; 2],
    /// Cut from the faceplate.
    pub nest: Solid,
    pub cage: Solid,
    /// How big the cage prints, on its back: across and up, pads and all, its tongues printed bent out by the
    /// preload, and how long it is.
    pub print: [f64; 3],
    /// Device frame to the mount's.
    pub shift: DVec3,
    /// Why the cage isn't latched, if it isn't.
    pub issue: Option<Issue>,
    /// How far its nubs reach into its tongues, if it's latched.
    pub latch: Option<f64>,
    /// What the cage's openings are cut from.
    pub vents: Vec<Vent>,
}

impl Module {
    pub fn cable_conflict(&self, at: P2, radius: f64) -> Option<CableConflict> {
        let touches = |c: &Contour| poly::distance(c, at) < radius || poly::inside(std::slice::from_ref(c), at);
        if self.catches.iter().any(touches) {
            Some(CableConflict::Catch)
        } else if self.slot.as_ref().is_some_and(touches) {
            Some(CableConflict::Slot)
        } else if poly::inside(&self.opening, at) && poly::distance(&self.opening, at) >= radius {
            Some(CableConflict::Miss)
        } else {
            None
        }
    }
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
/// device's back face, the gussets in front of them, the shoulders the device rests on where it has room behind,
/// the z where the cavity ends and where the device's back rests, and its keel (see [`DeviceFit`]).
fn cavity(
    profile: &Profile,
    p: &Settings,
    rear: f64,
    room: [f64; 4],
) -> (Shapes, Shapes, Vec<Rise>, Vec<Rise>, [f64; 2], Option<f64>) {
    let c = p.fit.cage;
    let [_, behind, sides @ ..] = room.map(|r| r.max(0.0));
    // Where the cavity ends: behind the device's back face, and its room there.
    let back = rear + profile.back - c;
    let end = back - behind;
    let own = clean(&profile.outline, c);
    let (mut outline, device) = (own.clone(), poly::bounds(&own));
    // With air under the device, the floor drops away between ledges along its sides, which it
    // rests on, their inner edges chamfered at 45 degrees. The channel reaches up into the outline,
    // so that wherever the underside lies, nothing is left between it and the air.
    let air = p.build.air;
    if let Some((lo, hi)) = device.filter(|(lo, hi)| air > 0.0 && hi[0] - lo[0] > 2.0 * (LEDGE + air)) {
        let (x0, x1, floor, mid) = (lo[0] + LEDGE, hi[0] - LEDGE, lo[1] - air, (lo[1] + hi[1]) / 2.0);
        let channel = vec![[x0 + air, floor], [x1 - air, floor], [x1, lo[1]], [x1, mid], [x0, mid], [x0, lo[1]]];
        outline = poly::union(&outline, &poly::rounded(&vec![vec![channel]], ROUND));
    }
    // Where the device's underside or its top doesn't run flat for as far as the latch needs at the very least, as
    // under one that's round below, the wall does anyway, as far as its tongues need at their longest, at the level
    // the device reaches to: its sides lean back to the device at 45 degrees, and what's hollow between is no more
    // than the curve is deep there. Only where the device is wider than that by a round at each end, and never
    // under one over air: there the ledges hold it, which the flat would take away.
    let mut keel = None;
    if let Some((lo, hi)) = device {
        let (mid, left, right) = ((lo[1] + hi[1]) / 2.0, lo[0] + ROUND, hi[0] - ROUND);
        let (least, need) = latch::flats(&p.fit, &p.build);
        // Measured as the latch does (see `Latch::new`).
        let walls = [(lo[1], -c + STRAIGHT, 1.0), (hi[1], profile.size.y + c - STRAIGHT, -1.0)];
        for ((level, to, s), least) in walls.into_iter().zip(least).filter(|((.., s), _)| air == 0.0 || *s < 0.0) {
            let (y0, y1) = span(level - s, to);
            let flat = poly::bounds(&poly::intersection(&outline, &poly::rect(lo[0] - 1.0, y0, hi[0] + 1.0, y1)));
            let Some((a, b)) = flat.map(|(a, b)| (a[0], b[0])).filter(|(a, b)| b - a < least && need <= right - left)
            else {
                continue;
            };
            if s > 0.0 {
                keel = Some((a + b) / 2.0);
            }
            let x = ((a + b) / 2.0).clamp(left + need / 2.0, right - need / 2.0);
            let (x0, x1, lean) = (x - need / 2.0, x + need / 2.0, (mid - level).abs());
            let under = vec![[x0, level], [x1, level], [x1 + lean, mid], [x0 - lean, mid]];
            let within = poly::rect(lo[0], lo[1], hi[0], hi[1]);
            outline = poly::union(&outline, &poly::intersection(&under, &within));
        }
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
    // What stands on a wall reaches no further out than half into it: where the wall steps up beside it, as under a
    // ledge, or leans in over it, as round a curved device, it would come out of the cage's outside.
    let within = poly::offset(&outline, p.build.wall / 2.0);
    let clipped = |shape: Contour| largest(poly::tidy(&poly::intersection(&shape, &within)));
    if let (Some((lo, hi)), Some((left, right))) = (poly::bounds(&outline), device) {
        let width = right[0] - left[0];
        let bar = |x: f64| poly::rect(x - STRUT / 2.0, lo[1] - EPS, x + STRUT / 2.0, hi[1] + EPS);
        let blocked = |x: f64| poly::intersection(&bar(x), &ports).area();
        let n = 2.0 * (width / SPACING / 2.0).round().max(1.0);
        for i in 0..n as usize {
            let mid = left[0] + (i as f64 + 0.5) * width / n;
            let (mut x, mut least) = (mid, blocked(mid));
            for d in (1..=(width / n / 4.0) as i32).flat_map(|d| [d, -d]) {
                if least == 0.0 {
                    break;
                }
                let at = mid + d as f64;
                let area = blocked(at);
                if area < least {
                    (x, least) = (at, area);
                }
            }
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
            // clear of the openings. Where the device slopes over the strut and the wall falls away under the
            // gusset's fillets, as round a curved device, a bump would hang over it: there it's filled from where
            // the wall is furthest out, and follows it (see `swell`). A ledge beside the strut is no such slope.
            let wall = |within: &Shapes| poly::bounds(&poly::intersection(&outline, within));
            let halves = [poly::rect(a, lo[1] - EPS, x, hi[1] + EPS), poly::rect(x, lo[1] - EPS, b, hi[1] + EPS)];
            let (Some((slo, shi)), Some((wlo, whi)), [Some((llo, lhi)), Some((rlo, rhi))]) = (
                wall(&bar(x)),
                wall(&around(FILLET + 1.0)),
                halves.map(|h| poly::bounds(&poly::intersection(&own, &h))),
            ) else {
                continue;
            };
            let walls = [(1.0, slo[1], wlo[1], llo[1] - rlo[1]), (-1.0, shi[1], whi[1], lhi[1] - rhi[1])];
            for (s, face, far, slope) in walls {
                let hangs = slope.abs() > STRAIGHT && (far - face).abs() > STRAIGHT;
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
                let tips = |h: f64| vec![(end - EPS, h), (end, h), (end + h, 0.0)];
                if h >= 0.5 && hangs {
                    // As tall over the wall under the strut as a bump would be, where the rail leaves it that.
                    let h = RAIL.min(h + (far - face).abs());
                    gussets.push((swell(&outline, a, b, far, s, h), far, s, tips(h)));
                } else if h >= 0.5 {
                    gussets.push((clipped(bump(a, b, face, s, h, [(ROUND, FILLET); 2])), face, s, tips(h)));
                }
            }
        }
    }
    // With room behind the device, the struts don't hold it there: the walls do, thicker by a chamfer where its room
    // starts, at each end of its floor and of its ceiling, on the columns the openings leave there (see `vents`):
    // shoulders it rests on, which as the cage prints lean out to their full height: in half the room at most, so they
    // start in front of the struts, and none lower than a gusset may be, where the struts are that near anyway. They
    // run from half into the side wall, which they so brace; beside room for cables, where there's no wall, they
    // stand free a rail's half in from the device's end. All end short of the openings.
    let mut shoulders = Vec::new();
    let step = device.map_or(0.0, |(lo, hi)| SHOULDER.min((hi[1] - lo[1]) / 4.0).min(behind / 2.0 - LAND));
    if let Some((lo, hi)) = device.filter(|_| step >= 0.5) {
        let tips = vec![(back - step - LAND, 0.0), (back - LAND, step), (back, step)];
        let far = (COLUMN - RAIL / 2.0 - 2.0 * ROUND).min((hi[0] - lo[0]) / 2.0 - 2.0 * ROUND);
        for (k, end) in [lo[0], hi[0]].into_iter().enumerate() {
            // Square where they run into the wall, rounded where they stand free.
            let into = sides[k] == 0.0;
            let (near, free) = if into { (-p.build.wall / 2.0, (0.0, 0.0)) } else { (RAIL / 2.0, (ROUND, ROUND)) };
            if far - near < 2.0 * ROUND {
                continue;
            }
            let (x0, x1, ends) = match k {
                0 => (end + near, end + far, [free, (ROUND, ROUND)]),
                _ => (end - far, end - near, [(ROUND, ROUND), free]),
            };
            let bar = poly::rect(x0.max(lo[0]), lo[1] - p.build.air - EPS, x1.min(hi[0]), hi[1] + EPS);
            let Some((blo, bhi)) = poly::bounds(&poly::intersection(&outline, &bar)) else { continue };
            for (s, wall) in [(1.0, blo[1]), (-1.0, bhi[1])] {
                shoulders.push((clipped(bump(x0, x1, wall, s, step, ends)), wall, s, tips.clone()));
            }
        }
    }
    (outline, struts, gussets, shoulders, [end, back], keel)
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
    let body = poly::union(&body, &poly::rect(u0, w0, u1, w1));
    let shape = poly::tidy(&poly::intersection(&poly::closed(&body, fillet), &poly::rect(u0, b0, u1, b1)));
    largest(shape)
}

/// The biggest of some shapes' outlines.
fn largest(shapes: Shapes) -> Contour {
    shapes.into_iter().map(|mut s| s.swap_remove(0)).max_by(|a, b| a.area().total_cmp(&b.area())).unwrap_or_default()
}

/// What a [`bump`] with FILLET at its ends is on a wall that falls away beside it, as round a curved device:
/// `outline`'s wall `s` from its middle, across `x0` to `x1`, filled level to `height` from y = `face`, where the wall
/// is furthest out under it and its fillets. It meets the wall in those wherever the wall runs, and reaches EPS into
/// it, short of its face where the wall is as tall itself, so no edge runs along that.
fn swell(outline: &Shapes, x0: f64, x1: f64, face: f64, s: f64, height: f64) -> Contour {
    let reach = FILLET + 1.0;
    let (y0, y1) = span(face - s * 3.0 * FILLET, face + s * height);
    let within = poly::offset(outline, EPS / 2.0);
    let walls = poly::difference(&poly::rect(x0 - 3.0 * FILLET, y0, x1 + 3.0 * FILLET, y1), &within);
    let filled = poly::closed(&poly::union(&poly::rect(x0, y0, x1, y1), &walls), FILLET);
    let level = poly::rounded(&poly::intersection(&filled, &poly::rect(x0 - reach, y0, x1 + reach, y1)), ROUND);
    let shape = poly::tidy(&poly::intersection(&level, &poly::offset(outline, EPS)));
    largest(shape)
}

/// A [`bump`] through z, at each z of `tips` as tall as given, and straight between them: its outline through
/// all of them, less what lies over its top, cut along x. Where it ends at no height, it runs on down its slope to
/// under the wall's face, half as far as the bump reaches, so no edge of it lies on the face or on the bump's foot.
fn rise(shape: &Contour, face: f64, s: f64, tips: &[(f64, f64)]) -> Solid {
    const UNDER: f64 = EPS / 2.0;
    let (lo, hi) = poly::bounds(shape).expect("a bump has an outline");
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
