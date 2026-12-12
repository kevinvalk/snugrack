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
            let z_collar = p.build.z_collar();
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
#[path = "rack_test.rs"]
mod tests;
