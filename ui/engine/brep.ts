// Parts built by a CAD kernel. OpenCascade builds the core's tree as a sketch would be: outlines as lines and arcs,
// extruded, lofts as flat faces, joined and cut as surfaces, not triangles. So it knows the edges a part has, can
// round them, and writes the part as STEP. Each of these workers builds one part at a time (see `engine.ts`).

import { OcctKernel, type ShapeHandle, type Vec3 } from 'occt-wasm';
// @ts-expect-error: occt-wasm ships no types for its Emscripten glue.
import glue from 'occt-wasm/dist/occt-wasm.js';
import wasm from 'occt-wasm/dist/occt-wasm.wasm?url';
import type { Part, Solid } from '../wasm/snugrack.js';

/**
 * A part to build, sharp: from its tree, as text, or from the `base` it is without its holes, by cutting those. Or
 * the `shape` either gave, to finish: rounded, if asked, but for the corners to `skip`, and as STEP. Or that shape
 * to say why the edge through a point of it, as it prints, is no corner we round.
 */
export type Job = { bed: Part['bed'] } & (
  | { tree: string }
  | { base: Uint8Array; holes: string }
  | { shape: Uint8Array; round: boolean; skip: Span[] }
  | { shape: Uint8Array; at: Vec3 }
);

/** A corner by where it runs: from, to, and how long. */
export type Span = { a: Vec3; b: Vec3; length: number };

/** Why an edge is no corner we round; null for one that is. */
export type Why = { why: string | null };

/** A built part, oriented for printing and centered on the bed. */
export type Built = {
  positions: Float32Array;
  indices: Uint32Array;
  /** Print frame to the part's own, column-major. */
  placement: number[];
  /** Print size: x, y, z. */
  size: [number, number, number];
  /** Filament, for PLA or PETG. */
  grams: number;
  /** How far apart, in mm, the kernel had to take points for one to close the part as built: 0 for a sound one. */
  stretched: number;
  /** The solid as the kernel keeps it, to finish it from; and finished, as STEP. */
  shape?: Uint8Array;
  step?: string;
};

type P2 = [number, number];
type P3 = [number, number, number];
type Segment = { a: P2; b: P2; m?: P2 };

/**
 * The kernel, from the module `engine.ts` compiles once for all builders and sends each first: one started afresh
 * then builds a cage as fast as one that's been at it a while, where with a module of its own it takes half a second
 * longer. Without one, it loads its own.
 */
let given: (module?: WebAssembly.Module) => void;
const kernel = new Promise<WebAssembly.Module | undefined>((resolve) => (given = resolve)).then((module) =>
  OcctKernel.init(
    module
      ? { createModule: (options) => glue({ ...options, instantiateWasm: (imports: WebAssembly.Imports, done: (i: WebAssembly.Instance) => void) => done(new WebAssembly.Instance(module, imports)) }) }
      : { wasm },
  ),
);
let k: OcctKernel;

/** About right for PLA and PETG. */
const DENSITY = 1.25;
/** A part stretched by less than this is sound: about the core's resolution, and far more than a curve's loose box
 *  has over its precise one. */
const SOUND = 0.01;
/** How much a corner is rounded: SHARE of the narrower face beside it, so two rounds of a thin wall leave a flat
 *  between them, without which the kernel fails; up to a millimeter, down to the nearest of these. The kernel rounds
 *  well one radius at a time, and few radii take few tries. */
const [SHARE, RADII] = [0.45, [1, 0.75, 0.5, 0.25]];
/** How much of its length an edge must rise, as the part prints, to count as running up: leaning 15°, as a joint's
 *  dovetail does, still. */
const UPRIGHT = Math.cos((15 * Math.PI) / 180);
/** Corners are rounded this many at a time. Past this many tries that fail without the kernel saying which corner is
 *  at fault, the ones left, the smallest and shortest, stay as built: the same ones on any machine. */
const [BATCH, FAILS] = [16, 12];
/** How far a sketch's lines and arcs may lie from the outline they're fitted to: about the core's resolution, to
 *  which its curves are chords. */
