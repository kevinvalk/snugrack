// The project and model descriptions live in localStorage. Imported files are large, so we keep them in IndexedDB.

import { get, setMany } from 'idb-keyval';
import { tick, untrack } from 'svelte';
import { MediaQuery, SvelteMap, SvelteSet } from 'svelte/reactivity';
import { engine } from './engine/engine.ts';
import type { Design, Issue, PartMesh } from './engine/engine.ts';
import { boxScene, download, fetchFile, loadModel, packParts, packRack, slug, stl, unpackRack, type LoadedModel, type Rack } from './files.ts';
import type { Blank, Direction, Hole, Orientation, Override, PanelCode, PartKind, Project, RackEars, Row } from './wasm/snugrack.js';

export type Size = [number, number, number];

export interface Model extends Orientation {
  name: string;
  /** A plain box of this size, or the name of an imported file kept in IndexedDB under the model id. */
  box?: Size;
  file?: string;
  /** Where a model from the library came from: a rack's file has only this of it, its maker's to pass on, not ours. */
  link?: string;
}

const PRO_MAX_16_PAD = { padLength: 35, padWidth: 13, padDepth: 2, padRadius: 3 };

export function rackEars(model: string, { file, name }: Model, size?: number[]): RackEars {
  const sku = (file ?? name).replace(/\.(glb|stl)$/i, '');
  const flat = {
    model, enabled: true, fdm: false, thickness: 3, radius: 2.5, first: 15, pitch: 25, rowSpacing: 0, offset: 0,
    bore: 4.5, flat: true, countersink: 8.4, head: 3, padDepth: 0, padWidth: 9.4, padLength: 0, padRadius: 0,
  };
  if (/^(USW[- ])?Pro[- ]Max[- ]16([- ]PoE)?$/i.test(sku)) {
    // Both models center the opening 39.4 mm behind the case front at mid-height. We measured the
    // pitch and pad depth on the hardware because the models include the covers.
    const pitch = 22;
    return { ...flat, first: 39.4 - pitch / 2, pitch, flat: false, ...PRO_MAX_16_PAD };
  }

  // The full-width UniFi cases we measured have about 4 mm per side for the arm and its screws.
  // G2 recorders have a different pattern. Leave them and unfamiliar cases for the user to measure.
  const [width, height] = size ?? [];
  const full = width >= 440 && width < 445;
  const standard = full && /^(USW-|UDM-|EFG$|EF-|ECS-|EAV-|UNAS-Pro|UNVR(-Pro)?$|USP-|UACC-ETH-SP-)/i.test(sku);
  if (standard || /^USW-LR-Switch-8-PoE$/i.test(sku)) {
    const rowSpacing = height > 85 && height < 90 ? 68.4 : height > 42 && height < 46 ? 25 : 0;
    if (rowSpacing) return { ...flat, first: 17.5, rowSpacing, thickness: 2.5, radius: 1, flat: false };
  }
  return flat;
}

export function sameEars(ears: RackEars, defaults: RackEars) {
  return (Object.keys(defaults) as (keyof RackEars)[]).every((key) => ears[key] === defaults[key]);
}

export interface Doc {
  name: string;
  project: Project;
  models: Record<string, Model>;
  railHoles?: 'square' | 'round';
}

/** A panel (a row, to the core), a device in it, or one of the device's holes; null for the rack itself. */
export type Selection = { row: number; device: number | null; hole?: number } | null;
export type Place = { row: number; device: number };

type Status = { busy: true } | { busy: false; ms?: number; error?: string };

const KEY = 'snugrack.doc';
const EXAMPLE = `${import.meta.env.BASE_URL}example.snugrack`;
// We wait a second between edits before spending a worker on finishing.
const PAUSE = 1000;
// index.html reads the same preference before the first paint.
const SCHEME = 'snugrack.scheme';
type Scheme = 'light' | 'dark';
/** The Build settings that show under Rack: Faceplate pieces and Printer bed, which the Build section's reset leaves. */
const UNDER_RACK = ['split', 'bed'] as const;

// Two builds can share a version minute. Remember the commit, starting here if the old one left the history.
export function unreadChanges(commits: { id: string }[], markRead = false) {
  const key = 'snugrack.changes';
  let count = 0;
  try {
    const seen = localStorage.getItem(key);
    const index = commits.findIndex((c) => c.id === seen);
    if (!markRead && index >= 0) count = index;
    else if (commits.length) localStorage.setItem(key, commits[0].id);
  } catch { /* Without storage we can still show the history. */ }
  return new Set(commits.slice(0, count));
}

