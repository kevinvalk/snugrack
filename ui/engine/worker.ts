// Design worker: the Rust core designs a rack's parts, each as a tree for a CAD kernel to build (see `brep.ts`).

import init, { Models, latchTest, readProject, type Orientation, type Project } from '../wasm/snugrack.js';
import wasmUrl from '../wasm/snugrack_bg.wasm?url';

export type Request =
  | { type: 'read'; project?: Project }
  | { type: 'mesh'; id: string; positions: Float32Array; orientation: Orientation }
  | { type: 'box'; id: string; size: [number, number, number] }
  | { type: 'remove'; id: string }
  | { type: 'generate'; project: Project }
  | { type: 'latchTest'; project: Project };

const ready = init({ module_or_path: wasmUrl }).then(() => new Models());

self.onmessage = async ({ data: { call, ...req } }: MessageEvent<Request & { call: number }>) => {
  let models: Models | undefined;
  try {
    models = await ready;
    let value: unknown;
    if (req.type === 'read') value = readProject(req.project);
    else if (req.type === 'mesh') models.mesh(req.id, req.positions, req.orientation);
    else if (req.type === 'box') models.box(req.id, ...req.size);
    else if (req.type === 'remove') models.remove(req.id);
    else if (req.type === 'latchTest') value = latchTest(req.project);
    else value = models.generate(req.project);
    self.postMessage({ call, ok: true, value });
  } catch (err) {
    // We need a fresh worker to retry startup or recover from a trap.
    const dead = !models || err instanceof WebAssembly.RuntimeError;
    self.postMessage({ call, ok: false, error: err instanceof Error ? err.message : String(err), dead });
  }
};