const [LINE, ARC] = [0.004, 0.025];
const TESSELLATION = { linearDeflection: 0.02, angularDeflection: 0.3 };

const v = (p: number[]): Vec3 => ({ x: p[0], y: p[1], z: p[2] ?? 0 });
const dist = (p: number[], q: number[]) => Math.hypot(...p.map((x, i) => x - q[i]));
const area = (c: P2[]) => c.reduce((s, p, i) => s + p[0] * c[(i + 1) % c.length][1] - c[(i + 1) % c.length][0] * p[1], 0) / 2;
function inside(c: P2[], p: number[]): boolean {
  let within = false;
  for (let i = 0, j = c.length - 1; i < c.length; j = i++) {
    const [a, b] = [c[i], c[j]];
    if (a[1] > p[1] !== b[1] > p[1] && p[0] < ((b[0] - a[0]) * (p[1] - a[1])) / (b[1] - a[1]) + a[0]) within = !within;
  }
  return within;
}

self.onmessage = async ({ data }: MessageEvent<(Job & { call: number }) | { module?: WebAssembly.Module }>) => {
  if (!('call' in data)) return given(data.module);
  const { call, ...job } = data;
  try {
    k ??= await kernel;
    const value = build(job);
    const transfer = 'why' in value ? [] : [value.positions.buffer, value.indices.buffer, ...(value.shape ? [value.shape.buffer] : [])];
    self.postMessage({ call, ok: true, value }, { transfer });
  } catch (err) {
    // A kernel that trapped is in no state to go on: whoever called starts another.
    self.postMessage({ call, ok: false, error: message(err), dead: trapped(err) });
  }
};

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Whether the kernel trapped: occt-wasm hands every error on as its own, keeping only the message, so a trap is known
 *  by the words each browser gives one. */
const trapped = (e: unknown) => /unreachable|out of bounds|call stack|recursion|signature/i.test(message(e));

function build(job: Job): Built | Why {
  const start = k.checkpoint();
  try {
    let solid: ShapeHandle;
    if ('shape' in job) solid = k.fromBREPBinary(job.shape);
    else {
      const whole = 'base' in job ? k.cutAll(k.fromBREPBinary(job.base), evaluate(JSON.parse(job.holes))) : one(evaluate(JSON.parse(job.tree)));
      const solids = k.getSubShapes(k.unifySameDomain(whole), 'solid');
      if (solids.length !== 1) throw new Error(`The CAD kernel built ${solids.length} pieces of this part, not one.`);
      [solid] = solids;
    }
    // Turned bed down and centered in the kernel's doubles: the mesh we hand out is float32, and moving it after
    // that would round vertices onto each other. Where the part as built goes, the finished one does too: rounding
    // takes nothing off its ends that matters.
    const r = TURN[job.bed];
    const box = k.getBoundingBox(solid);
    // Pieces that should meet and don't quite, the kernel joins all the same, by taking whatever lies that near
    // for one, and such a part rounds no more. Its loose box is the precise one and as much again all round.
    const loose = k.getBoundingBox(solid, { precise: false });
    const stretched = (loose.xmax - loose.xmin - (box.xmax - box.xmin)) / 2;
    // Each row of the turn picks one axis, maybe reversed, so the turned box is the box's sides rearranged.
    const [lo, hi] = [[box.xmin, box.ymin, box.zmin], [box.xmax, box.ymax, box.zmax]];
    const turned = r.map((row) => {
      const [i, sign] = [row.findIndex((c) => c !== 0), row.find((c) => c !== 0)!];
      return sign > 0 ? [lo[i], hi[i]] : [-hi[i], -lo[i]];
    });
    const t = [-(turned[0][0] + turned[0][1]) / 2, -(turned[1][0] + turned[1][1]) / 2, -turned[2][0]];
    const placed = k.transform(solid, r.flatMap((row, i) => [...row, t[i]]));
    if ('at' in job) {
      // The point comes off a mesh, whose edges lie a few microns off ours.
      const [edge] = edges(placed, []).sort((p, q) => off(job.at, p) - off(job.at, q));
      return { why: edge && off(job.at, edge) < 0.05 ? (edge.why ?? null) : 'no straight edge of the part as built runs here' };
    }
    // Undo the translation, then the turn: its inverse is its transpose, whose columns, as placement lists them, are
    // its rows.
    const back = [0, 1, 2].map((j) => -r.reduce((sum, row, i) => sum + row[j] * t[i], 0));
    const placement = [...r.flatMap((row) => [...row, 0]), ...back, 1];
    const size = turned.map(([a, b]) => b - a) as Built['size'];
    const sharp = { solid: placed, mesh: welded(k.meshShape(placed, TESSELLATION)) };
    const fine = 'round' in job && job.round ? rounded(sharp, size, job.skip) : sharp;
    return {
      positions: fine.mesh.positions,
      indices: fine.mesh.indices,
      placement,
      size,
      grams: (fine.mesh.volume / 1000) * DENSITY,
      stretched: stretched > SOUND ? stretched : 0,
      ...('round' in job ? { step: quietly(() => k.exportStep(fine.solid)) } : { shape: k.toBREPBinary(solid) }),
    };
  } finally {
    k.releaseSince(start);
  }
}

