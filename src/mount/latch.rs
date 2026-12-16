//! The latch that holds a cage in its collar: tongues in the cage's top and bottom walls that spring in over nubs on
//! the collar's inside and out again into holes round them, and the tab that lets the cage in only the right way up.

use glam::DVec3;
use i_overlay::i_shape::float::area::Area;

use super::{DeviceFit, EPS, RAIL, ROUND, STRAIGHT, Vent, bump, rise, span};
use crate::csg::Solid;
use crate::poly::{self, P2, Shapes};
use crate::project::{Build, Fit, Settings};

/// The collar's top and bottom are as thick as the walls where the panel leaves room, and no thinner
/// than this with the latch, whose nubs they hold.
const COLLAR: f64 = 1.0;
/// The latch: two tongues in the cage's top wall and two in its bottom, each rooted at its outer end, by the corner,
/// where the wall holds it best, and cut free SLIT wide round the rest, spring in over a nub on the collar's inner face
/// as the cage goes in, and out again into a hole around the nub once it's home. They reach REACH past the collar's
/// back end: squeezing the cage's top and bottom there lets it go. The cage prints back down, so the tongues bend
/// within their layers, not across them, and a tongue's back edge is a bridge over the slit behind it, flat so that it
/// takes no room along the cage: from its root to a tie across the slit beyond its free end, as wide as the tongue's
/// end and TIE_HEIGHT high, snapped after printing, onto a post that stands out of the wall there as far as the
/// tongue's end does, bent out by the preload. A tongue is as thick as the wall, so it prints in the same lines,
/// printed bent out by `Fit::preload`, and long enough that bending in over the nub strains its root no more than
/// `Fit::strain`; its wall stands proud over it, where it must, so that bent all the way in, less what the cage's walls
/// flex (FLEX), it keeps the device's clearance.
const SLIT: f64 = 0.8;
const REACH: f64 = 9.0;
const TIE_HEIGHT: f64 = 0.6;
/// A nub reaches through its tongue where there's room, and no less than HOOK into it, or the cage isn't latched.
const HOOK: f64 = 1.0;
/// As a tongue rides in over its nub, the cage's walls flex too, PETG's by about this much: the tongue needs that much
/// less room of its own to bend into.
const FLEX: f64 = 0.5;
/// A tongue is cut out of its wall, and goes back in bent: reaching ROOT past its root into the wall, and PROUD of
/// the wall's face where it leaves it, so that its faces cross the wall's rather than run on along them.
const ROOT: f64 = 0.4;
const PROUD: f64 = 0.05;
/// How long a nub is, along the tongue, and what's left of the tongue beyond its hole.
const NUB: f64 = 5.0;
const EDGE: f64 = 2.0;
/// The nub's back is a ramp this many millimeters long per millimeter it stands proud, which the
/// tongue rides in on. Its front, the catch, comes to a point, its two halves square to the collar's face: pulled,
/// the tongue meets them, and they push it neither in nor out, so it holds until squeezed. Any catch that faced
/// the pull would print as a ledge, the faceplate printing front down; each half leans `Build::overhang` instead,
/// and the hole in the tongue ends in the same point, a peak as the cage prints.
const RAMP: f64 = 2.0;
/// How far the nub's top runs flat between its ramp and its point, at its sides.
const FLAT: f64 = 1.0;
/// The collar has a slot in its rim over the middle of the cage's top, TAB wide either side of the middle, which a tab
/// on the cage goes in: it shows which way is up, and keeps the cage from going in any other way. The top tongues
/// keep a millimeter clear of it.
const TAB: f64 = 5.0;
/// The tab's front corners are cut back this far at 45 degrees, so it finds its way into the slot.
const TAB_LEAD: f64 = 1.5;

/// Where the latch's tongues can go, in the device frame, each pair for the bottom wall and then the top.
pub(super) struct Latch {
    /// The y the flat stretch they sit on is measured to, just inside the device's face, which their
    /// cuts reach past.
    levels: [f64; 2],
    /// From where to where the device's face runs flat.
    stretches: [(f64, f64); 2],
    /// How far the tongues can bend in before they come nearer the device than its clearance.
    room: [f64; 2],
}

