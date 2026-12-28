//! The cage's openings: through each wall, between the rails, as few and as big as bridges allow.

use glam::{DVec2, DVec3};

use super::{BAND, COLUMN, DeviceFit, EPS, LAND, RAIL, ROUND, SHOULDER, STEP, STRAIGHT, span};
use crate::csg::Solid;
use crate::poly::{self, Contour, P2};
use crate::rack::Front;

/// The share of the device's depth that the cage's side walls hold closed in front of where its back rests.
const CLOSED: f64 = 0.2;
/// The cable bay can span more than the sides above the rear support, where the four corners flex as we print.
const REAR_SPAN: f64 = 100.0;
const SIDE_SPAN: f64 = 70.0;
/// The flare at each end of a brace stiffens the corner and shortens the bridge under it.
const FLARE: f64 = 2.0 * RAIL;
/// A shallower recess often loses to the moving tip when the slicer looks for a corner to hide its seam.
const GROOVE: f64 = 0.5;
/// Leave this much wall even at the bottom of the groove.
const SKIN: f64 = 2.0;
/// The longest an opening's top edge may bridge when the cage prints standing on its back.
const BRIDGE: f64 = 18.0;
/// A wall turns at a corner, rather than running on, past this sine of its angle.
const BEND: f64 = 0.1;
/// Behind a blank faceplate, the widest cable a slot from a side opening on to the collar lets out.
const SLOT: f64 = 10.0;
/// Under a device that's round below, the longest the floor's column under it runs between braces: it carries the
/// device, and a strip of floor that narrow sags with the cube of its span, millimeters over a deep device's length.
pub(super) const SPAN: f64 = 40.0;

impl DeviceFit {
    /// The solid side wall around the rear support, between the two possible runs of vents.
    pub(super) fn side_land(&self) -> [f64; 2] {
        [self.z_rest - SHOULDER - LAND - RAIL, self.z_rest + RAIL.max(CLOSED * self.size.z)]
    }

