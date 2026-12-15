// The open document and everything the UI does to it. The project is the core's input; models
// say where each device's shape comes from. Both are saved in localStorage as they change, and
// imported model files in IndexedDB, since they are too big for localStorage. A rack also goes out as a file and
// comes back in from one.

import { get, set } from 'idb-keyval';
import { tick, untrack } from 'svelte';
import { MediaQuery } from 'svelte/reactivity';
import { strToU8, zipSync } from 'fflate';
import type { Object3D } from 'three';
import { engine } from './engine/engine.ts';
import type { Design, Issue, PartMesh } from './engine/engine.ts';
import { boxScene, download, fetchFile, loadModel, packRack, slug, stl, unpackRack, type Rack } from './files.ts';
import type { Blank, Direction, Hole, Orientation, Override, PartKind, Project, Row } from './wasm/snugrack.js';

export type Size = [number, number, number];

export interface Model extends Orientation {
  name: string;
  /** A plain box of this size, or the name of an imported file kept in IndexedDB under the model id. */
  box?: Size;
  file?: string;
  /** Where a model from the library came from: a rack's file has only this of it, its maker's to pass on, not ours. */
  link?: string;
}

export interface Doc {
  name: string;
  project: Project;
  models: Record<string, Model>;
}

/** A panel (a row, to the core), a device in it, or one of the device's holes; null for the rack itself. */
export type Selection = { row: number; device: number | null; hole?: number } | null;
/** Where a device sits: its row, and its place in the row. */
export type Place = { row: number; device: number };

type Status = { busy: true } | { busy: false; ms?: number; error?: string };

const KEY = 'snugrack.doc';
/** What a first visit opens, if there is one: a rack saved as a file. */
const EXAMPLE = `${import.meta.env.BASE_URL}example.snugrack`;
/** How long after a design we start finishing it, in ms: about the most a user takes between edits. */
const PAUSE = 1000;
/**
 * Light or dark, as the user picked it; without one we follow the system. `index.html` applies it before the first
 * paint.
 */
const SCHEME = 'snugrack.scheme';
type Scheme = 'light' | 'dark';
/** The Build settings that show under Rack: Faceplate pieces and Printer bed, which the Build section's reset leaves. */
const UNDER_RACK = ['split', 'bed'] as const;

class Studio {
  doc = $state<Doc | null>(null);
  design = $state.raw<Design | null>(null);
  status = $state.raw<Status>({ busy: true });
  selection = $state.raw<Selection>(null);
  /** Designs finished so far, so a test can wait for the next one instead of guessing, and the header can say each. */
  designs = $state(0);
  /** Saves so far, so the header can say so after each. */
  saves = $state(0);
  /** The last distance measured on a device in the viewport, in mm, and which device. */
  measured = $state.raw<(Place & { mm: number }) | null>(null);
  /**
   * What went wrong with the last import, export or download, and how to try again where that can help, until the
   * next import works, another rack opens or the user dismisses it.
   */
  notice = $state.raw<{ text: string; retry?: () => void } | null>(null);
  /** How many models are downloading from their links. */
  downloading = $state(0);
  /** The example rack, once we know there is one. */
  example = $state.raw<Rack | null>(null);
  private opened = 0;
  /** The open rack's downloads: aborted when another opens, so none of theirs ends up on it. */
  private downloads = new AbortController();
  /** Whether the latch's test pieces are being made. */
  testing = $state(false);
  /** Each model's 3D scene for the viewer, by model id. */
  scenes = $state.raw<Record<string, Object3D>>({});
  private positions = new Map<string, Float32Array>();
  private latest = 0;
  private shown = 0;
  /** How many of the design's parts aren't finished yet, and when each is. */
  finishing = $state(0);
  private system = new MediaQuery('(prefers-color-scheme: dark)');
  /** Light or dark as the user picked it, or null to follow the system. */
  scheme = $state.raw(localStorage.getItem(SCHEME) as Scheme | null);
  /** A new project's settings, which a section of them can be put back to. */
  defaults = $state.raw<Project | null>(null);
  /** The project the design was made from: the design's places are its, until the next design catches up. */
  made = $state.raw<Project | null>(null);
  private asMade = $derived(JSON.stringify(this.made));