/// The latch's tongues for nubs that reach `depth` into them.
pub(super) struct Tongues {
    /// The x of each tongue's free end, its root, and where its pad ends towards the middle.
    pub at: [[(f64, f64, f64); 2]; 2],
    /// How far the wall stands proud over them.
    pub pads: [f64; 2],
    /// How wide a flat stretch they need, and how far behind the panel's front they reach.
    need: f64,
    deep: f64,
}

/// What the latch adds to a cage and its collar, in the mount's frame (see [`DeviceFit::latch`]): to the cage's shell,
/// what's cut from it, the tongues that go in bent after the cuts, the nubs on the collar's inside, and the cage's
/// outline with its pads, in the device's frame, which the collar follows.
#[derive(Default)]
pub(super) struct Parts {
    pub shell: Vec<Solid>,
    pub cut: Vec<Solid>,
    pub tongues: Vec<Solid>,
    pub nubs: Vec<Solid>,
    pub outline: Shapes,
}

impl DeviceFit {
    /// What the latch needs across, up and deep, with nubs `depth` into its tongues, and the room a panel `height`
    /// tall leaves it: a flat stretch for the tongues, the panel for the cage with its pads and collar, and what's
    /// behind the panel.
    pub(crate) fn latch_room(&self, depth: f64, height: f64) -> ([f64; 3], [f64; 3]) {
        let (wall, g) = (self.build.wall, self.fit.collar);
        let t = self.latch.tongues(depth, &self.fit, &self.build);
        // The tab stands between the top's tongues only: the bottom has that much more room for its own.
        let [bottom, top] = self.latch.stretches.map(|(a, b)| b - a);
        let straight = top.min(bottom + 2.0 * (TAB + 1.0)).max(0.0);
        let need = [t.need, self.height() + t.pads[0] + t.pads[1] + 2.0 * (g + COLLAR.min(wall)), t.deep];
        (need, [straight, height, -self.z_struts])
    }

    /// How far the nubs reach into the tongues on a panel `height` tall, where there's room for the latch: across, up,
    /// with its pads and the collar round them, and behind the panel. Through the tongues, or as far as there's room
    /// for, to a hundredth.
    pub(super) fn depth(&self, height: f64) -> f64 {
        let wall = self.build.wall;
        let fits = |depth: f64| {
            let (need, room) = self.latch_room(depth, height);
            need.iter().zip(room).all(|(n, r)| *n <= r)
        };
        let least = HOOK.min(wall);
        if fits(wall) {
            wall
        } else if !fits(least) {
            least
        } else {
            // In hundredths: the most that fits, and the least that doesn't.
            let (mut lo, mut hi) = ((least * 100.0).ceil() as u32, (wall * 100.0).ceil() as u32);
            while hi - lo > 1 {
                let mid = (lo + hi) / 2;
                if fits(mid as f64 / 100.0) { lo = mid } else { hi = mid }
            }
            lo as f64 / 100.0
        }
    }

