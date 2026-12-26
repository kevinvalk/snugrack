// MCP server for feedback during development: an agent reads the user's notes, pinned to spots in the rack or the
// interface with the code they trace back to, replies and resolves them, and looks at the app itself: the one open
// in the user's browser, or one of its own, where it sees its work before it says it's done. Notes come from
// .feedback/; an app is reached through its dev server. `.mcp.json` starts us.

import { execFile } from 'node:child_process';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { McpServer } from '@modelcontextprotocol/sdk/server/mcp.js';
import { StdioServerTransport } from '@modelcontextprotocol/sdk/server/stdio.js';
import { chromium, type Browser, type Page } from 'playwright';
import { createServer, type ViteDevServer } from 'vite';
import { z } from 'zod';
import * as store from './store.ts';

// Wherever we're started from, we work in the repo, as its tools do.
process.chdir(join(import.meta.dirname, '..'));

/** Where `npm run dev` serves the user's app. */
const DEV = process.env.SNUGRACK_DEV ?? 'http://localhost:5173';
/** Where we serve an app of our own, and where its core and its server's cache go: away from the user's. */
const OWN = { port: 4175, wasm: 'target/feedback/wasm', cache: 'target/feedback/vite' };
/** How long our own app stays up unused, and how long we wait for it to design a document. */
const [IDLE, PATIENCE] = [10 * 60_000, 5 * 60_000];

const server = new McpServer({ name: 'snugrack-feedback', version: '0.3.0' });
const text = (value: unknown) => ({ type: 'text' as const, text: typeof value === 'string' ? value : JSON.stringify(value, null, 2) });
const image = (data: string) => ({ type: 'image' as const, data, mimeType: 'image/png' });

server.registerTool(
  'feedback_list',
  {
    description: 'The user\'s feedback notes: one line each with id, status, what it\'s about and where in the code it traces to.',
    inputSchema: { status: z.enum(['open', 'resolved', 'all']).default('open') },
  },
  async ({ status }) => {
    const notes = (await store.list()).filter((n) => status === 'all' || n.status === status);
    const line = (n: store.Note) => {
      const [spot] = n.spots;
      const made = (spot?.sources ?? []).map((s) => `${s.name} (${s.at})`).join(', ');
      const more = n.spots.length > 1 ? `and ${n.spots.length - 1} more` : '';
      const where = spot ? [spot.part.name, spot.feature?.kind, made, more].filter(Boolean).join(', ') : n.ui ? `${n.ui.file ?? '?'}:${n.ui.line ?? '?'}` : 'general';
      return `#${n.id} [${n.status}] ${where}: ${n.thread[0]?.text.split('\n')[0]}${n.thread.length > 1 ? ` (${n.thread.length - 1} replies)` : ''}`;
    };
    return { content: [text(notes.length ? notes.map(line).join('\n') : `No ${status} notes.`)] };
  },
);

server.registerTool(
  'feedback_get',
  {
    description:
      'One note in full: the thread; where it\'s pinned (a UI element, or spots on parts or devices, each with the corner, edge or face there; on a part, the labeled pieces of the part\'s tree nearest it, with how far off each lies in mm: on a face as designed 0, on a round the kernel made a little off two; on an edge, why the finisher left it sharp; and its view); the app at the time (document, selection, view, status); and the screenshots the user saw, one per spot in their order, with what\'s pinned lit up.',
    inputSchema: { id: z.string() },
  },
  async ({ id }) => {
    const note = await store.get(id);
    const shots = note.spots.length ? note.spots.map((_, n) => n) : [0];
    const pngs = await Promise.all(shots.map((n) => readFile(store.shot(id, n)).catch(() => null)));
    return { content: [text(note), ...pngs.flatMap((png) => (png ? [image(png.toString('base64'))] : []))] };
  },
);

server.registerTool(
  'feedback_reply',
  {
    description: 'Answer a note: say what you changed or ask back, and resolve it when it\'s done. The user sees it in the app at once and can reopen it.',
    inputSchema: { id: z.string(), text: z.string(), resolve: z.boolean().optional() },
  },
  async ({ id, text: say, resolve }) => {
    const note = await store.update(id, { say: { who: 'agent', text: say }, status: resolve === undefined ? undefined : resolve ? 'resolved' : 'open' });
    return { content: [text(`#${note.id} is ${note.status}.`)] };
  },
);

/** Which app, and of it what. */
const app = {
  own: z
    .boolean()
    .default(false)
    .describe('An app of your own instead of the user\'s: headless, on the working tree as it is, core included, with the note\'s document open, designed and finished. Where you look at your work.'),
  note: z.string().optional().describe('A note\'s id: its view, and in an app of your own its document, which stays open for later calls.'),
};
const spot = z.number().int().min(1).default(1).describe('Which of the note\'s spots to see it from, counting from 1.');

