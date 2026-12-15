<script lang="ts">
  import { ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Circle, FlipVertical2, RotateCcw, RotateCw, Ruler, SquareMousePointer, Trash2 } from '@lucide/svelte';
  import { rowNumber, studio } from './studio.svelte.ts';
  import type { Align, Front, RackWidth, Side } from './wasm/snugrack.js';

  const FRONTS: Record<Front, string> = { flush: 'Flush', lip: 'Behind a lip', blank: 'Behind a blank faceplate' };
  const SIDES: Record<Side, string> = { ear: 'Rack ear', boltedEar: 'Rack ear, clipped on', joiner: 'Joiner', plain: 'Plain' };
  // Each pictured by the CSS that places its devices the same way.
  const ALIGNS: Record<Align, [string, string, string]> = {
    left: ['Left', 'Packed against the left end', 'justify-start'],
    center: ['Center', 'Packed in the middle', 'justify-center'],
    right: ['Right', 'Packed against the right end', 'justify-end'],
    spread: ['Spread', 'The same room in every gap, the ends included: the most room to work in at each joint', 'justify-evenly'],
  };
  const RACKS: Record<RackWidth['kind'], string> = { inch19: '19″ (EIA-310)', inch10: '10″', fit: 'Fit the devices', custom: 'Custom' };

  let trueLength = $state(0);

  function setRack(kind: RackWidth['kind']) {
    // A custom rack starts from the one we had.
    studio.doc!.project.rack = kind === 'custom' ? { kind, railOpening: studio.design!.panel.railOpening } : { kind };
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
  // A labeled line: label left, value or control right, units lined up after it, and room at the end for the button
  // that puts a setting back.
  const field = 'flex min-h-9 items-center justify-between gap-2 pr-7';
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
  {@const value = changed(obj, key)}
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

<!-- Not bound: an emptied field would hand the core a null, so it keeps its last number until it has a new one. -->
{#snippet num(
  label: string,
  obj: Record<string, any>,
  key: string,
  step: number,
  { hint, suffix = 'mm', onchange, min = 0 }: { hint?: string; suffix?: string; onchange?: () => void; min?: number | null } = {},
)}
  <div class="relative">
    <label class={field} title={hint}>
      {label}
      <span>
        <input
          class={number}
          type="number"
          {step}
          {min}
          value={obj[key]}
          oninput={(e) => e.currentTarget.valueAsNumber >= (min ?? -Infinity) && (obj[key] = e.currentTarget.valueAsNumber)}
          {onchange}
        />
        <span class={unit}>{suffix}</span>
      </span>
    </label>
    {@render back(label, obj, key, (v) => `${v} ${suffix}`)}
  </div>
{/snippet}

