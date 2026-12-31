<script lang="ts">
  import { ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Circle, FlipVertical2, Link, RotateCcw, RotateCw, Ruler, SquareMousePointer, Trash2, Unlink } from '@lucide/svelte';
  import { describe, partName, pieceName, rackEars, rowNumber, sameEars, studio } from './studio.svelte.ts';
  import type { Align, Front, Hole, Mark, RackEars, RackWidth, Side } from './wasm/snugrack.js';

  const FRONTS: Record<Front, string> = { flush: 'Flush', lip: 'Behind a lip', blank: 'Behind a blank faceplate' };
  const SIDES: Record<Side, string> = { ear: 'Rack ear', boltedEar: 'Rack ear, clipped on', joiner: 'Joiner', plain: 'Plain' };
  // Each pictured by the CSS that places its devices the same way.
  const ALIGNS: Record<Align, [string, string, string]> = {
    left: ['Left', 'Packed against the left end', 'justify-start'],
    center: ['Center', 'Packed in the middle', 'justify-center'],
    right: ['Right', 'Packed against the right end', 'justify-end'],
    spread: ['Spread', 'The same room in every gap, the ends included: the most room to work in at each joint', 'justify-evenly'],
  };
  const RACKS = { inch19: '19″ (EIA-310)', inch10: '10″', fit: 'Fit the devices', custom: 'Custom' };

  let trueLength = $state(0);
  let unlinked = $state.raw<Hole | null>(null);
  let editingX = $state.raw<{ hole: Hole; x: number } | null>(null);
  let query = $state('');
  const prefix = $derived(query.toUpperCase().replace(/\s/g, ''));
  const codes = $derived(studio.design?.rows.flatMap(({ devices }, row) =>
    devices.flatMap((d, device) => d?.mark ? [{ row, device, mark: d.mark }] : [])) ?? []);
  const matches = $derived(codes.filter(({ mark: { code, panel } }) =>
    code.startsWith(prefix) || (panel && (panel.code + code).startsWith(prefix))));

  function resize(id: string, value: number, axis?: number) {
    if (!(value > 0) || !Number.isFinite(value)) return;
    const model = studio.doc!.models[id];
    if (axis === undefined) model.scale = value;
    else model.box![axis] = value;
    return studio.reshape(id);
  }

  function numberKey(e: KeyboardEvent & { currentTarget: HTMLInputElement }, original: unknown) {
    if (e.key === 'Escape') e.currentTarget.value = String(original ?? '');
    if (e.key === 'Enter' || e.key === 'Escape') e.currentTarget.blur();
  }

  function setRack(kind: RackWidth['kind']) {
    const { project } = studio.doc!;
    const { railOpening, overallWidth } = studio.design!.panel;
    // Switching the edge we measure from keeps the same rack, including any coverage override.
    const custom = kind === 'custom' || kind === 'outside';
    if (!custom || (project.rack.kind !== 'custom' && project.rack.kind !== 'outside')) {
      project.rails.full = custom || kind === 'fit';
    }
    // Fit includes 0.01 mm of spare room. Keep three decimals when carrying measurements over from a mesh.
    project.rack = kind === 'custom' ? { kind, railOpening: +railOpening.toFixed(3) }
      : kind === 'outside' ? { kind, width: +overallWidth.toFixed(3) } : { kind };
  }

  /** A Build or Fit setting's default, where it differs from it, for its field to say so; otherwise undefined. */
  function changed(obj: Record<string, any>, key: string): number | boolean | number[] | undefined {
    const { fit, build } = studio.doc!.project;
    const defaults: Record<string, any> | undefined = obj === fit ? studio.defaults?.fit : obj === build ? studio.defaults?.build : undefined;
    // As text, so that the printer bed's three numbers compare too.
    return JSON.stringify(defaults?.[key]) === JSON.stringify(obj[key]) ? undefined : defaults?.[key];
  }

  // One part of what's selected, under its heading.
  const section = 'border-b border-line py-3 first:pt-0 last:border-0';
  const heading = 'mb-1 font-semibold';
  const summary = 'cursor-pointer py-2 font-semibold';
  // A labeled line: label left, value or control right, units lined up after it, and room at the end for the button
  // that puts a setting back.
  const field = 'flex min-h-9 items-center justify-between gap-2 pr-7 max-sm:flex-wrap max-sm:gap-y-1 max-sm:py-1 max-sm:*:max-w-full';
  const unit = 'inline-block w-6 text-muted';
  const number = 'input w-24 text-right';
  // A checkbox that looks like UniFi's switches.
  const knob =
    'relative h-4.5 w-8 cursor-pointer appearance-none rounded-full bg-line transition-colors after:absolute after:top-0.5 after:left-0.5 after:size-3.5 after:rounded-full after:bg-white after:transition-transform checked:bg-accent checked:after:translate-x-3.5';
</script>

