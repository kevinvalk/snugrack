//! Where the cage and collar meet we trace both sides of the joint. The print has room for a short code.
//! We keep the full ID for exports and the profiles for comparing joints in the rack.

use std::hash::{DefaultHasher, Hasher};
use std::rc::Rc;

use glam::DVec2;
use serde::Serialize;
use tsify::Tsify;

use super::RELIEF;
use crate::csg::Solid;
use crate::poly::{self, Contour, P2};
use crate::rack::{Issue, RowReport, Warning};

#[derive(Default)]
pub(super) struct Joint(Vec<Contour>);

#[derive(Clone, Debug, Serialize, Tsify)]
pub struct Mark {
    pub code: String,
    pub joint: String,
    #[serde(skip)]
    profiles: Rc<Vec<Contour>>,
    pub similar: Vec<Comparison>,
}

#[derive(Clone, Debug, Serialize, Tsify)]
pub struct Comparison {
    pub row: usize,
    pub device: usize,
    /// Largest sampled offset in mm. Absent for different joints with the same printed code.
    pub offset: Option<f64>,
}

// We leave out B, I, O and S, which can read like digits, and Q and W, which lose detail at this size.
pub(super) const LETTERS: &[u8] = b"ACDEFGHJKLMNPRTUVXYZ";

impl Joint {
    pub(super) fn trace(&mut self, points: &[P2]) {
        self.0.push(points.to_vec());
    }

    pub(super) fn mark(self, size: P2, latched: bool, has_tab: bool) -> Mark {
        // Group plugs by size in 2 mm steps. Keeping three characters for the variant gives us 2,000
        // possibilities within a family. Two digits alone would repeat often while tuning one fit.
        let microns = |v: f64| (v * 1000.0).round() as i32;
        let mut family = DefaultHasher::new();
        for v in size {
            family.write(&((microns(v) + 1000) / 2000).to_le_bytes());
        }
        family.write(&[latched as u8, has_tab as u8]);
        // A micron grid keeps roundoff out. The profiles along the plug start at the back of the plate.
        let mut hash = DefaultHasher::new();
        for points in &self.0 {
            hash.write(&(points.len() as u32).to_le_bytes());
            for v in points.iter().flatten() {
                hash.write(&microns(*v).to_le_bytes());
            }
        }
        let id = hash.finish();
        let letter = |n: u64| LETTERS[(n % LETTERS.len() as u64) as usize] as char;
        let code = format!("{}{}{:02}", letter(family.finish()), letter(id / 100), id % 100);
        Mark { code, joint: format!("{id:016x}"), profiles: Rc::new(self.0), similar: Vec::new() }
    }
}

/// Compare each pair once, closest first in both lists. The part itself stays independent of its neighbors.
pub(crate) fn compare(rows: &mut [RowReport], warnings: &mut Vec<Warning>) {
    let mut marks: Vec<_> = rows
        .iter_mut()
        .enumerate()
        .flat_map(|(r, row)| {
            row.devices
                .iter_mut()
                .enumerate()
                .filter_map(move |(d, report)| Some((r, d, report.as_mut()?.mark.as_mut()?)))
        })
        .collect();
    while let Some((row, device, mark)) = marks.pop() {
        for (r, d, other) in &mut marks {
            // A collision needs attention even when the joints are far apart.
            let offset = if mark.code == other.code && mark.joint != other.joint {
                None
            } else {
                let Some(mm) = mark.offset(other) else { continue };
                Some(mm)
            };
            mark.similar.push(Comparison { row: *r, device: *d, offset });
            other.similar.push(Comparison { row, device, offset });
        }
        mark.similar.sort_by(|a, b| a.offset.partial_cmp(&b.offset).expect("finite offsets"));
        if mark.similar.iter().any(|m| m.offset.is_none()) {
            let issue = Issue::SharedCode { code: mark.code.clone() };
            warnings.push(Warning { row: Some(row), device: Some(device), issue });
        }
    }
}

