// three.js viewport. Rack frame: X right, Y up, Z towards the viewer, millimeters.

import * as THREE from 'three';
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js';
import { RoomEnvironment } from 'three/examples/jsm/environments/RoomEnvironment.js';
import { toCreasedNormals } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { isBracket, type PartMesh } from '../engine/engine.ts';
import { clear, release, dot, featureAt, pixel, REACH, Ruler, SHARP, type Feature, type Measurement } from './measure.ts';
import type { Place, Selection } from '../studio.svelte.ts';
import type { CableHole, Panel, PartKind, RowReport } from '../wasm/snugrack.js';

export type Layer = 'device' | 'faceplate' | 'cage' | 'ears' | 'rails';
export type ViewName = 'iso' | 'front' | 'top' | 'side' | 'back';
export type Section = { axis: 'x' | 'y' | 'z'; at: number };
export type Tool = 'measure' | 'hole' | 'front' | null;
/**
 * A device's hole through the faceplate, by its device's place and its own, and where it is in the rack frame; `origin`
 * is where its device's own frame is, to take a move back to, and `span` how far across it may go, between the rails.
 */
type Hole = Place & CableHole & { hole: number; origin: number[] };

const LAYER: Record<PartKind, Layer> = { faceplate: 'faceplate', leftEar: 'faceplate', rightEar: 'faceplate', cage: 'cage', clip: 'faceplate' };
/** Where each view looks from, towards the rack. */
const VIEWS: Record<ViewName, [number, number, number]> = { iso: [0.55, 0.4, 0.75], front: [0, 0, 1], top: [0, 1, 0.0001], side: [1, 0, 0], back: [-0.45, 0.35, -0.85] };
/** Every printed part in one color, as a slicer shows one filament. */
const PART = 0xc5ceda;
const GRID = 0x94a3b8;
/** A color of the app's theme (`app.css`), so the view and the interface agree. */
const theme = (name: string) => new THREE.Color(getComputedStyle(document.documentElement).getPropertyValue(name).trim());
/** The closest the camera gets to the point it orbits, in mm. */
const NEAREST = 5;
/** How far the pointer may move between press and release, in pixels, for a click rather than a drag. */
const CLICK = 4;
/** Faces meeting at less than this are smooth-shaded together; sharper ones keep a crisp edge. */
const CREASE = THREE.MathUtils.degToRad(SHARP);
/**
 * The explode runs from 0 to 1 in two steps, devices staying put. Up to OUT, faceplates slide forward and cages back
 * until they clear every device, the reverse of putting them on. That says how the rack goes together, so it gets
 * most of the slider; past OUT, each row's pieces part at their seams, cages with theirs, so the joints show.
 */
const OUT = 2 / 3;
/** The air between what slid apart, in mm, once it has; and how far each seam opens. */
const CLEAR = 10;
const SPREAD = 25;

export type Camera = { position: number[]; target: number[] };
/** A part, or with kind `device`, a device's model, which the explode leaves where it is. */
type Part = { row: number; kind: PartKind | 'device'; device: number | null };
/**
 * What's under the pointer on a part or a device, for pinning feedback to it, in development: the spot and where its
 * surface faces, and what the measure tool sees there: a corner or a spot, an edge by its ends, or the face. All as
 * in the assembled rack, so they follow a part when the view explodes.
 */
export type Probe = {
  point: number[];
  normal: number[];
  part: Part;
  feature: { kind: 'point'; at: number[] } | { kind: 'edge'; a: number[]; b: number[] } | { kind: 'face' };
};

/** The viewer on screen, for the feedback overlay in development. */
export let current: Viewer | undefined;