class Studio {
  doc = $state<Doc | null>(null);
  design = $state.raw<Design | null>(null);
  units = $derived(this.design?.rows.reduce((sum, row) => sum + row.units, 0) ?? 0);
  status = $state.raw<Status>({ busy: true });
  selection = $state.raw<Selection>(null);
  // Tests wait for a new design by number, even if it finishes in a single frame.
  designs = $state(0);
  saves = $state(0);
  saveError = $state<string>();
  temporary = $state<string>();
  measured = $state.raw<(Place & { mm: number }) | null>(null);
  notice = $state.raw<{ text: string; retry?: () => void } | null>(null);
  private pending = new SvelteSet<string>();
  downloading = $derived(this.pending.size);
  example = $state.raw<Rack | null>(null);
  private opening = 0;
  /** The open rack's downloads: aborted when another opens, so none of theirs ends up on it. */
  private downloads = new AbortController();
  exporting = $state(false);
  /** Keep each viewer scene and its triangles together, including while its model is off the rack. */
  loaded = new SvelteMap<string, LoadedModel>();
  // Save the bytes we opened, even if decoding failed or another tab replaced the file under the same id.
  files = new Map<string, Uint8Array>();
  private latest = 0;
  private shown = 0;
  finishing = $state(0);
  private system = new MediaQuery('(prefers-color-scheme: dark)');
  scheme = $state.raw((document.documentElement.dataset.scheme ?? null) as Scheme | null);
  defaults = $state.raw<Project | null>(null);
  // The viewer uses the last designed project until the new one has placements.
  made = $state.raw<Project | null>(null);
  /** One snapshot per project edit, shared by every design of it, including a retry or a model turned. */
  project = $derived($state.snapshot(this.doc?.project));
  // The preview can change width as models arrive. A spare off the rack doesn't hold up printing.
  waiting = $derived(this.project?.rows.some((row) => row.devices.some((id) => this.pending.has(id))));
  warnings = $derived((this.design?.warnings ?? [])
    .filter(({ issue }) => issue.kind !== 'missingModel' || !this.pending.has(issue.id))
    .map((w) => {
      const { row, device, issue } = w;
      const report = row === null ? null : this.design?.rows[row];
      const racked = row !== null && this.made?.rows[row]?.racked;
      const panel = row !== null && !racked && `Panel ${rowNumber(row)}`;
      const name = row !== null && device !== null && (this.doc?.models[this.designed(row, device) ?? '']?.name ?? 'device');
      const place = row === null ? 'Rack' : [panel, name].filter(Boolean).join(', ');
      const omitted = device !== null && (!report?.devices[device] || (racked && !report.bracket));
      return { ...w, omitted, text: `${place}: ${describe(issue)}` };
    }));

  /** A first visit opens the example, if there is one. Later visits restore the browser’s saved rack. */
  async start() {
    this.status = { busy: true };
    const example = fetchFile(EXAMPLE).then(unpackRack).catch(() => null);
    void example.then((rack) => (this.example = rack));
    let saved: string | null = null;
    try {
      saved = localStorage.getItem(KEY);
    } catch (e) {
      // We cannot tell whether there is a rack here. Even if writes work, never save the example over it.
      this.temporary = message(e) || 'Storage unavailable';
    }
    try {
      await this.open(saved ?? example, false);
    } catch (e) {
      const action = !this.defaults ? 'load the design engine' : saved === null ? 'open the example' : 'open the saved rack';
      if (!this.doc) this.status = { busy: false, error: `Couldn’t ${action}: ${message(e)}` };
    }
  }