  /** Open the document saved here, or on a first visit, the example, if there is one, or else a new one. */
  async start() {
    // Where there's none, the server may answer with the app's page, which is no zip.
    const example = fetchFile(EXAMPLE)
      .then(async (file) => unpackRack(new Uint8Array(await file.arrayBuffer())))
      .catch(() => null);
    void example.then((rack) => (this.example = rack));
    const saved = localStorage.getItem(KEY);
    if (saved) return this.open(JSON.parse(saved));
    const opened = this.opened;
    const rack = await example;
    // What opened while we waited, as the feedback overlay opens a note's rack, stays.
    if (opened === this.opened) await this.load(rack);
  }

  /** Open a document, or with null, a new one. Opened again before it's done, the later one is what stays. */
  async open(saved: Doc | null) {
    const token = ++this.opened;
    const project = await engine.defaults();
    this.defaults = project;
    // A setting added since the document was saved takes its default, and so does one saved empty
    // (JSON keeps a number that isn't one as null). One since dropped goes, or exports would say they were made with it.
    const given = <T extends object>(o: T) => Object.fromEntries(Object.entries(o).filter(([, v]) => v !== null)) as T;
    const known = <T extends object>(defaults: T, o: T) =>
      Object.fromEntries(Object.entries(defaults).map(([key, value]) => [key, o[key as keyof T] ?? value])) as T;
    const filled = (p: Project): Project => ({
      ...project,
      ...given(p),
      rows: p.rows.map((row) => ({ ...project.rows[0], ...given(row) })),
      fit: known(project.fit, p.fit),
      build: known(project.build, p.build),
      // A blank faceplate's room was in front only, as `room`.
      blanks: (p.blanks ?? []).map(({ room = 0, ...b }: Partial<Blank> & { model: string; room?: number }) => ({ front: room, back: 0, left: 0, right: 0, ...b })),
    });
    const doc: Doc = saved ? { ...saved, project: filled(saved.project) } : { name: 'My rack', project, models: {} };
    // A model that fails to load shouldn't keep the rest from opening; the core reports it missing.
    await Promise.allSettled(Object.entries(doc.models).map(([id, m]) => this.register(id, m)));
    if (token !== this.opened) return;
    this.doc = doc;
    [this.selection, this.measured] = [null, null];
    this.downloads.abort();
    this.downloads = new AbortController();
    this.fetchLinks();
  }

  /**
   * The rack as a file, with the files of the models the user imported. One from the library goes by its link: its
   * maker's file isn't ours to pass on.
   */
  async saveFile() {
    const doc = $state.snapshot(this.doc!);
    const files: Record<string, Uint8Array> = {};
    for (const [id, m] of Object.entries(doc.models)) {
      const bytes = m.file && !m.link ? await get<Uint8Array>(id) : undefined;
      if (bytes) files[id] = bytes;
    }
    download(`${slug(doc.name)}.snugrack`, packRack({ doc, files }));
  }

  async openFile(file: File) {
    try {
      await this.replace(unpackRack(new Uint8Array(await file.arrayBuffer())));
    } catch (e) {
      this.notice = { text: `Couldn’t open ${file.name}: ${message(e)}` };
    }
  }

  /** Throw this rack away for another, or with null, an empty one, after asking: only a file of it brings it back. */
  async replace(rack: Rack | null) {
    if (confirm(`Throw away this rack and ${rack ? `open “${rack.doc.name}”` : 'start an empty one'}? This can’t be undone.`)) await this.load(rack);
  }

  /**
   * A rack's model files can go in with the ids they have: those are made at random when a file is imported, so one
   * already here is the same file.
   */
  private async load(rack: Rack | null) {
    await Promise.all(Object.entries(rack?.files ?? {}).map(([id, bytes]) => set(id, bytes)));
    await this.open(rack?.doc ?? null);
  }

  /** Whether the app shows dark, picked or the system's. */
  get dark() {
    return (this.scheme ?? (this.system.current ? 'dark' : 'light')) === 'dark';
  }

  /** Show light or dark from now on, or with none, follow the system again. */
  setScheme(scheme: Scheme | null) {
    this.scheme = scheme;
    if (scheme) document.documentElement.dataset.scheme = scheme;
    else delete document.documentElement.dataset.scheme;
    if (scheme) localStorage.setItem(SCHEME, scheme);
    else localStorage.removeItem(SCHEME);
  }