export class Viewer {
  // In development the last frame stays readable, so feedback can take a screenshot of it.
  private renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, preserveDrawingBuffer: import.meta.env.DEV });
  private scene = new THREE.Scene();
  private camera = new THREE.PerspectiveCamera(30, 1, 1, 20000);
  private controls: OrbitControls;
  private sun = new THREE.DirectionalLight(0xffffff, 1.2);
  private grid = new THREE.Group();
  private rails = new THREE.Group();
  private parts = new THREE.Group();
  private devices = new THREE.Group();
  private markers = new THREE.Group();
  private clip = new THREE.Plane(new THREE.Vector3(-1, 0, 0), Infinity);
  private observer: ResizeObserver;
  private bounds = new THREE.Box3(new THREE.Vector3(-240, -45, -150), new THREE.Vector3(240, 0, 0));
  /** `warned`: the devices, or whole panels with no device, something's wrong with. */
  private state = {
    explode: 0,
    hidden: new Set<Layer>(),
    selected: null as Selection,
    warned: [] as { row: number | null; device: number | null }[],
    tool: null as Tool,
    holes: [] as Hole[],
    section: null as Section | null,
  };
  private accent = theme('--color-accent');
  private warn = theme('--color-warn');
  /** The devices shown, and where. */
  private placed = new Map<string, THREE.Object3D>();
  private travel = { forward: 0, back: 0 };
  private drawings = new WeakMap<Float32Array, { shaded: THREE.BufferGeometry; lines: THREE.EdgesGeometry; local: THREE.Box3 }>();
  private modelBounds = new WeakMap<THREE.Object3D, THREE.Box3>();
  private ruler = new Ruler(this.clip, this.devices, this.accent, (m) => this.on.measure(m));
  /** The selected cut on the front of its faceplate, wherever the exploded view has moved it. */
  private ring = new THREE.LineLoop(new THREE.BufferGeometry(), new THREE.LineBasicMaterial({ color: this.accent, depthTest: false }));
  /** A hole being dragged, and where to, in the rack frame as assembled. */
  private moving: { hole: Hole; grab: THREE.Vector3; x: number; y: number } | null = null;
  /**
   * Each device's box in the rack, with the Set front tool: its sides are what there is to pick, so a port or a recess
   * in a front can't turn the pick to the side of its walls. Faint, the one under the pointer strong, over the parts.
   */
  private sides = new THREE.Group();
  private tints = [0.12, 0.45].map((opacity) => new THREE.MeshBasicMaterial({ color: this.accent, transparent: true, opacity, depthTest: false, depthWrite: false, clippingPlanes: [this.clip] }));
  /** Outline the device too, since it can stand on its own without any generated parts. */
  private outline = new THREE.Box3Helper(new THREE.Box3(), this.accent);
  /** We draw only when something changed, not every frame: an idle view costs nothing. */
  private dirty = true;

  constructor(
    private host: HTMLElement,
    private on: {
      pick: (pick: Selection) => void;
      measure: (m: Measurement) => void;
      /** Put a hole here, in the rack frame as assembled, for a device in this row, or this device. */
      hole: (at: { row: number; device: number | null }, x: number, y: number) => void;
      /** A hole dragged to here, in the rack frame as assembled. */
      move: (hole: Hole, x: number, y: number) => void;
      /** Set the side of the device at a place that faces `side` in the rack (along an axis) against its faceplate. */
      front: (place: Place, side: [number, number, number]) => void;
    },
  ) {
    this.renderer.setPixelRatio(window.devicePixelRatio);
    this.renderer.localClippingEnabled = true;
    this.renderer.toneMapping = THREE.ACESFilmicToneMapping;
    host.appendChild(this.renderer.domElement);
    // Soft, even light from a studio-like room, plus a sun from above and in front for depth.
    this.scene.environment = new THREE.PMREMGenerator(this.renderer).fromScene(new RoomEnvironment(), 0.04).texture;
    this.scene.environmentIntensity = 0.9;
    this.sun.position.set(0.3, 1, 0.6);
    this.ring.renderOrder = 2;
    this.scene.add(this.sun, this.grid, this.rails, this.parts, this.devices, this.ruler.group, this.markers, this.ring, this.outline, this.sides);
    if (import.meta.env.DEV) current = this;
    this.controls = new OrbitControls(this.camera, this.renderer.domElement);
    this.controls.enableDamping = true;
    this.controls.zoomToCursor = true;
    // The controls apply a wheel zoom inside their own handler, so the frame loop's update() sees
    // nothing left to do: their change event is what says to draw.
    let interacting = false;
    this.controls.addEventListener('start', () => interacting = true);
    this.controls.addEventListener('end', () => interacting = false);
    this.controls.addEventListener('change', () => {
      if (interacting) this.autoFrame = false;
      this.dirty = true;
    });
    this.observer = new ResizeObserver(() => this.resize());
    this.observer.observe(host);
    this.resize();
    this.setView('iso', true);
    this.renderer.setAnimationLoop(() => {
      if (this.controls.update() || this.dirty) {
        // Each zoom step shrinks the distance to the orbit point by a share, so right up to it
        // zooming and panning would all but stop: there the point moves on ahead instead.
        const offset = this.camera.position.clone().sub(this.controls.target);
        const distance = offset.length();
        if (distance < NEAREST) this.controls.target.sub(offset.setLength(NEAREST - distance));
        // Near and far follow the zoom, so nothing clips away up close or far out.
        const size = this.bounds.getSize(new THREE.Vector3()).length();
        this.camera.near = Math.max(distance, NEAREST) / 1000;
        this.camera.far = Math.max(distance * 100, size * 20);
        this.camera.updateProjectionMatrix();
        this.renderer.render(this.scene, this.camera);
      }
      this.dirty = false;
    });
    // Capture a hole before the orbit controls on the canvas see the press.
    let down: PointerEvent | undefined;
    host.addEventListener('pointerdown', (e) => {
      if (!e.isPrimary || e.button !== 0) return;
      down = e;
      if (this.state.tool && this.state.tool !== 'hole') return;
      const ray = this.ray(e);
      const hole = this.holeAt(ray);
      if (!hole) return;
      e.stopPropagation();
      host.setPointerCapture(e.pointerId);
      this.on.pick({ row: hole.row, device: hole.device, hole: hole.hole });
      this.moving = { hole, grab: this.onFace(ray, hole)!, x: hole.x, y: hole.y };
    }, { capture: true });
    host.addEventListener('wheel', (e) => this.retarget(e), { capture: true, passive: true });
    host.addEventListener('pointerdown', (e) => this.retarget(e), { capture: true });
    const release = (e: PointerEvent) => {
      if (e.pointerId !== down?.pointerId) return;
      const moved = Math.hypot(e.clientX - down.clientX, e.clientY - down.clientY) >= CLICK;
      const drag = this.moving;
      down = undefined;
      this.moving = null;
      if (e.type === 'pointerup') {
        if (drag && moved) this.on.move(drag.hole, drag.x, drag.y);
        if (!drag && !moved) this.click(e);
      }
      if (drag) this.apply();
    };
    host.addEventListener('pointerup', release);
    host.addEventListener('pointercancel', release);
    host.addEventListener('lostpointercapture', release);
    // While measuring, what's under the pointer lights up: looked for once a frame at most.
    let pointer: PointerEvent | null = null;
    host.addEventListener('pointermove', (e) => {
      if (this.moving && e.pointerId === down?.pointerId) {
        const { hole, grab } = this.moving;
        const at = this.onFace(this.ray(e), hole);
        if (!at) return;
        this.moving.x = THREE.MathUtils.clamp(hole.x + at.x - grab.x, hole.span[0], hole.span[1]);
        this.moving.y = hole.y + at.y - grab.y;
        this.apply();
        return;
      }
      if (e.buttons) return;
      if (!pointer) {
        requestAnimationFrame(() => {
          if (pointer) this.hover(pointer);
          pointer = null;
        });
      }
      pointer = e;
    });
    host.addEventListener('pointerleave', () => {
      pointer = null;
      this.ruler.hover(null);
      this.light(null);
      this.dirty = true;
    });
  }

  dispose() {
    if (current === this) current = undefined;
    this.renderer.setAnimationLoop(null);
    this.observer.disconnect();
    this.controls.dispose();
    release(this.scene.children);
    this.scene.environment?.dispose();
    this.renderer.dispose();
    this.renderer.domElement.remove();
  }

  private resize() {
    const { clientWidth: w, clientHeight: h } = this.host;
    if (!w || !h) return;
    this.renderer.setSize(w, h);
    this.camera.aspect = w / h;
    this.camera.updateProjectionMatrix();
    this.dirty = true;
  }

  /** The rails are a measuring reference. They have no part number, print weight or export. */
  setRails(panel: Panel | undefined, units: number, plate: number, round: boolean) {
    const key = JSON.stringify([panel, units, plate, round]);
    if (key === this.rails.userData.key) return;
    this.rails.userData.key = key;
    this.ruler.forget([this.rails]);
    clear(this.rails);
    if (panel && units) {
      // Draw the right angle and mirror it about the rack center.
      const width = (panel.overallWidth - panel.railOpening) / 2, depth = 25, t = 2;
      const inner = panel.railOpening / 2;
      const height = units * panel.unit;
      const x = panel.holeSpacing / 2;
      const rectangle = (x: number, y: number, w: number, h: number) =>
        new THREE.Shape().moveTo(x, y).lineTo(x + w, y).lineTo(x + w, y + h).lineTo(x, y + h).closePath();
      const face = rectangle(inner, -height, width, height);
      for (let u = 0; u < units; u++) {
        for (const offset of panel.holeOffsets) {
          const y = -u * panel.unit - offset;
          face.holes.push(round ? new THREE.Path().absarc(x, y, 3.5, 0, Math.PI * 2, false) : rectangle(x - 4.75, y - 4.75, 9.5, 9.5));
        }
      }
      const steel = new THREE.MeshStandardMaterial({ color: 0x16181d, metalness: 0.45, roughness: 0.6, clippingPlanes: [this.clip] });
      const strip = new THREE.ExtrudeGeometry(face, { depth: t, bevelEnabled: false }).translate(0, 0, -plate - t);
      const back = new THREE.BoxGeometry(t, height, depth - t).translate(inner + width - t / 2, -height / 2, -plate - (depth + t) / 2);
      for (const geometry of [strip, back]) {
        const right = new THREE.Mesh(geometry, steel);
        const left = right.clone();
        left.scale.x = -1;
        this.rails.add(right, left);
      }
    }
    this.fitGrid();
  }

  setParts(meshes: PartMesh[], rows: RowReport[]) {
    // A moved part keeps its geometry and measurements. Additional copies share its buffers.
    const old = Map.groupBy(this.parts.children, (part) => (part.userData.mesh as PartMesh).positions);
    this.parts.clear();
    for (const mesh of meshes) {
      const part = old.get(mesh.positions)?.shift() ?? this.part(mesh);
      const { kind, row, device, placement } = mesh;
      const base = new THREE.Matrix4().fromArray(placement);
      const box = part.userData.local.clone().applyMatrix4(base) as THREE.Box3;
      const seams = rows[row].seams;
      // Tongues cross the seam, so we place pieces by their centers. Each clip stays halfway between its neighbors.
      const x = kind === 'clip' ? mesh.origin[0] : box.getCenter(new THREE.Vector3()).x;
      const spread = seams.filter((s) => x > s).length - seams.length / 2 + (kind === 'clip' ? 0.5 : 0);
      const layer = isBracket(mesh) ? 'ears' : LAYER[kind];
      Object.assign(part.userData, { kind, layer, row, device, mesh, base, box, spread });
      this.parts.add(part);
    }
    const gone = [...old.values()].flat();
    this.ruler.forget(gone);
    release(gone, this.parts.children);
    this.fitGrid();
  }

  /** What shows of a part. */
  private part(p: PartMesh): THREE.Group {
    let drawing = this.drawings.get(p.positions);
    if (!drawing) {
      const geometry = new THREE.BufferGeometry();
      geometry.setAttribute('position', new THREE.BufferAttribute(p.positions, 3));
      geometry.setIndex(new THREE.BufferAttribute(p.indices, 1));
      geometry.computeBoundingBox();
      drawing = { shaded: toCreasedNormals(geometry, CREASE), lines: new THREE.EdgesGeometry(geometry, SHARP), local: geometry.boundingBox! };
      this.drawings.set(p.positions, drawing);
    }
    const { local, shaded, lines } = drawing;
    const surface = new THREE.Mesh(shaded, new THREE.MeshStandardMaterial({ roughness: 0.6, metalness: 0, clippingPlanes: [this.clip] }));
    // Where a section cuts a part open, its back faces show: we color them as the cut face. Only
    // then, or they'd flicker through wherever two faces lie close.
    const inside = new THREE.Mesh(shaded, new THREE.MeshBasicMaterial({ color: this.warn, side: THREE.BackSide, clippingPlanes: [this.clip] }));
    surface.name = 'surface';
    inside.name = 'inside';
    const edges = new THREE.LineSegments(
      lines,
      new THREE.LineBasicMaterial({ color: 0x000000, transparent: true, opacity: 0.25, clippingPlanes: [this.clip] }),
    );
    const part = new THREE.Group().add(surface, inside, edges);
    part.matrixAutoUpdate = false;
    part.userData = { local, offset: new THREE.Vector3() };
    return part;
  }

  /** Device models to show, each placed by its rack matrix. */
  setDevices(instances: { model: THREE.Object3D; matrix: number[]; place: Place }[]) {
    // A later arrival needn't invalidate a ruler on a device that's still in the same place.
    const next = new Map(instances.map((d) => [JSON.stringify([d.model.uuid, d.matrix, d.place]), d]));
    const old = this.placed;
    if (next.size === old.size && [...next.keys()].every((key) => old.has(key))) return;
    this.placed = new Map();
    this.devices.clear();
    clear(this.sides);
    for (const [key, { model, matrix, place }] of next) {
      let copy = old.get(key);
      if (!copy) {
        copy = model.clone();
        copy.matrixAutoUpdate = false;
        copy.matrix.fromArray(matrix);
        copy.userData = place;
        copy.traverse((o) => {
          for (const m of [(o as THREE.Mesh).material ?? []].flat()) m.clippingPlanes = [this.clip];
        });
      }
      old.delete(key);
      this.placed.set(key, copy);
      this.devices.add(copy);

      // We turn models by quarter turns only, so their local bounds stay exact in the rack.
      let local = this.modelBounds.get(model);
      if (!local) {
        local = new THREE.Box3().setFromObject(model, true);
        this.modelBounds.set(model, local);
      }
      copy.updateMatrixWorld(true);
      const bounds = local.clone().applyMatrix4(copy.matrix);
      const sides = new THREE.Mesh(new THREE.BoxGeometry(...bounds.getSize(new THREE.Vector3()).toArray()), this.tints);
      sides.position.copy(bounds.getCenter(new THREE.Vector3()));
      sides.userData = place;
      this.sides.add(sides);
    }
    const gone = [...old.values()];
    this.ruler.forget(gone);
    release(gone, this.devices.children);
    this.sides.updateMatrixWorld(true);
    this.light(null);
    this.fitGrid();
  }

  set(changes: Partial<typeof this.state>) {
    if (changes.tool !== undefined && changes.tool !== this.state.tool) {
      this.ruler.pick(null);
      this.light(null);
    }
    Object.assign(this.state, changes);
    this.apply();
  }

  autoFrame = true;

  setView(view?: ViewName, auto = false) {
    this.autoFrame = auto;
    // With a device selected we frame it and its parts, otherwise the whole rack.
    const { selected } = this.state;
    const focus = new THREE.Box3();
    for (const object of [...this.parts.children, ...this.devices.children]) {
      const { row, device } = object.userData;
      if (selected?.device != null && row === selected.row && device === selected.device) focus.expandByObject(object);
    }
    const box = focus.isEmpty() ? this.bounds : focus;
    const center = box.getCenter(new THREE.Vector3());
    const radius = box.getSize(new THREE.Vector3()).length() / 2;
    // Fit the bounding sphere in the narrower of the two fields of view, with some air around it.
    const half = THREE.MathUtils.degToRad(this.camera.fov / 2);
    const narrow = Math.min(half, Math.atan(Math.tan(half) * this.camera.aspect));
    const distance = (radius / Math.sin(narrow)) * 1.05;
    const from = view ? new THREE.Vector3(...VIEWS[view]) : this.camera.position.clone().sub(this.controls.target);
    this.camera.position.copy(center).addScaledVector(from.normalize(), distance);
    this.controls.target.copy(center);
    this.dirty = true;
  }

  private apply() {
    const { hidden, selected, warned, section } = this.state;
    // A section cuts across its axis, `at` running from 0 to 1 across the rack's extent.
    if (!section) this.clip.set(new THREE.Vector3(-1, 0, 0), Infinity);
    else {
      const k = { x: 0, y: 1, z: 2 }[section.axis];
      const [lo, hi] = [this.bounds.min.getComponent(k), this.bounds.max.getComponent(k)];
      this.clip.set(new THREE.Vector3().setComponent(k, -1), lo + (hi - lo) * section.at);
    }
    this.devices.visible = !hidden.has('device');
    this.rails.visible = !hidden.has('rails');
    for (const rail of this.rails.children) rail.position.x = rail.scale.x * (SPREAD + CLEAR) * this.state.explode;
    this.sides.visible = this.devices.visible && this.state.tool === 'front';
    const { forward, back } = this.travel;
    const [out, apart] = [Math.min(this.state.explode / OUT, 1), Math.max((this.state.explode - OUT) / (1 - OUT), 0)];
    for (const part of this.parts.children) {
      const { layer, kind, row, device, base, spread, offset } = part.userData as Part & { layer: Layer; base: THREE.Matrix4; spread: number; offset: THREE.Vector3 };
      part.visible = !hidden.has(layer);
      // A clip slides down off its seam, the way it goes on.
      const down = kind === 'clip' ? (part.userData.box.max.y - part.userData.box.min.y + CLEAR) * apart : 0;
      if (layer === 'ears') offset.set((kind === 'leftEar' ? -1 : 1) * SPREAD * this.state.explode, 0, 0);
      else offset.set(spread * SPREAD * apart, -down, (layer === 'faceplate' ? forward : -back) * out);
      part.matrix.makeTranslation(offset).multiply(base);
      const isSelected = selected?.row === row && selected.hole === undefined && (selected.device === null || selected.device === device);
      const surface = (part.getObjectByName('surface') as THREE.Mesh).material as THREE.MeshStandardMaterial;
      // A faceplate in one piece is every device's in its row.
      const isWarned = warned.some((w) => w.row === row && (w.device === null || w.device === device || (device === null && kind === 'faceplate')));
      surface.color.set(PART).lerp(this.accent, isSelected ? 0.35 : 0).lerp(this.warn, isWarned ? 0.5 : 0);
      part.getObjectByName('inside')!.visible = this.clip.constant !== Infinity;
    }
    for (const dot of this.markers.children) dot.position.fromArray(dot.userData.point).add(this.offset(dot.userData.part));
    const found = this.state.holes.find((h) => h.row === selected?.row && h.device === selected.device && h.hole === selected.hole);
    const hole = this.moving ? { ...this.moving.hole, x: this.moving.x, y: this.moving.y } : found;
    this.ring.visible = !!hole && !hidden.has('faceplate');
    if (hole) {
      if (this.ring.userData.outline !== hole.outline) {
        this.ring.geometry.dispose();
        this.ring.geometry = new THREE.BufferGeometry().setFromPoints(hole.outline.map(([x, y]) => new THREE.Vector2(x, y)));
        this.ring.userData.outline = hole.outline;
      }
      this.ring.position.set(hole.x, hole.y, 0).add(this.plate(hole));
    }
    this.parts.updateMatrixWorld(true);
    this.devices.updateMatrixWorld(true);
    const device = this.devices.children.find((o) => o.userData.row === selected?.row && o.userData.device === selected?.device);
    this.outline.visible = !!device && this.devices.visible;
    if (device) this.outline.box.setFromObject(device);
    this.ruler.draw();
    this.dirty = true;
  }

  /** How far the explode has moved a part, by its place in the rack; nothing if it's gone. */
  private offset({ row, kind, device }: Part): THREE.Vector3 {
    const part = this.parts.children.find((p) => p.userData.row === row && p.userData.kind === kind && p.userData.device === device);
    return part?.userData.offset.clone() ?? new THREE.Vector3();
  }

  /**
   * How far the explode has moved the faceplate piece a hole is in: of its row's, the one it's deepest inside, since a
   * piece's tongue reaches into the next.
   */
  private plate({ row, x }: Hole): THREE.Vector3 {
    const inside = (p: THREE.Object3D) => Math.min(x - p.userData.box.min.x, p.userData.box.max.x - x);
    const pieces = this.parts.children.filter((p) => p.userData.row === row && p.userData.layer === 'faceplate' && p.userData.kind !== 'clip');
    const piece = pieces.reduce<THREE.Object3D | undefined>((best, p) => (!best || inside(p) > inside(best) ? p : best), undefined);
    return piece?.userData.offset.clone() ?? new THREE.Vector3();
  }

  /** Where a ray meets the front of the faceplate a hole is in, in the rack frame as assembled. */
  private onFace(ray: THREE.Raycaster, hole: Hole): THREE.Vector3 | null {
    const by = this.plate(hole);
    const at = ray.ray.intersectPlane(new THREE.Plane(new THREE.Vector3(0, 0, 1), -by.z), new THREE.Vector3());
    return at && at.sub(by);
  }

  /** The hole under the pointer, unless something's in front of it: a hole is where its faceplate isn't. */
  private holeAt(ray: THREE.Raycaster): Hole | undefined {
    if (this.state.hidden.has('faceplate')) return undefined;
    const hit = this.hit(ray);
    return this.state.holes.find((h) => {
      const at = this.onFace(ray, h);
      const nearer = at && (!hit || hit.distance > at.clone().add(this.plate(h)).distanceTo(ray.ray.origin) - 0.01);
      // The cut is convex and runs counterclockwise. Inside is to the left of every edge.
      return nearer && h.outline.length > 0 && h.outline.every(([x, y], i) => {
        const [u, v] = h.outline[(i + 1) % h.outline.length];
        return (u - x) * (at.y - h.y - y) >= (v - y) * (at.x - h.x - x);
      });
    });
  }

  /**
   * The rack's extent, devices included, since those with their own ears print nothing; and a millimeter grid just
   * under it: lines every 10 mm, heavier every 50, on round numbers. Then a section cuts at its share of the new extent.
   */
  private fitGrid() {
    // An empty box runs from +Infinity to -Infinity, so an absent plate or cage never adds to the travel.
    const extent = new THREE.Box3().setFromObject(this.devices);
    const plates = new THREE.Box3(), cages = new THREE.Box3();
    for (const { userData: part } of this.parts.children) (part.layer === 'cage' ? cages : plates).union(part.box);
    this.travel.forward = Math.max(0, Math.max(extent.max.z, cages.max.z) - plates.min.z) + CLEAR;
    this.travel.back = Math.max(0, cages.max.z - Math.min(extent.min.z, plates.min.z)) + CLEAR;
    extent.union(plates).union(cages);
    for (const rail of this.rails.children) rail.position.x = 0;
    extent.expandByObject(this.rails);
    if (!extent.isEmpty()) this.bounds = extent;
    const { min, max } = this.bounds;
    const size = Math.ceil((Math.max(max.x - min.x, max.z - min.z) * 1.5) / 100) * 100 || 600;
    if (this.grid.userData.size !== size) {
      this.grid.userData.size = size;
      clear(this.grid);
      for (const [step, opacity] of [[10, 0.18], [50, 0.4]]) {
        const lines = new THREE.GridHelper(size, size / step, GRID, GRID);
        Object.assign(lines.material, { transparent: true, opacity, depthWrite: false });
        this.grid.add(lines);
      }
    }
    const round = (v: number) => Math.round(v / 50) * 50;
    this.grid.position.set(round((min.x + max.x) / 2), min.y - 0.5, round((min.z + max.z) / 2));
    this.apply();
  }

  /**
   * What's under the pointer on a part or a device, which lights up as it does when measuring; without a pointer, the
   * light goes out.
   */
  probe(e?: MouseEvent): Probe | null {
    const ray = e && this.ray(e);
    const hit = ray && this.hit(ray);
    const on = owner(hit);
    const found = hit?.face && on ? featureAt(hit, ray!.ray, REACH * pixel(this.camera, hit.distance, this.host.clientHeight), false) : null;
    this.ruler.hover(found);
    this.dirty = true;
    if (!hit?.face || !on || !found) return null;
    const { row, device, kind = 'device', offset = new THREE.Vector3() } = on.userData;
    const at = (v: THREE.Vector3) => v.clone().applyMatrix4(hit.object.matrixWorld).sub(offset).toArray();
    const feature = found.kind === 'edge' ? { kind: found.kind, a: at(found.a), b: at(found.b) } : found.kind === 'point' ? { kind: found.kind, at: at(found.at) } : { kind: found.kind };
    const normal = hit.face.normal.clone().transformDirection(hit.object.matrixWorld);
    return { point: hit.point.clone().sub(offset).toArray(), normal: normal.toArray(), part: { row, kind, device }, feature };
  }

  /** Where the camera is and what it looks at. */
  get pose(): Camera {
    return { position: this.camera.position.toArray(), target: this.controls.target.toArray() };
  }

  set pose({ position, target }: Camera) {
    this.autoFrame = false;
    this.camera.position.fromArray(position);
    this.controls.target.fromArray(target);
    this.dirty = true;
  }

  /** Pins at spots on parts and devices, as `probe` gives them, drawn over everything. They move with their part. */
  setMarkers(pins: { point: number[]; part: Part; color: number }[]) {
    clear(this.markers);
    for (const { point, part, color } of pins) {
      const pin = dot(new THREE.Vector3(), new THREE.Color(color), 1, 6);
      pin.userData = { point, part };
      this.markers.add(pin);
    }
    this.apply();
  }

  private ray(e: MouseEvent): THREE.Raycaster {
    const rect = this.renderer.domElement.getBoundingClientRect();
    const ray = new THREE.Raycaster();
    ray.setFromCamera(new THREE.Vector2(((e.clientX - rect.left) / rect.width) * 2 - 1, -((e.clientY - rect.top) / rect.height) * 2 + 1), this.camera);
    return ray;
  }

  /**
   * Put the orbit point at the depth of whatever is under the pointer, along the current view so
   * nothing jumps: zooming then heads for that surface, and panning moves it with the pointer.
   */
  private retarget(e: MouseEvent) {
    const hit = this.hit(this.ray(e));
    if (!hit) return;
    const view = this.controls.target.clone().sub(this.camera.position).normalize();
    const depth = hit.point.clone().sub(this.camera.position).dot(view);
    if (depth > 0) this.controls.target.copy(this.camera.position).addScaledVector(view, depth);
  }

  /** The nearest surface shown under the pointer, of a part or a device, unless a section cuts it away. */
  private hit(ray: THREE.Raycaster): THREE.Intersection | undefined {
    // Of a part, only its surface: the rest are marks drawn on it, and testing them costs as much.
    const surfaces = this.parts.children.filter((p) => p.visible).map((p) => p.getObjectByName('surface')!);
    const shown = [...surfaces, ...(this.devices.visible ? this.devices.children : [])];
    if (this.rails.visible) shown.push(this.rails);
    return ray.intersectObjects(shown, true).find((h) => (h.object as THREE.Mesh).isMesh && this.clip.distanceToPoint(h.point) >= 0);
  }

  /** The feature under the pointer, at a hit: what's within REACH pixels of it counts. */
  private feature(e: MouseEvent): Feature | null {
    const ray = this.ray(e);
    const hit = this.hit(ray);
    if (!hit) return null;
    return featureAt(hit, ray.ray, REACH * pixel(this.camera, hit.distance, this.host.clientHeight), e.shiftKey);
  }

  /** Light up the feature under the pointer, or the side, if we're still measuring or setting fronts by the frame after it moved. */
  private hover(e: PointerEvent) {
    if (this.state.tool === 'measure') this.ruler.hover(this.feature(e));
    else if (this.state.tool === 'front') this.light(this.side(e));
    this.dirty = true;
  }

  /**
   * The side of a device's box the pointer enters it by, through the parts, and the way that faces: rounded, since
   * three works a hit's normal out from its corners, which leaves it a hair off 1 for most sizes. The box's six sides take two triangles each, in the order of its groups.
   */
  private side(e: MouseEvent): { box: THREE.Mesh; group: number; axis: THREE.Vector3 } | null {
    const hits = this.sides.visible ? this.ray(e).intersectObjects(this.sides.children) : [];
    const hit = hits.find((h) => this.clip.distanceToPoint(h.point) >= 0);
    return hit?.face ? { box: hit.object as THREE.Mesh, group: Math.floor(hit.faceIndex! / 2), axis: hit.face.normal.round() } : null;
  }

  /** Light up a side of a device's box, which is what goes against its faceplate; or none. */
  private light(side: { box: THREE.Mesh; group: number } | null) {
    for (const box of this.sides.children as THREE.Mesh[]) box.geometry.groups.forEach((g, i) => (g.materialIndex = Number(box === side?.box && i === side.group)));
    this.dirty = true;
  }

  /**
   * Measure; or select what's under the pointer, the rack where it's nothing; or with the Hole tool, put a hole there,
   * on a faceplate or a device's front. Pressing on a hole has selected it already.
   */
  private click(e: PointerEvent) {
    const { tool } = this.state;
    if (tool === 'measure') {
      this.ruler.pick(this.feature(e));
      this.dirty = true;
      return;
    }
    if (tool === 'front') {
      const side = this.side(e);
      if (side) this.on.front(side.box.userData as Place, side.axis.toArray());
      return;
    }
    const ray = this.ray(e);
    if (this.holeAt(ray)) return;
    const hit = this.hit(ray);
    const data = owner(hit)?.userData;
    if (tool !== 'hole') this.on.pick(data ? { row: data.row, device: data.device } : null);
    else if (data && (data.kind === undefined || data.layer === 'faceplate')) {
      const spot = hit!.point.clone().sub(data.offset ?? new THREE.Vector3());
      this.on.hole({ row: data.row, device: data.kind === undefined || data.kind === 'faceplate' ? data.device : null }, spot.x, spot.y);
    }
  }
}

/** What a hit is on that knows its place in the rack: the part, or the device's copy, its mesh is in. */
function owner(hit?: THREE.Intersection): THREE.Object3D | undefined {
  let on = hit?.object;
  while (on && on.userData.row === undefined) on = on.parent ?? undefined;
  return on;
}
