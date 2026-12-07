//! A tiny CSG tree. The core decides what to build; a CAD kernel in a web worker (`ui/engine/brep.ts`) builds it.

use serde::Serialize;
use tsify::Tsify;

use crate::poly::{self, Contour};

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, Tsify)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    X,
    Y,
    Z,
}

#[derive(Clone, Debug, Serialize, Tsify)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Solid {
    /// Prism along `axis` from `lo` to `hi`. Profile coordinates are the two other axes in
    /// cyclic order: X -> (y, z), Y -> (z, x), Z -> (x, y). Contours are filled with the
    /// non-zero rule, so overlapping contours union and CW contours inside CCW ones are holes.
    Extrude {
        axis: Axis,
        contours: Vec<Contour>,
        lo: f64,
        hi: f64,
    },
    /// Through flat `rings` of as many points each, every point joined straight to the same one on the next ring,
    /// closed by the first and the last: a slope between outlines. Where points of a ring fall together, so do
    /// the faces between them.
    Loft {
        rings: Vec<Vec<[f64; 3]>>,
    },
    Union {
        children: Vec<Solid>,
    },
    Difference {
        base: Box<Solid>,
        cut: Vec<Solid>,
    },
    /// Where its geometry comes from: a name, and the file and line that made it, so a face of the
    /// finished part can be traced back to the code. Labels don't nest: one inside another would take its place.
    Label {
        name: String,
        at: String,
        solid: Box<Solid>,
    },
}

impl Solid {
    /// Prism along Z with an (x, y) profile.
    pub fn prism_z(contours: Vec<Contour>, z0: f64, z1: f64) -> Solid {
        Solid::prism(Axis::Z, contours, z0, z1)
    }

    /// Prism along X with a (y, z) profile.
    pub fn prism_x(contours: Vec<Contour>, x0: f64, x1: f64) -> Solid {
        Solid::prism(Axis::X, contours, x0, x1)
    }

    /// No outlines make nothing: an empty union, which the kernel handles, rather than an empty
    /// cross-section, which it doesn't.
    fn prism(axis: Axis, contours: Vec<Contour>, a: f64, b: f64) -> Solid {
        if contours.is_empty() {
            return Solid::union(Vec::new());
        }
        Solid::Extrude { axis, contours, lo: a.min(b), hi: a.max(b) }
    }

    /// See [`Solid::Loft`].
    pub fn loft(rings: Vec<Vec<[f64; 3]>>) -> Solid {
        assert!(rings.iter().all(|r| r.len() == rings[0].len()), "a loft's rings have different numbers of points");
        Solid::Loft { rings }
    }

    /// A loft through outlines of any number of points, each at its z: every point is joined to the nearest of the
    /// next outline (see [`poly::stitch`]), so the rings repeat points wherever one outline has more than the next.
    pub fn stack(layers: &[(f64, Contour)]) -> Solid {
        let outlines: Vec<&Contour> = layers.iter().map(|(_, c)| c).collect();
        // Each ring as indices into its outline, all as long: a column is a point of every ring.
        let mut rings: Vec<Vec<usize>> = vec![(0..outlines[0].len()).collect()];
        for pair in outlines.windows(2) {
            let last = &rings[rings.len() - 1];
            // From where the last ring moves on to a new point, so each point's columns are one run.
            let n = last.len();
            let turn = (0..n).find(|&k| last[k] != last[(k + n - 1) % n]).unwrap_or(0);
            rings.iter_mut().for_each(|r| r.rotate_left(turn));
            let last = &rings[rings.len() - 1];
            let mut joined = poly::stitch(pair[0], pair[1], last[0]).into_iter().peekable();
            let (mut wider, mut next) = (vec![Vec::new(); rings.len()], Vec::new());
            let mut from = 0;
            while from < n {
                let to = (from..n).find(|&k| last[k] != last[from]).unwrap_or(n);
                let mut mine = Vec::new();
                while let Some((_, j)) = joined.next_if(|(i, _)| *i == last[from]) {
                    mine.push(j);
                }
                // The walk round ends back on the first point, with what's left of the next outline.
                if to == n {
                    mine.extend(joined.by_ref().map(|(_, j)| j));
                }
                let width = (to - from).max(mine.len());
                for (wide, ring) in wider.iter_mut().zip(&rings) {
                    wide.extend(ring[from..to].iter().chain(std::iter::repeat_n(&ring[to - 1], width - (to - from))));
                }
                next.extend(mine.iter().chain(std::iter::repeat_n(&mine[mine.len() - 1], width - mine.len())));
                from = to;
            }
            wider.push(next);
            rings = wider;
        }
        let ring = |(indices, (z, outline)): (&Vec<usize>, &(f64, Contour))| {
            indices.iter().map(|&i| [outline[i][0], outline[i][1], *z]).collect()
        };
        Solid::loft(rings.iter().zip(layers).map(ring).collect())
    }

    /// A cut along y from `lo` to `hi`, of outlines in (x, z).
    pub fn through(contours: Vec<Contour>, (lo, hi): (f64, f64)) -> Solid {
        // Along y a prism's profile is (z, x).
        Solid::prism(Axis::Y, contours.iter().map(|c| c.iter().map(|p| [p[1], p[0]]).collect()).collect(), lo, hi)
    }