    /// The latch, in each wall: `s` points out of the cage, `d` from a tongue's free end to its root. The tongue
    /// reaches REACH past the collar, its back edge flat; the slit beyond its free end runs straight up. Where the wall
    /// is too thin for the tongue and the room it bends into, or runs higher than the tongue under a ledge, a pad
    /// stands proud of it, which the collar follows, ending halfway into the slit behind. The pocket behind the tongue
    /// opens into the cavity, with a 45-degree root, which a sharp corner would crack at. The cuts reach past the
    /// device's face, into the cavity, however the wall runs over them.
    pub(super) fn latch(&self, ts: &Tongues, depth: f64, shift: DVec3) -> Parts {
        let (b, fit) = (&self.build, &self.fit);
        let (t, wall, g) = (b.plate, b.wall, fit.collar);
        let (clo, chi) = self.bounds();
        let z_collar = b.z_collar();
        let (z_free, z_front) = (z_collar - REACH, -t + 1.0);
        // The nub stands EDGE ahead of the collar's back end, unless that's too close to the plate. Its point
        // runs on `lean` along the pull per millimeter across.
        let proud = g + depth;
        let lean = b.lean();
        let z_point = (z_collar + EDGE + RAMP * proud + FLAT + NUB / 2.0 * lean).min(-t - EDGE);
        let z_top = z_point - NUB / 2.0 * lean - FLAT;
        let (mut shell, mut cut, mut tongues, mut nubs, mut outline) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), self.outer.clone());
        for (w, (s, inside, pad)) in [(-1.0, clo[1], ts.pads[0]), (1.0, chi[1], ts.pads[1])].into_iter().enumerate() {
            let (inside, level) = (inside + shift.y, self.latch.levels[w] + shift.y);
            let out = inside + s * (wall + pad);
            for &(free, root, stop) in &ts.at[w] {
                let d = (root - free).signum();
                let length = (root - free).abs();
                let outer = pad_end(free, root, wall);
                let (p0, p1) = span(outer, stop);
                let (n0, n1) = span(free + d * (EDGE + g), free + d * (EDGE + g + NUB));
                // More than a snapping step proud of the wall, the pad goes on.
                let (r0, r1) = span(out - shift.y, level - shift.y);
                let rect = poly::rect(p0, r0, p1, r1);
                let k = poly::bounds(&poly::difference(&rect, &self.outer)).map_or(0.0, |(a, b)| b[1] - a[1]);
                if k > 2.0 * poly::RESOLUTION {
                    // It ends halfway into the slits, which take what's left of it there.
                    let base = out - s * k;
                    let ends = if d < 0.0 { [(ROUND, ROUND), (0.0, 0.0)] } else { [(0.0, 0.0), (ROUND, ROUND)] };
                    let pad = bump(p0, p1, base, s, k, ends);
                    outline =
                        poly::union(&outline, &pad.iter().map(|q| [q[0], q[1] - shift.y]).collect::<poly::Contour>());
                    // It ends halfway into the slit, which takes it there; past the root it stands over air, so on
                    // out to the corner, beyond its fillets, its end leans down from there.
                    let (corner, inward) = (outer + d * (ROUND + 1.0), stop - d * (ROUND + 1.0));
                    let (z_end, z_low) = (z_free - SLIT / 2.0, z_free - SLIT / 2.0 - lean * (corner - root).abs());
                    let end = vec![
                        [inward, z_end],
                        [root, z_end],
                        [corner, z_low],
                        [corner, z_low - 1.0],
                        [inward, z_low - 1.0],
                    ];
                    shell.push(Solid::difference(
                        Solid::prism_z(vec![pad], z_low, -t).labeled("latch pad"),
                        vec![Solid::through(vec![end], span(base - s, base + s * (k + 1.0))).labeled("pad end")],
                    ));
                }
                // The wall where it goes and SLIT round it, out to its root and right through to the cavity, which
                // leaves it room to bend in.
                let preload = fit.preload.max(0.0);
                let reach = span(level - s, out + s * (preload + PROUD + 1.0));
                let a = free - d * SLIT;
                let gap = vec![[a, z_free - SLIT], [root, z_free - SLIT], [root, z_front], [a, z_front]];
                cut.push(Solid::through(vec![gap], reach).labeled("tongue cut"));
                // It goes back bent out: its faces a parabola, all but an arc for that little a bend, PROUD of where
                // they were, chords within a snapping step of it. Into the wall, its outer face dips under the
                // wall's at 45 degrees, and its inner one leaves the wall's end in a 45-degree root where there's
                // room under it, which a sharp corner would crack at, and stays in what's left of the wall.
                let under = out - s * wall;
                let bent = |y: f64, u: f64| [root - d * u, y + s * (PROUD + preload * (u / length).powi(2))];
                let n = (preload / (4.0 * poly::RESOLUTION)).sqrt().ceil().max(1.0);
                let along: Vec<f64> = (1..=n as usize).map(|i| length * i as f64 / n).collect();
                let room = s * (under - inside);
                let fillet = (room - 0.1).clamp(0.0, ROUND);
                let dip = (fillet + ROOT).min(room + PROUD / 2.0);
                let from = if fillet > 0.05 { fillet } else { -0.1 };
                let mut tongue =
                    vec![[root + d * ROOT, out - s * (ROOT - 0.1 - PROUD).min(wall / 2.0)], bent(out, -0.1)];
                tongue.extend(along.iter().map(|&u| bent(out, u)));
                tongue.extend(along.iter().rev().filter(|&&u| u > from).map(|&u| bent(under, u)));
                tongue.extend([bent(under, from), [root + d * ROOT, under + s * (PROUD - dip)]]);
                let tongue = poly::counterclockwise(tongue);
                // The tie, straight across the slit beyond its free end, from a millimeter into the wall there to the
                // tongue's end, as wide as that: the tongue's back edge bridges to it, and one that narrowed there
                // printed as no bridge at all. It meets the tongue in the very points of its end.
                let tip = [bent(under, length), bent(out, length)];
                let x0 = free - d * (SLIT + 1.0);
                let tie = poly::counterclockwise(vec![tip[0], tip[1], [x0, tip[1][1]], [x0, tip[0][1]]]);
                tongues.push(Solid::prism_z(vec![tie], z_free, z_free + TIE_HEIGHT).labeled("tongue tie"));
                // Bent out, the tongue's end stands off the wall beyond it: a post on that wall stands out as far, for
                // the tie to land on. It's fully out by the slit's bottom, leaning out to that `Build::overhang` from
                // the wall's face, and runs from the slit's side and as high as the tie: what stood past either only
                // caught on the tie as it was snapped off.
                let face = inside + s * wall;
                let low = z_free - SLIT - lean * s * (tip[1][1] - face);
                let post = poly::counterclockwise(vec![
                    [face - s * wall / 2.0, low],
                    [face, low],
                    [tip[1][1], z_free - SLIT],
                    [tip[1][1], z_free + TIE_HEIGHT],
                    [face - s * wall / 2.0, z_free + TIE_HEIGHT],
                ]);
                let (x0, x1) = span(a, free - d * (SLIT + 2.0));
                shell.push(Solid::prism_x(vec![post], x0, x1).labeled("tie post"));
                // The nub, on the collar's face, reaches `depth` into the tongue: up its ramp, and on flat past
                // its point, which what's ahead of that cuts. Its fillets stay out of the hole: `g` from the nub,
                // where the hole ends, they're less than `g` high.
                let (foot, mid) = (out + s * g, (n0 + n1) / 2.0);
                let nub = bump(n0, n1, foot, -s, proud, [(ROUND, g / (1.0 - std::f64::consts::FRAC_1_SQRT_2)); 2]);
                let tips = [(z_point + 1.0, proud), (z_top, proud), (z_top - RAMP * proud, 0.0)];
                let point = |z: f64, reach: f64| {
                    let side = z - (mid - n0 + reach) * lean;
                    [[n0 - reach, side], [mid, z], [n1 + reach, side]]
                };
                let [l, tip, r] = point(z_point, 2.0);
                let ahead = vec![vec![l, tip, r, [r[0], z_point + 2.0], [l[0], z_point + 2.0]]];
                let over = span(foot + s * (2.0 * EPS + 1.0), foot - s * (proud + 1.0));
                nubs.push(Solid::difference(
                    rise(&nub, foot, -s, &tips).labeled("latch nub"),
                    vec![Solid::through(ahead, over).labeled("latch catch")],
                ));
                // Its hole clears it by `play` back and front where the tongue's outer face meets it, and by
                // the collar's gap either side.
                let zb = z_top - RAMP * depth - fit.play;
                let [l, peak, r] = point(z_point + fit.play, g);
                let hole = vec![[l[0], zb], [r[0], zb], r, peak, l];
                // Its outer edge at the front leans in at 45 degrees, down to a millimeter of it at its free end, or
                // half a thinner wall, which stands out the most: pressed in, it rides into the collar's rim on that.
                // Further in, where it's bent out less, more of it is left.
                let edge = under + s * (PROUD + preload + (wall / 2.0).min(1.0));
                let far = wall + preload + 2.0;
                let lead = vec![
                    [edge - s, -t + 1.0],
                    [edge + s * far, -t - far],
                    [edge + s * (far + 1.0), -t - far],
                    [edge + s * (far + 1.0), -t + 1.0],
                ];
                let along = span(root + d * (ROOT + 1.0), free - d);
                tongues.push(Solid::difference(
                    Solid::prism_z(vec![tongue], z_free, -t).labeled("tongue"),
                    vec![
                        Solid::through(vec![hole], reach).labeled("latch hole"),
                        Solid::prism_x(vec![lead], along.0, along.1).labeled("tongue lead-in"),
                    ],
                ));
            }
        }
        Parts { shell, cut, tongues, nubs, outline }
    }

    /// Over the middle of the cage's top, between the tongues, a slot in the collar's rim, half of the way in, which
    /// the faceplate prints open at the top; and a tab on the cage, the collar's gap smaller all round, which it goes
    /// in at the end, only the right way up: upside down, the tab stops on the rim, well short of home. Its back end
    /// slopes up from the wall at `Build::overhang`, as the cage prints back down. Between the top's tongues, `x0..x1`,
    /// on a panel `height` tall: the slot, and the tab.
    pub(super) fn tab(
        &self,
        (x0, x1): (f64, f64),
        shift: DVec3,
        height: f64,
        vents: &[Vent],
    ) -> Option<(Solid, Solid)> {
        let (b, g, wall) = (&self.build, self.fit.collar, self.build.wall);
        let (_, chi) = self.bounds();
        let ihi = chi[1] + shift.y;
        let (z_collar, lean) = (b.z_collar(), b.lean());
        let mid = (x0 + x1) / 2.0;
        // The cage's top where it runs, which needn't be flat: the tab and its fillets stand from its lowest under
        // them. Read off the shell's own outline, so on a flat top they end exactly on its face.
        let top_at = |x: f64| {
            let ys = poly::crossings(&self.outer.concat(), 1, x).into_iter().map(|(y, _)| y);
            ys.reduce(f64::max).unwrap_or(chi[1] + wall) + shift.y
        };
        let top = top_at(mid);
        let low = (-4..=4).map(|i| top_at(mid + (TAB + ROUND) * i as f64 / 4.0)).fold(top, f64::min);
        let reach = z_collar + b.collar_depth / 2.0;
        // As high as the collar's wall over it, or as the panel leaves room for.
        let proud = (g + wall).min(height / 2.0 - top);
        // Its back, from under where the top is lowest across it, leaning `Build::overhang` as the cage prints, up to
        // as high as it stands a millimeter behind the collar's back end.
        let back = z_collar - 1.0 - lean * proud;
        let foot = back - lean * (top - low + EPS);
        // Where it stands out of the collar's gap, and on the cage: one that isn't latched may leave no room.
        if proud > g && foot > self.z_back {
            let (x0, x1, front) = (mid - TAB + g, mid + TAB - g, reach - g);
            // Over a column between the top's openings, it runs on along that to the cage's back, and stiffens it.
            let column = vents.iter().filter(|v| v.name == "top openings").any(|v| {
                let at = |i: usize| v.corners[i].1;
                let over = |i: usize| (at(i)[0].min(at(i + 1)[0])..=at(i)[0].max(at(i + 1)[0])).contains(&mid);
                let level = |i: usize| (at(i)[1] - ihi).abs() <= STRAIGHT && (at(i + 1)[1] - ihi).abs() <= STRAIGHT;
                (0..v.corners.len() - 1).find(|&i| over(i) && level(i)).is_some_and(|i| {
                    let u = |x: f64| v.corners[i].0 + (x - at(i)[0]) * (at(i + 1)[0] - at(i)[0]).signum();
                    let (u0, u1) = span(u(x0), u(x1));
                    let openings: Shapes = v.openings.iter().map(|o| vec![o.clone()]).collect();
                    poly::intersection(&openings, &poly::rect(u0, self.z_back, u1, foot)).area() < 1e-6
                })
            });
            // Its sides meet the top in fillets, which stand from where it's lowest, sunk EPS into the wall: on a flat
            // top they end on its face to the last digit, on one flat to within STRAIGHT they cross it well clear of
            // their ends. On one stepped further, an end could lie on a face of it, which the kernel can't build; and
            // a tab too low leaves no side above them. Those stand plain.
            let r = if top - low <= STRAIGHT && proud >= ROUND + g { ROUND } else { 0.0 };
            let fillet = |center: P2, start: f64, ends: [P2; 2]| {
                let mut arc = poly::arc(center, r, start, -90.0);
                let n = arc.len();
                (arc[0], arc[n - 1]) = (ends[0], ends[1]);
                arc
            };
            let mut side = vec![[x0 - r, low - EPS], [x1 + r, low - EPS]];
            if r > 0.0 {
                side.extend(fillet([x1 + r, low + r], 270.0, [[x1 + r, low], [x1, low + r]]));
            }
            side.extend([[x1, top + proud], [x0, top + proud]]);
            if r > 0.0 {
                side.extend(fillet([x0 - r, low + r], 0.0, [[x0, low + r], [x0 - r, low]]));
            }
            // From under where the top is lowest, which the collar's inside follows the gap further out; wider by the
            // fillets as high as they stand.
            let slot = poly::union(
                &poly::rect(mid - TAB, low + g - 1.0, mid + TAB, height / 2.0 + 1.0),
                &poly::rect(mid - TAB - ROUND, low + g - 1.0, mid + TAB + ROUND, low + g + ROUND),
            );
            let slot = Solid::prism_z(slot.concat(), z_collar - 1.0, reach).labeled("slot");
            // Its front corners cut back, and its back end unless it runs on to the cage's back, the cuts reaching
            // past its faces and fillets.
            let out = ROUND + 1.0;
            let corners = [(x0, 1.0), (x1, -1.0)].map(|(x, inward)| {
                vec![
                    [x - inward * out, front - TAB_LEAD - out],
                    [x + inward * (TAB_LEAD + 1.0), front + 1.0],
                    [x - inward * out, front + 1.0],
                ]
            });
            let (y0, y1) = (low - EPS - 1.0, top + proud + 1.0);
            let mut cuts = vec![Solid::through(corners.to_vec(), (y0, y1)).labeled("tab lead-in")];
            let start = if column {
                self.z_back
            } else {
                let (z0, z1) = (foot - lean, z_collar - 1.0 + lean);
                let behind = vec![[y0, z0 - 1.0], [y1, z0 - 1.0], [y1, z1], [y0, z0]];
                cuts.push(Solid::prism_x(vec![behind], x0 - out, x1 + out).labeled("tab back"));
                z0
            };
            Some((slot, Solid::difference(Solid::prism_z(vec![side], start, front).labeled("tab"), cuts)))
        } else {
            None
        }
    }
}

