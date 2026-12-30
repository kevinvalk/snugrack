use super::{
    Bed, CORNER, EAR_HOLE, EAR_SLOT, Issue, PANEL_GAP, Panel, Part, PartKind, Project, RackEars, RackWidth, Solid, U,
    poly, rack_units,
};
use crate::mount::Profile;
use crate::project::RAIL_HOLES;
use serde::Serialize;
use tsify::Tsify;

const RAIL_GAP: f64 = 0.25;
const MIN_RADIUS: f64 = 0.5;

pub(super) fn slots(x: f64, units: u32) -> Vec<poly::Contour> {
    let [first, _, last] = RAIL_HOLES;
    let bottom = -(units as f64) * U / 2.0;
    let ys = (0..units).flat_map(|u| [first, last].map(|h| bottom + u as f64 * U + h));
    ys.map(|y| poly::stadium([x, y], EAR_HOLE + EAR_SLOT, EAR_HOLE)).collect()
}

#[derive(Clone, Copy, Debug, Serialize, Tsify)]
pub struct Bracket {
    pub thickness: f64,
    pub radius: f64,
    pub depth: f64,
    pub rib: f64,
    pub chamfer: f64,
}

impl Bracket {
    /// Only now do we know how far the widest row pushed the rails apart.
    pub(super) fn reinforce(&mut self, room: f64) {
        let reach = room - RAIL_GAP - self.thickness;
        self.chamfer = self.chamfer.min(reach);
        self.rib = self.rib.min(reach);
    }
}

impl RackEars {
    fn head_height(&self) -> f64 {
        if self.flat { self.head } else { 0.0 }
    }

    pub(super) fn clearance(&self, b: Bracket) -> f64 {
        // In a fitted rack allow one wall thickness for reinforcement before other rows add their width.
        let corner = if self.fdm { b.thickness.min(b.chamfer) } else { b.radius };
        b.thickness + corner.max(self.head_height()) + RAIL_GAP
    }

