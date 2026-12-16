// Parts built by a CAD kernel. OpenCascade builds the core's tree as a sketch would be: outlines as lines and arcs,
// extruded, lofts as flat faces, joined and cut as surfaces, not triangles. So it knows the edges a part has, can
// round them, and writes the part as STEP. Each of these workers builds one part at a time (see `engine.ts`).

import { OcctKernel, type ShapeHandle, type Vec3 } from 'occt-wasm';
// @ts-expect-error: occt-wasm ships no types for its Emscripten glue.
import glue from 'occt-wasm/dist/occt-wasm.js';
import wasm from 'occt-wasm/dist/occt-wasm.wasm?url';
import type { P2, Part, Solid } from '../wasm/snugrack.js';

/** We keep the original solid to cut holes from. Finishing and edge inspection use its exact print frame. */
type Source = { shape: Uint8Array; transform: number[]; volume: number; size: Built['size'] };

export type Job =
  | { bed: Part['bed']; tree: string }
  | { bed: Part['bed']; base: Uint8Array; holes: string }
  | { source: Source; round: boolean; skip?: Span[] }
  | { source: Source; at: Vec3 };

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
  source: Source;
};

export type Finished = { step: string } | ({ step: string } & Pick<Built, 'positions' | 'indices' | 'grams'>);
type P3 = [number, number, number];
type Segment = { a: P2; b: P2; m?: P2 };

// The shared module avoids compiling again when a builder restarts.
const shared = Promise.withResolvers<WebAssembly.Module | undefined>();
const kernel = shared.promise.then((module) =>
  OcctKernel.init(
    module
      ? { createModule: (options) => glue({ ...options, instantiateWasm: (imports: WebAssembly.Imports, done: (i: WebAssembly.Instance) => void) => done(new WebAssembly.Instance(module, imports)) }) }
      : { wasm },
  ),
);
let k: OcctKernel;

/** About right for PLA and PETG. */
const DENSITY = 1.25;
// The loose box can overstate the size of curved surfaces slightly, even on a sound part.
const SOUND = 0.01;
// Two rounds on a narrow wall must leave a flat between them. Snap down to a known radius.
const [SHARE, RADII] = [0.45, [1, 0.75, 0.5, 0.25]];
// Allow the draft on a joint. Edges leaning over 15° often fail to round or hang the kernel.
const UPRIGHT = Math.cos((15 * Math.PI) / 180);
/** After a group fails, try BATCH corners of one radius at a time. After FAILS failures without the kernel
 *  identifying a corner, the smallest and shortest stay sharp, the same ones on every machine. */
const [BATCH, FAILS] = [16, 12];
// We fit lines and arcs to roughly the resolution of the original outlines.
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
  if (!('call' in data)) return shared.resolve(data.module);
  const { call, ...job } = data;
  try {
    k ??= await kernel;
    const value = build(job);
    const transfer = 'positions' in value ? [value.positions.buffer, value.indices.buffer] : [];
    if ('source' in value) transfer.push(value.source.shape.buffer);
    self.postMessage({ call, ok: true, value }, { transfer });
  } catch (err) {
    self.postMessage({ call, ok: false, error: message(err), dead: !k || trapped(err) });
  }
};

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

// occt-wasm wraps traps in its own error type, so we recognize the browser’s message.
const trapped = (e: unknown) => /unreachable|out of bounds|call stack|recursion|signature/i.test(message(e));

const placed = ({ shape, transform }: Source) => k.located(k.fromBREPBinary(shape), transform);
const geometry = ({ positions, indices, volume }: Mesh) => ({ positions, indices, grams: (volume / 1000) * DENSITY });