  /** Whether the design is of the project as it is: rows on screen are the rows in the project. */
  current = $derived(JSON.stringify(this.doc?.project) === this.asMade);

  /** Filament for every part, in grams. */
  get grams() {
    return (this.design?.meshes ?? []).reduce((sum, m) => sum + m.grams, 0);
  }

  /** Reads the whole document, so an effect that calls this re-runs on any change. */
  save() {
    if (!this.doc) return;
    localStorage.setItem(KEY, JSON.stringify(this.doc));
    // Not read here, or the effect would re-run on its own count.
    untrack(() => this.saves++);
  }

  /**
   * Design the current project. Each part shows as it's built, in place of what showed where it goes till then, and
   * the status says it's designed once all do. A newer design takes over from where this one got to: from then on,
   * nothing of this one shows.
   */
  async generate() {
    if (!this.doc) return;
    const token = ++this.latest;
    const started = performance.now();
    this.status = { busy: true };
    try {
      const project = $state.snapshot(this.doc.project);
      const { parts, ...design } = await engine.generate(project);
      if (token !== this.latest) return;
      // The same part in the same place stays as it shows, finished maybe, unless its edges are to be otherwise.
      const [was, round] = [this.design?.meshes ?? [], this.made?.build.round === project.build.round];
      const shown = parts.map((p) => was.find((m) => m.row === p.row && m.device === p.device && m.kind === p.kind));
      const same = (m: PartMesh, built: PartMesh) => round && m.key === built.key && m.origin.every((x, i) => x === built.origin[i]);
      const show = () => (this.design = { ...design, meshes: shown.filter((m) => m !== undefined) });
      [this.shown, this.made] = [token, project];
      show();
      const built = await Promise.all(
        parts.map(async ({ mesh }, i) => {
          const built = await mesh;
          if (token !== this.shown) return built;
          if (!shown[i] || !same(shown[i], built)) shown[i] = built;
          show();
          return built;
        }),
      );
      if (token !== this.shown) return;
      const stretched = built.flatMap(({ row, device, kind, stretched: by }) => (by ? [{ row, device, issue: { kind: 'stretched' as const, part: kind, by } }] : []));
      this.design = { ...this.design!, warnings: [...design.warnings, ...stretched] };
      if (token !== this.latest) return;
      this.status = { busy: false, ms: performance.now() - started };
      this.designs++;
      this.finish(token, project.build.round);
    } catch (e) {
      if (token === this.latest) this.status = { busy: false, error: message(e) };
    }
  }

