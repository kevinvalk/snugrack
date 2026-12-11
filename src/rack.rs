//! The rack: rows from the top down, each a faceplate with its devices side by side, and a cage
//! per device. Split, each device module and each ear prints as its own piece, bolted together on
//! the back.

use std::collections::HashMap;
use std::rc::Rc;

use glam::{DMat4, DVec3};
use serde::Serialize;
use tsify::Tsify;

use crate::Device;
use crate::csg::Solid;
use crate::mount::{DeviceFit, EPS, Module, ROUND};
use crate::poly;
use crate::project::{Align, Panel, Project, RackWidth, Row, Side, U};

/// Between neighboring rows' panels, half at each edge, so stacked rows don't bind.
const PANEL_GAP: f64 = 0.8;
/// How much the faceplate's corners are rounded at the row's ends.
const CORNER: f64 = 1.5;
/// How close anything behind the panel comes to a rail.
const RAIL_GAP: f64 = 2.0;
/// EIA-310 holes we use, from the bottom of each unit (the middle one at 22.225 is optional).
const EAR_HOLES: [f64; 2] = [6.35, 38.1];
/// The ears' holes are slots EAR_HOLE wide, for an M6 screw, with their round ends' centers EAR_SLOT apart, so the
/// panel can shift sideways to meet rails a little off their nominal spacing.
const EAR_HOLE: f64 = 6.6;
const EAR_SLOT: f64 = 3.0;
/// Neighboring pieces bolt together with M3 screws, 8 to 12 mm long, and M3 nuts, square or hex.
/// The screws go in from the right-hand piece, through a rib with room for a hex key behind it. On
/// the left-hand piece the rib is a solid block that runs on into the device's collar, with a trap
/// for each nut: a slot down from the block's back end, which the nut drops into and a thin hex key
/// pushes down until it sits on the screw's axis, where it can't turn. Three screws: one in the
/// middle close to the plate, to pull the seam shut, and two high and low at the back end, where
/// they best keep the row straight. A tongue along the seam keeps the faces flush and the crack
/// closed.
const RIB: f64 = 4.0;
const RIB_DEPTH: f64 = 40.0;
/// A wedge where a rib meets the plate, on its inside: that corner is where it would crack. It
/// reaches GUSSET across the plate and RISE up the rib, 60 degrees, which takes the rib's bending to
/// where the back screws' lever is shorter. The middle screw goes through it, in a hole wide enough
/// for a flanged button head (ISO 7380-2, 6.9 mm) and the key, with its mouth chamfered.
const GUSSET: f64 = 10.0;
const RISE: f64 = GUSSET * 1.732_050_807_568_877_2; // √3
const CLEAR: f64 = 8.0;
const CHAMFER: f64 = 1.0;
/// Where the screws go, in holes BOLT wide: the middle one this far behind the plate, the two at
/// the back end this far in front of it and in from the panel's top and bottom edges.
const SCREW_FROM_PLATE: f64 = 6.0;
const SCREW_FROM_BACK: f64 = 6.0;
const SCREW_FROM_EDGE: f64 = 9.0;
const BOLT: f64 = 3.4;
/// The seam's tongue: how far it reaches past the joint face, and the gap its groove leaves.
const TONGUE: f64 = 1.5;
const TONGUE_GAP: f64 = 0.2;
/// The longest screw's length under its head. The nuts: across their flats, a hex nut's across its
/// corners, the thicker one's thickness, and the gap their trap leaves them all around.
const SCREW: f64 = 12.0;
const NUT: f64 = 5.5;
const NUT_CORNERS: f64 = 6.35;
const NUT_T: f64 = 2.4;
const NUT_GAP: f64 = 0.2;
/// The nut's trap stands this far in from the joint face, which the nut pulls against: thin enough
/// that the shortest screw's tip gets through a hex nut, and three lines thick.
const NUT_WALL: f64 = 1.2;
/// A screw's hole runs this far past its tip, for a screw a little long.
const HOLE_PAST: f64 = 0.4;
/// From the joint face to the collar's inside, where the cage slides: past the longest screw's hole,
/// 0.8 mm of wall.
const BLOCK: f64 = SCREW - RIB + HOLE_PAST + 0.8;
/// Room either side of a collar in a row printed whole, and at the end of a plain row.
const MARGIN: f64 = 8.0;
/// How far from the rack, and from each other, devices left out of their row show.
const ASIDE: f64 = 20.0;
/// Room between a collar and the rib a screw goes in through: an M3x12 with its head is 15 mm
/// long, and a standard 2.5 mm L-key's short leg about 18 (ISO 2936).
const SCREW_ROOM: f64 = 20.0;
/// How much taller than its units a device with its own ears may be: models have feet, and makers round.
const UNIT_SLACK: f64 = 1.0;
/// The webs that bridge from a collar to what's beside it: how thick, how high off the plate, and how far their
/// middles are in from the row's top and bottom.
const WEB: f64 = 3.0;
const WEB_HEIGHT: f64 = 5.0;
const WEB_IN: f64 = 10.0;
/// A web's fillets end this far into a collar's wall, crossing its face rather than running on along it.
const SINK: f64 = 0.1;

#[derive(Debug, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct Assembly {
    pub parts: Vec<Part>,
    pub warnings: Vec<Warning>,
    pub rows: Vec<RowReport>,
    pub panel: Panel,
}

#[derive(Debug, Serialize, Tsify)]
pub struct Part {
    pub row: usize,
    pub kind: PartKind,
    /// The device a cage or a split faceplate piece belongs to, by its index in the row.
    pub device: Option<usize>,
    /// Which face goes on the printer's bed.
    pub bed: Face,
    /// Where in the rack its own frame starts, across and up. It's built in that frame, so a part is the same
    /// wherever it sits, and what's built of it once does for all.
    pub origin: [f64; 2],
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
pub enum Face {
    Front,
    Back,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum PartKind {
    Faceplate,
    LeftEar,
    RightEar,
    Cage,
}

#[derive(Clone, Debug, Serialize, PartialEq, Tsify)]
pub struct Warning {
    pub row: usize,
    pub device: Option<usize>,
    pub issue: Issue,
}

/// Things the user should know about the design, with the numbers to explain them.
#[derive(Clone, Debug, Serialize, PartialEq, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Issue {
    MissingModel {
        id: String,
    },
    /// The device with its cage is taller than its row, so it's left out.
    TooTall {
        height: f64,
        row: f64,
    },
    /// The device, with the room around its collar, is wider than what's left of its row between the ears and the
    /// rails, or with its own ears, wider than the panel, so it's left out.
    TooWide {
        width: f64,
        room: f64,
    },
    /// The device has no outline to fit, as a model scaled to nothing hasn't, so it's left out.
    NoOutline,
    /// There's no room for the latch, so it's left out and the cage only slides into its collar:
    /// what it needs and what there is across, up and deep, for nubs as shallow as still latch. Across, the device's
    /// top and underside must run flat for long enough for two tongues each, which bend without cracking, and the top
    /// for the tab between them; up, the row must
    /// hold the cage, the pads over its tongues and the collar; deep, the tongues must end in
    /// front of the cage's back.
    Unlatched {
        need: [f64; 3],
        room: [f64; 3],
    },
}

#[derive(Debug, Serialize, Tsify)]
pub struct RowReport {
    /// By index in the row; none where the device is left out.
    pub devices: Vec<Option<DeviceReport>>,
    /// Where each device left out of it shows instead, by index in the row, source model to rack frame: beside the
    /// rack, at its row, its front at the panel's, so that it can be set right.
    pub aside: Vec<Option<[f64; 16]>>,
    /// The width its devices take, room for collars and joints included, and the width it has
    /// between the ears or the rails; with a device with its own ears, its width and the panel's.
    pub width: f64,
    pub room: f64,
    /// What's left of the room, from left to right: before the first device, between each two, and
    /// after the last. Empty for an empty row, and one with a device with its own ears.
    pub gaps: Vec<f64>,
    /// The units it takes.
    pub units: u32,
}

#[derive(Clone, Debug, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct DeviceReport {
    /// Source model to rack frame, column-major 4x4.
    pub matrix: [f64; 16],
    /// Where in the rack the device's own frame starts, which its holes are in: the middle of its bottom front edge.
    pub origin: [f64; 3],
    /// Width, height and depth.
    pub size: [f64; 3],
    /// How far the front opening is inset from the device's outline, sideways and vertically.
    pub retention: [f64; 2],
    pub front: Front,
    /// How far its cage's latch nubs reach into its tongues: through them, where there's room. None where it isn't
    /// latched, or has no cage.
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
    /// Pillars on the back of a blank faceplate (see [`crate::project::Blank`]).
    Blank,
}

/// What an end of a row keeps clear of its rail, behind the panel: a bolted-on ear's rib, or a gap.
fn inset(side: Side) -> f64 {
    match side {
        Side::BoltedEar => RIB,
        Side::Ear => RAIL_GAP,
        Side::Joiner | Side::Plain => 0.0,
    }
}

/// A faceplate and a cage to try the latch with, made with the project's settings: for the smallest box that
/// latches, 20 mm tall, on a plain panel of its own, which ends just past its collar. A rack takes hours to print;
/// these, a fraction of that.
pub fn latch_test(p: &Project) -> Assembly {
    let one = Row { left: Side::Plain, right: Side::Plain, devices: vec!["latch test".into()], ..Row::default() };
    let p = Project {
        rack: RackWidth::Fit,
        rows: vec![one],
        holes: vec![],
        blanks: vec![],
        overrides: vec![],
        ..p.clone()
    };
    let mut p = Project { build: crate::project::Build { split: false, ..p.build }, ..p };
    // What its latch lacks across, up and deep, nubs right through its tongues, we add and try again: across and deep
    // a whole millimeter at a time, so a setting changed a hair changes the box by none, or by a millimeter; up, a
    // unit of panel.
    let mut size = [40.0, 20.0, 30.0];
    loop {
        let device = Device::boxed(size);
        let height = p.rows[0].units as f64 * U - PANEL_GAP;
        let (need, room) = device.fit(&p, None).map_or(([0.0; 3], [0.0; 3]), |f| f.latch_room(p.build.wall, height));
        let [across, up, deep] = [0, 1, 2].map(|i| (need[i] - room[i]).max(0.0).ceil());
        if [across, up, deep] == [0.0; 3] {
            let mut a = generate(&p, &HashMap::from([("latch test".to_string(), device)]));
            a.parts.retain(|part| matches!(part.kind, PartKind::Faceplate | PartKind::Cage));
            return a;
        }
        (size[0], size[2]) = (size[0] + across, size[2] + deep);
        if up > 0.0 {
            p.rows[0].units += 1;
        }
    }
}

