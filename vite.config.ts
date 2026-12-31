import { resolve } from 'node:path';
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import feedback from './feedback/vite.ts';
import { changelog, version } from './version.ts';

// The e2e builds its own core into SNUGRACK_WASM, away from ui/wasm, which a running dev server serves.
const wasm = process.env.SNUGRACK_WASM;

export default defineConfig({
  base: './',
  define: { 'import.meta.env.VERSION': JSON.stringify(version), 'import.meta.env.CHANGELOG': JSON.stringify(changelog) },
  resolve: { alias: wasm ? [{ find: /^(\.\.?\/)+wasm\//, replacement: `${resolve(wasm)}/` }] : [] },
  plugins: [tailwindcss(), svelte({ configFile: false }), feedback()],
  // The dev server's look for what to bundle ahead doesn't reach into workers: found only once one runs, the kernel
  // would have it reload the page.
  optimizeDeps: { include: ['occt-wasm'] },
  worker: { format: 'es' },
  // The web app shares its root with the Rust workspace; cargo's output is none of its business.
  server: { watch: { ignored: ['**/target/**'] } },
});
