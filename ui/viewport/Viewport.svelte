<script module lang="ts">
  import { Viewer, type Layer, type Section, type Tool, type ViewName } from './viewer.ts';

  /** What the view shows of the rack. Out in the open, so a feedback note can keep it, in development, and put it back. */
  export const view = $state({ hidden: [] as Layer[], explode: 0, cut: '' as '' | Section['axis'], at: 0.5 });
</script>

<script lang="ts">
  import { Circle, LoaderCircle, LocateFixed, Ruler, SquareMousePointer, TriangleAlert, X } from '@lucide/svelte';
  import type { Measurement } from './measure.ts';
  import { isBracket } from '../engine/engine.ts';
  import { studio } from '../studio.svelte.ts';

  const VIEWS: Record<ViewName, string> = { iso: 'Iso', front: 'Front', top: 'Top', side: 'Side', back: 'Back' };
  const LAYERS: Record<Layer, string> = { device: 'Devices', faceplate: 'Faceplates', cage: 'Cages', ears: 'Rack ears', rails: 'Rails' };
  const CUTS: Record<Section['axis'], string> = { x: 'Side cut', y: 'Plan cut', z: 'Depth cut' };
  const TOOLS = [
    { tool: 'measure', Icon: Ruler, label: 'Measure', hint: 'Measure between points, edges and faces' },
    { tool: 'hole', Icon: Circle, label: 'Hole', hint: 'Put a hole for a cable straight through a faceplate, where you click' },
    { tool: 'front', Icon: SquareMousePointer, label: 'Set front', hint: 'Click the side of a device that goes against its faceplate' },
  ] as const;

  /** For the view buttons; the viewer itself follows the app from inside `attach`. */
  let viewer: Viewer | undefined;
  let tool = $state<Tool>(null);
  let measured = $state.raw<Measurement>({ picked: 0, mm: null, degrees: null, device: null });
  // Warnings the user has put away, by what they say; one that comes back changed shows again.
  let dismissed = $state.raw<string[]>([]);
  $effect(() => {
    studio.doc;
    dismissed = [];
  });
  const warnings = $derived(studio.warnings.map((w) => ({ ...w, key: JSON.stringify(w) })).filter((w) => !dismissed.includes(w.key)));

  const rows = $derived(studio.design?.rows ?? []);
  const instances = $derived.by(() => {
    // Those left out show beside the rack, where they can be set right.
    return rows.flatMap((report, r) =>
      report.devices.flatMap((placed, d) => {
        const id = studio.designed(r, d) ?? '';
        const [object, matrix] = [studio.loaded.get(id)?.scene, placed?.matrix ?? report.aside[d]];
        return matrix && object ? [{ model: object, matrix, place: { row: r, device: d } }] : [];
      }),
    );
  });

  const holes = $derived(rows.flatMap((report, row) =>
    report.devices.flatMap((placed, device) =>
      placed?.holes.map((h, hole) => ({ ...h, row, device, hole, origin: placed.origin })) ?? [],
    ),
  ));

  /**
   * A hole at a spot in the rack, for the device at `at`, or with none given, the nearest one in its row; none for a
   * device on its own rack ears, which has nothing printed to go through.
   */
  function addHole(at: { row: number; device: number | null }, x: number, y: number) {
    // Only on the design of the project as it is, or the place it gives could hold another device by now.
    const placed = studio.current && !studio.doc!.project.rows[at.row].racked ? studio.design!.rows[at.row].devices : [];
    const near = (d: number) => (placed[d] ? Math.abs(placed[d]!.origin[0] - x) : Infinity);
    const device = at.device ?? placed.reduce((best, _, d) => (near(d) < near(best) ? d : best), 0);
    const o = placed[device]?.origin;
    if (o) studio.addHole({ row: at.row, device }, x - o[0], y - o[1]);
  }

  // The viewer lives as long as its element; these effects keep it in step with the app.
  function attach(el: HTMLElement) {
    const v = (viewer = new Viewer(el, {
      pick: (pick) => (studio.selection = pick),
      measure: (m) => {
        measured = m;
        // A length on one device can calibrate its model, unless it's a box: we show that device.
        const model = m.device && m.mm !== null ? studio.model(m.device.row, m.device.device) : undefined;
        studio.measured = model && !model.box ? { ...m.device!, mm: m.mm! } : null;
        if (studio.measured) studio.selection = { ...m.device! };
      },
      hole: addHole,
      move: (hole, x, y) => {
        if (studio.current) studio.moveHole(hole, hole.hole, x - hole.origin[0], y - hole.origin[1]);
      },
      front: (place, side) => {
        const id = studio.designed(place.row, place.device);
        if (!id) return;
        studio.selection = { ...place };
        studio.face(id, side);
      },
    }));
    $effect(() => v.setDevices(instances));
    $effect(() => v.setRails(studio.design?.panel, studio.units, studio.made?.build.plate ?? 0, studio.doc?.railHoles === 'round'));
    const meshes = $derived(studio.design?.meshes ?? []);
    $effect(() => v.setParts(meshes, rows));
    let framed = 0;
    $effect(() => {
      studio.doc;
      v.autoFrame = true;
      framed = 0;
    });
    // Take in late arrivals until the user positions the camera.
    $effect(() => {
      const count = meshes.length + instances.length;
      if (count && count !== framed && v.autoFrame) v.setView('iso', true);
      framed = count;
    });
    $effect(() => v.set({ hidden: new Set(view.hidden), explode: view.explode, tool, holes, section: view.cut ? { axis: view.cut, at: view.at } : null, selected: studio.selection, warned: studio.warnings }));
    return () => v.dispose();
  }

  // Not while the rack is still opening.
  const empty = $derived(studio.doc?.project.rows.every((r) => !r.devices.length) ?? false);
  const designError = $derived(!studio.status.busy && studio.status.error);
  const error = $derived(studio.saveError || studio.notice || designError);
  // Floating bars over the 3D view.
  const overlay = 'flex flex-wrap items-center gap-1 rounded-lg border border-line bg-surface/90 p-1 backdrop-blur';
  const progress = 'inline-flex items-center gap-1.5 rounded-full border border-line bg-surface/90 px-3 py-1.5 text-xs text-muted';
  const toggle = (layer: Layer) => (view.hidden = view.hidden.includes(layer) ? view.hidden.filter((l) => l !== layer) : [...view.hidden, layer]);