impl Latch {
    /// The latch's tongues: as short as their root's strain allows, two in the bottom wall and two in
    /// the top, each at an end of the stretch where the device's underside or top runs flat, with its
    /// free end inwards. Between them the wall is free for openings. Each wall's pad gives its
    /// tongues room to bend in by the nub and the play without coming nearer the device than its
    /// clearance; under the device, its air gives some of that room. Under the ledges the device rests
    /// on, the wall stands higher than over the air, and the pad fills it down to the tongue, so that the tongue's root
    /// holds.
    pub(super) fn new(cavity: &Shapes, top: f64, p: &Settings) -> Option<Latch> {
        let (lo, hi) = poly::bounds(cavity)?;
        let flat = |y0: f64, y1: f64| {
            let strip = poly::rect(lo[0] - 1.0, y0, hi[0] + 1.0, y1);
            poly::bounds(&poly::intersection(cavity, &strip)).map_or((0.0, 0.0), |(a, b)| (a[0], b[0]))
        };
        let c = p.fit.cage;
        let levels = [-c + STRAIGHT, top + c - STRAIGHT];
        let stretches = [flat(lo[1] - 1.0, levels[0]), flat(levels[1], hi[1] + 1.0)];
        Some(Latch { levels, stretches, room: [-c - lo[1], hi[1] - top - c].map(|r| r.max(0.0)) })
    }

