<script lang="ts">
  // Feedback for the agent, in development: pin a note to spots on parts or to an element of the
  // interface, or write a free one. Each goes to .feedback/ with what it points at, the code that
  // made it, the app as it was and a screenshot of each spot; the agent's answers come back here.
  import { MessageSquarePlus, Box, MousePointerClick, X } from '@lucide/svelte';
  import { get, set } from 'idb-keyval';
  import { domToPng } from 'modern-screenshot';
  import { tick } from 'svelte';
  import { Matrix4, Vector3 } from 'three';
  import { engine, type PartMesh } from '../ui/engine/engine.ts';
  import { partName, studio } from '../ui/studio.svelte.ts';
  import { view } from '../ui/viewport/Viewport.svelte';
  import { current as viewer } from '../ui/viewport/viewer.ts';
  import type { Change, Note, Spot, View } from './store.ts';
  import { sources } from './trace.ts';

  type Draft = Omit<Note, 'id' | 'status' | 'thread'>;

  let open = $state(false);
  let notes = $state<Note[]>([]);
  let mode = $state<'' | 'model' | 'ui'>('');
  /**
   * The note being written, with a screenshot of each of its spots as it was pinned, or one of the page if it has none.
   */
  let draft = $state<{ note: Draft; pngs: string[]; text: string } | null>(null);
  let hovered = $state<DOMRect | null>(null);
  let capturing = $state(false);
  /** Notes being edited, with what they say so far, and replies being written. */
  let editing = $state<Record<string, string>>({});
  let replies = $state<Record<string, string>>({});
  /** Resolved notes stay out of sight, list and pins, unless the user asks for the archive. */
  let archive = $state(false);
  let root: HTMLElement;

  const shown = $derived(
    notes.filter((n) => archive || n.status === 'open').sort((a, b) => Number(a.status === 'resolved') - Number(b.status === 'resolved') || b.id.localeCompare(a.id)),
  );
  const openCount = $derived(notes.filter((n) => n.status === 'open').length);

  async function load() {
    notes = await (await fetch('/__feedback/notes')).json();
  }
  load();
  import.meta.hot?.on('feedback:changed', load);

  // Pins on the model, orange while open, green once resolved, red for the one being written.
  $effect(() =>
    viewer?.setMarkers(
      [...shown, ...(draft ? [{ ...draft.note, status: 'new' as const }] : [])].flatMap((n) =>
        n.spots.map((spot) => ({ point: spot.point, part: spot.part, color: { open: 0xf5a524, resolved: 0x22c55e, new: 0xef4444 }[n.status] })),
      ),
    ),
  );

  // What a note was last pinned to stays lit while it's being written, so that spot's screenshot shows it.
  $effect(() => {
    if (mode !== 'model' && !draft?.note.spots.length) viewer?.probe();
  });

  /** The view as it is. */
  const seen = (): View => ({ camera: viewer!.pose, ...$state.snapshot(view) });

  /** Show the rack as a view did, or the part of one that's given. */
  function look({ camera, ...shows }: Partial<View>) {
    Object.assign(view, shows);
    if (camera && viewer) viewer.pose = camera;
  }

  /** The whole page as the user sees it, with this overlay's panel out of the way. */
  async function screenshot(): Promise<string> {
    capturing = true;
    await new Promise(requestAnimationFrame);
    try {
      return (await domToPng(document.documentElement, { scale: 1 })).split(',')[1];
    } finally {
      capturing = false;
    }
  }

  function start(kind: 'model' | 'ui') {
    mode = kind;
    draft = null;
  }

  /** Take a spot off the note being written, its screenshot with it; without any, there's no note. */
  function unpin(i: number) {
    draft!.note.spots.splice(i, 1);
    draft!.pngs.splice(i, 1);
    if (!draft!.note.spots.length) draft = null;
  }

  /** Start a note on the app as it is now. */
  async function begin(about: Pick<Note, 'spots' | 'ui'>) {
    const page = { doc: $state.snapshot(studio.doc)!, selection: studio.selection, view: seen(), status: studio.status };
    draft = { note: { ...about, page }, pngs: [], text: '' };
    await shoot();
  }

  /** A screenshot for the note being written: of its latest spot, pin and all, or of the page. */
  async function shoot() {
    const [mine, n] = [draft!, Math.max(draft!.note.spots.length - 1, 0)];
    const png = await screenshot();
    // The user may have cancelled or started another note meanwhile, which takes screenshots of its own.
    if (draft === mine) draft.pngs[n] = png;
  }

  // While pinning, the next click goes to us, not to the app.
  function onClick(e: MouseEvent) {
    if (!mode || root.contains(e.target as Node)) return;
    e.preventDefault();
    e.stopPropagation();
    if (mode === 'model') pinModel(e);
    else pinUi(e.target as HTMLElement);
    mode = '';
  }

  /** A spot for a new note, or one more for the note being written if that has spots. */
  async function pinModel(e: MouseEvent) {
    const hit = viewer?.probe(e);
    const mesh = hit && studio.design?.meshes.find((m) => m.row === hit.part.row && m.kind === hit.part.kind && m.device === hit.part.device);
    if (!hit || !mesh) return;
    // What the pin is on: an edge's middle lies on both faces it's between, a face is only sure to be where it was
    // clicked.
    const f = hit.feature;
    const on = f.kind === 'edge' ? f.a.map((c, i) => (c + f.b[i]) / 2) : f.kind === 'point' ? f.at : hit.point;
    // A part's trees are in its own frame.
    const made = sources(engine.trees(mesh), [on[0] - mesh.origin[0], on[1] - mesh.origin[1], on[2]]);
    const spot: Spot = { ...hit, part: { ...hit.part, name: partName(mesh) }, sources: made, finished: mesh.step !== undefined, view: seen() };
    const why = f.kind === 'edge' ? sharp(mesh, on) : undefined;
    if (draft?.note.spots.length) {
      draft.note.spots.push(spot);
      await shoot();
    } else await begin({ spots: [spot] });
    // The answer goes to its spot, if that's still there.
    const said = await why;
    const mine = draft?.note.spots.find((other) => String(other.point) === String(spot.point));
    if (said && mine) mine.why = said;
  }

  /** Why an edge of a part, through a point in the rack, shows sharp. */
  async function sharp(mesh: PartMesh, on: number[]): Promise<string> {
    if (!studio.made?.build.round) return 'Round edges is off';
    const at = new Vector3().fromArray(on).applyMatrix4(new Matrix4().fromArray(mesh.placement).invert());
    const why = await engine.why(mesh, { x: at.x, y: at.y, z: at.z });
    return why ?? (mesh.step === undefined ? 'it’s a corner we round, on a part that wasn’t finished yet' : 'it’s a corner we round, which the kernel didn’t manage here');
  }

  async function pinUi(el: HTMLElement) {
    // Svelte marks each element in development with the component and line that rendered it.
    let at: HTMLElement | null = el;
    while (at && !(at as any).__svelte_meta) at = at.parentElement;
    const loc = (at as any)?.__svelte_meta?.loc as { file: string; line: number; column: number } | undefined;
    const label = el.getAttribute('aria-label') ?? el.textContent?.replace(/\s+/g, ' ').trim().slice(0, 120) ?? '';
    hovered = el.getBoundingClientRect();
    await begin({ spots: [], ui: { file: loc?.file, line: loc?.line, column: loc?.column, selector: path(el), text: label } });
    hovered = null;
  }

  // What a click would pin lights up: on a part the corner, edge or face, as when measuring.
  function onMove(e: PointerEvent) {
    if (!mode || root.contains(e.target as Node)) return;
    if (mode === 'model') viewer?.probe(e);
    else hovered = (e.target as HTMLElement).getBoundingClientRect();
  }

  /** A selector that finds the element again: tags and positions from the page down. */
  function path(el: HTMLElement): string {
    const steps: string[] = [];
    for (let at: HTMLElement | null = el; at && at !== document.body; at = at.parentElement) {
      const same = at.parentElement ? [...at.parentElement.children].filter((c) => c.tagName === at!.tagName) : [];
      steps.unshift(`${at.tagName.toLowerCase()}${same.length > 1 ? `:nth-of-type(${same.indexOf(at) + 1})` : ''}`);
    }
    return steps.join(' > ');
  }

  async function save() {
    if (!draft?.text.trim() || !shot) return;
    // The models of the devices in the rack go along, once each: with them the agent opens the document as it was.
    const { project, models } = draft.note.page.doc;
    const kept: string[] = await (await fetch('/__feedback/models')).json();
    for (const id of new Set(project.rows.flatMap((r) => r.devices))) {
      const file = models[id]?.file && !kept.includes(id) ? await get<Uint8Array<ArrayBuffer>>(id) : undefined;
      if (file) await fetch(`/__feedback/models/${id}`, { method: 'PUT', body: file });
    }
    const note = { ...draft.note, thread: [{ who: 'user', text: draft.text.trim(), at: new Date().toISOString() }] };
    await fetch('/__feedback/notes', { method: 'POST', body: JSON.stringify({ note, pngs: draft.pngs }) });
    draft = null;
    await load();
  }

  async function update(n: Note, change: Change) {
    await fetch(`/__feedback/notes/${n.id}`, { method: 'POST', body: JSON.stringify(change) });
    delete editing[n.id];
    replies[n.id] = '';
    await load();
  }

  async function remove(n: Note) {
    if (!confirm(`Delete note #${n.id} and its screenshot?`)) return;
    await fetch(`/__feedback/notes/${n.id}`, { method: 'DELETE' });
    await load();
  }

  /** Back to what a note is about, or to one of its spots, the way it showed then. */
  function show(n: Note, spot?: Spot) {
    const view = spot?.view ?? n.page.view;
    if (view) look(view);
    if (spot) studio.selection = { row: spot.part.row, device: spot.part.device };
    else if (n.ui) {
      const el = document.querySelector(n.ui.selector);
      el?.scrollIntoView({ block: 'nearest' });
      hovered = el?.getBoundingClientRect() ?? null;
      setTimeout(() => (hovered = null), 1500);
    }
  }

  // The agent, through the MCP server, asks this tab for a screenshot or its state, or to open a note's document.
  type Command = { call: number; command: string; args: { view?: Partial<View>; note?: Note } };
  import.meta.hot?.on('feedback:command', async ({ call, command, args }: Command) => {
    try {
      let value: unknown;
      if (command === 'screenshot') {
        // As the agent asks to see it, then back as it was: the user may be looking too.
        const before = seen();
        look(args.view ?? {});
        await tick();
        await new Promise((done) => setTimeout(done, 300));
        value = await screenshot();
        look(before);
      } else if (command === 'state') {
        value = {
          doc: $state.snapshot(studio.doc),
          selection: studio.selection,
          view: seen(),
          status: studio.status,
          finishing: studio.finishing,
          warnings: studio.design?.warnings ?? [],
          parts: (studio.design?.meshes ?? []).map((m) => ({ name: partName(m), size: m.size, grams: m.grams, finished: m.step !== undefined })),
        };
      } else if (command === 'open' && args.note) {
        // Only in a browser the agent drives: in the user's, it would take the place of their work.
        if (!navigator.webdriver) throw new Error('Only an app of the agent’s own opens a note’s document.');
        const { doc, selection } = args.note.page;
        const fetched = Object.keys(doc.models).map(async (id) => {
          const file = await fetch(`/__feedback/models/${id}`);
          if (file.ok) await set(id, new Uint8Array(await file.arrayBuffer()));
        });
        await Promise.all(fetched);
        await studio.open(doc);
        studio.selection = selection;
        // Until the design of it starts, which the app sees to, the last one's status would pass for its own.
        studio.status = { busy: true };
      } else throw new Error(`Unknown command ${command}`);
      import.meta.hot?.send('feedback:answer', { call, ok: true, value });
    } catch (e) {
      import.meta.hot?.send('feedback:answer', { call, ok: false, error: String(e) });
    }
  });

  /** A spot in a line: its part, what's pinned there and what that's made of. Older notes say less. */
  function at(spot: Spot) {
    const made = (spot.sources ?? []).slice(0, spot.feature?.kind === 'edge' ? 2 : 1).map((s) => s.name);
    return [spot.part.name, spot.feature?.kind, made.join(' / ')].filter(Boolean).join(' · ');
  }

  const where = ({ ui }: Pick<Note, 'ui'>) => (ui ? `${ui.text || ui.selector}${ui.file ? ` · ${ui.file}:${ui.line}` : ''}` : 'General');
  /** Whether the note being written has every screenshot it should. */
  const shot = $derived(!!draft && draft.pngs.filter(Boolean).length === Math.max(draft.note.spots.length, 1));