impl Mark {
    /// Compare corresponding outlines both ways, including the latch and tab. A size bucket boundary can
    /// separate nearly identical parts, so we never filter on the first letter.
    fn offset(&self, other: &Self) -> Option<f64> {
        if self.joint == other.joint {
            return Some(0.0);
        }
        if self.profiles.len() != other.profiles.len() {
            return None;
        }
        let mut worst = 0.0_f64;
        for (a, b) in self.profiles.iter().zip(other.profiles.iter()).rev() {
            if a == b {
                continue;
            }
            for (from, to) in [(a, b), (b, a)] {
                for &p in from {
                    worst = worst.max(poly::distance(to, p));
                    if worst > 1.0 {
                        return None;
                    }
                }
            }
        }
        Some(worst)
    }

    /// The top of the code points up the rack on the cage and toward the front on the collar.
    pub(super) fn stamp(&self, center: f64, face: f64, z: f64, cage: bool) -> Solid {
        // In the lettering's frame the bed is to the right on the cage and above on the collar.
        let (left, bottom, bed) = if cage { (-z, center, DVec2::X) } else { (center, z, DVec2::Y) };
        let mut letters = Vec::new();
        for (i, c) in self.code.bytes().enumerate() {
            let x = left + if i % 2 == 0 { -4.75 } else { 0.75 };
            let y = bottom + if i < 2 { 0.65 } else { -6.05 };
            let [outer, holes @ ..] = glyph(c) else { unreachable!() };
            let stroke = |path: &[(u8, u8)], hole: bool| {
                let point = |j: usize| {
                    let (u, v) = path[j % path.len()];
                    DVec2::new(x + 0.5 * u as f64, y + 0.54 * v as f64)
                };
                // Extend only edges facing the bed at 45°. Intersect the shifted lines at each corner
                // so each side stays planar, even where a diagonal meets the stem of an N.
                let shift = |edge: DVec2| {
                    let by = edge.perp_dot(bed);
                    if hole { by.max(0.0) } else { by.min(0.0) }
                };
                let ring = |d: f64| {
                    (0..path.len())
                        .map(|j| {
                            let p = point(j);
                            let a = p - point(j + path.len() - 1);
                            let b = point(j + 1) - p;
                            let miter = (b * shift(a) - a * shift(b)) / a.perp_dot(b);
                            let DVec2 { x: u, y: v } = p + miter * (RELIEF - d);
                            if cage { [face + d, v, -u] } else { [u, face - d, v] }
                        })
                        .collect()
                };
                // The 0.5 mm notches on K and R must stay open past the cage wall, flat to within 0.05 mm.
                let root = if cage { -0.075 } else { -RELIEF / 2.0 };
                let past = if hole { 0.1 } else { 0.0 };
                Solid::loft(vec![ring(root - past), ring(RELIEF + past)])
            };
            letters.push(Solid::difference(stroke(outer, false), holes.iter().map(|h| stroke(h, true)).collect()));
        }
        Solid::union(letters).labeled("match mark")
    }
}