function build(job: Job): Built | Finished | Why {
  const start = k.checkpoint();
  try {
    if ('source' in job) {
      const solid = placed(job.source);
      if ('at' in job) {
        // The point comes off a mesh, whose edges lie a few microns off ours.
        const [edge] = edges(solid, []).sort((p, q) => off(job.at, p) - off(job.at, q));
        return { why: edge && off(job.at, edge) < 0.05 ? (edge.why ?? null) : 'no straight edge of the part as built runs here' };
      }
      const done = job.round ? rounded(solid, job.source, job.skip) : { solid };
      const step = quietly(() => k.exportStep(done.solid));
      return done.mesh ? { ...geometry(done.mesh), step } : { step };
    }

    const whole = 'base' in job ? k.cutAll(k.fromBREPBinary(job.base), evaluate(JSON.parse(job.holes))) : one(evaluate(JSON.parse(job.tree)));
    const solids = k.getSubShapes(k.unifySameDomain(whole), 'solid');
    if (solids.length !== 1) throw new Error(`The CAD kernel built ${solids.length} pieces of this part, not one.`);
    const [solid] = solids;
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
    // A rigid move can share all the original surfaces, which the kernel rounds much faster.
    const transform = r.flatMap((row, i) => [...row, t[i]]);
    const mesh = welded(k.meshShape(k.located(solid, transform), TESSELLATION));
    const size = turned.map(([a, b]) => b - a) as Built['size'];
    const source = { shape: k.toBREPBinary(solid), transform, size, volume: mesh.volume };

    // Undo the translation, then the turn. Its inverse is its transpose.
    const back = [0, 1, 2].map((j) => -r.reduce((sum, row, i) => sum + row[j] * t[i], 0));
    const placement = [...r.flatMap((row) => [...row, 0]), ...back, 1];
    return { ...geometry(mesh), placement, size, stretched: stretched > SOUND ? stretched : 0, source };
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

// The same point to a tenth of a micron, in the mesh and on an edge.
const pointKey = ({ x, y, z }: Vec3) => `${Math.round(x * 1e4)} ${Math.round(y * 1e4)} ${Math.round(z * 1e4)}`;

// Adjacent faces can have separate vertices along a shared edge. Once welded, every directed edge must occur
// once and have a reverse. The mesher can miss tiny faces, so we close small gaps before measuring volume.
function welded({ positions, indices }: { positions: Float32Array; indices: Uint32Array }): Mesh {
  const points: number[] = [];
  const corners: number[] = [];
  const open = new Error('The CAD kernel couldn’t build this part as one closed solid.');
  // A vertex belongs to several triangles. Find its shared point just once.
  const ids = new Int32Array(positions.length / 3).fill(-1);
  const known = new Map<string, number>();
  const stride = ids.length;
  if (positions.length % 3 || indices.length % 3 || !Number.isSafeInteger(stride * stride)) throw open;
  const id = (i: number) => {
    if (i >= stride) throw open;
    if (ids[i] !== -1) return ids[i];
    const x = positions[3 * i], y = positions[3 * i + 1], z = positions[3 * i + 2];
    const key = pointKey({ x, y, z });
    let n = known.get(key);
    if (n === undefined) {
      n = points.push(x, y, z) / 3 - 1;
      known.set(key, n);
    }
    ids[i] = n;
    return n;
  };
  const edges = new Set<number>();
  const triangle = (a: number, b: number, c: number) => {
    if (a === b || b === c || c === a) return;
    corners.push(a, b, c);
    const count = edges.size;
    edges.add(a * stride + b).add(b * stride + c).add(c * stride + a);
    if (edges.size !== count + 3) throw open;
  };
  for (let f = 0; f < indices.length; f += 3) triangle(id(indices[f]), id(indices[f + 1]), id(indices[f + 2]));
  // The edges with none the other way round, each as the one that's missing: they run round the holes.
  const round = new Map<number, number>();
  for (const edge of edges) {
    const [from, to] = [Math.floor(edge / stride), edge % stride];
    if (edges.has(to * stride + from)) continue;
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
    for (let i = 2; i < hole.length; i++) triangle(hole[0], hole[i - 1], hole[i]);
  }
  // Count the triangles that closed a hole too.
  let volume = 0;
  for (let i = 0; i < corners.length; i += 3) {
    const [a, b, c] = [3 * corners[i], 3 * corners[i + 1], 3 * corners[i + 2]];
    const [px, py, pz, qx, qy, qz, rx, ry, rz] = [points[a], points[a + 1], points[a + 2], points[b], points[b + 1], points[b + 2], points[c], points[c + 1], points[c + 2]];
    volume += (px * (qy * rz - qz * ry) + py * (qz * rx - qx * rz) + pz * (qx * ry - qy * rx)) / 6;
  }
  if (!(volume > 0) || !Number.isFinite(volume)) throw new Error('The CAD kernel built nothing of this part.');
  return { positions: Float32Array.from(points), indices: Uint32Array.from(corners), volume };
}

const one = (shapes: ShapeHandle[]) => (shapes.length === 1 ? shapes[0] : k.fuseAll(shapes));

/** The shapes whose union `s` is: they stay apart until something needs them as one, and cut all at once. */
function evaluate(s: Solid): ShapeHandle[] {
  switch (s.op) {
    case 'extrude':
      return prism(s);
    case 'loft':
      return [loft(s.rings)];
    case 'revolve': {
      // Turned round y, which then becomes z.
      const turned = sketched((wire) => k.revolve(k.makeFace(wire(s.contour)), { point: v([0, 0]), direction: v([0, 1]) }, 2 * Math.PI));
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
  const outlines = contours.map(spikeless).filter((c) => c.length > 2 && Math.abs(area(c)) > 1e-6);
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

// If a sketch fails at a cusp, the original chords still describe the outline.
function sketched(build: (wire: (c: P2[]) => ShapeHandle) => ShapeHandle): ShapeHandle {
  try {
    const solid = build(sketch);
    if (k.isValid(solid)) return solid;
  } catch (e) {
    if (trapped(e)) throw e;
  }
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

// We round protruding, nearly upright edges with room on both faces. A neighboring round can shorten a failed
// edge, so we skip it by its midpoint. Cache the expensive face checks on edges that keep both endpoints.
function edges(solid: ShapeHandle, failed: Span[], ruled = new Map<string, string | number>()): (Corner & { why?: string })[] {
  // Each edge with the faces it's between, by its hash, which two edges can share.
  const sides = new Map<number, { edge: ShapeHandle; faces: ShapeHandle[] }[]>();
  for (const f of k.getSubShapes(solid, 'face')) {
    for (const e of k.getSubShapes(f, 'edge')) {
      const h = k.hashCode(e, 0x7fffffff);
      const alike = sides.get(h) ?? [];
      const side = alike.find((s) => k.isSame(s.edge, e));
      if (side) side.faces.push(f);
      else {
        alike.push({ edge: e, faces: [f] });
        sides.set(h, alike);
      }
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
  const neighbors = new Map<string, Vec3[]>();
  const lines = [];
  for (const { edge, faces } of [...sides.values()].flat()) {
    if (faces.length !== 2 || k.curveType(edge) !== 'line') continue;
    const { first, last } = k.curveParameters(edge);
    const at = (f: number) => k.curvePointAtParam(edge, first + f * (last - first));
    const [a, b] = [at(0), at(1)];
    for (const [p, q] of [[a, b], [b, a]]) {
      const here = pointKey(p);
      if (!neighbors.has(here)) neighbors.set(here, []);
      neighbors.get(here)!.push(q);
    }
    lines.push({ edge, faces, a, b, at });
  }
  // A step at the end of a square corner can block a round, as where the tongue tie lands.
  // Follow the face in from the corner. Only a turn back out of that face blocks it.
  const along = (a: Vec3, b: Vec3, direction: Vec3) => {
    const d = add(b, a, -1);
    const length = Math.hypot(d.x, d.y, d.z);
    return dot(d, direction) > 0.999999 * length ? length : 0;
  };
  const room = (end: Vec3, into: Vec3, normal: Vec3) => {
    let limit = Infinity;
    for (const tip of neighbors.get(pointKey(end))!) {
      const run = along(end, tip, into);
      if (run < 1e-7 || run > RADII[0]) continue;
      if (neighbors.get(pointKey(tip))!.some((p) => along(tip, p, normal))) limit = Math.min(limit, run);
    }
    return limit;
  };
  return lines.map(({ edge, faces, a, b, at }) => {
    const d = add(b, a, -1);
    const length = Math.hypot(d.x, d.y, d.z);
    // Its round, or why it has none.
    const look = (): string | number => {
      if (length < 2 * RADII.at(-1)!) return 'it’s shorter than a round is wide';
      if (Math.abs(d.z) < 0.2 * length) return 'it lies flat: a layer has no corner along it';
      if (Math.abs(d.z) < UPRIGHT * length) return 'it leans too far: we only round edges that run about straight up as the part prints';
      const m = at(0.5);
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
      const limit = Math.abs(dot(n1, n2)) < 1e-6
        ? Math.min(room(a, c1, n1), room(b, c1, n1), room(a, c2, n2), room(b, c2, n2))
        : Infinity;
      if (limit <= RADII.at(-1)! + 1e-6) return 'a step at its end leaves no room for a round';
      const samples = [at(0.1), m, at(0.9)];
      const wide = (r: number) =>
        r + 1e-6 < limit && length >= 2 * r &&
        samples.every((point) => on(f, add(point, c1, r / SHARE)) && on(g, add(point, c2, r / SHARE)));
      return RADII.find(wide) ?? 'a face beside it is too narrow for a round';
    };
    // Its round is the one it has as built: once the edge next to it on a thin wall is rounded, the wall's end is
    // narrower.
    const where = `${pointKey(a)},${pointKey(b)}`;
    const said = ruled.get(where) ?? look();
    ruled.set(where, said);
    const middle = failed.length && typeof said === 'number' ? at(0.5) : null;
    const gone = middle && failed.some((f) => off(middle, f) < 1e-3);
    const why = typeof said === 'string' ? said : gone ? 'the kernel couldn’t round it' : undefined;
    return { edge, a, b, length, radius: typeof said === 'number' ? said : 0, why };
  });
}

/** The corners of a solid to round, the biggest rounds first and of those the longest. */
const corners = (solid: ShapeHandle, failed: Span[], ruled: Map<string, string | number>): Corner[] =>
  edges(solid, failed, ruled)
    .filter((e) => !e.why)
    .sort((p, q) => q.radius - p.radius || q.length - p.length);

// We round leaning ribs before the upright corners at their feet. Together they often fail.
// If the kernel names a bad edge we try a smaller radius in the affected layers. Otherwise, or after a hang,
// we halve batches of one radius until we isolate the edge to leave sharp.
function rounded(solid: ShapeHandle, source: Source, skip?: Span[]) {
  const failed = [...(skip ?? [])];
  const ruled = new Map<string, string | number>();
  let part: { solid: ShapeHandle; mesh?: Mesh } = { solid };
  let [todo, batch] = [corners(solid, failed, ruled), BATCH];
  let grouped = !skip;
  let retry: Corner[] = [];
  const radius = (c: Corner) => {
    const [lo, hi] = [Math.min(c.a.z, c.b.z), Math.max(c.a.z, c.b.z)];
    const near = retry.some(({ a, b }) => Math.min(a.z, b.z) < hi && Math.max(a.z, b.z) > lo);
    return near ? RADII.at(-1)! : c.radius;
  };
  for (let fails = 0; todo.length && fails < FAILS; ) {
    const leaning = grouped && !part.mesh ? todo.filter(({ a, b }) => Math.hypot(a.x - b.x, a.y - b.y) > 1e-5) : [];
    const some = grouped ? (leaning.length ? leaning : todo) : todo.slice(0, batch).filter((c) => c.radius === todo[0].radius);
    // Even a failed fillet can leave the input invalid. Keep a clean copy until we know the result.
    const before = part.mesh && k.toBREPBinary(part.solid);
    let next: typeof part | undefined;
    let faulty: Corner[] = [];
    try {
      // The kernel can loop on a round for good, and only whoever started us can stop that: we say what we're on.
      self.postMessage({ grouped, trying: some.map(({ a, b, length }) => ({ a, b, length })) });
      const solid = k.fillet(part.solid, some.map((e) => e.edge), grouped ? some.map(radius) : some[0].radius);
      // Before meshing it: one that went wrong can reach out to no end, and take the mesher with it.
      const box = k.getBoundingBox(solid, { precise: false });
      const within = [box.xmax - box.xmin, box.ymax - box.ymin, box.zmax - box.zmin].every((across, i) => across < source.size[i] + 1);
      const mesh = within ? welded(k.meshShape(solid, TESSELLATION)) : undefined;
      const took = mesh ? 1 - mesh.volume / (part.mesh?.volume ?? source.volume) : 1;
      if (mesh && took > -1e-6 && took < 0.01 && k.isValid(solid)) next = { solid, mesh };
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
    if (next) {
      [part, todo, batch] = [next, corners(next.solid, failed, ruled), BATCH];
      grouped = leaning.length > 0;
      retry = [];
      continue;
    }
    if (grouped) {
      if (!retry.length && faulty.length) retry = faulty;
      else grouped = false;
    } else {
      if (!faulty.length) fails++;
      if (some.length === 1) faulty = some;
      failed.push(...faulty);
      if (faulty.length) todo = todo.filter((c) => !faulty.includes(c));
      else batch = some.length >> 1;
    }
    if (!k.isValid(part.solid)) {
      part.solid = before ? k.fromBREPBinary(before) : placed(source);
      todo = corners(part.solid, failed, ruled);
    }
  }
  return part;
}