    /// Openings between the band at the back and the band the collar grips, through each wall only, planned on its
    /// inside face unrolled: how far along it, and z. The floor's keep to its flat stretch: beyond it the device rests
    /// on ledges, and under one that's round below they leave a column under its lowest line, which it rests on. The
    /// sides' run from just above those round whatever bevels or curves the device has to its top corners, and the
    /// top's on round to those. Where a side's meet the top's or the floor's, a COLUMN apart, those give way: the
    /// sides' are small enough. Between the latch's tongues the top and bottom ones reach the collar's band, a BAND
    /// clear of their free ends, and further back the outermost step out beside the tongues, leaning `Build::overhang`,
    /// a rail short of their slits, to the wall's ends. Where the tongues leave no room between them, the openings stop
    /// a rail short of them. The sides stay closed where they hold up the device's back corners and round its
    /// shoulders, are braced on long runs, and behind a blank faceplate a slot SLOT wide runs on
    /// from each through that band to the collar, for cables. Its cavity in the mount's frame is `cavity`, `shift` from
    /// the device's; the `stops` are where the pads of a latched wall's tongues end towards the middle, and `behind`
    /// how far forward the openings behind the tongues reach.
    pub(super) fn vent(
        &self,
        cavity: &[Contour],
        shift: DVec3,
        stops: [Option<[f64; 2]>; 2],
        behind: f64,
        cut: &mut Vec<Solid>,
    ) -> Vec<Vent> {
        let b = &self.build;
        if !b.vents {
            return Vec::new();
        }
        let (end, z_collar, lean) = (self.z_struts, b.z_collar(), b.lean());
        let (clo, chi) = self.bounds();
        let (ilo, ihi) = (clo[1] + shift.y, chi[1] + shift.y);
        let mut vents = Vec::new();
        let (v0, front) = (end + RAIL, z_collar - BAND);
        // The sides open behind where the device's back rests too, with room there, short of its shoulders.
        let [rest, closed] = self.side_land();
        for ring in cavity {
            let corners = unrolled(ring);
            let m = corners.len() - 1;
            let at = |i: usize| DVec2::from(corners[i].1);
            let longest = |i: &usize, j: &usize| {
                (corners[*i + 1].0 - corners[*i].0).total_cmp(&(corners[*j + 1].0 - corners[*j].0))
            };
            // The ceiling's flat stretch, and the run of stretches facing up round it. A stretch strays STRAIGHT from
            // its line, so the ceiling's may end twice that under the top: no tighter, or a top that's a hair off
            // level, as a scanned device's is, has no ceiling, and its cage no openings.
            let up = |i: usize| at(i).x - at(i + 1).x >= (at(i + 1).y - at(i).y).abs();
            let top = |i: &usize| up(*i) && ihi - at(*i).y.min(at(*i + 1).y) <= 2.0 * STRAIGHT;
            let Some(ceiling) = (0..m).filter(top).max_by(longest) else { continue };
            let (mut t0, mut t1) = (ceiling, ceiling + 1);
            while t0 > 0 && up(t0 - 1) {
                t0 -= 1;
            }
            while t1 < m && up(t1) {
                t1 += 1;
            }
            // Where the outline climbs past the ledges, going up the right side and coming down the
            // left: far enough past their rounded corners with the sides that the openings' own
            // rounding stays on the flat, rather than cutting a groove into the ledge.
            let ledges = ilo + b.air + 2.0 * ROUND;
            let cross = |i: usize| {
                let (a, b) = (at(i), at(i + 1));
                corners[i].0 + (corners[i + 1].0 - corners[i].0) * ((ledges - a.y) / (b.y - a.y)).clamp(0.0, 1.0)
            };
            let rise = (0..t0).find(|&i| at(i).y < ledges && at(i + 1).y >= ledges).map(cross);
            let fall = (t1..m).rev().find(|&i| at(i).y >= ledges && at(i + 1).y < ledges).map(cross);
            let s = |i: usize| corners[i].0;
            // The sides' run round convex corners only: round a concave one, as at the foot of a bump in the top,
            // the wall's outside doesn't follow its inside, which loses what's smaller than the wall.
            let concave = |i: &usize| {
                let (u, v) = (at(*i) - at(*i - 1), at(*i + 1) - at(*i));
                u.perp_dot(v) < -BEND * u.length() * v.length()
            };
            // Where that climb is the step up into the room for cables beside the device, they start past its nose,
            // on the room's floor, and so run round the room; and past where the floor that runs flat under a round
            // device's tongues gives way to the device (see `cavity`): past any such corner from there to halfway up.
            let low = |i: &usize| at(*i).y < (ilo + ihi) / 2.0;
            let nose = |side: std::ops::Range<usize>| side.filter(concave).filter(low).map(s);
            let rise = rise.map(|r| nose(1..t0).filter(|c| *c > r - STEP).fold(r, |r, c| r.max(c + ROUND)));
            let fall = fall.map(|f| nose(t1 + 1..m).filter(|c| *c < f + STEP).fold(f, |f, c| f.min(c - ROUND)));
            // Each wall: its name, where its openings may go, and which of the latch's walls it is.
            let floor = (at(1).y - at(0).y).abs() <= STRAIGHT && (at(0).y - ilo).abs() <= STRAIGHT;
            // Top and bottom leave as much wall at the device's ends, which is where the shoulders stand that one
            // with room behind it rests on (see `cavity`).
            let column = COLUMN - RAIL / 2.0;
            let ends = self.size.x / 2.0 + self.fit.cage - column;
            let bottom = [
                (s(0) + ROUND).max(fall.map_or(f64::MIN, |f| f - s(m) + COLUMN)).max(s(0) - ends - at(0).x),
                (s(1) - ROUND).min(rise.map_or(f64::MAX, |r| r - COLUMN)).min(s(1) + ends - at(1).x),
            ];
            let top = [s(t0) + column, s(t1) - column];
            let up_to =
                |r: f64| (1..m).filter(concave).map(|i| s(i) - ROUND).filter(|&u| u > r).fold(f64::MAX, f64::min);
            let down_to =
                |f: f64| (1..m).filter(concave).map(|i| s(i) + ROUND).filter(|&u| u < f).fold(f64::MIN, f64::max);
            let walls = [
                floor.then_some(("bottom openings", bottom, Some((0, 0)))),
                Some(("top openings", top, Some((1, ceiling)))),
                rise.map(|r| ("side openings", [r, (s(t0) - RAIL / 2.0).min(up_to(r))], None)),
                fall.map(|f| ("side openings", [(s(t1) + RAIL / 2.0).max(down_to(f)), f], None)),
            ];
            // An opening's ends are cut square to the wall where they are, which round a curve leans: they keep
            // ROUND clear of a stretch's ends, where a cut square to one stretch would meet the next's. Facets of
            // a device's curve are often a few millimeters long: an end can stand on any that leaves room for that.
            let long = |i: &usize| s(*i + 1) - s(*i) >= 2.0 * ROUND;
            let onto = |u: f64| (0..m).filter(long).find(|&i| s(i + 1) - ROUND > u).map(|i| u.max(s(i) + ROUND));
            let back = |u: f64| (0..m).filter(long).rfind(|&i| s(i) + ROUND < u).map(|i| u.min(s(i + 1) - ROUND));
            let mut sides = braced(closed, front, SIDE_SPAN).collect::<Vec<_>>();
            let mut targets = Vec::new();
            let mut brace = None;
            for (name, [lo, hi], latch) in walls.into_iter().flatten() {
                let (Some(lo), Some(hi)) = (onto(lo), back(hi)) else { continue };
                // The bridge goes on the latch's flat stretch in its walls, and in the sides' on the one that climbs
                // most, the side itself: by length, a bevel below it a hair longer on one side only would take it
                // there, and the two sides' openings wouldn't mirror each other.
                let climb = |i: &usize| (at(*i + 1).y - at(*i).y).abs();
                let stretch = match latch {
                    Some((_, i)) => Some(i),
                    None => (0..m).filter(|&i| s(i + 1) > lo && s(i) < hi).max_by(|i, j| climb(i).total_cmp(&climb(j))),
                };
                let Some(stretch) = stretch else { continue };
                let bridge = [s(stretch).max(lo), s(stretch + 1).min(hi)];
                let shapes = match latch {
                    Some((w, i)) => {
                        // How far along the outline an x is, on the latch's stretch.
                        let along = |x: f64| s(i) + (x - at(i).x) * (at(i + 1).x - at(i).x).signum();
                        let (a, b, v1, k) = match stops[w] {
                            Some([a, b]) if b - a > 2.0 * BAND + RAIL => {
                                let (a, b) = span(along(a + BAND), along(b - BAND));
                                (a, b, front, behind)
                            }
                            Some(_) => (lo, hi, behind, behind),
                            None => (lo, hi, front, front),
                        };
                        // Under a device that's round below, a column under its lowest line, which it rests on,
                        // braced to the floor either side every SPAN.
                        match self.keel.filter(|_| w == 0).map(along) {
                            Some(m) if (a..b).contains(&m) => {
                                let (c0, c1) = (m - COLUMN / 2.0, m + COLUMN / 2.0);
                                let run = |[v0, v1]: [f64; 2]| {
                                    let left = openings([a, c0], [v0, v1], [lo, c0], k, bridge, lean, [false; 2]);
                                    [left, openings([c1, b], [v0, v1], [c1, hi], k, bridge, lean, [false; 2])].concat()
                                };
                                braced(v0, v1, SPAN).flat_map(run).collect()
                            }
                            _ => openings([a, b], [v0, v1], [lo, hi], k, bridge, lean, [false; 2]),
                        }
                    }
                    None => {
                        let side =
                            |run: [f64; 2], flare| openings([lo, hi], run, [lo, hi], run[1], bridge, lean, flare);
                        let mut shapes: Vec<_> =
                            braced(v0, rest, REAR_SPAN).flat_map(|run| side(run, [false; 2])).collect();
                        let rear = shapes.len();
                        for (i, &run) in sides.iter().enumerate() {
                            let holes = side(run, [i > 0, i + 1 < sides.len()]);
                            if shapes.len() > rear && !holes.is_empty() {
                                brace = Some(run[0] - RAIL / 2.0);
                            }
                            shapes.extend(holes);
                        }
                        // Behind a blank faceplate a slot runs on from each to the collar, for cables: no wider than
                        // one, so the band keeps its corners, where the tongues root.
                        let blank = self.front == Front::Blank;
                        let slots =
                            shapes.iter().filter(|_| blank).filter_map(|o| slot(o, front, z_collar, lean)).collect();
                        [shapes, slots].concat()
                    }
                };
                if shapes.is_empty() {
                    continue;
                }
                let vent = Vent { name, corners: corners.clone(), bridge, openings: shapes };
                // We lay out the floor and ceiling first. Bring the last brace back to just before the first
                // long diagonal starts growing inward, keeping room for the flares and limiting the span above.
                if latch.is_some()
                    && let [.., lower, upper] = sides.as_mut_slice()
                {
                    let earliest = (lower[0] + 2.0 * FLARE + RAIL).max(front - SIDE_SPAN);
                    let ([left, _], [right, top]) = poly::bounds(&vent.openings).unwrap();
                    for (edge, offset) in [(left, -RAIL), (right, RAIL)] {
                        let points = vent.openings.iter().flatten().filter(|p| (p[0] - edge).abs() < poly::RESOLUTION);
                        let turn = points.map(|p| p[1]).fold(f64::MIN, f64::max);
                        // Ignore the short corner chamfers. An edge advancing at least a rail width needs support.
                        if top - turn >= RAIL * lean {
                            upper[0] = upper[0].min((turn - ROUND).max(earliest));
                            lower[1] = upper[0] - RAIL;
                            targets.push(on(&vent, edge + offset));
                        }
                    }
                }
                vents.push(vent);
            }
            // One hidden corner per independent perimeter, from inside the brace to just short of the latch cuts.
            if let Some(start) = brace.filter(|_| b.wall >= SKIN + GROOVE) {
                let grooves: Vec<_> = targets.into_iter().filter_map(|p| groove(ring, p)).collect();
                if !grooves.is_empty() {
                    cut.push(Solid::prism_z(grooves, start, front - EPS).labeled("seam grooves"));
                }
            }
        }
        cut.extend(vents.iter().map(|v| v.cut(b.wall).labeled(v.name)));
        vents
    }
}

