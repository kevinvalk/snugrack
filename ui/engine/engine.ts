// The geometry engine. One worker designs a rack, as a tree per part (the Rust core, `worker.ts`); a few more build
// the parts from their trees, each on its own (the CAD kernel, `brep.ts`). Each request carries an id, so a reply
// always resolves the call that asked for it.

import type { Assembly, Orientation, Part, Project, Solid, Warning } from '../wasm/snugrack.js';
import type { Built, Job, Span, Why } from './brep.ts';
import type { Request } from './worker.ts';

/** A part as built, placed in the rack, with where its own frame is there; and what it's built from, as text. */
export type PartMesh = Pick<Part, 'row' | 'kind' | 'device' | 'bed' | 'origin'> & Omit<Built, 'shape'> & { key: string };

/** What's wrong with a design: what the core says of it, or the kernel of a part it could only close stretched,
 *  `by` so many mm (see `Built`), or couldn't finish at all, and why. */
export type Issue =
  | Warning['issue']
  | { kind: 'stretched'; part: Part['kind']; by: number }
  | { kind: 'unfinished'; part: Part['kind']; why: string };

export type Design = Omit<Assembly, 'parts' | 'warnings'> & { meshes: PartMesh[]; warnings: (Omit<Warning, 'issue'> & { issue: Issue })[] };

/**
 * A worker, and a way to call it. `stop` ends what it's doing, failing its calls, and starts it afresh, as it does
 * of itself when it dies or says it's as good as dead. `revived` then tells the new one what the old one knew.
 */
function worker<Req>(start: () => Worker, revived = () => {}) {
  const pending = new Map<number, { resolve: (v: any) => void; reject: (e: Error) => void }>();
  let next = 1;
  const listening = () => {
    const worker = start();
    worker.onmessage = ({ data }) => {
      const reply = pending.get(data.call);
      pending.delete(data.call);
      if (data.ok) reply?.resolve(data.value);
      else reply?.reject(new Error(data.error));
      if (data.dead) stop('The geometry worker stopped.');
    };
    // If the worker itself fails (out of memory, say), nothing would ever answer: fail every call.
    worker.onerror = (e) => stop(e.message || 'The geometry worker stopped.');
    return worker;
  };
  let it = listening();
  const call = <T,>(req: Req, transfer: Transferable[] = []): Promise<T> => {
    const id = next++;
    return new Promise<T>((resolve, reject) => {
      pending.set(id, { resolve, reject });
      it.postMessage({ ...req, call: id }, transfer);
    });
  };
  const stop = (why = 'Stopped.') => {
    it.terminate();
    for (const { reject } of pending.values()) reject(new Error(why));
    pending.clear();
    it = listening();
    revived();
  };
  return Object.assign(call, { stop });
}

/** The models the core knows, by id: a new core is told of them again. */
const models = new Map<string, Request>();
const core = worker<Request>(
  () => new Worker(new URL('./worker.ts', import.meta.url), { type: 'module' }),
  () => models.forEach((model) => void core(model).catch(() => {})),
);

/** A job for a builder, with what it's for; `slow` when it finishes a part, which takes seconds. */
type Task = { job: Job; id: string; slow: boolean; resolve: (done: any) => void; reject: (e: Error) => void };

/**
 * The kernel can loop on a round for good: a builder that's on one try for this long is stuck. A try takes a few
 * seconds at most.
 */
const STUCK = 30_000;

/** The builders, each with what it's doing; and what waits for one. */
const builders = Array.from({ length: Math.min(4, Math.max(2, navigator.hardwareConcurrency - 1)) }, () => {
  const builder = {
    call: worker<Job>(() => {
      const worker = new Worker(new URL('./brep.ts', import.meta.url), { type: 'module' });
      // Before each try at rounding corners, a builder says which, and none once it's done: stuck on them, it's
      // stopped, and its task fails with them.
      worker.addEventListener('message', ({ data: { trying } }: MessageEvent<{ trying?: Span[] }>) => {
        if (!trying) return;
        clearTimeout(builder.watch);
        if (trying.length) builder.watch = setTimeout(() => {
          builder.task?.reject(Object.assign(new Error('The CAD kernel got stuck rounding a corner.'), { stuck: trying }));
          builder.call.stop();
        }, STUCK);
      });
      return worker;
    }),
    task: undefined as Task | undefined,
    watch: undefined as ReturnType<typeof setTimeout> | undefined,
  };
  return builder;
});
const queue: Task[] = [];

