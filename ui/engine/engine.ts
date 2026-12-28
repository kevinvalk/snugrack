// The geometry engine. One worker designs a rack, as a tree per part (the Rust core, `worker.ts`); a few more build
// the parts from their trees, each on its own (the CAD kernel, `brep.ts`). Each request carries an id, so a reply
// always resolves the call that asked for it.

import wasm from 'occt-wasm/dist/occt-wasm.wasm?url';
import type { Assembly, Orientation, Part, Project, RackEars, Solid, Warning } from '../wasm/snugrack.js';
import type { Built, Finished, Job, Skip, Span, Why } from './brep.ts';
import type { Request } from './worker.ts';

/** A part as built, placed in the rack, with where its own frame is there; and what it's built from, as text. */
export type PartMesh = Pick<Part, 'row' | 'kind' | 'device' | 'bed' | 'origin'> & Omit<Built, 'source'> & {
  key: string;
  /** Undefined while finishing, null when the sharp solid is final. */
  rounded?: Uint8Array | null;
};
export type ExportPart = PartMesh & { step?: string };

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

// Start large jobs first within each priority. The tree or saved solid size estimates the cost.
// Keep one builder free for the next design while finishing parts.
function run<T = Built>(job: Job, id: string, slow = false): Promise<T> {
  const cost = 'tree' in job ? job.tree.length : ('base' in job ? job.base : 'step' in job ? job.step : job.source.shape).length;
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

type Made = { trees: string[]; sharp: Promise<Built>; fine?: Finished | Promise<Finished> };

/** The parts built lately, by what they're built from: most edits change few, and the rest we have. */
const parts = new Map<string, Made>();
const SPARE = 32;

function part(key: string, bed: Part['bed'], tree: string, holes: string | null): Made {
  let made = parts.get(key);
  parts.delete(key);
  if (!made) {
    // A piece with holes is cut from what it is without them, which is a part like any other, and likely built.
    const sharp = holes ? part(bed + tree, bed, tree, null).sharp.then(({ source }) => run({ bed, base: source.shape, holes }, key)) : run({ bed, tree }, key);
    made = { trees: holes ? [tree, holes] : [tree], sharp };
    sharp.catch(() => parts.get(key)?.sharp === sharp && parts.delete(key));
  }
  parts.set(key, made);
  return made;
}

const key = (p: Part) => p.bed + p.solid + (p.holes ?? '');

export const isBracket = ({ bed }: Pick<Part, 'bed'>) => bed === 'mill' || bed === 'side';

async function build(d: Part, round: boolean): Promise<PartMesh> {
  const { solid, holes, ...p } = d;
  const id = key(d);
  // Both brackets keep their exact profiles and the same STEP datum. Only the STL turns onto its side.
  const made = part(id, isBracket(p) ? 'mill' : p.bed, solid, holes);
  const { source: _, placement, ...mesh } = await made.sharp;
  if (p.bed === 'side') mesh.size = [mesh.size[0], mesh.size[2], mesh.size[1]];
  const fine = !round || isBracket(p) ? { rounded: null } : made.fine;
  // An ear's stock runs back, up and out from the case. Turn the left one over about the depth axis.
  const side = p.kind === 'leftEar' ? -1 : 1;
  const placed = isBracket(p)
    ? [0, 0, -1, 0, 0, side, 0, 0, side, 0, 0, 0, ...p.origin, 1]
    : placement.with(12, placement[12] + p.origin[0]).with(13, placement[13] + p.origin[1]);
  return { ...p, ...mesh, ...(fine instanceof Promise ? undefined : fine), placement: placed, key: id };
}

// STEP carries a timestamp. Reuse it for as long as we have the exact solid, including duplicate placements.
const steps = new WeakMap<Uint8Array, Promise<{ step: string }>>();

export const engine = {
  read: (project?: Project) => core<Project>({ type: 'read', project }),
  checkEar: (project: Project, ear: RackEars) => core<Issue | undefined>({ type: 'checkEar', project, ear }),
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
    const { round } = project.build;
    design = new Set(designed.flatMap((p) => round ? [p.bed + p.solid, key(p), 'round ' + key(p)] : [p.bed + p.solid, key(p)]));
    for (let i = queue.length; i--; ) if (!wanted(queue[i].id)) queue.splice(i, 1)[0].reject(new Error('Stopped.'));
    for (const builder of builders) if (builder.task && !wanted(builder.task.id)) builder.call.stop();
    const unwanted = [...parts.keys()].filter((id) => !wanted(id));
    for (const id of unwanted.slice(0, Math.max(0, unwanted.length - SPARE))) parts.delete(id);
    const requested = designed.map((part) => {
      const { row, kind, device } = part;
      const mesh = build(part, round);
      // A newer design may cancel this part after its caller stopped waiting.
      mesh.catch(() => {});
      return { row, kind, device, mesh };
    });
    return { ...rest, parts: requested };
  },
  // Hold a snapshot while edits continue. Only an archive or a machined part needs STEP, once per unique solid.
  async finished(meshes: PartMesh[], zip = false): Promise<ExportPart[]> {
    const hold = new Set(meshes.flatMap((m) => [m.key, 'round ' + m.key]));
    held.add(hold);
    try {
      return await Promise.all(meshes.map(async (m) => {
        const part = await engine.finish(m).catch(() => null) ?? m;
        if (part.rounded === undefined || (!zip && m.bed !== 'mill')) return part;
        const source = (await parts.get(m.key)?.sharp)?.source;
        if (!source) return part;
        const shape = part.rounded ?? source.shape;
        let step = steps.get(shape);
        if (!step) {
          step = run<{ step: string }>({ step: shape, transform: part.rounded ? undefined : source.transform }, m.key);
          steps.set(shape, step);
          step.catch(() => steps.delete(shape));
        }
        return { ...part, ...await step.catch(() => undefined) };
      }));
    } finally {
      held.delete(hold);
    }
  },
  // A failed attempt can be retried. A part evicted from the cache returns null.
  async finish(mesh: PartMesh): Promise<PartMesh | null> {
    if (mesh.rounded !== undefined) return mesh;
    const made = parts.get(mesh.key);
    if (!made) return null;
    if (!made.fine) {
      // A trap needs a fresh worker. Give the upright corners their own try on it.
      const fine = made.sharp.then(({ source }) => {
        const finish = (skip?: Skip): Promise<Finished> =>
          run<Finished>({ source, skip }, 'round ' + mesh.key, true)
            .catch((e) => {
              if (e.stuck) return finish(Array.isArray(skip) ? [...skip, ...e.stuck] : e.stuck);
              if (e.dead && !skip) return finish('chamfers');
              throw e;
            });
        return finish();
      });
      made.fine = fine;
      fine.then((done) => made.fine = done, () => made.fine = undefined);
    }
    return { ...mesh, ...await made.fine };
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