/** The kernel reports on every file it writes, to the console. */
function quietly<T>(f: () => T): T {
  const log = console.log;
  console.log = () => {};
  try {
    return f();
  } finally {
    console.log = log;
  }
}

type Mesh = { positions: Float32Array; indices: Uint32Array; volume: number };

/**
 * A mesh's triangles on points they share, and the volume they close: the kernel gives each face its own points
 * along the edges it shares with the next, a hair apart at most. Throws unless they close, every edge of a triangle
 * the other way round on one next to it: what the kernel couldn't build as one sound solid doesn't. A face too small
 * or too thin for its mesher leaves a hole, though, which we close.
 */
function welded({ positions, indices }: { positions: Float32Array; indices: Uint32Array }): Mesh {
  const [points, corners, edges] = [[] as number[], [] as number[], new Map<number, number>()];
  // Points by where they are to a tenth of a micron: across and along as one number, then up, with the point's index.
  const columns = new Map<number, number[]>();
  const SIDE = 2 ** 26;
  const id = (i: number) => {
    const p = [positions[3 * i], positions[3 * i + 1], positions[3 * i + 2]];
    const [x, y, z] = p.map((c) => Math.round(c * 1e4));
    const column = columns.get(x * SIDE + y) ?? columns.set(x * SIDE + y, []).get(x * SIDE + y)!;
    let n = 0;
    while (n < column.length && column[n] !== z) n += 2;
    if (n === column.length) column.push(z, points.push(...p) / 3 - 1);
    return column[n + 1];
  };
  let volume = 0;
  for (let f = 0; f < indices.length; f += 3) {
    const [a, b, c] = [3 * id(indices[f]), 3 * id(indices[f + 1]), 3 * id(indices[f + 2])];
    if (a === b || b === c || c === a) continue;
    corners.push(a / 3, b / 3, c / 3);
    for (const [from, to] of [[a, b], [b, c], [c, a]]) edges.set((from / 3) * SIDE + to / 3, (edges.get((from / 3) * SIDE + to / 3) ?? 0) + 1);
    const [px, py, pz, qx, qy, qz, rx, ry, rz] = [points[a], points[a + 1], points[a + 2], points[b], points[b + 1], points[b + 2], points[c], points[c + 1], points[c + 2]];
    volume += (px * (qy * rz - qz * ry) + py * (qz * rx - qx * rz) + pz * (qx * ry - qy * rx)) / 6;
  }
  const open = new Error('The CAD kernel couldn’t build this part as one closed solid.');
  // The edges with none the other way round, each as the one that's missing: they run round the holes.
  const round = new Map<number, number>();
  for (const [edge, count] of edges) {
    const [from, to] = [Math.floor(edge / SIDE), edge % SIDE];
    if (count !== 1) throw open;
    if (edges.has(to * SIDE + from)) continue;
    if (round.has(to)) throw open;
    round.set(to, from);
  }
  while (round.size) {
    const hole = [round.keys().next().value!];
    for (let at = round.get(hole[0]); at !== hole[0]; at = round.get(at)) {
      if (at === undefined || hole.length > 16) throw open;
      hole.push(at);
    }
    // Three edges are round a triangle that's missing, whatever its size; more could be round anything, unless small.
    const across = [0, 1, 2].map((c) => hole.map((n) => points[3 * n + c])).map((xs) => Math.max(...xs) - Math.min(...xs));
    if (hole.length > 3 && Math.hypot(...across) > 2 * RADII[0]) throw open;
    hole.forEach((n) => round.delete(n));
    corners.push(...hole.slice(2).flatMap((n, i) => [hole[0], hole[i + 1], n]));
  }
  if (!(volume > 0)) throw new Error('The CAD kernel built nothing of this part.');
  return { positions: Float32Array.from(points), indices: Uint32Array.from(corners), volume };
}