<!-- A device's own number, or empty for the project's, which shows in its place. -->
{#snippet mine(id: string, label: string, key: 'air' | 'wall' | 'cage', project: number, step: number)}
  <label class={field} title="Empty it to use the project’s again">
    {label}
    <span>
      <input
        class={number}
        type="number"
        {step}
        min="0"
        placeholder={String(project)}
        value={studio.doc!.project.overrides.find((o) => o.model === id)?.[key] ?? ''}
        oninput={(e) => {
          const value = e.currentTarget.valueAsNumber;
          if (Number.isNaN(value) || value >= 0) studio.setOwn(id, key, Number.isNaN(value) ? null : value);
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

<!-- Whatever is selected: a hole, a device, a panel, or the rack. -->
<aside class="overflow-y-auto border-line bg-surface p-4 max-xl:row-start-3 max-xl:border-t xl:border-l" aria-label="Properties">
  {#if studio.doc}
    {@const { project } = studio.doc}
    {@const s = studio.selection}
    {@const row = s && project.rows[s.row]}
    {@const d = s?.device}
    {@const hole = s?.hole === undefined || d == null ? undefined : studio.holes({ row: s.row, device: d })[s.hole]}
    {@const id = d == null ? undefined : row?.devices[d]}
    {@const model = id ? studio.doc.models[id] : undefined}
    {@const blank = id ? project.blanks.find((b) => b.model === id) : undefined}
    {#if s && d != null && hole}
      <section class={section}>
        <h2 class={heading}>Hole {s.hole! + 1}</h2>
        <p class="mb-1 text-muted">For {model?.name ?? 'its device'}: it goes wherever the device does. Drag it in the view to move it.</p>
        {@render num('X', hole, 'x', 0.5, { hint: 'From the device’s middle to the hole’s center, to the right; to the left is negative', min: null })}
        {@render num('Y', hole, 'y', 0.5, { hint: 'From the device’s bottom up to the hole’s center', min: null })}
        {@render num('Diameter', hole, 'diameter', 0.5, { hint: 'It cuts straight through the faceplate, whatever is there', min: 1 })}
      </section>
      {@render actions('Remove hole')}
    {:else if s && row && d != null && id}
      {@const report = studio.design?.rows[s.row]?.devices[d]}
      {@const units = studio.design?.rows[s.row]?.units}
      <section class={section}>
        <h2 class={heading}>{row.racked ? 'Rack device' : `Device in panel ${rowNumber(s.row)}`}</h2>
        {#if !model}
          <p class="text-muted">Its model is gone. Remove it and import the model again.</p>
        {:else}
          <label class={field}>Name <input class="input" bind:value={model.name} /></label>
          <p class="text-muted">Use <SquareMousePointer size={14} class="inline" /> Set front in the view to click the side of the device that goes against its faceplate{model.box ? ', which swaps its sizes to match' : ''}.</p>
          {#if model.box}
            {#each ['Width', 'Height', 'Depth'] as label, k (label)}
              {@render num(label, model.box, String(k), 0.5, { onchange: () => studio.reshape(id) })}
            {/each}
          {:else}
            <div class={field}>
              Turn
              <span class="flex gap-1">
                <button class="btn btn-quiet" aria-label="Turn a quarter" title="Turn a quarter, clockwise as it shows from the front" onclick={() => studio.roll(id, 1)}><RotateCw size={16} /></button>
                <button class="btn btn-quiet" aria-label="Flip upside down" title="Flip upside down" onclick={() => studio.roll(id, 2)}><FlipVertical2 size={16} /></button>
              </span>
            </div>
            {@render num('Scale', model, 'scale', 0.001, { hint: 'For a model that comes in the wrong size', suffix: '×', onchange: () => studio.reshape(id) })}
            {@const measured = studio.measured?.row === s.row && studio.measured.device === d ? studio.measured.mm : null}
            {#if measured === null}
              <p class="text-muted">Or use <Ruler size={14} class="inline" /> Measure in the view on a feature of known length, like the width of a port, to set it.</p>
            {:else}
              {@render fact('Measured', measured.toFixed(1), 'mm')}
              <form
                class={field}
                onsubmit={(e) => {
                  e.preventDefault();
                  model.scale *= trueLength / measured;
                  studio.measured = null;
                  studio.reshape(id);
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
            <option value="rack">On its own rack ears</option>
          </select>
        </label>
        {#if row.racked}
          {@render fact('Height', String(units ?? '—'), units ? 'U' : '', 'It comes with its own rack ears, takes as many units as it’s tall, and has nothing printed')}
        {/if}
        {#if report}
          {@render fact('Size', report.size.map((v) => v.toFixed(1)).join(' × '), 'mm')}
          {#if !row.racked && !blank}
            {@render fact('Held by', report.retention.map((v) => v.toFixed(1)).join(' / '), 'mm', "How far the faceplate overlaps the device's outline, sideways and vertically")}
          {/if}
          {#if !row.racked}
            {@render fact('Latch', report.latch == null ? '—' : report.latch.toFixed(2), report.latch == null ? '' : 'mm', 'How far the latch’s nubs reach into the cage’s tongues: right through them, the walls’ thickness, where the panel leaves room, and less where it doesn’t')}
            {@render fact('Front', FRONTS[report.front])}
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
      {#if !row.racked && id}
        {@const own = project.overrides.find((o) => o.model === id)}
        <section class={section}>
          {@render titled('Its own settings', () => studio.dropOwn(id), !own, 'Use project’s')}
          <p class="mb-1 text-muted">For this device only, instead of the project’s, which show faint while it has none.</p>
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
          <p class="text-muted">Round holes for its cables, straight through the faceplate. Use <Circle size={14} class="inline" /> Hole in the view to put one where you click, and drag it to move it.</p>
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
      {@const used = studio.design?.rows[s.row]}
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
          {@render fact('Width', `${used.width.toFixed(0)} of ${used.room.toFixed(0)}`, 'mm', 'What its devices take, collars and joints included, of what the panel has between the ears or the rails')}
          {#if used.gaps.length}
            {@render fact('Gaps', used.gaps.map((g) => g.toFixed(0)).join(' · '), 'mm', 'What’s left of the panel, from left to right: before the first device, between each two, after the last')}
          {/if}
        {/if}
      </section>
      {@render actions('Remove panel', s.row)}
    {:else}
      <section class={section}>
        <h2 class={heading}>Rack</h2>
        <label class={field}>
          Width
          <!-- Selected per option: a value on the select, set before its options are there, showed the first. -->
          <select class="input" disabled={!studio.design} onchange={(e) => setRack(e.currentTarget.value as RackWidth['kind'])}>
            {#each Object.entries(RACKS) as [value, label] (value)}<option {value} selected={value === project.rack.kind}>{label}</option>{/each}
          </select>
        </label>
        {#if project.rack.kind === 'fit' && studio.design}
          {@render fact('Rail opening', studio.design.panel.railOpening.toFixed(1), 'mm', 'As wide as the widest panel, or device on its own, needs')}
        {/if}
        {#if project.rack.kind === 'custom'}
          {@render num('Rail opening', project.rack, 'railOpening', 0.1, { hint: 'Clear width between the rails' })}
        {/if}
        {#if (project.rack.kind === 'fit' || project.rack.kind === 'custom') && studio.design}
          {@render fact('Panel', studio.design.panel.width.toFixed(1), 'mm', 'With ears and their holes as far past the rails as on a 19″ rack')}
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
                  oninput={(e) => e.currentTarget.valueAsNumber > 0 && (project.build.bed[i] = e.currentTarget.valueAsNumber)}
                />
              {/each}
              <span class={unit}>mm</span>
            </div>
            {@render back('Printer bed', project.build, 'bed', (v) => `${v.join(' × ')} mm`)}
          </div>
        </div>
        {@render fact('Parts', String(studio.design?.meshes.length ?? 0))}
        {@render fact('Filament', studio.grams.toFixed(0), 'g')}
      </section>
      <section class={section}>
        {@render titled('Build', () => studio.reset('build'), studio.atDefaults('build'))}
        {@render num('Faceplate', project.build, 'plate', 0.2, { hint: 'Faceplate thickness' })}
        {@render num('Walls', project.build, 'wall', 0.2, { hint: 'Cage and collar walls; a multiple of your line width prints best' })}
        {@render num('Collar depth', project.build, 'collarDepth', 1, { hint: 'How deep the cage plugs into the faceplate' })}
        {@render num('Cage back', project.build, 'back', 0.5, { hint: 'How deep the cage’s back is: the struts the device’s back rests on, and the walls round them' })}
        {@render toggle('Open cage walls', project.build, 'vents', 'Big openings: less filament, more air')}
        {@render toggle('Round edges', project.build, 'round', 'Round the edges that run straight up as a part prints by 0.5 mm, as each part is finished. Off, every edge stays as built, sharp: easier to see what made what')}
        {@render num('Max overhang', project.build, 'overhang', 5, { suffix: '°', hint: 'How far from vertical anything that overhangs as it prints may lean: the tops of the cage’s openings, its tab and the posts its tongues’ ties land on; the point the latch’s nubs catch with and the seam’s tongue on the faceplate. 45° prints anywhere, most printers manage 60°' })}
        {@render num('Air under device', project.build, 'air', 0.5, { hint: 'For vents in its bottom: the device rests on ledges along the cage sides; 0 lays it on the floor' })}
      </section>
      <section class={section}>
        {@render titled('Fit', () => studio.reset('fit'), studio.atDefaults('fit'))}
        <p class="mb-1 text-muted">Gaps between parts. Tune them after a test print.</p>
        {@render num('Nest', project.fit, 'nest', 0.05, { hint: 'Between the device and the faceplate' })}
        {@render num('Cage', project.fit, 'cage', 0.05, { hint: 'Between the device and the cage' })}
        {@render num('Collar', project.fit, 'collar', 0.05, { hint: 'Between the cage and the collar' })}
        {@render num('Latch play', project.fit, 'play', 0.05, { hint: 'Front-to-back play once latched' })}
        {@render num('Tongue bend', project.fit, 'strain', 0.5, { suffix: '%', hint: 'How far a tongue’s root may stretch as it bends over its nub: more makes shorter, stiffer tongues that click harder; PETG takes 2.5% bent often' })}
        {@render num('Tongue preload', project.fit, 'preload', 0.25, { hint: 'How far each tongue is printed bent out at its tip: squeeze the tongues in as the cage goes into its collar, and they hold it tight from then on; more holds tighter, and makes the tongues longer' })}
      </section>
    {/if}
  {/if}
</aside>