    /// Keep the measured pattern, screws and recess fixed. Only the stock and bend can give.
    pub(crate) fn fit(&self, profile: &Profile, project: &Project) -> Result<Bracket, Issue> {
        let size = profile.size;
        let (pad, width) = (self.pad_depth, self.pad_width);
        let height = rack_units(size.y) as f64 * U - PANEL_GAP;
        if self.thickness < 0.5 || (!self.fdm && self.radius < MIN_RADIUS) || size.x <= 0.0 {
            return Err(Issue::EarStock);
        }
        let bore = self.bore / 2.0;
        let sink = if self.flat { 0.0 } else { self.countersink / 2.0 };
        if bore < 0.5 {
            return Err(Issue::EarBore);
        }
        let head = self.head_height();
        if head < 0.0 {
            return Err(Issue::EarHead);
        }
        if !self.flat && sink < bore + 0.1 {
            return Err(Issue::EarSink { min: self.bore + 0.2 });
        }
        if pad != 0.0 && (pad < 0.1 || pad * 2.0 >= size.x) {
            return Err(Issue::EarPads);
        }
        let single = pad > 0.0 && self.pad_length != 0.0;
        // Keep half a millimeter on each side of the bore even at the tip of the chamfers.
        let min = self.bore + 1.0 + if self.fdm { 2.0 * pad } else { 0.0 };
        if pad > 0.0 && width < min {
            return Err(Issue::EarPadWidth { min });
        }
        // The cover hides both screw centers. Changing the pad length keeps it centered over the pair.
        let end = if pad == 0.0 {
            0.0
        } else if single {
            let min = self.pitch + self.bore + 1.0;
            if self.pad_length < min {
                return Err(Issue::EarPadLength { min });
            }
            let max = self.pad_length.min(width) / 2.0;
            if !(0.0..=max).contains(&self.pad_radius) {
                return Err(Issue::EarPadRadius { max });
            }
            (self.pad_length - self.pitch) / 2.0
        } else {
            // Older projects have one pad per hole, 2 mm longer than it is wide.
            width / 2.0 + 1.0
        };
        // Keep half a millimeter between seats, away from the inside corner and in from the top and bottom.
        let seat = bore.max(sink);
        let min = if single { seat } else { seat.max(end) } * 2.0 + 0.5;
        if self.pitch < min {
            return Err(Issue::EarPitch { min });
        }
        // A flat screw has no countersink to tell us its head width. Reserve twice the bore for the head.
        let head_radius = if self.fdm && self.flat { self.bore } else { seat };
        let half = head_radius.max(end);
        // A 90° seat needs a quarter millimeter of straight bore under it.
        let stock = (sink - bore + 0.25).max(0.5);
        let room = match project.rack {
            RackWidth::Fit => f64::INFINITY,
            rack => (rack.dimensions(project.rails).rail_opening - size.x) / 2.0,
        };
        let need = stock + head.max(MIN_RADIUS) + RAIL_GAP;
        if room + 1e-9 < need {
            return Err(Issue::EarClearance { need, room });
        }
        let (first, last) = (stock + MIN_RADIUS + half + 0.5, size.z - profile.face - half);
        if self.first < first || self.first + self.pitch > last {
            return Err(Issue::EarDepth { first, last });
        }
        let half_height = seat.max(if pad > 0.0 { width / 2.0 } else { 0.0 });
        let min = 2.0 * half_height + 0.5;
        if self.row_spacing != 0.0 && self.row_spacing < min {
            return Err(Issue::EarRows { min });
        }
        let max = (height.min(size.y) - self.row_spacing) / 2.0 - half_height - 0.5;
        if self.offset.abs() > max {
            return Err(Issue::EarOffset { max });
        }

        // Keep the preferred thickness before the radius. Round down only when limited by a measured surface.
        let rail = room - RAIL_GAP;
        let bend = rail.min(self.first - half - 0.5);
        let fit = |want: f64, min: f64, max: f64| {
            // Subtracting decimal dimensions can leave 1.30 just below the next hundredth.
            let max = max + 1e-9;
            let available = if want > max { (max * 100.0).floor() / 100.0 } else { want };
            available.max(min)
        };
        let thickness = fit(self.thickness, stock, (bend - MIN_RADIUS).min(rail - head));
        let radius = if self.fdm { 0.0 } else { fit(self.radius, MIN_RADIUS, bend - thickness) };
        let chamfer = if self.fdm { bend - thickness } else { 0.0 };
        // The inner slope needs as much height as it projects. Keep both rows and their screw heads accessible.
        let free = (height - self.row_spacing) / 2.0 - self.offset.abs() - head_radius - 0.5;
        let rib = if self.fdm && free >= thickness + 0.5 { free - thickness } else { 0.0 };
        // Leave the rear corner behind the last seat and end the stock on a whole millimeter.
        let depth = (self.first + self.pitch + half + CORNER).ceil();
        Ok(Bracket { thickness, radius, depth, rib, chamfer })
    }