/// Where on the cavity's outline `s` along it is, round and round, in the rack frame.
fn on(vent: &Vent, s: f64) -> DVec2 {
    let c = &vent.corners;
    let s = s.rem_euclid(c[c.len() - 1].0);
    let i = c.windows(2).position(|w| s <= w[1].0).unwrap_or(c.len() - 2);
    let (a, b) = (DVec2::from(c[i].1), DVec2::from(c[i + 1].1));
    a.lerp(b, (s - c[i].0) / (c[i + 1].0 - c[i].0))
}

/// The unrolled wall smooths over small facets. Place the groove on the actual inside face, away from its ends,
/// or leave it out if the wall turns too tightly there.
fn groove(ring: &Contour, target: DVec2) -> Option<Contour> {
    // The softened lips span about 1.25 mm. Allow the same again to clear the neighboring facets.
    let margin = 1.25;
    let (center, along) = ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .filter_map(|(&a, &b)| {
            let a = DVec2::from(a);
            let d = DVec2::from(b) - a;
            let length = d.length();
            if length < 2.0 * margin {
                return None;
            }
            let along = d / length;
            let center = a + along * (target - a).dot(along).clamp(margin, length - margin);
            (center.distance(target) <= 2.0 * ROUND).then_some((center, along))
        })
        .min_by(|(p, _), (q, _)| p.distance(target).total_cmp(&q.distance(target)))?;

    // The flanks of a 1 mm wide V run tangent to the rounded root. Extend them past the cavity face.
    let r = 0.15;
    let h = GROOVE - r;
    let turn = h.atan2(GROOVE) + (r / GROOVE.hypot(h)).asin();
    let half = GROOVE + EPS / turn.tan();
    let mut profile = vec![[-half, -EPS]];
    profile.extend(poly::arc([0.0, h], r, 90.0 + turn.to_degrees(), -2.0 * turn.to_degrees()));
    profile.push([half, -EPS]);
    Some(profile.into_iter().map(|[x, y]| (center + along * x - along.perp() * y).to_array()).collect())
}

