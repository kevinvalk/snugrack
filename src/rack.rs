//! Each row holds one device on rack ears or a faceplate with a cage per device. A faceplate prints in pieces
//! clipped together on the back, one per device or as few as fit the bed. A detachable ear gets its own piece.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hasher};
use std::ops::Range;
use std::rc::Rc;

use glam::{DMat4, DVec3};
use serde::Serialize;
use tsify::Tsify;

use crate::Device;
use crate::csg::Solid;
use crate::mount::{DeviceFit, Mark, Module, PanelCode, RELIEF, ROUND};
use crate::poly;
use crate::project::{Align, Build, Panel, Project, RackEars, RackWidth, Row, Side, U};

mod ears;
pub use ears::Bracket;
mod joint;
use joint::{DEPTH, TONGUE, clip, joint_room, seam};

/// Between neighboring rows' panels, half at each edge, so stacked rows don't bind.
const PANEL_GAP: f64 = 0.8;
/// How much the faceplate's corners are rounded at the row's ends.
const CORNER: f64 = 1.5;
/// The rail holes are slots EAR_HOLE wide, for an M6 screw, with their round ends' centers EAR_SLOT apart, so the
/// panel can shift sideways to meet rails a little off their nominal spacing.
const EAR_HOLE: f64 = 6.6;
const EAR_SLOT: f64 = 3.0;
/// Room beside a collar at a row's end that neither clips on nor has an ear in its piece.
const MARGIN: f64 = 8.0;
/// How far from the rack, and from each other, devices left out of their row show.
const ASIDE: f64 = 20.0;
/// How much taller than its units a device standing on its own may be: models have feet, and makers round.
const UNIT_SLACK: f64 = 1.0;
/// The webs stiffening the plate between collars and across ears. How thick, how high off the plate, and how far their
/// middles are in from the row's top and bottom.
const WEB: f64 = 3.0;
const WEB_HEIGHT: f64 = 5.0;
const WEB_IN: f64 = 10.0;
/// A web's fillets end this far into a collar's wall, crossing its face rather than running on along it.
const SINK: f64 = 0.1;

#[derive(Debug, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct Assembly {
    pub settings: String,
    pub source: &'static str,
    pub parts: Vec<Part>,
    pub warnings: Vec<Warning>,
    pub rows: Vec<RowReport>,
    pub panel: Panel,
}

#[derive(Debug, Serialize, Tsify)]
pub struct Part {
    pub row: usize,
    pub kind: PartKind,
    /// The device a part belongs to, by its index in the row. For a shared faceplate piece we use the first
    /// device, or none where it's the row's only piece.
    pub device: Option<usize>,
    pub bed: Bed,
    /// Where in the rack its own frame starts, across, up and toward the front. A part is the same
    /// wherever it sits, and what's built of it once does for all.
    pub origin: [f64; 3],
    #[serde(serialize_with = "text")]
    #[tsify(type = "string")]
    pub solid: Solid,
    /// Cable holes, cut from it last: moving one leaves the rest of the piece as it was, built already.
    #[serde(serialize_with = "texts")]
    #[tsify(type = "string | null")]
    pub holes: Option<Solid>,
}

/// A tree goes to what builds it as text: written once, here, which is also how one part is told from another.
fn text<S: serde::Serializer>(tree: &Solid, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str(&serde_json::to_string(tree).map_err(serde::ser::Error::custom)?)
}

