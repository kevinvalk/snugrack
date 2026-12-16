//! The nest: what the faceplate's opening cuts, following the device's front through the plate.

use super::{FAIR, NOTCH, samples};
use crate::csg::Solid;
use crate::mesh::Tri;
use crate::poly::{self, Contour, P2, Shapes};
use crate::project::Project;
use crate::silhouette::Sweep;
use glam::DVec2;

/// We look at the device every so often through the plate, and halfway between two looks wherever
/// the surface, running straight between them, would miss the device there by more than FOLLOW across, and by more
/// than SEAT in depth: a device that sits that much proud or deep is as good as home.
const NEST_STEP: f64 = 0.5;
const FOLLOW: f64 = 0.1;
const SEAT: f64 = 0.05;
/// A device's face is flat to within this: a model may leave parts of it that far behind the rest, which a look right
/// on the face misses, leaving plate a hair thin in the opening.
const FLAT: f64 = 0.001;
/// The thinnest plate that prints: one layer.
const LAYER: f64 = 0.2;

/// Looks at what the plate must clear as the device slides in from behind, with its frontmost point `recess`
/// behind the plate front and its face `face` behind that: a sweep of what's in the plate, and what a sweep that
/// has come no further sees `depth` behind the plate's front, with its z. In front of the face the opening is the
/// face's outline less a lip of width `lip`.
pub(super) fn looks(
    tris: &[Tri],
    p: &Project,
    recess: f64,
    face: f64,
    lip: f64,
) -> (Sweep, impl Fn(&mut Sweep, f64) -> (f64, Shapes)) {
    // Only the part of the device in the plate counts, and each look is far quicker without the rest.
    let deepest = (p.build.plate - recess).max(face);
    let ahead: Vec<Tri> = tris.iter().filter(|t| t.iter().any(|v| v.z >= -deepest)).copied().collect();
    let clearance = p.fit.nest;
    // A port at the edge of the face, whose mouth the rounding closes round just behind it, is a notch at the face,
    // which we'd fill, and a hole a hair deeper, which we cut: plate a hair thick in its mouth. We cut what closes
    // within a layer from the front, and leave what closes deeper to the plate, as a rim that prints.
    let mut behind = Sweep::front(&ahead);
    behind.to(face + LAYER);
    let holes = behind.holes;
    let look = move |sweep: &mut Sweep, depth: f64| {
        let s = poly::union(&poly::tidy(sweep.to((depth - recess).max(face + FLAT))), &holes);
        // Not faired: each look would straighten its own way, and on the shallow slopes at the front
        // outlines that wobble against each other by hundredths of a millimeter crease the surface.
        // A notch whose mouth closes leaves a hole, which would be plate standing in the opening, so
        // we fill that too.
        let hole = poly::fill_holes(&poly::offset(&poly::offset(&s, clearance + FAIR + NOTCH), -NOTCH), 0.0);
        // The lip comes off what's filled: off a face that's only a rim, as an open tube's, it would leave a sliver.
        let hole = if depth - recess <= face { poly::offset(&hole, -lip) } else { hole };
        (-depth, poly::fill_holes(&poly::tidy(&hole), 0.0))
    };
    (Sweep::front(&ahead), look)
}

/// The nest: the looks through a plate `plate` thick that its surface, running straight from each to the next,
/// takes to follow the device.
pub(super) fn nest(front: Sweep, look: impl Fn(&mut Sweep, f64) -> (f64, Shapes), plate: f64) -> Vec<(f64, Shapes)> {
    // A look every step, each with the sweep that made it, which a look deeper goes on from; still to place, the
    // next one on top.
    let mut sweep = front;
    let mut todo: Vec<(Sweep, (f64, Shapes))> = Vec::new();
    for depth in samples(plate, NEST_STEP) {
        let seen = look(&mut sweep, depth);
        todo.push((sweep.clone(), seen));
    }
    todo.reverse();
    let mut looks: Vec<(Sweep, (f64, Shapes))> = todo.pop().into_iter().collect();
    while let Some(next) = todo.pop() {
        let (at, last) = &looks[looks.len() - 1];
        if last.0 - next.1.0 > SEAT {
            let mut on = at.clone();
            let mid = look(&mut on, -(last.0 + next.1.0) / 2.0);
            if !straight(last, &[&mid], &next.1) {
                todo.extend([next, (on, mid)]);
                continue;
            }
        }
        looks.push(next);
    }
    // Halving found where the surface bends, and left a look every step where it doesn't: those between two
    // that the surface runs straight between go, as long as every one gone since the last kept lies on it.
    let mut kept: Vec<(f64, Shapes)> = Vec::new();
    let mut gone: Vec<(f64, Shapes)> = Vec::new();
    let mut looks = looks.into_iter().map(|(_, look)| look).peekable();
    while let Some(look) = looks.next() {
        let between = kept.last().zip(looks.peek());
        let all: Vec<_> = gone.iter().chain([&look]).collect();
        if between.is_some_and(|(last, next)| straight(last, &all, next)) {
            gone.push(look);
        } else {
            kept.push(look);
            gone.clear();
        }
    }
    kept
}