/// Where the floor's columns stand, across: between its openings.
pub(super) fn columns(vents: &[Vent]) -> Vec<f64> {
    vents
        .iter()
        .filter(|v| v.name == "bottom openings")
        .flat_map(|vent| {
            // The floor is the first stretch round.
            let [(s0, from), (_, to)] = [vent.corners[0], vent.corners[1]];
            let across = move |u: f64| from[0] + (u - s0) * (to[0] - from[0]).signum();
            let mut spans: Vec<[f64; 2]> =
                vent.openings.iter().filter_map(poly::bounds).map(|(a, b)| [a[0], b[0]]).collect();
            spans.sort_by(|p, q| p[0].total_cmp(&q[0]));
            // A braced column has its openings in rows along the cage, each row across as the others.
            spans.dedup_by(|next, kept| next[0] <= kept[1]);
            spans.windows(2).map(|w| across((w[0][1] + w[1][0]) / 2.0)).collect::<Vec<_>>()
        })
        .collect()
}

/// A wall's openings, unrolled on the cavity's outline: how far along it, and z.
pub struct Vent {
    pub name: &'static str,
    /// The outline's corners, each with how far along it it is (see [`unrolled`]).
    pub corners: Vec<(f64, P2)>,
    /// Where the openings may bridge: the wall's straight stretch.
    pub bridge: [f64; 2],
    pub openings: Vec<Contour>,
}