  /** Check a rack before asking to discard our work. Opening another while we wait supersedes this one. */
  async open(input: File | string | Rack | null | Promise<Rack | null>, ask = true, selection: Selection = null) {
    const token = ++this.opening;
    try {
      const source = await (input instanceof File ? unpackRack(input) : input);
      if (token !== this.opening) return;
      const defaults = this.defaults ??= await engine.read();
      const saved: (Doc & { imports?: string[] }) | null = typeof source === 'string' ? JSON.parse(source) : null;
      const rack = typeof source === 'string' ? null : source;
      const document = saved ?? rack?.doc;
      const doc = document ? await this.read(document, defaults) : { name: 'My rack', project: structuredClone(defaults), models: {} };
      if (token !== this.opening) return;
      if (ask && !confirm(`Throw away this rack and ${document ? `open “${doc.name}”` : 'start an empty one'}? This can’t be undone.`)) return;

      // Decode before publishing. A lost or unreadable model leaves a warning without losing the rest of the rack.
      const files = new Map<string, Uint8Array>();
      const loaded = new Map<string, LoadedModel>();
      await Promise.allSettled(Object.entries(doc.models).map(async ([id, model]) => {
        if (model.box) return;
        const incoming = rack?.files[id];
        const known = this.loaded.get(id);
        if (!incoming && model.link && this.doc?.models[id]?.link === model.link && known?.positions) return loaded.set(id, known);

        // Only a browser restore can look up an import by id. Older saves had no list of present imports.
        const recover = saved && (saved.imports === undefined || saved.imports.includes(id));
        const key = model.link ? ['library', model.link] : recover ? id : undefined;
        const bytes = incoming ?? (key && await get<Uint8Array>(key));
        if (!bytes) return;
        if (!model.link) files.set(id, bytes);
        loaded.set(id, await loadModel(model.file ?? 'model.glb', bytes.slice().buffer));
      }));
      if (token !== this.opening) return;
      const error = rack ? await this.store([...files]) : undefined;
      if (token !== this.opening) return;
      if (error) this.temporary = error;
      this.files = files;
      this.downloads.abort();
      this.pending.clear();
      this.downloads = new AbortController();
      for (const id of this.loaded.keys()) if (!loaded.has(id)) this.release(id);
      for (const [id, model] of Object.entries(doc.models)) void this.register(id, model, loaded.get(id)).catch(() => {});
      this.status = { busy: true };
      this.shown = ++this.latest;
      this.design = null;
      this.made = null;
      this.finishing = 0;
      this.doc = doc;
      this.selection = selection;
      this.measured = null;
      this.fetchLinks();
    } catch (e) {
      if (token !== this.opening) return;
      if (!ask) throw e;
      const name = input instanceof File ? input.name : 'rack';
      this.notice = { text: `Couldn’t open ${name}: ${message(e)}` };
    }
  }

  /** Fill missing and formerly empty settings. The core checks the result and drops obsolete fields. */
  private async read({ name, models, project: p, railHoles }: Doc, defaults: Project): Promise<Doc> {
    if (typeof name !== 'string' || !p.rows.length || !models || typeof models !== 'object' || Array.isArray(models)) throw new Error('Invalid rack.');
    for (const { name, box, file, link, front, up, scale } of Object.values(models)) {
      if (typeof name !== 'string' || !Object.hasOwn(AXES, front) || !Object.hasOwn(AXES, up) || !Number.isFinite(scale)
        || (box != null && (!Array.isArray(box) || box.length !== 3 || !box.every(Number.isFinite)))
        || (file != null && typeof file !== 'string') || (link != null && typeof link !== 'string')) throw new Error('Invalid device.');
    }
    const fill = <T extends object>(base: T, saved: T) => ({
      ...base, ...Object.fromEntries(Object.entries(saved).filter(([, v]) => v !== null)),
    });
    const project = await engine.read({
      ...fill(defaults, p),
      rows: p.rows.map((row) => ({ ...fill(defaults.rows[0], row), devices: row.devices })),
      // Racks saved before the rail gap was configurable always used 2 mm.
      fit: fill({ ...defaults.fit, rail: 2 }, p.fit),
      build: fill(defaults.build, p.build),
      holes: (p.holes ?? []).map(({ diameter, ...hole }: Hole & { diameter?: number }) =>
        diameter === undefined ? hole : { ...hole, width: diameter, height: diameter }),
      // A blank faceplate's room was in front only, as `room`.
      blanks: (p.blanks ?? []).map(({ room = 0, ...b }: Partial<Blank> & { model: string; room?: number }) => ({ front: room, back: 0, left: 0, right: 0, ...b })),
    });
    // Both earlier Pro Max 16 presets used an estimated 0.8 mm depth. Match the whole preset so we
    // keep custom dimensions, including a deliberate choice of separate pads.
    for (const ear of project.ears) {
      const model = models[ear.model];
      // A zero diameter used to select a flat seat. Keep both measurements across seat changes.
      if (!ear.countersink) Object.assign(ear, { flat: true, countersink: 8.4 });
      if (!model || ear.padDepth !== 0.8) continue;
      const preset = rackEars(ear.model, model);
      if (!preset.padLength) continue;
      const shallow = { ...preset, enabled: ear.enabled, flat: ear.flat, padDepth: 0.8, padWidth: 12.6, padLength: 34.6 };
      const split = { ...shallow, flat: true, padWidth: 9.4, padLength: 0, padRadius: 0 };
      if (sameEars(ear, shallow) || sameEars(ear, split)) Object.assign(ear, PRO_MAX_16_PAD);
    }
    return { name, models, project, railHoles };
  }

  // Feedback carries the model the rack actually used, including library downloads.
  async modelFile(id: string) {
    const link = this.doc?.models[id]?.link;
    return link ? get<Uint8Array>(['library', link]) : this.files.get(id);
  }