const one = (shapes: ShapeHandle[]) => (shapes.length === 1 ? shapes[0] : k.fuseAll(shapes));

/** The shapes whose union `s` is: they stay apart until something needs them as one, and cut all at once. */
function evaluate(s: Solid): ShapeHandle[] {
  switch (s.op) {
    case 'extrude':
      return prism(s);
    case 'loft':
      return [loft(s.rings as P3[][])];
    case 'revolve': {
      // Turned round y, which then becomes z.
      const turned = sketched((wire) => k.revolve(k.makeFace(wire(s.contour as P2[])), { point: v([0, 0]), direction: v([0, 1]) }, 2 * Math.PI));
      return [k.translate(k.transform(turned, AXIS.x), s.at[0], s.at[1], 0)];
    }
    case 'union':
      return s.children.flatMap(evaluate);
    case 'difference': {
      const [base, tools] = [one(evaluate(s.base)), s.cut.flatMap(evaluate)];
      return [tools.length ? k.cutAll(base, tools) : base];
    }
    case 'label':
      return evaluate(s.solid);
  }
}

// Prism profiles use cyclic axes: X -> (y, z), Y -> (z, x). Row-major, three by four.
/** How each face is turned onto the bed, row by row: the back faces -z already; the front turns over about X. */
const TURN: Record<Part['bed'], number[][]> = {
  back: [[1, 0, 0], [0, 1, 0], [0, 0, 1]],
  front: [[1, 0, 0], [0, -1, 0], [0, 0, -1]],
};

const AXIS = { x: [0, 0, 1, 0, 1, 0, 0, 0, 0, 1, 0, 0], y: [0, 1, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0] };

function prism({ axis, contours, lo, hi }: Extract<Solid, { op: 'extrude' }>): ShapeHandle[] {
  // An outline that runs out to a point and back the same way encloses nothing there.
  const spikeless = (c: P2[]) => {
    c = [...c];
    for (let i = 0; c.length > 2 && i < c.length; ) {
      const [a, b, d] = [c[(i + c.length - 1) % c.length], c[i], c[(i + 1) % c.length]];
      if (dist(b, d) < 1e-6 || dist(a, d) < 1e-6) c.splice(i, 1), (i = Math.max(i - 1, 0));
      else i++;
    }
    return c;
  };
  const outlines = (contours as P2[][]).map(spikeless).filter((c) => c.length > 2 && Math.abs(area(c)) > 1e-6);
  // Filled by the non-zero rule: a hole is an outline wound the other way inside one; on its own it's solid.
  const outers = outlines.filter((c) => area(c) > 0);
  const holes = outlines.filter((c) => area(c) < 0);
  const loose = holes.filter((h) => !outers.some((o) => inside(o, h[0])));
  return [...outers, ...loose.map((h) => [...h].reverse())].map((o) => {
    const mine = holes.filter((h) => !loose.includes(h) && inside(o, h[0]));
    const solid = sketched((wire) => {
      const face = mine.length ? k.addHolesInFace(k.makeFace(wire(o)), mine.map(wire)) : k.makeFace(wire(o));
      return k.extrude(face, 0, 0, hi - lo);
    });
    const moved = k.translate(solid, 0, 0, lo);
    return axis === 'z' ? moved : k.transform(moved, AXIS[axis]);
  });
}

