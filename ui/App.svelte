<script lang="ts">
  import { Download, FolderOpen, LoaderCircle, Moon, Pencil, RefreshCw, Save, Sun, SunMoon, X } from '@lucide/svelte';
  import Inspector from './Inspector.svelte';
  import RackPanel from './RackPanel.svelte';
  import { partName, studio } from './studio.svelte.ts';
  import Viewport from './viewport/Viewport.svelte';

  studio.start();

  $effect(() => studio.save());

  // Typing into a field shouldn't queue a design per keystroke.
  $effect(() => {
    const { project } = studio;
    if (!project) return;
    const t = setTimeout(() => studio.generate(project), document.activeElement?.matches('input[type=number]') ? 200 : 0);
    return () => clearTimeout(t);
  });

  let properties = $derived(!!studio.selection);
  const meshes = $derived(studio.design?.meshes ?? []);
  const risks = $derived(studio.warnings.filter((w) => w.omitted || w.issue.kind === 'cableHole'));
  const missing = $derived(risks.some((w) => w.omitted));
  const machined = $derived(meshes.filter((m) => m.bed === 'mill').length);
  const error = $derived(studio.saveError || studio.notice || (!studio.status.busy && studio.status.error));
</script>

<svelte:window onbeforeunload={studio.saveError ? (e) => e.preventDefault() : undefined} />

<svelte:head><title>{studio.doc ? `${studio.doc.name} · SnugRack` : 'SnugRack'}</title></svelte:head>