  /** Removing the last copy leaves a model available to add again, with all its settings, until forgotten. */
  forget(id: string) {
    const { project, models } = this.doc!;
    if (project.rows.some((row) => row.devices.includes(id))) return;
    if (!confirm(`Forget ${models[id].name} and its settings in this rack? This can’t be undone.`)) return;
    project.holes = project.holes.filter((h) => h.model !== id);
    project.overrides = project.overrides.filter((o) => o.model !== id);
    project.blanks = project.blanks.filter((b) => b.model !== id);
    project.ears = project.ears.filter((e) => e.model !== id);
    delete models[id];
    this.files.delete(id);
    this.release(id);
  }

  /** Other racks and old notes may still need the stored file. */
  private release(id: string) {
    this.loaded.delete(id);
    engine.remove(id);
  }

  // An imported file must be stored before its document. A library download is only a cache for the link.
  private async store(files: [IDBValidKey, Uint8Array][]) {
    if (this.temporary || !files.length) return;
    try {
      await setMany(files);
    } catch (e) {
      return message(e) || 'Storage unavailable';
    }
  }

  // Library models travel as links. Only the maker can redistribute the files.
  async saveFile() {
    const doc = this.doc!;
    if (this.checkingEar) await this.checkingEar;
    if (this.doc !== doc) return;
    const missing = Object.entries(doc.models).flatMap(([id, m]) => m.file && !m.link && !this.files.has(id) ? [m.name] : []);
    if (missing.length && !confirm(`Missing model files for ${missing.join(', ')}. Save this rack without them?`)) return;
    try {
      download(`${slug(doc.name)}.snugrack`, packRack({ doc, files: Object.fromEntries(this.files) }));
    } catch (e) {
      this.notice = { text: `Couldn’t save ${doc.name}: ${message(e)}`, retry: () => this.saveFile() };
    }
  }

  get dark() {
    return (this.scheme ?? (this.system.current ? 'dark' : 'light')) === 'dark';
  }

  setScheme(scheme: Scheme | null) {
    this.scheme = scheme;
    if (scheme) document.documentElement.dataset.scheme = scheme;
    else delete document.documentElement.dataset.scheme;
    try {
      if (scheme) localStorage.setItem(SCHEME, scheme);
      else localStorage.removeItem(SCHEME);
    } catch (e) {
      this.notice = { text: `Couldn’t save the theme: ${message(e)}` };
    }
  }

  private checkingEar = $state.raw<Promise<void> | null>(null);
  earError = $state.raw<{ project: Project; ear: RackEars; key: keyof RackEars; text: string } | null>(null);
  current = $derived(!this.checkingEar && this.project === this.made);

  // Apply measurements in order. A reset or another document replaces the ear being edited.
  async editEar(ear: RackEars, key: keyof RackEars, value: number | boolean) {
    const active = () => this.doc?.project.ears.includes(ear);
    const check = this.checkingEar = Promise.resolve(this.checkingEar).then(async () => {
      if (!active()) return;
      // The other seat's measurement is offered only when a switch needs a different screw.
      const switching = (key === 'head' && !ear.flat) || (key === 'countersink' && ear.flat);
      const change = switching ? { [key]: value, flat: !ear.flat } : { [key]: value };
      let project, issue;
      do {
        project = this.project!;
        issue = await engine.checkEar(project, { ...ear, ...change });
        if (!active()) return;
      } while (project !== this.project);
      this.earError = issue ? { project, ear, key: switching ? 'flat' : key, text: describe(issue) } : null;
      if (!issue) Object.assign(ear, change);
    }).catch((e) => {
      if (active()) this.earError = { project: this.project!, ear, key, text: message(e) };
    });
    await check;
    if (this.checkingEar === check) this.checkingEar = null;
  }

  get grams() {
    return (this.design?.meshes ?? []).reduce((sum, m) => sum + (m.bed === 'mill' ? 0 : m.grams), 0);
  }

  /** Reads the whole document, so an effect that calls this re-runs on any change. */
  save() {
    if (!this.doc) return;
    if (this.temporary) {
      this.saveError = `Use Save rack to keep your work. ${this.temporary}`;
      return;
    }
    try {
      localStorage.setItem(KEY, JSON.stringify({ ...this.doc, imports: [...this.files.keys()] }));
      this.saveError = undefined;
      untrack(() => this.saves++);
    } catch (e) {
      this.saveError = message(e) || 'Storage unavailable';
    }
  }