/**
 * What `build` makes of outlines sketched as lines and arcs; one that came out wrong, as round a cusp can, stays the
 * chords it was.
 */
function sketched(build: (wire: (c: P2[]) => ShapeHandle) => ShapeHandle): ShapeHandle {
  try {
    const solid = build(sketch);
    if (k.isValid(solid)) return solid;
  } catch {}
  return build(polyline);
}

const polyline = (c: number[][]) => k.makeWire(c.map((p, i) => k.makeLineEdge(v(p), v(c[(i + 1) % c.length]))));
const sketch = (c: P2[]) => k.makeWire(fit(c).map((s) => (s.m ? k.makeArcEdge(v(s.a), v(s.m), v(s.b)) : k.makeLineEdge(v(s.a), v(s.b)))));

/** A sketch back from an outline: its points, chords of what it stands for, as lines and arcs, each as long as fits. */
function fit(points: P2[]): Segment[] {
  const c = points.filter((p, i) => dist(p, points[(i + 1) % points.length]) > 1e-6);
  const n = c.length;
  const at = (i: number) => c[((i % n) + n) % n];
  const turn = (i: number) => {
    const [u, w] = [[at(i)[0] - at(i - 1)[0], at(i)[1] - at(i - 1)[1]], [at(i + 1)[0] - at(i)[0], at(i + 1)[1] - at(i)[1]]];
    return Math.atan2(u[0] * w[1] - u[1] * w[0], u[0] * w[0] + u[1] * w[1]);
  };
  const line = (i: number, j: number) => {
    const [a, b] = [at(i), at(j)];
    const l = dist(a, b);
    for (let q = i + 1; q < j; q++) if (Math.abs((at(q)[0] - a[0]) * (b[1] - a[1]) - (at(q)[1] - a[1]) * (b[0] - a[0])) / l > LINE) return false;
    return true;
  };
  // The middle of the arc from i to j, if every point and every chord's middle between them lies on one circle.
  const arc = (i: number, j: number): P2 | null => {
    const [a, b, d] = [at(i), at((i + j) >> 1), at(j)];
    const det = 2 * (a[0] * (b[1] - d[1]) + b[0] * (d[1] - a[1]) + d[0] * (a[1] - b[1]));
    if (j - i < 3 || Math.abs(det) < 1e-9) return null;
    const [A, B, D] = [a, b, d].map((p) => p[0] * p[0] + p[1] * p[1]);
    const o: P2 = [(A * (b[1] - d[1]) + B * (d[1] - a[1]) + D * (a[1] - b[1])) / det, (A * (d[0] - b[0]) + B * (a[0] - d[0]) + D * (b[0] - a[0])) / det];
    const r = dist(a, o);
    let sign = 0;
    for (let q = i; q <= j; q++) {
      const mid = [(at(q)[0] + at(q + 1)[0]) / 2, (at(q)[1] + at(q + 1)[1]) / 2];
      if (Math.abs(dist(at(q), o) - r) > ARC || (q < j && Math.abs(dist(mid, o) - r) > ARC)) return null;
      const t = q > i && q < j ? Math.sign(turn(q)) : 0;
      if (sign && t && t !== sign) return null;
      sign ||= t;
    }
    const from = Math.atan2(a[1] - o[1], a[0] - o[0]);
    let to = Math.atan2(d[1] - o[1], d[0] - o[0]);
    while (sign > 0 ? to <= from : to >= from) to += sign > 0 ? 2 * Math.PI : -2 * Math.PI;
    if (r > 2000 || Math.abs(to - from) > 1.9 * Math.PI) return null;
    return [o[0] + r * Math.cos((from + to) / 2), o[1] + r * Math.sin((from + to) / 2)];
  };
  // From the sharpest corner, so runs end where the outline does.
  let start = 0;
  for (let i = 1; i < n; i++) if (Math.abs(turn(i)) > Math.abs(turn(start))) start = i;
  const out: Segment[] = [];
  for (let i = start; i < start + n; ) {
    let j = i + 1;
    while (j < start + n && line(i, j + 1)) j++;
    let m: P2 | null = null;
    let end = Math.min(start + n, i + n - 1);
    for (; end > Math.max(j, i + 2) && !(m = arc(i, end)); end--);
    if (m) out.push({ a: at(i), m, b: at(end) }), (i = end);
    else out.push({ a: at(i), b: at(j) }), (i = j);
  }
  return out;
}

