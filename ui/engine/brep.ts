// Parts built by a CAD kernel. OpenCascade builds the core's tree as a sketch would be: outlines as lines and arcs,
// extruded, lofts as flat faces, joined and cut as surfaces, not triangles. So it knows the edges a part has, can
// round them, and writes the part as STEP. Each of these workers builds one part at a time (see `engine.ts`).

import { OcctKernel, type ShapeHandle, type Vec3 } from 'occt-wasm';
// @ts-expect-error: occt-wasm ships no types for its Emscripten glue.
import glue from 'occt-wasm/dist/occt-wasm.js';
import wasm from 'occt-wasm/dist/occt-wasm.wasm?url';
import type { P2, Part, Solid } from '../wasm/snugrack.js';

/** We keep the original solid to cut holes from. Finishing and edge inspection use its exact print frame. */
type Source = { shape: Uint8Array; transform: number[]; volume: number; size: Built['size']; bed: Part['bed'] };

export type Job =
  | { bed: Part['bed']; tree: string }
  | { bed: Part['bed']; base: Uint8Array; holes: string }
  | { source: Source; skip?: Skip }
  | { step: Uint8Array; transform?: number[] }
  | { source: Source; at: Vec3 };

/** A corner by where it runs: from, to, and how long. */
export type Span = { a: Vec3; b: Vec3; length: number };

/** After a hang, first leave off the chamfers, then try small batches, skipping any that hang. */
export type Skip = 'chamfers' | Span[];

/** Why an edge is no corner we round; null for one that is. */
export type Why = { why: string | null };

/** A part in its export frame, centered on the print bed or relative to the chassis for machining. */
export type Built = {
  positions: Float32Array;
  indices: Uint32Array;
  /** Export frame to the part's own, column-major. */
  placement: number[];
  /** Extents along x, y, z. */
  size: [number, number, number];
  /** Solid mass, for PLA or PETG. */
  grams: number;
  /** How far apart, in mm, the kernel had to take points for one to close the part as built: 0 for a sound one. */
  stretched: number;
  source: Source;
};