  /**
   * Add a model file as `place` does, facing the way `known` says, or else the way its format usually does, and with
   * the link it came from, if it's known.
   */
  async importModel(file: File, into: number | null, known: { front?: Direction; up?: Direction; link?: string } = {}) {
    const id = crypto.randomUUID();
    // glTF is Y-up; STLs come from CAD tools, which mostly put Z up and the front towards -Y.
    const stl = file.name.toLowerCase().endsWith('.stl');
    const [front, up] = [known.front ?? (stl ? 'negY' : 'posZ'), known.up ?? (stl ? 'posZ' : 'posY')];
    const model: Model = { name: file.name.replace(/\.[^.]+$/, ''), front, up, scale: 1, file: file.name, link: known.link };
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      await this.register(id, model, bytes);
      await set(id, bytes);
    } catch (e) {
      this.notice = { text: `Couldn’t read ${file.name}: ${message(e)}` };
      return;
    }
    this.notice = null;
    this.doc!.models[id] = model;
    this.place(id, into);
  }

  /**
   * A plain box, for a device without a 3D model, put as `place` does: its size is set in the Inspector. As a power
   * `supply`, one lying across behind a blank faceplate, with room for the cables at its ends.
   */
  addBox(into: number | null, supply = false) {
    const id = crypto.randomUUID();
    const model: Model = { name: supply ? 'Power supply' : 'Box', front: 'posZ', up: 'posY', scale: 1, box: supply ? [150, 30, 60] : [200, 30, 120] };
    if (supply) this.doc!.project.blanks.push({ model: id, front: 0, back: 0, left: 40, right: 40 });
    // What the core doesn't get to know, the design reports missing.
    void this.register(id, model).catch(() => {});
    this.doc!.models[id] = model;
    this.place(id, into);
  }

  /**
   * Put a model at the end of a row, or with `row` null, as a device with its own rack ears in a row of its own: the
   * last if it's still empty, as a new rack's is. A row picked before a download may have gone since, or taken a rack
   * device: then a row of its own too.
   */
  place(id: string, row: number | null) {
    const rows = this.doc!.project.rows;
    const racked = row === null;
    if (row === null || !rows[row] || rows[row].racked) {
      const last = rows[rows.length - 1];
      if (last.racked || last.devices.length) this.addRow();
      row = rows.length - 1;
      rows[row].racked = racked;
    }
    const devices = rows[row].devices;
    devices.push(id);
    this.selection = { row, device: devices.length - 1 };
  }

  /**
   * Put the side of a model that faces `side` in the rack as it shows (along an axis: x right, y up, z front) against
   * its faceplate, turned the least it takes: its top or bottom tips forward, any other side turns round. A box, whose
   * sizes say which way it faces, swaps that side's size with its depth: the same least turn.
   */
  face(id: string, side: Size) {
    const model = this.doc!.models[id];
    const axis = side.findIndex((c) => c !== 0);
    if (axis === 2 && (side[2] === 1 || model.box)) return;
    if (model.box) [model.box[axis], model.box[2]] = [model.box[2], model.box[axis]];
    else {
      const own = turned(model);
      [model.front, model.up] = [own(side), side[1] ? own([0, 0, -side[1]]) : model.up];
    }
    this.reshape(id);
  }

  /** Turn a model about its front: a quarter turn clockwise as it shows from the front, or two, upside down. */
  roll(id: string, quarters: 1 | 2) {
    const model = this.doc!.models[id];
    model.up = turned(model)(quarters === 1 ? [-1, 0, 0] : [0, -1, 0]);
    this.reshape(id);
  }

  /** The holes of the device at a place: those of its model, which go wherever it does. */
  holes({ row, device }: Place): Hole[] {
    const { rows, holes } = this.doc!.project;
    return holes.filter((h) => h.model === rows[row]?.devices[device]);
  }

  /** A hole for a cable through the faceplate, in the device's frame: `x` from its middle, `y` up from its bottom. */
  addHole(at: Place, x: number, y: number) {
    const model = this.doc!.project.rows[at.row].devices[at.device];
    this.doc!.project.holes.push({ model, x: round(x), y: round(y), diameter: 10 });
    this.selection = { ...at, hole: this.holes(at).length - 1 };
  }

  /**
   * Put a device behind a blank faceplate, with room in front of it for its cables to start with, or back in a nest,
   * which forgets its room, so asks first. Returns whether it's behind one then.
   */
  setBlank(id: string, blank: boolean) {
    const blanks = this.doc!.project.blanks;
    if (blank) blanks.push({ model: id, front: 30, back: 0, left: 0, right: 0 });
    else if (confirm('Give this device an open faceplate again? Its room for cables is forgotten.')) blanks.splice(blanks.findIndex((b) => b.model === id), 1);
    return blanks.some((b) => b.model === id);
  }

  /**
   * Give a device its own setting, or with null, the project's again; with none of its own left, it has no overrides.
   */
  setOwn<K extends Exclude<keyof Override, 'model'>>(id: string, key: K, value: Override[K]) {
    const overrides = this.doc!.project.overrides;
    if (!overrides.some((o) => o.model === id)) overrides.push({ model: id, air: null, wall: null, vents: null, cage: null });
    const own = overrides.find((o) => o.model === id)!;
    own[key] = value;
    if ([own.air, own.wall, own.vents, own.cage].every((v) => v === null)) overrides.splice(overrides.indexOf(own), 1);
  }

  /** Whether the Build or Fit settings are their defaults, those that show under Rack aside. */
  atDefaults(section: 'build' | 'fit') {
    const now: Record<string, any> = this.doc!.project[section];
    return Object.entries(this.defaults?.[section] ?? {}).every(([key, value]) => UNDER_RACK.some((k) => k === key) || now[key] === value);
  }

  /** Put the Build or Fit settings back to their defaults, after asking: tuned values would be lost. */
  reset(section: 'build' | 'fit') {
    if (!confirm(`Put the ${section === 'build' ? 'Build' : 'Fit'} settings back to their defaults?`)) return;
    const project = this.doc!.project;
    if (section === 'build') project.build = { ...this.defaults!.build, ...Object.fromEntries(UNDER_RACK.map((key) => [key, project.build[key]])) };
    else project.fit = { ...this.defaults!.fit };
  }

  /** Give a device the project's settings again, after asking. */
  dropOwn(id: string) {
    const overrides = this.doc!.project.overrides;
    if (confirm('Use the project’s settings for this device again?')) overrides.splice(overrides.findIndex((o) => o.model === id), 1);
  }

  moveHole(at: Place, hole: number, x: number, y: number) {
    Object.assign(this.holes(at)[hole], { x: round(x), y: round(y) });
  }

  /** Move a device into a panel, before the device at `to.device`. */
  move(from: Place, to: Place) {
    const rows = this.doc!.project.rows;
    const source = rows[from.row];
    const [id] = source.devices.splice(from.device, 1);
    const at = from.row === to.row && from.device < to.device ? to.device - 1 : to.device;
    rows[to.row].devices.splice(at, 0, id);
    this.selection = { row: this.tidy(source, to.row), device: at };
  }

  /** Take a device out of its panel, to stand in the rack on its own rack ears, before the panel at `row`. */
  rack(from: Place, row: number) {
    const rows = this.doc!.project.rows;
    const source = rows[from.row];
    const [id] = source.devices.splice(from.device, 1);
    rows.splice(row, 0, { ...$state.snapshot(source), racked: true, devices: [id] });
    this.selection = { row: this.tidy(source, row), device: 0 };
  }

  /** Move a panel, or a device on its own rack ears, before the one at `to`. */
  moveRow(from: number, to: number) {
    const rows = this.doc!.project.rows;
    const [moved] = rows.splice(from, 1);
    const at = from < to ? to - 1 : to;
    rows.splice(at, 0, moved);
    this.selection = { row: at, device: moved.racked ? 0 : null };
  }

  /** A device on its own rack ears that moved away leaves no empty place behind: where the row at `row` is then. */
  private tidy(source: Row, row: number): number {
    const rows = this.doc!.project.rows;
    const at = rows.indexOf(source);
    if (!source.racked || source.devices.length) return row;
    rows.splice(at, 1);
    return at < row ? row - 1 : row;
  }

  /** Tell the worker a model's shape changed, after editing its orientation or size. */
  async reshape(id: string) {
    // What the core doesn't get to know, the design reports missing.
    await this.register(id, this.doc!.models[id]).catch(() => {});
    await this.generate();
  }

  addRow() {
    const rows = this.doc!.project.rows;
    rows.push({ ...rows[rows.length - 1], racked: false, devices: [] });
    this.selection = { row: rows.length - 1, device: null };
  }

  /**
   * Remove what's selected: a hole, a device from its panel, a device on its own rack ears, or a panel, asking first
   * if it still holds devices. The focus moves to what's selected then, in the layout, rather than dropping on the
   * page.
   */
  async remove({ row, device, hole }: NonNullable<Selection>) {
    const { rows, holes } = this.doc!.project;
    const n = rows[row].racked ? 0 : rows[row].devices.length;
    if (device !== null && hole !== undefined) {
      holes.splice(holes.indexOf(this.holes({ row, device })[hole]), 1);
      this.selection = { row, device };
    } else if (device !== null && !rows[row].racked) {
      rows[row].devices.splice(device, 1);
      this.selection = { row, device: null };
    } else if (n === 0 || confirm(`Remove panel ${rowNumber(row)} and its ${n === 1 ? 'device' : `${n} devices`}?`)) {
      // A rack always has a row: removing the last leaves a new one like it.
      if (rows.length === 1) this.addRow();
      rows.splice(row, 1);
      this.selection = null;
    }
    await tick();
    document.querySelector<HTMLElement>('nav [aria-current="true"]')?.focus();
  }

  /**
   * The design's parts, finished behind what shows, which is each as built, sharp: a finished part takes that one's
   * place as it comes, unless a newer design has by then. A part the CAD kernel can't finish stays as built. It waits
   * for the user to pause: an edit soon after would want the builders it holds.
   */
  private finish(token: number, round: boolean) {
    const { meshes } = this.design!;
    this.finishing = meshes.filter((m) => !m.step).length;
    setTimeout(() => token === this.latest && meshes.forEach(async (mesh, part) => {
      if (mesh.step) return;
      let fine: PartMesh | null = null;
      let why: string | undefined;
      try {
        fine = await engine.finish(mesh, round);
      } catch (e) {
        why = message(e);
      }
      // Not the latest asked for: a newer one that failed leaves this one on screen, still finishing.
      if (token !== this.shown) return;
      const { meshes, warnings } = this.design!;
      if (fine) this.design = { ...this.design!, meshes: meshes.with(part, fine) };
      // Stopped for a newer design, a part failed nothing.
      if (why !== undefined && token === this.latest) {
        const issue = { kind: 'unfinished' as const, part: mesh.kind, why };
        this.design = { ...this.design!, warnings: [...warnings, { row: mesh.row, device: mesh.device, issue }] };
      }
      this.finishing--;
    }), PAUSE);
  }

  /** Every part, finished, zipped (see `zipped`), named by row and device. */
  async exportAll() {
    // The design as it is now: one that replaces it while we wait isn't what was asked for.
    const [made, { meshes }] = [this.made!, this.design!];
    const names = meshes.map((m) => slug(partName(m)));
    const fine = this.unfinished(await engine.finished(meshes, made.build.round));
    // Every setting as the app keeps it, with each device by its name.
    const { name, models } = this.doc!;
    download(`${slug(name)}.zip`, zipped(name, fine, (_, i) => names[i], made, (_, value) => models[value]?.name ?? value));
  }

  /**
   * A faceplate and a cage to try the latch with, made with the rack's settings, zipped as the parts are. Each
   * zip's name says how its latch is set, to tell tries apart.
   */
  async exportLatchTest() {
    // The rack's settings, none of its devices' own.
    const made = { ...$state.snapshot(this.doc!.project), overrides: [] };
    const { fit, build } = made;
    this.testing = true;
    try {
      const meshes = this.unfinished(await engine.latchTest(made));
      const name = `Latch test, overhang ${build.overhang}°, tongue bend ${fit.strain}%, preload ${fit.preload} mm`;
      const settings = (key: string, value: unknown) => (key === '' ? { fit, build } : value);
      download(`${slug(name)}.zip`, zipped(name, meshes, (m) => `latch-test-${m.kind}`, made, settings));
    } catch (e) {
      this.notice = { text: `Couldn’t make the latch test: ${message(e)}` };
    } finally {
      this.testing = false;
    }
  }

  /** A part as an STL, once it's finished: the mesh on screen may be as built still. */
  async exportPart(part: PartMesh) {
    const [made, name] = [this.made!, fileName(part)];
    const [m] = this.unfinished(await engine.finished([part], made.build.round));
    download(name, stl(m, madeWith(made, m)));
  }

  /** Parts to export, saying so of any the kernel couldn't finish: they go as built. */
  private unfinished(meshes: PartMesh[]): PartMesh[] {
    const sharp = meshes.filter((m) => !m.step).length;
    if (sharp) this.notice = { text: `Couldn’t finish ${sharp} of ${meshes.length} parts: they’re exported as built, sharp, with no STEP file.` };
    return meshes;
  }

  /** The id of the model at a place in the design, which can lag the project as it is. */
  designed(row: number, device: number | null): string | undefined {
    return device === null ? undefined : this.made?.rows[row]?.devices[device];
  }

  /** The model at a place in the rack, if it still exists. */
  model(row: number, device: number | null): Model | undefined {
    const id = device === null ? undefined : this.doc?.project.rows[row]?.devices[device];
    return id ? this.doc?.models[id] : undefined;
  }

  /** Load a model into the worker and the viewer. */
  private async register(id: string, model: Model, bytes?: Uint8Array) {
    if (model.box) {
      const size = $state.snapshot(model.box) as Size;
      this.scenes = { ...this.scenes, [id]: boxScene(size) };
      return engine.box(id, size);
    }
    if (!this.positions.has(id)) {
      const data = bytes ?? (await get<Uint8Array>(id));
      // Gone, or still to download: the core reports the device as missing.
      if (!data) return;
      const { scene, positions } = await loadModel(model.file ?? 'model.glb', data.slice().buffer);
      this.positions.set(id, positions);
      this.scenes = { ...this.scenes, [id]: scene };
    }
    const orientation = { front: model.front, up: model.up, scale: model.scale };
    await engine.mesh(id, this.positions.get(id)!, orientation);
  }

  /**
   * Download the library's models the rack names by their link and this browser hasn't got, each designed in as it
   * lands: a maker's server shouldn't keep the rack from showing. Only over https, as the library's are: a rack's file
   * may be anyone's, and shouldn't make us fetch whatever it names. Another rack opened stops them, and what went
   * wrong for this one is over: it's gone, or about to be tried again.
   */
  private fetchLinks() {
    this.notice = null;
    const { signal } = this.downloads;
    Object.entries(this.doc!.models).forEach(async ([id, model]) => {
      if (!model.link?.startsWith('https://') || this.positions.has(id)) return;
      this.downloading++;
      try {
        const bytes = new Uint8Array(await (await fetchFile(model.link, undefined, signal)).arrayBuffer());
        if (signal.aborted) return;
        await set(id, bytes);
        await this.register(id, model, bytes);
        await this.generate();
      } catch (e) {
        if (!signal.aborted) this.notice = { text: `Couldn’t download ${model.name}: ${message(e)}`, retry: () => this.fetchLinks() };
      } finally {
        this.downloading--;
      }
    });
  }
}

