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

  const meshes = $derived(studio.design?.meshes ?? []);
</script>

<svelte:window onbeforeunload={studio.saveError ? (e) => e.preventDefault() : undefined} />

<svelte:head><title>{studio.doc ? `${studio.doc.name} · SnugRack` : 'SnugRack'}</title></svelte:head>

<!-- Narrow, the view takes the full width, with the layout and the properties side by side below it. -->
<div class="grid h-screen grid-cols-2 grid-rows-[3.25rem_minmax(0,1fr)_minmax(0,40%)] xl:grid-cols-[16rem_minmax(0,1fr)_19rem] xl:grid-rows-[3.25rem_minmax(0,1fr)]">
  <header class="col-span-full grid grid-cols-[minmax(max-content,1fr)_minmax(0,max-content)_minmax(max-content,1fr)] items-center gap-2 border-b border-line bg-surface px-3">
    <!-- Where there's no room for the name, the mark alone. -->
    <div class="flex items-center gap-2">
      <picture>
        <source media="(width < 40rem)" srcset="favicon.svg" />
        <img src="logo.svg" alt="SnugRack" class="h-8" />
      </picture>
      <a class="text-xs text-muted hover:text-ink" href="licenses.txt" target="_blank" title="Version: when this was made. Opens the licenses of what it's built with">{import.meta.env.VERSION}</a>
    </div>
    <!-- The rack's name is the page's title, centered, and edits in place, as a document's name does in Google Docs
         or Figma: a field that reads as a title, with a pencil that says it edits. Its frame shows on hover and holds
         the focus ring, so the ring goes round the pencil rather than through it. Beside it, the rack as a file. -->
    {#if studio.doc}
      <div class="flex min-w-0 items-center gap-1">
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

    <div class="col-start-3 flex min-w-0 items-center justify-end gap-2">
      {#if studio.saveError}
        <span class="text-danger" role="alert" title={studio.saveError}>Not saved in this browser</span>
        {#if !studio.temporary}<button class="btn btn-quiet" onclick={() => studio.save()}>Retry save</button>{/if}
      {:else if studio.doc}
        {#key studio.saves}
          <span class="animate-settle whitespace-nowrap text-muted max-lg:hidden" title="Your rack and its models stay in this browser, saved as you go. Nothing is uploaded.">Saved in this browser</span>
        {/key}
      {/if}

      <span class="inline-flex items-center gap-1.5 whitespace-nowrap text-muted" role="status" data-designs={studio.designs}>
        {#if studio.notice}
          <span class="text-danger">{studio.notice.text}</span>
          {#if studio.notice.retry}<button class="btn btn-quiet" onclick={studio.notice.retry}>Try again</button>{/if}
          <button class="btn btn-quiet" aria-label="Dismiss" title="Dismiss" onclick={() => (studio.notice = null)}><X size={16} /></button>
        {/if}
        {#if studio.downloading}<span class="flex items-center gap-1.5"><LoaderCircle size={14} class="animate-spin" /> Downloading {studio.downloading === 1 ? 'a model' : `${studio.downloading} models`}…</span>{/if}
        {#if studio.exporting}<span class="inline-flex items-center gap-1"><LoaderCircle size={14} class="animate-spin" /> Exporting…</span>{/if}
        {#if studio.testing}<span class="flex items-center gap-1.5"><LoaderCircle size={14} class="animate-spin" /> Making the latch test…</span>{/if}
        {#if studio.status.busy}
          <LoaderCircle size={14} class="animate-spin" /> Designing…
        {:else if studio.status.error}
          <span class="text-danger">{studio.status.error}</span>
          <button class="btn btn-quiet" onclick={() => studio.doc ? studio.generate() : studio.start()}>Try again</button>
          {#if !studio.doc && studio.defaults}<button class="btn btn-quiet" onclick={() => studio.open(null)}>New rack</button>{/if}
        {:else if studio.status.ms !== undefined}
          {#key studio.designs}<span class="animate-settle max-sm:hidden">Designed in {(studio.status.ms / 1000).toFixed(1)} s</span>{/key}
          {#if studio.finishing}<span class="flex items-center gap-1.5 max-sm:hidden" title="The parts show as built, and are finished one by one: edges rounded, ready for STEP"><LoaderCircle size={14} class="animate-spin" /> Finishing {studio.finishing}</span>{/if}
          <button class="btn btn-quiet" aria-label="Design again" title="Design again" onclick={() => studio.generate()}><RefreshCw size={16} /></button>
        {/if}
      </span>

      <button
        class="btn btn-quiet"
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
        disabled={!meshes.length || studio.status.busy || !!studio.status.error || !studio.current || studio.exporting}
        title="Download the parts to print, as STL files. The rack itself saves in this browser as you go."
      >
        <Download size={16} /> Export STLs
      </button>
      <div id="export" popover class="mt-1 min-w-56 open:grid [position-area:bottom_span-left]">
        <button class="btn btn-quiet justify-between" popovertarget="export" popovertargetaction="hide" onclick={() => studio.exportAll()}>
          <span class="inline-flex items-center gap-1.5"><Download size={16} /> All parts (.zip)</span>
          <span class="text-muted">{studio.grams.toFixed(0)} g</span>
        </button>
        <button
          class="btn btn-quiet"
          popovertarget="export"
          popovertargetaction="hide"
          disabled={studio.testing}
          onclick={() => studio.exportLatchTest()}
          title="A faceplate and a cage for the smallest box that latches, made with these settings: a short print to try the latch with before printing the rack"
        >
          <Download size={16} /> Latch test (.zip)
        </button>
        <hr class="my-1 border-line" />
        {#each meshes as m (`${m.row} ${m.kind} ${m.device}`)}
          <button class="btn btn-quiet justify-between gap-6" popovertarget="export" popovertargetaction="hide" onclick={() => studio.exportPart(m)} title="STL, oriented as it prints">
            {partName(m)}
            <span class="text-muted">{m.size.map((v) => v.toFixed(0)).join(' × ')} mm · {m.grams.toFixed(0)} g</span>
          </button>
        {/each}
      </div>
    </div>
  </header>

  <RackPanel />
  <Viewport />
  <Inspector />
</div>
