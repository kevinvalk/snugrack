//! What the device looks like end-on, depth by depth. The faceplate nest is a stack of these
//! silhouettes: when the device slides through a plane, everything ahead of it passes that plane, so
//! the plane must clear the silhouette of everything ahead. The cage's cavity and struts take the
//! whole device's, and that of what stands out behind its back face.
//!
//! All of this is clip, project and union, so the device mesh need not be watertight.

use std::rc::Rc;

use glam::DVec3;

use crate::mesh::Tri;
use crate::poly::{self, Contour, Shapes};

/// A sweep back through a device from its front face (z = 0), or forwards from its rear: what has passed so far,
/// seen end-on. A copy goes on from where the sweep is, so a search for a depth never starts over.
#[derive(Clone)]
pub struct Sweep {
    /// The faces that project to something, each with its far and near z, nearest first.
    faces: Rc<[(Tri, f64, f64)]>,
    /// How many of them the sweep has reached, and which of those it hasn't passed yet.
    reached: usize,
    limit: usize,
    crossing: Vec<usize>,
    plane: f64,
    seen: Shapes,
}

impl Sweep {
    pub fn front(tris: &[Tri]) -> Sweep {
        Self::new(tris.iter().copied())
    }

    fn new(tris: impl Iterator<Item = Tri>) -> Sweep {
        // Faces along the depth axis project to nothing; dropping them up front saves most clipping.
        let mut faces: Vec<(Tri, f64, f64)> = tris
            .filter(|t| (t[1] - t[0]).cross(t[2] - t[0]).z.abs() > 1e-9)
            .map(|t| (t, t[0].z.min(t[1].z).min(t[2].z), t[0].z.max(t[1].z).max(t[2].z)))
            .collect();
        faces.sort_by(|a, b| b.2.total_cmp(&a.2));
        Sweep {
            limit: faces.len(),
            faces: faces.into(),
            reached: 0,
            crossing: Vec::new(),
            plane: f64::INFINITY,
            seen: Shapes::new(),
        }
    }

    /// With depths measured forwards from the rear face.
    pub fn rear(tris: &[Tri]) -> Sweep {
        let back = tris.iter().flatten().map(|p| p.z).fold(f64::INFINITY, f64::min);
        Self::new(tris.iter().map(|t| t.map(|p| DVec3::new(p.x, p.y, back - p.z))))
    }

    /// Keep only faces that reach into the plate, even when looking a layer beyond it for ports.
    pub fn through(&self, depth: f64) -> Sweep {
        let limit = self.faces.partition_point(|f| f.2 >= -depth);
        Sweep { limit, ..self.clone() }
    }

    /// On to `depth`, no shallower than the last: the projection onto XY of everything within it, holes filled.
    /// Only the slab since the last depth is added, and thin slabs are far quicker than all at once.
    pub fn to(&mut self, depth: f64) -> &Shapes {
        if let Some(all) = self.project(depth) {
            self.seen = poly::fill_holes(&all, 0.5);
        }
        &self.seen
    }

    /// The openings through the front, before we fill them for the rest of the sweep.
    pub fn holes(mut self, depth: f64) -> Shapes {
        self.project(depth)
            .unwrap_or_default()
            .into_iter()
            .flat_map(|shape| shape.into_iter().skip(1).map(|hole| vec![hole]))
            .collect()
    }

    fn project(&mut self, depth: f64) -> Option<Shapes> {
        let plane = -depth;
        while self.reached < self.limit && self.faces[self.reached].2 >= plane {
            self.crossing.push(self.reached);
            self.reached += 1;
        }
        let (mut front, mut back) = (Vec::new(), Vec::new());
        let pieces: Vec<Contour> = self
            .crossing
            .iter()
            .map(|&i| {
                let (t, far, near) = &self.faces[i];
                let piece = if *far < plane { clip(t, plane, true, &mut front) } else { t };
                let piece = if *near > self.plane { clip(piece, self.plane, false, &mut back) } else { piece };
                piece.iter().map(|p| [snap(p.x), snap(p.y)]).collect::<Contour>()
            })
            .filter(|piece| piece.len() >= 3)
            .collect();
        let faces = &self.faces;
        self.crossing.retain(|&i| faces[i].1 < plane);
        self.plane = plane;
        (!pieces.is_empty()).then(|| poly::union_polygons(self.seen.iter().flatten().cloned().chain(pieces)))
    }
}

/// Entry `i` is what a [`Sweep`] from the front has seen by `depths[i]`, tidied. `depths` must increase.
pub fn front_silhouettes(tris: &[Tri], depths: &[f64]) -> Vec<Shapes> {
    let mut sweep = Sweep::front(tris);
    depths.iter().map(|&depth| poly::tidy(sweep.to(depth))).collect()
}

/// Facets seen almost edge-on project to slivers whose edges run a hair apart along the same line,
/// and the union crawls through all the places where they nearly cross. On a grid this fine, far
/// below anything a printer resolves, they run along one line instead.
fn snap(v: f64) -> f64 {
    (v / 1e-4).round() * 1e-4
}

/// Clip a convex polygon against `z >= c` (`keep_above`) or `z <= c`.
fn clip<'a>(polygon: &[DVec3], c: f64, keep_above: bool, out: &'a mut Vec<DVec3>) -> &'a [DVec3] {
    let inside = |p: &DVec3| if keep_above { p.z >= c } else { p.z <= c };
    out.clear();
    for (i, &a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        if inside(&a) {
            out.push(a);
        }
        if inside(&a) != inside(&b) {
            out.push(a.lerp(b, (c - a.z) / (b.z - a.z)));
        }
    }
    out
}

#[cfg(test)]
#[path = "silhouette_test.rs"]
mod tests;