/// What the nest cuts from the plate: a solid through each layer's outlines at its height, straight from each to
/// the one round it in the next layer, and from the last straight on to `base`. Where an outline has none inside
/// it, or several, as when two things that stand out of a device's face meet in the face, there's no telling how
/// the surface runs between them: it steps, the outline taking the place of what's inside it a layer early.
pub(super) fn pocket(layers: &[(f64, Vec<Contour>)], base: f64) -> Solid {
    type Stack = Vec<(f64, Contour)>;
    let (mut done, mut open): (Vec<Stack>, Vec<Stack>) = (Vec::new(), Vec::new());
    let mut above = None;
    for (z, outlines) in layers {
        let mut next = Vec::new();
        for outline in outlines {
            // On its edge counts: one the same there as the last, as along a straight side, still comes round it.
            let around = vec![vec![outline.clone()]];
            let holds = |stack: &Stack| covers(&around)(stack[stack.len() - 1].1[0]);
            let (mut inside, rest): (Vec<_>, Vec<_>) = open.into_iter().partition(holds);
            open = rest;
            if inside.len() == 1 {
                next.extend(inside.pop());
            } else {
                next.push(above.map(|z| (z, outline.clone())).into_iter().collect());
            }
            next.last_mut().expect("just pushed").push((*z, outline.clone()));
            done.extend(inside);
        }
        // What nothing came round, or something stepped round: straight down this layer.
        done.extend(open);
        for stack in &mut done {
            let (last, outline) = stack[stack.len() - 1].clone();
            if above == Some(last) {
                stack.push((*z, outline));
            }
        }
        (open, above) = (next, Some(*z));
    }
    for stack in &mut open {
        stack.push((base, stack[stack.len() - 1].1.clone()));
    }
    Solid::union(done.iter().chain(&open).map(|stack| Solid::stack(stack)).collect())
}

/// Whether the outlines `between` lie on the surface running straight from `a` to `b`, the outlines either side
/// of them, as we build it (see [`pocket`]): each within FOLLOW of it all round at its own depth, or within SEAT of
/// that depth. Blending their distances instead, a side moving out next to an edge that stays put looked bent,
/// being always near that edge, and drafted sides took up to four times the looks they need.
fn straight((za, a): &(f64, Shapes), between: &[&(f64, Shapes)], (zb, b): &(f64, Shapes)) -> bool {
    // Each outline of `a` with the one of `b` round it, and how their points join: no surface where they don't
    // pair up.
    let joined = |shape: &Vec<Contour>| {
        let inner = &shape[0];
        let mut round = b.iter().filter(|outer| poly::inside(&outer[..1], inner[0]));
        let (Some(outer), None) = (round.next(), round.next()) else { return None };
        Some((inner.clone(), outer[0].clone(), poly::stitch(inner, &outer[0], 0)))
    };
    let Some(joins) = a.iter().map(joined).collect::<Option<Vec<_>>>().filter(|joins| joins.len() == b.len()) else {
        return false;
    };
    // The surface's outline a share `f` of the way from `a` to `b`.
    let at = |f: f64| -> Shapes {
        let part = |(inner, outer, pairs): &(Contour, Contour, Vec<(usize, usize)>)| {
            vec![pairs.iter().map(|&(i, j)| DVec2::from(inner[i]).lerp(DVec2::from(outer[j]), f).to_array()).collect()]
        };
        joins.iter().map(part).collect()
    };
    let near = |from: &Shapes, to: &Shapes| from.iter().flatten().flatten().all(|&p| poly::distance(to, p) <= FOLLOW);
    // Outlines grow with depth: between the surface a little shallower and a little deeper, one is on it, give or
    // take that little.
    let within = |inner: &Shapes, outer: &Shapes| {
        let on = covers(outer);
        inner.iter().flatten().flatten().all(|&p| on(p))
    };
    between.iter().all(|(zo, o)| {
        let (f, df) = ((zo - za) / (zb - za), SEAT / (za - zb));
        let s = at(f);
        (near(o, &s) && near(&s, o)) || (within(&at((f - df).max(0.0)), o) && within(o, &at((f + df).min(1.0))))
    })
}

#[cfg(test)]
#[path = "nest_test.rs"]
mod tests;

/// Whether a point lies in `shapes` or on their edge, give or take the grid their points lie on.
fn covers(shapes: &Shapes) -> impl Fn(P2) -> bool + '_ {
    let all = shapes.concat();
    move |p| poly::inside(&all, p) || poly::distance(shapes, p) <= poly::RESOLUTION
}