    pub(super) fn pair(
        &self,
        bracket: Bracket,
        row: usize,
        [middle, front]: [f64; 2],
        units: u32,
        panel: Panel,
        width: f64,
    ) -> [Part; 2] {
        // In the STEP file X runs back from the case front, Y along its height and Z out from its side.
        // We turn one copy over about X. Only holes off the centerline make the two solids different.
        let Bracket { thickness: t, radius: r, depth, rib, chamfer } = bracket;
        let height = units as f64 * U - PANEL_GAP;
        let flange = (panel.width - width) / 2.0;
        let mut angle = vec![[0.0, 0.0], [depth, 0.0], [depth, t]];
        if self.fdm {
            angle.extend([[t + chamfer, t], [t, (panel.rail_opening - width) / 2.0 - RAIL_GAP]]);
        } else {
            angle.extend(poly::arc([t + r, t + r], r, -90.0, -90.0));
        }
        angle.extend([[t, flange], [0.0, flange]]);
        let body = Solid::through(vec![angle], (-height / 2.0, height / 2.0)).labeled("rack ear");
        let mut stock = vec![body];
        if rib > 0.0 {
            let ribs = [-1.0, 1.0].map(|side| {
                let edge = height / 2.0;
                let inner = edge - t;
                vec![[side * edge, t], [side * edge, t + rib], [side * inner, t + rib], [side * (inner - rib), t]]
            });
            stock.push(Solid::prism_x(ribs.into(), t, depth).labeled("arm ribs"));
        }
        // Both free ends match the corners of a printed panel.
        let corners = |end: f64| {
            [-1.0, 1.0].map(|side| {
                let x = end - CORNER;
                let y = side * (height / 2.0 - CORNER);
                let beyond = side * (height / 2.0 + 1.0);
                let mut cut = poly::arc([x, y], CORNER, 0.0, side * 90.0);
                cut.extend([[x, beyond], [end + 1.0, beyond], [end + 1.0, y]]);
                cut
            })
        };
        let through_flange = |mut contours: Vec<poly::Contour>| {
            for point in contours.iter_mut().flatten() {
                *point = [-point[1], point[0]];
            }
            Solid::prism_x(contours, -1.0, t + 1.0)
        };
        let rail = through_flange(slots((panel.hole_spacing - width) / 2.0, units)).labeled("ear slots");
        let flange = through_flange(corners(flange).into()).labeled("ear corners");
        let rear = Solid::prism_z(corners(depth).into(), -1.0, t + rib + 1.0).labeled("arm corners");
        let centers = [self.first, self.first + self.pitch];
        let (pad, h) = (self.pad_depth, self.pad_width / 2.0);
        let bore = self.bore / 2.0;
        [(PartKind::LeftEar, -1.0), (PartKind::RightEar, 1.0)].map(|(kind, side)| {
            // Even the sign of zero matters to the cache. Centered ears should build just once.
            let y = if self.offset == 0.0 { 0.0 } else { self.offset * side };
            let mut rows = vec![y - self.row_spacing / 2.0];
            if self.row_spacing > 0.0 {
                rows.push(y + self.row_spacing / 2.0);
            }
            let holes = rows.iter().flat_map(|&y| centers.map(|x| [x, y]));
            let mut add = stock.clone();
            let bottom = -pad - 1.0;
            if pad > 0.0 {
                let end = (self.pad_length - self.pitch) / 2.0;
                let (x0, x1) = (centers[0] - end, centers[1] + end);
                for &y in &rows {
                    let outlines = if self.pad_length > 0.0 {
                        vec![poly::rounded_rect(x0, y - h, x1, y + h, self.pad_radius)]
                    } else {
                        centers.map(|x| poly::stadium([x, y], self.pad_width + 2.0, self.pad_width)).into()
                    };
                    let island = Solid::prism_z(outlines, -pad, 0.0).labeled("recess pad");
                    if !self.fdm {
                        add.push(island);
                        continue;
                    }
                    // Either long edge can face the bed. Cut the pad alone so the ramps leave the arm flat.
                    let ramps = [-1.0, 1.0].map(|side| {
                        let edge = y + side * h;
                        vec![[edge + side, 1.0], [edge + side, bottom], [edge + side * bottom, bottom]]
                    });
                    let chamfers = Solid::prism_x(ramps.into(), -1.0, depth + 1.0).labeled("pad chamfers");
                    add.push(Solid::difference(island, vec![chamfers]));
                }
            }
            let mut cut = vec![rail.clone(), flange.clone(), rear.clone()];
            // Revolve both profiles so the STEP file has exact cylinders, including at the seam.
            let mut seat = vec![[0.0, bottom], [bore, bottom]];
            if self.flat {
                seat.push([bore, t + 1.0]);
            } else {
                let sink = self.countersink / 2.0;
                seat.extend([[bore, t - (sink - bore)], [sink + 1.0, t + 1.0]]);
            }
            seat.push([0.0, t + 1.0]);
            cut.extend(holes.map(|at| Solid::Revolve { contour: seat.clone(), at }.labeled("device hole")));
            let solid = Solid::difference(Solid::union(add), cut);
            let origin = [side * width / 2.0, middle, front];
            let bed = if self.fdm { Bed::Side } else { Bed::Mill };
            Part { row, kind, device: Some(0), bed, origin, solid, holes: None }
        })
    }
}
