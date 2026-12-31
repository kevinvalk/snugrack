<script lang="ts">
  import { Download, ExternalLink, FolderOpen, Moon, Pencil, RefreshCw, Save, Sun, SunMoon, X } from '@lucide/svelte';
  import Inspector from './Inspector.svelte';
  import RackPanel from './RackPanel.svelte';
  import { partName, studio, unreadChanges } from './studio.svelte.ts';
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
  const { commits, source }: typeof import('../version.ts').changelog = import.meta.env.CHANGELOG;
  let unread = $state.raw(unreadChanges(commits));
  let reading = $state(false);
  const months = $derived(reading ? [...Map.groupBy(commits, (c) => c.month)] : []);
</script>

<svelte:window onbeforeunload={studio.saveError ? (e) => e.preventDefault() : undefined} />

<svelte:head><title>{studio.doc ? `${studio.doc.name} · SnugRack` : 'SnugRack'}</title></svelte:head>

<!-- Tablets share the lower row. A phone gives it all to the active pane. -->
<div class="grid h-dvh grid-cols-2 grid-rows-[auto_minmax(0,1fr)_minmax(0,40%)] max-sm:grid-rows-[auto_minmax(0,1fr)_auto_minmax(0,40%)] xl:grid-cols-[16rem_minmax(0,1fr)_19rem] xl:grid-rows-[auto_minmax(0,1fr)]">
  <header class="col-span-full grid min-h-13 grid-cols-[minmax(max-content,1fr)_minmax(0,max-content)_minmax(max-content,1fr)] items-center border-b border-line bg-surface p-2 sm:gap-x-2 sm:px-3">
    <!-- Where there's no room for the name, the mark alone. -->
    <button class="flex cursor-pointer items-center justify-self-start rounded-lg text-xs text-muted hover:text-ink sm:gap-2"
      commandfor="changes" command="show-modal" aria-haspopup="dialog"
      aria-label="What’s new in SnugRack{unread.size ? `, ${unread.size} new` : ''}"
      title="Version {import.meta.env.VERSION} · What’s new">
      <picture>
        <source media="(width < 40rem)" srcset="favicon.svg" />
        <img src="logo.svg" alt="SnugRack" class="h-8" />
      </picture>
      <span class="max-md:sr-only">{import.meta.env.VERSION}</span>
      {#if unread.size}
        <span class="size-2 rounded-full bg-accent" aria-hidden="true">
          <span class="block size-full rounded-full bg-accent motion-safe:animate-ping"></span>
        </span>
      {/if}
    </button>
    <!-- The rack's name is the page's title, centered, and edits in place, as a document's name does in Google Docs
         or Figma: a field that reads as a title, with a pencil that says it edits. Its frame shows on hover and holds
         the focus ring, so the ring goes round the pencil rather than through it. Beside it, the rack as a file. -->
    {#if studio.doc}
      <div class="flex min-w-0 max-w-full items-center justify-self-center sm:gap-1">
        <label
          class="flex h-8 min-w-0 cursor-text items-center gap-1.5 rounded-lg border border-transparent px-1 text-muted md:px-2 focus-within:border-line focus-within:bg-raised focus-within:text-ink has-focus-visible:outline-2 has-focus-visible:outline-offset-1 has-focus-visible:outline-accent hover:border-line hover:bg-raised hover:text-ink"
          title="Rename this rack"
        >
          <input class="min-w-0 bg-transparent text-base font-semibold text-ink outline-none [field-sizing:content] not-focus:text-ellipsis md:text-lg" aria-label="Rack name" bind:value={studio.doc.name} />
          <Pencil size={14} class="shrink-0 max-md:hidden" />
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

    <div class="col-start-3 flex items-center justify-end sm:gap-2">
      <div class="flex max-sm:*:px-1.5 sm:gap-1">
        <button class="btn btn-quiet" aria-label="Design again" title="Design again"
          disabled={studio.status.busy || studio.status.ms === undefined} onclick={() => studio.generate()}><RefreshCw size={16} /></button>
        {#if source}
          <a class="btn btn-quiet" href={source} target="_blank" title="View source on GitHub" aria-label="View source on GitHub">
            <span class="size-4 bg-current mask-[url(./github.svg)] mask-contain mask-no-repeat"></span>
          </a>
        {/if}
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
      </div>
      <button
        class="btn border-accent bg-accent text-white max-sm:px-2"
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

<dialog id="changes" aria-labelledby="changes-title" closedby="any" class="h-4/5 w-lg flex-col overflow-hidden open:flex"
  onbeforetoggle={(e) => reading = e.newState === 'open'}
  onclose={() => { if (unread.size) unread = unreadChanges(commits, true); }}>
  <div class="flex items-center justify-between gap-2 pb-3">
    <div>
      <h2 id="changes-title" class="text-lg font-semibold">What’s new</h2>
      {#if unread.size}<p class="text-sm text-accent">{unread.size} new since you last checked</p>{/if}
    </div>
    <button class="btn btn-quiet" commandfor="changes" command="close" aria-label="Close" title="Close"><X size={16} /></button>
  </div>
  <div class="min-h-0 flex-1 overflow-y-auto overscroll-contain border-y border-line [scrollbar-gutter:stable]">
    {#each months as [month, changes], i}
      {const count = $derived(changes.filter((change) => unread.has(change)).length)}
      <details open={i < 2}>
        <summary class="sticky top-0 cursor-pointer bg-surface py-2 font-semibold">
          {month} {#if count}<span class="ml-1 text-xs font-medium text-accent">{count} new</span>{/if}
        </summary>
        <ul class="mb-2 list-disc space-y-2 pl-5 pr-2">
          {#each changes as change}
            {const isNew = $derived(unread.has(change))}
            <li class={['wrap-anywhere first-letter:uppercase', isNew ? 'font-medium text-accent' : 'marker:text-muted']}>
              {#if source}
                <a class="hover:text-accent hover:underline" href="{source}/commit/{change.id}" target="_blank">{change.subject}</a>
              {:else}
                {change.subject}
              {/if}
              {#if isNew}<span class="ml-1 rounded bg-accent/10 px-1.5 py-0.5 text-xs">New</span>{/if}
            </li>
          {/each}
        </ul>
      </details>
    {:else}
      <p class="py-3 text-muted">This build has no commit history.</p>
    {/each}
  </div>
  <footer class="flex items-center justify-between gap-2 pt-3 text-xs text-muted">
    SnugRack {import.meta.env.VERSION}
    <a class="inline-flex items-center gap-1 hover:text-ink" href="licenses.txt" target="_blank">Licenses <ExternalLink size={14} /></a>
  </footer>
</dialog>