/** A loft through rings of as many points each: its faces, flat wherever four corners lie in a plane, so the kernel
 *  sees planes it can match and merge, not ruled surfaces. */
function loft(all: P3[][]): ShapeHandle {
  let rings = [...all];
  const n = rings[0].length;
  // A ring on the straight lines between its neighbors adds nothing; points a hair apart in every ring are one.
  const between = (a: P3[], b: P3[], c: P3[]) => {
    const f = dist(a[0], b[0]) / (dist(a[0], b[0]) + dist(b[0], c[0]));
    return b.every((p, i) => dist(p, a[i].map((x, j) => x + f * (c[i][j] - x))) < 1e-6);
  };
  for (let i = 1; i + 1 < rings.length; ) between(rings[i - 1], rings[i], rings[i + 1]) ? rings.splice(i, 1) : i++;
  const keep = rings[0].map((_, i) => rings.some((r) => dist(r[i], r[(i + 1) % n]) > 1e-6));
  rings = rings.map((r) => r.filter((_, i) => keep[i]));
  const outline = (r: P3[]) => r.filter((p, i) => dist(p, r[(i + 1) % r.length]) > 1e-6);
  const faces = [k.makeFace(polyline(outline(rings[0]))), k.makeFace(polyline(outline(rings[rings.length - 1])))];
  const count = rings[0].length;
  for (let r = 0; r + 1 < rings.length; r++) {
    for (let i = 0; i < count; i++) {
      const [a, b, c, d] = [rings[r][i], rings[r][(i + 1) % count], rings[r + 1][(i + 1) % count], rings[r + 1][i]];
      if (flat([a, b, c, d])) faces.push(k.makeFace(polyline([a, b, c, d])));
      else faces.push(...[[a, b, c], [a, c, d]].filter((t) => !thin(t)).map(([p, q, s]) => k.buildTriFace(v(p), v(q), v(s))));
    }
  }
  return closed(faces);
}

/** Whether four points, no three of them on a line, lie in a plane. */
function flat([a, b, c, d]: P3[]): boolean {
  const [u, w, x] = [b, d, c].map((p) => p.map((q, i) => q - a[i]));
  const n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
  const l = Math.hypot(...n);
  return l > 1e-9 && !thin([a, b, c]) && !thin([a, c, d]) && Math.abs(x[0] * n[0] + x[1] * n[1] + x[2] * n[2]) / l < 1e-7;
}

/** A triangle with no area has no face: the ones round it close without it. */
function thin([a, b, c]: P3[]): boolean {
  const [x, y, z] = [dist(a, b), dist(b, c), dist(c, a)].sort((p, q) => p - q);
  return x + y - z < 1e-7;
}

function closed(faces: ShapeHandle[]): ShapeHandle {
  const solid = k.sewAndSolidify(faces, 1e-6);
  return k.getVolume(solid) < 0 ? k.reverseShape(solid) : solid;
}

type Corner = Span & { edge: ShapeHandle; radius: number };

const cross = (a: Vec3, b: Vec3) => ({ x: a.y * b.z - a.z * b.y, y: a.z * b.x - a.x * b.z, z: a.x * b.y - a.y * b.x });
const dot = (a: Vec3, b: Vec3) => a.x * b.x + a.y * b.y + a.z * b.z;
const add = (p: Vec3, d: Vec3, s: number) => ({ x: p.x + s * d.x, y: p.y + s * d.y, z: p.z + s * d.z });