// Grid coordinates from the bottom left. All outlines run counterclockwise, outside first, then holes.
#[rustfmt::skip]
pub(super) fn glyph(c: u8) -> &'static [&'static [(u8, u8)]] {
    match c {
        b'A' => &[&[(0,0),(2,0),(2,3),(6,3),(6,0),(8,0),(8,8),(6,10),(2,10),(0,8)], TOP],
        b'C' => &[&[(0,2),(2,0),(8,0),(8,2),(2,2),(2,8),(8,8),(8,10),(2,10),(0,8)]],
        b'D' => &[&[(0,0),(6,0),(8,2),(8,8),(6,10),(0,10)], &[(2,2),(5,2),(6,3),(6,7),(5,8),(2,8)]],
        b'E' => &[&[(0,0),(8,0),(8,2),(2,2),(2,4),(7,4),(7,6),(2,6),(2,8),(8,8),(8,10),(0,10)]],
        b'F' => &[&[(0,0),(2,0),(2,4),(7,4),(7,6),(2,6),(2,8),(8,8),(8,10),(0,10)]],
        b'G' => &[&[(0,2),(2,0),(8,0),(8,6),(4,6),(4,4),(6,4),(6,2),(2,2),(2,8),(8,8),(8,10),(2,10),(0,8)]],
        b'H' => &[&[(0,0),(2,0),(2,4),(6,4),(6,0),(8,0),(8,10),(6,10),(6,6),(2,6),(2,10),(0,10)]],
        b'J' => &[&[(0,2),(2,0),(6,0),(8,2),(8,10),(2,10),(2,8),(6,8),(6,2),(2,2),(2,4),(0,4)]],
        b'K' => &[&[(0,0),(2,0),(2,4),(3,4),(6,0),(8,0),(8,1),(6,4),(6,6),(8,9),
                    (8,10),(6,10),(3,6),(2,6),(2,10),(0,10)]],
        b'L' => &[&[(0,0),(8,0),(8,2),(2,2),(2,10),(0,10)]],
        b'M' => &[&[(0,0),(2,0),(2,6),(4,3),(6,6),(6,0),(8,0),(8,10),(6,10),(4,7),(2,10),(0,10)]],
        b'N' => &[&[(0,0),(2,0),(2,6),(6,0),(8,0),(8,10),(6,10),(6,4),(2,10),(0,10)]],
        b'P' => &[&[(0,0),(2,0),(2,4),(6,4),(8,6),(8,8),(6,10),(0,10)], TOP],
        b'R' => &[&[(0,0),(2,0),(2,4),(3,4),(6,0),(8,0),(8,1),(6,3),(6,5),(8,6),(8,8),(6,10),(0,10)], TOP],
        b'T' => &[&[(3,0),(5,0),(5,8),(8,8),(8,10),(0,10),(0,8),(3,8)]],
        b'U' => &[&[(0,2),(2,0),(6,0),(8,2),(8,10),(6,10),(6,2),(2,2),(2,10),(0,10)]],
        b'V' => &[&[(0,8),(3,0),(5,0),(8,8),(8,10),(6,10),(4,4),(2,10),(0,10)]],
        b'X' => &[&[(0,0),(2,0),(4,3),(6,0),(8,0),(8,1),(6,4),(6,6),(8,9),
                    (8,10),(6,10),(4,7),(2,10),(0,10),(0,9),(2,6),(2,4),(0,1)]],
        b'Y' => &[&[(3,0),(5,0),(5,4),(8,8),(8,10),(6,10),(4,6),(2,10),(0,10),(0,8),(3,4)]],
        b'Z' => &[&[(0,0),(8,0),(8,2),(4,2),(4,4),(8,8),(8,10),(0,10),(0,8),(4,8),(4,6),(0,2)]],
        b'0' => &[OCTAGON, &[(2,2),(6,2),(6,8),(2,8)]],
        b'1' => &[&[(1,0),(7,0),(7,2),(5,2),(5,10),(3,10),(1,8),(1,6),(3,7),(3,2),(1,2)]],
        b'2' => &[&[(0,0),(8,0),(8,2),(2,2),(2,4),(6,4),(8,6),(8,8),(6,10),(0,10),(0,8),(6,8),(6,6),(2,6),(0,4)]],
        b'3' => &[&[(0,0),(6,0),(8,2),(8,8),(6,10),(0,10),(0,8),(6,8),(6,6),(2,6),(2,4),(6,4),(6,2),(0,2)]],
        b'4' => &[&[(0,3),(5,3),(5,0),(7,0),(7,3),(8,3),(8,5),(7,5),(7,10),(5,10),(5,5),(2,5),(2,10),(0,10)]],
        b'5' => &[&[(0,0),(6,0),(8,2),(8,4),(6,6),(2,6),(2,8),(8,8),(8,10),(0,10),(0,4),(6,4),(6,2),(0,2)]],
        b'6' => &[&[(0,2),(2,0),(6,0),(8,2),(8,4),(6,6),(2,6),(2,8),(7,8),(7,10),(2,10),(0,8)], BOTTOM],
        b'7' => &[&[(1,0),(3,0),(8,8),(8,10),(0,10),(0,8),(5,8),(5,6),(1,1)]],
        b'8' => &[OCTAGON, TOP, BOTTOM],
        b'9' => &[&[(0,6),(2,4),(6,4),(6,2),(1,2),(1,0),(6,0),(8,2),(8,8),(6,10),(2,10),(0,8)], TOP],
        _ => unreachable!(),
    }
}

const TOP: &[(u8, u8)] = &[(2, 6), (6, 6), (6, 8), (2, 8)];
const BOTTOM: &[(u8, u8)] = &[(2, 2), (6, 2), (6, 4), (2, 4)];
const OCTAGON: &[(u8, u8)] = &[(0, 2), (2, 0), (6, 0), (8, 2), (8, 8), (6, 10), (2, 10), (0, 8)];