</script>

<!-- Escape puts the tool away. -->
<svelte:window onkeydown={(e) => e.key === 'Escape' && (tool = null)} />

<main class="relative overflow-hidden bg-radial-[circle_at_50%_40%] from-accent/6 to-transparent to-60% max-xl:col-span-2 max-xl:row-start-2">
  <div class={['absolute inset-0 transition-opacity', tool && 'cursor-crosshair', studio.status.busy && 'opacity-60 delay-300']}
    role="img" aria-label="3D view of the rack" aria-busy={studio.status.busy} {@attach attach}></div>

  {#if empty && !tool && !error}
    <div class="pointer-events-none absolute inset-3 grid place-items-center text-center max-sm:pt-12">
      <div class="max-w-sm rounded-lg border border-line bg-surface/90 px-4 py-2 backdrop-blur">
        <h2 class="font-semibold">Your rack is empty</h2>
        <p class="text-muted sm:hidden">Add a device in Layout.</p>
        <p class="mt-1 text-muted max-sm:hidden">Add a device to a panel or mount it on its own ears. Import a GLB or STL file, or enter the dimensions of a box. Everything runs in your browser.</p>
      </div>
    </div>
  {/if}

  <!-- The bars wrap, rather than overlap, when the view gets narrow. -->
  <div class="pointer-events-none absolute inset-x-3 top-3 flex flex-wrap items-start justify-between gap-2 *:pointer-events-auto">
    <div class={overlay}>
      <button class="btn btn-quiet" onclick={() => viewer?.setView()} title="Fit the selection or rack, keeping this angle">Fit</button>
      {#each Object.entries(VIEWS) as [view, label] (view)}
        <button class="btn btn-quiet" onclick={() => viewer?.setView(view as ViewName)}>{label}</button>
      {/each}
    </div>
    <div class="flex flex-col items-end gap-2">
      <div class={overlay}>
        {#snippet layers()}
          {#each Object.entries(LAYERS) as [layer, label] (layer)}
            {#if layer !== 'ears' || studio.design?.meshes.some(isBracket)}
              <button class="btn btn-quiet" aria-pressed={!view.hidden.includes(layer as Layer)} onclick={() => toggle(layer as Layer)}>{label}</button>
            {/if}
          {/each}
        {/snippet}
        <div class="hidden sm:contents">{@render layers()}</div>
        <button class="btn btn-quiet sm:hidden" popovertarget="layers">Show</button>
        <div id="layers" popover class="open:grid [position-area:bottom_span-right]">{@render layers()}</div>
        <span class="mx-1 h-5 w-px bg-line"></span>
        {#each TOOLS as { tool: t, Icon, label, hint } (t)}
          <button class="btn btn-quiet" aria-pressed={tool === t} onclick={() => (tool = tool === t ? null : t)} title={hint}><Icon size={16} /> {label}</button>
        {/each}
      </div>
      {#if tool === 'hole'}
        <div class={[overlay, 'px-3 py-2 text-muted']} role="status">
          {view.hidden.includes('faceplate') ? 'Show the faceplates to put a hole through one.' : 'Click a faceplate where the hole goes: it’s for the nearest device. Drag a hole to move it.'}
        </div>
      {:else if tool === 'front'}
        <div class={[overlay, 'px-3 py-2 text-muted']} role="status">
          {view.hidden.includes('device') ? 'Show the devices to pick a side of one.' : 'Click the side of a device that goes against its faceplate.'}
        </div>
      {:else if tool === 'measure'}
        <div class={[overlay, 'px-3 py-2 text-muted']} role="status" aria-label="Measurement">
          {#if measured.picked === 0}
            Click a point, an edge or a face. Hold Shift for any spot on a surface.
          {:else if measured.picked === 1}
            Click a second one to measure to.
          {:else}
            <span class="text-ink">{[measured.mm !== null && `${measured.mm.toFixed(2)} mm`, measured.degrees !== null && `${measured.degrees.toFixed(1)}°`].filter(Boolean).join(' · ')}</span>
            {#if measured.mm === null}· no distance unless they're parallel{/if}
            {#if studio.measured}· set its true length under Calibrate{/if}
          {/if}
        </div>
      {/if}
    </div>
  </div>

  <div class="pointer-events-none absolute inset-x-3 bottom-3 flex max-h-3/5 flex-col gap-2">
    <!-- A progress message can cover a point the user is picking. Let clicks through to the rack. -->
    <div class="flex flex-wrap items-center justify-center gap-1.5" role="status" data-designs={studio.designs}>
      {#if error}
        <div class={[overlay, 'pointer-events-auto max-h-32 max-w-2xl overflow-y-auto px-2 text-danger *:flex *:w-full *:items-center *:gap-1']}>
          {#if studio.saveError}
            <div>
              <span class="grow" role="alert" title={studio.saveError}>Not saved in this browser</span>
              {#if !studio.temporary}<button class="btn btn-quiet" onclick={() => studio.save()}>Retry save</button>{/if}
            </div>
          {/if}
          {#if studio.notice}
            <div>
              <span class="grow wrap-anywhere">{studio.notice.text}</span>
              {#if studio.notice.retry}<button class="btn btn-quiet" onclick={studio.notice.retry}>Try again</button>{/if}
              <button class="btn btn-quiet" aria-label="Dismiss" title="Dismiss" onclick={() => (studio.notice = null)}><X size={16} /></button>
            </div>
          {/if}
          {#if designError}
            <div>
              <span class="grow wrap-anywhere">{designError}</span>
              <button class="btn btn-quiet" onclick={() => studio.doc ? studio.generate() : studio.start()}>Try again</button>
              {#if !studio.doc && studio.defaults}<button class="btn btn-quiet" onclick={() => studio.open(null)}>New rack</button>{/if}
            </div>
          {/if}
        </div>
      {:else if studio.doc}
        {#key studio.saves}
          <span class={[progress, 'animate-settle max-xl:hidden']} title="Your rack and its models stay in this browser, saved as you go. Nothing is uploaded.">Saved in this browser</span>
        {/key}
      {/if}
      {#if studio.downloading}<span class={progress}><LoaderCircle size={14} class="animate-spin" /> Downloading {studio.downloading === 1 ? 'a model' : `${studio.downloading} models`}…</span>{/if}
      {#if studio.exporting}<span class={progress}><LoaderCircle size={14} class="animate-spin" /> Exporting…</span>{/if}
      {#if studio.status.busy}
        <span class={[progress, 'transition-opacity delay-300 starting:opacity-0']}><LoaderCircle size={14} class="animate-spin" /> Designing…</span>
      {:else if studio.status.ms !== undefined}
        {#key studio.designs}<span class={[progress, 'animate-settle']}>Designed in {(studio.status.ms / 1000).toFixed(1)} s</span>{/key}
        {#if studio.finishing}<span class={progress}><LoaderCircle size={14} class="animate-spin" /> Finishing {studio.finishing}</span>{/if}
      {/if}
    </div>
    {#if warnings.length}
      <ul class={[overlay, 'pointer-events-auto max-h-40 max-w-2xl flex-col flex-nowrap items-stretch self-start overflow-y-auto']} aria-label="Problems">
        {#each warnings as w (w.key)}
          {const at = $derived(w.row === null ? null : {
            row: w.row, device: w.device, hole: w.issue.kind === 'cableHole' ? w.issue.hole : undefined,
          })}
          <!-- Text to read and copy; selecting what it's about is a button of its own. -->
          <li class="flex items-start">
            <p class="flex grow gap-1.5 px-2 py-1.5">
              <TriangleAlert size={16} class="mt-0.5 shrink-0 text-warn" />
              <span>{w.text}</span>
            </p>
            {#if w.issue.kind === 'unfinished'}<button class="btn btn-quiet shrink-0" onclick={() => studio.generate()}>Try again</button>{/if}
            <button class="btn btn-quiet shrink-0" aria-label="Select it" title="Select it" onclick={() => (studio.selection = at)}><LocateFixed size={16} /></button>
            <button class="btn btn-quiet shrink-0" aria-label="Dismiss" title="Dismiss" onclick={() => (dismissed = [...dismissed, w.key])}><X size={16} /></button>
          </li>
        {/each}
      </ul>
    {/if}
    <div class={[overlay, 'pointer-events-auto justify-center gap-3 self-center pr-3']}>
      <select class="input" bind:value={view.cut} aria-label="Section">
        <option value="">No section</option>
        {#each Object.entries(CUTS) as [axis, label] (axis)}<option value={axis}>{label}</option>{/each}
      </select>
      <input class={['accent-accent max-sm:w-20', !view.cut && 'max-sm:hidden']} type="range" min="0" max="1" step="0.001" bind:value={view.at} disabled={!view.cut} aria-label="Section position" />
      <label class="flex items-center gap-2 text-muted" title="Pull rack ears sideways, faceplates forward and cages back, then open each panel’s joints">Explode <input class="accent-accent max-sm:w-20" type="range" min="0" max="1" step="0.01" bind:value={view.explode} /></label>
    </div>
  </div>
</main>