  // Keep the last mesh in each slot until its replacement arrives. A later design takes over all slots.
  async generate(project = this.project) {
    if (!project) return;
    const token = ++this.latest;
    const started = performance.now();
    this.status = { busy: true };
    try {
      const { parts, ...design } = await engine.generate(project);
      if (token !== this.latest) return;
      // The same part in the same place stays as it shows, finished maybe, unless its edges are to be otherwise.
      const [was, round] = [this.design?.meshes ?? [], this.made?.build.round === project.build.round];
      const slot = ({ row, device, kind }: Pick<PartMesh, 'row' | 'device' | 'kind'>) => `${row} ${device} ${kind}`;
      const previous = new Map(was.map((m) => [slot(m), m]));
      const shown = parts.map((p) => previous.get(slot(p)));
      const same = (m: PartMesh, built: PartMesh) => round && m.key === built.key && m.origin.every((x, i) => x === built.origin[i]);
      const show = () => (this.design = { ...design, meshes: shown.filter((m) => m !== undefined) });
      [this.shown, this.made] = [token, project];
      show();
      const built = await Promise.all(
        parts.map(async ({ mesh }, i) => {
          const built = await mesh;
          if (token !== this.shown) return built;
          if (!shown[i] || !same(shown[i], built)) {
            shown[i] = built;
            show();
          }
          return built;
        }),
      );
      if (token !== this.shown) return;
      const stretched = built.flatMap(({ row, device, kind, stretched: by }) => (by ? [{ row, device, issue: { kind: 'stretched' as const, part: kind, by } }] : []));
      this.design = { ...this.design!, warnings: [...design.warnings, ...stretched] };
      if (token !== this.latest) return;
      this.status = { busy: false, ms: performance.now() - started };
      this.designs++;
      this.finish(token, started);
    } catch (e) {
      if (token === this.latest) this.status = { busy: false, error: message(e) };
    }
  }