pub fn generate(p: &Project, models: &HashMap<String, Device>) -> Assembly {
    let layout = |rack| layout(p, models, rack);
    if p.rack != RackWidth::Fit {
        return layout(p.rack);
    }
    // Devices with their own ears fit only the racks they're made for: the smallest standard one
    // that holds the rest too.
    if p.rows.iter().any(|r| r.racked) {
        let ten = layout(RackWidth::Inch10);
        let wide = ten.warnings.iter().any(|w| matches!(w.issue, Issue::TooWide { .. }));
        return if wide { layout(RackWidth::Inch19) } else { ten };
    }
    // What each row needs, laid out in a rack too wide to matter, with its ends' room each side; the
    // ears' holes and edges sit as on a 19" rack.
    let inch19 = RackWidth::Inch19.dimensions();
    let opening = |rail_opening: f64| RackWidth::Custom {
        panel_width: rail_opening + inch19.width - inch19.rail_opening,
        hole_spacing: rail_opening + inch19.hole_spacing - inch19.rail_opening,
        rail_opening,
    };
    let roomy = layout(opening(1e5));
    if roomy.rows.iter().all(|r| r.width == 0.0) {
        return layout(RackWidth::Inch10);
    }
    let need = roomy.rows.iter().zip(&p.rows).map(|(r, row)| r.width + inset(row.left) + inset(row.right));
    layout(opening(need.fold(0.0, f64::max) + 0.01))
}

/// The design in a rack this wide, from the models by id.
fn layout(p: &Project, models: &HashMap<String, Device>, rack: RackWidth) -> Assembly {
    let panel = rack.dimensions();
    let (half, hole_x, rails) = (panel.width / 2.0, panel.hole_spacing / 2.0, panel.rail_opening);
    let (mut parts, mut warnings, mut rows) = (Vec::new(), Vec::new(), Vec::new());
    let mut top = 0.0;
    let room = |id: &String| p.blanks.iter().find(|b| &b.model == id).map(|b| b.room);
    for (r, row) in p.rows.iter().enumerate() {
        let mut warn = |device, issue| warnings.push(Warning { row: r, device, issue });
        let report = |device: &Device, size: DVec3, retention, front, latch, shift: DVec3| DeviceReport {
            matrix: (DMat4::from_translation(shift) * DMat4::from(device.to_device)).to_cols_array(),
            origin: shift.to_array(),
            size: size.to_array(),
            retention,
            front,
            latch,
        };
        // A device with its own ears takes as many whole units as it's tall: centered, on its units'
        // bottom, with its front at the panel's. Nothing is printed for it.
        if row.racked {
            let device = row.devices.first().map(|id| (id, models.get(id)));
            let size = device.and_then(|(_, d)| d).map_or(DVec3::ZERO, |d| d.profile.size);
            let units = ((size.y - UNIT_SLACK) / U).ceil().max(1.0) as u32;
            top -= units as f64 * U;
            let mut devices = vec![None; row.devices.len()];
            match device {
                Some((id, None)) => warn(Some(0), Issue::MissingModel { id: id.clone() }),
                Some(_) if size.x > panel.width => warn(Some(0), Issue::TooWide { width: size.x, room: panel.width }),
                Some((_, Some(d))) => {
                    devices[0] = Some(report(d, size, [0.0; 2], Front::Flush, None, DVec3::new(0.0, top, 0.0)))
                }
                None => {}
            }
            let aside = vec![None; row.devices.len()];
            rows.push(RowReport { devices, aside, width: size.x, room: panel.width, gaps: Vec::new(), units });
            continue;
        }
        // The row's parts are built in frames of their own, up from the middle of its panel, which is this tall
        // wherever it is.
        let units = row.units.max(1);
        let height = units as f64 * U - PANEL_GAP;
        let middle = top - units as f64 * U / 2.0;
        let (y0, y1) = (-height / 2.0, height / 2.0);
        top -= units as f64 * U;

        // Lay the devices out side by side, each with its room either side of its collar.
        // A device we have no model for, nothing to fit, or a cage that doesn't fit the row, is left
        // out.
        let mut aside = Vec::new();
        let placed: Vec<_> = row
            .devices
            .iter()
            .enumerate()
            .filter_map(|(i, id)| match models.get(id).map(|d| (d, d.fit(&p.own(id), room(id)))) {
                None => {
                    warn(Some(i), Issue::MissingModel { id: id.clone() });
                    None
                }
                Some((_, None)) => {
                    warn(Some(i), Issue::NoOutline);
                    None
                }
                Some((d, Some(f))) => {
                    if f.height() > height {
                        warn(Some(i), Issue::TooTall { height: f.height(), row: height });
                        aside.push((i, d));
                        return None;
                    }
                    Some((i, d, f))
                }
            })
            .collect();
        let ear = |side: Side| matches!(side, Side::Ear | Side::BoltedEar);
        let ribbed = |side: Side| matches!(side, Side::BoltedEar | Side::Joiner);
        // Which ends of the k-th of n pieces have a joint: each between split pieces, and the row's
        // ends that bolt on.
        let rib_l = |k: usize| (p.build.split && k > 0) || (k == 0 && ribbed(row.left));
        let rib_r = |k: usize, n: usize| (p.build.split && k + 1 < n) || (k + 1 == n && ribbed(row.right));
        // Where devices may go: up to 2 mm short of the ear's slots on an ear's side, to the panel's
        // edge otherwise, and with everything behind the panel between the rails, a bolted-on ear's
        // rib included.
        let reach = |side: Side| {
            let panel = if ear(side) { hole_x - EAR_HOLE / 2.0 - EAR_SLOT / 2.0 - 2.0 } else { half };
            panel.min(rails / 2.0 - inset(side))
        };
        let (lo, hi) = (-reach(row.left), reach(row.right));
        // Each device's room left and right of its collar. A screw goes in through a piece's left
        // rib, so that side needs room for it and a hex key; the nuts sit in a block on its right,
        // which the collar's own wall is part of.
        let nut = (BLOCK - p.build.wall).max(0.0);
        let rooms = |n: usize| -> Vec<(f64, f64)> {
            (0..n)
                .map(|k| {
                    // Next to a bolted-on left ear the screws come from the ear's side, so only a
                    // nut needs room here.
                    let screwed = rib_l(k) && !(k == 0 && row.left == Side::BoltedEar);
                    // An ear that's part of the piece needs no room at all: the collar may come right
                    // up to the rail.
                    let end = |side: Side, last: bool| if last && side == Side::Ear { 0.0 } else { MARGIN };
                    let left = if screwed {
                        SCREW_ROOM + RIB
                    } else if rib_l(k) {
                        nut
                    } else {
                        end(row.left, k == 0)
                    };
                    (left, if rib_r(k, n) { nut } else { end(row.right, k + 1 == n) })
                })
                .collect()
        };
        let width = |fitted: &[(usize, &Device, Rc<DeviceFit>)]| -> f64 {
            fitted.iter().zip(rooms(fitted.len())).map(|((_, _, f), (l, r))| l + 2.0 * f.half_width() + r).sum()
        };
        // Devices go in in order, as long as they fit. A device's width counts the room for its
        // collar's screws and nuts, not just its cage.
        let mut fitted = Vec::new();
        for device in placed {
            let (i, before) = (device.0, width(&fitted));
            fitted.push(device);
            let after = width(&fitted);
            if after > hi - lo {
                aside.extend(fitted.pop().map(|(i, d, _)| (i, d)));
                warn(Some(i), Issue::TooWide { width: after - before, room: (hi - lo - before).max(0.0) });
            }
        }
        let (n, total) = (fitted.len(), width(&fitted));
        // Spread out, each device after the first starts its share of the spare width early: it
        // widens the room between a joint's rib and the collar, where the screws and the key go.
        // The ends' shares widen the ears, moving their joints in from the rails, or are bare plate.
        let spread = if row.align == Align::Spread { (hi - lo - total).max(0.0) / (n + 1) as f64 } else { 0.0 };
        let span = total + spread * n.saturating_sub(1) as f64;
        let start = match row.align {
            Align::Left => lo,
            Align::Right => hi - span,
            Align::Center | Align::Spread => (-span / 2.0).clamp(lo, (hi - span).max(lo)),
        };
        let mut edges = vec![start];
        // Each device's mount, with the device's index, and where its middle is across.
        let mut modules: Vec<(usize, f64, Module)> = Vec::new();
        for (k, ((i, _, f), (l, r))) in fitted.iter().zip(rooms(n)).enumerate() {
            let x0 = *edges.last().unwrap() + if k > 0 { spread } else { 0.0 };
            let m = f.module(height);
            if let Some(issue) = m.issue.clone() {
                warn(Some(*i), issue);
            }
            modules.push((*i, x0 + l + f.half_width(), m));
            edges.push(x0 + l + 2.0 * f.half_width() + r);
        }

        let (first, last) = (edges[0], *edges.last().unwrap());
        let gaps = if n == 0 { Vec::new() } else { [vec![first - lo], vec![spread; n - 1], vec![hi - last]].concat() };

        // Faceplate pieces: (kind, device, x0, x1, rib left, rib right). An ear that's part of the
        // row takes the end piece to the panel's edge; one that's bolted on is a piece of its own.
        let mut pieces = Vec::new();
        if modules.is_empty() {
            pieces.push((PartKind::Faceplate, None, -half, half, false, false));
        } else {
            let to_edge = |side: Side, x: f64, edge: f64| if side == Side::Ear { edge } else { x };
            if p.build.split {
                for (k, ((i, ..), e)) in modules.iter().zip(edges.windows(2)).enumerate() {
                    let x0 = if k == 0 { to_edge(row.left, e[0], -half) } else { e[0] };
                    let x1 = if k + 1 == n { to_edge(row.right, e[1], half) } else { e[1] };
                    pieces.push((PartKind::Faceplate, Some(*i), x0, x1, rib_l(k), rib_r(k, n)));
                }
            } else {
                let (x0, x1) = (to_edge(row.left, first, -half), to_edge(row.right, last, half));
                pieces.push((PartKind::Faceplate, None, x0, x1, rib_l(0), rib_r(n - 1, n)));
            }
            if row.left == Side::BoltedEar {
                pieces.push((PartKind::LeftEar, None, -half, first, false, true));
            }
            if row.right == Side::BoltedEar {
                pieces.push((PartKind::RightEar, None, last, half, true, false));
            }
        }

        let mut devices = vec![None; row.devices.len()];
        for ((i, device, f), (_, x, m)) in fitted.iter().zip(&modules) {
            let at = m.shift + DVec3::new(*x, middle, 0.0);
            devices[*i] = Some(report(device, f.size, f.retention, f.front, m.latch, at));
        }
        let (mut beside, mut x) = (vec![None; row.devices.len()], half + ASIDE);
        aside.sort_by_key(|(i, _)| *i);
        for (i, d) in aside {
            let size = d.profile.size;
            let at = DVec3::new(x + size.x / 2.0, middle - size.y / 2.0, 0.0);
            beside[i] = Some((DMat4::from_translation(at) * DMat4::from(d.to_device)).to_cols_array());
            x += size.x + ASIDE;
        }
        rows.push(RowReport { devices, aside: beside, width: total, room: hi - lo, gaps, units });

        // Each device's cable holes, where it sits: across in the rack, up in the row, and how big round.
        let cables: Vec<(f64, f64, f64)> = modules
            .iter()
            .flat_map(|(i, x, m)| {
                let its = p.holes.iter().filter(|h| h.model == row.devices[*i] && h.diameter > 0.0);
                its.map(move |h| (x + h.x, m.shift.y + h.y, h.diameter / 2.0))
            })
            .collect();
        let t = p.build.plate;
        for (kind, device, x0, x1, rib_l, rib_r) in pieces {
            let mine: Vec<&(usize, f64, Module)> =
                modules.iter().filter(|(i, x, _)| device.is_none_or(|d| d == *i) && *x > x0 && *x < x1).collect();
            // The piece's own frame starts at its first device's middle, which that device's mount is built about,
            // or without one at its joint. What's in it is placed to 1/1024 mm, a step a float holds exactly,
            // so that the same piece elsewhere in the rack comes out the same to the last digit.
            let origin = mine.first().map_or(if rib_r { x1 } else { x0 }, |(_, x, _)| *x);
            let local = |x: f64| ((x - origin) * 1024.0).round() / 1024.0;
            // Nuts sit in device pieces: on the right, and on the left next to a bolted-on ear, whose screws come from
            // the ear's side. There the block runs on into the collar next to it, up to its inside.
            let device_piece = kind == PartKind::Faceplate;
            let nut_l = device_piece && row.left == Side::BoltedEar && x0 == first;
            let slots = [(-hole_x, row.left), (hole_x, row.right)].map(|(x, side)| (ear(side) && x > x0 && x < x1, x));
            let (reach0, reach1) = (x0 - TONGUE, x1 + TONGUE);
            // How far out bare plate beside the end collars may take a web: as far as a device may go, a millimeter
            // short of the piece's edge.
            let bare = (local(lo.max(x0)) + 1.0, local(hi.min(x1)) - 1.0);
            let (x0, x1) = (local(x0), local(x1));
            // Square where pieces meet, so the seam is a clean line; rounded at the row's ends.
            let corner = |rib: bool| if rib { 0.0 } else { CORNER };
            let plate = poly::sided_rect(x0, y0, x1, y1, corner(rib_l), corner(rib_r));
            let mut add = vec![Solid::prism_z(vec![plate], -t, 0.0).labeled("panel")];
            let mut cut = Vec::new();
            let blocks = [
                mine.first().filter(|_| nut_l).map(|(_, x, m)| m.inside[0] + local(*x)),
                mine.last().filter(|_| device_piece).map(|(_, x, m)| m.inside[1] + local(*x)),
            ];
            // Each collar's outline, with the blocks that run into it.
            let across = |shapes: &poly::Shapes, by: f64| -> poly::Shapes {
                shapes.iter().map(|shape| poly::translate(&vec![shape.clone()], by, 0.0)).collect()
            };
            let mut collars: Vec<poly::Shapes> = mine.iter().map(|(_, x, m)| across(&m.outside, local(*x))).collect();
            for ((on, edge, right), block) in [(rib_l, x0, false), (rib_r, x1, true)].into_iter().zip(blocks) {
                if on {
                    let (a, c, block) = joint(p, (y0, y1), edge, right, block);
                    add.extend(a);
                    cut.extend(c);
                    let collar = if right { collars.last_mut() } else { collars.first_mut() };
                    if let (Some(block), Some(collar)) = (block, collar) {
                        *collar = shouldered(collar, &block, right);
                    }
                }
            }
            for (_, x) in slots.into_iter().filter(|(on, _)| *on) {
                let (x, unit_bottom) = (local(x), y0 - PANEL_GAP / 2.0);
                let ys = (0..units).flat_map(|u| EAR_HOLES.map(|h| unit_bottom + u as f64 * U + h));
                let slots = ys.map(|y| poly::stadium(x - EAR_SLOT / 2.0, x + EAR_SLOT / 2.0, y, EAR_HOLE / 2.0));
                cut.push(Solid::prism_z(slots.collect(), -t - 1.0, 1.0).labeled("ear slots"));
            }
            let z_collar = -t - p.build.collar_depth;
            // Webs from each collar's sides to what's beside them: the rib a joint's screws go in through, the next
            // collar, or bare plate. A block that runs into the collar is already one with it.
            let insides: Vec<[f64; 2]> = mine.iter().map(|(_, x, m)| m.inside.map(|i| i + local(*x))).collect();
            let mut spans = Vec::new();
            if let (Some(first), Some(last)) = (insides.first(), insides.last()) {
                let n = insides.len();
                if !rib_l {
                    spans.push([End::Bare(bare.0), End::Collar(0, first[0])]);
                } else if !nut_l {
                    spans.push([End::Rib(x0 + RIB - 1.0), End::Collar(0, first[0])]);
                }
                let between = |k: usize| [End::Collar(k - 1, insides[k - 1][1]), End::Collar(k, insides[k][0])];
                spans.extend((1..n).map(between));
                if !rib_r {
                    spans.push([End::Collar(n - 1, last[1]), End::Bare(bare.1)]);
                }
            }
            let depth = p.build.collar_depth;
            for ends in spans {
                let webs = webs(&collars, ends, (y0, y1), t, depth);
                add.push(Solid::union(webs).labeled("collar web"));
            }
            for ((_, x, m), collar) in mine.into_iter().zip(collars) {
                let by = local(*x);
                let ring = Solid::prism_z(collar.concat(), z_collar, -t).labeled("collar");
                add.extend([Solid::difference(ring, vec![m.hollow.clone().across(by)]), m.holds.clone().across(by)]);
                cut.push(m.nest.clone().across(by));
            }
            // Holes go straight through all of the piece, collar, ribs and a tongue reaching past its edge too.
            let reached = cables.iter().filter(|(x, _, r)| x + r > reach0 && x - r < reach1);
            let holes: Vec<_> =
                reached.map(|&(x, y, r)| poly::arc([local(x), y], r, 0.0, 360.0)[1..].to_vec()).collect();
            let deep = -t - p.build.collar_depth.max(RIB_DEPTH) - 1.0;
            let holes = (!holes.is_empty()).then(|| Solid::prism_z(holes, deep, 1.0).labeled("cable holes"));
            let solid = Solid::difference(Solid::union(add), cut);
            parts.push(Part { row: r, kind, device, bed: Face::Front, origin: [origin, middle], solid, holes });
        }
        for (i, x, m) in modules {
            let (kind, device) = (PartKind::Cage, Some(i));
            parts.push(Part { row: r, kind, device, bed: Face::Back, origin: [x, middle], solid: m.cage, holes: None });
        }
    }
    Assembly { parts, warnings, rows, panel }
}