<!-- Tablets share the lower row. A phone gives it all to the active pane. -->
<div class="grid h-dvh grid-cols-2 grid-rows-[auto_minmax(0,1fr)_minmax(0,40%)] max-sm:grid-rows-[auto_minmax(0,1fr)_auto_minmax(0,40%)] xl:grid-cols-[16rem_minmax(0,1fr)_19rem] xl:grid-rows-[auto_minmax(0,1fr)]">
  <header class={['col-span-full grid min-h-13 grid-cols-[auto_minmax(0,1fr)_auto_auto] items-center gap-x-2 border-b border-line bg-surface px-3 py-2',
    !error && 'xl:grid-cols-[minmax(max-content,1fr)_minmax(0,max-content)_minmax(max-content,1fr)]']}>
    <!-- Where there's no room for the name, the mark alone. -->
    <a class="flex items-center gap-2 text-xs text-muted hover:text-ink" href="licenses.txt" target="_blank" title="Version: when this was made. Opens the licenses of what it's built with">
      <picture>
        <source media="(width < 40rem)" srcset="favicon.svg" />
        <img src="logo.svg" alt="SnugRack" class="h-8" />
      </picture>
      <span class="max-sm:sr-only">{import.meta.env.VERSION}</span>
    </a>
    <!-- The rack's name is the page's title, centered, and edits in place, as a document's name does in Google Docs
         or Figma: a field that reads as a title, with a pencil that says it edits. Its frame shows on hover and holds
         the focus ring, so the ring goes round the pencil rather than through it. Beside it, the rack as a file. -->
    {#if studio.doc}
      <div class="flex min-w-0 items-center justify-self-center gap-1">
        <label
          class="flex h-8 min-w-0 cursor-text items-center gap-1.5 rounded-lg border border-transparent px-2 text-muted focus-within:border-line focus-within:bg-raised focus-within:text-ink has-focus-visible:outline-2 has-focus-visible:outline-offset-1 has-focus-visible:outline-accent hover:border-line hover:bg-raised hover:text-ink"
          title="Rename this rack"
        >
          <input class="min-w-0 bg-transparent text-lg font-semibold text-ink outline-none [field-sizing:content]" aria-label="Rack name" bind:value={studio.doc.name} />
          <Pencil size={14} class="shrink-0" />
        </label>
        <button
          class="btn btn-quiet"
          aria-label="Save rack"
          title="Save rack as a file, with the models you imported. Those from the library it names by their link, to download again."
          onclick={() => studio.saveFile()}><Save size={16} /></button
        >
        <label class="btn btn-quiet" title="Open rack…: a file saved with Save rack, in place of this one">
          <FolderOpen size={16} />
          <input
            class="sr-only"
            type="file"
            accept=".snugrack"
            aria-label="Open rack…"
            onchange={(e) => {
              const file = e.currentTarget.files?.[0];
              if (file) studio.open(file);
              e.currentTarget.value = '';
            }}
          />
        </label>
      </div>
    {/if}

    <!-- A download error and its retry need a line of their own, as does any status on a narrow screen. -->
    <div class={['col-start-3 contents items-center justify-end gap-2', !error && 'xl:flex']}>
      <span class="col-span-full row-start-2 inline-flex flex-wrap items-center justify-center gap-x-1.5 text-muted" role="status" data-designs={studio.designs}>
        {#if studio.saveError}
          <span class="text-danger" role="alert" title={studio.saveError}>Not saved in this browser</span>
          {#if !studio.temporary}<button class="btn btn-quiet" onclick={() => studio.save()}>Retry save</button>{/if}
        {:else if studio.doc}
          {#key studio.saves}
            <span class="animate-settle max-xl:hidden" title="Your rack and its models stay in this browser, saved as you go. Nothing is uploaded.">Saved in this browser</span>
          {/key}
        {/if}
        {#if studio.notice}
          <span class="wrap-anywhere text-danger">{studio.notice.text}</span>
          {#if studio.notice.retry}<button class="btn btn-quiet" onclick={studio.notice.retry}>Try again</button>{/if}
          <button class="btn btn-quiet" aria-label="Dismiss" title="Dismiss" onclick={() => (studio.notice = null)}><X size={16} /></button>
        {/if}
        {#if studio.downloading}<span class="flex items-center gap-1.5"><LoaderCircle size={14} class="animate-spin" /> Downloading {studio.downloading === 1 ? 'a model' : `${studio.downloading} models`}…</span>{/if}
        {#if studio.exporting}<span class="inline-flex items-center gap-1"><LoaderCircle size={14} class="animate-spin" /> Exporting…</span>{/if}
        {#if studio.status.busy}
          <LoaderCircle size={14} class="animate-spin" /> Designing…
        {:else if studio.status.error}
          <span class="wrap-anywhere text-danger">{studio.status.error}</span>
          <button class="btn btn-quiet" onclick={() => studio.doc ? studio.generate() : studio.start()}>Try again</button>
          {#if !studio.doc && studio.defaults}<button class="btn btn-quiet" onclick={() => studio.open(null)}>New rack</button>{/if}
        {:else if studio.status.ms !== undefined}
          {#key studio.designs}<span class="animate-settle">Designed in {(studio.status.ms / 1000).toFixed(1)} s</span>{/key}
          {#if studio.finishing}<span class="flex items-center gap-1.5" title="Parts appear as soon as they’re built. Corners are rounded in the background."><LoaderCircle size={14} class="animate-spin" /> Finishing {studio.finishing}</span>{/if}
          <button class="btn btn-quiet" aria-label="Design again" title="Design again" onclick={() => studio.generate()}><RefreshCw size={16} /></button>
        {/if}
      </span>

      <button
        class="btn btn-quiet col-start-3"
        aria-label={studio.dark ? 'Switch to light mode' : 'Switch to dark mode'}
        title={studio.scheme
          ? `${studio.dark ? 'Switch to light mode' : 'Switch to dark mode'}; Shift-click to follow the system again`
          : `Following the system: switch to ${studio.dark ? 'light' : 'dark'} mode`}
        onclick={(e) => studio.setScheme(e.shiftKey ? null : studio.dark ? 'light' : 'dark')}
      >
        {#if !studio.scheme}<SunMoon size={16} />{:else if studio.dark}<Moon size={16} />{:else}<Sun size={16} />{/if}
      </button>
      <button
        class="btn border-accent bg-accent text-white"
        popovertarget="export"
        disabled={!meshes.length || studio.waiting || studio.status.busy || !!studio.status.error || !studio.current || studio.exporting}
        title="Download printable parts as STL, machined ears as STEP, or all parts together with their STEP files."
      >
        <Download size={16} /> <span class="max-sm:sr-only">Export parts</span>
      </button>
      <div id="export" popover class="mt-1 min-w-56 open:grid [position-area:bottom_span-left]">
        {#if missing}<p class="px-2 py-1 font-semibold">{meshes.length} {meshes.length === 1 ? 'part' : 'parts'} available</p>{/if}
        {#each risks as problem}
          <p class="max-w-sm px-2 py-1 text-warn">{problem.text}</p>
        {/each}
        <button class="btn btn-quiet justify-between" popovertarget="export" popovertargetaction="hide" onclick={() => studio.export()}>
          <span class="inline-flex items-center gap-1.5"><Download size={16} /> {missing ? 'Available' : 'All'} parts (.zip)</span>
          <span class="text-muted">{machined === meshes.length ? 'STEP' : `${studio.grams.toFixed(0)} g${machined ? ' + STEP' : ''}`}</span>
        </button>
        <hr class="my-1 border-line" />
        {#each meshes as m (`${m.row} ${m.kind} ${m.device}`)}
          <button
            class="btn btn-quiet justify-between gap-6 max-sm:h-auto max-sm:flex-wrap max-sm:gap-y-0 max-sm:py-1 max-sm:text-left max-sm:whitespace-normal"
            popovertarget="export"
            popovertargetaction="hide"
            onclick={() => studio.export(m)}
            title={m.bed === 'mill' ? 'STEP for machining. Verify the mounting dimensions first.' : 'STL, oriented as it prints'}
          >
            {partName(m)}
            <span class="text-muted">{m.size.map((v) => v.toFixed(m.bed === 'mill' ? 2 : 0)).join(' × ')} mm · {m.bed === 'mill' ? 'STEP' : `${m.grams.toFixed(0)} g`}</span>
          </button>
        {/each}
      </div>
    </div>
  </header>

  <div class="col-span-full row-start-3 flex border-t border-line bg-surface p-1 sm:hidden">
    <button class="btn btn-quiet flex-1" aria-pressed={!properties} onclick={() => properties = false}>Layout</button>
    <button class="btn btn-quiet flex-1" aria-pressed={properties} onclick={() => properties = true}>Properties</button>
  </div>
  <div class={['contents', properties && 'max-sm:hidden']}><RackPanel /></div>
  <Viewport />
  <div class={['contents', !properties && 'max-sm:hidden']}><Inspector /></div>
</div>
