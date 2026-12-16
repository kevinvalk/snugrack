//! The rack: rows from the top down, each a faceplate with its devices side by side, and a cage per device. A
//! faceplate prints in pieces clipped together on the back: split, one per device, or else as few as fit the bed; and
//! a bolted-on ear as one of its own.

use std::collections::HashMap;
use std::rc::Rc;

use glam::{DMat4, DVec3};
use serde::Serialize;
use tsify::Tsify;

use crate::Device;
use crate::csg::Solid;
use crate::mount::{DeviceFit, EPS, Module, ROUND};
use crate::poly;
use crate::project::{Align, Blank, Panel, Project, RackWidth, Row, Side, U};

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
/// Neighboring pieces join without tools, for good: a seam only ever joins the two pieces made for it. Each has a rib
/// along the seam behind the plate, a wall thick and DEPTH deep, shallow so the clip on it stays stiff, chamfered ROOT
/// into the plate, where it would break. Beside each rib a keeper, a wall that leans, makes a slot, which runs from
/// the panel's bottom up to a wall STOP tall across its top. A clip slides up over both ribs from the bottom, its arms
/// filling the slots less SLIDE all round, except where they lie on the ribs: its channel is SQUEEZE narrower than the
/// two, so its arms press the seam shut. Leaning with the keepers, each arm is ARM thick at its back and SLANT more at
/// its end, so the clip can't come off backwards. Its lower end is closed, ARM tall, and the ribs start on it; near
/// the top a catch NUB high on each rib, a ramp leaning RAMP from the rib's face below and a face leaning HOLD above,
/// snaps into a groove in each arm that's SLIDE bigger but on that face, which it holds the clip by: so both pieces
/// stand on the clip's end, and their edges line up. The clip's top stops SLIDE short of the wall. Its back is ARM
/// thick, PLAY behind the ribs', and the ribs' lower ends are chamfered LEAD, so it finds its way on. The clip prints
/// lying on its back, so it slides along its layers rather than over them, as it would standing; its arms then bend
/// across them, which they do once. All of the joint leans DRAFT per millimeter back from the plate at the panel's top
/// and bottom, from the plate's front, so none of it stands past the panel there.
const DEPTH: f64 = 8.0;
const ARM: f64 = 3.0;
const SQUEEZE: f64 = 0.2;
const PLAY: f64 = 0.3;
const NUB: f64 = 0.3;
const RAMP: f64 = 30.0;
const HOLD: f64 = 60.0;
const LEAD: f64 = 1.0;
const SLANT: f64 = 1.5;
const ROOT: f64 = 1.0;
const STOP: f64 = 5.0;
const SLIDE: f64 = 0.2;
const DRAFT: f64 = 0.05;
/// The seam's tongue: how far it reaches past the joint face, and the gap its groove leaves.
const TONGUE: f64 = 1.5;
const TONGUE_GAP: f64 = 0.2;
/// Room beside a collar at a row's end that neither clips on nor has an ear in its piece.
const MARGIN: f64 = 8.0;
/// How far from the rack, and from each other, devices left out of their row show.
const ASIDE: f64 = 20.0;
/// How much taller than its units a device standing on its own may be: models have feet, and makers round.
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
    /// The device a cage or a faceplate piece belongs to, by its index in the row: of a piece several share, the first,
    /// but none where it's the row's only one.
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
    /// What holds a joint shut, by the device right of it, if any.
    Clip,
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
    /// rails, or standing on its own, wider than the rail opening, so it's left out.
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
    /// The part fits the printer's bed no way, not even turned on it or across it: its size as it prints, across, along
    /// and up from the bed, and the bed's.
    /// Which of its ends, left and right, run on to the panel's edge, as a rack ear that's part of the piece does; and
    /// what of it could go to make it smaller: room round its device, spread out or for cables, or of an ear, the
    /// room between it and the devices.
    TooBig {
        part: PartKind,
        size: [f64; 3],
        bed: [f64; 3],
        ears: [bool; 2],
        room: f64,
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
    /// between the ears or the rails; with a device standing on its own, its width and the rail opening.
    pub width: f64,
    pub room: f64,
    /// What's left of the room, from left to right: before the first device, between each two, and
    /// after the last. Empty for an empty row, and one with a device standing on its own.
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
    /// The back of a blank faceplate, or posts on it where there's room for cables in front (see
    /// [`crate::project::Blank`]).
    Blank,
}

