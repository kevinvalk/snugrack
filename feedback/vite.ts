// The dev server's side of feedback: it stores the notes the overlay sends, tells the overlay when
// notes change, and relays the MCP server's commands to the open tab. Only `npm run dev` uses it.

import { readFile } from 'node:fs/promises';
import type { ServerResponse } from 'node:http';
import { join } from 'node:path';
import { buffer, json } from 'node:stream/consumers';
import type { Plugin } from 'vite';
import * as store from './store.ts';

/** How long a command waits for the tab before giving up. */
const PATIENCE = 20_000;

export default function feedback(): Plugin {
  return {
    name: 'snugrack-feedback',
    apply: 'serve',
    configureServer(server) {
      // Commands for the tab, each answered by the call it carries.
      const waiting = new Map<number, (answer: unknown) => void>();
      let calls = 0;
      server.ws.on('feedback:answer', (answer: { call: number }) => {
        waiting.get(answer.call)?.(answer);
        waiting.delete(answer.call);
      });
      // SNUGRACK_FEEDBACK may put the notes outside the repo, which the server doesn't watch by itself.
      server.watcher.add(store.DIR);
      server.watcher.on('all', (_, path) => path.startsWith(join(store.DIR, '/')) && path.endsWith('.json') && server.ws.send('feedback:changed', {}));

      server.middlewares.use('/__feedback', async (req, res) => {
        // CORS only hides answers from other sites, their simple POSTs still land: one could write notes the agent
        // takes for the user's. Browsers mark such requests; the overlay's are same-origin, the MCP server's unmarked.
        if (req.headers['sec-fetch-site'] === 'cross-site') {
          res.statusCode = 403;
          return res.end();
        }
        try {
          const path = req.url ?? '/';
          if (req.method === 'GET' && path === '/notes') return send(res, await store.list());
          if (req.method === 'POST' && path === '/notes') {
            const { note, pngs } = (await json(req)) as { note: Omit<store.Note, 'id' | 'status'>; pngs: string[] };
            return send(res, await store.create(note, pngs.map((png) => Buffer.from(png, 'base64'))));
          }
          const id = path.match(/^\/notes\/(\d+)$/)?.[1];
          if (id && req.method === 'POST') {
            const { pngs = [], ...change } = (await json(req)) as store.Change & { pngs?: string[] };
            return send(res, await store.update(id, change, pngs.map((png) => Buffer.from(png, 'base64'))));
          }
          if (id && req.method === 'DELETE') return send(res, await store.remove(id));
          if (req.method === 'GET' && path === '/models') return send(res, await store.models());
          const model = path.match(/^\/models\/([\w-]+)$/)?.[1];
          if (model && req.method === 'PUT') return send(res, await store.keep(model, await buffer(req)));
          if (model && req.method === 'GET') return res.end(await readFile(store.model(model)));
          if (req.method === 'POST' && path === '/tab') {
            const call = ++calls;
            const answer = new Promise((resolve) => {
              waiting.set(call, resolve);
              setTimeout(() => waiting.delete(call) && resolve({ ok: false, error: 'No SnugRack tab answered: open the app in a browser.' }), PATIENCE);
            });
            server.ws.send('feedback:command', { call, ...((await json(req)) as object) });
            return send(res, await answer);
          }
          res.statusCode = 404;
          res.end();
        } catch (e) {
          res.statusCode = 500;
          res.end(String(e));
        }
      });
    },
  };
}

function send(res: ServerResponse, value: unknown) {
  res.setHeader('Content-Type', 'application/json');
  res.end(JSON.stringify(value));
}
