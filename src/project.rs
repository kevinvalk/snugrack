//! What the user designs: a rack of rows, each holding devices side by side, or one device with its own rack
//! ears. Millimeters throughout.

use serde::{Deserialize, Serialize};
use tsify::Tsify;

/// One rack unit (EIA-310).
pub const U: f64 = 44.45;
/// EIA-310 hole centers measured from either end of a unit.
pub const RAIL_HOLES: [f64; 3] = [6.35, U / 2.0, U - 6.35];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub rack: RackWidth,
    pub rails: Rails,
    /// Top to bottom.
    pub rows: Vec<Row>,
    pub fit: Fit,
    pub build: Build,
    /// Cable holes through the faceplate, each with the device it's for.
    pub holes: Vec<Hole>,
    /// Devices behind a blank faceplate, such as power supplies, with room in their cages for their cables.
    pub blanks: Vec<Blank>,
    /// Brackets for devices mounted directly between the rails.
    pub ears: Vec<RackEars>,
    /// Devices' own settings, over the project's.
    pub overrides: Vec<Override>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum RackWidth {
    Inch19,
    /// 10" racks vary by vendor; these are the common values.
    Inch10,
    /// As wide as the widest row needs, narrower than 10" or wider than 19".
    Fit,
    /// Only the measurement we took stays fixed when we change the rails.
    Custom {
        rail_opening: f64,
    },
    Outside {
        width: f64,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Tsify)]
pub struct Rails {
    pub width: f64,
    pub full: bool,
}

/// A 19" rack's panel width, hole spacing and rail opening.
const INCH19: [f64; 3] = [482.6, 465.1, 450.85];

/// A rack's panel width (the ears included), the spacing of its left and right holes, and its rail opening.
#[derive(Clone, Copy, Debug, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct Panel {
    pub width: f64,
    pub overall_width: f64,
    pub hole_spacing: f64,
    pub rail_opening: f64,
    pub unit: f64,
    pub hole_offsets: [f64; 3],
}

impl RackWidth {
    pub fn dimensions(self, rails: Rails) -> Panel {
        let custom = |opening: f64| INCH19.map(|d| d - INCH19[2] + opening);
        let [standard, hole_spacing, rail_opening] = match self {
            RackWidth::Inch19 | RackWidth::Fit => INCH19,
            RackWidth::Inch10 => [254.0, 236.525, 222.25],
            RackWidth::Custom { rail_opening } => custom(rail_opening),
            RackWidth::Outside { width } => custom(width - 2.0 * rails.width),
        };
        // Covering the rails adds stock only outside the slots. Everything behind the panel keeps its clearance.
        let overall_width = rail_opening + 2.0 * rails.width;
        let width = if rails.full { overall_width } else { standard };
        Panel { width, overall_width, hole_spacing, rail_opening, unit: U, hole_offsets: RAIL_HOLES }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub units: u32,
    pub left: Side,
    pub right: Side,
    /// Where the devices sit when they leave room over.
    pub align: Align,
    /// Model ids, left to right.
    pub devices: Vec<String>,
    /// Its one device takes as many units as it's tall, on existing ears or a pair we make for it.
    pub racked: bool,
}

/// Two holes per row, measured from the front face and up from mid-height.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct RackEars {
    pub model: String,
    pub enabled: bool,
    #[serde(default)]
    pub fdm: bool,
    pub thickness: f64,
    pub radius: f64,
    pub first: f64,
    pub pitch: f64,
    /// Zero keeps the single row used by earlier racks.
    #[serde(default)]
    pub row_spacing: f64,
    pub offset: f64,
    pub bore: f64,
    /// Keep both head measurements when switching seats. Older racks used a zero countersink for flat seats.
    #[serde(default)]
    pub flat: bool,
    pub countersink: f64,
    /// How far a flat seat's screw head stands proud.
    pub head: f64,
    /// Pads reach into recesses under the side covers. Zero depth for flat sides.
    pub pad_depth: f64,
    pub pad_width: f64,
    /// One pad spans both holes in each row. Zero gives each hole a separate pad.
    #[serde(default)]
    pub pad_length: f64,
    #[serde(default)]
    pub pad_radius: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct Hole {
    /// The device's model, by id: the hole goes wherever it does.
    pub model: String,
    /// Its center in the device's frame: across from the device's middle, to the right, and up from its bottom.
    pub x: f64,
    pub y: f64,
    /// Overall dimensions. Equal sides give a circle, unequal sides a slot with round ends.
    pub width: f64,
    pub height: f64,
}

/// A device behind a blank faceplate, such as a power supply, with room in its cage for its cables: their plugs,
/// their bends and what's spare of them. They leave through the cage's openings and its open back.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct Blank {
    /// The device's model, by id.
    pub model: String,
    /// In front of the device, which then sits that far behind the faceplate, against posts on it; with none, against
    /// the faceplate itself.
    pub front: f64,
    /// Behind the device, which then stands on shoulders in the cage's walls; with none, on the struts in its back.
    pub back: f64,
    /// Beside the device, left and right as the rack shows from its front: the cage is that much wider there, and
    /// lower than the device, which so stays where it is.
    pub left: f64,
    pub right: f64,
}

