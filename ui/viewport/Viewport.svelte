<script module lang="ts">
  import { Viewer, type Layer, type Section, type Tool, type ViewName } from './viewer.ts';

  /** What the view shows of the rack. Out in the open, so a feedback note can keep it, in development, and put it back. */
  export const view = $state({ hidden: [] as Layer[], explode: 0, cut: '' as '' | Section['axis'], at: 0.5 });
</script>

<script lang="ts">
  import { Circle, LoaderCircle, LocateFixed, Ruler, SquareMousePointer, TriangleAlert, X } from '@lucide/svelte';
  import type { Measurement } from './measure.ts';
  import { isBracket } from '../engine/engine.ts';
  import { describe, rowNumber, studio } from '../studio.svelte.ts';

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
  const warnings = $derived(studio.warnings.map((w) => ({ ...w, key: JSON.stringify(w) })).filter((w) => !dismissed.includes(w.key)));
  // We frame the rack when its parts and devices change in number, not when a setting reshapes them.
  let framed = 0;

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

  // In the rack frame, from where each device's own frame is. Where they are is the project's as it is, so a hole
  // moved stays put while the next design runs. Across, the core keeps all of one between the rails, so we show it
  // where it's cut, and a drag stops there.
  const rails = $derived((studio.design?.panel.railOpening ?? Infinity) / 2);
  const holes = $derived.by(() => {
    return rows.flatMap((report, row) =>
      report.devices.flatMap((placed, device) =>
        placed && !studio.made?.rows[row]?.racked
          ? (studio.doc?.project.holes ?? [])
              .filter((h) => h.model === studio.designed(row, device))
              .map((h, hole) => {
                const span = [h.diameter / 2 - rails, rails - h.diameter / 2];
                const x = Math.min(Math.max(placed.origin[0] + h.x, span[0]), span[1]);
                return { ...h, row, device, hole, origin: placed.origin, x, y: placed.origin[1] + h.y, span };
              })
          : [],
      ),
    );
  });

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
    // Last, so the view takes in both the devices and their parts.
    $effect(() => {
      const count = (studio.design?.meshes.length ?? 0) + instances.length;
      if (count !== framed) {
        v.setView('iso');
        framed = count;
      }
    });
    $effect(() => v.set({ hidden: new Set(view.hidden), explode: view.explode, tool, holes, section: view.cut ? { axis: view.cut, at: view.at } : null, selected: studio.selection, warned: studio.warnings }));
    return () => v.dispose();
  }

  // Not while the rack is still opening.
  const empty = $derived(studio.doc?.project.rows.every((r) => !r.devices.length) ?? false);
  // Floating bars over the 3D view.
  const overlay = 'flex flex-wrap items-center gap-1 rounded-lg border border-line bg-surface/90 p-1 backdrop-blur';
  const toggle = (layer: Layer) => (view.hidden = view.hidden.includes(layer) ? view.hidden.filter((l) => l !== layer) : [...view.hidden, layer]);
</script>

<!-- Escape puts the tool away. -->
<svelte:window onkeydown={(e) => e.key === 'Escape' && (tool = null)} />

