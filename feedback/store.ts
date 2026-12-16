// Feedback notes in .feedback/: one JSON file each, a screenshot of each spot it's pinned to, and the device models
// their documents hold, once each, so a note's document opens again as it was. The dev server writes them as the
// user pins notes; the MCP server reads them and writes the agent's replies.

import { existsSync } from 'node:fs';
import { mkdir, readdir, readFile, rename, rm, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import type { Doc, Selection } from '../ui/studio.svelte.ts';
import type { Camera, Layer, Probe, Section } from '../ui/viewport/viewer.ts';
import type { Source } from './trace.ts';

/** Where the notes are: elsewhere for a trial of these tools themselves, away from the user's. */
export const DIR = resolve(process.env.SNUGRACK_FEEDBACK ?? join(import.meta.dirname, '..', '.feedback'));
const MODELS = join(DIR, 'models');

type Turn = { who: 'user' | 'agent'; text: string; at: string };

/** How the view showed the rack: from where, and what of it (see `view` in `Viewport.svelte`). */
export type View = { camera: Camera; hidden: Layer[]; explode: number; cut: '' | Section['axis']; at: number };

/**
 * A spot on a part or a device (see `Probe`): which, named, and the view it was pinned in. On a part also what it's
 * made of there, nearest first; whether the part showed finished, or as built still, every edge sharp; and on an
 * edge, why the finisher left it sharp, if it's one it leaves. A device is only where it is: it has none of those.
 */
export type Spot = Probe & { part: Probe['part'] & { name: string }; sources?: Source[]; finished?: boolean; why?: string; view: View };

export type Note = {
  id: string;
  status: 'open' | 'resolved';
  /** The user's note first, then replies either way. */
  thread: Turn[];
  /** The spots on parts and devices it's about: none for a note on the interface, or on nothing in particular. */
  spots: Spot[];
  /** An element of the interface: the component and line that rendered it, and what it says. */
  ui?: { file?: string; line?: number; column?: number; selector: string; text: string };
  /** The app as the user saw it: the open document, what was selected, the view, and how designing it went. */
  page: { doc: Doc; selection: Selection; view: View; status: unknown };
};

/** A note's screenshots: one of each of its spots, as it was pinned, or one of the page for a note without. */
export const shot = (id: string, n = 0) => join(DIR, n ? `${id}.${n + 1}.png` : `${id}.png`);

export async function list(): Promise<Note[]> {
  const files = await readdir(DIR).catch(() => [] as string[]);
  const notes = await Promise.all(files.filter((f) => f.endsWith('.json')).map((f) => get(f.slice(0, -5))));
  return notes.sort((a, b) => Number(a.id) - Number(b.id));
}

export async function get(id: string): Promise<Note> {
  const note = JSON.parse(await readFile(join(DIR, `${id}.json`), 'utf8'));
  // A note from before notes had several spots has the one, as its `model`, or none.
  return { spots: note.model ? [note.model] : [], ...note };
}

/** Store a new note with its screenshots, numbered after the last one. */
export async function create(note: Omit<Note, 'id' | 'status'>, pngs: Buffer[]): Promise<Note> {
  await mkdir(DIR, { recursive: true });
  const ids = (await readdir(DIR)).filter((file) => /^\d+\.json$/.test(file)).map((file) => Number(file.slice(0, -5)));
  for (let n = Math.max(0, ...ids) + 1; ; n++) {
    const id = String(n).padStart(3, '0');
    const stored: Note = { ...note, id, status: 'open' };
    // Two tabs may have picked the same number. Claim it before writing any screenshots and publish last.
    const pending = join(DIR, `${id}.pending`);
    const path = join(DIR, `${id}.json`);
    try {
      await writeFile(pending, JSON.stringify(stored, null, 2), { flag: 'wx' });
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code === 'EEXIST') continue;
      throw e;
    }
    if (existsSync(path)) {
      await rm(pending);
      continue;
    }
    try {
      await Promise.all(pngs.map((png, i) => writeFile(shot(id, i), png)));
      await rename(pending, path);
      return stored;
    } catch (e) {
      await rm(pending, { force: true });
      throw e;
    }
  }
}

export type Change = { say?: Omit<Turn, 'at'>; text?: string; spots?: Spot[]; status?: Note['status'] };

/** Add to a note's thread, rewrite what the user said, pin it to more spots, with a screenshot of each, or open or
 *  resolve it. */
export async function update(id: string, change: Change, pngs: Buffer[] = []): Promise<Note> {
  const note = await get(id);
  if (change.say) note.thread.push({ ...change.say, at: new Date().toISOString() });
  if (change.text) note.thread[0].text = change.text;
  if (change.spots) {
    await Promise.all(pngs.map((png, n) => writeFile(shot(id, note.spots.length + n), png)));
    note.spots.push(...change.spots);
  }
  if (change.status) note.status = change.status;
  await save(note);
  return note;
}

/** Remove a note and its screenshots, and the models no note's document holds any more. */
export async function remove(id: string): Promise<void> {
  const { spots } = await get(id);
  await rm(join(DIR, `${id}.json`));
  for (let n = 0; n < Math.max(spots.length, 1); n++) await rm(shot(id, n), { force: true });
  const held = new Set((await list()).flatMap((n) => Object.keys(n.page.doc.models)));
  for (const kept of await models()) if (!held.has(kept)) await rm(model(kept));
}

const save = (note: Note) => writeFile(join(DIR, `${note.id}.json`), JSON.stringify(note, null, 2));

/** The device models kept, by their id in the documents that hold them. */
export const models = () => readdir(MODELS).catch(() => [] as string[]);

export const model = (id: string) => join(MODELS, id);

export async function keep(id: string, file: Buffer): Promise<void> {
  await mkdir(MODELS, { recursive: true });
  await writeFile(model(id), file);
}