fn texts<S: serde::Serializer>(tree: &Option<Solid>, to: S) -> Result<S::Ok, S::Error> {
    match tree {
        Some(tree) => text(tree, to),
        None => to.serialize_none(),
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum Bed {
    Front,
    Back,
    /// Side of the device in XY, the outer face up. Both ears can use the same setup.
    Mill,
    /// Same case datum for STEP. The STL stands on the L-shaped side.
    Side,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum PartKind {
    Faceplate,
    LeftEar,
    RightEar,
    Cage,
    /// What holds a joint shut, by the device right of it, if any.
    Clip,
}

#[derive(Clone, Debug, Serialize, PartialEq, Tsify)]
pub struct Warning {
    pub row: Option<usize>,
    pub device: Option<usize>,
    pub issue: Issue,
}

/// Things the user should know about the design, with the numbers to explain them.
#[derive(Clone, Debug, Serialize, PartialEq, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Issue {
    RailWidth {
        min: f64,
    },
    RailOpening,
    SharedCode {
        code: String,
    },
    SharedPanelCode {
        code: String,
    },
    MissingModel {
        id: String,
    },
    /// The device with its cage is taller than its row, so it's left out.
    TooTall {
        height: f64,
        row: f64,
    },
    /// A mounted device needs room for its collar and joints in what remains of the row. A device on its
    /// existing ears only needs to fit between the rails.
    TooWide {
        width: f64,
        room: f64,
    },
    EarClearance {
        need: f64,
        room: f64,
    },
    EarStock,
    EarBore,
    EarHead,
    EarSink {
        min: f64,
    },
    EarPads,
    EarPadWidth {
        min: f64,
    },
    EarPadLength {
        min: f64,
    },
    EarPadRadius {
        max: f64,
    },
    EarPitch {
        min: f64,
    },
    EarRows {
        min: f64,
    },
    EarDepth {
        first: f64,
        last: f64,
    },
    EarOffset {
        max: f64,
    },
    /// The device has no outline to fit, as a model scaled to nothing hasn't, so it's left out.
    NoOutline,
    CableHole {
        hole: usize,
        conflict: CableConflict,
    },
    /// Without a latch the cage only slides into its collar. Even the shallowest working nubs need flat runs
    /// for two tongues each on the top and bottom and a tab on top, height for the pads and collar, and
    /// depth for the tongues to end before the cage's back.
    Unlatched {
        need: [f64; 3],
        room: [f64; 3],
    },
    /// Even rotated, the part exceeds the bed. We report which ears could detach and how much width
    /// could be saved by reducing gaps or cable room.
    TooBig {
        part: PartKind,
        size: [f64; 3],
        bed: [f64; 3],
        ears: [bool; 2],
        room: f64,
    },
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum CableConflict {
    Miss,
    Catch,
    Slot,
    Joint,
    Rails,
}

#[derive(Clone, Debug, Serialize, Tsify)]
pub struct CableHole {
    pub x: f64,
    pub y: f64,
    /// The cut about its center, for picking and dragging.
    pub outline: poly::Contour,
    /// Where we can drag its center without opening onto a rail.
    pub span: [f64; 2],
}

#[derive(Debug, Serialize, Tsify)]
pub struct RowReport {
    /// By index in the row; none where the device is left out.
    pub devices: Vec<Option<DeviceReport>>,
    /// Source to rack transforms for omitted devices. We show them beside their row so they can be adjusted.
    pub aside: Vec<Option<[f64; 16]>>,
    /// Width used, including collars and joints, and space available between the ears or rails.
    pub width: f64,
    pub room: f64,
    /// Gaps before, between and after mounted devices. Empty for a standalone device or an empty row.
    pub gaps: Vec<f64>,
    /// Where neighboring pieces part in the exploded view, from left to right.
    pub seams: Vec<f64>,
    pub units: u32,
    /// Actual stock and bend after fitting the preferred bracket to the case and rails.
    pub bracket: Option<Bracket>,
}

#[derive(Clone, Debug, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct DeviceReport {
    pub mark: Option<Mark>,
    pub holes: Vec<CableHole>,
    /// Source model to rack frame, column-major 4x4.
    pub matrix: [f64; 16],
    /// Where in the rack the device's own frame starts, which its holes are in: the middle of its bottom front edge.
    pub origin: [f64; 3],
    /// Width, height and depth.
    pub size: [f64; 3],
    /// How far the front opening is inset from the device's outline, sideways and vertically.
    pub retention: [f64; 2],
    pub front: Front,
    /// How far the nubs reach into the tongues, if latched.
    pub latch: Option<f64>,
}

/// What the device's front sits in or against.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum Front {
    /// The faceplate's nest, which follows it, its face flush with the faceplate's.
    Flush,
    /// The nest, set back behind a lip because the device is box-shaped at the front.
    Lip,
    /// A blank plate, with posts when the device needs clearance in front.
    Blank,
}

/// What an end of a row keeps clear of its rail, behind the panel: a bolted-on ear's joint, keeper and all, or a gap.
fn inset(p: &Project, side: Side) -> f64 {
    match side {
        Side::BoltedEar => joint_room(p.build.wall) + p.build.wall / 2.0,
        Side::Ear => p.fit.rail.max(0.0),
        Side::Joiner | Side::Plain => 0.0,
    }
}

/// Between two collars we always leave room for a joint, so moving a seam moves no device.
fn margins(row: &Row, k: usize, n: usize, joint: f64) -> (f64, f64) {
    let room = |side, end| match (side, end) {
        (Side::Ear, true) => 0.0,
        (Side::Plain, true) => MARGIN,
        _ => joint,
    };
    (room(row.left, k == 0), room(row.right, k + 1 == n))
}

type Fitted<'a> = (usize, &'a Device, Rc<DeviceFit>);

fn rack_units(height: f64) -> u32 {
    ((height - UNIT_SLACK) / U).ceil().max(1.0) as u32
}