impl Vent {
    /// The openings cut through a wall `wall` thick: each straight stretch's share, square through it between flat
    /// ends, and mitred where it meets its neighbors', exactly, which both put a point the same depth into the wall
    /// at the same place.
    pub(super) fn cut(&self, wall: f64) -> Solid {
        let all = poly::union_polygons(self.openings.clone());
        let Some((lo, hi)) = poly::bounds(&all) else { return Solid::union(Vec::new()) };
        let (s, at) = (|i: usize| self.corners[i].0, |i: usize| DVec2::from(self.corners[i].1));
        // Each share gets to that place by sums of its own, a hair off its neighbor's, and to the kernel those are
        // two points, with a gap it stretches the part to close: so the first to get to a point has it.
        let mut points: Vec<[f64; 3]> = Vec::new();
        let mut weld = |p: [f64; 3]| {
            let known = points.iter().copied().find(|q| DVec3::from(*q).distance(DVec3::from(p)) < 1e-5);
            known.unwrap_or_else(|| {
                points.push(p);
                p
            })
        };
        let mut pieces = Vec::new();
        for i in (0..self.corners.len() - 1).filter(|&i| s(i + 1) > lo[0] && s(i) < hi[0]) {
            let (a, d, length) = (at(i), (at(i + 1) - at(i)).normalize(), s(i + 1) - s(i));
            let [ta, tb] = [self.mitre(i), self.mitre(i + 1)].map(|m| m.dot(d));
            let out = DVec2::new(d.y, -d.x);
            // The cut leans with each corner's mitre at the corner, and less on to square ROUND along: an opening's
            // own ends keep ROUND clear of the corners, so they stand square. It fades rather than steps, so no face
            // between points either side of the step twists.
            let fade = ROUND.min(length / 2.0);
            let place = |t: f64, [u, z]: P2| {
                let u = u - s(i);
                let lean = ta * (1.0 - u / fade).max(0.0) + tb * (1.0 - (length - u) / fade).max(0.0);
                (a + d * (u + t * lean) + out * t).extend(z).to_array()
            };
            let slice = poly::intersection(&all, &poly::rect(s(i), lo[1] - 1.0, s(i + 1), hi[1] + 1.0));
            for c in slice.into_iter().flatten() {
                let mut ring = |t: f64| c.iter().map(|&p| weld(place(t, p))).collect();
                pieces.push(Solid::loft(vec![ring(-1.0), ring(wall + 1.0)]));
            }
        }
        Solid::union(pieces)
    }

    /// Which way, per millimeter into the wall, the cuts square to the stretches either side of corner
    /// `i` meet: along the line that halves the turn.
    fn mitre(&self, i: usize) -> DVec2 {
        let m = self.corners.len() - 1;
        let out = |k: usize| {
            let d = (DVec2::from(self.corners[(k + 1) % m].1) - DVec2::from(self.corners[k % m].1)).normalize();
            DVec2::new(d.y, -d.x)
        };
        let (a, b) = (out(i + m - 1), out(i));
        (a + b) / (1.0 + a.dot(b))
    }
}

/// The corners of an outline's straight stretches (see [`stretches`]) from where its floor starts, or
/// its lowest corner, round to there again, each with how far along the outline it is.
fn unrolled(ring: &Contour) -> Vec<(f64, P2)> {
    let corners = stretches(ring);
    let n = corners.len();
    let ylo = corners.iter().map(|c| c[1]).fold(f64::INFINITY, f64::min);
    let length = |i: usize| DVec2::from(corners[i]).distance(DVec2::from(corners[(i + 1) % n]));
    let floor = (0..n)
        .filter(|&i| (corners[i][1] - ylo).abs() <= STRAIGHT && (corners[(i + 1) % n][1] - ylo).abs() <= STRAIGHT);
    let lowest = (0..n).min_by(|&a, &b| corners[a][1].total_cmp(&corners[b][1])).unwrap_or(0);
    let start = floor.max_by(|&a, &b| length(a).total_cmp(&length(b))).unwrap_or(lowest);
    let mut s = 0.0;
    (0..=n)
        .map(|k| {
            let i = (start + k) % n;
            let here = (s, corners[i]);
            s += length(i);
            here
        })
        .collect()
}