<main class="relative overflow-hidden bg-radial-[circle_at_50%_40%] from-accent/6 to-transparent to-60% max-xl:col-span-2 max-xl:row-start-2" aria-busy={studio.status.busy}>
  <!-- While a design takes long enough to notice, the view dims under a note of it, which the header's status says out loud. -->
  <div class={['absolute inset-0 transition-opacity', tool && 'cursor-crosshair', studio.status.busy && 'opacity-60 delay-300']} role="img" aria-label="3D view of the rack" {@attach attach}></div>
  {#if studio.status.busy && !empty}
    <div class="pointer-events-none absolute inset-0 grid place-content-center transition-opacity delay-300 starting:opacity-0" aria-hidden="true">
      <span class={[overlay, 'gap-2 px-3 py-2 text-muted']}><LoaderCircle size={16} class="animate-spin" /> Designing…</span>
    </div>
  {/if}

  {#if empty}
    <div class="pointer-events-none absolute inset-0 grid place-content-center text-center">
      <h2 class="text-base font-semibold">Your rack is empty</h2>
      <p class="mt-1 text-muted">Add a device to a panel, or one on its own rack ears to the rack: import its 3D model (GLB or STL),<br />or describe it as a box. Everything runs in your browser.</p>
    </div>
  {/if}

  <!-- The bars wrap, rather than overlap, when the view gets narrow. -->
  <div class="pointer-events-none absolute inset-x-3 top-3 flex flex-wrap items-start justify-between gap-2 *:pointer-events-auto">
    <div class={overlay}>
      {#each Object.entries(VIEWS) as [view, label] (view)}
        <button class="btn btn-quiet" onclick={() => viewer?.setView(view as ViewName)}>{label}</button>
      {/each}
    </div>
    <div class="flex flex-col items-end gap-2">
      <div class={overlay}>
        {#each Object.entries(LAYERS) as [layer, label] (layer)}
          {#if layer !== 'ears' || studio.design?.meshes.some(isBracket)}
            <button class="btn btn-quiet" aria-pressed={!view.hidden.includes(layer as Layer)} onclick={() => toggle(layer as Layer)}>{label}</button>
          {/if}
        {/each}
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
        <div class={[overlay, 'px-3 py-2 text-muted']} role="status">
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

  <div class="pointer-events-none absolute inset-x-3 bottom-3 flex flex-col gap-2 *:pointer-events-auto">
    {#if warnings.length}
      <ul class={[overlay, 'max-w-2xl flex-col items-stretch self-start']} aria-label="Problems">
        {#each warnings as w (w.key)}
          {@const at = w.row === null ? null : { row: w.row, device: w.device }}
          {@const panel = at && !studio.doc?.project.rows[at.row]?.racked && `Panel ${rowNumber(at.row)}`}
          {@const name = at && at.device !== null && (studio.doc?.models[studio.designed(at.row, at.device) ?? '']?.name ?? 'device')}
          <!-- Text to read and copy; selecting what it's about is a button of its own. -->
          <li class="flex items-start">
            <p class="flex grow gap-1.5 px-2 py-1.5">
              <TriangleAlert size={16} class="mt-0.5 shrink-0 text-warn" />
              <span>{at ? [panel, name].filter(Boolean).join(', ') : 'Rack'}: {describe(w.issue)}</span>
            </p>
            {#if w.issue.kind === 'unfinished'}<button class="btn btn-quiet shrink-0" onclick={() => studio.generate()}>Try again</button>{/if}
            <button class="btn btn-quiet shrink-0" aria-label="Select it" title="Select it" onclick={() => (studio.selection = at)}><LocateFixed size={16} /></button>
            <button class="btn btn-quiet shrink-0" aria-label="Dismiss" title="Dismiss" onclick={() => (dismissed = [...dismissed, w.key])}><X size={16} /></button>
          </li>
        {/each}
      </ul>
    {/if}
    <div class={[overlay, 'flex-wrap justify-center gap-3 self-center pr-3']}>
      <select class="input" bind:value={view.cut} aria-label="Section">
        <option value="">No section</option>
        {#each Object.entries(CUTS) as [axis, label] (axis)}<option value={axis}>{label}</option>{/each}
      </select>
      <input class="accent-accent" type="range" min="0" max="1" step="0.001" bind:value={view.at} disabled={!view.cut} aria-label="Section position" />
      <label class="flex items-center gap-2 text-muted" title="Pull rack ears sideways, faceplates forward and cages back, then open each panel’s joints">Explode <input class="accent-accent" type="range" min="0" max="1" step="0.01" bind:value={view.explode} /></label>
    </div>
  </div>
</main>