/// A device's own settings, for those that suit one device and not the next: each it has is used
/// instead of the project's. Those of the panel, which its devices share, it can't have.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct Override {
    /// The device's model, by id.
    pub model: String,
    /// As [`Build`]'s, and [`Fit::cage`].
    pub air: Option<f64>,
    pub wall: Option<f64>,
    pub vents: Option<bool>,
    pub cage: Option<f64>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum Align {
    Center,
    Left,
    Right,
    /// The same room in every gap, the ends included: the most room to work in at each joint.
    Spread,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    /// Extend to the rail with mounting holes, as part of the piece at that end.
    Ear,
    /// The same, as a piece of its own clipped on: smaller pieces print on smaller beds, and a long
    /// ear can make way for a device later.
    BoltedEar,
    /// End at the last device with a joint to clip a neighboring piece to.
    Joiner,
    /// End at the last device.
    Plain,
}

/// Gaps that decide how parts fit together. Tune these after a test print.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct Fit {
    /// Between the device and the faceplate nest, per side.
    pub nest: f64,
    /// Between the device and the cage cavity, sideways and behind.
    pub cage: f64,
    /// Between the cage and the faceplate collar, per side.
    pub collar: f64,
    /// Side clearance at each rail behind a printed faceplate.
    pub rail: f64,
    /// Axial play between the nub and its hole once latched.
    pub play: f64,
    /// How much a tongue's root may stretch, in percent, bending over its nub: more makes shorter, stiffer
    /// tongues, which click harder and are strained more.
    pub strain: f64,
    /// How far each tongue is printed bent out, at its free end: pressed in as the cage goes into its collar, it
    /// bears on the collar and its nub from then on, so the cage sits tight.
    pub preload: f64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct Build {
    pub plate: f64,
    pub wall: f64,
    /// How deep the cage plugs into the faceplate collar.
    pub collar_depth: f64,
    /// How deep the cage's back is: the struts the device's back rests on, and the walls round them.
    pub back: f64,
    pub vents: bool,
    /// Air under the device, for vents in its bottom: it rests on ledges along the cage's sides.
    pub air: f64,
    /// Maximum lean from vertical in degrees for the cage's openings, tab and tie posts and the latch's catches.
    /// Catch centers stop at 50° and faceplate tongues and grooves at 55° to support each layer.
    pub overhang: f64,
    /// Print each device's share of a row as its own piece, clipped to its neighbors; or else as few pieces as fit
    /// the bed. A row with no devices is one plate either way.
    pub split: bool,
    /// The printer's build volume: width, depth and height. A part too big for it, even turned or across it, is a
    /// problem, but for the plate of a row with no devices.
    pub bed: [f64; 3],
    /// Round upright corners and the lower chamfers they run into as the part prints.
    /// Corners the core rounds in its outlines stay round either way.
    pub round: bool,
}

impl Build {
    /// How far an edge leaning `overhang` from the vertical, as its part prints, rises per millimeter across.
    pub fn lean(&self) -> f64 {
        1.0 / self.overhang.clamp(10.0, 80.0).to_radians().tan()
    }

    /// Where a collar ends behind the panel's front.
    pub fn z_collar(&self) -> f64 {
        -self.plate - self.collar_depth
    }
}

/// The settings a mount needs. A device's overrides never require copying the rest of the rack.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Settings {
    pub fit: Fit,
    pub build: Build,
    /// A blank plate leaves this much space for cables in front, behind, left and right.
    pub room: Option<[f64; 4]>,
}

impl Project {
    pub fn room(&self, id: &str) -> Option<[f64; 4]> {
        let b = self.blanks.iter().find(|b| b.model == id)?;
        Some([b.front, b.back, b.left, b.right])
    }

    pub fn settings(&self, id: &str) -> Settings {
        let (mut fit, mut build) = (self.fit, self.build);
        if let Some(o) = self.overrides.iter().find(|o| o.model == id) {
            fit.cage = o.cage.unwrap_or(fit.cage);
            build.air = o.air.unwrap_or(build.air);
            build.wall = o.wall.unwrap_or(build.wall);
            build.vents = o.vents.unwrap_or(build.vents);
        }
        Settings { fit, build, room: self.room(id) }
    }
}

impl Default for Project {
    fn default() -> Self {
        Project {
            rack: RackWidth::Inch19,
            rails: Rails { width: 19.0, full: false },
            rows: vec![Row::default()],
            fit: Fit::default(),
            build: Build::default(),
            holes: Vec::new(),
            blanks: Vec::new(),
            ears: Vec::new(),
            overrides: Vec::new(),
        }
    }
}

impl Default for Row {
    fn default() -> Self {
        Row {
            units: 1,
            left: Side::BoltedEar,
            right: Side::BoltedEar,
            align: Align::Spread,
            devices: Vec::new(),
            racked: false,
        }
    }
}

impl Default for Fit {
    fn default() -> Self {
        // A cavity prints smaller than drawn, and a device slides in the cage's whole depth: at 0.25, one printed
        // in PETG held its device far too tight. With tongues bent 1.5% and a catch facing the pull at 60 degrees,
        // its latch neither clicked nor held: PETG takes 2.5% bent often. With nubs 1.2 mm into tongues printed
        // straight, it clicked, but pulled out and sat loose.
        // TODO: Lower rail clearance to 1 mm for new racks. Keep 2 mm when opening older racks without it.
        Fit { nest: 0.4, cage: 0.5, collar: 0.2, rail: 2.0, play: 0.2, strain: 2.5, preload: 2.0 }
    }
}

impl Default for Build {
    fn default() -> Self {
        Build {
            plate: 3.0,
            wall: 2.51,
            collar_depth: 16.0,
            back: 3.0,
            vents: true,
            air: 3.0,
            overhang: 55.0,
            split: true,
            bed: [256.0; 3],
            round: true,
        }
    }
}