/**
 * What the design as it is needs built, and what each export under way holds on to, which a newer design mustn't
 * take from it: work none of them wants ends.
 */
let design = new Set<string>();
const held = new Set<Set<string>>();
const wanted = (id: string) => design.has(id) || [...held].some((h) => h.has(id));

/** `work`, with what it builds held until it's done. */
async function holding<T>(ids: string[], work: () => Promise<T>): Promise<T> {
  const hold = new Set(ids);
  held.add(hold);
  try {
    return await work();
  } finally {
    held.delete(hold);
  }
}

/** A job done by the next free builder, if it's still wanted. Parts to build go first, and finishing always
 *  leaves a builder free for them: the next design never waits for the last one's rounding. */
function run<T = Built>(job: Job, id: string, slow = false): Promise<T> {
  return new Promise((resolve, reject) => {
    if (!wanted(id)) return reject(new Error('Stopped.'));
    queue.push({ job, id, slow, resolve, reject });
    pump();
  });
}

function pump() {
  for (const builder of builders) {
    if (builder.task) continue;
    const quick = queue.findIndex((t) => !t.slow);
    const spare = builders.filter((b) => !b.task).length > 1;
    const [task] = quick >= 0 ? queue.splice(quick, 1) : spare ? queue.splice(0, 1) : [];
    if (!task) return;
    builder.task = task;
    const done = () => {
      clearTimeout(builder.watch);
      builder.task = undefined;
      pump();
    };
    builder.call(task.job).then(task.resolve, task.reject).finally(done);
  }
}

/** A part as built, sharp, and finished, rounded or not; and its trees, as text: its own, then its holes'. */
type Made = { bed: Part['bed']; trees: string[]; sharp: Promise<Built>; fine: Map<boolean, Promise<Built>> };

/** The parts built lately, by what they're built from: most edits change few, and the rest we have. */
const parts = new Map<string, Made>();
/** How many we keep that nothing wants. */
const SPARE = 32;

function part(key: string, bed: Part['bed'], tree: string, holes: string | null): Made {
  let made = parts.get(key);
  parts.delete(key);
  if (!made) {
    // A piece with holes is cut from what it is without them, which is a part like any other, and likely built.
    const sharp = holes ? part(bed + tree, bed, tree, null).sharp.then(({ shape }) => run({ bed, base: shape!, holes }, key)) : run({ bed, tree }, key);
    made = { bed, trees: holes ? [tree, holes] : [tree], sharp, fine: new Map() };
    sharp.catch(() => parts.get(key)?.sharp === sharp && parts.delete(key));
  }
  parts.set(key, made);
  return made;
}

/** What a part is known by: the face it prints on, its tree and its holes'. */
const key = (p: Part) => p.bed + p.solid + (p.holes ?? '');

/** What building parts takes: each as built without its holes, with them, and finished, round or not. */
const ids = (designed: Part[], round: boolean) => designed.flatMap((p) => [p.bed + p.solid, key(p), `${round} ${key(p)}`]);

/** Parts as built, sharp, each where its own frame is in the rack. */
async function build(designed: Part[]): Promise<PartMesh[]> {
  const built = await Promise.all(designed.map((p) => part(key(p), p.bed, p.solid, p.holes).sharp));
  return designed.map(({ solid: _, holes: __, ...p }, i) => {
    const { shape: ___, placement, ...mesh } = built[i];
    return { ...p, ...mesh, placement: placement.with(12, placement[12] + p.origin[0]).with(13, placement[13] + p.origin[1]), key: key(designed[i]) };
  });
}