  async importModel(file: File, into: number | null, known: { front?: Direction; up?: Direction; link?: string } = {}) {
    const doc = this.doc!;
    const id = crypto.randomUUID();
    // glTF is Y-up; STLs come from CAD tools, which mostly put Z up and the front towards -Y.
    const stl = file.name.toLowerCase().endsWith('.stl');
    const [front, up] = [known.front ?? (stl ? 'negY' : 'posZ'), known.up ?? (stl ? 'posZ' : 'posY')];
    const model: Model = { name: file.name.replace(/\.[^.]+$/, ''), front, up, scale: 1, file: file.name, link: known.link };
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      if (doc !== this.doc) return;
      const loaded = await loadModel(file.name, bytes.slice().buffer);
      if (doc !== this.doc) return;
      const error = await this.store([[model.link ? ['library', model.link] : id, bytes]]);
      if (doc !== this.doc) return;
      await this.register(id, model, loaded);
      if (doc !== this.doc) return this.release(id);
      if (!model.link) {
        this.files.set(id, bytes);
        if (error) this.temporary = error;
      }
    } catch (e) {
      this.release(id);
      if (doc === this.doc) this.notice = { text: `Couldn’t read ${file.name}: ${message(e)}` };
      return;
    }
    this.notice = null;
    doc.models[id] = model;
    this.place(id, into);
  }

  addBox(into: number | null, supply = false) {
    const id = crypto.randomUUID();
    const model: Model = { name: supply ? 'Power supply' : 'Box', front: 'posZ', up: 'posY', scale: 1, box: supply ? [150, 30, 60] : [200, 30, 120] };
    if (supply) this.doc!.project.blanks.push({ model: id, front: 0, back: 0, left: 40, right: 40 });
    // What the core doesn't get to know, the design reports missing.
    void this.register(id, model).catch(() => {});
    this.doc!.models[id] = model;
    this.place(id, into);
  }

  // With no destination we add a standalone device. A row can disappear during a download, too.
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

  // Tip the top or bottom forward, or turn about the vertical. A box just swaps its dimensions.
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

  holes({ row, device }: Place): Hole[] {
    const { rows, holes } = this.doc!.project;
    return rows[row]?.racked ? [] : holes.filter((h) => h.model === rows[row]?.devices[device]);
  }

  /** A hole for a cable through the faceplate, in the device's frame: `x` from its middle, `y` up from its bottom. */
  addHole(at: Place, x: number, y: number) {
    const model = this.doc!.project.rows[at.row].devices[at.device];
    this.doc!.project.holes.push({ model, x: round(x), y: round(y), width: 10, height: 10 });
    this.selection = { ...at, hole: this.holes(at).length - 1 };
  }

  // Changing back to a nest discards cable clearances, so the user can cancel.
  setBlank(id: string, blank: boolean) {
    const blanks = this.doc!.project.blanks;
    if (blank) blanks.push({ model: id, front: 30, back: 0, left: 0, right: 0 });
    else if (confirm('Give this device an open faceplate again? Its room for cables is forgotten.')) blanks.splice(blanks.findIndex((b) => b.model === id), 1);
    return blanks.some((b) => b.model === id);
  }

  // Null lets the device inherit this setting again.
  setOwn<K extends Exclude<keyof Override, 'model'>>(id: string, key: K, value: Override[K]) {
    const overrides = this.doc!.project.overrides;
    if (!overrides.some((o) => o.model === id)) overrides.push({ model: id, air: null, wall: null, vents: null, cage: null });
    const own = overrides.find((o) => o.model === id)!;
    own[key] = value;
    if ([own.air, own.wall, own.vents, own.cage].every((v) => v === null)) overrides.splice(overrides.indexOf(own), 1);
  }

  atDefaults(section: 'build' | 'fit') {
    const now: Record<string, any> = this.doc!.project[section];
    return Object.entries(this.defaults?.[section] ?? {}).every(([key, value]) => UNDER_RACK.some((k) => k === key) || now[key] === value);
  }

  reset(section: 'build' | 'fit') {
    if (!confirm(`Put the ${section === 'build' ? 'Build' : 'Fit'} settings back to their defaults?`)) return;
    const project = this.doc!.project;
    if (section === 'build') project.build = { ...this.defaults!.build, ...Object.fromEntries(UNDER_RACK.map((key) => [key, project.build[key]])) };
    else project.fit = { ...this.defaults!.fit };
  }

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
    const token = ++this.latest;
    this.status = { busy: true };
    const model = this.doc!.models[id];
    await this.register(id, model).catch(() => {});
    if (token === this.latest && this.doc?.models[id] === model) await this.generate();
  }

  addRow() {
    const rows = this.doc!.project.rows;
    rows.push({ ...rows[rows.length - 1], racked: false, devices: [] });
    this.selection = { row: rows.length - 1, device: null };
  }

  // Return focus to the layout after the selected item disappears.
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

  // An edit during the pause cancels finishing. Once started, only a design still on screen can receive parts.
  private finish(token: number, started: number) {
    const { meshes } = this.design!;
    this.finishing = meshes.filter((m) => m.rounded === undefined).length;
    if (!this.finishing) return;
    setTimeout(() => token === this.latest && meshes.forEach(async (mesh, part) => {
      if (mesh.rounded !== undefined) return;
      let fine: PartMesh | null = null;
      let why: string | undefined;
      try {
        fine = await engine.finish(mesh);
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
    }), Math.max(0, PAUSE - (performance.now() - started)));
  }

  /** Capture all names and settings before we wait. The user can keep editing during export. */
  async export(part?: PartMesh) {
    const [made, design, doc] = [this.made!, this.design!, this.doc!];
    const meshes = part ? [part] : design.meshes;
    const names = meshes.map(partName);
    const name = part ? names[0] : doc.name;
    this.exporting = true;
    try {
      const record = part ? '' : this.record();
      const fine = await engine.finished(meshes, !part);
      if (fine.some((m) => m.bed === 'mill' && !m.step)) throw new Error('Couldn’t write a rack ear as STEP. Try again.');
      const issues = fine.flatMap((m, i) => {
        if (m.rounded === undefined) return [`${names[i]} couldn’t be finished. Exported sharp as STL.`];
        if (!part && !m.step) return [`${names[i]} has only an STL. Try again for STEP.`];
        return [];
      });
      if (issues.length && doc === this.doc) this.notice = { text: issues.join(' ') };
      if (part) {
        const [m] = fine;
        if (m.step) download(`${slug(name)}.step`, new TextEncoder().encode(m.step));
        else download(`${slug(name)}.stl`, stl(m, madeWith(design, made, m)));
      } else {
        const parts = fine.map((mesh, i) => ({ mesh, name: names[i], header: madeWith(design, made, mesh) }));
        download(`${slug(name)}.zip`, await packParts(parts, record + issues.join('\n')));
      }
    } catch (e) {
      if (doc === this.doc) this.notice = { text: `Couldn’t export ${name}: ${message(e)}` };
    } finally {
      this.exporting = false;
    }
  }

  private record() {
    const [made, design] = [this.made!, this.design!];
    const { meshes, panel, rows } = design;
    const { name, models } = this.doc!;
    const marks = rows.flatMap(({ devices }, row) => devices.flatMap((d, device) => {
      if (!d?.mark) return [];
      const { code, joint, panel } = d.mark;
      const fields = [partName({ row, device, kind: 'cage' }), code, `Joint ${joint}`];
      if (panel) fields.push(`Panel code ${panel.code}`, `Faceplate ${panel.id}`, pieceName(panel));
      return [fields.filter(Boolean).join(' · ')];
    }));
    // The rack keeps the preferred stock. The machining record needs the actual stock in this export.
    const ears = made.ears.map((ear) => {
      const index = made.rows.findIndex((r) => r.racked && r.devices[0] === ear.model);
      return { ...ear, ...rows[index]?.bracket };
    });
    const namesById = Object.fromEntries(Object.entries(models).map(([id, model]) => [id, model.name]));
    const settings = JSON.stringify({ ...made, ears, models: namesById }, null, 2);
    const warnings = this.warnings.map((w) => w.text);
    return `${name}, made with SnugRack ${import.meta.env.VERSION} on ${new Date().toISOString().slice(0, 10)}.\n`
      + `Settings and models (S) ${design.settings} · Source (C) ${design.source}\n\n`
      + (warnings.length ? `Check before making these parts\n${warnings.join('\n')}\n\n` : '')
      + `Rails span ${mm(panel.overallWidth, 2)} outside to outside. Panels with ears span ${mm(panel.width, 2)}.\n\n`
      + (meshes.some((m) => m.bed !== 'mill') ? 'Print each STL as it lies in its file, without supports.\n\n' : '')
      + (meshes.some((m) => m.bed === 'side')
          ? `Printed rack ears fit a ${mm(panel.railOpening, 2)} opening. Verify screw clearance and strength before use.\n\n` : '')
      + (meshes.some((m) => m.bed === 'mill')
          ? `Machine the STEP-only ears for a ${mm(panel.railOpening, 2)} opening with ${mm(panel.holeSpacing, 2)} between rail holes.\n`
          + 'Verify both sides, hole spacing, pads, screw seats, thread depth and rails before cutting.\n\n'
          : '')
      + (marks.length ? 'Match the four characters on each cage and collar. Check the device and depth.\n'
        + 'The left column groups faceplates. Count pieces from the left as seen from the front.\n'
        + `For repeated codes compare the full IDs.\n${marks.join('\n')}\n\n` : '')
      + `Its settings, in millimeters and degrees:\n${settings}\n`;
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

  private async register(id: string, { box, front, up, scale }: Model, loaded = this.loaded.get(id)) {
    if (box) {
      const size = $state.snapshot(box) as Size;
      this.loaded.set(id, { scene: boxScene(size) });
      return engine.box(id, size);
    }
    if (!loaded?.positions) return;
    this.loaded.set(id, loaded);
    return engine.mesh(id, loaded.positions, { front, up, scale });
  }

  // Let the rack appear while library models arrive. A rack can come from anyone, so we only follow HTTPS links.
  private fetchLinks() {
    this.notice = null;
    const { signal } = this.downloads;
    Object.entries(this.doc!.models).forEach(async ([id, model]) => {
      if (!model.link?.startsWith('https://') || this.loaded.has(id) || this.pending.has(id)) return;
      const current = () => !signal.aborted && this.doc?.models[id] === model;
      this.pending.add(id);
      try {
        const bytes = new Uint8Array(await (await fetchFile(model.link, undefined, signal)).arrayBuffer());
        if (!current()) return;
        const loaded = await loadModel(model.file ?? 'model.glb', bytes.slice().buffer);
        if (!current()) return;
        await this.store([[['library', model.link], bytes]]);
        if (current()) await this.register(id, model, loaded);
        if (current()) await this.generate();
      } catch (e) {
        if (current()) this.notice = { text: `Couldn’t download ${model.name}: ${message(e)}`, retry: () => this.fetchLinks() };
      } finally {
        if (!signal.aborted) this.pending.delete(id);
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

export function pieceName(panel: PanelCode | null) {
  return panel && panel.pieces > 1 ? `Piece ${panel.piece} of ${panel.pieces}` : '';
}

// Repeated names in one row need their device numbers, too.
export function partName(m: Pick<PartMesh, 'row' | 'device'> & { kind: PartKind | 'device' }): string {
  const name = studio.doc?.models[studio.designed(m.row, m.device) ?? '']?.name;
  const named = (studio.made?.rows[m.row]?.devices ?? []).filter((id) => studio.doc?.models[id]?.name === name);
  const which = name && named.length > 1 ? `${name} (${m.device! + 1})` : name;
  const place = studio.made?.rows[m.row]?.racked ? `Rack device ${m.row + 1}` : `Panel ${rowNumber(m.row)}`;
  return [place, KINDS[m.kind], which].filter(Boolean).join(' · ');
}

/** A panel's number, counting panels only: devices on their own rack ears sit between them. */
export const rowNumber = (row: number) => studio.doc!.project.rows.slice(0, row + 1).filter((r) => !r.racked).length;

// Keep both IDs intact in the 80-byte STL header, even with unusually long decimal settings.
function madeWith({ settings, source }: Design, { fit, build, overrides, rows }: Project, m: PartMesh): string {
  const header = `SnugRack ${import.meta.env.VERSION} S${settings} C${source}`;
  if (m.bed === 'side') return `${header} Print on L side`;
  const own = m.device === null ? undefined : overrides.find((o) => o.model === rows[m.row]?.devices[m.device!]);
  const dims = [fit.nest, own?.cage ?? fit.cage, fit.collar, own?.wall ?? build.wall, own?.air ?? build.air];
  const full = `${header} ${dims.join('/').replace(/\b0\./g, '.')}`;
  return full.length <= 80 ? full : header;
}

export const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

const mm = (v: number, precision = 1) => `${v.toFixed(precision)} mm`;
const round = (v: number) => Math.round(v * 10) / 10;

export function describe(issue: Issue): string {
  switch (issue.kind) {
    case 'railWidth':
      return `Use rails at least ${mm(issue.min)} wide to clear the mounting holes.`;
    case 'sharedCode':
      return `Different joints share ${issue.code}. Check the joint IDs in settings.txt before pairing.`;
    case 'sharedPanelCode':
      return `Different faceplates share ${issue.code}. Check the faceplate IDs in settings.txt before assembly.`;
    case 'railOpening':
      return 'Leave an opening between the rails. The overall width must exceed the width of both rails together.';
    case 'missingModel':
      if (studio.files.has(issue.id)) return 'This device’s model is unreadable. Save rack keeps the original file.';
      if (studio.doc?.models[issue.id]?.link?.startsWith('https://')) return 'Couldn’t download the model. Try again or reopen the rack.';
      return 'This device’s model is gone. Remove it and import the model again.';
    case 'cableHole': {
      const problem = {
        miss: 'misses the faceplate',
        catch: 'cuts a latch catch',
        slot: 'cuts the locating slot',
        joint: 'enters the clearance for a faceplate joint',
        rails: 'is wider than the rail opening',
      };
      return `Cable hole ${issue.hole + 1} ${problem[issue.conflict]}. Move or resize it.`;
    }
    case 'noOutline':
      return 'Left out: seen from the front it’s too small to fit. Check its scale or size.';
    case 'tooTall':
      return `Left out: it needs ${mm(issue.height)} of height but the panel has ${mm(issue.row)}. Make the panel taller.`;
    case 'tooWide':
      return `Left out: it needs ${mm(issue.width)} across but there’s ${mm(issue.room)} left. Move it to another panel, or make the rack wider.`;
    case 'earClearance':
      return `Each side needs ${mm(issue.need, 2)} to clear the rail and has ${mm(issue.room, 2)}. Check the rack opening and screw dimensions.`;
    case 'earStock':
      return 'Check the device width. Use at least 0.5 mm for the thickness and, for machining, the inside radius.';
    case 'earBore':
      return 'Use a bore of at least 1 mm.';
    case 'earHead':
      return 'Head height must be zero or more, including the washer.';
    case 'earSink':
      return `Use a countersink at least ${mm(issue.min)} wide for this bore.`;
    case 'earPads':
      return 'Use zero pad depth for flat sides. Pads must be at least 0.1 mm deep and fit within the case.';
    case 'earPadWidth':
      return `Make the pad at least ${mm(issue.min)} wide to leave material around the screw holes.`;
    case 'earPadLength':
      return `Use a pad at least ${mm(issue.min)} long to span both holes, or zero for separate pads.`;
    case 'earPadRadius':
      return `Use a pad radius between zero and ${mm(issue.max)}.`;
    case 'earPitch':
      return `Space the holes at least ${mm(issue.min)} apart to keep the seats and pads clear of each other.`;
    case 'earRows':
      return `Space the rows at least ${mm(issue.min)} apart, or set row spacing to zero for a single row.`;
    case 'earDepth':
      return issue.first >= issue.last ? 'The device is too shallow for these holes and the inside corner.'
        : `Keep both hole centers between ${mm(issue.first)} and ${mm(issue.last)} from the front of the case.`;
    case 'earOffset':
      return issue.max < 0 ? 'The holes or pads are taller than the mounting surface.'
        : `Keep the hole pattern within ${mm(issue.max)} of mid-height or reduce the row spacing, pad or seat diameter.`;
    case 'unlatched': {
      const { need, room } = issue;
      const why =
        need[0] > room[0]
          ? `the latch’s tongues need the device’s top and underside to run flat for ${mm(need[0])}, but they do for ${mm(room[0])}`
          : need[1] > room[1]
            ? `the cage, its collar and the latch need at least ${mm(need[1])} of height, but the panel has ${mm(room[1])}`
            : `the latch’s tongues reach ${mm(need[2])} behind the panel, but the cage ends ${mm(room[2])} behind it`;
      const fix =
        need[0] > room[0] ? 'For shorter tongues, reduce preload or increase tongue bend.'
          : need[1] > room[1] ? 'Make the panel taller or use thinner walls.'
          : 'Reduce the collar depth or faceplate thickness.';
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