    /// Its tongues for nubs `depth` deep. Past the root, the wall stands as thick as it is to the stretch's end. Each
    /// tongue's pad runs from the stretch's end to halfway into the slit past its free end.
    pub(super) fn tongues(&self, depth: f64, fit: &Fit, b: &Build) -> Tongues {
        let length = length(depth, fit, b);
        let at = [0, 1].map(|w| {
            let (x0, x1) = self.stretches[w];
            let (left, right) = (x0 + b.wall, x1 - b.wall);
            [(left + length, left, left + length + SLIT / 2.0), (right - length, right, right - length - SLIT / 2.0)]
        });
        let pads = self.room.map(|room| (depth + fit.play - FLEX - room).max(0.0));
        let deep = b.plate + b.collar_depth + REACH + SLIT;
        Tongues { at, pads, need: need(depth, fit, b), deep }
    }
}

/// How long a tongue is for a nub `depth` deep: from the root to the middle of the nub, which bends the tongue in from
/// its preload to the nub's depth, and at most `play` more: no more strained than that bent straight from the root.
fn length(depth: f64, fit: &Fit, b: &Build) -> f64 {
    let bend = fit.preload.max(0.0) + depth + fit.play;
    EDGE + fit.collar + NUB / 2.0 + (1.5 * bend * b.wall / (fit.strain.max(0.5) / 100.0)).sqrt().ceil()
}