export const studio = new Studio();

const AXES: Record<Direction, Size> = { posX: [1, 0, 0], negX: [-1, 0, 0], posY: [0, 1, 0], negY: [0, -1, 0], posZ: [0, 0, 1], negZ: [0, 0, -1] };
const cross = (a: Size, b: Size): Size => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
/** Which way of a model faces a way in the rack, as it's turned now. */
function turned({ front, up }: Model): (v: Size) => Direction {
  const [f, u] = [AXES[front], AXES[up]];
  const across = cross(u, f);
  return (v) => {
    const d = [0, 1, 2].map((k) => v[0] * across[k] + v[1] * u[k] + v[2] * f[k]);
    return (Object.keys(AXES) as Direction[]).find((k) => AXES[k].every((c, i) => c === d[i]))!;
  };
}

const KINDS: Record<PartKind | 'device', string> = { faceplate: 'Faceplate', leftEar: 'Left ear', rightEar: 'Right ear', cage: 'Cage', clip: 'Clip', device: 'Device' };

/**
 * Unique in the rack: where two devices in a row share a name, their place in it tells them apart. Of a part, or with
 * kind `device`, of a device's model.
 */
export function partName(m: Pick<PartMesh, 'row' | 'device'> & { kind: PartKind | 'device' }): string {
  const name = studio.doc?.models[studio.designed(m.row, m.device) ?? '']?.name;
  const named = (studio.made?.rows[m.row]?.devices ?? []).filter((id) => studio.doc?.models[id]?.name === name);
  const which = name && named.length > 1 ? `${name} (${m.device! + 1})` : name;
  return [`Panel ${rowNumber(m.row)}`, KINDS[m.kind], which].filter(Boolean).join(' · ');
}