</script>

<svelte:window onclickcapture={onClick} onpointermovecapture={onMove} onkeydown={(e) => e.key === 'Escape' && ((mode = ''), (hovered = null))} />

{#if hovered}
  <div class="pointer-events-none fixed z-50 rounded-lg border-2 border-accent" style:left="{hovered.left - 4}px" style:top="{hovered.top - 4}px" style:width="{hovered.width + 8}px" style:height="{hovered.height + 8}px"></div>
{/if}

<div bind:this={root} class={['fixed right-3 bottom-3 z-40 flex flex-col items-end gap-2', capturing && 'invisible']}>
  {#if open}
    <section class="flex max-h-[70vh] w-96 flex-col gap-2 overflow-y-auto rounded-lg border border-line bg-surface p-3 shadow-xl shadow-black/25" aria-label="Feedback">
      <header class="flex items-center gap-1">
        <h2 class="mr-auto font-semibold">Feedback</h2>
        <button class="btn btn-quiet" aria-pressed={mode === 'model'} title="Click a spot on a part" onclick={() => start('model')}><Box size={16} /> Model</button>
        <button class="btn btn-quiet" aria-pressed={mode === 'ui'} title="Click an element of the interface" onclick={() => start('ui')}><MousePointerClick size={16} /> UI</button>
        <button class="btn btn-quiet" title="A note about anything else" onclick={() => begin({ spots: [] })}><MessageSquarePlus size={16} /> Note</button>
      </header>
      {#if mode}
        <p class="text-muted">Click {mode === 'model' ? 'a corner, an edge or a face of a part' : 'an element'} to pin a note to it. Esc cancels.</p>
      {/if}
      {#if draft}
        <form class="flex flex-col gap-2 rounded-lg bg-raised p-2" onsubmit={(e) => (e.preventDefault(), save())}>
          {#each draft.note.spots as spot, i}
            <p class="flex items-start gap-1 text-muted">
              <span class="grow">{at(spot)}{#if spot.why}<br />Sharp: {spot.why}{/if}</span>
              <button type="button" class="btn btn-quiet" aria-label="Take this spot off the note" title="Take this spot off the note" onclick={() => unpin(i)}><X size={14} /></button>
            </p>
          {:else}
            <p class="text-muted">{where(draft.note)}</p>
          {/each}
          <!-- svelte-ignore a11y_autofocus -->
          <textarea class="input h-24 py-1" placeholder="What should change, and why?" bind:value={draft.text} autofocus></textarea>
          <footer class="flex justify-end gap-2">
            {#if draft.note.spots.length}
              <button type="button" class="btn btn-quiet mr-auto" aria-pressed={mode === 'model'} title="Pin this note to another spot too" onclick={() => (mode = 'model')}><Box size={16} /> Another spot</button>
            {/if}
            <button type="button" class="btn" onclick={() => (draft = null)}>Cancel</button>
            <button class="btn border-accent bg-accent text-white" disabled={!shot}>Save</button>
          </footer>
        </form>
      {/if}
      {#each shown as n (n.id)}
        <article class={['flex flex-col gap-1 border-t border-line pt-2', n.status === 'resolved' && 'opacity-60']}>
          {#each n.spots as spot, i}
            <button class="btn btn-quiet h-auto justify-start p-0 text-left whitespace-normal text-ink" onclick={() => show(n, spot)}>
              <span class="text-muted">#{n.id}{n.spots.length > 1 ? `.${i + 1}` : ''}</span> {at(spot)}
            </button>
            {#if spot.why}<p class="text-muted">Sharp: {spot.why}</p>{/if}
          {:else}
            <button class="btn btn-quiet h-auto justify-start p-0 text-left whitespace-normal text-ink" onclick={() => show(n)}>
              <span class="text-muted">#{n.id}</span> {where(n)}
            </button>
          {/each}
          {#if editing[n.id] !== undefined}
            <form class="flex flex-col gap-2" onsubmit={(e) => (e.preventDefault(), editing[n.id].trim() && update(n, { text: editing[n.id].trim(), status: 'open' }))}>
              <!-- svelte-ignore a11y_autofocus -->
              <textarea class="input h-24 py-1" aria-label="Note" bind:value={editing[n.id]} autofocus></textarea>
              <footer class="flex justify-end gap-2">
                <button type="button" class="btn" onclick={() => delete editing[n.id]}>Cancel</button>
                <button class="btn border-accent bg-accent text-white">Save</button>
              </footer>
            </form>
          {:else}
            {#each n.thread as turn}
              <p class={['whitespace-pre-wrap', turn.who === 'agent' && 'border-l-2 border-accent pl-2']}>{turn.text}</p>
            {/each}
            <form class="flex gap-1" onsubmit={(e) => (e.preventDefault(), replies[n.id]?.trim() && update(n, { say: { who: 'user', text: replies[n.id].trim() }, status: 'open' }))}>
              <input class="input min-w-0 grow" placeholder="Reply" aria-label="Reply" bind:value={replies[n.id]} />
            </form>
            <footer class="flex justify-end gap-1">
              <button class="btn btn-quiet" title="Change what you first wrote" onclick={() => (editing[n.id] = n.thread[0].text)}>Edit</button>
              <button class="btn btn-quiet" onclick={() => remove(n)}>Delete</button>
              <button class="btn btn-quiet" onclick={() => update(n, { status: n.status === 'open' ? 'resolved' : 'open' })}>{n.status === 'open' ? 'Resolve' : 'Reopen'}</button>
            </footer>
          {/if}
        </article>
      {/each}
      {#if notes.length > openCount}
        <button class="btn btn-quiet self-start" aria-pressed={archive} onclick={() => (archive = !archive)}>
          {archive ? 'Hide resolved' : `Show resolved · ${notes.length - openCount}`}
        </button>
      {/if}
    </section>
  {/if}
  <button class="btn border-accent bg-accent text-white shadow-lg" aria-expanded={open} onclick={() => (open = !open)}>
    {#if open}<X size={16} />{:else}<MessageSquarePlus size={16} />{/if}
    Feedback{openCount ? ` · ${openCount}` : ''}
  </button>
</div>
