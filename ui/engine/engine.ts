// The geometry engine. One worker designs a rack, as a tree per part (the Rust core, `worker.ts`); a few more build
// the parts from their trees, each on its own (the CAD kernel, `brep.ts`). Each request carries an id, so a reply
// always resolves the call that asked for it.

import wasm from 'occt-wasm/dist/occt-wasm.wasm?url';
import type { Assembly, Orientation, Part, Project, Solid, Warning } from '../wasm/snugrack.js';
import type { Built, Finished, Job, Skip, Span, Why } from './brep.ts';
import type { Request } from './worker.ts';

/** A part as built, placed in the rack, with where its own frame is there; and what it's built from, as text. */
export type PartMesh = Pick<Part, 'row' | 'kind' | 'device' | 'bed' | 'origin'> & Omit<Built, 'source'> & { key: string; step?: string };

// Kernel issues include the measured gap in mm, or the cause of an unfinished part.
export type Issue =
  | Warning['issue']
  | { kind: 'stretched'; part: Part['kind']; by: number }
  | { kind: 'unfinished'; part: Part['kind']; why: string };

export type Design = Omit<Assembly, 'parts' | 'warnings'> & { meshes: PartMesh[]; warnings: (Omit<Warning, 'issue'> & { issue: Issue })[] };

/** Start on demand, including after a crash. A missing worker script mustn't start a loop of retries. */
function worker<Req>(start: (isCurrent: () => boolean) => Worker, restore?: (first: Req) => void) {
  const pending = new Map<number, PromiseWithResolvers<any>>();
  let active: Worker | undefined;
  let next = 0;
  const stop = (error = new Error('Stopped.')) => {
    active?.terminate();
    active = undefined;
    // A worker can die with several calls in flight. None of them will ever get a reply.
    for (const reply of pending.values()) reply.reject(error);
    pending.clear();
  };
  const call = async <T,>(req: Req): Promise<T> => {
    if (!active) {
      const current: Worker = start(() => active === current);
      active = current;
      current.onmessage = ({ data }) => {
        if (current !== active) return;
        const reply = pending.get(data.call);
        if (!reply) return;
        pending.delete(data.call);
        if (data.ok) reply.resolve(data.value);
        else reply.reject(Object.assign(new Error(data.error), { dead: data.dead }));
        if (data.dead) stop(new Error('The geometry worker stopped.'));
      };
      current.onerror = (e) => {
        if (current === active) stop(new Error(e.message || 'The geometry worker stopped.'));
      };
      restore?.(req);
    }
    const call = ++next;
    const reply = Promise.withResolvers<T>();
    active.postMessage({ ...req, call });
    pending.set(call, reply);
    return reply.promise;
  };
  return Object.assign(call, { stop });
}

/** The models the core knows, by id: a new core is told of them again. */
const models = new Map<string, Request>();
const core = worker<Request>(
  () => new Worker(new URL('./worker.ts', import.meta.url), { type: 'module' }),
  (first) => {
    for (const model of models.values()) if (model !== first) void core(model).catch(() => {});
  },
);

type Task = { job: Job; id: string; slow: boolean; cost: number; resolve: (done: any) => void; reject: (e: Error) => void };

// A single fillet can hang indefinitely. Only that attempt gets a deadline.
const STUCK = 30_000;

// We compile the kernel once. If streaming compilation fails each worker loads its own copy.
const kernel = WebAssembly.compileStreaming(fetch(wasm)).catch(() => undefined);