/// Room either side of a joint, behind the panel, where a collar may start: its rib, the clip's arm, its slide and half
/// of the keeper, whose other half reaches on into the collar's wall to be one with it.
fn joint_room(wall: f64) -> f64 {
    1.5 * wall + ARM + SLANT + SLIDE
}

/// What an end of a row keeps clear of its rail, behind the panel: a bolted-on ear's joint, keeper and all, or a gap.
fn inset(side: Side, wall: f64) -> f64 {
    match side {
        Side::BoltedEar => joint_room(wall) + wall / 2.0,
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
    // What each row needs, laid out between rails too far apart to matter: a panel its devices and its ends' room
    // either side, a device standing on its own its width.
    let roomy = layout(RackWidth::Custom { rail_opening: 1e5 });
    if roomy.rows.iter().all(|r| r.width == 0.0) {
        return layout(RackWidth::Inch10);
    }
    let need = roomy.rows.iter().zip(&p.rows).map(|(r, row)| match row.racked {
        true => r.width,
        false => r.width + inset(row.left, p.build.wall) + inset(row.right, p.build.wall),
    });
    let need = need.fold(0.0, f64::max) + 0.01;
    // Rails up to a centimeter narrower than a 19" rack's are a 19" rack: a few millimeters off standard buys nothing
    // and makes a rack that a millimeter off in the build or the measuring won't take.
    let inch19 = RackWidth::Inch19.dimensions().rail_opening;
    layout(if (inch19 - 10.0..=inch19).contains(&need) {
        RackWidth::Inch19
    } else {
        RackWidth::Custom { rail_opening: need }
    })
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

/// The design in a rack this wide, from the models by id.
fn layout(p: &Project, models: &HashMap<String, Device>, rack: RackWidth) -> Assembly {
    let panel = rack.dimensions();
    let (half, hole_x, rails) = (panel.width / 2.0, panel.hole_spacing / 2.0, panel.rail_opening);
    let (mut parts, mut warnings, mut rows) = (Vec::new(), Vec::new(), Vec::new());
    let mut top = 0.0;
    let room = |id: &String| p.blanks.iter().find(|b| &b.model == id).map(Blank::room);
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
        // A device standing on its own takes as many whole units as it's tall: centered, on its units' bottom, with
        // its front at the panel's. Nothing is printed for it.
        if row.racked {
            let device = row.devices.first().map(|id| (id, models.get(id)));
            let size = device.and_then(|(_, d)| d).map_or(DVec3::ZERO, |d| d.profile.size);
            let units = ((size.y - UNIT_SLACK) / U).ceil().max(1.0) as u32;
            top -= units as f64 * U;
            let mut devices = vec![None; row.devices.len()];
            match device {
                Some((id, None)) => warn(Some(0), Issue::MissingModel { id: id.clone() }),
                Some(_) if size.x > rails => warn(Some(0), Issue::TooWide { width: size.x, room: rails }),
                Some((_, Some(d))) => {
                    devices[0] = Some(report(d, size, [0.0; 2], Front::Flush, None, DVec3::new(0.0, top, 0.0)))
                }
                None => {}
            }
            let aside = vec![None; row.devices.len()];
            rows.push(RowReport { devices, aside, width: size.x, room: rails, gaps: Vec::new(), units });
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
        // Where devices may go: up to 2 mm short of the ear's slots on an ear's side, to the panel's
        // edge otherwise, and with everything behind the panel between the rails, a clipped-on ear's
        // rib and clip included.
        let limit = |side: Side| {
            let panel = if ear(side) { hole_x - EAR_HOLE / 2.0 - EAR_SLOT / 2.0 - 2.0 } else { half };
            panel.min(rails / 2.0 - inset(side, p.build.wall))
        };
        let (lo, hi) = (-limit(row.left), limit(row.right));
        // Each device's room left and right of its collar: between two devices a joint's, whether or not one goes
        // there, so that where the joints go moves nothing, and the row is laid out the same for any bed, split or
        // not. At the row's ends, a joint's where one clips on, none by an ear that's part of the piece, as the collar
        // may come right up to the rail, and a margin otherwise.
        let joint = joint_room(p.build.wall);
        let collar_room = |side: Side, end: bool| {
            if !end || ribbed(side) {
                joint
            } else if side == Side::Ear {
                0.0
            } else {
                MARGIN
            }
        };
        let rooms = |n: usize| (0..n).map(move |k| (collar_room(row.left, k == 0), collar_room(row.right, k + 1 == n)));
        let width = |fitted: &[(usize, &Device, Rc<DeviceFit>)]| -> f64 {
            let rooms = fitted.iter().zip(rooms(fitted.len()));
            rooms.map(|((_, _, f), (l, r))| l + f.reach().iter().sum::<f64>() + r).sum()
        };
        // Devices go in in order, as long as they fit. A device's width counts the room beside its collar, not just
        // its cage.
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
        let mut modules: Vec<(usize, f64, Module)> = Vec::new();
        for (k, ((i, _, f), (l, r))) in fitted.iter().zip(rooms(n)).enumerate() {
            let x0 = *edges.last().unwrap() + if k > 0 { spread } else { 0.0 };
            let m = f.module(height);
            if let Some(issue) = m.issue.clone() {
                warn(Some(*i), issue);
            }
            let [left, right] = f.reach();
            modules.push((*i, x0 + l + left, m));
            edges.push(x0 + l + left + right + r);
        }

        let (first, last) = (edges[0], *edges.last().unwrap());
        let gaps = if n == 0 { Vec::new() } else { [vec![first - lo], vec![spread; n - 1], vec![hi - last]].concat() };

        // Where the piece of the a-th to the b-th device, b not included, runs across: an ear that's part of the row
        // takes the end piece on to the panel's edge. How big it prints, front down: as wide as that, as tall as the
        // panel, and as high as its collars, or its joints' ribs, stand off its plate.
        let to_edge = |side: Side, x: f64, edge: f64| if side == Side::Ear { edge } else { x };
        let extent = |a: usize, b: usize| {
            let x0 = if a == 0 { to_edge(row.left, first, -half) } else { edges[a] };
            (x0, if b == n { to_edge(row.right, last, half) } else { edges[b] })
        };
        let (t, bed) = (p.build.plate, p.build.bed);
        let printed = |(x0, x1): (f64, f64), collars: bool, ribs: bool, posts: f64| {
            let up = |on: bool, by: f64| if on { by } else { 0.0 };
            [x1 - x0, height, t + up(collars, p.build.collar_depth).max(up(ribs, DEPTH)).max(posts)]
        };
        // How far the tallest posts of a run of modules stand off the plate.
        let posts = |of: &mut dyn Iterator<Item = &Module>| of.map(|m| m.posts).fold(0.0, f64::max);
        // Which ends of the piece of the a-th to the b-th device have a joint: where it meets another piece, and where
        // the row's ends clip on.
        let joints = |a: usize, b: usize| (a > 0 || ribbed(row.left), b < n || ribbed(row.right));
        // Which devices start a piece: split, each; otherwise the next that wouldn't fit the bed on the piece before.
        let mut firsts = vec![0];
        for k in 1..n {
            let a = *firsts.last().unwrap();
            let (rib_l, rib_r) = joints(a, k + 1);
            let tallest = posts(&mut modules.iter().filter(|(i, ..)| (a..=k).contains(i)).map(|(.., m)| m));
            if p.build.split || !fits(printed(extent(a, k + 1), true, rib_l || rib_r, tallest), bed) {
                firsts.push(k);
            }
        }

        // Faceplate pieces: (kind, device, x0, x1, rib left, rib right, room), each with a joint where it meets the
        // next, and where the row's ends clip on. A piece shared by devices is its first's, which tells it from the
        // row's other pieces, but the row's only one is the row's. A bolted-on ear is a piece of its own. The room is
        // what of its width could go to make it smaller: the spare width its devices are spread out by, and their
        // room for cables left and right; of an ear, the room between it and the devices.
        let mut pieces = Vec::new();
        if modules.is_empty() {
            pieces.push((PartKind::Faceplate, None, -half, half, false, false, 0.0));
        } else {
            for (j, &a) in firsts.iter().enumerate() {
                let b = firsts.get(j + 1).copied().unwrap_or(n);
                let (x0, x1) = extent(a, b);
                let device = (b - a == 1 || firsts.len() > 1).then_some(modules[a].0);
                let (rib_l, rib_r) = joints(a, b);
                let spread = spread * (b - a - usize::from(a == 0)) as f64;
                let cables = modules[a..b].iter().map(|(i, ..)| room(&row.devices[*i]).map_or(0.0, |r| r[2] + r[3]));
                let room = spread + cables.sum::<f64>();
                pieces.push((PartKind::Faceplate, device, x0, x1, rib_l, rib_r, room));
            }
            if row.left == Side::BoltedEar {
                pieces.push((PartKind::LeftEar, None, -half, first, false, true, first - lo));
            }
            if row.right == Side::BoltedEar {
                pieces.push((PartKind::RightEar, None, last, half, true, false, hi - last));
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

        // Each device's cable holes, where it sits: across in the rack, up in the row, and how big round. All of one
        // stays between the rails: past them it opens onto a rail, where no cable passes. Not `clamp`, which panics
        // on a hole wider than the rails.
        let cables: Vec<(f64, f64, f64)> = modules
            .iter()
            .flat_map(|(i, x, m)| {
                let its = p.holes.iter().filter(|h| h.model == row.devices[*i] && h.diameter > 0.0);
                its.map(move |h| {
                    let r = h.diameter / 2.0;
                    ((x + h.x).max(r - rails / 2.0).min(rails / 2.0 - r), m.shift.y + h.y, r)
                })
            })
            .collect();
        // A part that fits the bed no way is a problem of its device's, or of the row's. An empty row is one plate,
        // which we don't check: as pieces, they'd have no device to tell them apart by, and the app tells parts apart
        // by their row, kind and device.
        let empty = modules.is_empty();
        let mut check = |part: PartKind, device: Option<usize>, size: [f64; 3], ears: [bool; 2], room: f64| {
            if !fits(size, bed) && !empty {
                warn(device, Issue::TooBig { part, size, bed, ears, room });
            }
        };
        // Every joint in the row has the same clip.
        let joint_clip = pieces.iter().any(|piece| piece.5).then(|| clip(p, (y0, y1)));
        if let Some((_, size)) = joint_clip {
            check(PartKind::Clip, None, size, [false; 2], 0.0);
        }
        for (kind, device, x0, x1, rib_l, rib_r, room) in pieces {
            let mine: Vec<&(usize, f64, Module)> = modules.iter().filter(|(_, x, _)| *x > x0 && *x < x1).collect();
            let alone = if let [(i, ..)] = mine[..] { Some(*i) } else { None };
            let ears = [row.left == Side::Ear && x0 == -half, row.right == Side::Ear && x1 == half];
            let tallest = posts(&mut mine.iter().map(|(.., m)| m));
            check(kind, alone, printed((x0, x1), !mine.is_empty(), rib_l || rib_r, tallest), ears, room);
            // Each joint's clip goes with the piece left of it.
            let clip = joint_clip.as_ref().filter(|_| rib_r).map(|(solid, _)| {
                let device = modules.iter().find(|(_, x, _)| *x > x1).map(|(i, ..)| *i);
                let solid = solid.clone();
                Part { row: r, kind: PartKind::Clip, device, bed: Face::Back, origin: [x1, middle], solid, holes: None }
            });
            // The piece's own frame starts at its first device's middle, which that device's mount is built about,
            // or without one at its joint. What's in it is placed to 1/1024 mm, a step a float holds exactly,
            // so that the same piece elsewhere in the rack comes out the same to the last digit.
            let origin = mine.first().map_or(if rib_r { x1 } else { x0 }, |(_, x, _)| *x);
            let local = |x: f64| ((x - origin) * 1024.0).round() / 1024.0;
            let slots = [(-hole_x, row.left), (hole_x, row.right)].map(|(x, side)| (ear(side) && x > x0 && x < x1, x));
            let (reach0, reach1) = (x0 - TONGUE, x1 + TONGUE);
            // How far out bare plate beside the end collars may take a web: as far as a device may go, a millimeter
            // short of the piece's edge; beside a joint, as far as the clip's way.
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
            let across = |shapes: &poly::Shapes, by: f64| -> poly::Shapes {
                shapes.iter().map(|shape| poly::translate(&vec![shape.clone()], by, 0.0)).collect()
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
                let (x, unit_bottom) = (local(x), y0 - PANEL_GAP / 2.0);
                let ys = (0..units).flat_map(|u| EAR_HOLES.map(|h| unit_bottom + u as f64 * U + h));
                let slots = ys.map(|y| poly::stadium(x - EAR_SLOT / 2.0, x + EAR_SLOT / 2.0, y, EAR_HOLE / 2.0));
                cut.push(Solid::prism_z(slots.collect(), -t - 1.0, 1.0).labeled("ear slots"));
            }
            let z_collar = p.build.z_collar();
            // Webs from each collar's sides to what's beside them: the next collar, or bare plate.
            let insides: Vec<[f64; 2]> = mine.iter().map(|(_, x, m)| m.inside.map(|i| i + local(*x))).collect();
            let mut spans = Vec::new();
            if let (Some(first), Some(last)) = (insides.first(), insides.last()) {
                let n = insides.len();
                spans.push([End::Bare(bare.0), End::Collar(0, first[0])]);
                let between = |k: usize| [End::Collar(k - 1, insides[k - 1][1]), End::Collar(k, insides[k][0])];
                spans.extend((1..n).map(between));
                spans.push([End::Collar(n - 1, last[1]), End::Bare(bare.1)]);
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
            // Holes go straight through all of the piece, collar, ribs, posts and a tongue reaching past its edge too.
            let reached = cables.iter().filter(|(x, _, r)| x + r > reach0 && x - r < reach1);
            let holes: Vec<_> =
                reached.map(|&(x, y, r)| poly::arc([local(x), y], r, 0.0, 360.0)[1..].to_vec()).collect();
            let through = z_collar.min(-t - tallest) - 1.0;
            let holes = (!holes.is_empty()).then(|| Solid::prism_z(holes, through, 1.0).labeled("cable holes"));
            let solid = Solid::difference(Solid::union(add), cut);
            parts.push(Part { row: r, kind, device, bed: Face::Front, origin: [origin, middle], solid, holes });
            parts.extend(clip);
        }
        for (i, x, m) in modules {
            let (kind, device) = (PartKind::Cage, Some(i));
            let room = room(&row.devices[i]).map_or(0.0, |r| r.iter().sum());
            check(kind, device, m.print, [false; 2], room);
            parts.push(Part { row: r, kind, device, bed: Face::Back, origin: [x, middle], solid: m.cage, holes: None });
        }
    }
    Assembly { parts, warnings, rows, panel }
}

/// One end of a web: the side of a collar facing it, with where that collar's inside lies, or on bare plate.
enum End {
    Collar(usize, f64),
    Bare(f64),
}

/// Webs across a gap beside a collar, between its `ends`, in a row from y0 to y1: WEB thick, WEB_HEIGHT off the plate,
/// or less on a shallower collar, their middles WEB_IN in from the row's top and bottom, so they sit the same on every
/// device. Where a collar doesn't reach that far with room for a web's fillets, both move in together; and they stay
/// clear of each other, or there are none. They take a collar's bending, as the cage pushes and pulls, on to what's beside it. Each
/// reaches into the plate and each collar's wall, one with all of them, and meets a collar's side in fillets, however
/// that side runs: straight, or round a curve.
fn webs(collars: &[poly::Shapes], ends: [End; 2], (y0, y1): (f64, f64), t: f64, depth: f64) -> Vec<Solid> {
    // On a side that leans, the fillet on its sharper side runs on further along it: up to three rounds, at 45 degrees.
    let fillets = 3.0 * ROUND;
    let middle = (y0 + y1) / 2.0;
    let mut from = (y1 - y0) / 2.0 - WEB_IN;
    // Per end: where the web's bare stretch ends and where it runs to; at a collar, the strip of its wall the web's
    // fillets end in, from SINK to at most a millimeter in from its outside, and what's further in.
    let mut sides = Vec::new();
    for (i, end) in ends.into_iter().enumerate() {
        sides.push(match end {
            End::Bare(x) => (x, x, None),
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
    if f1 - f0 < 2.0 * ROUND + 1.0 || gap < 1.0 {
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

/// A joint across, in how far from its seam things are at a height z: its plate `t` thick and the ribs' `back`.
struct Joint {
    t: f64,
    wall: f64,
    back: f64,
}

impl Joint {
    fn new(p: &Project) -> Joint {
        Joint { t: p.build.plate, wall: p.build.wall, back: -p.build.plate - DEPTH }
    }

    /// How thick a clip's arm is.
    fn arm(&self, z: f64) -> f64 {
        ARM + SLANT * (z - self.back) / (-self.t - self.back)
    }

    /// The keeper's face, past the rib, the arm and its slide.
    fn keeper(&self, z: f64) -> f64 {
        self.wall + self.arm(z) + SLIDE
    }

    /// The slot beside a rib, (distance from the seam, z), from its plate to a millimeter behind the clip's back: the
    /// rib's face, but SLIDE nearer, then its chamfer, the plate, the keeper's chamfer and its face, and on behind.
    fn slot(&self) -> poly::Contour {
        let (t, wall, root, end) = (self.t, self.wall, -self.t - ROOT, self.back - PLAY - ARM - 1.0);
        let face = self.keeper(self.back);
        let heel = self.keeper(-t) - ROOT;
        let at = [[wall - SLIDE, end], [wall - SLIDE, root - SLIDE], [wall + ROOT, -t], [heel, -t]];
        poly::counterclockwise([&at[..], &[[self.keeper(root), root], [face, self.back], [face, end]]].concat())
    }

    /// Where along a rib that ends at y1 its catch's tip is, and up to which height: the clip's last three millimeters
    /// ride over it, its arms' outer half, which bends most.
    fn nub(&self, y1: f64) -> (f64, f64) {
        (y1 - STOP - 3.0, -self.t - DEPTH / 2.0)
    }

    /// What a joint about its seam loses at the panel's top and bottom, from y0 to y1: from the plate's front on, as
    /// far as the clip's back and either side a millimeter past its keepers. From the front, and not from the plate's
    /// back, where the joint starts: the ends of the joint and of the plate behind it are one face then, which the
    /// rounds of the keepers' corners can end on, where they couldn't on two meeting almost flat.
    fn draft(&self, (y0, y1): (f64, f64)) -> Solid {
        let far = self.back - PLAY - ARM - 1.0;
        let end = |(y, out): (f64, f64)| {
            let at = |z: f64| [y + out * DRAFT * z, z];
            poly::counterclockwise(vec![at(1.0), [y + out, 1.0], [y + out, far], at(far)])
        };
        let wide = self.keeper(-self.t) + self.wall + 1.0;
        Solid::prism_x([(y0, -1.0), (y1, 1.0)].map(end).to_vec(), -wide, wide).labeled("joint draft")
    }
}

/// A catch `h` high on a face along y at x = `face`, standing out towards `out` (1 or -1), its tip at y = `c`: a ramp
/// leaning RAMP from the face below the tip and a face leaning HOLD above it, rounded NUB where it turns, on a block a
/// millimeter deep behind the face.
fn catch(face: f64, out: f64, c: f64, h: f64) -> poly::Contour {
    let run = |lean: f64| h / lean.to_radians().tan();
    let (below, above) = (c - run(RAMP), c + run(HOLD));
    let corners = [
        [face - 1.0, below - 1.0],
        [face, below - 1.0],
        [face, below],
        [face + h, c],
        [face, above],
        [face, above + 1.0],
        [face - 1.0, above + 1.0],
    ];
    // The rounds end on the face to the last digit, which a cosine wouldn't leave them.
    let on = |x: f64| if (x - face).abs() < 1e-9 { face } else { x };
    poly::counterclockwise(
        poly::fillet(&corners, NUB).into_iter().map(|[x, y]| [face + out * (on(x) - face), y]).collect(),
    )
}

/// A joint's clip, about its seam at x = 0, in a row from y0 to y1: a U over both ribs, closed at its lower end, up to
/// SLIDE short of their stop, each arm its slot shrunk by SLIDE but on the rib's face, which it lies on, and in by
/// SQUEEZE / 2, which the ribs push back; its back behind theirs. Each arm has a groove its rib's catch snaps into.
/// With how big it prints, on its back: across, along and up.
fn clip(p: &Project, (y0, y1): (f64, f64)) -> (Solid, [f64; 3]) {
    let j = Joint::new(p);
    let (inner, back) = (j.back - PLAY, j.back - PLAY - ARM);
    let inside = j.wall - SQUEEZE / 2.0;
    let arm = poly::inset(&j.slot(), SLIDE);
    let arms = [-1.0, 1.0].map(|side| {
        let c = arm.iter().map(|&[d, z]| [z, side * (d - SQUEEZE / 2.0)]).collect();
        vec![vec![poly::counterclockwise(c)]]
    });
    let behind = poly::rect(back - 1.0, -inside - 1.0, inner, inside + 1.0);
    let u = poly::intersection(
        &poly::union(&poly::union(&arms[0], &arms[1]), &behind),
        &poly::rect(back, -100.0, 0.0, 100.0),
    );
    // The end the ribs stand on: from the middle of its back to as near the plate as its arms come, one face with
    // theirs, and into the middle of each arm.
    let reach = j.wall + ARM / 2.0;
    let end = poly::rect(inner - ARM / 2.0, -reach, -j.t - SLIDE, reach);
    // Each groove is a catch SLIDE higher, moved down until its upper face lies on its catch's, which holds it.
    let (y, top) = j.nub(y1);
    let y = y - SLIDE / HOLD.to_radians().tan();
    let grooves = [-1.0, 1.0].map(|out| catch(out * inside, out, y, NUB + SLIDE)).to_vec();
    let body = Solid::union(vec![
        Solid::prism_y(u.concat(), y0, y1 - STOP - SLIDE).labeled("clip"),
        Solid::prism_y(end.concat(), y0, y0 + ARM).labeled("clip end"),
    ]);
    let grooves = Solid::prism_z(grooves, top - SLIDE, -j.t + 1.0).labeled("clip grooves");
    let (lo, hi) = poly::bounds(&u).unwrap_or_default();
    let size = [hi[1] - lo[1], y1 - STOP - SLIDE - y0, hi[0] - lo[0]];
    (Solid::difference(body, vec![grooves, j.draft((y0, y1))]), size)
}

/// What a joint at a piece's left or right edge adds and cuts, in a row from y0 to y1: its rib, from the clip's end
/// up, with its catch and its lower end chamfered, its keeper and the stop across both at the top, all drafted at
/// the panel's top and bottom, and the keeper rounded into the `collars` where it comes out of their walls; and on
/// the right the tongue, on the left the groove.
fn seam(
    p: &Project,
    (y0, y1): (f64, f64),
    edge: f64,
    right: bool,
    collars: &[poly::Shapes],
) -> (Vec<Solid>, Vec<Solid>) {
    let j = Joint::new(p);
    let (t, wall, back) = (j.t, j.wall, j.back);
    let (mut add, mut cut) = (Vec::new(), Vec::new());
    // From the joint face into the piece; a profile across, (depth, z), as the kernel takes one along y.
    let into = if right { -1.0 } else { 1.0 };
    let x = |d: f64| edge + into * d;
    let across = |c: Vec<poly::P2>| poly::counterclockwise(c.into_iter().map(|[d, z]| [z, x(d)]).collect());
    let (top, root) = (-t + EPS, -t - ROOT);
    let rib = vec![[0.0, top], [0.0, back], [wall, back], [wall, root], [wall + ROOT, -t], [wall + ROOT, top]];
    let heel = j.keeper(-t) - ROOT;
    let far = j.keeper(-t) + wall;
    let keeper = vec![[heel, top], [heel, -t], [j.keeper(root), root], [j.keeper(back), back], [far, back], [far, top]];
    let floor = y0 + ARM;
    add.push(Solid::prism_y(vec![across(rib)], floor, y1).labeled("joint rib"));
    add.push(Solid::prism_y(vec![across(keeper)], y0, y1).labeled("joint keeper"));
    let room = joint_room(wall);
    let stop = poly::rect(x(0.0).min(x(room)), y1 - STOP, x(0.0).max(x(room)), y1).concat();
    add.push(Solid::prism_z(stop, back, top).labeled("joint stop"));
    let (y, high) = j.nub(y1);
    add.push(Solid::prism_z(vec![catch(x(wall), into, y, NUB)], high, top).labeled("joint nub"));
    // The keeper's outer half lies in the wall of a collar beside it: where it comes out, rounds join the two, from
    // both sunk SINK, so that they cross their faces rather than run on along them, as a web's do, and not into the
    // collar further in than a quarter wall, short of its hollow.
    let zone = |a: f64, b: f64| poly::rect(x(a).min(x(b)), y0, x(a).max(x(b)), y1);
    let keeper = zone(far - wall, far - SINK);
    let near = collars.iter().filter(|c| !poly::intersection(c, &zone(far, far + ROUND)).is_empty());
    let near = near.fold(Vec::new(), |all, c| poly::union(&all, c));
    if !near.is_empty() {
        let sunk = poly::union(&keeper, &poly::offset(&near, -SINK));
        let reach = poly::intersection(&poly::closed(&sunk, ROUND), &zone(far - wall / 2.0, far + 3.0 * ROUND));
        let rounds = poly::difference(&reach, &poly::offset(&near, -wall / 4.0));
        let rounds = rounds.into_iter().filter(|shape| !poly::intersection(&vec![shape.clone()], &keeper).is_empty());
        add.push(Solid::prism_z(rounds.flatten().collect(), back, top).labeled("keeper rounds"));
    }
    add = vec![Solid::difference(Solid::union(add), vec![j.draft((y0, y1)).across(edge)])];
    // The lead the clip finds its way on by, as far down as the rib's root.
    let lead = vec![[wall - LEAD - 1.0, floor - 1.0], [wall + 1.0, floor + LEAD + 1.0], [wall + 1.0, floor - 1.0]];
    let lead = poly::counterclockwise(lead.into_iter().map(|[d, y]| [x(d), y]).collect());
    cut.push(Solid::prism_z(vec![lead], back - 1.0, root).labeled("joint lead"));
    // The tongue and its groove stop short of the plate's corners, blind as the slot is at the top.
    let (ty0, ty1) = (y0 + CORNER + 1.0, y1 - CORNER - 1.0);
    let at = |z: f64, c: poly::Contour| -> Vec<[f64; 3]> { c.into_iter().map(|[x, y]| [x, y, z]).collect() };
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
        .map(|(z, out)| at(z, poly::sided_rect(edge - 4.0, ty0 - g, edge + out, ty1 + g, 0.0, ROUND + g)));
    if right {
        add.push(Solid::loft(rings.collect()).labeled("tongue"));
    } else {
        cut.push(Solid::loft(rings.collect()).labeled("groove"));
    }
    (add, cut)
}

#[cfg(test)]
#[path = "rack_test.rs"]
mod tests;