export const engine = {
  defaults: () => core<Project>({ type: 'defaults' }),
  mesh(id: string, positions: Float32Array, orientation: Orientation) {
    models.set(id, { type: 'mesh', id, positions, orientation });
    return core<void>(models.get(id)!);
  },
  box(id: string, size: [number, number, number]) {
    models.set(id, { type: 'box', id, size });
    return core<void>(models.get(id)!);
  },
  /** The project's parts, built with every edge as designed, sharp. */
  async generate(project: Project): Promise<Design> {
    const { parts: designed, ...rest } = await core<Assembly>({ type: 'generate', project });
    // Work for what neither this design nor an export wants ends here: still waiting, it's dropped; under way, its
    // builder starts afresh. So a design is never behind the ones typed on the way to it.
    design = new Set(ids(designed, project.build.round));
    for (let i = queue.length; i--; ) if (!wanted(queue[i].id)) queue.splice(i, 1)[0].reject(new Error('Stopped.'));
    for (const builder of builders) if (builder.task && !wanted(builder.task.id)) builder.call.stop();
    const unwanted = [...parts.keys()].filter((id) => !wanted(id));
    for (const id of unwanted.slice(0, Math.max(0, unwanted.length - SPARE))) parts.delete(id);
    const meshes = await build(designed);
    const stretched = meshes.flatMap(({ row, device, kind, stretched: by }) => (by ? [{ row, device, issue: { kind: 'stretched' as const, part: kind, by } }] : []));
    return { ...rest, warnings: [...rest.warnings, ...stretched], meshes };
  },
  /** The latch's test pieces for a project's settings, finished as `finished` does, built beside the design. */
  async latchTest(project: Project): Promise<PartMesh[]> {
    const { parts: designed } = await core<Assembly>({ type: 'latchTest', project });
    const { round } = project.build;
    return holding(ids(designed, round), async () => engine.finished(await build(designed), round));
  },
  /**
   * Parts finished, for an export: whatever design comes next, until they are. One the kernel couldn't finish, or
   * that's no longer kept, stays as built, with no STEP.
   */
  finished(meshes: PartMesh[], round: boolean): Promise<PartMesh[]> {
    const finished = (m: PartMesh) => engine.finish(m, round).then((fine) => fine ?? m, () => m);
    return holding(meshes.flatMap((m) => [m.key, `${round} ${m.key}`]), () => Promise.all(meshes.map(finished)));
  },
  /**
   * A part finished: its edges rounded, if asked, and as STEP. Null for one no longer kept; failing with why where
   * the kernel can't, which asked again, it tries again.
   */
  async finish(mesh: PartMesh, round: boolean): Promise<PartMesh | null> {
    const made = parts.get(mesh.key);
    if (!made) return null;
    if (!made.fine.has(round)) {
      // Again, where the kernel got stuck, without the corners it got stuck on.
      const finished = (shape: Uint8Array, skip: Span[]): Promise<Built> =>
        run({ bed: made.bed, shape, round, skip }, `${round} ${mesh.key}`, true).catch((e) => (e.stuck ? finished(shape, [...skip, ...e.stuck]) : Promise.reject(e)));
      const fine = made.sharp.then(({ shape }) => finished(shape!, []));
      made.fine.set(
        round,
        fine.catch((e) => {
          made.fine.delete(round);
          throw e;
        }),
      );
    }
    const built = await made.fine.get(round)!;
    // It goes where the part as built is.
    return { ...mesh, positions: built.positions, indices: built.indices, grams: built.grams, step: built.step };
  },
  /**
   * What a part is built from: its tree, then that of the holes cut from it last. A note in development traces a spot
   * back to them.
   */
  trees: (mesh: PartMesh): Solid[] => (parts.get(mesh.key)?.trees ?? []).map((text) => JSON.parse(text)),
  /**
   * Why the edge of a part through a point, in the frame it prints in, is no corner the finisher rounds; null for one
   * that is. For such a note too.
   */
  async why(mesh: PartMesh, at: Span['a']): Promise<string | null> {
    const gone = 'its part is no longer in the design';
    const made = parts.get(mesh.key);
    const shape = (await made?.sharp.catch(() => undefined))?.shape;
    if (!made || !shape) return gone;
    return run<Why>({ bed: made.bed, shape, at }, mesh.key).then(
      ({ why }) => why,
      (e: Error) => (wanted(mesh.key) ? `the kernel couldn’t tell: ${e.message}` : gone),
    );
  },
};