/** A panel's number, counting panels only: devices on their own rack ears sit between them. */
export const rowNumber = (row: number) => studio.doc!.project.rows.slice(0, row + 1).filter((r) => !r.racked).length;

const fileName = (m: PartMesh) => `${slug(partName(m))}.stl`;

/**
 * Parts as STL, and as STEP where they have one, each by its name, zipped with what they were made with, as
 * `settings` puts it, in a file beside them: a fit is tuned from the print before, which takes knowing its settings.
 */
function zipped(name: string, meshes: PartMesh[], named: (m: PartMesh, i: number) => string, made: Project, settings: (key: string, value: any) => unknown) {
  const said = JSON.stringify(made, settings, 2);
  const readme = `${name}, made with SnugRack ${import.meta.env.VERSION} on ${new Date().toISOString().slice(0, 10)}.\n\nPrint each part as it lies in its file, without supports.\n\nIts settings, in millimeters and degrees:\n${said}\n`;
  const files = meshes.flatMap((m, i) => [[`${named(m, i)}.stl`, stl(m, madeWith(made, m))] as const, ...(m.step ? [[`${named(m, i)}.step`, strToU8(m.step)] as const] : [])]);
  return zipSync(Object.fromEntries([...files, ['settings.txt', strToU8(readme)] as const]));
}

