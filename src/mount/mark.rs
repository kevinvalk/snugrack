//! Where the cage and collar meet we trace both sides of the joint. The print has room for a short code.
//! We keep the full ID for exports and the profiles for comparing joints in the rack.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hasher};
use std::rc::Rc;
use std::sync::LazyLock;

use glam::DVec2;
use serde::Serialize;
use tsify::Tsify;

use super::{FAIR, RELIEF};
use crate::csg::Solid;
use crate::poly::{self, Contour, P2, Shapes};
use crate::rack::{Issue, RowReport, Warning};

#[derive(Default)]
pub(super) struct Joint(Vec<Contour>);

/// Left and right as seen from the front of the rack.
#[derive(Clone, Copy)]
pub(super) enum Face {
    Left,
    Right,
    Collar,
    IndexedCollar,
}

#[derive(Clone, Debug, Serialize, Tsify)]
pub struct Mark {
    pub code: String,
    pub joint: String,
    /// Only on a collar with room beside its pairing code.
    pub panel: Option<PanelCode>,
    #[serde(skip)]
    profiles: Rc<Vec<Contour>>,
    pub similar: Vec<Comparison>,
}

#[derive(Clone, Debug, Serialize, Tsify)]
pub struct PanelCode {
    pub code: String,
    pub id: String,
    /// From the front, starting at one on the left. Several collars can share one printed piece.
    pub piece: usize,
    pub pieces: usize,
}

impl PanelCode {
    pub(crate) fn new(id: u64, piece: usize, pieces: usize) -> Self {
        Self { code: format!("{}{}", letter(id / 10), id % 10), id: format!("{id:016x}"), piece, pieces }
    }

    pub(crate) fn stamp(&self, [x, y, z]: [f64; 3], room: f64) -> Solid {
        // The extra millimeter on the wide dash takes the last gap. Keep the right end clear of the pairing square.
        let half = self.pieces as f64;
        let left = half + (half - 4.0).max(0.0);
        let indexed = self.pieces > 1 && left + 0.5 <= room;
        let surface = if indexed { Face::IndexedCollar } else { Face::Collar };
        let letters = Mark::lettering(&self.code, x, y, z, surface).labeled("panel code");
        if !indexed {
            return letters;
        }
        // The bed is toward +z. Give the bed-facing edge the same 45° ramp as the lettering.
        let (face, root) = (y - RELIEF, y + RELIEF / 2.0);
        let bottom = z - 6.6;
        let mut start = x - left;
        let mut dashes = Vec::with_capacity(self.pieces);
        for i in 1..=self.pieces {
            let (width, height) = if i == self.piece { (2.0, 1.2) } else { (1.0, 0.6) };
            let top = bottom + height;
            let profile = vec![[face, bottom], [root, bottom], [root, top + (root - face)], [face, top]];
            dashes.push(Solid::prism_x(vec![profile], start, start + width));
            start += width + 1.0;
        }
        Solid::union(vec![letters, Solid::union(dashes).labeled("piece position")])
    }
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

fn letter(n: u64) -> char {
    LETTERS[(n % LETTERS.len() as u64) as usize] as char
}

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
        let code = format!("{}{}{:02}", letter(family.finish()), letter(id / 100), id % 100);
        Mark { code, joint: format!("{id:016x}"), panel: None, profiles: Rc::new(self.0), similar: Vec::new() }
    }
}

/// Warn once per panel even when several collars carry the same code.
pub(crate) fn compare(rows: &mut [RowReport], warnings: &mut Vec<Warning>) {
    let panels: Vec<_> = rows
        .iter()
        .enumerate()
        .filter_map(|(r, row)| {
            let panel = row.devices.iter().flatten().find_map(|d| d.mark.as_ref()?.panel.as_ref())?;
            Some((r, panel))
        })
        .collect();
    for &(row, panel) in &panels {
        if panels.iter().any(|(_, other)| panel.code == other.code && panel.id != other.id) {
            let issue = Issue::SharedPanelCode { code: panel.code.clone() };
            warnings.push(Warning { row: Some(row), device: None, issue });
        }
    }

    // Compare each pair of joints once, closest first in both lists.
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
    pub(super) fn stamp(&self, center: f64, face: f64, z: f64, surface: Face) -> Solid {
        Self::lettering(&self.code, center, face, z, surface).labeled("match mark")
    }

    fn lettering(code: &str, center: f64, face: f64, z: f64, surface: Face) -> Solid {
        let indexed = matches!(surface, Face::IndexedCollar);
        let columns = if code.len() == 2 { [0.0; 2] } else { [-2.75, 2.75] };
        let (upper, lower) = if indexed { (3.8, -2.0) } else { (3.35, -3.35) };
        let down = match surface {
            Face::Right => DVec2::X,
            Face::Left => DVec2::NEG_X,
            Face::Collar | Face::IndexedCollar => DVec2::Y,
        };
        let mut letters = Vec::new();
        for (i, c) in code.chars().enumerate() {
            let x = columns[i % 2];
            let y = if c.is_ascii_uppercase() { upper } else { lower };
            let point = |p: DVec2, d: f64| {
                let (u, v) = (x + p.x, y + p.y);
                match surface {
                    Face::Right => [face + d, center + v, z - u],
                    Face::Left => [face - d, center + v, z + u],
                    Face::Collar | Face::IndexedCollar => [center + u, face - d, z + v],
                }
            };
            for shape in glyph(c, indexed) {
                let (outer, holes) = shape.split_first().unwrap();
                let cuts = holes.iter().map(|h| stroke(h, down, 0.1, point)).collect();
                letters.push(Solid::difference(stroke(outer, down, 0.0, point), cuts));
            }
        }
        Solid::union(letters)
    }
}