/// A collar's outline with a shoulder where a joint's `block` runs into it, from the piece's `right` edge or its
/// left: the block's end by the collar, SHOULDER taller either side, which the collar meets in fillets. They're one
/// outline, so the kernel needn't join a fillet to what it rounds, along faces a hair apart; and no face of the
/// shoulder lies on one of the block inside it.
fn shouldered(collar: &poly::Shapes, block: &poly::Contour, right: bool) -> poly::Shapes {
    const SHOULDER: f64 = 0.1;
    let (Some((lo, hi)), Some((blo, bhi))) = (poly::bounds(collar), poly::bounds(&vec![vec![block.clone()]])) else {
        return collar.clone();
    };
    // From three fillets short of the collar to the block's end inside it.
    let (x0, x1) = if right { (blo[0], hi[0] + 3.0 * ROUND) } else { (lo[0] - 3.0 * ROUND, bhi[0]) };
    let shoulder = poly::rounded_rect(x0, blo[1] - SHOULDER, x1, bhi[1] + SHOULDER, ROUND);
    poly::tidy(&poly::closed(&poly::union(collar, &vec![vec![shoulder]]), ROUND))
}

/// One end of a web: the side of a collar facing it, with where that collar's inside lies; a millimeter into the rib a
/// joint's screws go in through; or on bare plate.
enum End {
    Collar(usize, f64),
    Rib(f64),
    Bare(f64),
}

/// Webs across a gap beside a collar, between its `ends`, in a row from y0 to y1: WEB thick, WEB_HEIGHT off the plate,
/// or less on a shallower collar, their middles WEB_IN in from the row's top and bottom, so they sit the same on every
/// device, either side of the middle screw. Where a collar doesn't reach that far with room for a web's fillets, both
/// move in together; and they stay clear of each other and, where a rib's screws go in, of the key's way to the middle
/// one, or there are none. They take a collar's bending, as the cage pushes and pulls, on to what's beside it. Each
/// reaches into the plate and each collar's wall, one with all of them, and meets a collar's side in fillets, however
/// that side runs: straight, or round a curve.
fn webs(collars: &[poly::Shapes], ends: [End; 2], (y0, y1): (f64, f64), t: f64, depth: f64) -> Vec<Solid> {
    // On a side that leans, the fillet on its sharper side runs on further along it: up to three rounds, at 45 degrees.
    let fillets = 3.0 * ROUND;
    let middle = (y0 + y1) / 2.0;
    let mut from = (y1 - y0) / 2.0 - WEB_IN;
    // Per end: where the web's bare stretch ends and where it runs to; at a collar, the strip of its wall the web's
    // fillets end in, from SINK to at most a millimeter in from its outside, and what's further in.
    let keyed = ends.iter().any(|end| matches!(end, End::Rib(_)));
    let mut sides = Vec::new();
    for (i, end) in ends.into_iter().enumerate() {
        sides.push(match end {
            End::Rib(x) | End::Bare(x) => (x, x, None),
            End::Collar(k, inside) => {
                let collar = &collars[k];
                let Some((lo, hi)) = poly::bounds(collar) else { return Vec::new() };
                let (face, mid) = (if i == 0 { hi[0] } else { lo[0] }, (lo[0] + hi[0]) / 2.0);
                // Its half towards the web, which the web lands on: the other half may reach further.
                let half = poly::intersection(collar, &poly::rect(face.min(mid), lo[1], face.max(mid), hi[1]));
                let Some((lo, hi)) = poly::bounds(&half) else { return Vec::new() };
                from = from.min((middle - lo[1]).min(hi[1] - middle) - fillets - WEB / 2.0);
                let deep = poly::offset(collar, -((face - inside).abs() / 2.0).min(1.0));
                let wall = poly::difference(&poly::offset(collar, -SINK), &deep);
                (face, mid, Some((wall, deep)))
            }
        });
    }
    let [(f0, l, _), (f1, r, _)] = &sides[..] else { unreachable!() };
    // Room for its fillets and a millimeter bare between them, and two between the webs.
    let gap = from - WEB / 2.0;
    if f1 - f0 < 2.0 * ROUND + 1.0 || gap < 1.0 || keyed && gap - ROUND < CLEAR / 2.0 {
        return Vec::new();
    }
    let collars: Vec<_> = sides.iter().filter_map(|side| side.2.as_ref()).collect();
    let (z0, z1) = (-t - WEB_HEIGHT.min(depth), -t + (t / 2.0).min(1.0));
    [middle - from, middle + from]
        .into_iter()
        .map(|y| {
            let (a, b) = (y - WEB / 2.0, y + WEB / 2.0);
            let clip = poly::rect(*l, a - fillets, *r, b + fillets);
            let walls = collars.iter().map(|(wall, _)| poly::intersection(wall, &clip));
            let web = walls.fold(poly::rect(*l, a, *r, b), |web, wall| poly::union(&web, &wall));
            let web = collars.iter().fold(web, |web, (_, deep)| poly::difference(&web, deep));
            // What it takes of a collar's wall away from it, round a bump in the collar's side, isn't the web.
            let strip = poly::rect(*l, a, *r, b);
            let web = poly::intersection(&poly::closed(&web, ROUND), &clip).into_iter();
            let web = web.filter(|shape| !poly::intersection(&vec![shape.clone()], &strip).is_empty());
            Solid::prism_z(web.flatten().collect(), z0, z1)
        })
        .collect()
}