/// A row measured without building a part. The automatic rack width needs every row before we place the first.
#[derive(Default)]
struct Measured<'a> {
    width: f64,
    standing: Option<&'a Device>,
    ears: Option<(&'a RackEars, Bracket)>,
    devices: Vec<Fitted<'a>>,
    aside: Vec<(usize, &'a Device)>,
    warnings: Vec<Warning>,
}

fn measure<'a>(p: &'a Project, panel: Panel, r: usize, models: &'a HashMap<String, Device>) -> Measured<'a> {
    let row = &p.rows[r];
    let mut measured = Measured::default();
    let height = row.units.max(1) as f64 * U - PANEL_GAP;
    let (lo, hi) = limits(p, row, panel);
    let room = if p.rack == RackWidth::Fit { f64::INFINITY } else { hi - lo };
    let joint = joint_room(p.build.wall);
    let mut inner = 0.0;
    let mut too_wide = Vec::new();
    for (i, id) in row.devices.iter().enumerate() {
        if row.racked && i > 0 {
            break;
        }
        let warn = |issue| Warning { row: Some(r), device: Some(i), issue };
        let Some(device) = models.get(id) else {
            measured.warnings.push(warn(Issue::MissingModel { id: id.clone() }));
            continue;
        };
        if row.racked {
            measured.standing = Some(device);
            measured.width = device.profile.size.x;
            if (p.rack == RackWidth::Fit || measured.width <= panel.rail_opening)
                && let Some(ears) = p.ears.iter().find(|e| e.model == *id && e.enabled)
            {
                match ears.fit(&device.profile, p) {
                    Ok(bracket) => {
                        measured.width += 2.0 * ears.clearance(bracket);
                        measured.ears = Some((ears, bracket));
                    }
                    Err(issue) => measured.warnings.push(warn(issue)),
                }
            }
            break;
        }
        let Some(fit) = device.fit(p.settings(id)) else {
            measured.warnings.push(warn(Issue::NoOutline));
            continue;
        };
        // Include the end margin on the last device. If another fits we replace it with a joint.
        let n = measured.devices.len();
        let (left, right) = margins(row, n, n + 1, joint);
        let width = left + fit.reach().iter().sum::<f64>();
        let after = inner + (width + right);
        let tall = fit.height();
        if tall > height {
            measured.warnings.push(warn(Issue::TooTall { height: tall, row: height }));
        } else if after > room {
            too_wide
                .push(warn(Issue::TooWide { width: after - measured.width, room: (room - measured.width).max(0.0) }));
        } else {
            measured.width = after;
            inner += width + joint;
            measured.devices.push((i, device, fit));
            continue;
        }
        measured.aside.push((i, device));
    }
    measured.warnings.extend(too_wide);
    measured
}

fn ear(side: Side) -> bool {
    matches!(side, Side::Ear | Side::BoltedEar)
}

/// Behind the panel we stay between the rails. At the front we leave 2 mm beside each ear's slots.
fn limits(p: &Project, row: &Row, panel: Panel) -> (f64, f64) {
    let limit = |side| {
        let slot = (panel.hole_spacing - EAR_HOLE - EAR_SLOT) / 2.0 - 2.0;
        let edge = if ear(side) { slot } else { panel.width / 2.0 };
        edge.min(panel.rail_opening / 2.0 - inset(p, side))
    };
    (-limit(row.left), limit(row.right))
}

/// Whether a part of `size` as it prints, across, along and up, fits a bed of `bed`, width, depth and height: as it
/// is, turned, or across the bed at an angle, by Carver's condition for a rectangle in a rectangle.
fn fits(size: [f64; 3], bed: [f64; 3]) -> bool {
    let ([q, p], [b, a]) = ([size[0].min(size[1]), size[0].max(size[1])], [bed[0].min(bed[1]), bed[0].max(bed[1])]);
    let (pp, qq) = (p * p, q * q);
    let flat = p <= a && q <= b;
    let angled = p > a && q <= b && b >= (2.0 * p * q * a + (pp - qq) * (pp + qq - a * a).sqrt()) / (pp + qq);
    size[2] <= bed[2] && (flat || angled)
}

/// A plate can carry several marks, so the file IDs cover the whole rack. Number models in order of use
/// to keep random import IDs out of the hash while preserving which overrides belong to which copy.
fn settings_id(mut rack: Project, models: &HashMap<String, Device>) -> String {
    let ids = rack
        .rows
        .iter_mut()
        .flat_map(|row| &mut row.devices)
        .chain(rack.holes.iter_mut().map(|h| &mut h.model))
        .chain(rack.blanks.iter_mut().map(|b| &mut b.model))
        .chain(rack.ears.iter_mut().map(|e| &mut e.model))
        .chain(rack.overrides.iter_mut().map(|o| &mut o.model));
    let mut order = HashMap::new();
    let mut hash = DefaultHasher::new();
    for id in ids {
        hash.write(&models.get(id).map_or(0, |d| d.profile.mesh_id).to_le_bytes());
        let next = order.len();
        *id = order.entry(std::mem::take(id)).or_insert(next).to_string();
    }
    hash.write(&serde_json::to_vec(&rack).unwrap());
    format!("{:016x}", hash.finish())
}

pub fn generate(p: &Project, models: &HashMap<String, Device>) -> Assembly {
    let settings = settings_id(p.clone(), models);
    let source = env!("SNUGRACK_SOURCE");
    // The face must take a square cage nut hole and leave room for the return at the outside edge.
    let panel = p.rack.dimensions(p.rails);
    let min = 14.0;
    let issue = if p.rails.width < min {
        Some(Issue::RailWidth { min })
    } else if panel.rail_opening <= 0.0 {
        Some(Issue::RailOpening)
    } else {
        None
    };
    if let Some(issue) = issue {
        let warnings = vec![Warning { row: None, device: None, issue }];
        return Assembly { settings, source, parts: vec![], rows: vec![], warnings, panel };
    }
    let joint = joint_room(p.build.wall);
    let measured: Vec<_> = (0..p.rows.len()).map(|r| measure(p, panel, r, models)).collect();
    let panel = if p.rack == RackWidth::Fit {
        let need = p
            .rows
            .iter()
            .zip(&measured)
            .map(|(row, m)| if row.racked { m.width } else { m.width + inset(p, row.left) + inset(p, row.right) })
            .fold(0.0, f64::max)
            + 0.01;
        // A few millimeters narrower than standard buys nothing and risks a rack that won't fit.
        let inch19 = panel.rail_opening;
        let rack = if measured.iter().all(|m| m.width == 0.0) {
            RackWidth::Inch10
        } else if (inch19 - 10.0..=inch19).contains(&need) {
            RackWidth::Inch19
        } else {
            RackWidth::Custom { rail_opening: need }
        };
        rack.dimensions(p.rails)
    } else {
        panel
    };
    let (half, hole_x, rails) = (panel.width / 2.0, panel.hole_spacing / 2.0, panel.rail_opening);
    let (mut parts, mut warnings, mut rows) = (Vec::new(), Vec::new(), Vec::new());
    let mut top = 0.0;
    for (r, (row, measured)) in p.rows.iter().zip(measured).enumerate() {
        let Measured { standing, ears, width: total, devices: fitted, aside, warnings: issues } = measured;
        warnings.extend(issues);
        let report =
            |device: &Device, size: DVec3, retention, front, mount: Option<&Module>, shift: DVec3| DeviceReport {
                mark: mount.and_then(|m| m.lettering.as_ref()).map(|l| l.mark.clone()),
                holes: Vec::new(),
                matrix: (DMat4::from_translation(shift) * DMat4::from(device.to_device)).to_cols_array(),
                origin: shift.to_array(),
                size: size.to_array(),
                retention,
                front,
                latch: mount.and_then(|m| m.latch),
            };
        if row.racked {
            let size = standing.map_or(DVec3::ZERO, |d| d.profile.size);
            let units = rack_units(size.y);
            top -= units as f64 * U;
            let mut devices = vec![None; row.devices.len()];
            let mut bracket = None;
            if size.x > rails {
                let issue = Issue::TooWide { width: size.x, room: rails };
                warnings.push(Warning { row: Some(r), device: Some(0), issue });
            } else if let Some(d) = standing {
                let mut shift = DVec3::new(0.0, top, 0.0);
                if let Some((ears, mut stock)) = ears {
                    // We center the chassis in its units and measure from the case, past any proud LEDs.
                    let middle = top + units as f64 * U / 2.0;
                    // The backs of the flanges sit on the same rails even when the stock differs from the plate.
                    let front = stock.thickness - p.build.plate;
                    shift = DVec3::new(0.0, middle - size.y / 2.0, front + d.profile.face);
                    if ears.fdm {
                        stock.reinforce((rails - size.x) / 2.0);
                        let size =
                            [stock.depth, (panel.width - size.x) / 2.0 + ears.pad_depth, units as f64 * U - PANEL_GAP];
                        let bed = p.build.bed;
                        if !fits(size, bed) {
                            for part in [PartKind::LeftEar, PartKind::RightEar] {
                                let issue = Issue::TooBig { part, size, bed, ears: [false; 2], room: 0.0 };
                                warnings.push(Warning { row: Some(r), device: Some(0), issue });
                            }
                        }
                    }
                    parts.extend(ears.pair(stock, r, [middle, front], units, panel, size.x));
                    bracket = Some(stock);
                }
                devices[0] = Some(report(d, size, [0.0; 2], Front::Flush, None, shift));
            }
            let aside = vec![None; row.devices.len()];
            rows.push(RowReport {
                devices,
                aside,
                width: total,
                room: rails,
                gaps: Vec::new(),
                seams: Vec::new(),
                units,
                bracket,
            });
            continue;
        }
        // The row's parts are built in frames of their own, up from the middle of its panel, which is this tall
        // wherever it is.
        let units = row.units.max(1);
        let height = units as f64 * U - PANEL_GAP;
        let middle = top - units as f64 * U / 2.0;
        let (y0, y1) = (-height / 2.0, height / 2.0);
        top -= units as f64 * U;

        let ribbed = |side: Side| matches!(side, Side::BoltedEar | Side::Joiner);
        let (lo, hi) = limits(p, row, panel);
        let mut warn = |device, issue| warnings.push(Warning { row: Some(r), device, issue });
        let n = fitted.len();
        // Spread out, each device after the first starts its share of the spare width early: it widens the room
        // between a joint and the collar. The ends' shares widen the ears, moving their joints in from the rails, or
        // are bare plate.
        let spread = if row.align == Align::Spread { (hi - lo - total).max(0.0) / (n + 1) as f64 } else { 0.0 };
        let span = total + spread * n.saturating_sub(1) as f64;
        let start = match row.align {
            Align::Left => lo,
            Align::Right => hi - span,
            Align::Center | Align::Spread => (-span / 2.0).clamp(lo, (hi - span).max(lo)),
        };
        let mut edges = vec![start];
        // Each device's mount, with the device's index, and where its middle is across.
        let mut devices = vec![None; row.devices.len()];
        let mut modules = Vec::with_capacity(n);
        for (k, (i, device, f)) in fitted.into_iter().enumerate() {
            let (l, r) = margins(row, k, n, joint);
            let x0 = *edges.last().unwrap() + if k > 0 { spread } else { 0.0 };
            let m = f.module(height);
            if let Some(issue) = m.issue.clone() {
                warn(Some(i), issue);
            }
            let [left, right] = f.reach();
            let x = x0 + l + left;
            let at = m.shift + DVec3::new(x, middle, 0.0);
            devices[i] = Some(report(device, f.size, f.retention, f.front, Some(&m), at));
            modules.push((i, x, m));
            edges.push(x + right + r);
        }

        let (first, last) = (edges[0], *edges.last().unwrap());
        let gaps = if n == 0 { Vec::new() } else { [vec![first - lo], vec![spread; n - 1], vec![hi - last]].concat() };

        // A built-in ear extends the first or last plate to the edge of the panel.
        let (t, bed) = (p.build.plate, p.build.bed);
        // A piece keeps the range of fitted modules it owns. The original row indices can have gaps.
        struct Piece {
            kind: PartKind,
            range: Range<usize>,
            extent: (f64, f64),
            ribs: (bool, bool),
        }
        let plate = |a, b| Piece {
            kind: PartKind::Faceplate,
            range: a..b,
            extent: (
                if a == 0 && row.left == Side::Ear { -half } else { edges[a] },
                if b == n && row.right == Side::Ear { half } else { edges[b] },
            ),
            ribs: (a > 0 || ribbed(row.left), b < n || ribbed(row.right)),
        };
        let printed_size = |piece: &Piece| {
            let mine = &modules[piece.range.clone()];
            let posts = mine.iter().map(|(.., m)| m.posts).fold(0.0, f64::max);
            // Only the bed sees the embossing. Either edge of a collar can round past the panel on the outline grid.
            let (mut bottom, mut top) = (y0, y1);
            for (.., m) in mine {
                if let Some((lo, hi)) = poly::bounds(&m.outside) {
                    let relief = if m.lettering.is_some() { RELIEF } else { 0.0 };
                    bottom = bottom.min(lo[1] - relief);
                    top = top.max(hi[1]);
                }
            }
            let collar = if mine.is_empty() { 0.0 } else { p.build.collar_depth };
            let rib = if piece.ribs.0 || piece.ribs.1 { DEPTH } else { 0.0 };
            [piece.extent.1 - piece.extent.0, top - bottom, t + collar.max(rib).max(posts)]
        };
        let mut pieces = Vec::new();
        let mut seams = Vec::new();
        if modules.is_empty() {
            pieces.push(Piece { kind: PartKind::Faceplate, range: 0..0, extent: (-half, half), ribs: (false, false) });
        } else {
            if row.left == Side::BoltedEar {
                seams.push(first);
            }
            let mut a = 0;
            for (k, &edge) in edges.iter().enumerate().take(n).skip(1) {
                if p.build.split || !fits(printed_size(&plate(a, k + 1)), bed) {
                    pieces.push(plate(a, k));
                    seams.push(edge);
                    a = k;
                }
            }
            pieces.push(plate(a, n));
            if row.left == Side::BoltedEar {
                pieces.push(Piece {
                    kind: PartKind::LeftEar,
                    range: 0..0,
                    extent: (-half, first),
                    ribs: (false, true),
                });
            }
            if row.right == Side::BoltedEar {
                seams.push(last);
                pieces.push(Piece { kind: PartKind::RightEar, range: n..n, extent: (last, half), ribs: (true, false) });
            }
        }

        let (mut beside, mut x) = (vec![None; row.devices.len()], half + ASIDE);
        for (i, d) in aside {
            let size = d.profile.size;
            let at = DVec3::new(x + size.x / 2.0, middle - size.y / 2.0, 0.0);
            beside[i] = Some((DMat4::from_translation(at) * DMat4::from(d.to_device)).to_cols_array());
            x += size.x + ASIDE;
        }

        // A hole belongs to one device but can cut several pieces, including another device's catch.
        let mut cables = Vec::new();
        for (i, x, m) in &modules {
            let placed = devices[*i].as_mut().unwrap();
            let holes = p.holes.iter().filter(|h| h.model == row.devices[*i]);
            for (hole, h) in holes.enumerate() {
                let limit = ((rails - h.width) / 2.0).max(0.0);
                let x = (x + h.x).clamp(-limit, limit);
                let y = m.shift.y + h.y;
                let outline = poly::stadium([0.0, 0.0], h.width, h.height);
                placed.holes.push(CableHole { x, y: middle + y, outline: outline.clone(), span: [-limit, limit] });
                if outline.is_empty() {
                    continue;
                }
                let cut = |lo: f64, hi: f64| {
                    !poly::intersection(&outline, &poly::rect(lo - x, y0 - y, hi - x, y1 - y)).is_empty()
                };
                // The keeper extends half a wall past the room reserved for the clip.
                let keeper = joint + p.build.wall / 2.0;
                let near_joint = |p: &Piece| {
                    let (lo, hi) = p.extent;
                    (p.ribs.0 && cut(lo, lo + keeper)) || (p.ribs.1 && cut(hi - keeper, hi))
                };
                let conflict = if h.width > rails {
                    Some(CableConflict::Rails)
                } else if !pieces.iter().any(|p| cut(p.extent.0, p.extent.1)) {
                    Some(CableConflict::Miss)
                } else {
                    modules
                        .iter()
                        .find_map(|(_, center, m)| m.cable_conflict(&outline, [x - center, y]))
                        .or_else(|| pieces.iter().any(near_joint).then_some(CableConflict::Joint))
                };
                if let Some(conflict) = conflict {
                    warn(Some(*i), Issue::CableHole { hole, conflict });
                }
                cables.push((x, y, h.width / 2.0, outline));
            }
        }
        // An empty row stays one plate. Without devices we couldn't tell its pieces apart.
        let empty = modules.is_empty();
        let mut check = |part: PartKind, device: Option<usize>, size: [f64; 3], ears: [bool; 2], room: f64| {
            if !fits(size, bed) && !empty {
                warn(device, Issue::TooBig { part, size, bed, ears, room });
            }
        };
        // Every joint in the row has the same clip.
        let joint_clip = pieces.iter().any(|piece| piece.ribs.1).then(|| clip(p, (y0, y1)));
        if let Some((_, size)) = joint_clip {
            check(PartKind::Clip, None, size, [false; 2], 0.0);
        }
        let mut plates = Vec::with_capacity(pieces.len());
        let mut design = DefaultHasher::new();
        let mut count = 0;
        for piece in pieces {
            let size = printed_size(&piece);
            let Piece { kind, range, extent: (x0, x1), ribs: (rib_l, rib_r) } = piece;
            let mine = &modules[range.clone()];
            let alone = if let [(i, ..)] = mine { Some(*i) } else { None };
            let device = if mine.len() == n { alone } else { mine.first().map(|m| m.0) };
            let ears = [row.left == Side::Ear && x0 == -half, row.right == Side::Ear && x1 == half];
            // What we could take off the width by packing tighter or leaving less room for cables.
            let spare = match kind {
                PartKind::LeftEar => first - lo,
                PartKind::RightEar => hi - last,
                _ => {
                    let cables = mine.iter().map(|(i, ..)| p.room(&row.devices[*i]).map_or(0.0, |r| r[2] + r[3]));
                    let gaps = range.len().saturating_sub(usize::from(range.start == 0));
                    spread * gaps as f64 + cables.sum::<f64>()
                }
            };
            check(kind, alone, size, ears, spare);
            // Each joint's clip goes with the piece left of it.
            let clip = joint_clip.as_ref().filter(|_| rib_r).map(|(solid, _)| {
                let device = modules.get(range.end).map(|(i, ..)| *i);
                let solid = solid.clone();
                Part {
                    row: r,
                    kind: PartKind::Clip,
                    device,
                    bed: Bed::Back,
                    origin: [x1, middle, 0.0],
                    solid,
                    holes: None,
                }
            });
            // Anchor to the first device or the joint. A 1/1024 mm grid is exact in binary, so moving
            // the part elsewhere in the rack leaves the same local coordinates and cache key.
            let origin = mine.first().map_or(if rib_r { x1 } else { x0 }, |(_, x, _)| *x);
            let local = |x: f64| ((x - origin) * 1024.0).round() / 1024.0;
            let slots = [(-hole_x, row.left), (hole_x, row.right)].map(|(x, side)| (ear(side) && x > x0 && x < x1, x));
            let (reach0, reach1) = (x0 - TONGUE, x1 + TONGUE);
            // Webs meet the keeper at a joint. At a free edge they stop a millimeter short, clear of the rail.
            let rail = rails / 2.0 - p.fit.rail.max(0.0);
            let (lo, hi) = if mine.is_empty() { (-rail, rail) } else { (lo, hi) };
            let bare = (
                if rib_l { local(x0) + joint } else { local(lo.max(x0)) + 1.0 },
                if rib_r { local(x1) - joint } else { local(hi.min(x1)) - 1.0 },
            );
            let (x0, x1) = (local(x0), local(x1));
            // Square where pieces meet, so the seam is a clean line; rounded at the row's ends.
            let corner = |rib: bool| if rib { 0.0 } else { CORNER };
            let plate = poly::sided_rect(x0, y0, x1, y1, corner(rib_l), corner(rib_r));
            let mut add = vec![Solid::prism_z(vec![plate], -t, 0.0).labeled("panel")];
            let mut cut = Vec::new();
            let mut labels = Vec::new();
            let across = |shapes: &poly::Shapes, by: f64| -> poly::Shapes {
                shapes.iter().map(|shape| poly::translate(shape, by, 0.0)).collect()
            };
            let collars: Vec<poly::Shapes> = mine.iter().map(|(_, x, m)| across(&m.outside, local(*x))).collect();
            for (on, edge, right) in [(rib_l, x0, false), (rib_r, x1, true)] {
                if on {
                    let (a, c) = seam(p, (y0, y1), edge, right, &collars);
                    add.extend(a);
                    cut.extend(c);
                }
            }
            for (_, x) in slots.into_iter().filter(|(on, _)| *on) {
                cut.push(Solid::prism_z(ears::slots(local(x), units), -t - 1.0, 1.0).labeled("ear slots"));
            }
            let z_collar = p.build.z_collar();
            // Each gap gets a pair of webs. A separate ear is one gap from its rail to its joint.
            let mut left = End::Bare(bare.0);
            for ((i, x, m), collar) in mine.iter().zip(&collars) {
                let by = local(*x);
                if let Some(label) = &m.lettering {
                    labels.push((*i, by, label));
                }
                let [lo, hi] = m.inside.map(|i| i + by);
                add.extend(webs([left, End::Collar(collar, lo)], (y0, y1), &p.build));
                left = End::Collar(collar, hi);
                let ring = Solid::prism_z(collar.concat(), z_collar, -t).labeled("collar");
                add.extend([Solid::difference(ring, vec![m.hollow.clone().across(by)]), m.holds.clone().across(by)]);
                cut.push(m.nest.clone().across(by));
            }
            if !empty {
                add.extend(webs([left, End::Bare(bare.1)], (y0, y1), &p.build));
            }
            // Holes go straight through all of the piece, collar, ribs, posts and a tongue reaching past its edge too.
            let reached = cables.iter().filter(|(x, _, w, _)| x + w > reach0 && x - w < reach1);
            let holes: Vec<_> = reached.flat_map(|(x, y, _, c)| poly::translate(c, local(*x), *y)).collect();
            let through = z_collar.min(-size[2]) - 1.0;
            let holes = (!holes.is_empty()).then(|| Solid::prism_z(holes, through, 1.0).labeled("cable holes"));
            let solid = Solid::difference(Solid::union(add), cut);
            // Only the faceplate stock belongs to the set. Detachable ears and late cable cuts can change separately.
            if kind == PartKind::Faceplate {
                solid.hash_geometry(&mut design);
                count += 1;
            }
            let part = Part { row: r, kind, device, bed: Bed::Front, origin: [origin, middle, 0.0], solid, holes };
            plates.push((part, clip, labels));
        }
        // Faceplates run from left to right, followed by any detachable ears.
        for (index, (mut part, clip, labels)) in plates.into_iter().enumerate() {
            if !labels.is_empty() {
                let panel_code = PanelCode::new(design.finish(), index + 1, count);
                let mut add = vec![part.solid];
                for (i, by, label) in labels {
                    add.push(label.square.clone().across(by));
                    if let Some(([x, y, z], room)) = label.panel_at {
                        let mark = devices[i].as_mut().and_then(|d| d.mark.as_mut()).expect("a marked collar");
                        mark.panel = Some(panel_code.clone());
                        add.push(panel_code.stamp([x + by, y, z], room));
                    }
                }
                part.solid = Solid::union(add);
            }
            parts.push(part);
            parts.extend(clip);
        }
        rows.push(RowReport { devices, aside: beside, width: total, room: hi - lo, gaps, seams, units, bracket: None });
        for (i, x, m) in modules {
            let (kind, device) = (PartKind::Cage, Some(i));
            let room = p.room(&row.devices[i]).map_or(0.0, |r| r.iter().sum());
            check(kind, device, m.print, [false; 2], room);
            parts.push(Part {
                row: r,
                kind,
                device,
                bed: Bed::Back,
                origin: [x, middle, 0.0],
                solid: m.cage.clone(),
                holes: None,
            });
        }
    }
    crate::mount::compare(&mut rows, &mut warnings);
    Assembly { settings, source, parts, warnings, rows, panel }
}

/// One end of a web: the side of a collar facing it, with where that collar's inside lies, or on bare plate.
enum End<'a> {
    Collar(&'a poly::Shapes, f64),
    Bare(f64),
}

/// A pair of webs on the back of the plate, WEB_IN from the top and bottom. At a collar they sink into its wall
/// and meet it in fillets. If a collar falls short, both webs move in together to keep the fillets on the wall.
fn webs([left, right]: [End<'_>; 2], (y0, y1): (f64, f64), build: &Build) -> Option<Solid> {
    // On a side that leans, the fillet on its sharper side runs on further along it: up to three rounds, at 45 degrees.
    let fillets = 3.0 * ROUND;
    let middle = (y0 + y1) / 2.0;
    let mut from = (y1 - y0) / 2.0 - WEB_IN;
    // Per end: where the web's bare stretch ends and where it runs to; at a collar, the strip of its wall the web's
    // fillets end in, from SINK to at most a millimeter in from its outside, and what's further in.
    let mut collars = Vec::new();
    let mut side = |end, on_left: bool| {
        Some(match end {
            End::Bare(x) => (x, x),
            End::Collar(collar, inside) => {
                let (lo, hi) = poly::bounds(collar)?;
                let (face, mid) = (if on_left { hi[0] } else { lo[0] }, (lo[0] + hi[0]) / 2.0);
                // Only the half facing the web has to reach it.
                let half = poly::intersection(collar, &poly::rect(face.min(mid), lo[1], face.max(mid), hi[1]));
                let (lo, hi) = poly::bounds(&half)?;
                from = from.min((middle - lo[1]).min(hi[1] - middle) - fillets - WEB / 2.0);
                let deep = poly::offset(collar, -((face - inside).abs() / 2.0).min(1.0));
                let wall = poly::difference(&poly::offset(collar, -SINK), &deep);
                collars.push((wall, deep));
                (face, mid)
            }
        })
    };
    let (f0, l) = side(left, true)?;
    let (f1, r) = side(right, false)?;
    // Room for its fillets and a millimeter bare between them, and two between the webs.
    let gap = from - WEB / 2.0;
    if f1 - f0 < 2.0 * ROUND + 1.0 || gap < 1.0 {
        return None;
    }
    let (name, depth) = if collars.is_empty() { ("ear web", DEPTH) } else { ("collar web", build.collar_depth) };
    let t = build.plate;
    let (z0, z1) = (-t - WEB_HEIGHT.min(depth), -t + (t / 2.0).min(1.0));
    let pair = [middle - from, middle + from].map(|y| {
        let (a, b) = (y - WEB / 2.0, y + WEB / 2.0);
        let strip = poly::rect(l, a, r, b);
        if collars.is_empty() {
            return Solid::prism_z(strip.concat(), z0, z1);
        }
        let clip = poly::rect(l, a - fillets, r, b + fillets);
        let walls = collars.iter().map(|(wall, _)| poly::intersection(wall, &clip));
        let web = walls.fold(strip.clone(), |web, wall| poly::union(&web, &wall));
        let web = collars.iter().fold(web, |web, (_, deep)| poly::difference(&web, deep));
        // What it takes of a collar's wall away from it, round a bump in the collar's side, isn't the web.
        let web = poly::intersection(&poly::closed(&web, ROUND), &clip).into_iter();
        let web = web.filter(|shape| !poly::intersection(shape, &strip).is_empty());
        Solid::prism_z(web.flatten().collect(), z0, z1)
    });
    Some(Solid::union(pair.into()).labeled(name))
}

#[cfg(test)]
#[path = "rack_test.rs"]
mod tests;