/** How far a point lies off a corner. */
function off(p: Vec3, { a, b, length }: Span): number {
  const t = Math.min(Math.max(dot(add(p, a, -1), add(b, a, -1)) / length ** 2, 0), 1);
  const from = add(add(p, a, -1), add(b, a, -1), -t);
  return Math.hypot(from.x, from.y, from.z);
}

/**
 * A solid's straight edges, each a corner to round, or with why it's none. We round the sharp ones that stand out
 * and run about straight up, the corners a layer has printed along z, with faces either side that reach past a
 * round: those the kernel rounds every time. One that leans further it mostly can't, try after try, and has looped
 * on for good. Nor what's left of the `failed` ones, which a round next to them may have shortened: those whose
 * middle lies on one. What rules an edge out goes on doing so for as long as it runs where it did, and finding it out
 * is most of the work, on a part with a label most of all: `ruled` keeps it from one look at a part to the next.
 */
function edges(solid: ShapeHandle, failed: Span[], ruled = new Map<string, string | number>()): (Corner & { why?: string })[] {
  // Each edge with the faces it's between, by its hash, which two edges can share.
  const sides = new Map<number, { edge: ShapeHandle; faces: ShapeHandle[] }[]>();
  for (const f of k.getSubShapes(solid, 'face')) {
    for (const e of k.getSubShapes(f, 'edge')) {
      const h = k.hashCode(e, 0x7fffffff);
      const alike = sides.get(h) ?? sides.set(h, []).get(h)!;
      (alike.find((side) => k.isSame(side.edge, e)) ?? alike[alike.push({ edge: e, faces: [] }) - 1]).faces.push(f);
    }
  }
  const on = (f: ShapeHandle, p: Vec3) => {
    const { u, v: w } = k.uvFromPoint(f, p);
    return k.classifyPointOnFace(f, u, w) === 'in';
  };
  const normal = (f: ShapeHandle, p: Vec3) => {
    const { u, v: w } = k.uvFromPoint(f, p);
    return k.surfaceNormal(f, u, w);
  };
  const out: (Corner & { why?: string })[] = [];
  for (const { edge, faces } of [...sides.values()].flat()) {
    if (faces.length !== 2 || k.curveType(edge) !== 'line') continue;
    const { first, last } = k.curveParameters(edge);
    const at = (f: number) => k.curvePointAtParam(edge, first + f * (last - first));
    const [a, m, b] = [at(0), at(0.5), at(1)];
    const d = add(b, a, -1);
    const length = Math.hypot(d.x, d.y, d.z);
    // Its round, or why it has none.
    const look = (): string | number => {
      if (length < 2 * RADII.at(-1)!) return 'it’s shorter than a round is wide';
      if (Math.abs(d.z) < 0.2 * length) return 'it lies flat: a layer has no corner along it';
      if (Math.abs(d.z) < UPRIGHT * length) return 'it leans too far: we only round edges that run about straight up as the part prints';
      const [f, g] = faces;
      const [n1, n2] = [normal(f, m), normal(g, m)];
      if (dot(n1, n2) > Math.cos(Math.PI / 6)) return 'its faces meet almost flat';
      // Into each face from the edge: standing out, one runs away from where the other faces.
      const into = (face: ShapeHandle, n: Vec3) => {
        const c = cross(n, d);
        const unit = add({ x: 0, y: 0, z: 0 }, c, 1 / Math.hypot(c.x, c.y, c.z));
        return on(face, add(m, unit, 0.1)) ? unit : add({ x: 0, y: 0, z: 0 }, unit, -1);
      };
      const [c1, c2] = [into(f, n1), into(g, n2)];
      if (dot(c1, n2) >= 0) return 'it’s an inside corner: we round the ones that stand out';
      const wide = (r: number) =>
        length >= 2 * r && [0.1, 0.5, 0.9].every((q) => on(f, add(at(q), c1, r / SHARE)) && on(g, add(at(q), c2, r / SHARE)));
      return RADII.find(wide) ?? 'a face beside it is too narrow for a round';
    };
    // Its round is the one it has as built: once the edge next to it on a thin wall is rounded, the wall's end is
    // narrower.
    const where = [a, b].map(({ x, y, z }) => `${x.toFixed(4)} ${y.toFixed(4)} ${z.toFixed(4)}`).join();
    const said = ruled.get(where) ?? look();
    ruled.set(where, said);
    const gone = typeof said === 'number' && failed.some((f) => off(m, f) < 1e-3);
    const why = typeof said === 'string' ? said : gone ? 'the kernel couldn’t round it' : undefined;
    out.push({ edge, a, b, length, radius: typeof said === 'number' ? said : 0, why });
  }
  return out;
}