// Work from the raised face back to the wall. Only edges facing the bed move, one mm down per mm in.
// Sliding the whole letter would leave a knife edge on top. Holes wind the other way, so the same rule
// supports the ceiling of a hole.
fn stroke(path: &Contour, down: DVec2, past: f64, point: impl Fn(DVec2, f64) -> [f64; 3]) -> Solid {
    let faces_bed = |edge| down.perp_dot(edge) > 0.0;
    let mut outline = Vec::new();
    let mut edges = Vec::new();
    for i in 0..path.len() {
        let p = DVec2::from(path[i]);
        let a = p - DVec2::from(path[(i + path.len() - 1) % path.len()]);
        let b = DVec2::from(path[(i + 1) % path.len()]) - p;
        // A rounded end opens into a flat side between the ramp and the square top.
        if a.perp_dot(b) > 0.0 && down.perp_dot(a) * down.perp_dot(b) < 0.0 {
            outline.push(p);
            edges.push(if faces_bed(a) { -down } else { down });
        }
        outline.push(p);
        edges.push(b);
    }

    let ring = |outline: &[DVec2], d| outline.iter().map(|&p| point(p, d)).collect();
    let mut rings = Vec::new();
    if past > 0.0 {
        rings.push(ring(&outline, RELIEF + past));
    }
    let n = edges.len();
    let mut depth = RELIEF;
    loop {
        rings.push(ring(&outline, depth));
        if depth <= 0.0 {
            break;
        }
        // An inside corner slides along the stationary edge. When a short edge runs out, its two
        // corners travel together from there on. Otherwise the outline would fold back.
        let mut motion = Vec::with_capacity(n);
        for i in 0..n {
            let mut live = edges[i..].iter().chain(&edges[..i]).copied().filter(|e| *e != DVec2::ZERO);
            let (a, b) = (live.next().unwrap(), live.next_back().unwrap());
            let (a, b) = if faces_bed(a) { (a, b) } else { (b, a) };
            motion.push(if !faces_bed(a) {
                DVec2::ZERO
            } else if faces_bed(b) {
                down
            } else {
                b * (a.perp_dot(down) / a.perp_dot(b))
            });
        }
        let mut step = depth;
        let mut closed = None;
        for (i, &edge) in edges.iter().enumerate() {
            let j = (i + 1) % n;
            let speed = edge.dot(motion[i] - motion[j]);
            if speed > 0.0 && edge.dot(outline[j] - outline[i]) < speed * step {
                step = edge.dot(outline[j] - outline[i]) / speed;
                closed = Some(i);
            }
        }
        for (p, v) in outline.iter_mut().zip(motion) {
            *p += v * step;
        }
        if let Some(i) = closed {
            edges[i] = DVec2::ZERO;
        }
        depth -= step;
    }
    // A scanned wall can recede slightly. Sink the root straight in so the gap in the 4 stays open.
    rings.push(ring(&outline, -RELIEF / 2.0 - past));
    rings.reverse();
    Solid::loft(rings)
}

// Keep the side bearings. Shorter capitals leave room for the position dashes on a split panel.
pub(super) fn glyph(c: char, indexed: bool) -> &'static Shapes {
    static FONT: LazyLock<BTreeMap<char, [Shapes; 2]>> = LazyLock::new(|| {
        let data = include_str!(concat!(env!("OUT_DIR"), "/sono.json"));
        let (advance, height, outlines): (f64, f64, BTreeMap<char, Vec<Contour>>) = serde_json::from_str(data).unwrap();
        let mut glyphs = BTreeMap::new();
        for (c, paths) in outlines {
            let sizes = [5.2, 4.35].map(|h| {
                let mut outline = paths.clone();
                for [x, y] in outline.iter_mut().flatten() {
                    *x = (*x / advance - 0.5) * 4.2;
                    *y = (*y / height - 0.5) * h;
                }
                poly::simplify(&[outline], FAIR)
            });
            glyphs.insert(c, sizes);
        }
        glyphs
    });
    &FONT[&c][indexed as usize]
}