/// The corners where an outline's straight stretches meet, counterclockwise: as long as each goes while
/// the outline stays within STRAIGHT of the line between its ends. Round a curve they're short.
fn stretches(ring: &Contour) -> Vec<P2> {
    let ring = poly::counterclockwise(ring.clone());
    let n = ring.len();
    let at = |i: usize| DVec2::from(ring[i % n]);
    // From the sharpest corner, so no stretch runs round the start.
    let turn = |i: usize| (at(i + n) - at(i + n - 1)).normalize_or_zero().dot((at(i + 1) - at(i)).normalize_or_zero());
    let start = (0..n).min_by(|&a, &b| turn(a).total_cmp(&turn(b))).unwrap_or(0);
    let fits = |i: usize, j: usize| {
        let d = (at(j) - at(i)).normalize_or_zero();
        (i + 1..j).all(|k| (at(k) - at(i)).perp_dot(d).abs() <= STRAIGHT)
    };
    let (mut corners, mut i) = (Vec::new(), start);
    while i < start + n {
        let mut j = i + 1;
        while j < start + n && fits(i, j + 1) {
            j += 1;
        }
        corners.push(ring[i % n]);
        i = j;
    }
    corners
}

/// A slot SLOT wide, or as wide as its flat top, from an opening's top at `v1` on to `to`: from a millimeter into
/// it, so the two are one outline. Where it's narrower than that top, the band beside it would hang free as it prints,
/// so its sides flare out to the top's ends, leaning on from the opening's top chamfers, `lean` up per millimeter. Its
/// end is a bridge as it prints, so it has those chamfers too, RAIL / 2 across, which round it off for a cable. None
/// from one that stops short of `v1`.
fn slot(o: &Contour, v1: f64, to: f64, lean: f64) -> Option<Contour> {
    let top = o.iter().filter(|q| (q[1] - v1).abs() < poly::RESOLUTION).map(|q| q[0]);
    let (a, b) = top.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), u| (a.min(u), b.max(u)));
    let (mid, half) = ((a + b) / 2.0, (SLOT / 2.0).min((b - a) / 2.0));
    let c = (RAIL / 2.0).min(half);
    let (l, r, h) = (mid - half, mid + half, to - c * lean);
    let flare = (v1 + (l - a) * lean).min(h);
    let mut s = vec![[a, v1 - 1.0], [b, v1 - 1.0], [b, v1], [r, flare], [r, h], [r - c, to], [l + c, to], [l, h]];
    s.extend([[l, flare], [a, v1]]);
    s.dedup_by(|p, q| (p[0] - q[0]).hypot(p[1] - q[1]) < poly::RESOLUTION);
    (b > a).then_some(s)
}

/// From `v0` to `v1` in as few runs as keep each to `longest`, as long as each other, a RAIL's brace between.
fn braced(v0: f64, v1: f64, longest: f64) -> impl Iterator<Item = [f64; 2]> {
    let n = ((v1 - v0 + RAIL) / (longest + RAIL)).ceil().max(1.0);
    let tall = (v1 - v0 - (n - 1.0) * RAIL) / n;
    (0..n as usize).map(move |i| v0 + i as f64 * (tall + RAIL)).map(move |v| [v, v + tall])
}

