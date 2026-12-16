//! The device mesh in its own frame: X width (left to right seen from the front), Y up, Z towards
//! the viewer, millimeters. The front face is at z = 0, the lowest point at y = 0, centered on x.

use glam::{DAffine3, DMat3, DVec3};
use serde::{Deserialize, Serialize};
use tsify::Tsify;

use crate::poly::Contour;

pub type Tri = [DVec3; 3];

/// A direction in the imported model's own axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    PosX,
    NegX,
    PosY,
    NegY,
    PosZ,
    NegZ,
}

impl Direction {
    fn vector(self) -> DVec3 {
        match self {
            Direction::PosX => DVec3::X,
            Direction::NegX => DVec3::NEG_X,
            Direction::PosY => DVec3::Y,
            Direction::NegY => DVec3::NEG_Y,
            Direction::PosZ => DVec3::Z,
            Direction::NegZ => DVec3::NEG_Z,
        }
    }
}

/// Which way the device's front and top face in the imported model. Between them they pick any of
/// the 24 ways a box can sit.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct Orientation {
    pub front: Direction,
    pub up: Direction,
    /// For models that come in the wrong size: 1 leaves them as they are.
    pub scale: f64,
}

/// Bring a flat `[x, y, z, ...]` triangle list in meters (glTF's unit) into the device frame, in
/// millimeters. Also returns the transform from the source model, so a viewer can place it.
pub fn normalize(positions: &[f32], o: &Orientation) -> (Vec<Tri>, DAffine3) {
    let front = o.front.vector();
    // A top along the front can't be; take the model's own up, or its Z if that's the front.
    let up = match o.up.vector() {
        u if u.dot(front) == 0.0 => u,
        _ if front.y == 0.0 => DVec3::Y,
        _ => DVec3::Z,
    };
    // The rows are the device's axes in model coordinates: across, up and front.
    let turn = DMat3::from_cols(up.cross(front), up, front).transpose();
    let pre = DAffine3::from_mat3(turn * 1000.0 * o.scale);
    let (vertices, _) = positions.as_chunks::<3>();
    let (faces, _) = vertices.as_chunks::<3>();
    let mut tris: Vec<Tri> =
        faces.iter().map(|f| f.map(|p| pre.transform_point3(glam::Vec3::from_array(p).as_dvec3()))).collect();
    let (min, max) = bounds(tris.iter().flatten().copied());
    let shift = DVec3::new(-(min.x + max.x) / 2.0, -min.y, -max.z);
    tris.iter_mut().flatten().for_each(|p| *p += shift);
    (tris, DAffine3::from_translation(shift) * pre)
}

pub fn cuboid([w, h, d]: [f64; 3]) -> Vec<Tri> {
    let face = crate::poly::rounded_rect(-w / 2.0, 0.0, w / 2.0, h, 0.0);
    loft(&[(0.0, face.clone()), (-d, face)])
}

/// A device lofted through convex outlines with as many points each, `(z, outline)` front first:
/// a box, or a stand-in for a model in tests.
pub fn loft(rings: &[(f64, Contour)]) -> Vec<Tri> {
    let n = rings[0].1.len();
    let at = |r: usize, i: usize| DVec3::new(rings[r].1[i % n][0], rings[r].1[i % n][1], rings[r].0);
    let sides = (1..rings.len()).flat_map(|r| {
        (0..n)
            .flat_map(move |i| [[at(r - 1, i), at(r - 1, i + 1), at(r, i + 1)], [at(r - 1, i), at(r, i + 1), at(r, i)]])
    });
    let caps =
        [0, rings.len() - 1].into_iter().flat_map(|r| (1..n - 1).map(move |i| [at(r, 0), at(r, i), at(r, i + 1)]));
    sides.chain(caps).collect()
}

pub fn bounds(points: impl Iterator<Item = DVec3>) -> (DVec3, DVec3) {
    points.fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(lo, hi), p| (lo.min(p), hi.max(p)))
}

#[cfg(test)]
#[path = "mesh_test.rs"]
mod tests;