const view = z
  .object({
    camera: z.object({ position: z.array(z.number()).length(3), target: z.array(z.number()).length(3) }).describe('In mm, in the rack frame: x right, y up, z towards the front.'),
    hidden: z.array(z.enum(['device', 'faceplate', 'cage', 'ears', 'rails'])),
    explode: z.number().min(0).max(1),
    cut: z.enum(['', 'x', 'y', 'z']).describe('A section across this axis.'),
    at: z.number().min(0).max(1).describe('Where the section cuts, across the rack\'s extent.'),
  })
  .partial();

server.registerTool(
  'app_screenshot',
  {
    description: 'A screenshot of the app, now. With a note, the way that note saw it, to compare with the screenshot it came with; `view` changes any of that, or the view as it is.',
    inputSchema: { ...app, spot, view: view.optional() },
  },
  async ({ own, note, spot, view }) => {
    const from = note ? await store.get(note) : undefined;
    const at = own ? await mine(from) : DEV;
    return { content: [image((await tab(at, 'screenshot', { view: { ...(from?.spots[spot - 1]?.view ?? from?.page.view), ...view } })) as string)] };
  },
);

server.registerTool(
  'app_state',
  {
    description: 'What the app shows: the project, its models, the selection, the view, how designing went, the warnings, and the parts with their sizes and weights and whether each is finished.',
    inputSchema: app,
  },
  async ({ own, note }) => ({ content: [text(await tab(own ? await mine(note ? await store.get(note) : undefined) : DEV, 'state'))] }),
);

/** Run a command in the tab an app is open in, through its dev server. */
async function tab(at: string, command: string, args: object = {}): Promise<unknown> {
  const response = await fetch(`${at}/__feedback/tab`, { method: 'POST', body: JSON.stringify({ command, args }) }).catch(() => {
    throw new Error(`The dev server isn't running at ${at}: start it with npm run dev.`);
  });
  const answer = (await response.json()) as { ok: boolean; value?: unknown; error?: string };
  if (!answer.ok) throw new Error(answer.error);
  return answer.value;
}

/** Our own app: its dev server, the page it's open in, the core that page runs and the note whose document it shows. */
let ours: { server: ViteDevServer; browser: Browser; page: Page; version: string; core?: Buffer; note?: string } | undefined;
let idle: NodeJS.Timeout | undefined;
/** One call at a time: each leaves the app as the next finds it. */
let turn: Promise<unknown> = Promise.resolve();

/**
 * Where our own app is, once it shows a note's document, or the one it had, designed and finished by the working tree
 * as it is now: the core is built again each time, which costs little when nothing changed.
 */
function mine(note?: store.Note): Promise<string> {
  const ready = async () => {
    clearTimeout(idle);
    idle = setTimeout(close, IDLE);
    // A commit since we started is a new version: the core takes it as it's built, the app's config only as its
    // server starts, so a new one starts our server again.
    const version = (await promisify(execFile)('node', ['version.ts'])).stdout.trim();
    if (ours && ours.version !== version) await close();
    const env = { ...process.env, SNUGRACK_VERSION: version };
    await promisify(execFile)('node_modules/.bin/wasm-pack', ['build', '--target', 'web', '--out-dir', OWN.wasm, '--no-pack'], { env });
    const core = await readFile(join(OWN.wasm, 'snugrack_bg.wasm'));
    if (!ours) {
      // The app's config reads where its core is as it loads.
      process.env.SNUGRACK_WASM = OWN.wasm;
      const server = await createServer({ cacheDir: OWN.cache, server: { port: OWN.port, strictPort: true }, logLevel: 'silent' });
      await server.listen();
      const browser = await chromium.launch();
      ours = { server, browser, version, page: await browser.newPage({ viewport: { width: 1600, height: 1000 } }) };
    }
    const at = `http://localhost:${OWN.port}`;
    if (!ours.core?.equals(core)) {
      // The server doesn't watch cargo's output, so it wouldn't know its core changed.
      ours.server.moduleGraph.invalidateAll();
      await ours.page.goto(at);
      ours.core = core;
    }
    // The overlay answers our commands once it's there.
    await ours.page.getByRole('button', { name: /^Feedback/ }).waitFor();
    if (note && ours.note !== note.id) {
      await tab(at, 'open', { note });
      ours.note = note.id;
    }
    if (!ours.note) throw new Error('Your own app has no document yet: give it a note.');
    for (const until = Date.now() + PATIENCE; ; ) {
      const { status, finishing } = (await tab(at, 'state')) as { status: { busy: boolean }; finishing: number };
      if (!status.busy && !finishing) return at;
      if (Date.now() > until) throw new Error('Your own app is still designing.');
      await new Promise((done) => setTimeout(done, 500));
    }
  };
  return (turn = turn.then(ready, ready)) as Promise<string>;
}

async function close() {
  clearTimeout(idle);
  const closing = ours;
  ours = undefined;
  await closing?.browser.close();
  await closing?.server.close();
}

// Our app must not outlive whoever we serve.
process.stdin.on('close', () => close().then(() => process.exit()));

await server.connect(new StdioServerTransport());