/// How far a joint's rib and block reach up and down a row from y0 to y1: clear of the plate's rounded corners, so
/// their edges don't meet theirs.
fn rib_span(y0: f64, y1: f64) -> (f64, f64) {
    (y0 + CORNER + 1.0, y1 - CORNER - 1.0)
}

/// What a joint at a piece's left or right edge adds and cuts, in a row from y0 to y1: with a `block`, the inside of
/// the collar it runs on into, the block the nuts sit in, otherwise the rib and gusset the screws go in through; and
/// on the right the tongue, on the left the groove. A block's outline comes third, for its collar to meet it (see
/// [`shouldered`]).
fn joint(
    p: &Project,
    (y0, y1): (f64, f64),
    edge: f64,
    right: bool,
    block: Option<f64>,
) -> (Vec<Solid>, Vec<Solid>, Option<poly::Contour>) {
    let t = p.build.plate;
    let (mut add, mut cut) = (Vec::new(), Vec::new());
    let back = -t - RIB_DEPTH + SCREW_FROM_BACK;
    let middle = ((y0 + y1) / 2.0, -t - SCREW_FROM_PLATE);
    let screws = [middle, (y0 + SCREW_FROM_EDGE, back), (y1 - SCREW_FROM_EDGE, back)];
    let holes = screws.map(|(y, z)| poly::teardrop(y, z, BOLT / 2.0, p.build.lean())).to_vec();
    let (ry0, ry1) = rib_span(y0, y1);
    // From the joint face into the piece.
    let into = if right { -1.0 } else { 1.0 };
    let at = |z: f64, c: poly::Contour| -> Vec<[f64; 3]> { c.into_iter().map(|[x, y]| [x, y, z]).collect() };
    let outline = block.map(|inside| poly::rounded_rect(edge.min(inside), ry0, edge.max(inside), ry1, ROUND));
    if let Some(outline) = &outline {
        add.push(Solid::prism_z(vec![outline.clone()], -t - RIB_DEPTH, -t + EPS).labeled("joint block"));
        let end = edge + into * (SCREW - RIB + HOLE_PAST);
        cut.push(Solid::prism_x(holes, edge - into, end).labeled("screw holes"));
        // A trap's floor is a shallow V: a hex nut lands on a corner, a square one on two, and both end up centered on
        // the screw's axis. Its corners stay square, to hold the nut.
        let (w, deep, apex) = (NUT / 2.0 + NUT_GAP, -t - RIB_DEPTH - 1.0, NUT_CORNERS / 2.0);
        let side = apex - w * (NUT_CORNERS - NUT) / NUT;
        let traps = screws
            .map(|(y, z)| vec![[y - w, deep], [y + w, deep], [y + w, z + side], [y, z + apex], [y - w, z + side]])
            .to_vec();
        let (near, far) = (edge + into * NUT_WALL, edge + into * (NUT_WALL + NUT_T + 2.0 * NUT_GAP));
        cut.push(Solid::prism_x(traps, near, far).labeled("nut traps"));
    } else {
        // The rib and its gusset in one, from inside the plate, the slope's foot included.
        let face = edge + into * RIB;
        let slope = |z: f64| face + into * GUSSET * (1.0 + (z + t) / RISE);
        let ring = |z: f64, x: f64| at(z, poly::rounded_rect(edge.min(x), ry0, edge.max(x), ry1, ROUND));
        let rib = vec![ring(-t + EPS, slope(-t + EPS)), ring(-t - RISE, face), ring(-t - RIB_DEPTH, face)];
        add.push(Solid::loft(rib).labeled("joint rib"));
        cut.push(Solid::prism_x(holes, edge - into, face + into).labeled("screw holes"));
        // Through the gusset, room for the middle screw's head and the tool, its mouth chamfered CHAMFER wide where it
        // meets the slope.
        let clear = vec![poly::teardrop(middle.0, middle.1, CLEAR / 2.0, p.build.lean())];
        // The hole's outline scaled, so the rings pair up point for point.
        let mouth = |k: f64, off: f64| -> Vec<[f64; 3]> {
            let scaled = |[y, z]: poly::P2| [middle.0 + k * (y - middle.0), middle.1 + k * (z - middle.1)];
            clear[0].iter().map(|&q| scaled(q)).map(|[y, z]| [slope(z) + into * off, y, z]).collect()
        };
        let rings = vec![mouth(1.0, -CHAMFER), mouth(1.0 + 3.0 * CHAMFER / CLEAR, CHAMFER / 2.0)];
        cut.push(Solid::prism_x(clear, face, face + into * (GUSSET + 0.5)).labeled("middle screw clearance"));
        cut.push(Solid::loft(rings).labeled("middle screw chamfer"));
    }
    // The tongue, in the middle of the plate's thickness, its front chamfered on into the plate, leaning
    // `Build::overhang`: the plate prints front down, and so the tongue needs no support.
    let (zb, zf, lean) = (-0.75 * t, -0.25 * t, p.build.lean());
    let reach = TONGUE.min((zf - zb) / lean);
    // How far past the joint face, at a height: the groove is the tongue grown by the gap, its chamfer `slope` further
    // along z.
    // Past the joint face its chamfer runs on into the plate an eighth of the plate's thickness, or less where it leans
    // so little that it would come nearer the front than that.
    let g = if right { 0.0 } else { TONGUE_GAP };
    let (slope, into) = (g * lean.hypot(1.0), -zf / 2.0 * lean.recip().min(1.0));
    let mut steps = vec![
        (zb - g, reach + g),
        (zf + slope - lean * (reach + g), reach + g),
        (zf + slope + lean * (into + g), -into - g),
    ];
    steps.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9);
    let rings = steps
        .into_iter()
        .map(|(z, out)| at(z, poly::sided_rect(edge - 4.0, ry0 - g, edge + out, ry1 + g, 0.0, ROUND + g)));
    if right {
        add.push(Solid::loft(rings.collect()).labeled("tongue"));
    } else {
        cut.push(Solid::loft(rings.collect()).labeled("groove"));
    }
    (add, cut, outline)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh;
    use crate::project::{Blank, Build, Fit, Hole, Override, Row};

    /// A 150 x 30 x 100 box, one 50 tall, and one 100 x 20 x 60 with its upright edges chamfered
    /// 5 mm at 45 degrees, front and back.
    fn models() -> HashMap<String, Device> {
        let ring = |z: f64, w: f64| (z, poly::rounded_rect(-w, 0.0, w, 20.0, 0.0));
        let chamfered = mesh::loft(&[ring(0.0, 45.0), ring(-5.0, 50.0), ring(-55.0, 50.0), ring(-60.0, 45.0)]);
        HashMap::from([
            ("box".to_string(), Device::boxed([150.0, 30.0, 100.0])),
            ("tall".to_string(), Device::boxed([150.0, 50.0, 100.0])),
            ("chamfered".to_string(), Device::from(chamfered)),
        ])
    }

    fn rack(rows: &[&[&str]], split: bool) -> Assembly {
        let models = models();
        let mut p = Project::default();
        p.build.split = split;
        p.rows = rows
            .iter()
            .map(|ids| Row { devices: ids.iter().map(|s| s.to_string()).collect(), ..Row::default() })
            .collect();
        generate(&p, &models)
    }

    /// The latch's test pieces latch with nubs right through their tongues, are no bigger than that takes, and follow
    /// the settings.
    #[test]
    fn a_latch_test_is_the_smallest_box_that_latches() {
        let p = Project::default();
        let a = latch_test(&p);
        assert!(a.warnings.is_empty(), "{:?}", a.warnings);
        assert_eq!(a.rows[0].devices[0].as_ref().unwrap().latch, Some(p.build.wall));
        // Even as narrow as it is, its tab stands clear of the tongues' cuts, a millimeter or more, and its fillets
        // clear of them too.
        let cage = &a.parts[1].solid;
        let across = |c: &[crate::poly::Contour]| crate::poly::bounds(&vec![c.to_vec()]).map(|(lo, hi)| (lo[1], hi[1]));
        let (lo, hi) = crate::poly::bounds(&vec![cage.profiles("tab")]).expect("a tab");
        for (_, _, c) in cage.prisms("tongue cut") {
            let (a, b) = across(c).unwrap();
            assert!(a >= hi[0] - ROUND + 1.0 - 1e-6 || b <= lo[0] + ROUND - 1.0 + 1e-6, "a tongue cut from {a} to {b}");
            assert!(
                a > hi[0] || b < lo[0],
                "a tongue cut from {a} to {b} on the tab's fillets, {} to {}",
                lo[0],
                hi[0]
            );
        }
        assert_eq!(a.parts.iter().map(|part| part.kind).collect::<Vec<_>>(), [PartKind::Faceplate, PartKind::Cage]);
        assert!(!a.parts[0].solid.find("latch nub").is_empty() && !a.parts[1].solid.find("tongue cut").is_empty());
        let width = a.rows[0].devices[0].as_ref().unwrap().size[0];
        let narrower = Device::boxed([width - 1.0, 20.0, 200.0]).fit(&p, None).unwrap().module(U);
        let through = narrower.latch.is_some_and(|depth| depth >= p.build.wall);
        assert!(!through, "{width} mm wide, and a millimeter less latches as well");
        let mut stiff = p.clone();
        stiff.fit.strain = 4.0;
        let stiff = latch_test(&stiff).rows[0].devices[0].as_ref().unwrap().size[0];
        assert!(stiff < width, "shorter tongues, and the box is {stiff} mm wide against {width}");
        let mut deep = p.clone();
        deep.build.wall = 6.0;
        let a = latch_test(&deep);
        assert!(a.warnings.is_empty() && a.rows[0].units > 1, "{:?} in {}U", a.warnings, a.rows[0].units);
    }

    #[test]
    fn a_proud_led_does_not_close_the_opening() {
        // A box with a tiny LED standing 0.2 mm proud of its face: the face, not the LED, is the front.
        // In the device frame the frontmost point is at z = 0, so that's the LED; the face is behind it.
        let shift = |by: glam::DVec3| move |t: mesh::Tri| t.map(|p| p + by);
        let mut tris: Vec<mesh::Tri> =
            Device::boxed([150.0, 30.0, 100.0]).tris.into_iter().map(shift(glam::DVec3::new(0.0, 0.0, -0.2))).collect();
        tris.extend(Device::boxed([2.0, 2.0, 0.2]).tris.into_iter().map(shift(glam::DVec3::new(0.0, 14.0, 0.0))));
        let models = HashMap::from([("led".to_string(), Device::from(tris))]);
        let p = Project { rows: vec![Row { devices: vec!["led".into()], ..Row::default() }], ..Project::default() };
        let device = generate(&p, &models).rows[0].devices[0].clone().unwrap();
        // Boxed at the front, so behind a lip that overlaps it by the lip less the clearance.
        let lip = 1.5 - p.fit.nest;
        assert!(device.front == Front::Lip && (device.retention[0] - lip).abs() < 0.06, "{device:?}");
    }

    fn kinds(a: &Assembly) -> Vec<(PartKind, Option<usize>)> {
        a.parts.iter().map(|p| (p.kind, p.device)).collect()
    }

    #[test]
    fn rounded_front_sits_flush_and_box_gets_a_lip() {
        let a = rack(&[&["chamfered", "box"]], true);
        assert_eq!(a.warnings, []);
        let [round, square] = [0, 1].map(|i| a.rows[0].devices[i].clone().unwrap());
        // The opening at the plate's front is the face, 90 mm, plus its clearance per side.
        let nest = Project::default().fit.nest;
        let flush = (100.0 - 90.0 - 2.0 * nest) / 2.0;
        assert!(round.front == Front::Flush && (round.retention[0] - flush).abs() < 0.06, "{round:?}");
        assert!(square.front == Front::Lip && (square.retention[0] - (1.5 - nest)).abs() < 0.06, "{square:?}");
    }

    #[test]
    fn split_rows_give_a_piece_per_device_and_ear() {
        use PartKind::*;
        let a = rack(&[&["box", "box"]], true);
        let expect = [
            (Faceplate, Some(0)),
            (Faceplate, Some(1)),
            (LeftEar, None),
            (RightEar, None),
            (Cage, Some(0)),
            (Cage, Some(1)),
        ];
        assert_eq!(kinds(&a), expect);
        let whole = [(Faceplate, None), (LeftEar, None), (RightEar, None), (Cage, Some(0)), (Cage, Some(1))];
        assert_eq!(kinds(&rack(&[&["box", "box"]], false)), whole);
    }

    /// The prisms labeled `name`: from, to, their outlines and the outlines' bounds.
    fn prisms(s: &Solid, name: &str) -> Vec<(f64, f64, poly::Contour, (poly::P2, poly::P2))> {
        let each = s.prisms(name).into_iter().flat_map(|(lo, hi, cs)| cs.iter().map(move |c| (lo, hi, c.clone())));
        each.map(|(lo, hi, c)| (lo, hi, c.clone(), poly::bounds(&vec![vec![c]]).unwrap())).collect()
    }

    /// The highest point of an outline at `u`, if it reaches there.
    fn top(c: &[poly::P2], u: f64) -> Option<f64> {
        let edges = c.iter().zip(c.iter().cycle().skip(1));
        edges
            .filter_map(|(a, b)| {
                let s = (u - a[0]) / (b[0] - a[0]);
                (0.0..=1.0).contains(&s).then(|| a[1] + s * (b[1] - a[1]))
            })
            .reduce(f64::max)
    }

    /// Nuts sit in device pieces: on their right, and on their left next to a bolted-on ear. Each
    /// side is one block from the joint face on into the collar, with a trap per nut that opens at
    /// the block's back end. Square nuts (DIN 562) and hex nuts (DIN 934) alike land on a screw's
    /// axis there, and M3x8, M3x10 and M3x12 screws all reach through the nut and stop short of
    /// where the cage slides.
    #[test]
    fn nuts_sit_in_traps_in_blocks_that_run_into_the_collar() {
        // Thickness and outline across the trap, flats against its walls: a hex nut stands on a corner.
        let (f, c) = (5.5 / 2.0, 6.35 / 2.0);
        let nuts = [
            (1.8, vec![[-f, -f], [f, -f], [f, f], [-f, f]]),
            (2.4, vec![[0.0, -c], [f, -c / 2.0], [f, c / 2.0], [0.0, c], [-f, c / 2.0], [-f, -c / 2.0]]),
        ];
        let a = rack(&[&["box", "box"]], true);
        let plates: Vec<&Part> = a.parts.iter().filter(|p| p.kind != PartKind::Cage).collect();
        let found: Vec<(PartKind, usize)> =
            plates.iter().map(|p| (p.kind, p.solid.find("joint block").len())).collect();
        use PartKind::*;
        assert_eq!(found, [(Faceplate, 2), (Faceplate, 1), (LeftEar, 0), (RightEar, 0)]);
        let t = Project::default().build.plate;
        for part in plates {
            // The cuts that hollow the collars reach past both their ends.
            let hollows = prisms(&part.solid, "collar").into_iter().filter(|(_, z1, ..)| *z1 > -t);
            let insides: Vec<f64> = hollows.flat_map(|(.., (lo, hi))| [lo[0], hi[0]]).collect();
            let (traps, holes) = (prisms(&part.solid, "nut traps"), prisms(&part.solid, "screw holes"));
            for (.., (lo, hi)) in prisms(&part.solid, "joint block") {
                // The block runs from the joint face to the collar's inside, with nothing between.
                let (inside, face) = if insides.contains(&lo[0]) { (lo[0], hi[0]) } else { (hi[0], lo[0]) };
                assert!(insides.contains(&inside), "the block stops short of the collar");
                // To the thousandth of a millimeter a piece's contents are placed to.
                assert!(((face - inside).abs() - BLOCK).abs() < 1e-3, "{} mm thick", (face - inside).abs());
                let within = |(x0, x1, ..): &&(f64, f64, _, _)| x0.max(lo[0]) < x1.min(hi[0]);
                let (traps, holes): (Vec<_>, Vec<_>) =
                    (traps.iter().filter(within).collect(), holes.iter().filter(within).collect());
                assert_eq!((traps.len(), holes.len()), (3, 3));
                for &&(x0, x1, ref trap, (tlo, thi)) in &traps {
                    assert!(tlo[1] < -t - RIB_DEPTH, "a trap stops at z = {}, short of the back end", tlo[1]);
                    let y = (tlo[0] + thi[0]) / 2.0;
                    let screw = holes.iter().find(|(.., (hlo, hhi))| ((hlo[0] + hhi[0]) / 2.0 - y).abs() < 1e-9);
                    let &&(h0, h1, _, (_, hhi)) = screw.unwrap_or_else(|| panic!("no screw through the trap at {y}"));
                    let axis = hhi[1] - BOLT / 2.0;
                    // Pushed down to the trap's floor, either nut ends up on the screw's axis.
                    for (_, nut) in &nuts {
                        let gaps = (-300..=300).filter_map(|i| {
                            let u = i as f64 / 100.0;
                            Some(top(trap, y + u)? - top(nut, u)?)
                        });
                        let center = gaps.fold(f64::INFINITY, f64::min);
                        assert!((center - axis).abs() < 0.01, "a nut lands {} mm off the axis", center - axis);
                    }
                    // The wall toward the joint face takes the clamp; either nut fits behind it.
                    let (near, far) =
                        ((x0 - face).abs().min((x1 - face).abs()), (x0 - face).abs().max((x1 - face).abs()));
                    assert!(near > 1.2 - 1e-6 && far - near > 2.4, "a trap {near} to {far} mm from the joint face");
                    // Past the head side's rib, each screw's tip reaches through either nut, and its
                    // hole runs on past it, but stops short of where the cage slides.
                    let end = if inside < face { h0 } else { h1 };
                    let (depth, wall) = ((end - face).abs(), (inside - end).abs());
                    assert!(wall > 0.8 - 1e-3, "a hole {wall} mm from the cage");
                    for screw in [8.0, 10.0, 12.0] {
                        let tip = screw - RIB;
                        for (thick, _) in &nuts {
                            assert!(tip >= near + thick, "an M3x{screw} stops short of a nut's far face");
                        }
                        assert!(tip < depth, "an M3x{screw} in a hole {depth} mm deep");
                    }
                }
            }
        }
    }

    /// The middle screw goes in through the gusset: a flanged button head (ISO 7380-2, 6.9 mm
    /// across) passes its hole with half a millimeter to spare all round, and the hole is a tunnel
    /// with its point 2 mm under the gusset's top, so it prints as an arch and leaves the gusset
    /// whole above it, and 1 mm clear of the plate below.
    #[test]
    fn the_middle_screw_gets_through_its_gusset() {
        let a = rack(&[&["box", "box"]], true);
        let part = a.parts.iter().find(|p| !p.solid.find("middle screw clearance").is_empty()).unwrap();
        let [(.., (lo, hi))] = prisms(&part.solid, "middle screw clearance")[..] else { panic!("one hole") };
        let [Solid::Loft { rings }] = part.solid.find("joint rib")[..] else { panic!("one rib") };
        let mut levels: Vec<f64> = rings.iter().flatten().map(|v| v[2]).collect();
        levels.sort_by(f64::total_cmp);
        levels.dedup();
        let (plate, top) = (-Project::default().build.plate, levels[1]);
        assert!(hi[0] - lo[0] >= 6.9 + 1.0, "{} mm across", hi[0] - lo[0]);
        assert!(
            lo[1] - top >= 2.0 && plate - hi[1] >= 1.0,
            "a hole from {} to {} mm in a gusset {} mm high",
            plate - hi[1],
            plate - lo[1],
            plate - top
        );
    }

    /// Webs bridge from each collar's sides to what's beside them, either side of the middle screw, their middles
    /// WEB_IN in from the row's top and bottom, or both in by as much as a collar that doesn't reach that far needs to
    /// keep their fillets on its wall: to the rib of a joint whose screws go in there, out of the key's way to the
    /// middle screw; the next collar; or bare plate, as far as a device may go, short of the ear's slots. A side a
    /// joint's block runs into has none, nor one right by the rail.
    #[test]
    fn collars_are_webbed_to_what_is_beside_them() {
        let b = Project::default().build;
        // Its only sharp corners are buried: in a collar's wall, or at its ends, in the rib or on bare plate.
        let buried = |solid: &Solid, ring: &poly::Contour, (x0, x1): (f64, f64)| {
            let rings = solid.prisms("collar").into_iter().filter(|(_, hi, _)| *hi == -b.plate);
            let collars: Vec<poly::Contour> = rings.flat_map(|(.., c)| c.to_vec()).collect();
            poly::sharp_corners(std::slice::from_ref(ring))
                .into_iter()
                .all(|q| poly::inside(&collars, q) || (q[0] - x0).min(x1 - q[0]) < 1.0)
        };
        // Beside a rib, on collars whose sides run straight or round, in a row they reach past them in and a taller one.
        let side = poly::rounded_rect(-75.0, 0.0, 75.0, 30.0, 15.0);
        let round = Device::from(mesh::loft(&[(0.0, side.clone()), (-100.0, side)]));
        let models: HashMap<String, Device> = models().into_iter().chain([("round".to_string(), round)]).collect();
        for (id, units) in [("box", 1), ("round", 1), ("box", 2), ("round", 2)] {
            let row = Row { units, devices: vec![id.into(), id.into()], ..Row::default() };
            let a = generate(&Project { rows: vec![row], ..Project::default() }, &models);
            let faceplates: Vec<_> = a.parts.iter().filter(|p| p.kind == PartKind::Faceplate).collect();
            let webs: Vec<_> = faceplates.iter().map(|p| prisms(&p.solid, "collar web")).collect();
            assert_eq!(webs.iter().map(Vec::len).collect::<Vec<_>>(), [0, 2], "{id}");
            let piece = &faceplates[1].solid;
            let [(.., (edge, top))] = prisms(piece, "panel")[..] else { panic!("one panel") };
            let rings: Vec<_> = prisms(piece, "collar").into_iter().filter(|(_, hi, ..)| *hi == -b.plate).collect();
            let [(z_collar, _, ref collar, (face, far))] = rings[..] else { panic!("one collar") };
            let middle = (edge[1] + top[1]) / 2.0;
            // The collar's half towards the rib.
            let half = poly::rect(face[0], -100.0, (face[0] + far[0]) / 2.0, 100.0);
            let (lo, hi) = poly::bounds(&poly::intersection(&vec![vec![collar.clone()]], &half)).unwrap();
            let mut ys = Vec::new();
            for (z0, z1, ring, ([x0, _], [x1, _])) in &webs[1] {
                // WEB thick, halfway between the rib and the collar.
                let x = (edge[0] + RIB + face[0]) / 2.0;
                let across =
                    poly::intersection(&vec![vec![ring.clone()]], &poly::rect(x - 0.01, -100.0, x + 0.01, 100.0));
                let (lo, hi) = poly::bounds(&across).unwrap();
                assert!((hi[1] - lo[1] - WEB).abs() < 2.0 * poly::RESOLUTION, "{id}: {} thick", hi[1] - lo[1]);
                ys.push((lo[1] + hi[1]) / 2.0);
                // Off the collar, it's more than its straight strip: it meets the collar's side in fillets.
                let off = |s: &poly::Shapes| {
                    let rest = poly::difference(s, &vec![vec![collar.clone()]]);
                    let edges = rest.iter().flatten().flat_map(|c| c.iter().zip(c.iter().cycle().skip(1)));
                    edges.map(|(p, q)| p[0] * q[1] - q[0] * p[1]).sum::<f64>() / 2.0
                };
                let strip = poly::rect(*x0, lo[1], *x1, hi[1]);
                let fillets = off(&vec![vec![ring.clone()]]) - off(&strip);
                assert!(fillets > 0.2 * ROUND * ROUND, "{id}: {fillets} mm² of fillets");
                assert!(buried(piece, ring, (*x0, *x1)), "{id}: {:?}", poly::sharp_corners(std::slice::from_ref(ring)));
                // Into the plate, the collar's wall and the rib, and WEB_HEIGHT off the plate, short of the collar's end.
                assert!(*z1 > -b.plate && *x1 > face[0] && *x0 < edge[0] + RIB, "one with plate, wall and rib");
                assert!(*z0 == -b.plate - WEB_HEIGHT && *z0 > z_collar, "{z0} deep");
                // Out of the key's way to the middle screw.
                assert!(hi[1] + ROUND <= middle - CLEAR / 2.0 || lo[1] - ROUND >= middle + CLEAR / 2.0, "{id}: {ys:?}");
            }
            ys.sort_by(f64::total_cmp);
            let [low, high] = ys[..] else { unreachable!() };
            let near = |a: f64, b: f64| (a - b).abs() < 2.0 * poly::RESOLUTION;
            assert!(near(middle - low, high - middle), "{id}: {ys:?} about {middle}");
            // At WEB_IN where the collar reaches past them, with their fillets, otherwise as far out as it leaves room.
            let room = (middle - lo[1]).min(hi[1] - middle) - 3.0 * ROUND - WEB / 2.0;
            let reaches = units == 1;
            assert!(near(high, top[1] - WEB_IN) == reaches, "{id}: {high} from {}", top[1]);
            assert!(reaches || near(high - middle, room), "{id}: {} from the middle, room for {room}", high - middle);
        }
        // A collar too short for them to clear the key's way to the middle screw has none there.
        let models = HashMap::from(["a", "b"].map(|id| (id.to_string(), Device::boxed([150.0, 4.0, 100.0]))));
        let row = Row { units: 2, devices: vec!["a".into(), "b".into()], ..Row::default() };
        let a = generate(&Project { rows: vec![row], ..Project::default() }, &models);
        let second = a.parts.iter().find(|p| p.kind == PartKind::Faceplate && p.device == Some(1)).unwrap();
        assert!(prisms(&second.solid, "collar web").is_empty());
        // One piece with ears: beside each ear, where the row leaves room, and between the collars.
        // A collar that's nearly as tall as the panel, its sides leaning a few steps of the grid, takes them too.
        let models =
            HashMap::from([("box", 30.0), ("tall", 31.0)].map(|(id, h)| (id.into(), Device::boxed([150.0, h, 100.0]))));
        for (ids, align, count) in
            [(["box", "box"], Align::Spread, 6), (["box", "box"], Align::Left, 4), (["tall", "tall"], Align::Spread, 6)]
        {
            let devices = ids.map(String::from).to_vec();
            let row = Row { devices, left: Side::Ear, right: Side::Ear, align, ..Row::default() };
            let p = Project { rows: vec![row], build: Build { split: false, ..b }, ..Project::default() };
            let a = generate(&p, &models);
            let [plate] = &a.parts.iter().filter(|p| p.kind == PartKind::Faceplate).collect::<Vec<_>>()[..] else {
                panic!("one piece")
            };
            let slots: Vec<_> = prisms(&plate.solid, "ear slots").into_iter().map(|(.., b)| b).collect();
            let left = slots.iter().map(|(_, hi)| hi[0]).fold(f64::INFINITY, f64::min);
            let right = slots.iter().map(|(lo, _)| lo[0]).fold(f64::NEG_INFINITY, f64::max);
            let webs = prisms(&plate.solid, "collar web");
            assert_eq!(webs.len(), count, "{align:?}");
            for (.., ring, ([x0, _], [x1, _])) in &webs {
                assert!(
                    buried(&plate.solid, ring, (*x0, *x1)),
                    "{:?}",
                    poly::sharp_corners(std::slice::from_ref(ring))
                );
                assert!(*x0 > left + 2.0 && *x1 < right - 2.0, "{align:?}: a web into the ear's slots");
            }
        }
    }

    /// The seam's tongue prints with no support, front down: its front is chamfered, leaning `Build::overhang`, and the
    /// groove it goes in is it grown by the gap, its chamfer TONGUE_GAP clear of the tongue's, square to it.
    #[test]
    fn the_seams_tongue_leans_as_far_as_it_may() {
        for overhang in [30.0, 45.0, 55.0, 75.0] {
            let mut p = Project::default();
            p.build.overhang = overhang;
            p.rows = vec![Row { devices: vec!["box".into(), "box".into()], ..Row::default() }];
            let a = generate(&p, &models());
            let lean = p.build.lean();
            let faceplates: Vec<_> = a.parts.iter().filter(|p| p.kind == PartKind::Faceplate).collect();
            // Each ring's z, and how far past the joint face it reaches.
            let rings = |part: &Part, name: &str, right: bool| -> Vec<(f64, f64)> {
                let [(.., (lo, hi))] = prisms(&part.solid, "panel")[..] else { panic!("one panel") };
                let edge = if right { hi[0] } else { lo[0] };
                let found = part.solid.find(name);
                let [Solid::Loft { rings }] = &found[..] else { panic!("one {name}") };
                rings.iter().map(|r| (r[0][2], r.iter().map(|q| q[0]).fold(f64::MIN, f64::max) - edge)).collect()
            };
            let (tongue, groove) = (rings(faceplates[0], "tongue", true), rings(faceplates[1], "groove", false));
            // Where the reach changes: its chamfer, as lean * reach + z.
            let chamfer = |r: &[(f64, f64)]| {
                let w = r.windows(2).find(|w| (w[0].1 - w[1].1).abs() > 1e-9).expect("a chamfer");
                let ((z0, o0), (z1, o1)) = (w[0], w[1]);
                assert!(((z1 - z0).abs() - lean * (o1 - o0).abs()).abs() < 1e-9, "{overhang}: {r:?}");
                lean * o0 + z0
            };
            let gap = (chamfer(&tongue) - chamfer(&groove)).abs() / lean.hypot(1.0);
            assert!((gap - TONGUE_GAP).abs() < 1e-9, "{overhang}: {gap} apart");
        }
    }

    /// Where a joint's block runs into the collar, the collar's outline has a shoulder round the block, a little
    /// taller than it, and meets that in fillets: it has no sharp corners.
    #[test]
    fn the_joint_blocks_meet_the_collars_in_fillets() {
        let a = rack(&[&["box", "box"]], true);
        let t = Project::default().build.plate;
        for part in a.parts.iter().filter(|p| p.kind == PartKind::Faceplate) {
            let rings: Vec<_> = part.solid.prisms("collar").into_iter().filter(|(_, hi, _)| *hi == -t).collect();
            let [(.., ring)] = rings[..] else { panic!("one collar") };
            let blocks = part.solid.profiles("joint block");
            let sharp = poly::sharp_corners(ring);
            assert!(sharp.is_empty() && !blocks.is_empty(), "{sharp:?}");
            for block in blocks {
                let (lo, hi) = poly::bounds(&vec![vec![block]]).unwrap();
                let over = poly::rect(lo[0], hi[1], hi[0], hi[1] + 0.05);
                assert!(poly::bounds(&poly::intersection(&over, &vec![ring.to_vec()])).is_some(), "no shoulder");
            }
        }
    }

    /// Where the nuts sit, a joint takes only its block, which the collar's wall is part of: a
    /// split row of two with bolted-on ears is its collars, three blocks less their collars' walls,
    /// and a rib with 20 mm of room for an M3x12 with its head, or a 2.5 mm L-key's short leg.
    #[test]
    fn a_row_is_its_collars_and_joints() {
        let a = rack(&[&["box", "box"]], true);
        let t = Project::default().build.plate;
        let collars: f64 = a
            .parts
            .iter()
            .filter(|p| p.kind == PartKind::Faceplate)
            .map(|p| prisms(&p.solid, "collar").into_iter().filter(|(_, z1, ..)| *z1 > -t))
            .map(|hollows| hollows.map(|(.., (lo, hi))| hi[0] - lo[0]).fold(0.0, f64::max))
            .sum();
        // Each collar is as wide as the cut that hollows it, which reaches past its ends, and a wall either side.
        let collars = collars + 4.0 * Project::default().build.wall;
        let joints = 3.0 * (BLOCK - Project::default().build.wall) + 20.0 + RIB;
        // To the hair an offset outline lands off its grid.
        assert!((a.rows[0].width - collars - joints).abs() < 1e-3, "{} mm", a.rows[0].width - collars);
    }

    #[test]
    fn rows_stack_downwards_and_problems_are_reported_where_they_are() {
        let a = rack(&[&["box"], &["box", "tall", "gone"]], true);
        let y = |r: usize| a.rows[r].devices[0].as_ref().unwrap().matrix[13];
        assert!(y(1) < y(0) - 30.0);
        assert_eq!(a.warnings.len(), 2, "{:?}", a.warnings);
        assert!(matches!(a.warnings[0], Warning { row: 1, device: Some(1), issue: Issue::TooTall { .. } }));
        assert_eq!(
            a.warnings[1],
            Warning { row: 1, device: Some(2), issue: Issue::MissingModel { id: "gone".into() } }
        );
        // What doesn't fit is left out: no report, no parts.
        assert!(a.rows[1].devices[1].is_none());
        assert!(!a.parts.iter().any(|p| p.row == 1 && p.device == Some(1)));
    }

    /// Three 150 mm devices don't fit a 19" row: the third is left out, and says so. It shows beside the rack instead,
    /// at its row, front at the panel's, where it can be set right; the others show where they are.
    #[test]
    fn a_device_that_does_not_fit_is_left_out() {
        let a = rack(&[&["box", "box", "box"]], true);
        assert!(
            matches!(a.warnings[..], [Warning { device: Some(2), issue: Issue::TooWide { .. }, .. }]),
            "{:?}",
            a.warnings
        );
        assert!(a.rows[0].devices[2].is_none() && a.parts.iter().all(|p| p.device != Some(2)));
        let Some(m) = a.rows[0].aside[2] else { panic!("nowhere to show it") };
        let (x, front) = (m[12] - 75.0, m[14]);
        let edge = RackWidth::Inch19.dimensions().width / 2.0;
        assert!(x > edge && front == 0.0 && a.rows[0].aside[..2] == [None, None], "beside the rack from {x}");
    }

    /// A device can have its own settings: here too tall for its panel with the project's air, it fits
    /// with none, while the same device next to it, without its own, still doesn't; and the third, with
    /// no air either, has its cage walls closed.
    #[test]
    fn a_device_can_have_its_own_settings() {
        let models = HashMap::from(["a", "b", "c"].map(|id| (id.to_string(), Device::boxed([100.0, 36.0, 100.0]))));
        let row = Row { devices: vec!["a".into(), "b".into(), "c".into()], ..Row::default() };
        let own = |model: &str, vents| Override { model: model.into(), air: Some(0.0), vents, ..Override::default() };
        let overrides = vec![own("b", None), own("c", Some(false))];
        let a = generate(&Project { rows: vec![row], overrides, ..Project::default() }, &models);
        let tall: Vec<_> =
            a.warnings.iter().filter(|w| matches!(w.issue, Issue::TooTall { .. })).map(|w| w.device).collect();
        assert_eq!(tall, [Some(0)], "{:?}", a.warnings);
        assert!(a.rows[0].devices[0].is_none() && a.rows[0].devices[1].is_some() && a.rows[0].devices[2].is_some());
        let openings = |d: usize| {
            let cage = a.parts.iter().find(|p| p.kind == PartKind::Cage && p.device == Some(d)).unwrap();
            cage.solid.find("top openings").len()
        };
        assert!(openings(1) > 0 && openings(2) == 0);
    }

    /// A device with no room for the latch, across, up or deep: it stays, without a latch, and says
    /// where it falls short. Too narrow for the tongues, too tall for them in a 1U row, too shallow.
    /// A narrow one, whose ledges leave too little air between them for the bottom tongues, still
    /// has room under the ledges.
    #[test]
    fn a_device_without_room_for_the_latch_is_left_unlatched() {
        let parts = |a: &Assembly, name: &str| a.parts.iter().map(|p| p.solid.find(name).len()).sum::<usize>();
        let design = |size: [f64; 3]| {
            let models = HashMap::from([("it".to_string(), Device::boxed(size))]);
            let row = Row { devices: vec!["it".into()], ..Row::default() };
            generate(&Project { rows: vec![row], ..Project::default() }, &models)
        };
        for (short, size) in [(0, [30.0, 30.0, 100.0]), (1, [150.0, 34.0, 100.0]), (2, [150.0, 30.0, 25.0])] {
            let a = design(size);
            let [Warning { device: Some(0), issue: Issue::Unlatched { need, room }, .. }] = a.warnings[..] else {
                panic!("{size:?}: {:?}", a.warnings);
            };
            assert!((0..3).all(|i| (need[i] > room[i]) == (i == short)), "{size:?}: {need:?} {room:?}");
            assert!(a.rows[0].devices[0].is_some());
            assert_eq!(["latch nub", "latch pad", "tongue cut"].map(|n| parts(&a, n)), [0; 3], "{size:?}");
        }
        // Four nubs, each an outline and what's cut over it.
        for a in [rack(&[&["box"]], true), design([72.0, 30.0, 100.0])] {
            assert!(a.warnings.is_empty() && parts(&a, "latch nub") == 8, "{:?}", a.warnings);
        }
    }

    /// A rack that fits its devices: narrower than 19" for one, wider for four, nothing left out.
    /// Its rails are as far apart as its widest row needs, that row's ends included, whatever the
    /// other rows' ends need.
    #[test]
    fn a_rack_that_fits_its_devices() {
        let (models, box_row) = (models(), |n: usize| Row { devices: vec!["box".into(); n], ..Row::default() });
        let fit = |rows: Vec<Row>| generate(&Project { rack: RackWidth::Fit, rows, ..Project::default() }, &models);
        let [one, four] = [fit(vec![box_row(1)]), fit(vec![box_row(4)])];
        assert!(one.warnings.is_empty() && four.warnings.is_empty(), "{:?} {:?}", one.warnings, four.warnings);
        assert!(one.panel.width < 254.0 && four.panel.width > 482.6, "{} {}", one.panel.width, four.panel.width);
        assert!(four.rows[0].devices.iter().all(Option::is_some));
        let rows = vec![Row { left: Side::Plain, right: Side::Plain, ..box_row(2) }, box_row(1)];
        let a = fit(rows.clone());
        let need = a.rows.iter().zip(&rows).map(|(r, row)| r.width + inset(row.left) + inset(row.right));
        let need = need.fold(0.0, f64::max) + 0.01;
        assert!((a.panel.rail_opening - need).abs() < 1e-6, "{} for {need}", a.panel.rail_opening);
    }

    /// A device with its own ears takes as many whole units as it's tall, give or take UNIT_SLACK, so a switch on
    /// its feet is 1U still: centered, on the bottom of its units, its front at the panel's, and nothing is printed
    /// for it. It needs the panel's width. Fitted, it gets the standard rack it's made for.
    #[test]
    fn a_device_with_its_own_ears_takes_its_units() {
        let mut models = models();
        models.insert("switch".into(), Device::boxed([442.4, 44.9, 285.6]));
        models.insert("2u".into(), Device::boxed([442.4, 88.0, 285.6]));
        let row = |id: &str, racked| Row { devices: vec![id.into()], racked, ..Row::default() };
        let mut p = Project {
            rows: vec![row("box", false), row("2u", true), row("switch", true), row("box", false)],
            ..Project::default()
        };
        let a = generate(&p, &models);
        assert_eq!(a.warnings, []);
        // Each device sits on its row's bottom, or a little above it in a cage.
        let device = |r: &RowReport| r.devices[0].clone().unwrap();
        let stack: Vec<_> = a.rows.iter().map(|r| (r.units, (device(r).origin[1] / U).round())).collect();
        assert_eq!(stack, [(1, -1.0), (2, -3.0), (1, -4.0), (1, -5.0)]);
        let switch = device(&a.rows[2]);
        assert_eq!(switch.matrix[12..15], [0.0, switch.origin[1], 0.0]);
        assert!((switch.origin[1] / U + 4.0).abs() < 1e-9, "{:?}", switch.origin);
        assert!(a.parts.iter().all(|p| p.row != 1 && p.row != 2), "{:?}", kinds(&a));
        p.rows = vec![row("switch", true)];
        p.rack = RackWidth::Inch10;
        let wide = Issue::TooWide { width: 442.4, room: RackWidth::Inch10.dimensions().width };
        assert_eq!(generate(&p, &models).warnings, [Warning { row: 0, device: Some(0), issue: wide }]);
        p.rack = RackWidth::Fit;
        assert_eq!(generate(&p, &models).panel.width, RackWidth::Inch19.dimensions().width);
        // With its model gone, it takes a unit.
        p.rows = vec![Row { units: 3, ..row("gone", true) }];
        assert_eq!(generate(&p, &models).rows[0].units, 1);
    }

    /// A hole goes where it's put on its device, through every piece of the row it reaches and all of each, collar and
    /// ribs included: here in the middle of a split row's device, across the seam between its piece and the left ear,
    /// and just past it, where the ear's tongue reaches. Holes are cut last, from a piece that is as it is without
    /// them. And a piece is built in a frame of its own: with its device moved, the device's piece and cage, holes
    /// and all, are what they were, somewhere else.
    #[test]
    fn holes_cut_straight_through() {
        let mut p = Project { rows: vec![Row { devices: vec!["box".into()], ..Row::default() }], ..Project::default() };
        let bare = generate(&p, &models());
        let ear = bare.parts.iter().find(|p| p.kind == PartKind::LeftEar).unwrap();
        let seam = ear.origin[0] + prisms(&ear.solid, "panel")[0].3.1[0];
        let o = bare.rows[0].devices[0].as_ref().unwrap().origin;
        let hole = |x: f64, y: f64, diameter| Hole { model: "box".into(), x: x - o[0], y: y - U - o[1], diameter };
        p.holes = vec![hole(0.0, 20.0, 10.0), hole(seam, 10.0, 6.0), hole(seam + 5.5, 25.0, 10.0)];
        let a = generate(&p, &models());
        let holes = |part: &Part| part.holes.as_ref().map_or(Vec::new(), |holes| prisms(holes, "cable holes"));
        let cut: Vec<_> = a.parts.iter().map(|part| (part.kind, holes(part))).collect();
        let [(PartKind::Faceplate, ref mine), (PartKind::LeftEar, ref ear), (PartKind::RightEar, ref none), _] =
            cut[..]
        else {
            panic!("{:?}", kinds(&a))
        };
        assert_eq!((mine.len(), ear.len(), none.len()), (3, 2, 0));
        let near = |a: f64, b: f64| (a - b).abs() < 0.01;
        let (z0, z1, _, (lo, hi)) = &mine[0];
        let [x, y] = a.parts[0].origin;
        assert!(
            near(x + lo[0], -5.0) && near(x + hi[0], 5.0) && near(y + lo[1], 15.0 - U) && near(y + hi[1], 25.0 - U),
            "{lo:?} {hi:?} from {x}, {y}"
        );
        assert!(*z0 < -Project::default().build.plate - RIB_DEPTH && *z1 > 0.0, "{z0} to {z1}");
        for part in &a.parts {
            well_formed(&part.solid).and(traced(&part.solid, false)).unwrap();
            part.holes.iter().for_each(|holes| well_formed(holes).and(traced(holes, false)).unwrap());
        }
        // Under its holes, a piece is as it is without them.
        let same = |a: &Part, b: &Part| format!("{:?}", (&a.solid, &a.holes)) == format!("{:?}", (&b.solid, &b.holes));
        assert!(
            bare.parts
                .iter()
                .zip(&a.parts)
                .all(|(bare, cut)| format!("{:?}", bare.solid) == format!("{:?}", cut.solid))
        );
        // With the device on the left, its piece and its cage go along as they are, holes and all.
        p.rows[0].align = Align::Left;
        let left = generate(&p, &models());
        let shift = left.rows[0].devices[0].as_ref().unwrap().origin[0] - o[0];
        assert!(shift < -10.0);
        for (was, is) in [(&a.parts[0], &left.parts[0]), (&a.parts[3], &left.parts[3])] {
            assert!(
                same(was, is) && near(is.origin[0], was.origin[0] + shift),
                "{:?} moved to {:?}",
                was.kind,
                is.origin
            );
        }
        // The ears make up for it.
        assert!(!same(&a.parts[1], &left.parts[1]) && !same(&a.parts[2], &left.parts[2]));
    }

    /// A model with nothing to fit, scaled to nothing or a box with no width, is left out, and says
    /// so, rather than bringing the design down.
    #[test]
    fn a_device_with_no_outline_is_left_out() {
        let nothing = mesh::Orientation { front: mesh::Direction::PosZ, up: mesh::Direction::PosY, scale: 0.0 };
        let flat = Device::new(&[0.0, 0.0, 0.0, 0.1, 0.0, 0.0, 0.0, 0.1, 0.0], &nothing);
        let thin = Device::boxed([0.0, 30.0, 100.0]);
        let models = HashMap::from([("flat".to_string(), flat), ("thin".to_string(), thin)]);
        let row = Row { devices: vec!["flat".into(), "thin".into()], ..Row::default() };
        let a = generate(&Project { rows: vec![row], ..Project::default() }, &models);
        let left_out = |i| Warning { row: 0, device: Some(i), issue: Issue::NoOutline };
        assert_eq!(a.warnings, [left_out(0), left_out(1)]);
        assert!(a.rows[0].devices.iter().all(Option::is_none) && a.parts.iter().all(|p| p.device.is_none()));
    }

    /// Next to an ear that's part of the piece, the collar comes right up to the rail, short of it
    /// by RAIL_GAP.
    #[test]
    fn a_collar_sits_right_by_the_rail() {
        let device = Device::boxed([150.0, 30.0, 100.0]);
        let p = Project {
            rows: vec![Row { devices: vec!["box".into()], left: Side::Ear, align: Align::Left, ..Row::default() }],
            ..Project::default()
        };
        let edge = device.fit(&p, None).unwrap().half_width();
        let models = HashMap::from([("box".to_string(), device)]);
        let center = generate(&p, &models).rows[0].devices[0].as_ref().unwrap().matrix[12];
        let rails = RackWidth::Inch19.dimensions().rail_opening;
        assert!((center - edge - (-rails / 2.0 + RAIL_GAP)).abs() < 1e-6, "{}", center - edge);
    }

    /// An ear that's part of the row makes the end pieces reach the panel's edge, with no joint.
    #[test]
    fn ears_join_the_row_or_bolt_on() {
        use PartKind::*;
        let mut p = Project { rows: vec![Row { devices: vec!["box".into()], ..Row::default() }], ..Project::default() };
        p.rows[0].left = Side::Ear;
        assert_eq!(kinds(&generate(&p, &models())), [(Faceplate, Some(0)), (RightEar, None), (Cage, Some(0))]);
    }

    /// Spread out, the spare width goes equally into every gap, the ends included; one device sits
    /// as if centered on the panel. Aligned to a side or centered, the gaps are at the ends. Either
    /// way they add up to what the devices leave of the row, and each device starts where its gap ends.
    #[test]
    fn gaps_share_the_spare_width() {
        let models = HashMap::from([("box".to_string(), Device::boxed([95.0, 30.0, 100.0]))]);
        let row = |n: usize, align: Align| {
            let row = Row { devices: vec!["box".into(); n], align, ..Row::default() };
            generate(&Project { rows: vec![row], ..Project::default() }, &models).rows.remove(0)
        };
        // With an ear that's part of the row on the left, the row has more room on that side, but
        // it's centered on the panel still.
        let lopsided = |align: Align| {
            let row = Row { devices: vec!["box".into()], align, left: Side::Ear, ..Row::default() };
            generate(&Project { rows: vec![row], ..Project::default() }, &models).rows.remove(0)
        };
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        for n in 1..=3 {
            for align in [Align::Spread, Align::Left, Align::Center, Align::Right] {
                let r = row(n, align);
                assert_eq!(r.gaps.len(), n + 1, "{align:?}");
                assert!(near(r.gaps.iter().sum(), r.room - r.width), "{align:?}: {:?}", r.gaps);
                let (ends, between) = ([r.gaps[0], r.gaps[n]], &r.gaps[1..n]);
                match align {
                    Align::Spread => assert!(r.gaps.iter().all(|&g| near(g, r.gaps[0]) && g > 10.0), "{:?}", r.gaps),
                    _ => assert!(between.iter().all(|&g| g == 0.0), "{align:?}: {:?}", r.gaps),
                }
                match align {
                    Align::Left => assert!(near(ends[0], 0.0), "{ends:?}"),
                    Align::Right => assert!(near(ends[1], 0.0), "{ends:?}"),
                    _ => assert!(near(ends[0], ends[1]), "{align:?}: {ends:?}"),
                }
            }
        }
        let x = |r: &RowReport, i: usize| r.devices[i].as_ref().unwrap().matrix[12];
        assert!(near(x(&row(1, Align::Spread), 0), x(&row(1, Align::Center), 0)));
        assert!(near(x(&lopsided(Align::Spread), 0), x(&lopsided(Align::Center), 0)));
        // The gap between two devices moves the second one over by as much.
        let (spread, packed) = (row(2, Align::Spread), row(2, Align::Center));
        let apart = |r: &RowReport| x(r, 1) - x(r, 0);
        assert!(near(apart(&spread) - apart(&packed), spread.gaps[1]), "{} {}", apart(&spread), apart(&packed));
    }

    /// Random racks, including silly ones: designing must never panic, and every part must have
    /// something in it. Seeded, so a failure always comes back the same.
    #[test]
    fn random_racks_always_design() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut rand = move |lo: f64, hi: f64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            lo + (hi - lo) * (seed % 10_000) as f64 / 10_000.0
        };
        for case in 0..60 {
            let models: HashMap<String, Device> = (0..3)
                .map(|i| (format!("m{i}"), Device::boxed([rand(5.0, 400.0), rand(5.0, 120.0), rand(5.0, 300.0)])))
                .collect();
            let side = |x: f64| [Side::Ear, Side::BoltedEar, Side::Joiner, Side::Plain][(x * 4.0) as usize % 4];
            let p = Project {
                rack: [RackWidth::Inch19, RackWidth::Inch10, RackWidth::Fit][rand(0.0, 3.0) as usize % 3],
                build: Build {
                    split: rand(0.0, 1.0) < 0.5,
                    vents: rand(0.0, 1.0) < 0.7,
                    plate: rand(0.5, 8.0),
                    wall: rand(0.4, 4.0),
                    collar_depth: rand(2.0, 30.0),
                    back: rand(0.0, 10.0),
                    air: rand(0.0, 5.0),
                    overhang: rand(30.0, 75.0),
                    round: rand(0.0, 1.0) < 0.5,
                },
                fit: Fit { nest: rand(0.0, 1.0), cage: rand(0.0, 1.0), preload: rand(0.0, 2.0), ..Fit::default() },
                rows: (0..rand(1.0, 4.0) as usize)
                    .map(|_| Row {
                        units: rand(1.0, 4.0) as u32,
                        left: side(rand(0.0, 1.0)),
                        right: side(rand(0.0, 1.0)),
                        align: [Align::Center, Align::Left, Align::Right, Align::Spread][rand(0.0, 4.0) as usize % 4],
                        devices: (0..rand(0.0, 4.0) as usize)
                            .map(|_| format!("m{}", rand(0.0, 3.0) as usize))
                            .collect(),
                        racked: rand(0.0, 1.0) < 0.2,
                    })
                    .collect(),
                holes: (0..rand(0.0, 6.0) as usize)
                    .map(|_| Hole {
                        model: format!("m{}", rand(0.0, 3.0) as usize),
                        x: rand(-300.0, 300.0),
                        y: rand(-10.0, 100.0),
                        diameter: rand(0.0, 40.0),
                    })
                    .collect(),
                blanks: (0..3)
                    .map(|i| (rand(0.0, 1.0), Blank { model: format!("m{i}"), room: rand(-5.0, 80.0) }))
                    .filter(|(chance, _)| *chance < 0.3)
                    .map(|(_, blank)| blank)
                    .collect(),
                overrides: (0..3)
                    .map(|i| {
                        (
                            rand(0.0, 1.0),
                            Override {
                                model: format!("m{i}"),
                                air: Some(rand(0.0, 5.0)),
                                wall: Some(rand(0.4, 4.0)),
                                vents: Some(rand(0.0, 1.0) < 0.5),
                                cage: Some(rand(0.0, 1.0)),
                            },
                        )
                    })
                    .filter(|(chance, _)| *chance < 0.3)
                    .map(|(_, o)| o)
                    .collect(),
            };
            let a = generate(&p, &models);
            for part in &a.parts {
                for solid in [Some(&part.solid), part.holes.as_ref()].into_iter().flatten() {
                    well_formed(solid)
                        .and(traced(solid, false))
                        .unwrap_or_else(|e| panic!("case {case}, {:?} {:?}: {e}", part.kind, part.device));
                }
            }
        }
    }

    /// Every prism has a positive size and real outlines, so the kernel gets no surprises.
    fn well_formed(s: &Solid) -> Result<(), String> {
        match s {
            Solid::Extrude { lo, hi, .. } if lo >= hi => Err(format!("prism from {lo} to {hi}")),
            // A lone outline running clockwise is a box drawn from right to left: a piece with no room.
            Solid::Extrude { axis: crate::csg::Axis::Z, contours, .. }
                if contours.len() == 1
                    && i_overlay::i_shape::float::area::Area::area(contours[0].as_slice()) <= 0.0 =>
            {
                Err("inside-out outline".into())
            }
            Solid::Extrude { contours, .. }
                if contours.is_empty()
                    || contours.iter().any(|c| c.len() < 3 || c.iter().flatten().any(|v| !v.is_finite())) =>
            {
                Err("broken outline".into())
            }
            Solid::Loft { rings } if rings.len() < 2 || rings.iter().flatten().flatten().any(|v| !v.is_finite()) => {
                Err("broken loft".into())
            }
            Solid::Union { children } => children.iter().try_for_each(well_formed),
            Solid::Difference { base, cut } => well_formed(base).and(cut.iter().try_for_each(well_formed)),
            Solid::Label { solid, .. } => well_formed(solid),
            _ => Ok(()),
        }
    }

    /// Every piece of geometry sits under a label, so any face of a part traces back to its code,
    /// and labels don't nest, since an outer one would take the inner one's place.
    fn traced(s: &Solid, labeled: bool) -> Result<(), String> {
        match s {
            Solid::Extrude { .. } | Solid::Loft { .. } if !labeled => Err("geometry without a label".into()),
            Solid::Label { name, .. } if labeled => Err(format!("label {name} inside another")),
            Solid::Label { solid, .. } => traced(solid, true),
            Solid::Union { children } => children.iter().try_for_each(|c| traced(c, labeled)),
            Solid::Difference { base, cut } => {
                traced(base, labeled).and(cut.iter().try_for_each(|c| traced(c, labeled)))
            }
            _ => Ok(()),
        }
    }
}
