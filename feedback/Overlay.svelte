<script lang="ts">
  // Feedback for the agent, in development: pin a note to spots on parts and devices or to an element of the
  // interface, or write a free one. Each goes to .feedback/ with what it points at, the code that
  // made it, the app as it was and a screenshot of each spot; the agent's answers come back here.
  import { MessageSquarePlus, Box, MousePointerClick, Plus, X } from '@lucide/svelte';
  import { get } from 'idb-keyval';
  import { domToPng } from 'modern-screenshot';
  import { onMount, tick } from 'svelte';
  import { Matrix4, Vector3 } from 'three';
  import { engine, isBracket, type PartMesh } from '../ui/engine/engine.ts';
  import { partName, studio } from '../ui/studio.svelte.ts';
  import { view } from '../ui/viewport/Viewport.svelte';
  import { current as viewer, type Probe } from '../ui/viewport/viewer.ts';
  import type { Change, Note, Spot, View } from './store.ts';
  import { sources } from './trace.ts';

  type Draft = Omit<Note, 'id' | 'status' | 'thread'>;
  /** Spots pinned to a note and not saved yet, each with its screenshot as it was pinned. */
  type Pinned = { spots: Spot[]; pngs: string[] };

  type Work = {
    open: boolean;
    /**
     * The note being written, with a screenshot of each of its spots as it was pinned, or one of the page if it has
     * none.
     */
    draft: { note: Draft; pngs: string[]; text: string } | null;
    /** Notes being edited, with what they say so far and the spots added to them, and replies being written. */
    editing: Record<string, Pinned & { text: string }>;
    replies: Record<string, string>;
    /** Resolved notes stay out of sight, list and pins, unless the user asks for the archive. */
    archive: boolean;
    /** Notes open while the panel is: one the agent resolves meanwhile stays where the user may be reading it. */
    kept: string[];
  };
  // Every edit to the app's code the agent makes reloads us, often while the user writes: their work outlives that.
  const work: Work = $state({ open: false, draft: null, editing: {}, replies: {}, archive: false, kept: [], ...import.meta.hot?.data.work });
  if (import.meta.hot) import.meta.hot.data.work = work;

  let notes = $state<Note[]>([]);
  let mode = $state<'' | 'model' | 'ui'>('');
  /** The note being edited that the next spot goes to, rather than to the one being written or a new one. */
  let adding = $state<string | null>(null);
  let hovered = $state<DOMRect | null>(null);
  let root: HTMLElement;
  let panel: HTMLElement;
  let text = $state<HTMLTextAreaElement>();
  let editors: Record<string, HTMLTextAreaElement> = {};
  /** Where the last press was, so a drag of the view pins nothing. */
  let down = [0, 0];
  const click = (e: MouseEvent) => Math.hypot(e.clientX - down[0], e.clientY - down[1]) < 4;
  /** A change to the notes is on its way: Save or Enter pressed again meanwhile would send it twice. */
  let sending = $state(false);

  // Newest first, and a note keeps its place as it's resolved; one with words of the user's still in it stays in sight.
  const shown = $derived(
    notes
      .filter((n) => work.archive || n.status === 'open' || (work.open && work.kept.includes(n.id)) || work.replies[n.id] || work.editing[n.id] !== undefined)
      .sort((a, b) => Number(b.id) - Number(a.id)),
  );
  const open = $derived(notes.filter((n) => n.status === 'open').map((n) => n.id));

  let loads = 0;
  async function load() {
    const mine = ++loads;
    const loaded = await (await fetch('/__feedback/notes')).json();
    // A note comes as several files, each a change: only the latest load counts.
    if (mine !== loads) return;
    notes = loaded;
    if (work.open) work.kept = [...new Set([...work.kept, ...open])];
  }
  onMount(() => {
    if (work.open) panel.showPopover();
  });
  load();
  import.meta.hot?.on('feedback:changed', load);

  /** The spots of the note being written. */
  const writing = $derived<Pinned | undefined>(work.draft ? { spots: work.draft.note.spots, pngs: work.draft.pngs } : undefined);
  // Pins on the model, orange while open, green once resolved, red for the ones not saved yet.
  const unsaved = $derived([...(work.draft ? [work.draft.note] : []), ...Object.values(work.editing)].map(({ spots }) => ({ spots, status: 'new' as const })));
  $effect(() =>
    viewer?.setMarkers(
      [...shown, ...unsaved].flatMap((n) =>
        n.spots.map((spot) => ({ point: spot.point, part: spot.part, color: { open: 0xf5a524, resolved: 0x22c55e, new: 0xef4444 }[n.status] })),
      ),
    ),
  );

  // What a note was last pinned to stays lit while it's being written, so that spot's screenshot shows it.
  $effect(() => {
    if (mode !== 'model' && !unsaved.some((n) => n.spots.length)) viewer?.probe();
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
    // The viewer draws a new pin, and what it's on lit up, in its next frame.
    await new Promise(requestAnimationFrame);
    return (await domToPng(document.documentElement, { scale: 1, filter: (node) => node !== root })).split(',')[1];
  }

  /** Take a spot off a note, its screenshot with it. */
  function unpin(from: Pinned, i: number) {
    from.spots.splice(i, 1);
    from.pngs.splice(i, 1);
  }

  /** Start pinning, to the note being edited `to` if given, or stop. */
  function pin(kind: typeof mode, to: string | null = null) {
    mode = kind;
    adding = to;
    hovered = null;
  }

  /** Whether what the user wrote may go: it may if they wrote nothing new. */
  const discard = (changed: boolean) => !changed || confirm('Discard what you wrote?');

  /** Start a note on the app as it is now. */
  async function begin(about: Pick<Note, 'spots' | 'ui'>) {
    const page = { doc: $state.snapshot(studio.doc)!, selection: studio.selection, view: seen(), status: studio.status };
    work.draft = { note: { ...about, page }, pngs: [], text: '' };
    tick().then(() => text?.focus());
    await shoot(writing!);
  }

  /** A screenshot for a note: of its latest spot, pin and all, or of the page. Of one cancelled meanwhile, it's lost
   *  with it. */
  async function shoot(to: Pinned) {
    const n = Math.max(to.spots.length - 1, 0);
    to.pngs[n] = await screenshot();
  }

  // While pinning, clicks go to us, not to the app, and one that misses the parts and devices leaves us pinning. One
  // that ended a drag of the view pins nothing: a click, as in the viewer, is a press that moved less than 4 pixels.
  function onClick(e: MouseEvent) {
    if (!mode || root.contains(e.target as Node) || !click(e)) return;
    e.preventDefault();
    e.stopPropagation();
    const hit = mode === 'model' ? viewer?.probe(e) : null;
    const mesh = hit ? studio.design?.meshes.find((m) => m.row === hit.part.row && m.kind === hit.part.kind && m.device === hit.part.device) : undefined;
    if (mode === 'model' && !mesh && hit?.part.kind !== 'device') return;
    const to = adding;
    pin('');
    if (hit) pinModel(hit, mesh, to);
    else pinUi(e.target as HTMLElement);
  }

  /**
   * A spot for a new note, or one more for the note being written, or for the one being edited `to`: on a part, its
   * `mesh`, or on a device.
   */
  async function pinModel(hit: Probe, mesh: PartMesh | undefined, to: string | null) {
    // What the pin is on: an edge's middle lies on both faces it's between, a face is only sure to be where it was
    // clicked.
    const f = hit.feature;
    const on = f.kind === 'edge' ? f.a.map((c, i) => (c + f.b[i]) / 2) : f.kind === 'point' ? f.at : hit.point;
    // A part's trees are in its own frame.
    const made = mesh && {
      sources: sources(engine.trees(mesh), isBracket(mesh)
        ? new Vector3().fromArray(on).applyMatrix4(new Matrix4().fromArray(mesh.placement).invert()).toArray()
        : [on[0] - mesh.origin[0], on[1] - mesh.origin[1], on[2]]),
      finished: mesh.step !== undefined,
    };
    const spot: Spot = { ...hit, part: { ...hit.part, name: partName(hit.part) }, ...made, view: seen() };
    const why = mesh && f.kind === 'edge' ? sharp(mesh, on) : undefined;
    const into = to !== null ? work.editing[to] : writing;
    if (into) {
      into.spots.push(spot);
      await shoot(into);
    } else await begin({ spots: [spot] });
    // The answer goes to its spot, if that's still there.
    const said = await why;
    const mine = (to !== null ? work.editing[to] : writing)?.spots.find((other) => String(other.point) === String(spot.point));
    if (said && mine) mine.why = said;
  }

  /** Why an edge of a part, through a point in the rack, shows sharp. */
  async function sharp(mesh: PartMesh, on: number[]): Promise<string> {
    if (mesh.bed === 'side') return 'Printed rack ears keep their designed ribs, chamfers and screw seats';
    if (mesh.bed === 'mill') return 'Machined ears keep their specified radii';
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

  // The viewer takes a click as the button comes up, before the click is ours: we keep that from it, and tell its
  // controls, which wait for the button too, that the press is over. A hole being dragged has the host, not the canvas.
  function onUp(e: PointerEvent) {
    if (!mode || !(e.target instanceof HTMLCanvasElement) || !click(e)) return;
    e.stopPropagation();
    e.target.dispatchEvent(new PointerEvent('pointercancel', e));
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

  /** Make a change to the notes, unless one is on its way already: whether it was made, so what was written stays
   *  where it wasn't. */
  async function send(change: () => Promise<Response | undefined>): Promise<boolean> {
    if (sending) return false;
    sending = true;
    let made = false;
    try {
      made = (await change())?.ok ?? false;
    } finally {
      sending = false;
    }
    await load();
    return made;
  }

  async function save() {
    const draft = work.draft;
    if (!draft?.text.trim() || !shot) return;
    // The models of the devices in the rack go along, once each: with them the agent opens the document as it was.
    const { project, models } = draft.note.page.doc;
    const kept: string[] = await (await fetch('/__feedback/models')).json();
    for (const id of new Set(project.rows.flatMap((r) => r.devices))) {
      const file = models[id]?.file && !kept.includes(id) ? await get<Uint8Array<ArrayBuffer>>(id) : undefined;
      if (file) await fetch(`/__feedback/models/${id}`, { method: 'PUT', body: file });
    }
    const note = { ...draft.note, thread: [{ who: 'user', text: draft.text.trim(), at: new Date().toISOString() }] };
    const sent = await fetch('/__feedback/notes', { method: 'POST', body: JSON.stringify({ note, pngs: draft.pngs }) });
    if (sent.ok && work.draft === draft) work.draft = null;
    return sent;
  }

  const update = (n: Note, change: Change, pngs: string[] = []) =>
    send(() => fetch(`/__feedback/notes/${n.id}`, { method: 'POST', body: JSON.stringify({ ...change, pngs }) }));

  async function edit(n: Note) {
    work.editing[n.id] = { text: n.thread[0].text, spots: [], pngs: [] };
    await tick();
    editors[n.id]?.focus();
  }

  /** Save what the user changed of a note: what they wrote, and the spots they added, once each has its screenshot. */
  async function amend(n: Note) {
    const { text, spots, pngs } = work.editing[n.id];
    if (!text.trim() || pngs.filter(Boolean).length < spots.length) return;
    if (await update(n, { text: text.trim(), spots, status: 'open' }, pngs)) delete work.editing[n.id];
  }

  const remove = (n: Note) => confirm(`Delete note #${n.id} and its screenshot?`) && send(() => fetch(`/__feedback/notes/${n.id}`, { method: 'DELETE' }));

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
        const files: Record<string, Uint8Array> = {};
        const ready = Promise.all(Object.keys(doc.models).map(async (id) => {
          const file = await fetch(`/__feedback/models/${id}`);
          if (file.ok) files[id] = new Uint8Array(await file.arrayBuffer());
        }));
        await studio.open(ready.then(() => ({ doc, files })), false, selection);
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
  const shot = $derived(!!work.draft && work.draft.pngs.filter(Boolean).length === Math.max(work.draft.note.spots.length, 1));
</script>

<!-- Escape stops pinning, and only that: the app doesn't see it then. -->
<svelte:window
  onclickcapture={onClick}
  onpointerdowncapture={(e) => (down = [e.clientX, e.clientY])}
  onpointerupcapture={onUp}
  onpointermovecapture={onMove}
  onkeydowncapture={(e) => mode && e.key === 'Escape' && (e.stopPropagation(), pin(''))}
/>

{#if hovered}
  <div class="pointer-events-none fixed z-50 rounded-lg border-2 border-accent" style:left="{hovered.left - 4}px" style:top="{hovered.top - 4}px" style:width="{hovered.width + 8}px" style:height="{hovered.height + 8}px"></div>
{/if}

<div bind:this={root} class="fixed right-3 bottom-3 z-40">
  <button class="btn border-accent bg-accent text-white shadow-lg" popovertarget="feedback">
    {#if work.open}<X size={16} />{:else}<MessageSquarePlus size={16} />{/if}
    Feedback{open.length ? ` · ${open.length}` : ''}
  </button>
  <!-- Only its button opens and closes it: a manual popover, which nothing else in the app dismisses. -->
  <section
    id="feedback"
    bind:this={panel}
    popover="manual"
    aria-label="Feedback"
    class="mb-2 max-h-[70vh] w-96 flex-col gap-2 overflow-y-auto p-3 open:flex [position-area:top_span-left]"
    ontoggle={(e) => {
      work.open = e.newState === 'open';
      work.kept = open;
      if (!work.open) pin('');
    }}
  >
    <header class="flex items-center gap-1">
      <h2 class="mr-auto font-semibold">Feedback</h2>
      <button class="btn btn-quiet" aria-pressed={mode === 'model' && !work.draft} disabled={!!work.draft} title="Click a spot on a part or a device for a new note" onclick={() => pin(mode === 'model' ? '' : 'model')}><Box size={16} /> Model</button>
      <button class="btn btn-quiet" aria-pressed={mode === 'ui'} disabled={!!work.draft} title="Click an element of the interface" onclick={() => pin(mode === 'ui' ? '' : 'ui')}><MousePointerClick size={16} /> UI</button>
      <button class="btn btn-quiet" disabled={!!work.draft} title="A note about anything else" onclick={() => begin({ spots: [] })}><MessageSquarePlus size={16} /> Note</button>
    </header>
    {#if mode}
      <p class="text-muted">Click {mode === 'model' ? 'a corner, an edge or a face of a part or a device' : 'an element'} {work.draft || adding ? `to add it to ${adding ? `note #${adding}` : 'this note'}` : 'to pin a note to it'}. Esc cancels.</p>
    {/if}
    {#if work.draft}
      <form class="flex flex-col gap-2 rounded-lg bg-raised p-2" onsubmit={(e) => (e.preventDefault(), send(save))}>
        {#each work.draft.note.spots as spot, i}
          <p class="flex items-start gap-1 text-muted">
            <span class="grow">{at(spot)}{#if spot.why}<br />Sharp: {spot.why}{/if}</span>
            {#if work.draft.note.spots.length > 1}
              <button type="button" class="btn btn-quiet" aria-label="Take this spot off the note" title="Take this spot off the note" onclick={() => unpin(writing!, i)}><X size={14} /></button>
            {/if}
          </p>
        {:else}
          <p class="text-muted">{where(work.draft.note)}</p>
        {/each}
        {#if work.draft.note.spots.length}
          <button type="button" class="btn btn-quiet self-start" aria-pressed={mode === 'model' && !adding} title="Click one more spot on a part or a device for this note" onclick={() => pin(mode === 'model' && !adding ? '' : 'model')}><Plus size={16} /> Add another spot</button>
        {/if}
        <textarea class="input h-24 py-1" placeholder="What should change, and why?" bind:this={text} bind:value={work.draft.text}></textarea>
        <footer class="flex justify-end gap-2">
          <button type="button" class="btn" onclick={() => discard(!!work.draft!.text.trim()) && (work.draft = null)}>Cancel</button>
          <button class="btn border-accent bg-accent text-white" disabled={!shot || sending}>Save</button>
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
        {#if work.editing[n.id] !== undefined}
          {@const edited = work.editing[n.id]}
          <form class="flex flex-col gap-2" onsubmit={(e) => (e.preventDefault(), amend(n))}>
            {#each edited.spots as spot, i}
              <p class="flex items-start gap-1 text-muted">
                <span class="grow">New: {at(spot)}{#if spot.why}<br />Sharp: {spot.why}{/if}</span>
                <button type="button" class="btn btn-quiet" aria-label="Take this spot off the note" title="Take this spot off the note" onclick={() => unpin(edited, i)}><X size={14} /></button>
              </p>
            {/each}
            {#if n.spots.length}
              <button type="button" class="btn btn-quiet self-start" aria-pressed={mode === 'model' && adding === n.id} title="Click one more spot on a part or a device for this note" onclick={() => pin(mode === 'model' && adding === n.id ? '' : 'model', n.id)}><Plus size={16} /> Add another spot</button>
            {/if}
            <textarea class="input h-24 py-1" aria-label="Note" bind:this={editors[n.id]} bind:value={edited.text}></textarea>
            <footer class="flex justify-end gap-2">
              <button type="button" class="btn" onclick={() => discard(edited.text !== n.thread[0].text || edited.spots.length > 0) && delete work.editing[n.id]}>Cancel</button>
              <button class="btn border-accent bg-accent text-white" disabled={sending || edited.pngs.filter(Boolean).length < edited.spots.length}>Save</button>
            </footer>
          </form>
        {:else}
          {#each n.thread as turn}
            <p class={['whitespace-pre-wrap', turn.who === 'agent' && 'border-l-2 border-accent pl-2']}>{turn.text}</p>
          {/each}
          <form class="flex gap-1" onsubmit={(e) => (e.preventDefault(), work.replies[n.id]?.trim() && update(n, { say: { who: 'user', text: work.replies[n.id].trim() }, status: 'open' }).then((sent) => sent && delete work.replies[n.id]))}>
            <input class="input min-w-0 grow" placeholder="Reply" aria-label="Reply" bind:value={work.replies[n.id]} />
          </form>
          <footer class="flex justify-end gap-1">
            <button class="btn btn-quiet" title="Change what you first wrote" onclick={() => edit(n)}>Edit</button>
            <button class="btn btn-quiet" onclick={() => remove(n)}>Delete</button>
            <button class="btn btn-quiet" onclick={() => update(n, { status: n.status === 'open' ? 'resolved' : 'open' })}>{n.status === 'open' ? 'Resolve' : 'Reopen'}</button>
          </footer>
        {/if}
      </article>
    {/each}
    {#if notes.length > open.length}
      <button class="btn btn-quiet self-start" aria-pressed={work.archive} onclick={() => (work.archive = !work.archive)}>
        {work.archive ? 'Hide resolved' : `Show resolved · ${notes.length - open.length}`}
      </button>
    {/if}
  </section>
</div>