/// Openings in a wall, `u` across and `v` along the cage, as few and as big as bridges allow.
/// Printed with v up, an opening's top edge is a bridge; chamfers at its corners, `lean` up per millimeter across,
/// keep that to BRIDGE, so where one opening would need more, several sit side by side. It only bridges within
/// `bridge`, where the wall runs straight: beyond it the top leans down as much, which the layers below hold up
/// however the wall turns, and a top corner there needs no chamfer. Below `knee` the outermost reach on out to
/// `wide`, their sides stepping out leaning as much again, which bridges nothing.
fn openings(
    [u0, u1]: [f64; 2],
    [v0, v1]: [f64; 2],
    wide: [f64; 2],
    knee: f64,
    bridge: [f64; 2],
    lean: f64,
    flare: [bool; 2],
) -> Vec<Contour> {
    // A flared brace has to carry the next window. Keep its slopes within 45° even on a steeper setting.
    let lean = if flare.contains(&true) { lean.max(1.0) } else { lean };
    let (width, height) = (u1 - u0, v1 - v0);
    if width < RAIL || height < RAIL {
        return Vec::new();
    }
    // Chamfers can take at most half the height each side, so it takes at least this many; and past the count where
    // they're at their least, more only add struts. Of those, the most open.
    let fewest = ((width + COLUMN) / (BRIDGE + height / lean + COLUMN)).ceil() as usize;
    let most = ((width + COLUMN) / (BRIDGE + 2.0 * COLUMN)).ceil() as usize;
    let shape = |n: usize| {
        let w = (width - (n as f64 - 1.0) * COLUMN) / n as f64;
        let limit = (height / lean).min(w) / 2.0 - poly::RESOLUTION;
        let c = ((w - BRIDGE) / 2.0).max(RAIL / 2.0).min(limit);
        // A flare only widens the chamfer against the brace. Leave a straight bridge across the middle.
        let wide = FLARE.min((w - RAIL) / 2.0).min(limit).max(c);
        let [foot, head] = flare.map(|at_brace| if at_brace { wide } else { c });
        (n, w, [foot, head], n as f64 * (w * height - (foot * foot + head * head) * lean))
    };
    // We size the columns for the roof first. Where a window opens, the wall recedes as it prints.
    // We can give that air back without losing a column or narrowing the foot of a brace.
    let (n, w, [foot, head], _) = (fewest..=most.max(fewest)).map(shape).max_by(|a, b| a.3.total_cmp(&b.3)).unwrap();
    let foot = if flare[0] { foot } else { foot.min(RAIL / 2.0) };
    let (rise, h) = (foot * lean, head * lean);
    let k = knee.clamp(v0 + rise, v1 - h);
    let all = (0..n).map(|i| {
        let (a, b) = (u0 + i as f64 * (w + COLUMN), u0 + i as f64 * (w + COLUMN) + w);
        // How far the outermost reach out: no further than their bottom chamfers let them.
        let (l, r) = (
            if i == 0 { (a - wide[0]).min((k - v0 - rise) / lean).max(0.0) } else { 0.0 },
            if i == n - 1 { (wide[1] - b).min((k - v0 - rise) / lean).max(0.0) } else { 0.0 },
        );
        let right = [[b + r - foot, v0], [b + r, v0 + rise], [b + r, k - r * lean], [b, k]];
        let left = [[a, k], [a - l, k - l * lean], [a - l, v0 + rise], [a - l + foot, v0]];
        let top_right = if b - head >= bridge[1] { vec![[b, v1]] } else { vec![[b, v1 - h], [b - head, v1]] };
        let top_left = if a + head <= bridge[0] { vec![[a, v1]] } else { vec![[a + head, v1], [a, v1 - h]] };
        // Where it doesn't reach out, the two points of its knee are one, give or take rounding.
        let mut o = [right.to_vec(), top_right, top_left, left.to_vec()].concat();
        o.dedup_by(|p, q| (p[0] - q[0]).hypot(p[1] - q[1]) < poly::RESOLUTION);
        o
    });
    // Under a roof flat over the bridge's stretch, a millimeter up, leaning down beyond it.
    let (l, r) = (wide[0].min(u0) - 1.0, wide[1].max(u1) + 1.0);
    let top = |u: f64| v1 - lean * (bridge[0] - u).max(u - bridge[1]).max(0.0);
    let [b0, b1] = bridge.map(|b| b.clamp(l, r));
    let roof = [[l, top(l)], [b0, top(b0)], [b0, v1 + 1.0], [b1, v1 + 1.0], [b1, top(b1)], [r, top(r)]];
    let roof = [roof.to_vec(), vec![[r, v0 - 1.0], [l, v0 - 1.0]]].concat();
    // What the roof leaves of one beyond the bridge may be a pinhole: none smaller than we'd start.
    let big = |o: &Contour| poly::bounds(o).is_some_and(|(a, b)| (b[0] - a[0]).min(b[1] - a[1]) >= RAIL);
    poly::intersection(&poly::union_polygons(all), &roof).into_iter().flatten().filter(big).collect()
}

#[cfg(test)]
#[path = "vents_test.rs"]
mod tests;