<!-- A section's heading, with a button that puts its settings back, which is off while there's nothing to put back. -->
{#snippet titled(title: string, reset: () => void, done: boolean, label = 'Reset')}
  <div class="mb-1 flex items-center justify-between gap-2">
    <h2 class="font-semibold">{title}</h2>
    <button class="btn btn-quiet" disabled={done} onclick={reset}><RotateCcw size={16} /> {label}</button>
  </div>
{/snippet}

<!-- Where a setting differs from its default, a button beside its field that puts it back, which says what that is.
     Outside the field's label, which is for its input only; and it hands focus back to that, as it goes. -->
{#snippet back(label: string, obj: Record<string, any>, key: string, said: (value: any) => string)}
  {const value = $derived(changed(obj, key))}
  <span class="absolute top-1/2 right-0 inline-flex -translate-y-1/2">
    {#if value !== undefined}
      <button
        class="btn btn-quiet px-1"
        title="Default: {said(value)}"
        aria-label="Put {label} back to {said(value)}"
        onclick={(e) => {
          const input = e.currentTarget.closest('div')?.querySelector<HTMLElement>('input, select');
          obj[key] = $state.snapshot(value);
          input?.focus();
        }}
      >
        <RotateCcw size={14} />
      </button>
    {/if}
  </span>
{/snippet}

<!-- Model dimensions commit together with rebuilding the model. Ordinary settings preview while typing. -->
{#snippet num(
  label: string,
  obj: Record<string, any>,
  key: string,
  step: number,
  { hint, suffix = 'mm', commit, min = 0, paired }: {
    hint?: string; suffix?: string; commit?: (v: number) => void | Promise<void>; min?: number | null; paired?: boolean;
  } = {},
)}
  <div class="relative">
    <label class={paired ? 'grid grid-cols-1 gap-1' : field} title={hint}>
      {label}
      <span class={{ relative: paired }}>
        <input
          class={paired ? 'input w-full pr-9 tabular-nums' : number}
          type="number"
          {step}
          {min}
          value={obj[key]}
          onkeydown={(e) => numberKey(e, obj[key])}
          oninput={({ currentTarget: input }) => {
            if (!commit && input.valueAsNumber >= (min ?? -Infinity)) obj[key] = input.valueAsNumber;
          }}
          onblur={async ({ currentTarget: input }) => {
            const { value, valueAsNumber: next } = input;
            if (commit && Number.isFinite(next) && next !== obj[key]) await commit(next);
            if (input.value === value) input.value = String(obj[key]);
          }}
        />
        <span class={paired ? 'pointer-events-none absolute inset-y-0 right-2 flex items-center text-xs text-muted' : unit}>{suffix}</span>
      </span>
    </label>
    {@render back(label, obj, key, (v) => `${v} ${suffix}`)}
  </div>
{/snippet}

<!-- A device's own number, or empty for the project's, which shows in its place. -->
{#snippet mine(id: string, label: string, key: 'air' | 'wall' | 'cage', project: number, step: number)}
  {const value = $derived(studio.doc!.project.overrides.find((o) => o.model === id)?.[key])}
  <label class={field} title="Empty it to use the project’s again">
    {label}
    <span>
      <input
        class={number}
        type="number"
        {step}
        min="0"
        placeholder={String(project)}
        value={value ?? ''}
        onkeydown={(e) => numberKey(e, value)}
        onblur={(e) => e.currentTarget.value = String(value ?? '')}
        oninput={({ currentTarget: input }) => {
          if (input.validity.badInput || input.validity.rangeUnderflow) return;
          studio.setOwn(id, key, input.value === '' ? null : input.valueAsNumber);
        }}
      />
      <span class={unit}>mm</span>
    </span>
  </label>
{/snippet}

{#snippet toggle(label: string, obj: Record<string, any>, key: string, hint?: string, onchange?: () => void)}
  <div class="relative">
    <label class={field} title={hint}>
      {label}
      <input class={knob} type="checkbox" bind:checked={obj[key]} {onchange} />
    </label>
    {@render back(label, obj, key, (v) => (v ? 'Yes' : 'No'))}
  </div>
{/snippet}

{#snippet fact(label: string, value: string, suffix = '', hint?: string)}
  <p class={field} title={hint}>{label} <span>{value} {#if suffix}<span class={unit}>{suffix}</span>{/if}</span></p>
{/snippet}

<!-- What to do with what's selected; a panel, or a device on its own rack ears, at `r` moves too. -->
{#snippet actions(remove: string, r?: number, d?: number)}
  <div class="mt-3 flex flex-wrap gap-2">
    {#if r !== undefined && d !== undefined}
      <button class="btn" disabled={d === 0} onclick={() => studio.move({ row: r, device: d }, { row: r, device: d - 1 })}><ArrowLeft size={16} /> Move left</button>
      <button class="btn" disabled={d === studio.doc!.project.rows[r].devices.length - 1} onclick={() => studio.move({ row: r, device: d }, { row: r, device: d + 2 })}
        ><ArrowRight size={16} /> Move right</button
      >
    {:else if r !== undefined}
      <button class="btn" disabled={r === 0} onclick={() => studio.moveRow(r, r - 1)}><ArrowUp size={16} /> Move up</button>
      <button class="btn" disabled={r === studio.doc!.project.rows.length - 1} onclick={() => studio.moveRow(r, r + 2)}><ArrowDown size={16} /> Move down</button>
    {/if}
    <button class="btn" onclick={() => studio.remove(studio.selection!)}><Trash2 size={16} /> {remove}</button>
  </div>
{/snippet}

{#snippet pairing(row: number, device: number, mark: Mark, note = '')}
  {const piece = $derived(pieceName(mark.panel))}
  <button
    class="flex w-full items-center gap-3 rounded-lg p-2 text-left hover:bg-raised"
    disabled={!studio.current}
    onclick={() => { query = ''; studio.selection = { row, device }; }}
  >
    <span class="shrink-0 font-mono font-semibold">
      {#if mark.panel}<span class="mr-2 text-accent">{mark.panel.code}</span>{/if}{mark.code}
    </span>
    <span class="min-w-0 break-words">
      {partName({ row, device, kind: 'cage' })}
      <span class="block text-muted">
        {#if piece}{piece} · {/if}{studio.design!.rows[row].devices[device]!.size[2].toFixed(1)} mm deep
      </span>
      {#if note}<span class="block text-muted">{note}</span>{/if}
    </span>
  </button>
{/snippet}

<!-- Whatever is selected: a hole, a device, a panel, or the rack. -->
<aside class="overflow-y-auto border-line bg-surface p-4 max-sm:col-span-full sm:max-xl:row-start-3 max-xl:border-t xl:border-l" aria-label="Properties">
  {#if studio.doc}
    {const { project } = $derived(studio.doc)}
    {const s = $derived(studio.selection)}
    {const row = $derived(s && project.rows[s.row])}
    {const used = $derived(s && studio.design?.rows[s.row])}
    {const d = $derived(s?.device)}
    {const report = $derived(d == null ? undefined : used?.devices[d])}
    {const hole = $derived(s?.hole === undefined || d == null ? undefined
      : studio.holes({ row: s.row, device: d })[s.hole])}
    {const id = $derived(d == null ? undefined : row?.devices[d])}
    {const model = $derived(id ? studio.doc.models[id] : undefined)}
    {const blank = $derived(id ? project.blanks.find((b) => b.model === id) : undefined)}
    {const copies = $derived(id ? project.rows.flatMap((r) => r.devices).filter((other) => other === id).length : 0)}
    {const shared = $derived(copies > 1 ? (copies === 2 ? 'both copies' : `all ${copies} copies`) : '')}
    {#if shared && !hole}
      <p class="mb-2 text-muted">Model settings and cable holes apply to {shared}.</p>
    {/if}
    {#if s && d != null && hole}
      {const cut = $derived(report?.holes[s.hole!])}
      {const x = $derived(report && cut && cut.span.includes(cut.x) ? +(cut.x - report.origin[0]).toFixed(3) : hole.x)}
      {const linked = $derived(hole.width === hole.height && unlinked !== hole)}
      <section class="grid grid-cols-1 gap-3 border-b border-line pb-3">
        <div class="flex items-center justify-between gap-2">
          <h2 class="font-semibold">Hole {s.hole! + 1}</h2>
          <span class="text-muted">{hole.width === hole.height ? 'Round' : hole.width > hole.height ? 'Horizontal slot' : 'Vertical slot'}</span>
        </div>
        <div class="relative grid grid-cols-2 gap-12">
          {#each (['width', 'height'] as const) as key}
            {@render num(key === 'width' ? 'Width' : 'Height', hole, key, 0.5, {
              paired: true, min: 1, hint: 'Overall size including the round ends',
              commit: (value) => {
                if (value < 1) return;
                if (linked) hole.width = hole.height = value;
                else hole[key] = value;
                unlinked = null;
              },
            })}
          {/each}
          <button
            class="btn absolute bottom-0 left-1/2 w-8 -translate-x-1/2 justify-center px-0 text-muted aria-pressed:border-accent/30 aria-pressed:bg-accent/10 aria-pressed:text-accent"
            aria-label="Keep hole round"
            aria-pressed={linked}
            title={linked ? 'Unlink width and height to make a slot' : `Make a round hole using the width (${hole.width} mm)`}
            onclick={() => {
              unlinked = linked ? hole : null;
              if (!unlinked) hole.height = hole.width;
            }}
          >
            {#if linked}<Link size={16} />{:else}<Unlink size={16} />{/if}
          </button>
        </div>
        <details>
          <summary class={summary}>Position</summary>
          <div class="grid grid-cols-2 gap-3">
            <!-- A pending resize can move the cut while we type. Compare X with where we started. -->
            <div onfocusin={() => editingX = { hole, x }} onfocusout={() => editingX = null}>
              {@render num('X position', editingX?.hole === hole ? editingX : { x }, 'x', 0.5, {
                paired: true, min: null, hint: 'Right from the device center. Negative moves left.', commit: (v) => { hole.x = v; },
              })}
            </div>
            {@render num('Y position', hole, 'y', 0.5, {
              paired: true, min: null, hint: 'Up from the bottom of the device.', commit: (v) => { hole.y = v; },
            })}
          </div>
        </details>
        <p class="wrap-anywhere text-muted">Moves with {shared ? `${shared} of ` : ''}{model?.name ?? 'the device'}. Drag to reposition.</p>
      </section>
      {@render actions('Remove hole')}
    {:else if s && row && d != null && id}
      <section class={section}>
        <h2 class={heading}>{row.racked ? 'Rack device' : `Device in panel ${rowNumber(s.row)}`}</h2>
        {#if !model}
          <p class="text-muted">Its model is gone. Remove it and import the model again.</p>
        {:else}
          <label class={field}>Name <input class="input" bind:value={model.name} /></label>
          <p class="text-muted">Use <SquareMousePointer size={14} class="inline" /> Set front in the view to click the side of the device that goes against its faceplate{model.box ? ', which swaps its sizes to match' : ''}.</p>
          {#if model.box}
            {#each ['Width', 'Height', 'Depth'] as label, k (label)}
              {@render num(label, model.box, String(k), 0.5, { commit: (v) => resize(id, v, k) })}
            {/each}
          {:else}
            <div class={field}>
              Turn
              <span class="flex gap-1">
                <button class="btn btn-quiet" aria-label="Turn a quarter" title="Turn a quarter, clockwise as it shows from the front" onclick={() => studio.roll(id, 1)}><RotateCw size={16} /></button>
                <button class="btn btn-quiet" aria-label="Flip upside down" title="Flip upside down" onclick={() => studio.roll(id, 2)}><FlipVertical2 size={16} /></button>
              </span>
            </div>
            {@render num('Scale', model, 'scale', 0.001, {
              hint: 'For a model that comes in the wrong size', suffix: '×', commit: (v) => resize(id, v),
            })}
            {const measured = $derived(studio.measured?.row === s.row && studio.measured.device === d
              ? studio.measured.mm : null)}
            {#if measured === null}
              <p class="text-muted">Or use <Ruler size={14} class="inline" /> Measure in the view on a feature of known length, like the width of a port, to set it.</p>
            {:else}
              {@render fact('Measured', measured.toFixed(1), 'mm')}
              <form
                class={field}
                onsubmit={(e) => {
                  e.preventDefault();
                  resize(id, model.scale * trueLength / measured);
                  studio.measured = null;
                }}
              >
                It is really
                <span><input class={number} type="number" min="0.1" step="0.1" required bind:value={trueLength} /> <span class={unit}>mm</span></span>
              </form>
              <p class="text-muted">Press Enter to rescale the model.</p>
            {/if}
          {/if}
        {/if}
      </section>

      <section class={section}>
        <h2 class={heading}>Mount</h2>
        <!-- What dragging it in the layout does, for the keyboard too. -->
        <label class={field}>
          Place
          <select
            class="input"
            value={row.racked ? 'rack' : String(s.row)}
            onchange={(e) => {
              const to = e.currentTarget.value;
              const from = { row: s.row, device: d };
              if (to === 'rack') studio.rack(from, s.row + 1);
              else studio.move(from, { row: Number(to), device: project.rows[Number(to)].devices.length });
            }}
          >
            {#each project.rows as other, r (r)}
              {#if !other.racked}<option value={String(r)}>In panel {rowNumber(r)}</option>{/if}
            {/each}
            <option value="rack">On rack ears</option>
          </select>
        </label>
        {#if row.racked}
          {@render fact('Height', String(used?.units ?? '—'), used?.units ? 'U' : '')}
        {/if}
        {#if report}
          {@render fact('Size', report.size.map((v) => v.toFixed(1)).join(' × '), 'mm')}
          {#if !row.racked && !blank}
            {@render fact('Held by', report.retention.map((v) => v.toFixed(1)).join(' / '), 'mm', "How far the faceplate overlaps the device's outline, sideways and vertically")}
          {/if}
          {#if !row.racked}
            {@render fact('Latch', report.latch == null ? '—' : report.latch.toFixed(2), report.latch == null ? '' : 'mm', 'How far the latch’s nubs reach into the cage’s tongues: right through them, the walls’ thickness, where the panel leaves room, and less where it doesn’t')}
            {@render fact('Front', FRONTS[report.front])}
            {const mark = $derived(report.mark)}
            {#if mark}
              {const panel = $derived(mark.panel)}
              {const piece = $derived(pieceName(panel))}
              <div class="my-2 flex items-center gap-3" title="Look near the back on either side of the cage and under the collar. Check the device and depth even when the codes match.">
                <div class="flex h-14 shrink-0 items-center gap-3 rounded-lg bg-raised px-3 font-mono text-xl leading-none font-bold tracking-widest">
                  {#if panel}
                    <span role="img" aria-label="Panel code {panel.code}" class="grid justify-items-center text-accent" title={`Faceplate ${panel.id}`}>
                      <span>{panel.code[0]}</span><span>{panel.code[1]}</span>
                      {#if piece}
                        <span class="flex h-1 w-6 items-end justify-center gap-px">
                          {#each Array(panel.pieces) as _, i}
                            <span class={i + 1 === panel.piece ? 'h-1 w-2 bg-current' : 'h-0.5 w-1 bg-current'}></span>
                          {/each}
                        </span>
                      {/if}
                    </span>
                  {/if}
                  <span role="img" aria-label="Pairing code {mark.code}" class="grid">
                    <span>{mark.code.slice(0, 2)}</span><span>{mark.code.slice(2)}</span>
                  </span>
                </div>
                <div title={`Joint ${mark.joint}\nSettings and models ${studio.design!.settings}\nSource ${studio.design!.source}`}>
                  <p class="font-semibold">{piece || (panel ? 'Panel and cage' : 'Pairing code')}</p>
                  <p class="text-muted">
                    {#if panel}
                      {piece ? 'Count from the left as you face the rack.' : 'Group faceplates by the left column.'}
                      Match the square to the cage.
                    {:else}
                      Match all four and check depth.
                    {/if}
                  </p>
                </div>
              </div>
              {#if mark.similar.length}
                <details>
                  <summary class={summary}>Compare joints ({mark.similar.length})</summary>
                  <p class="text-muted">Largest difference sampled along the joint, up to 1 mm. A close match can still bind.</p>
                  {#each mark.similar as { row, device, offset }}
                    {const other = $derived(studio.design!.rows[row].devices[device]!.mark!)}
                    {const note = $derived(offset === null ? 'Same code, different joint'
                      : other.joint === mark.joint ? 'Same joint'
                      : `${offset < 0.01 ? '< 0.01' : +offset.toFixed(2)} mm difference`)}
                    {@render pairing(row, device, other, note)}
                  {/each}
                </details>
              {/if}
            {:else}
              <p class="text-muted">No room for a code on both parts.</p>
            {/if}
          {/if}
        {:else}
          <p class="text-muted">—</p>
        {/if}
        {#if !row.racked && id}
          <label class={field} title="For a device with nothing to show, such as a power supply: it sits behind a plain faceplate, in a cage with room for its cables">
            Blank faceplate
            <input class={knob} type="checkbox" checked={!!blank} onchange={(e) => (e.currentTarget.checked = studio.setBlank(id, e.currentTarget.checked))} />
          </label>
          {#if blank}
            <p class="text-muted">Room in the cage for its plugs, the cables bending away and what’s spare of them, round the device as seen from the front; 0 for none. The cage’s back is open: cables leave there, or through the openings in its sides.</p>
            {@render num('Room in front', blank, 'front', 5, { hint: 'The device sits this far behind the faceplate, against two posts on it; with 0, against the faceplate itself' })}
            {@render num('Room behind', blank, 'back', 5, { hint: 'The cage is this much deeper, and the device stands on shoulders in its walls; with 0, on the struts in the cage’s back' })}
            {#each [['Room left', 'left'], ['Room right', 'right']] as const as [label, key] (key)}
              {@render num(label, blank, key, 5, { hint: 'The cage is this much wider here, and lower than the device by steps at its floor and ceiling, which keep the device where it is' })}
            {/each}
          {/if}
        {/if}
      </section>
      {#if row.racked && model}
        {const ears = $derived(project.ears.find((e) => e.model === id))}
        {const defaults = $derived({ ...rackEars(id, model, report?.size), fdm: ears?.fdm ?? false })}
        {const proMax = $derived(defaults.padDepth > 0)}
        <section class={section}>
          <label class={field}>
            <span class="font-semibold">Generate rack ears</span>
            <input
              class={knob}
              type="checkbox"
              checked={ears?.enabled ?? false}
              onchange={(e) => {
                if (ears) ears.enabled = e.currentTarget.checked;
                else project.ears.push({ ...defaults });
              }}
            />
          </label>
          {#if ears?.enabled}
            {const bracket = $derived(used?.bracket)}
            {const rejected = $derived(studio.earError?.ear === ears && studio.earError.project === studio.project
              ? studio.earError : null)}
            {#snippet error(key: keyof RackEars)}
              {#if rejected?.key === key}
                <p class="rounded-lg bg-warn/10 p-2" role="alert">Kept the previous value. {rejected.text}</p>
              {/if}
            {/snippet}
            {#snippet dimension(label: string, key: keyof RackEars, hint?: string)}
              {@render num(label, ears, key, 0.1, {
                hint, min: key === 'offset' ? null : 0, commit: (v) => studio.editEar(ears, key, v),
              })}
              {@render error(key)}
            {/snippet}
            {@render titled(proMax ? 'Pro Max 16' : defaults.rowSpacing ? 'UniFi flat sides' : 'Flat sides',
              () => {
                if (confirm('Reset all rack ear dimensions for this model?')) project.ears[project.ears.indexOf(ears)] = { ...defaults };
              }, sameEars(ears, defaults))}
            {#if bracket}
              <p class="mt-2 font-semibold">Arm {bracket.depth} mm long · {+bracket.thickness.toFixed(3)} mm thick
                {#if ears.fdm}
                  {#if bracket.rib}· {+bracket.rib.toFixed(2)} mm ribs{:else}· No room for ribs{/if}
                {:else}
                  · R{+bracket.radius.toFixed(3)}
                {/if}
              </p>
              {#if bracket.thickness !== ears.thickness || (!ears.fdm && bracket.radius !== ears.radius)}
                <p class="my-1 rounded-lg bg-warn/10 p-2" role="status">
                  {#if bracket.thickness < ears.thickness}
                    Thinner than your preferred {ears.thickness} mm to clear the screws and rail. Check the strength before use.
                  {:else if bracket.thickness > ears.thickness}
                    Thicker to leave material under the countersink.
                  {:else}
                    Smaller inside radius to clear the first hole and rail.
                  {/if}
                </p>
              {/if}
              <p class="text-muted">
                {#if ears.fdm}
                  Print each STL on its L-shaped side as exported. The ZIP also includes STEP.
                {:else}
                  Export parts saves each ear as STEP. {ears.offset === 0 ? 'Machine two copies and flip one.' : 'Machine the left and right ears separately.'}
                {/if}
              </p>
            {:else if studio.current}
              {const warning = $derived(studio.warnings.find((w) => w.row === s.row && w.device === d))}
              {#if warning}
                <p class="rounded-lg bg-warn/10 p-2" role="alert">No ears. {describe(warning.issue)}</p>
              {/if}
            {/if}
            <label class={field}>
              Optimize for FDM
              <input
                type="checkbox"
                class={knob}
                checked={!!ears.fdm}
                onchange={async (e) => {
                  const input = e.currentTarget;
                  await studio.editEar(ears, 'fdm', input.checked);
                  input.checked = !!ears.fdm;
                }}
              />
            </label>
            {@render error('fdm')}
            {#if ears.fdm}
              <p class="mb-2 text-muted">The chamfer and ribs keep at least 0.25 mm clear of each rail. Check screw fit and strength before use.</p>
            {:else}
              <p class="mb-2 text-muted">Check both sides, screw seats, thread depth and rails before machining. Starting dimensions are estimates.</p>
            {/if}
            <label class="{field} max-sm:pr-0">
              Screw seat
              <select
                class="input"
                value={ears.flat ? 'flat' : 'countersunk'}
                onchange={async (e) => {
                  const input = e.currentTarget;
                  await studio.editEar(ears, 'flat', input.value === 'flat');
                  input.value = ears.flat ? 'flat' : 'countersunk';
                }}
              >
                <option value="countersunk" selected={!ears.flat}>90° countersunk</option>
                <option value="flat" selected={ears.flat}>Flat</option>
              </select>
            </label>
            {#snippet screw(flat: boolean)}
              {#if flat}
                {@render dimension('Head height', 'head', 'How far the screw and washer sit above the arm')}
              {:else}
                {@render dimension('Countersink Ø', 'countersink', 'Outer diameter of the 90° seat')}
              {/if}
            {/snippet}
            {#if rejected?.key === 'flat'}
              {@render error('flat')}
              <p class="mt-1 text-muted">To switch seats, try a different {ears.flat ? 'countersink diameter' : 'head height'}.</p>
              {@render screw(!ears.flat)}
            {/if}
            {@render dimension('Bore diameter', 'bore', 'Round clearance hole through the arm and any pad')}
            {@render screw(!!ears.flat)}
            <details>
              <summary class={summary}>Device holes <span class="font-normal text-muted">{ears.pitch} mm apart</span></summary>
              {#if proMax}
                <p class="text-muted">Measure the two outer holes under each front cover. The factory kit uses countersunk M4 screws.</p>
              {/if}
              {@render dimension('From front', 'first', 'From the case front to the center of the first hole')}
              {@render dimension('Spacing', 'pitch', 'Between hole centers, front to back')}
              {#if !proMax || ears.rowSpacing}
                {@render dimension('Row spacing', 'rowSpacing', 'Vertical distance between hole centers. Zero for a single row.')}
              {/if}
              {@render dimension('Above center', 'offset', 'From mid-height on the device. Negative moves the hole pattern down.')}
            </details>
            {#if proMax || ears.padDepth}
              <details>
                <summary class={summary}>Recess pad
                  {#if ears.padLength && ears.padDepth}
                    <span class="font-normal text-muted">{ears.padLength} × {ears.padWidth} × {ears.padDepth} mm</span>
                  {/if}
                </summary>
                {@render dimension('Pad depth', 'padDepth', 'How far each pad enters the recess. Zero for a flat side.')}
                {#if ears.padDepth}
                  {@render dimension('Pad length', 'padLength', 'Front to back, centered on the pair of holes. Zero for two separate pads.')}
                  {@render dimension('Pad width', 'padWidth', 'Top to bottom at the base. FDM chamfers both long edges at 45°.')}
                  {#if ears.padLength}
                    {@render dimension('Pad radius', 'padRadius', 'Corner radius of the raised pad')}
                    {@render fact('Pad start', (ears.first - (ears.padLength - ears.pitch) / 2).toFixed(2), 'mm', 'From the case front to the front edge of the pad')}
                  {:else}
                    <p class="text-muted">Two separate pads, each 2 mm longer than it is wide.</p>
                  {/if}
                {/if}
              </details>
            {/if}
            <details>
              <summary class={summary}>Bracket preferences</summary>
              <p class="text-muted">
                {#if ears.fdm}
                  Ribs grow to fit between the rails and screw heads.
                  {#if ears.flat}We allow a head diameter twice the bore.{/if}
                {:else}
                  We keep your preferred thickness first, then fit the inside radius around the screws and rails.
                {/if}
              </p>
              {@render dimension('Thickness', 'thickness')}
              {#if !ears.fdm}
                {@render dimension('Inside radius', 'radius')}
              {/if}
              {#if report && bracket && studio.design}
                {const panel = $derived(studio.design.panel)}
                {@render fact('Rail spacing', panel.holeSpacing.toFixed(2), 'mm', 'Between bolt centers, left to right')}
                {@render fact('Head room', ((panel.railOpening - report.size[0]) / 2 - bracket.thickness).toFixed(2), 'mm', 'From the arm to the rail, before allowances')}
              {/if}
            </details>
          {:else}
            <p class="text-muted">Use the device’s existing ears, or generate a pair to machine or print.</p>
          {/if}
        </section>
      {:else if !row.racked && id}
        {const own = $derived(project.overrides.find((o) => o.model === id))}
        <section class={section}>
          {@render titled('Its own settings', () => studio.dropOwn(id), !own, 'Use project’s')}
          <p class="mb-1 text-muted">Blank fields use the rack settings shown in gray.</p>
          {@render mine(id, 'Air under device', 'air', project.build.air, 0.5)}
          {@render mine(id, 'Walls', 'wall', project.build.wall, 0.1)}
          {@render mine(id, 'Cage clearance', 'cage', project.fit.cage, 0.05)}
          <label class={field}>
            Open cage walls
            <select
              class="input"
              value={own?.vents == null ? '' : String(own.vents)}
              onchange={(e) => studio.setOwn(id, 'vents', e.currentTarget.value === '' ? null : e.currentTarget.value === 'true')}
            >
              <option value="">Project’s ({project.build.vents ? 'Yes' : 'No'})</option>
              <option value="true">Yes</option>
              <option value="false">No</option>
            </select>
          </label>
        </section>
      {/if}
      {#if !row.racked}
        <section class={section}>
          <h2 class={heading}>Cable holes</h2>
          <p class="text-muted">Use <Circle size={14} class="inline" /> Hole in the view to cut through the faceplate. Drag to move it. Unlink width and height to make a slot.</p>
          <button
            class="btn mt-2"
            title="Just right of the device, halfway up, to move from there"
            disabled={!report}
            onclick={() => studio.addHole({ row: s.row, device: d }, report!.size[0] / 2 + 10, report!.size[1] / 2)}><Circle size={16} /> Add hole</button
          >
        </section>
      {/if}
      {#if row.racked}
        {@render actions('Remove from rack', s.row)}
      {:else}
        {@render actions('Remove from panel', s.row, d)}
      {/if}
    {:else if s && row}
      <section class={section}>
        <h2 class={heading}>Panel {rowNumber(s.row)}</h2>
        {@render num('Height', row, 'units', 1, { hint: 'Rack units this panel takes', suffix: 'U' })}
        {#each [['Left end', 'left'], ['Right end', 'right']] as const as [label, key] (key)}
          <label class={field}>
            {label}
            <select class="input" bind:value={row[key]}>
              {#each Object.entries(SIDES) as [value, text] (value)}<option {value}>{text}</option>{/each}
            </select>
          </label>
        {/each}
        <fieldset class="py-1">
          <legend class="mb-1">Devices</legend>
          <div class="grid grid-cols-4 gap-1">
            {#each Object.entries(ALIGNS) as [value, [label, hint, justify]] (value)}
              <label
                class="flex cursor-pointer flex-col items-center gap-1 rounded-lg border border-line bg-raised p-1.5 text-muted has-checked:border-accent has-checked:text-ink has-focus-visible:outline-2 has-focus-visible:outline-offset-1 has-focus-visible:outline-accent"
                title={hint}
              >
                <input class="sr-only" type="radio" name="align" {value} bind:group={row.align} />
                <span class={['flex h-4 w-full gap-0.5 border-x-2 border-current px-0.5', justify]} aria-hidden="true">
                  <span class="w-3 rounded-xs bg-current opacity-60"></span><span class="w-3 rounded-xs bg-current opacity-60"></span>
                </span>
                {label}
              </label>
            {/each}
          </div>
        </fieldset>
        {#if used}
          {const panel = $derived(codes.find((c) => c.row === s.row && c.mark.panel)?.mark.panel)}
          {#if panel}
            {@render fact('Panel code', panel.code, '', 'Shared by the faceplate pieces in this design')}
          {/if}
          {@render fact('Width', `${used.width.toFixed(0)} of ${used.room.toFixed(0)}`, 'mm', 'What its devices take, collars and joints included, of what the panel has between the ears or the rails')}
          {#if used.gaps.length}
            {@render fact('Gaps', used.gaps.map((g) => g.toFixed(0)).join(' · '), 'mm', 'What’s left of the panel, from left to right: before the first device, between each two, after the last')}
          {/if}
        {/if}
      </section>
      {@render actions('Remove panel', s.row)}
    {:else}
      {const outside = $derived(project.rack.kind === 'outside')}
      {const sizing = $derived(!studio.design || (!studio.current && studio.status.busy))}
      <section class={section}>
        <h2 class={heading}>Rack</h2>
        <label class={field}>
          Width
          <!-- Selected per option: a value on the select, set before its options are there, showed the first. -->
          <select class="input" disabled={sizing} onchange={(e) => setRack(e.currentTarget.value as RackWidth['kind'])}>
            {#each Object.entries(RACKS) as [value, label] (value)}<option {value} selected={value === (outside ? 'custom' : project.rack.kind)}>{label}</option>{/each}
          </select>
        </label>
        {#if project.rack.kind === 'custom' || outside}
          <label class={field}>
            Measure between
            <select class="input" disabled={sizing} onchange={() => setRack(outside ? 'custom' : 'outside')}>
              <option selected={!outside}>Inside edges</option>
              <option selected={outside}>Outside edges</option>
            </select>
          </label>
        {/if}
        {#if project.rack.kind === 'custom'}
          {@render num('Rail opening', project.rack, 'railOpening', 0.01, { hint: 'Clear width between the rails' })}
        {:else if outside}
          {@render num('Overall width', project.rack, 'width', 0.01, { hint: 'Across both rails, including their faces' })}
        {/if}
        {@render num('Rail width', project.rails, 'width', 0.1, { hint: 'Width of one rail’s front face. The hole centers stay the same distance from its inner edge.' })}
        <label class={field} title="Full extends the panels and generated ears to the outside edges of both rails.">
          Rail coverage
          <select class="input" bind:value={project.rails.full}>
            <option value={false}>Standard</option>
            <option value={true}>Full</option>
          </select>
        </label>
        <label class={field} title="For the preview only. The slots in the ears fit either type.">
          Rail holes
          <select class="input" bind:value={studio.doc.railHoles}>
            <option value="square">Square · 9.5 mm</option>
            <option value="round">Round · 7 mm</option>
          </select>
        </label>
        {#if studio.design && studio.units}
          {const panel = $derived(studio.design.panel)}
          {#if project.rack.kind !== 'custom'}
            {@render fact('Rail opening', panel.railOpening.toFixed(2), 'mm', 'Clear width between the rails')}
          {/if}
          {#if !outside}
            {@render fact('Overall width', panel.overallWidth.toFixed(2), 'mm', 'Across both rails, outside to outside')}
          {/if}
          {@render fact('Panel width', panel.width.toFixed(2), 'mm', 'Including the rack ears')}
          {@render fact('Rail height', `${studio.units}U · ${(studio.units * panel.unit).toFixed(2)}`, 'mm')}
        {/if}
        <div class="relative">
          <label class={field} title="How each panel’s faceplate is cut into pieces that clip together on the back. Ears join the end pieces or clip on, per panel">
            Faceplate pieces
            <select class="input" bind:value={project.build.split}>
              <option value={true} title="Each device’s share of a panel prints on its own, clipped to its neighbors">One per device</option>
              <option value={false} title="Neighboring devices share a piece, with no joint between them, as long as it fits the printer bed">As few as fit the bed</option>
            </select>
          </label>
          {@render back('Faceplate pieces', project.build, 'split', (v) => (v ? 'One per device' : 'As few as fit the bed'))}
        </div>
        <div role="group" aria-label="Printer bed" title="Your printer’s build volume: width, depth and height. A part too big for it, even turned or across it, shows as a problem">
          <p class="flex min-h-9 items-center">Printer bed</p>
          <div class="relative">
            <div class="flex items-center gap-1 pr-7">
              {#each ['width', 'depth', 'height'] as axis, i (axis)}
                {#if i}<span class="text-muted" aria-hidden="true">×</span>{/if}
                <input
                  class="input w-full min-w-0 text-right"
                  type="number"
                  step="1"
                  min="1"
                  aria-label="Bed {axis}"
                  value={project.build.bed[i]}
                  onkeydown={(e) => numberKey(e, project.build.bed[i])}
                  onblur={(e) => e.currentTarget.value = String(project.build.bed[i])}
                  oninput={(e) => e.currentTarget.valueAsNumber >= 1 && (project.build.bed[i] = e.currentTarget.valueAsNumber)}
                />
              {/each}
              <span class={unit}>mm</span>
            </div>
            {@render back('Printer bed', project.build, 'bed', (v) => `${v.join(' × ')} mm`)}
          </div>
        </div>
        {@render fact('Parts', String(studio.design?.meshes.length ?? 0))}
        {@render fact('Solid mass', studio.grams.toFixed(0), 'g', 'Estimated with solid PLA or PETG. Use the slicer for filament with infill.')}
      </section>
      {#if codes.length}
        <details class={section}>
          <summary class={summary}>Find a panel or pairing code</summary>
          <input class="input w-full" type="search" aria-label="Panel or pairing code" placeholder="Panel, cage or both" bind:value={query} />
          {#each matches as { row, device, mark }}
            {@render pairing(row, device, mark)}
          {:else}
            <p class="mt-2 text-muted" role="status">No matching code in this rack.</p>
          {/each}
        </details>
      {/if}
      <section class={section}>
        {@render titled('Build', () => studio.reset('build'), studio.atDefaults('build'))}
        {@render num('Faceplate', project.build, 'plate', 0.2, { hint: 'Faceplate thickness' })}
        {@render num('Walls', project.build, 'wall', 0.2, { hint: 'Cage and collar walls; a multiple of your line width prints best' })}
        {@render num('Collar depth', project.build, 'collarDepth', 1, { hint: 'How deep the cage plugs into the faceplate' })}
        {@render num('Cage back', project.build, 'back', 0.5, { hint: 'How deep the cage’s back is: the struts the device’s back rests on, and the walls round them' })}
        {@render toggle('Open cage walls', project.build, 'vents', 'Big openings: less filament, more air')}
        {@render toggle('Round edges', project.build, 'round', 'Round upright corners by 0.25 to 1 mm and follow lower chamfers where there’s room. Turn off to see the edges as built.')}
        {@render num('Max overhang', project.build, 'overhang', 5, { suffix: '°', hint: 'Maximum lean from vertical for cage openings, the tab, tie posts and latch catches. To support each layer, catch centers use at most 50° and faceplate tongues and grooves at most 55°.' })}
        {@render num('Air under device', project.build, 'air', 0.5, { hint: 'For vents in its bottom: the device rests on ledges along the cage sides; 0 lays it on the floor' })}
      </section>
      <section class={section}>
        {@render titled('Fit', () => studio.reset('fit'), studio.atDefaults('fit'))}
        <p class="mb-1 text-muted">Gaps between parts. Tune them after a test print.</p>
        {@render num('Nest', project.fit, 'nest', 0.05, { hint: 'Between the device and the faceplate' })}
        {@render num('Cage', project.fit, 'cage', 0.05, { hint: 'Between the device and the cage' })}
        {@render num('Collar', project.fit, 'collar', 0.05, { hint: 'Between the cage and the collar' })}
        {@render num('Rail clearance', project.fit, 'rail', 0.1, { hint: 'Side gap behind printed faceplates. Brackets bolted to a device keep their own rail clearance.' })}
        {@render num('Latch play', project.fit, 'play', 0.05, { hint: 'Extra room in front of and behind each catch. Increase it if the cage seats but won’t click.' })}
        {@render num('Tongue bend', project.fit, 'strain', 0.5, { suffix: '%', hint: 'How far a tongue’s root may stretch as it bends over its nub: more makes shorter, stiffer tongues that click harder; PETG takes 2.5% bent often' })}
        {@render num('Tongue preload', project.fit, 'preload', 0.25, { hint: 'How far each tongue is printed bent out at its tip: squeeze the tongues in as the cage goes into its collar, and they hold it tight from then on; more holds tighter, and makes the tongues longer' })}
      </section>
    {/if}
  {/if}
</aside>