export type Finished = { rounded: null } | ({ rounded: Uint8Array } & Pick<Built, 'positions' | 'indices' | 'grams'>);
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
// Opposite rounds that meet exactly consume the face between them. Leave a small flat on it.
const [MIN_ROUND, MAX_ROUND, FLAT] = [0.25, 1, 0.02];
// Allow the draft on a joint, and a degree over the usual 55° for a chamfer on a sloping wall.
const UPRIGHT = Math.cos((15 * Math.PI) / 180);
const CHAMFER = Math.cos((56 * Math.PI) / 180);
/** After a group fails, try BATCH corners at a time. After FAILS failures without the kernel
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
    if ('rounded' in value && value.rounded) transfer.push(value.rounded.buffer);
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

function build(job: Job): Built | Finished | Why | { step: string } {
  const start = k.checkpoint();
  try {
    if ('step' in job) {
      // Rounded solids are already in the print frame. Sharp ones still use the part's own frame.
      const solid = k.fromBREPBinary(job.step);
      return { step: quietly(() => k.exportStep(job.transform ? k.located(solid, job.transform) : solid)) };
    }
    if ('source' in job) {
      const solid = placed(job.source);
      if ('at' in job) {
        // The point comes off a mesh, whose edges lie a few microns off ours.
        const [edge] = edges(solid, []).sort((p, q) => off(job.at, p) - off(job.at, q));
        return { why: edge && off(job.at, edge) < 0.05 ? (edge.why ?? null) : 'no straight edge of the part as built runs here' };
      }
      const done = rounded(solid, job.source, job.skip);
      return done.mesh ? { ...geometry(done.mesh), rounded: k.toBREPBinary(done.solid) } : { rounded: null };
    }

    const mill = job.bed === 'mill';
    const whole = 'base' in job
      ? k.cutAll(k.fromBREPBinary(job.base), evaluate(JSON.parse(job.holes), true))
      : one(evaluate(JSON.parse(job.tree), mill));
    const solids = k.getSubShapes(k.unifySameDomain(whole), 'solid');
    if (solids.length !== 1) throw new Error(`The CAD kernel built ${solids.length} pieces of this part, not one.`);
    const [solid] = solids;
    const box = k.getBoundingBox(solid);
    // Pieces that should meet and don't quite, the kernel joins all the same, by taking whatever lies that near
    // for one, and such a part rounds no more. Its loose box is the precise one and as much again all round.
    const loose = k.getBoundingBox(solid, { precise: false });
    const stretched = (loose.xmax - loose.xmin - (box.xmax - box.xmin)) / 2;
    if (mill && (stretched > SOUND || !k.isValid(solid))) throw new Error('The CAD kernel couldn’t make a sound rack ear. Check its dimensions.');

    // Center printed parts on the bed in the kernel's doubles. Moving a float32 mesh can round vertices onto
    // each other. Only front-down parts turn over about X. On the mill we keep the case datum for CAM.
    const s = job.bed === 'front' ? -1 : 1;
    const x = mill ? 0 : (box.xmin + box.xmax) / 2;
    const y = mill ? 0 : (box.ymin + box.ymax) / 2;
    const z = mill ? 0 : s === 1 ? box.zmin : box.zmax;
    const transform = [1, 0, 0, -x, 0, s, 0, -s * y, 0, 0, s, -s * z];
    const placement = [1, 0, 0, 0, 0, s, 0, 0, 0, 0, s, 0, x, y, z, 1];
    const mesh = welded(k.meshShape(k.located(solid, transform), TESSELLATION));
    const size: Built['size'] = [box.xmax - box.xmin, box.ymax - box.ymin, box.zmax - box.zmin];
    const source = { shape: k.toBREPBinary(solid), transform, size, volume: mesh.volume, bed: job.bed };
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
    if (hole.length > 3 && Math.hypot(...across) > 2 * MAX_ROUND) throw open;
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
function evaluate(s: Solid, exact: boolean): ShapeHandle[] {
  const shapes = (child: Solid) => evaluate(child, exact);
  switch (s.op) {
    case 'extrude':
      return prism(s, exact);
    case 'loft':
      return [loft(s.rings)];
    case 'revolve': {
      // Turned round y, which then becomes z.
      const turned = sketched((wire) => k.revolve(k.makeFace(wire(s.contour)), { point: v([0, 0]), direction: v([0, 1]) }, 2 * Math.PI), exact);
      return [k.translate(k.transform(turned, AXIS.x), s.at[0], s.at[1], 0)];
    }
    case 'union':
      return s.children.flatMap(shapes);
    case 'difference': {
      const [base, tools] = [one(shapes(s.base)), s.cut.flatMap(shapes)];
      return [tools.length ? k.cutAll(base, tools) : base];
    }
    case 'label':
      return shapes(s.solid);
  }
}

// Prism profiles use cyclic axes: X -> (y, z), Y -> (z, x). Row-major, three by four.
const AXIS = { x: [0, 0, 1, 0, 1, 0, 0, 0, 0, 1, 0, 0], y: [0, 1, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0] };

function prism({ axis, contours, lo, hi }: Extract<Solid, { op: 'extrude' }>, exact: boolean): ShapeHandle[] {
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
    }, exact);
    const moved = k.translate(solid, 0, 0, lo);
    return axis === 'z' ? moved : k.transform(moved, AXIS[axis]);
  });
}

// If a sketch fails at a cusp, the original chords still describe the outline.
function sketched(build: (wire: (c: P2[]) => ShapeHandle) => ShapeHandle, exact: boolean): ShapeHandle {
  const sketch = (c: P2[]) => k.makeWire(fit(c, exact).map((s) => (s.m ? k.makeArcEdge(v(s.a), v(s.m), v(s.b)) : k.makeLineEdge(v(s.a), v(s.b)))));
  if (exact) return build(sketch);
  try {
    const solid = build(sketch);
    if (k.isValid(solid)) return solid;
  } catch (e) {
    if (trapped(e)) throw e;
  }
  return build(polyline);
}

const polyline = (c: number[][]) => k.makeWire(c.map((p, i) => k.makeLineEdge(v(p), v(c[(i + 1) % c.length]))));

/** A sketch back from an outline: its points, chords of what it stands for, as lines and arcs, each as long as fits. */
function fit(points: P2[], exact: boolean): Segment[] {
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
      if (Math.abs(dist(at(q), o) - r) > (exact ? 1e-6 : ARC) || (q < j && Math.abs(dist(mid, o) - r) > ARC)) return null;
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
  // The sharpest turn of a slot can be halfway through an arc, leaving one or two chords at the seam.
  // Cable holes and machined outlines already start on a segment boundary.
  let start = 0;
  if (!exact) {
    for (let i = 1; i < n; i++) if (Math.abs(turn(i)) > Math.abs(turn(start))) start = i;
  }
  const out: Segment[] = [];
  for (let i = start; i < start + n; ) {
    let j = i + 1;
    while (j < start + n && line(i, j + 1)) j++;
    let m: P2 | null = null;
    // On a circle we need at least three chords left to fit the closing arc.
    let end = Math.min(start + n, i + n - (exact ? 3 : 1));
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
  // A translated outline is a prism. Extruding it once saves sewing a face per side.
  if (rings.length === 2) {
    const [a, b] = rings;
    const d = b[0].map((x, i) => x - a[0][i]);
    if (b.every((p, i) => p.every((x, j) => Math.abs(x - a[i][j] - d[j]) < 1e-10))) {
      return k.extrude(k.makeFace(polyline(a)), d[0], d[1], d[2]);
    }
  }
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

type Corner = Span & { edge: ShapeHandle; radius: number; upright?: Corner };

const cross = (a: Vec3, b: Vec3) => ({ x: a.y * b.z - a.z * b.y, y: a.z * b.x - a.x * b.z, z: a.x * b.y - a.y * b.x });
const dot = (a: Vec3, b: Vec3) => a.x * b.x + a.y * b.y + a.z * b.z;
const add = (p: Vec3, d: Vec3, s: number) => ({ x: p.x + s * d.x, y: p.y + s * d.y, z: p.z + s * d.z });

/** How far a point lies off a corner. */
function off(p: Vec3, { a, b, length }: Span): number {
  const t = Math.min(Math.max(dot(add(p, a, -1), add(b, a, -1)) / length ** 2, 0), 1);
  const from = add(add(p, a, -1), add(b, a, -1), -t);
  return Math.hypot(from.x, from.y, from.z);
}

// We round upright corners and follow them down lower chamfers. A neighboring round can shorten a failed
// edge, so we skip it by its midpoint. Cache the face checks on upright edges that keep both endpoints.
function edges(solid: ShapeHandle, failed: Span[], ruled = new Map<string, string | number>(), chamfers = true) {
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
  const lines = [], slopes = [];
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
    const d = add(b, a, -1);
    const length = Math.hypot(d.x, d.y, d.z);
    const slope = Math.abs(d.z) < UPRIGHT * length;
    const line = { edge, faces, a, b, at, d, length, slope };
    if (!slope) lines.push(line);
    else if (chamfers) slopes.push(line);
  }
  // A step at the end of a corner can block a round, as where the tongue tie lands.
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
      if (run < 1e-7) continue;
      if (neighbors.get(pointKey(tip))!.some((p) => along(tip, p, normal))) limit = Math.min(limit, run);
    }
    return limit;
  };
  // Check uprights first. A chamfer can only continue the round at the foot of an upright.
  const feet = new Map<string, Corner>();
  return lines.concat(slopes).map(({ edge, faces, a, b, at, d, length, slope }) => {
    const [foot, top] = a.z < b.z ? [a, b] : [b, a];
    const upright = slope ? feet.get(pointKey(top)) : undefined;
    // Its round, or why it has none.
    const look = (): string | number => {
      if (length < 2 * MIN_ROUND) return 'it’s shorter than a round is wide';
      if (Math.abs(d.z) < 0.2 * length) return 'it lies flat: a layer has no corner along it';
      if (Math.abs(d.z) < CHAMFER * length) return 'it leans too far for a round';
      if (slope && !upright) return 'only a lower chamfer continuing an upright corner gets a round';
      if (upright) {
        const flat = neighbors.get(pointKey(foot))!.filter((p) => Math.abs(p.z - foot.z) < 1e-5);
        if (flat.length < 2 || flat.some((p) => Math.hypot(p.x - foot.x, p.y - foot.y) < 2 * upright.radius))
          return 'too little flat space at the foot of the chamfer';
      }
      const m = at(0.5);
      const [f, g] = faces;
      const [n1, n2] = [normal(f, m), normal(g, m)];
      if (upright && Math.min(n1.z, n2.z) < -1e-5) return 'rounding this slope could lengthen a bridge';
      const cosine = Math.max(-1, dot(n1, n2));
      if (cosine > Math.cos(Math.PI / 6)) return 'its faces meet almost flat';
      // Into each face from the edge: standing out, one runs away from where the other faces.
      const into = (face: ShapeHandle, n: Vec3) => {
        const c = cross(n, d);
        const unit = add({ x: 0, y: 0, z: 0 }, c, 1 / Math.hypot(c.x, c.y, c.z));
        return on(face, add(m, unit, 0.1)) ? unit : add({ x: 0, y: 0, z: 0 }, unit, -1);
      };
      const [c1, c2] = [into(f, n1), into(g, n2)];
      if (dot(c1, n2) >= 0) return 'it’s an inside corner: we round the ones that stand out';
      // A round takes its radius along a square corner, more on an acute one. Reserve half the face
      // for the opposite corner. The two tangency points must leave a flat between them.
      const reach = Math.max(1, Math.tan(Math.acos(cosine) / 2));
      const limit = Math.min(room(a, c1, n1), room(b, c1, n1), room(a, c2, n2), room(b, c2, n2));
      let hi = Math.min(MAX_ROUND, length / 2, (limit - FLAT / 2) / reach);
      if (hi < MIN_ROUND) return 'a step at its end leaves no room for a round';
      const samples = [at(0.1), m, at(0.9)];
      const fits = (r: number) => {
        const width = 2 * r * reach + FLAT;
        return samples.every((p) => on(f, add(p, c1, width)) && on(g, add(p, c2, width)));
      };
      if (upright) {
        const r = upright.radius;
        return r <= hi && fits(r) ? r : 'the upright’s round is too wide for this slope';
      }
      if (fits(hi)) return hi;
      let lo = MIN_ROUND;
      if (!fits(lo)) return 'a face beside it is too narrow for a round';
      while (hi - lo > LINE) {
        const r = (lo + hi) / 2;
        if (fits(r)) lo = r;
        else hi = r;
      }
      return lo;
    };
    // Its round is the one it has as built: once the edge next to it on a thin wall is rounded, the wall's end is
    // narrower.
    const where = `${pointKey(a)},${pointKey(b)}`;
    const said = ruled.get(where) ?? look();
    if (!slope) ruled.set(where, said);
    const middle = failed.length && typeof said === 'number' ? at(0.5) : null;
    const gone = middle && failed.some((f) => off(middle, f) < 1e-3);
    const why = typeof said === 'string' ? said : gone ? 'the kernel couldn’t round it' : undefined;
    const corner = { edge, a, b, length, upright, radius: typeof said === 'number' ? said : 0, why };
    if (chamfers && !why && Math.hypot(d.x, d.y) <= 1e-5) feet.set(pointKey(foot), corner);
    return corner;
  });
}