/// How wide a flat stretch the top's two tongues need for nubs `depth` deep, the tab between them.
fn need(depth: f64, fit: &Fit, b: &Build) -> f64 {
    2.0 * (b.wall + SLIT + length(depth, fit, b) + TAB + 1.0)
}

/// How wide a flat stretch the latch needs at the very least, in the bottom and in the top, whose tongues have the
/// tab between them (see `latch_room`), and how wide for nubs through its tongues, in either.
pub(super) fn flats(fit: &Fit, b: &Build) -> ([f64; 2], f64) {
    let least = need(HOOK.min(b.wall), fit, b);
    ([least - 2.0 * (TAB + 1.0), least], need(b.wall, fit, b))
}

impl Tongues {
    /// Where a wall's tongues' pads end towards the middle.
    pub(super) fn stops(&self, w: usize) -> [f64; 2] {
        self.at[w].map(|(.., stop)| stop)
    }

    /// What a wall's tongues leave between them: their pads' ends, or their free ends where the cage isn't latched.
    pub(super) fn between(&self, w: usize, latched: bool) -> (f64, f64) {
        let [a, b] = if latched { self.stops(w) } else { self.at[w].map(|(free, ..)| free) };
        span(a, b)
    }

    /// What a wall's tongues' pads span across, in a wall `wall` thick.
    pub(super) fn pad_spans(&self, w: usize, wall: f64) -> [(f64, f64); 2] {
        self.at[w].map(|(free, root, stop)| span(pad_end(free, root, wall), stop))
    }
}

/// Where a tongue's pad ends at its root, in a wall `wall` thick: its round goes into the wall where that turns from
/// the flat stretch.
fn pad_end(free: f64, root: f64, wall: f64) -> f64 {
    root + (root - free).signum() * (wall - ROUND).max(ROOT + 0.1)
}

/// How far forward the openings behind a latched cage's tongues reach, its collar's back end at `z_collar`: a rail
/// short of their slits.
pub(super) fn behind(z_collar: f64) -> f64 {
    z_collar - REACH - SLIT - RAIL
}

#[cfg(test)]
#[path = "latch_test.rs"]
mod tests;
