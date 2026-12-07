// Design worker: the Rust core designs a rack's parts, each as a tree for a CAD kernel to build (see `brep.ts`).

import init, { Models, defaultProject, latchTest, type Orientation, type Project } from '../wasm/snugrack.js';
import wasmUrl from '../wasm/snugrack_bg.wasm?url';

export type Request =
  | { type: 'defaults' }
  | { type: 'mesh'; id: string; positions: Float32Array; orientation: Orientation }
  | { type: 'box'; id: string; size: [number, number, number] }
  | { type: 'generate'; project: Project }
  | { type: 'latchTest'; project: Project };

const ready = init({ module_or_path: wasmUrl }).then(() => new Models());

self.onmessage = async ({ data: { call, ...req } }: MessageEvent<Request & { call: number }>) => {
  try {
    const models = await ready;
    let value: unknown;
    if (req.type === 'defaults') value = defaultProject();
    else if (req.type === 'mesh') models.mesh(req.id, req.positions, req.orientation);
    else if (req.type === 'box') models.box(req.id, ...req.size);
    else if (req.type === 'latchTest') value = latchTest(req.project);
    else value = models.generate(req.project);
    self.postMessage({ call, ok: true, value });
  } catch (err) {
    // A core that panicked is in no state to go on: whoever called starts another.
    const dead = err instanceof WebAssembly.RuntimeError;
    self.postMessage({ call, ok: false, error: err instanceof Error ? err.message : String(err), dead });
  }
};