/** The corners of a solid to round, the biggest rounds first and of those the longest. */
const corners = (solid: ShapeHandle, failed: Span[], ruled: Map<string, string | number>): Corner[] =>
  edges(solid, failed, ruled)
    .filter((e) => !e.why)
    .sort((p, q) => q.radius - p.radius || q.length - p.length);

/**
 * A part, as it prints and `size` big, with its corners rounded in that order, a batch of one round at a time:
 * without the ones the kernel names as faulty, or half as many where it names none, down to the one it can't round,
 * which stays as built, as those to `skip` do. A round runs on along whatever its edge runs into smoothly, so there's
 * no telling how much it takes: a little, of a closed part that stays where it was, or it's no round. Whether the
 * solid is sound too is the kernel's to say, which costs about as much as a round and seldom differs: we ask it of the
 * part with all its rounds, and only where it says no, all over again, `careful`, of every round.
 */
function rounded(sharp: { solid: ShapeHandle; mesh: Mesh }, size: Built['size'], skip: Span[], careful = false): { solid: ShapeHandle; mesh: Mesh } {
  const [failed, ruled] = [[...skip], new Map<string, string | number>()];
  let [part, todo, batch] = [sharp, corners(sharp.solid, failed, ruled), BATCH];
  for (let fails = 0; todo.length && fails < FAILS; ) {
    const some = todo.slice(0, batch).filter((c) => c.radius === todo[0].radius);
    let next: typeof part | undefined;
    let faulty: Corner[] = [];
    try {
      // The kernel can loop on a round for good, and only whoever started us can stop that: we say what we're on.
      self.postMessage({ trying: some.map(({ a, b, length }) => ({ a, b, length })) });
      const solid = k.fillet(part.solid, some.map((e) => e.edge), some[0].radius);
      // Before meshing it: one that went wrong can reach out to no end, and take the mesher with it.
      const box = k.getBoundingBox(solid, { precise: false });
      const within = [box.xmax - box.xmin, box.ymax - box.ymin, box.zmax - box.zmin].every((across, i) => across < size[i] + 1);
      const mesh = within ? welded(k.meshShape(solid, TESSELLATION)) : undefined;
      const took = mesh ? 1 - mesh.volume / part.mesh.volume : 1;
      if (took > -1e-6 && took < 0.01 && (!careful || k.isValid(solid))) next = { solid, mesh: mesh! };
    } catch (e) {
      // A round that trapped the kernel is no try that failed: nothing it does after can be trusted.
      if (trapped(e)) throw e;
      const named: unknown[] = (e as { faultyEdges?: unknown[] }).faultyEdges ?? [];
      faulty = some.filter((c) => named.includes(c.edge));
    } finally {
      // The clock is for the try alone: what comes after it, on a big part, can take longer, and never loops.
      self.postMessage({ trying: [] });
    }
    // An edge next to a round is no longer the edge it was: after one, we look for what's left. Until then the
    // edges are the ones we have.
    if (next) [part, todo, batch] = [next, corners(next.solid, failed, ruled), BATCH];
    else {
      if (!faulty.length) fails++;
      if (some.length === 1) faulty = some;
      failed.push(...faulty);
      if (faulty.length) todo = todo.filter((c) => !faulty.includes(c));
      else batch = some.length >> 1;
    }
  }
  return careful || k.isValid(part.solid) ? part : rounded(sharp, size, skip, true);
}
