//! SnugRack designs 3D-printable rack mounts from devices' 3D models. The output is a CSG tree
//! per part (see [`csg`]), which a CAD kernel builds. JavaScript uses it through
//! [`Models`], with TypeScript types tsify writes into wasm-pack's output.

pub mod csg;
pub mod mesh;
pub mod mount;
pub mod poly;
pub mod project;
pub mod rack;
pub mod silhouette;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use glam::DAffine3;
use tsify::Ts;
use wasm_bindgen::prelude::*;

use mesh::Orientation;
use mount::{DeviceFit, Profile};
use project::{Build, Project, RackEars, Settings};
use rack::{Assembly, Issue};

/// A device model in its own frame (see [`mesh`]), ready to design mounts for.
pub struct Device {
    /// Source model to device frame.
    to_device: DAffine3,
    /// The slow part of a fit, which no setting changes, so we do it once.
    profile: Profile,
    /// The last fit, for the settings it was for: most edits, a hole moved or a row reordered, change none of them.
    fitted: Last<Settings, Option<Rc<DeviceFit>>>,
}

/// We keep one result per device, so the cost of editing a rack doesn't grow with its history.
type Last<K, V> = RefCell<Option<(K, V)>>;

fn cached<K: PartialEq, V: Clone>(last: &Last<K, V>, key: K, make: impl FnOnce() -> V) -> V {
    let mut last = last.borrow_mut();
    match &*last {
        Some((k, v)) if k == &key => v.clone(),
        _ => last.insert((key, make())).1.clone(),
    }
}

impl Device {
    /// `positions`: flat triangle list in meters, glTF's unit.
    pub fn new(positions: &[f32], orientation: &Orientation) -> Self {
        let (tris, to_device) = mesh::normalize(positions, orientation);
        Device { to_device, ..Device::from(tris) }
    }

    /// A plain box, for devices without a 3D model. Its source frame is the device frame.
    pub fn boxed(size: [f64; 3]) -> Self {
        Device::from(mesh::cuboid(size))
    }

    /// A model scaled to nothing has no outline to fit.
    fn fit(&self, mut settings: Settings) -> Option<Rc<DeviceFit>> {
        // Layout and finishing edits can reuse the same device fit.
        settings.fit.rail = 0.0;
        settings.build = Build { round: true, split: true, bed: [0.0; 3], ..settings.build };
        cached(&self.fitted, settings, || DeviceFit::new(&self.profile, &settings).map(Rc::new))
    }
}

/// A device from its mesh in the device frame.
impl From<Vec<mesh::Tri>> for Device {
    fn from(tris: Vec<mesh::Tri>) -> Self {
        let profile = Profile::new(&tris);
        Device { to_device: DAffine3::IDENTITY, profile, fitted: Last::default() }
    }
}

/// The models a project can use, by id.
#[wasm_bindgen]
#[derive(Default)]
pub struct Models(HashMap<String, Device>);

#[wasm_bindgen]
impl Models {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Models {
        Models::default()
    }

    /// `positions`: flat triangle list in meters, glTF's unit.
    pub fn mesh(&mut self, id: String, positions: &[f32], orientation: Ts<Orientation>) -> Result<(), JsError> {
        self.0.insert(id, Device::new(positions, &orientation.to_rust()?));
        Ok(())
    }

    /// A box of `width` x `height` x `depth` mm.
    #[wasm_bindgen(js_name = "box")]
    pub fn boxed(&mut self, id: String, width: f64, height: f64, depth: f64) {
        self.0.insert(id, Device::boxed([width, height, depth]));
    }

    pub fn remove(&mut self, id: &str) {
        self.0.remove(id);
    }

    /// Validate a measurement before replacing a working bracket. No solids need to be built.
    #[wasm_bindgen(js_name = checkEar)]
    pub fn check_ear(&self, project: Ts<Project>, ear: Ts<RackEars>) -> Result<Option<Ts<Issue>>, JsError> {
        let project = project.to_rust()?;
        let ear = ear.to_rust()?;
        let Some(device) = self.0.get(&ear.model) else { return Ok(None) };
        let fits = |e: &RackEars| e.fit(&device.profile, &project);
        // A saved rack may already have several conflicts. Let the user repair it one measurement at a time.
        if let Err(issue) = fits(&ear)
            && project.ears.iter().any(|e| e.model == ear.model && fits(e).is_ok())
        {
            return Ok(Some(Ts::from_rust(&issue)?));
        }
        Ok(None)
    }

    pub fn generate(&self, project: Ts<Project>) -> Result<Ts<Assembly>, JsError> {
        Ok(Ts::from_rust(&rack::generate(&project.to_rust()?, &self.0))?)
    }
}

/// Read a saved project through the same schema we design with, before replacing the open rack.
#[wasm_bindgen(js_name = readProject)]
pub fn read_project(saved: Option<Ts<Project>>) -> Result<Ts<Project>, JsError> {
    let project = saved.map(|p| p.to_rust()).transpose()?.unwrap_or_default();
    Ok(Ts::from_rust(&project)?)
}
