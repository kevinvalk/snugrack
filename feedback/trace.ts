// What a spot on a part is made of, for a note: the labeled pieces of the part's trees whose surfaces lie nearest it.
// Worked out for each spot a note is pinned to, from the trees its part was built from.

import { Triangle, Vector3 } from 'three';
import type { Solid } from '../ui/wasm/snugrack.js';

/**
 * A labeled piece of a part's tree: its name, the code that made it, and how far off the spot its surface lies, in mm.
 */
export type Source = { name: string; at: string; off: number };

type Leaf = Extract<Solid, { op: 'extrude' | 'loft' | 'revolve' }>;

/**
 * The three labeled pieces nearest a spot, in the trees' own frame, nearest first. On a face as designed the spot
 * lies on one; on an edge, on two; on a round the kernel made between two, a little off both.
 */
export function sources(trees: Solid[], p: number[]): Source[] {
  const found = new Map<string, Source>();
  const gather = (s: Solid, label?: { name: string; at: string }) => {
    if (s.op === 'label') gather(s.solid, s);
    else if (s.op === 'union') s.children.forEach((c) => gather(c, label));
    else if (s.op === 'difference') [s.base, ...s.cut].forEach((c) => gather(c, label));
    else if (label) {
      const [key, off] = [`${label.name} ${label.at}`, distance(s, p)];
      if (off < (found.get(key)?.off ?? Infinity)) found.set(key, { name: label.name, at: label.at, off });
    }
  };
  trees.forEach((tree) => gather(tree));
  const nearest = [...found.values()].sort((a, b) => a.off - b.off).slice(0, 3);
  return nearest.map((s) => ({ ...s, off: Math.round(s.off * 1000) / 1000 }));
}

/** Whether a point lies inside an outline, seen along one axis: `i` and `j` are the other two. */
function inside(outline: number[][], p: number[], i: number, j: number, within = false): boolean {
  for (let n = 0, m = outline.length - 1; n < outline.length; m = n++) {
    const [a, b] = [outline[m], outline[n]];
    if (a[j] > p[j] !== b[j] > p[j] && p[i] < ((b[i] - a[i]) * (p[j] - a[j])) / (b[j] - a[j]) + a[i]) within = !within;
  }
  return within;
}

/** How far a point in an outline's plane is from its edges, and whether it's inside. */
function outlined(contours: number[][][], q: number[]): { edge: number; within: boolean } {
  let [edge, within] = [Infinity, false];
  for (const c of contours) {
    for (let n = 0, m = c.length - 1; n < c.length; m = n++) {
      const [a, d] = [c[m], [c[n][0] - c[m][0], c[n][1] - c[m][1]]];
      const along = Math.min(Math.max(((q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1] || 1), 0), 1);
      edge = Math.min(edge, Math.hypot(q[0] - a[0] - along * d[0], q[1] - a[1] - along * d[1]));
    }
    within = inside(c, q, 0, 1, within);
  }
  return { edge, within };
}

/** How far a point is from the surface of a prism, a loft or a turned outline. */
function distance(s: Leaf, p: number[]): number {
  // A turned outline is in (from its axis, z).
  if (s.op === 'revolve') return outlined([s.contour], [Math.hypot(p[0] - s.at[0], p[1] - s.at[1]), p[2]]).edge;
  if (s.op === 'extrude') {
    // A prism's profile is in the two other axes, in cyclic order.
    const [i, j, w] = { x: [1, 2, 0], y: [2, 0, 1], z: [0, 1, 2] }[s.axis];
    const { edge, within } = outlined(s.contours, [p[i], p[j]]);
    // Its sides; or, over its outline, its ends.
    const sides = Math.hypot(edge, Math.max(s.lo - p[w], p[w] - s.hi, 0));
    return Math.min(sides, within ? Math.min(Math.abs(p[w] - s.lo), Math.abs(p[w] - s.hi)) : Infinity);
  }
  const [n, at, on] = [s.rings[0].length, new Vector3().fromArray(p), new Vector3()];
  const corner = (r: number, i: number) => new Vector3().fromArray(s.rings[r][i % n]);
  const off = (a: Vector3, b: Vector3, c: Vector3) => new Triangle(a, b, c).closestPointToPoint(at, on).distanceTo(at);
  let best = Math.min(cap(s.rings[0], p), cap(s.rings[s.rings.length - 1], p));
  for (let r = 0; r + 1 < s.rings.length; r++) {
    for (let i = 0; i < n; i++) {
      const [a, b, c, d] = [corner(r, i), corner(r, i + 1), corner(r + 1, i + 1), corner(r + 1, i)];
      best = Math.min(best, off(a, b, c), off(a, c, d));
    }
  }
  return best;
}

/** How far a point is from the inside of a flat ring: nothing counts beside it, where the faces round it are nearer. */
function cap(ring: number[][], p: number[]): number {
  const cross = (a: number[], b: number[], k: number) => a[(k + 1) % 3] * b[(k + 2) % 3] - a[(k + 2) % 3] * b[(k + 1) % 3];
  const normal = [0, 1, 2].map((k) => ring.reduce((sum, a, i) => sum + cross(a, ring[(i + 1) % ring.length], k), 0));
  // Seen along the axis it faces most.
  const w = normal.reduce((most, c, k) => (Math.abs(c) > Math.abs(normal[most]) ? k : most), 0);
  if (!normal[w] || !inside(ring, p, (w + 1) % 3, (w + 2) % 3)) return Infinity;
  return Math.abs(normal.reduce((sum, c, k) => sum + c * (p[k] - ring[0][k]), 0)) / Math.hypot(...normal);
}