// Each builder keeps the 300–450 MB a large part takes. Cap the pool at six.
const builders = Array.from({ length: Math.min(6, Math.max(2, navigator.hardwareConcurrency - 1)) }, () => {
  const builder = {
    call: worker<Job>((isCurrent) => {
      const worker = new Worker(new URL('./brep.ts', import.meta.url), { type: 'module' });
      void kernel.then((module) => {
        if (isCurrent()) worker.postMessage({ module });
      });
      // A large part can take longer than the deadline to finish. We only time individual fillet attempts.
      worker.addEventListener('message', ({ data: { onHang } }: MessageEvent<{ onHang?: Skip | null }>) => {
        const task = builder.task;
        if (onHang === undefined || !task || !isCurrent()) return;
        clearTimeout(builder.watch);
        if (onHang === null) return;
        builder.watch = setTimeout(() => {
          if (builder.task !== task) return;
          const error = new Error('The CAD kernel got stuck rounding a corner.');
          builder.call.stop(Object.assign(error, { stuck: onHang }));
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

// A new design can cancel obsolete work, except for parts an export still needs.
let design = new Set<string>();
const held = new Set<Set<string>>();
const wanted = (id: string) => design.has(id) || [...held].some((h) => h.has(id));

async function holding<T>(ids: string[], work: () => Promise<T>): Promise<T> {
  const hold = new Set(ids);
  held.add(hold);
  try {
    return await work();
  } finally {
    held.delete(hold);
  }
}

// Start large jobs first within each priority. The tree or saved solid size estimates the cost.
// Keep one builder free for the next design while finishing parts.
function run<T = Built>(job: Job, id: string, slow = false): Promise<T> {
  const cost = 'tree' in job ? job.tree.length : ('base' in job ? job.base : job.source.shape).length;
  return new Promise((resolve, reject) => {
    if (!wanted(id)) return reject(new Error('Stopped.'));
    queue.push({ job, id, slow, cost, resolve, reject });
    queueMicrotask(pump);
  });
}

function pump() {
  if (!queue.length) return;
  let free = builders.filter((b) => !b.task).length;
  if (!free) return;
  queue.sort((a, b) => Number(a.slow) - Number(b.slow) || b.cost - a.cost);
  for (const builder of builders) {
    if (builder.task) continue;
    if (!queue.length || (queue[0].slow && free === 1)) return;
    const task = queue.shift()!;
    free--;
    builder.task = task;
    const done = () => {
      clearTimeout(builder.watch);
      builder.task = undefined;
      pump();
    };
    builder.call(task.job).then(task.resolve, task.reject).finally(done);
  }
}

type Made = { trees: string[]; sharp: Promise<Built>; fine: Map<boolean, Finished | Promise<Finished>> };

/** The parts built lately, by what they're built from: most edits change few, and the rest we have. */
const parts = new Map<string, Made>();
const SPARE = 32;

function part(key: string, bed: Part['bed'], tree: string, holes: string | null): Made {
  let made = parts.get(key);
  parts.delete(key);
  if (!made) {
    // A piece with holes is cut from what it is without them, which is a part like any other, and likely built.
    const sharp = holes ? part(bed + tree, bed, tree, null).sharp.then(({ source }) => run({ bed, base: source.shape, holes }, key)) : run({ bed, tree }, key);
    made = { trees: holes ? [tree, holes] : [tree], sharp, fine: new Map() };
    sharp.catch(() => parts.get(key)?.sharp === sharp && parts.delete(key));
  }
  parts.set(key, made);
  return made;
}

const key = (p: Part) => p.bed + p.solid + (p.holes ?? '');

/** What building parts takes: each as built without its holes, with them, and finished, round or not. */
const ids = (designed: Part[], round: boolean) => designed.flatMap((p) => [p.bed + p.solid, key(p), `${round} ${key(p)}`]);

const build = (designed: Part[], round: boolean): Promise<PartMesh>[] =>
  designed.map(async (d) => {
    const { solid: _, holes: __, ...p } = d;
    const id = key(d);
    const made = part(id, d.bed, d.solid, d.holes);
    const { source: ___, placement, ...mesh } = await made.sharp;
    const fine = made.fine.get(round);
    const placed = placement.with(12, placement[12] + p.origin[0]).with(13, placement[13] + p.origin[1]);
    return { ...p, ...mesh, ...(fine instanceof Promise ? undefined : fine), placement: placed, key: id };
  });

export const engine = {
  read: (project?: Project) => core<Project>({ type: 'read', project }),
  mesh(id: string, positions: Float32Array, orientation: Orientation) {
    models.set(id, { type: 'mesh', id, positions, orientation });
    return core<void>(models.get(id)!);
  },
  box(id: string, size: [number, number, number]) {
    models.set(id, { type: 'box', id, size });
    return core<void>(models.get(id)!);
  },
  remove(id: string) {
    if (models.delete(id)) void core({ type: 'remove', id }).catch(() => {});
  },
  async generate(project: Project): Promise<Omit<Design, 'meshes'> & { parts: (Pick<Part, 'row' | 'kind' | 'device'> & { mesh: Promise<PartMesh> })[] }> {
    const { parts: designed, ...rest } = await core<Assembly>({ type: 'generate', project });
    // Work for what neither this design nor an export wants ends here: still waiting, it's dropped; under way, its
    // builder starts afresh. So a design is never behind the ones typed on the way to it.
    design = new Set(ids(designed, project.build.round));
    for (let i = queue.length; i--; ) if (!wanted(queue[i].id)) queue.splice(i, 1)[0].reject(new Error('Stopped.'));
    for (const builder of builders) if (builder.task && !wanted(builder.task.id)) builder.call.stop();
    const unwanted = [...parts.keys()].filter((id) => !wanted(id));
    for (const id of unwanted.slice(0, Math.max(0, unwanted.length - SPARE))) parts.delete(id);
    const meshes = build(designed, project.build.round);
    // A part a newer design stopped is no failure, and its caller may have stopped waiting for it.
    meshes.forEach((mesh) => mesh.catch(() => {}));
    return { ...rest, parts: designed.map(({ row, kind, device }, i) => ({ row, kind, device, mesh: meshes[i] })) };
  },
  async latchTest(project: Project): Promise<PartMesh[]> {
    const { parts: designed } = await core<Assembly>({ type: 'latchTest', project });
    const { round } = project.build;
    return holding(ids(designed, round), async () => engine.finished(await Promise.all(build(designed, round)), round));
  },
  // Keep every requested part until export finishes. A failed finish still leaves the sharp mesh.
  finished(meshes: PartMesh[], round: boolean): Promise<PartMesh[]> {
    const finished = (m: PartMesh) => engine.finish(m, round).then((fine) => fine ?? m, () => m);
    return holding(meshes.flatMap((m) => [m.key, `${round} ${m.key}`]), () => Promise.all(meshes.map(finished)));
  },
  // A failed attempt can be retried. A part evicted from the cache returns null.
  async finish(mesh: PartMesh, round: boolean): Promise<PartMesh | null> {
    const made = parts.get(mesh.key);
    if (!made) return null;
    if (!made.fine.has(round)) {
      // A trap needs a fresh worker. Give the upright corners their own try on it.
      const fine = made.sharp.then(({ source }) => {
        const finish = (skip?: Skip): Promise<Finished> =>
          run<Finished>({ source, round, skip }, `${round} ${mesh.key}`, true)
            .catch((e) => {
              if (e.stuck) return finish(Array.isArray(skip) ? [...skip, ...e.stuck] : e.stuck);
              if (e.dead && round && !skip) return finish('chamfers');
              throw e;
            });
        return finish();
      });
      made.fine.set(round, fine);
      fine.then((done) => made.fine.set(round, done), () => made.fine.delete(round));
    }
    return { ...mesh, ...await made.fine.get(round)! };
  },
  // Feedback traces a spot through the part and its cable holes.
  trees: (mesh: PartMesh): Solid[] => (parts.get(mesh.key)?.trees ?? []).map((text) => JSON.parse(text)),
  // A feedback spot uses print coordinates. Null means the finisher considers the edge eligible.
  async why(mesh: PartMesh, at: Span['a']): Promise<string | null> {
    const gone = 'its part is no longer in the design';
    const source = (await parts.get(mesh.key)?.sharp.catch(() => undefined))?.source;
    if (!source) return gone;
    return run<Why>({ source, at }, mesh.key).then(
      ({ why }) => why,
      (e: Error) => (wanted(mesh.key) ? `the kernel couldn’t tell: ${e.message}` : gone),
    );
  },
};