/** What a part's fit hangs on, for its file to say of itself: the gaps and walls, its device's own where it has them. */
function madeWith({ fit, build, overrides, rows }: Project, m: PartMesh): string {
  const own = m.device === null ? undefined : overrides.find((o) => o.model === rows[m.row]?.devices[m.device!]);
  return `SnugRack ${import.meta.env.VERSION} nest ${fit.nest} cage ${own?.cage ?? fit.cage} collar ${fit.collar} wall ${own?.wall ?? build.wall} air ${own?.air ?? build.air}`;
}

export const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

const mm = (v: number) => `${v.toFixed(1)} mm`;
const round = (v: number) => Math.round(v * 10) / 10;

export function describe(issue: Issue): string {
  switch (issue.kind) {
    case 'missingModel':
      return 'This device’s model is gone. Remove it and import the model again.';
    case 'noOutline':
      return 'Left out: seen from the front it’s too small to fit. Check its scale or size.';
    case 'tooTall':
      return `Left out: it needs ${mm(issue.height)} of height but the panel has ${mm(issue.row)}. Make the panel taller.`;
    case 'tooWide':
      return `Left out: it needs ${mm(issue.width)} across but there’s ${mm(issue.room)} left. Move it to another panel, or make the rack wider.`;
    case 'unlatched': {
      const { need, room } = issue;
      const why =
        need[0] > room[0]
          ? `the latch’s tongues need the device’s top and underside to run flat for ${mm(need[0])}, but they do for ${mm(room[0])}`
          : need[1] > room[1]
            ? `the cage, its collar and the latch need at least ${mm(need[1])} of height, but the panel has ${mm(room[1])}`
            : `the latch’s tongues reach ${mm(need[2])} behind the panel, but the cage ends ${mm(room[2])} behind it`;
      const fix =
        need[1] > room[1] ? 'Make the panel taller, or use thinner walls or less play.' : 'Shorter tongues need less: less preload or play, or more tongue bend.';
      return `Not latched: ${why}, so the cage only slides into its collar. ${fix}`;
    }
    case 'unfinished':
      return `Its ${KINDS[issue.part].toLowerCase()} couldn’t be finished, so it stays as built, with sharp edges and no STEP file: ${issue.why}`;
    case 'stretched':
      return `Its ${KINDS[issue.part].toLowerCase()} is stretched: pieces of it that should meet don’t quite, so the CAD kernel takes points up to ${issue.by.toFixed(2)} mm apart for one. It prints as it shows, but may keep its edges sharp. Changing a clearance or the walls a little usually gets round it.`;
    case 'tooBig': {
      const { part, size, bed, ears, room } = issue;
      const ear = 'align the panel’s devices towards this ear';
      const beside: Record<PartKind, string> = {
        faceplate: `give the device less of the ${mm(room)} of room beside it, spread out or for cables`,
        leftEar: ear,
        rightEar: ear,
        cage: `give the device less of its ${mm(room)} of room for cables`,
        clip: '',
      };
      // Only what would make it smaller: a bigger bed always does.
      const fixes = [
        'Set a bigger printer bed',
        ...(['left', 'right'] as const).filter((_, i) => ears[i]).map((side) => `choose Rack ear, clipped on for the panel’s ${side} end`),
        ...(round(room) > 0 ? [beside[part]] : []),
      ];
      const how = fixes.length > 1 ? `${fixes.slice(0, -1).join('; ')}; or ${fixes.at(-1)}` : fixes[0];
      const why = part === 'cage' ? ' It prints standing on its back.' : part === 'clip' ? ' It’s as long as the panel is tall.' : '';
      const said = (v: number[]) => `${v.map(round).join(' × ')} mm`;
      return `Its ${KINDS[part].toLowerCase()} doesn’t fit the printer bed, even turned or across it: it prints ${said(size)}, on a bed of ${said(bed)}.${why} ${how}.`;
    }
  }
}