// We round leaning ribs before the upright corners at their feet. Together they often fail.
// A failing corner can have a matching one at the other end of the wall. Halve the radius on corners
// of the same size starting or ending together. If that fails, halve batches to isolate a bad edge.
function rounded(solid: ShapeHandle, source: Source, skip?: Skip): { solid: ShapeHandle; mesh?: Mesh } {
  const failed = Array.isArray(skip) ? [...skip] : [];
  const ruled = new Map<string, string | number>();
  let part: { solid: ShapeHandle; mesh?: Mesh } = { solid };
  let grouped = !Array.isArray(skip);
  const corners = (): Corner[] => edges(part.solid, failed, ruled, grouped && !skip)
    .filter((e) => !e.why)
    .sort((p, q) => q.radius - p.radius || q.length - p.length);
  let [todo, batch] = [corners(), BATCH];
  let retry: Corner[] = [];
  const radius = (edge: Corner) => {
    const c = edge.upright ?? edge;
    const [lo, hi] = [Math.min(c.a.z, c.b.z), Math.max(c.a.z, c.b.z)];
    const match = retry.some(
      ({ a, b, radius }) => radius === c.radius && (Math.abs(Math.min(a.z, b.z) - lo) < 1e-4 || Math.abs(Math.max(a.z, b.z) - hi) < 1e-4),
    );
    return match ? Math.max(MIN_ROUND, c.radius / 2) : c.radius;
  };
  for (let fails = 0; todo.length && fails < FAILS; ) {
    const leaning = grouped && !part.mesh
      ? todo.filter(({ a, b, upright }) => !upright && Math.hypot(a.x - b.x, a.y - b.y) > 1e-5)
      : [];
    const some = grouped ? (leaning.length ? leaning : todo) : todo.slice(0, batch);
    const chamfers = some.some((c) => c.upright);
    // Even a failed fillet can leave the input invalid. Keep a clean copy until we know the result.
    const before = part.mesh && k.toBREPBinary(part.solid);
    let next: typeof part | undefined;
    let faulty: Corner[] = [];
    try {
      // Only the caller can stop a stuck kernel. Tell it what to skip on a fresh worker.
      const onHang: Skip = grouped ? (chamfers ? 'chamfers' : []) : some.map(({ a, b, length }) => ({ a, b, length }));
      self.postMessage({ onHang });
      const solid = k.fillet(part.solid, some.map((e) => e.edge), some.map(radius));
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
      self.postMessage({ onHang: null });
    }
    // An edge next to a round is no longer the edge it was: after one, we look for what's left. Until then the
    // edges are the ones we have.
    if (next) {
      part = next;
      grouped = leaning.length > 0;
      [todo, batch] = [corners(), BATCH];
      retry = [];
      continue;
    }
    if (grouped) {
      if (!retry.length && faulty.length && !faulty.some((c) => c.upright)) retry = faulty;
      // A bad chamfer must never cost us the upright rounds or their retry budget.
      else if (chamfers) return rounded(placed(source), source, 'chamfers');
      else {
        grouped = false;
        todo = todo.filter((c) => !c.upright);
      }
    } else {
      if (!faulty.length) fails++;
      if (some.length === 1) faulty = some;
      failed.push(...faulty);
      if (faulty.length) todo = todo.filter((c) => !faulty.includes(c));
      else batch = some.length >> 1;
    }
    if (!k.isValid(part.solid)) {
      part.solid = before ? k.fromBREPBinary(before) : placed(source);
      todo = corners();
    }
  }
  return part;
}