    pub fn union(children: Vec<Solid>) -> Solid {
        Solid::Union { children }
    }

    /// Label this geometry with `name` and the place it's labeled at.
    #[track_caller]
    pub fn labeled(self, name: &str) -> Solid {
        let at = std::panic::Location::caller();
        Solid::Label { name: name.into(), at: format!("{}:{}", at.file(), at.line()), solid: Box::new(self) }
    }

    pub fn difference(base: Solid, cut: Vec<Solid>) -> Solid {
        if cut.is_empty() { base } else { Solid::Difference { base: Box::new(base), cut } }
    }

    /// The same solid `by` further along x.
    pub fn across(self, by: f64) -> Solid {
        let all = |solids: Vec<Solid>| solids.into_iter().map(|s| s.across(by)).collect();
        match self {
            _ if by == 0.0 => self,
            Solid::Extrude { axis: Axis::X, contours, lo, hi } => {
                Solid::Extrude { axis: Axis::X, contours, lo: lo + by, hi: hi + by }
            }
            // Along y a profile is (z, x), along z (x, y).
            Solid::Extrude { axis, mut contours, lo, hi } => {
                let x = (axis == Axis::Y) as usize;
                contours.iter_mut().flatten().for_each(|p| p[x] += by);
                Solid::Extrude { axis, contours, lo, hi }
            }
            Solid::Loft { mut rings } => {
                rings.iter_mut().flatten().for_each(|p| p[0] += by);
                Solid::Loft { rings }
            }
            Solid::Union { children } => Solid::Union { children: all(children) },
            Solid::Difference { base, cut } => Solid::Difference { base: Box::new(base.across(by)), cut: all(cut) },
            Solid::Label { name, at, solid } => Solid::Label { name, at, solid: Box::new(solid.across(by)) },
        }
    }

    /// The pieces of the solids labeled `name`, for tests to find what they check.
    #[cfg(test)]
    pub fn find(&self, name: &str) -> Vec<&Solid> {
        match self {
            Solid::Label { name: n, solid, .. } if n == name => solid.pieces(),
            Solid::Label { solid, .. } => solid.find(name),
            Solid::Union { children } => children.iter().flat_map(|c| c.find(name)).collect(),
            Solid::Difference { base, cut } => {
                base.find(name).into_iter().chain(cut.iter().flat_map(|c| c.find(name))).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Prisms and lofts, through unions, and what's cut from them after.
    #[cfg(test)]
    fn pieces(&self) -> Vec<&Solid> {
        match self {
            Solid::Union { children } => children.iter().flat_map(Solid::pieces).collect(),
            Solid::Difference { base, cut } => {
                base.pieces().into_iter().chain(cut.iter().flat_map(Solid::pieces)).collect()
            }
            _ => vec![self],
        }
    }

    /// The prisms labeled `name`: from, to, and their outlines.
    #[cfg(test)]
    pub fn prisms(&self, name: &str) -> Vec<(f64, f64, &[Contour])> {
        let found = self.find(name).into_iter();
        found
            .filter_map(|s| match s {
                Solid::Extrude { lo, hi, contours, .. } => Some((*lo, *hi, contours.as_slice())),
                _ => None,
            })
            .collect()
    }

    /// The outlines of the prisms labeled `name`.
    #[cfg(test)]
    pub fn profiles(&self, name: &str) -> Vec<Contour> {
        self.prisms(name).into_iter().flat_map(|(.., c)| c.to_vec()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use i_overlay::i_shape::float::area::Area;

    /// A loft joins its rings point for point: rings with different numbers of points are a bug,
    /// which would leave a solid with a piece missing.
    #[test]
    #[should_panic(expected = "different numbers of points")]
    fn a_loft_needs_rings_of_one_size() {
        let ring = |z: f64, n: usize| (0..n).map(|i| [(i as f64).cos(), (i as f64).sin(), z]).collect();
        Solid::loft(vec![ring(0.0, 3), ring(1.0, 4)]);
    }

    /// Stacked outlines of other numbers of points, wound either way, become rings of one size, each still its
    /// outline, point after point: here a square, an octagon round it, and a triangle round that.
    #[test]
    fn a_stack_joins_outlines_of_any_size() {
        let gon = |n: usize, r: f64| -> Contour {
            (0..n)
                .map(|i| (i as f64 + 0.5) * std::f64::consts::TAU / n as f64)
                .map(|a| [r * a.cos(), r * a.sin()])
                .collect()
        };
        let mut triangle = gon(3, 9.0);
        triangle.reverse();
        let layers = [(0.0, gon(4, 1.0)), (-1.0, gon(8, 2.0)), (-2.0, triangle)];
        let Solid::Loft { rings } = Solid::stack(&layers) else { panic!("expected a loft") };
        assert!(rings.iter().all(|r| r.len() == rings[0].len()));
        for (ring, (z, outline)) in rings.iter().zip(&layers) {
            let mut points: Vec<_> = ring.iter().map(|p| [p[0], p[1]]).collect();
            points.dedup();
            if points.first() == points.last() {
                points.pop();
            }
            assert!(ring.iter().all(|p| p[2] == *z) && points.len() == outline.len(), "{points:?}");
            assert!((points.area() - outline.area().abs()).abs() < 1e-9, "{points:?}");
        }
    }
}
