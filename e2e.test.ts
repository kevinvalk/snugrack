// End to end in a real browser: build a two-panel rack through the UI, with two devices side by side
// in the first panel and a hole through the second, export every part and check each STL prints well: a
// watertight surface, little overhang in the orientation it comes in, and its weight. Screenshots of
// the views we care about land in test-results/ for a human to look at. A generated stand-in plays the
// device; your own models get a rack of their own, one per panel:
//
//   npm run e2e
//   SNUGRACK_MODELS=fixtures/a.glb,fixtures/b.stl npm run e2e

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { after, suite, test } from 'node:test';
import { unzipSync, zipSync } from 'fflate';
import { OcctKernel } from 'occt-wasm';
import { chromium, type Page, type Route } from 'playwright';
import { preview } from 'vite';
import { changelog } from './version.ts';

const server = await preview({ build: { outDir: 'target/e2e/dist' }, preview: { port: 4174, strictPort: true }, logLevel: 'silent' });
const browser = await chromium.launch();
// What an earlier run left would pass for this one's.
await rm('test-results', { recursive: true, force: true });
await mkdir('test-results', { recursive: true });
/** PrusaSlicer, if it's here: set PRUSASLICER to point at it elsewhere. */
const SLICER = process.env.PRUSASLICER ?? '/Applications/PrusaSlicer.app/Contents/MacOS/PrusaSlicer';
const slicerData = process.env.PRUSASLICER || existsSync(SLICER) ? await mkdtemp(join(tmpdir(), 'snugrack-slicer-')) : null;
after(async () => {
  await browser.close();
  await new Promise((done) => server.httpServer.close(done));
  if (slicerData) await rm(slicerData, { recursive: true });
});

// PrusaSlicer runs synchronously and would block the other test.
suite('SnugRack', { concurrency: slicerData ? 1 : 2 }, () => {
  test('the version opens the changes and remembers what we read', { timeout: 120_000 }, async () => {
    const page = await open();
    const version = page.getByRole('button', { name: /What’s new in SnugRack/ });
    const dialog = page.getByRole('dialog', { name: 'What’s new' });
    const { commits, source } = changelog;
    if (source) assert.equal(await page.getByRole('link', { name: 'View source on GitHub' }).getAttribute('href'), source);
    await version.click();
    assert.equal(await dialog.getByRole('link', { name: 'Licenses' }).getAttribute('href'), 'licenses.txt');
    const months = [...new Set(commits.map((c) => c.month))];
    assert.deepEqual(await dialog.locator('summary').allInnerTexts(), months);
    assert.deepEqual(await dialog.locator('details[open] summary').allInnerTexts(), months.slice(0, 2));
    if (source) assert.equal(await dialog.locator('li a').count(), commits.length);
    const bounds = await dialog.boundingBox();
    for (const month of months.slice(0, 2)) await dialog.locator('summary').filter({ hasText: month }).click();
    assert.deepEqual(await dialog.boundingBox(), bounds);
    if (commits.length > 1) {
      assert.equal(await page.evaluate(() => localStorage.getItem('snugrack.changes')), commits[0].id);
      await page.evaluate((id) => localStorage.setItem('snugrack.changes', id), commits[1].id);
      await page.reload();
      await version.click();
      await dialog.getByText('1 new since you last checked').waitFor();
      assert.equal(await dialog.getByText('New', { exact: true }).count(), 1);
      await page.screenshot({ path: 'test-results/changes.png' });
      const month = dialog.locator('summary').first();
      await month.click();
      assert.ok(await month.getByText('1 new').isVisible());
      await page.keyboard.press('Escape');
      await page.waitForFunction((id) => localStorage.getItem('snugrack.changes') === id, commits[0].id);
      await page.setViewportSize({ width: 320, height: 680 });
      await page.emulateMedia({ colorScheme: 'dark' });
      await version.click();
      assert.equal(await dialog.getByText(/since you last checked/).count(), 0);
      assert.equal(await dialog.getByText('New', { exact: true }).count(), 0);
      await page.screenshot({ path: 'test-results/changes-phone.png' });
    }
    await page.close();
  });

  test('the header stays one row while the design status comes and goes', { timeout: 120_000 }, async () => {
    const page = await open();
    const header = page.locator('header');
    for (const width of [320, 1280, 1200]) {
      await page.setViewportSize({ width, height: 720 });
      const design = await header.getByRole('button', { name: 'Design again' }).boundingBox();
      const download = await header.getByRole('button', { name: 'Export parts' }).boundingBox();
      assert.ok(design && download);
      assert.equal(design.y, download.y);
      assert.ok((await header.boundingBox())!.height < 2 * design.height);
    }
    const viewport = page.getByRole('main');
    const bounds = await viewport.boundingBox();
    await designed(page, () => header.getByRole('button', { name: 'Design again' }).click());
    await viewport.getByText(/^Designed in/).evaluate((el) => el.getAnimations().forEach((a) => a.finish()));
    assert.deepEqual(await viewport.boundingBox(), bounds);
    await page.close();
  });

  test('a two-panel rack exports closed parts', { timeout: 180_000 }, async () => {
    const errors: string[] = [];
    const page = await open((page) => {
      page.on('pageerror', (e) => errors.push(e.message));
      page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
    });
    const nav = page.getByRole('navigation');
    const view = page.getByRole('img', { name: '3D view of the rack' });
    const panel = page.getByRole('complementary', { name: 'Properties' });
    // Next to the logo, the version: when the commit it was built from was made.
    assert.match(oneLine(await page.locator('header').getByTitle(/^Version/).textContent()), /^\d{4}\.\d{2}\.\d{2}\.\d{4}$/);
    // The walls, air and cage clearance this test is measured for, whatever the defaults are.
    await designed(page, () => panel.getByLabel(/^Walls/).fill('1.6'));
    await designed(page, () => panel.getByLabel(/^Air under device/).fill('2'));
    await designed(page, () => panel.getByLabel(/^Cage\s+mm/).fill('0.25'));
    // Tongues bent out no further than the cage we import as a device later leaves room for in a 1U panel.
    await designed(page, () => panel.getByLabel(/^Tongue preload/).fill('1'));

    // A file that isn't a model says so until dismissed, with nothing to try again: the design is fine.
    await page.getByRole('button', { name: 'Add device' }).click();
    await page.locator('#add-0 input[type=file]').setInputFiles({ name: 'broken.glb', mimeType: 'model/gltf-binary', buffer: Buffer.from('not a model') });
    const status = page.locator('[data-designs]');
    await status.getByText('Couldn’t read broken.glb').waitFor({ timeout: 5_000 });
    assert.equal(await status.getByRole('button', { name: 'Try again' }).count(), 0);
    await status.getByRole('button', { name: 'Dismiss' }).click();

    // Panel 1: an imported model.
    await importModel(page, 0, { name: 'device.glb', mimeType: 'model/gltf-binary', buffer: standInDevice() });

    // Next to it, and alone in panel 2: boxes, which are box-shaped at the front and so sit behind a lip.
    await addBox(page, 0);
    await designed(page, () => page.getByRole('button', { name: 'Add panel' }).click());
    await addBox(page, 1);
    await page.getByText('Behind a lip').waitFor({ timeout: 5_000 });

    // With the Hole tool, a click on a faceplate puts a hole there for the nearest device, straight through it: here in
    // panel 2's left ear, for its box.
    await nav.getByRole('button', { name: /^Rack/ }).click();
    const plate = Number(await panel.getByLabel(/^Faceplate\s+mm/).inputValue());
    await page.getByRole('button', { name: 'Front', exact: true }).click();
    const { width, height } = (await view.boundingBox())!;
    const spot = { x: width * 0.25, y: height * 0.54 }; // Between the two ribs on the back of the ear.
    const ear = async () => inspect(await download(page, /^Panel 2 · Left ear/));
    const before = await ear();
    await page.getByRole('button', { name: 'Hole', exact: true }).click();
    // A right click pans, and puts no hole.
    await view.click({ position: { x: width * 0.3, y: height * 0.53 }, button: 'right' });
    assert.equal(await nav.getByRole('button', { name: /^Hole/ }).count(), 0);
    await designed(page, () => view.click({ position: spot }));
    await panel.getByRole('heading', { name: 'Hole 1' }).waitFor({ timeout: 5_000 });
    await page.getByRole('button', { name: 'Hole', exact: true }).click();
    const holed = await ear();
    // Lighter by a 10 mm hole through the plate, give or take its facets, and closed still.
    const hole = (Math.PI * 5 ** 2 * plate * 1.25) / 1000; // grams of PLA
    assert.ok(before.grams - holed.grams > 0.95 * hole && holed.leaks === 0, `${before.grams} g, then ${holed.grams} g`);
    const link = panel.getByRole('button', { name: 'Keep hole round' });
    assert.equal(await link.count(), 1);
    await editHole(page, 'Height', '12');
    assert.equal(await panel.getByLabel('Width').inputValue(), '12');
    await editHole(page, 'Width', '10');
    assert.equal(await panel.getByLabel('Height').inputValue(), '10');
    await link.click();
    await editHole(page, 'Width', '26');
    assert.equal(await link.getAttribute('aria-pressed'), 'false');
    assert.equal(oneLine(await nav.getByRole('button', { name: /^Hole 1/ }).textContent()), 'Hole 1 26 × 10 mm');
    const slot = await ear();
    const extra = (16 * 10 * plate * 1.25) / 1000;
    assert.ok(Math.abs(holed.grams - slot.grams - extra) < 0.01 && slot.leaks === 0, `${holed.grams} g, then ${slot.grams} g`);
    await panel.getByText('Position', { exact: true }).click();
    // Grab the slot beyond the original circle. It only designs again on release.
    const x = Number(await panel.getByLabel('X').inputValue());
    const [from, to] = [{ x: spot.x + 14, y: spot.y }, { x: spot.x + 26, y: spot.y }];
    const box = (await view.boundingBox())!;
    // A canceled drag must not move the hole when the next pointer is released.
    await page.mouse.move(box.x + from.x, box.y + from.y);
    await page.mouse.down();
    await page.mouse.move(box.x + to.x, box.y + to.y);
    await view.dispatchEvent('pointercancel', { pointerId: 1 });
    await page.mouse.up();
    assert.equal(Number(await panel.getByLabel('X').inputValue()), x);
    await page.mouse.move(box.x + from.x, box.y + from.y);
    await page.mouse.down();
    await page.mouse.move(box.x + to.x, box.y + to.y, { steps: 4 });
    assert.equal(Number(await panel.getByLabel('X').inputValue()), x);
    await designed(page, () => page.mouse.up());
    const moved = Number(await panel.getByLabel('X').inputValue());
    assert.ok(moved > x + 2, `${x} to ${moved}`);
    await panel.getByRole('heading', { name: 'Hole 1' }).waitFor({ timeout: 5_000 });
    await page.screenshot({ path: 'test-results/hole.png' });
    await editHole(page, 'Width', '10');
    assert.equal(await link.getAttribute('aria-pressed'), 'true');

    // A click on nothing selects the rack.
    await view.click({ position: { x: width * 0.98, y: height * 0.5 } });
    assert.equal(oneLine(await nav.locator('[aria-current=true]').textContent()), 'Rack 19″');

    // New panels spread their devices out, the same room in every gap; packed to the left, the gaps
    // between the devices close and the spare width goes to the right end.
    await nav.getByRole('button', { name: /^Panel 1/ }).click();
    const gaps = async () => (await page.getByText(/^Gaps/).textContent())!.match(/[\d.]+/g)!.map(Number);
    const spread = await gaps();
    assert.ok(spread.length === 3 && spread.every((g) => g === spread[0] && g > 0), spread.join(' · '));
    await designed(page, () => page.getByText('Left', { exact: true }).click());
    const packed = await gaps();
    assert.ok(packed[0] === 0 && packed[1] === 0 && packed[2] > spread[2], packed.join(' · '));
    await panel.screenshot({ path: 'test-results/panel-left.png' });
    await designed(page, () => page.getByText('Spread', { exact: true }).click());
    assert.deepEqual(await gaps(), spread);
    await panel.screenshot({ path: 'test-results/panel-spread.png' });

    // An emptied number field keeps its last value while the user retypes, so the design still works.
    await nav.getByRole('button', { name: /^Rack/ }).click();
    await panel.screenshot({ path: 'test-results/rack-panel.png' });
    await page.getByLabel(/^Nest/).fill('');
    await designed(page, () => page.getByRole('button', { name: 'Design again' }).click());

    // The rack's name is the page's title.
    await page.getByLabel('Rack name').fill('Lab rack');
    assert.equal(await page.title(), 'Lab rack · SnugRack');

    await page.getByRole('button', { name: 'Iso' }).click();
    await page.screenshot({ path: 'test-results/rack.png' });
    await headers(page, 'header');
    await measure(page, 'measure');

    const files = await exportParts(page, 'rack');
    // Per device a faceplate piece and a cage, per panel two ears, and a clip per joint: three in panel 1, two in panel 2.
    assert.equal(Object.keys(files).filter((name) => name.endsWith('.stl')).length, 15, Object.keys(files).join(', '));

    // The rounds on either side of a 1.6 mm wall nearly meet. Measuring sharp edges alone misses a smaller radius.
    using kernel = await OcctKernel.init();
    const part = kernel.importStep(new TextDecoder().decode(files['panel-2-cage-box.step']));
    const radii = kernel.getSubShapes(part, 'face').map((f) => kernel.getFaceCylinderData(f)?.radius ?? 0);
    assert.ok(radii.filter((r) => r > 0.78 && r < 0.8).length >= 4, 'expected paired rounds just under 0.8 mm');

    // Views a human should look at: the latch from behind, the parts slid off their devices and then
    // the joints between the pieces of a panel apart, and sections through the nest and cage.
    await page.getByRole('button', { name: 'Back', exact: true }).click();
    for (const [explode, name] of [['0.66', 'exploded-out'], ['1', 'exploded']]) {
      await page.getByLabel('Explode').fill(explode);
      await page.screenshot({ path: `test-results/${name}.png` });
    }
    await page.getByRole('button', { name: 'Top' }).click();
    await page.screenshot({ path: 'test-results/exploded-top.png' });
    await page.getByLabel('Explode').fill('0');
    for (const [cut, angle, at, name] of [
      ['Plan cut', 'Top', '0.75', 'plan-section'],
      ['Side cut', 'Side', '0.4', 'side-section'],
    ]) {
      await page.getByLabel('Section', { exact: true }).selectOption({ label: cut });
      await page.getByLabel('Section position').fill(at);
      await page.getByRole('button', { name: angle, exact: true }).click();
      await page.screenshot({ path: `test-results/${name}.png` });
    }
    // A click picks what the section leaves in view, not the box it cut away in front of it.
    await view.click({ position: { x: width * 0.45, y: height * 0.46 } });
    assert.equal(oneLine(await nav.locator('[aria-current=true]').textContent()), 'device');

    // A drag that ends outside the layout is over: a drop after it moves nothing, as the layout below shows.
    const device = nav.getByRole('button', { name: 'device', exact: true });
    await device.dispatchEvent('dragstart');
    await device.dispatchEvent('dragend');
    await nav.getByRole('listitem').last().dispatchEvent('drop');

    // The rack survives a reload from localStorage and IndexedDB, even with missing or empty settings.
    await page.evaluate(() => {
      const doc = JSON.parse(localStorage.getItem('snugrack.doc')!);
      doc.project.fit.preload = null;
      delete doc.project.fit.rail;
      localStorage.setItem('snugrack.doc', JSON.stringify(doc));
    });
    await page.emulateMedia({ colorScheme: 'dark' });
    await page.reload();
    await designed(page);
    assert.equal(await page.title(), 'Lab rack · SnugRack');
    await nav.getByRole('button', { name: /^Rack/ }).click();
    // A setting that isn't its default says so and goes back on its own; a section's go back together, after asking,
    // and then there's nothing to put back.
    const preload = page.getByLabel(/^Tongue preload/);
    assert.equal(await panel.getByLabel(/^Rail clearance/).inputValue(), '2');
    const fallback = await preload.inputValue();
    const back = panel.getByRole('button', { name: `Put Tongue preload back to ${fallback} mm` });
    assert.equal(await back.count(), 0);
    const other = String(Number(fallback) + 1);
    await preload.fill(other);
    await designed(page, () => preload.press('Tab'));
    await designed(page, () => back.click());
    assert.equal(await preload.inputValue(), fallback);
    const reset = panel.locator('section', { has: page.getByRole('heading', { name: 'Fit' }) }).getByRole('button', { name: 'Reset' });
    await preload.fill(other);
    await designed(page, () => preload.press('Tab'));
    page.once('dialog', (dialog) => dialog.accept());
    await designed(page, () => reset.click());
    assert.equal(await preload.inputValue(), fallback);
    assert.ok(await reset.isDisabled());
    // Back to what this test is measured for.
    await designed(page, () => panel.getByLabel(/^Cage\s+mm/).fill('0.25'));
    await designed(page, () => preload.fill('1'));
    const tree = await nav.getByRole('button').allTextContents();
    assert.deepEqual(tree.map(oneLine).filter(Boolean), [
      'Rack 19″',
      'Panel 1 1U',
      'device',
      'Box',
      'Add device',
      'Panel 2 1U',
      'Box',
      'Hole 1 ⌀ 10 mm',
      'Add device',
      'Add panel',
      'Add rack device',
    ]);
    await page.screenshot({ path: 'test-results/rack-dark.png' });
    await headers(page, 'header-dark');

    // Light picked over the system's dark stays picked after a reload, from the first paint; Shift-click follows the
    // system again.
    const background = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
    const dark = await background();
    await page.getByRole('button', { name: 'Switch to light mode' }).click();
    const light = await background();
    assert.notEqual(light, dark);
    await page.reload();
    assert.equal(await background(), light);
    await designed(page);
    await page.locator('header').screenshot({ path: 'test-results/header-picked-light.png' });
    await page.getByRole('button', { name: 'Switch to dark mode' }).click({ modifiers: ['Shift'] });
    assert.equal(await background(), dark);
    assert.equal(await page.evaluate(() => localStorage.getItem('snugrack.scheme')), null);

    // Any shape will do as a device: one of the cages we just made, as an STL.
    await designed(page, () => page.getByRole('button', { name: 'Add panel' }).click());
    await importModel(page, 2, { name: 'cage.stl', mimeType: 'model/stl', buffer: Buffer.from(files['panel-2-cage-box.stl']) });
    // It comes in as STLs usually do, Z up, lying on what was its back as printed: too tall, it's left out and shows
    // beside the rack. Its front faces up, so from the top, framed, we click through its open front onto the middle strut
    // of its back, which faces the same way, and set it against the faceplate.
    await page.getByRole('button', { name: 'Top' }).click();
    await page.getByRole('button', { name: 'Set front' }).click();
    await designed(page, () => view.click({ position: { x: width * 0.43, y: height / 2 } }));
    await page.getByRole('button', { name: 'Set front' }).click();
    // With its tongues printed bent out, it fits a 1U panel only without air under it, and held closer.
    for (const [label, value] of [['Air under device', '0'], ['Cage clearance', '0.2']]) {
      await panel.getByLabel(label).fill(value);
      await designed(page, () => panel.getByLabel(label).press('Tab'));
    }

    // A cage is as tall as a 1U panel allows, so the collar has no room round the latch's tongues.
    const warned = await problems(page);
    assert.deepEqual(warned.map((p) => /^Panel 3.*Not latched: the cage, its collar and the latch need/.test(p.trim())), [true], warned.join('\n'));
    // Its text can be selected and copied, and a button of its own selects what it's about, whose parts show it.
    const problem = page.getByRole('listitem').filter({ hasText: 'Not latched' });
    await problem.getByText(/Not latched/).click({ clickCount: 3 });
    assert.match(await page.evaluate(() => getSelection()!.toString()), /Not latched/);
    await problem.getByRole('button', { name: 'Select it' }).click();
    await panel.getByText('Device in panel 3').waitFor({ timeout: 5_000 });
    await page.screenshot({ path: 'test-results/warned.png' });

    // A length measured on one device can calibrate that device, not whichever is selected next.
    await device.click();
    for (const layer of ['Faceplates', 'Cages']) await page.getByRole('button', { name: layer }).click();
    await page.getByRole('button', { name: 'Front', exact: true }).click();
    await page.getByRole('button', { name: 'Measure' }).click();
    for (const x of [0.45, 0.55]) await view.click({ position: { x: width * x, y: height / 2 }, modifiers: ['Shift'] });
    await panel.getByText('Measured').waitFor({ timeout: 5_000 });
    await nav.getByRole('button', { name: /^cage/ }).click();
    await panel.getByText('Use Measure').waitFor({ timeout: 5_000 });
    assert.equal(await panel.getByText('Measured').count(), 0);

    // A device on its own rack ears goes in beside the panels, in as many units as it's tall, with nothing printed.
    const parts = (await page.locator('#export button').allTextContents()).length;
    await page.getByRole('button', { name: 'Add rack device' }).click();
    await designed(page, () => page.locator('#add-rack').getByRole('button', { name: 'New box' }).click());
    await panel.getByLabel('Name').fill('Switch');
    for (const [label, size] of [['Width', '440'], ['Height', '43.7'], ['Depth', '250']]) {
      await panel.getByLabel(label).fill(size);
      await designed(page, () => panel.getByLabel(label).press('Tab'));
    }
    await nav.getByRole('button', { name: 'Switch 1U' }).waitFor({ timeout: 5_000 });
    assert.equal((await page.locator('#export button').allTextContents()).length, parts);
    await panel.getByRole('heading', { name: 'Rack device' }).waitFor({ timeout: 5_000 });
    await panel.screenshot({ path: 'test-results/rack-device-panel.png' });
    await page.getByRole('button', { name: 'Iso' }).click();
    await page.screenshot({ path: 'test-results/rack-device.png' });
    // It moves between the panels, which keep their numbers and their parts' names.
    await designed(page, () => panel.getByRole('button', { name: 'Move up' }).click());
    const order = async () => (await nav.getByRole('button', { name: /^(Panel|Switch)/ }).allTextContents()).map(oneLine);
    assert.deepEqual(await order(), ['Panel 1 1U', 'Panel 2 1U', 'Switch 1U', 'Panel 3 1U']);
    assert.ok((await page.locator('#export button').allTextContents()).some((t) => t.startsWith('Panel 3 · Cage')));
    // Dragged into a panel, it's a device in it; dragged out between panels, on its own rack ears again.
    const rackDevice = nav.getByRole('button', { name: /^Switch/ });
    await designed(page, () => rackDevice.dragTo(nav.getByRole('button', { name: 'Add device' }).nth(2)));
    assert.deepEqual(await order(), ['Panel 1 1U', 'Panel 2 1U', 'Panel 3 1U', 'Switch']);
    await designed(page, () => rackDevice.dragTo(nav.getByRole('button', { name: 'Add panel' }), { targetPosition: { x: 20, y: 2 } }));
    assert.deepEqual(await order(), ['Panel 1 1U', 'Panel 2 1U', 'Panel 3 1U', 'Switch 1U']);
    // The keyboard does what dragging does: Place moves it into a panel or out of one, Move left along it, and the arrow
    // keys walk the layout, selecting as they go.
    await rackDevice.click();
    await designed(page, () => panel.getByLabel('Place').selectOption({ label: 'In panel 3' }));
    await designed(page, () => panel.getByRole('button', { name: 'Move left' }).click());
    const devices = async () => (await nav.getByRole('button', { name: /^(cage|Switch)/ }).allTextContents()).map(oneLine);
    assert.deepEqual(await devices(), ['Switch', 'cage']);
    await panel.screenshot({ path: 'test-results/device-panel.png' });
    await rackDevice.focus();
    await page.keyboard.press('ArrowDown');
    assert.equal(oneLine(await nav.locator('[aria-current=true]').textContent()), 'cage');
    await page.keyboard.press('ArrowUp');
    await designed(page, () => panel.getByLabel('Place').selectOption({ label: 'On rack ears' }));
    assert.deepEqual(await order(), ['Panel 1 1U', 'Panel 2 1U', 'Panel 3 1U', 'Switch 1U']);
    // The layout removes things too, with the Delete key or the button that shows on hover, and the focus stays in it.
    await nav.getByRole('button', { name: /^Hole 1/ }).focus();
    await designed(page, () => page.keyboard.press('Delete'));
    assert.equal(await nav.getByRole('button', { name: /^Hole/ }).count(), 0);
    await rackDevice.hover();
    await nav.screenshot({ path: 'test-results/layout-remove.png' });
    await designed(page, () => nav.getByRole('button', { name: 'Remove Switch' }).click());
    assert.deepEqual(await order(), ['Panel 1 1U', 'Panel 2 1U', 'Panel 3 1U']);
    assert.ok(await nav.evaluate((el) => el.contains(document.activeElement)));
    assert.deepEqual(errors, []);
    await page.close();
  });

  test('a device from the library', { timeout: 120_000 }, async () => {
    // We never reach a maker's site: the first download fails, the one tried again gets the stand-in.
    let tries = 0;
    const page = await open((page) => page.route('**/*.glb', (route) => (tries++ ? route.fulfill({ body: standInDevice() }) : route.abort())));
    await page.getByRole('button', { name: 'Add device' }).click();
    await page.getByRole('button', { name: 'From library…' }).click();
    const library = page.getByRole('dialog', { name: 'Device library' });
    await library.getByRole('searchbox').fill('ucg fiber');
    await library.getByRole('button', { name: /^Cloud Gateway Fiber/ }).click();
    await library.getByText('Couldn’t download UCG-Fiber').waitFor({ timeout: 5_000 });
    await library.screenshot({ path: 'test-results/library.png' });
    await designed(page, () => library.getByRole('button', { name: 'Try again' }).click());
    assert.ok(await library.isHidden());
    await page.getByRole('navigation').getByRole('button', { name: /^UCG-Fiber\b/ }).waitFor({ timeout: 5_000 });
    assert.equal(tries, 2);
    // It faces the way the library says, as the UCG-Fiber's model does: the stand-in's 100 mm side is its front now.
    await page.getByText(/^Size/).getByText('100.0 × 30.0 × 150.0').waitFor({ timeout: 5_000 });
    await page.close();
  });

  async function saveRack(page: Page, name?: string) {
    const [file] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Save rack', exact: true }).click()]);
    if (name) assert.equal(file.suggestedFilename(), name);
    return readFile((await file.path())!);
  }

  test('a rack keeps unreadable files even when an older model has the same id', { timeout: 120_000 }, async () => {
    const page = await open();
    await importModel(page, 0, { name: 'device.glb', mimeType: 'model/gltf-binary', buffer: standInDevice() });
    const doc = await page.evaluate(() => JSON.parse(localStorage.getItem('snugrack.doc')!));
    const [id] = doc.project.rows[0].devices;
    doc.models.other = { ...doc.models[id], name: 'Other' };
    const files = { [`models/${id}`]: Uint8Array.of(1, 2), 'models/other': Uint8Array.of(3, 4) };
    const buffer = Buffer.from(zipSync({ 'rack.json': Buffer.from(JSON.stringify(doc)), ...files }));
    page.on('dialog', (dialog) => dialog.accept());
    await designed(page, () => page.getByLabel('Open rack…').setInputFiles({ name: 'changed.snugrack', mimeType: 'application/zip', buffer }));
    assert.match((await problems(page)).join('\n'), /device: .*unreadable/);
    await page.reload();
    await designed(page);
    const { 'rack.json': _, ...saved } = unzipSync(await saveRack(page));
    assert.deepEqual(saved, files);

    // The next archive names the same models but includes neither file. Even a reload must leave both missing.
    const incomplete = Buffer.from(zipSync({ 'rack.json': Buffer.from(JSON.stringify(doc)) }));
    await designed(page, () => page.getByLabel('Open rack…').setInputFiles({ name: 'missing.snugrack', mimeType: 'application/zip', buffer: incomplete }));
    assert.deepEqual(Object.keys(unzipSync(await saveRack(page))), ['rack.json']);
    await page.reload();
    await designed(page);
    assert.deepEqual(Object.keys(unzipSync(await saveRack(page))), ['rack.json']);
    await page.close();
  });

  test('a first visit previews the bundled rack while its models download', { timeout: 120_000 }, async () => {
    // Only the maker distributes the models. Keep their requests pending so we see the first design.
    const files = unzipSync(await readFile('target/e2e/dist/example.snugrack'));
    assert.deepEqual(Object.keys(files), ['rack.json']);
    const held = Promise.withResolvers<void>();
    const page = await open(async (page) => {
      await page.unroute('**/example.snugrack');
      await page.route('**/*.glb', (route) => held.promise.then(() => route.abort()));
    });
    const status = page.locator('[data-designs]');
    assert.equal(await page.getByLabel('Rack name').inputValue(), JSON.parse(Buffer.from(files['rack.json']).toString()).name);
    assert.match(await status.innerText(), /Downloading/);
    assert.deepEqual(await problems(page), []);
    assert.ok(await page.getByRole('button', { name: 'Export parts' }).isDisabled());

    held.resolve();
    await status.getByRole('button', { name: 'Try again' }).waitFor();
    await status.getByText(/^Downloading/).waitFor({ state: 'hidden' });
    assert.match((await problems(page)).join('\n'), /couldn’t download/i);
    await page.setViewportSize({ width: 390, height: 844 });
    assert.ok(await page.evaluate(() => document.body.scrollWidth <= innerWidth));
    await page.getByRole('button', { name: 'Export parts' }).click();
    await page.getByRole('button', { name: /^Available parts/ }).waitFor();
    await page.close();
  });

  test('a rack saved as a file opens again, in place of another, and as the example', { timeout: 180_000 }, async () => {
    // We never reach a maker's site: a library model downloads as the stand-in.
    const page = await open((page) => page.route('**/*.glb', (route) => route.fulfill({ body: standInDevice() })));
    const items = async (page: Page) => (await page.getByRole('navigation').locator('[data-node]').allTextContents()).map(oneLine);

    // A full store must not report a successful save. The edit can be retried without retyping.
    await page.evaluate(() => {
      const save = Storage.prototype.setItem;
      Storage.prototype.setItem = function () {
        Storage.prototype.setItem = save;
        throw new DOMException('Full', 'QuotaExceededError');
      };
    });
    await page.getByLabel('Rack name').fill('Lab rack');
    await page.getByText('Not saved in this browser').waitFor({ timeout: 5000 });
    await page.getByRole('button', { name: 'Retry save' }).click();
    assert.equal(await page.evaluate(() => JSON.parse(localStorage.getItem('snugrack.doc')!).name), 'Lab rack');
    await importModel(page, 0, { name: 'device.glb', mimeType: 'model/gltf-binary', buffer: standInDevice() });
    await addBox(page, 0);
    await designed(page, () => page.getByRole('button', { name: 'Add panel' }).click());
    await page.getByRole('button', { name: 'Add device' }).nth(1).click();
    await page.getByRole('button', { name: 'From library…' }).click();
    await page.getByRole('searchbox').fill('ucg fiber');
    await designed(page, () => page.getByRole('button', { name: /^Cloud Gateway Fiber/ }).click());
    const rack = await items(page);
    assert.deepEqual(rack, ['Rack 19″', 'Panel 1 1U', 'device', 'Box', 'Panel 2 1U', 'UCG-Fiber']);
    assert.deepEqual(await problems(page), []);

    // The imported model goes in the file, the library's only by its link.
    const saved = await saveRack(page, 'lab-rack.snugrack');
    const { 'rack.json': json, ...files } = unzipSync(saved);
    const { models } = JSON.parse(Buffer.from(json).toString());
    const id = (name: string) => Object.keys(models).find((id) => models[id].name === name);
    assert.deepEqual(Object.keys(files), [`models/${id('device')}`]);
    assert.match(models[id('UCG-Fiber')!].link, /^https:\/\/.*\.glb$/);

    // New rack asks first: dismissed, the rack stays; accepted, an empty one takes its place.
    const asked: string[] = [];
    let answer: 'accept' | 'dismiss' = 'dismiss';
    page.on('dialog', (dialog) => (asked.push(dialog.message()), dialog[answer]()));
    const rackAction = async (page: Page, name: string) => {
      await page.getByRole('navigation').getByRole('button', { name: /^Rack/ }).hover();
      await page.getByRole('navigation').getByRole('button', { name }).click();
    };
    await rackAction(page, 'New rack');
    assert.deepEqual(await items(page), rack);
    // A file still being read when this rack goes away must never report a failure on the next one.
    await page.evaluate(() => {
      const read = File.prototype.arrayBuffer;
      File.prototype.arrayBuffer = () => new Promise((_, reject) => {
        File.prototype.arrayBuffer = read;
        window.addEventListener('late', () => reject(new Error('Read failed')), { once: true });
      });
    });
    await page.getByRole('button', { name: 'Add device' }).first().click();
    await page.locator('#add-0 input[type=file]').setInputFiles({ name: 'late.glb', mimeType: 'model/gltf-binary', buffer: standInDevice() });
    answer = 'accept';
    await designed(page, () => rackAction(page, 'New rack'));
    await page.evaluate(() => window.dispatchEvent(new Event('late')));
    assert.equal(await page.getByText(/Couldn’t read late/).count(), 0);
    assert.deepEqual(await items(page), ['Rack 19″', 'Panel 1 1U']);
    assert.equal(await page.getByLabel('Rack name').inputValue(), 'My rack');

    // Opened, it asks too, and is back, and what went wrong before is over: here, a file that isn't a rack.
    await page.getByLabel('Open rack…').setInputFiles({ name: 'notes.snugrack', mimeType: 'application/zip', buffer: Buffer.from('not a rack') });
    await page.locator('[data-designs]').getByText('Couldn’t open notes.snugrack').waitFor({ timeout: 5_000 });
    // A real archive with an unreadable project must not replace the open rack or its autosave.
    const broken = JSON.parse(Buffer.from(json).toString());
    broken.project.rows[0].align = 'sideways';
    const buffer = Buffer.from(zipSync({ 'rack.json': Buffer.from(JSON.stringify(broken)) }));
    await page.getByLabel('Open rack…').setInputFiles({ name: 'broken.snugrack', mimeType: 'application/zip', buffer });
    await page.getByText('Couldn’t open broken.snugrack').waitFor({ timeout: 5_000 });
    assert.equal(await page.getByLabel('Rack name').inputValue(), 'My rack');
    assert.equal(await page.evaluate(() => JSON.parse(localStorage.getItem('snugrack.doc')!).name), 'My rack');
    await designed(page, () => page.getByLabel('Open rack…').setInputFiles({ name: 'lab-rack.snugrack', mimeType: 'application/zip', buffer: saved }));
    assert.equal(await page.getByText('Couldn’t open').count(), 0);
    assert.deepEqual(asked, [
      'Throw away this rack and start an empty one? This can’t be undone.',
      'Throw away this rack and start an empty one? This can’t be undone.',
      'Throw away this rack and open “Lab rack”? This can’t be undone.',
    ]);
    assert.deepEqual(await items(page), rack);
    assert.equal(await page.getByLabel('Rack name').inputValue(), 'Lab rack');
    assert.deepEqual(await problems(page), []);

    // A rack's file may be anyone's: a link in it that isn't https is never followed, which leaves its model missing,
    // and a model file of none of its models doesn't stay.
    const unsafe = JSON.parse(Buffer.from(json).toString().replaceAll(id('UCG-Fiber')!, 'unsafe'));
    unsafe.models.unsafe.link = 'http://example.test/ucg.glb';
    const crafted = zipSync({ 'rack.json': Buffer.from(JSON.stringify(unsafe)), ...files, 'models/stray': Buffer.from('stray') });
    const requested: string[] = [];
    page.on('request', (request) => requested.push(request.url()));
    await designed(page, () => page.getByLabel('Open rack…').setInputFiles({ name: 'unsafe.snugrack', mimeType: 'application/zip', buffer: Buffer.from(crafted) }));
    const missing = await problems(page);
    assert.ok(missing.some((p) => /UCG-Fiber: This device’s model is gone/.test(p)), missing.join('\n'));
    assert.deepEqual(requested.filter((url) => url.startsWith('http://example.test')), []);
    const stored = await page.evaluate(
      () =>
        new Promise<IDBValidKey[]>((done) => {
          indexedDB.open('keyval-store').onsuccess = (e) => {
            const keys = (e.target as IDBOpenDBRequest).result.transaction('keyval').objectStore('keyval').getAllKeys();
            keys.onsuccess = () => done(keys.result);
          };
        }),
    );
    assert.ok(!stored.includes('stray'), stored.join(', '));
    // Removed devices stay available to add again until explicitly forgotten. The file then leaves the rack.
    await page.getByRole('navigation').getByRole('button', { name: 'device', exact: true }).click();
    await designed(page, () => page.getByRole('button', { name: 'Remove from panel' }).click());
    await page.getByRole('button', { name: 'Add device' }).first().click();
    const menu = page.locator('#add-0');
    await menu.getByRole('button', { name: 'device', exact: true }).waitFor({ timeout: 5000 });
    await menu.getByRole('button', { name: 'Forget device' }).click();
    assert.equal(await menu.getByRole('button', { name: 'device', exact: true }).count(), 0);
    assert.deepEqual(Object.keys(unzipSync(await saveRack(page))), ['rack.json']);
    // A damaged autosave survives a failed start. Only an explicit reset replaces it.
    await page.evaluate(() => localStorage.setItem('snugrack.doc', '{'));
    await page.reload();
    await page.getByText('Couldn’t open the saved rack').waitFor({ timeout: 5000 });
    const reset = page.getByRole('button', { name: 'New rack' });
    answer = 'dismiss';
    await Promise.all([page.waitForEvent('dialog', { timeout: 5000 }), reset.click()]);
    assert.equal(await page.evaluate(() => localStorage.getItem('snugrack.doc')), '{');
    answer = 'accept';
    await designed(page, () => reset.click());
    assert.deepEqual(await items(page), ['Rack 19″', 'Panel 1 1U']);
    // A failed download mustn't leave Try again tied to the same failed worker.
    await page.route('**/snugrack_bg-*.wasm', (route) => route.abort(), { times: 1 });
    await page.reload();
    await page.getByText('Couldn’t load the design engine').waitFor({ timeout: 5000 });
    assert.equal(await reset.count(), 0);
    await designed(page, () => page.getByRole('button', { name: 'Try again' }).click({ timeout: 5000 }));
    assert.deepEqual(await items(page), ['Rack 19″', 'Panel 1 1U']);
    await page.close();

    // As the example, a first visit opens it: in a browser of its own, which has none of its models but from the file,
    // and downloads the library's from its link as the rack shows. The first download is held till New rack has
    // replaced the rack, and fails then, which the new rack never hears of. Opened again, from Open example, the example
    // downloads it again: that fails, and works when tried again.
    let tries = 0;
    let hold!: (route: Route) => void;
    const held = new Promise<Route>((done) => (hold = done));
    const visit = await open(async (page) => {
      await page.route('**/*.glb', (route) => {
        const n = tries++;
        return n === 0 ? hold(route) : n === 1 ? route.abort() : route.fulfill({ body: standInDevice() });
      });
      await page.route('**/example.snugrack', (route) => route.fulfill({ body: saved }));
      page.on('dialog', (dialog) => dialog.accept());
    });
    assert.equal(await visit.getByLabel('Rack name').inputValue(), 'Lab rack');
    assert.deepEqual(await items(visit), rack);
    const status = visit.locator('[data-designs]');
    const route = await held;
    const downloading = status.getByText('Downloading a model');
    await downloading.waitFor({ timeout: 5_000 });
    await designed(visit, () => rackAction(visit, 'New rack'));
    // Once it's no longer downloading, its failure has been handled, whichever rack it was handled for.
    await route.abort();
    await downloading.waitFor({ state: 'hidden', timeout: 5_000 });
    assert.equal(await status.getByText('Couldn’t download').count(), 0);
    assert.deepEqual(await items(visit), ['Rack 19″', 'Panel 1 1U']);

    await designed(visit, () => rackAction(visit, 'Open example'));
    assert.deepEqual(await items(visit), rack);
    assert.equal(await visit.getByLabel('Rack name').inputValue(), 'Lab rack');
    await status.getByText('Couldn’t download UCG-Fiber').waitFor({ timeout: 5_000 });
    await visit.getByRole('main').screenshot({ path: 'test-results/example-failed.png' });
    await designed(visit, () => status.getByRole('button', { name: 'Try again' }).click());
    assert.deepEqual(await problems(visit), []);
    assert.equal(tries, 3);
    await visit.getByRole('navigation').getByRole('button', { name: /^Rack/ }).hover();
    await visit.screenshot({ path: 'test-results/example.png' });
    await visit.close();

    // A read can fail even when writes work. Opening the example must leave any existing autosave alone.
    const blocked = await open(async (page) => {
      await page.route('**/example.snugrack', (route) => route.fulfill({ body: saved }));
      await page.route('**/*.glb', (route) => route.fulfill({ body: standInDevice() }));
      await page.addInitScript(() => {
        localStorage.setItem('snugrack.doc', 'keep me');
        const read = Storage.prototype.getItem;
        Storage.prototype.getItem = function (key) {
          if (key !== 'snugrack.doc') return read.call(this, key);
          Storage.prototype.getItem = read;
          throw new DOMException('Storage blocked', 'SecurityError');
        };
        Object.defineProperty(window, 'indexedDB', { get() { throw new DOMException('Storage blocked', 'SecurityError'); } });
      });
    });
    assert.deepEqual(await items(blocked), rack);
    await blocked.getByText('Not saved in this browser').waitFor({ timeout: 5000 });
    await blocked.getByLabel('Rack name').fill('Temporary');
    assert.equal(await blocked.evaluate(() => localStorage.getItem('snugrack.doc')), 'keep me');
    const { 'rack.json': _, ...kept } = unzipSync(await saveRack(blocked));
    assert.deepEqual(kept, files);
    await blocked.close();
  });

  test('a power supply behind a blank faceplate', { timeout: 180_000 }, async () => {
    const page = await open();
    await addBox(page, 0);
    await designed(page, () => page.getByLabel('Blank faceplate').check());
    await page.getByText(/^Front/).getByText('Behind a blank faceplate').waitFor({ timeout: 5_000 });
    assert.equal(await page.getByLabel('Room in front').inputValue(), '30');
    // A rack saved when a blank faceplate's room was in front only, as `room`, opens with it there.
    await page.evaluate(() => {
      const doc = JSON.parse(localStorage.getItem('snugrack.doc')!);
      doc.project.blanks = doc.project.blanks.map(({ model }: { model: string }) => ({ model, room: 25 }));
      localStorage.setItem('snugrack.doc', JSON.stringify(doc));
    });
    await page.reload();
    await designed(page);
    await page.getByRole('button', { name: 'Box', exact: true }).click();
    for (const [room, mm] of [['in front', '25'], ['behind', '0'], ['left', '0'], ['right', '0']]) assert.equal(await page.getByLabel(`Room ${room}`).inputValue(), mm);
    assert.ok(await page.getByText(/^Held by/).isHidden());
    // With room behind it too: seen from the side, cut near its end, the device its room behind the faceplate and the
    // shoulders behind it, in the cage's floor and ceiling; and from behind, the posts on the faceplate it sits against.
    await designed(page, () => page.getByLabel('Room behind').fill('20'));
    assert.deepEqual(await problems(page), []);
    await exportParts(page, 'blank');
    await page.getByLabel('Section', { exact: true }).selectOption({ label: 'Side cut' });
    await page.getByLabel('Section position').fill('0.305');
    await page.getByRole('button', { name: 'Side', exact: true }).click();
    await page.screenshot({ path: 'test-results/blank-section.png' });
    await page.getByLabel('Section', { exact: true }).selectOption({ label: 'No section' });
    for (const hidden of ['Devices', 'Cages']) await page.getByRole('button', { name: hidden, exact: true }).click();
    await page.getByRole('button', { name: 'Back', exact: true }).click();
    await page.screenshot({ path: 'test-results/blank-posts.png' });
    for (const shown of ['Devices', 'Cages']) await page.getByRole('button', { name: shown, exact: true }).click();
    await page.getByRole('button', { name: 'Iso' }).click();
    await page.screenshot({ path: 'test-results/blank.png' });
    // One added as a power supply lies against the faceplate, with room at both ends, here more on its right for what's
    // spare of its cable: seen from above, cut through the middle, the steps its ends stand against.
    await designed(page, () => page.getByRole('button', { name: 'Remove from panel' }).click());
    await page.getByRole('button', { name: 'Add device' }).first().click();
    await designed(page, () => page.locator('#add-0').getByRole('button', { name: 'New power supply' }).click());
    for (const [room, mm] of [['in front', '0'], ['behind', '0'], ['left', '40'], ['right', '40']]) assert.equal(await page.getByLabel(`Room ${room}`).inputValue(), mm);
    await designed(page, () => page.getByLabel('Room left').fill('20'));
    await designed(page, () => page.getByLabel('Room right').fill('60'));
    assert.deepEqual(await problems(page), []);
    await exportParts(page, 'supply');
    await page.screenshot({ path: 'test-results/supply.png' });
    await page.getByLabel('Section', { exact: true }).selectOption({ label: 'Plan cut' });
    await page.getByRole('button', { name: 'Top', exact: true }).click();
    await page.screenshot({ path: 'test-results/supply-section.png' });
    await page.getByLabel('Section', { exact: true }).selectOption({ label: 'Depth cut' });
    await page.getByRole('button', { name: 'Back', exact: true }).click();
    await page.screenshot({ path: 'test-results/supply-back.png' });

    // Set front on a box swaps its sizes, the least turn: seen from the side, framed, the side we click goes against
    // the faceplate, its depth across now. That leaves its top too narrow for the latch's tongues, which run across it.
    // Set front again, it's as it was.
    const panel = page.getByRole('complementary', { name: 'Properties' });
    const sizes = () => Promise.all(['Width', 'Height', 'Depth'].map((label) => panel.getByLabel(label).inputValue()));
    const side = async () => {
      await page.getByRole('button', { name: 'Side', exact: true }).click();
      await designed(page, () => page.getByRole('img', { name: '3D view of the rack' }).click());
    };
    await page.getByLabel('Section', { exact: true }).selectOption({ label: 'No section' });
    await page.getByRole('button', { name: 'Set front' }).click();
    await side();
    assert.deepEqual(await sizes(), ['60', '30', '150']);
    assert.deepEqual((await problems(page)).map((p) => /Not latched: the latch’s tongues need/.test(p)), [true]);
    await page.getByRole('button', { name: 'Iso' }).click();
    await page.screenshot({ path: 'test-results/supply-turned.png' });
    await side();
    assert.deepEqual(await sizes(), ['150', '30', '60']);
    assert.deepEqual(await problems(page), []);
    await page.close();
  });

  test('adding a panel preserves a measurement on an unchanged device', { timeout: 120_000 }, async () => {
    const page = await open();
    await addBox(page, 0);
    for (const name of ['Front', 'Faceplates', 'Cages', 'Measure']) await page.getByRole('button', { name, exact: true }).click();
    const view = page.getByRole('img', { name: '3D view of the rack' });
    const { width, height } = (await view.boundingBox())!;
    for (const x of [0.45, 0.55]) await view.click({ position: { x: width * x, y: height / 2 }, modifiers: ['Shift'] });
    const ruler = page.getByRole('status', { name: 'Measurement' });
    const reading = await ruler.innerText();
    assert.match(reading, /\d mm/);
    await designed(page, () => page.getByRole('button', { name: 'Add panel' }).click());
    await addBox(page, 1);
    assert.equal(await ruler.innerText(), reading);
    await page.close();
  });

  test('a cable hole warns at the owning device, including every copy and the exported cut', { timeout: 120_000 }, async () => {
    const page = await open();
    await addBox(page, 0);
    await page.evaluate(() => {
      const rack = JSON.parse(localStorage.getItem('snugrack.doc')!);
      const row = rack.project.rows[0];
      rack.project.rows.push(row);
      rack.project.holes = [{ model: row.devices[0], x: 71, y: 36, diameter: 12 }];
      localStorage.setItem('snugrack.doc', JSON.stringify(rack));
    });
    await page.reload();
    await designed(page);
    const warnings = page.getByRole('listitem').filter({ hasText: /cuts a latch catch/ });
    assert.equal(await warnings.count(), 2);
    await warnings.last().getByRole('button', { name: 'Select it' }).click();
    const panel = page.getByRole('complementary');
    assert.match(await panel.innerText(), /both copies/);
    assert.equal(await panel.getByLabel('Width').inputValue(), '12');
    assert.equal(await panel.getByLabel('Height').inputValue(), '12');
    const files = unzipSync(await download(page, /^All parts/));
    assert.match(Buffer.from(files['settings.txt']).toString(), /Panel 2, Box: Cable hole 1 cuts a latch catch/);
    const position = panel.getByText('Position', { exact: true });
    const x = panel.getByLabel('X position');
    assert.equal(await x.isVisible(), false);
    await position.click();
    await editHole(page, 'Y position', '100');
    assert.equal((await problems(page)).filter((p) => p.includes('misses the faceplate')).length, 2);
    await editHole(page, 'X position', '220');
    await editHole(page, 'Y position', '15');
    // The cut touches the rail. Changing Y leaves the requested X for when a smaller hole fits.
    assert.equal(await x.inputValue(), '219.425');
    assert.doesNotMatch(await panel.innerText(), /Shifted to X/);
    assert.deepEqual(await problems(page), []);
    await panel.getByRole('button', { name: 'Keep hole round' }).click();
    await editHole(page, 'Height', '24');
    await page.reload();
    await designed(page);
    const slots = page.getByRole('button', { name: 'Hole 1 12 × 24 mm' });
    assert.equal(await slots.count(), 2);
    await slots.first().click();
    const link = panel.getByRole('button', { name: 'Keep hole round' });
    assert.equal(await link.getAttribute('aria-pressed'), 'false');
    await page.screenshot({ path: 'test-results/slot.png' });
    await designed(page, () => link.click());
    assert.equal(await panel.getByLabel('Height').inputValue(), '12');
    assert.equal(await link.getAttribute('aria-pressed'), 'true');
    await position.click();
    assert.equal(await x.inputValue(), '219.425');
    // Focusing X commits the new width. Its design must not replace what we start typing.
    await panel.getByLabel('Width').fill('10');
    await designed(page, () => x.fill('90'));
    assert.equal(await x.inputValue(), '90');
    await x.press('Escape');
    assert.equal(await x.inputValue(), '220');
    await page.close();
  });

  test('an unfinished dimension never changes the saved box and the ZIP names excluded devices', { timeout: 120_000 }, async () => {
    const page = await open();
    await addBox(page, 0);
    await addBox(page, 0);
    const panel = page.getByRole('complementary');
    const height = panel.getByLabel(/^Height/).first();
    const saved = () => page.evaluate(() => {
      const rack = JSON.parse(localStorage.getItem('snugrack.doc')!);
      return rack.models[rack.project.rows[0].devices[1]].box[1];
    });
    const original = await saved();
    await height.fill('74');
    assert.equal(await saved(), original);
    await height.press('Escape');
    assert.equal(await height.inputValue(), String(original));
    await height.fill('-1');
    await height.press('Tab');
    assert.equal(await height.inputValue(), String(original));
    await panel.getByLabel('Name', { exact: true }).fill('Tower');
    await height.fill('74');
    await designed(page, () => height.press('Enter'));
    assert.equal(await saved(), 74);
    const warning = page.getByRole('listitem').filter({ hasText: /Tower.*Left out/ });
    await warning.getByRole('button', { name: 'Dismiss' }).click();
    const files = unzipSync(await download(page, /^Available parts/));
    assert.match(Buffer.from(files['settings.txt']).toString(), /Tower.*Left out:.*height/);
    assert.ok(Object.keys(files).some((name) => name.endsWith('.stl')));
    assert.ok(!Object.keys(files).some((name) => name.includes('tower')));
    await page.close();
  });

  test('finished parts have their edges rounded, or sharp as built', { timeout: 120_000 }, async () => {
    const page = await open((page) => page.addInitScript(() => {
      window.Worker = class extends Worker {
        constructor(url: string | URL, options?: WorkerOptions) {
          super(url, options);
          this.addEventListener('message', ({ data }) => {
            if (data.value?.step) document.body.dataset.step = 'written';
          });
        }
      };
    }));
    await addBox(page, 0);
    const bytes = await download(page, /· Cage/);
    const round = inspect(bytes, 55);
    if (slicerData) {
      const file = join(slicerData, 'vent.stl');
      await writeFile(file, bytes);
      const { vent, latch } = spans(toolpaths(file), round.zmax);
      // Toolpaths can run a fraction of a nozzle past the nominal roof on each side.
      assert.ok(vent.mm > 16 && vent.mm <= 19 && vent.supported, JSON.stringify(vent));
      assert.ok(latch.mm > 20 && latch.supported && latch.z > vent.z, JSON.stringify(latch));
    }
    await page.getByRole('navigation').getByRole('button', { name: /^Rack/ }).click();
    await designed(page, () => page.getByLabel('Round edges').uncheck());
    const sharp = inspect(await download(page, /· Cage/), 55);
    assert.equal(await page.locator('body').getAttribute('data-step'), null);
    // A STEP writer failure leaves the requested STLs intact and a retry can supply the missing files.
    await page.evaluate(() => {
      const send = Worker.prototype.postMessage;
      Worker.prototype.postMessage = function (message, options?: Transferable[] | StructuredSerializeOptions) {
        if (!message.step) return send.call(this, message, Array.isArray(options) ? { transfer: options } : options);
        Worker.prototype.postMessage = send;
        queueMicrotask(() => this.dispatchEvent(new MessageEvent('message', { data: { call: message.call, ok: false, error: 'STEP failed' } })));
      };
    });
    const partial = unzipSync(await download(page, /^All parts/));
    assert.match(Buffer.from(partial['settings.txt']).toString(), /only an STL/);
    const retry = unzipSync(await download(page, /^All parts/));
    const names = Object.keys(partial).filter((name) => name.endsWith('.stl'));
    assert.ok(names.some((name) => !partial[name.replace(/stl$/, 'step')]));
    for (const name of names) {
      assert.deepEqual(retry[name], partial[name]);
      assert.ok(retry[name.replace(/stl$/, 'step')]);
    }
    // Rounding takes material off the corners that stand out, and most of what's sharp.
    assert.ok(round.leaks === 0 && sharp.leaks === 0);
    assert.ok(round.grams < sharp.grams, `${round.grams} g rounded, ${sharp.grams} g sharp`);
    assert.ok(round.lower < sharp.lower / 2, `${round.lower} mm sharp at the bottoms of the vents`);
    assert.ok(round.upper > 0.9 * sharp.upper, `${round.upper} mm sharp at the tops of the vents`);
    // The two long corners at the ties have room for a small round. Missing them adds 48.8 mm.
    assert.ok(round.sharp < 340, `${round.sharp} mm sharp`);
    assert.ok(round.sharp < sharp.sharp / 2, `${round.sharp.toFixed(0)} mm sharp rounded, ${sharp.sharp.toFixed(0)} mm without`);
    await page.close();
  });

  test('an export is of the rack as it was, finished, whatever changes while it waits', { timeout: 120_000 }, async () => {
    const page = await open((page) => page.addInitScript(() => {
      // Hold the finish jobs until the next design is on screen, even on a fast machine.
      const send = Worker.prototype.postMessage;
      const held: (() => void)[] = [];
      Worker.prototype.postMessage = function (message, options?: Transferable[] | StructuredSerializeOptions) {
        const post = () => send.call(this, message, Array.isArray(options) ? { transfer: options } : options);
        if ('skip' in message) held.push(post);
        else post();
      };
      window.addEventListener('release', () => {
        Worker.prototype.postMessage = send;
        held.forEach((send) => send());
      });
    }));
    await addBox(page, 0);
    await page.getByRole('navigation').getByRole('button', { name: /^Rack/ }).click();
    // Asked for while its parts are being rounded, then rounding off: the design that follows wants none of that work.
    await page.getByRole('button', { name: 'Export parts' }).click();
    const file = page.waitForEvent('download');
    await page.getByRole('button', { name: /^All parts/ }).click();
    assert.ok(await page.getByText(/Finishing \d/).isVisible(), 'the parts were finished before the rack changed: nothing raced');
    await page.getByLabel('Rack name').fill('Different rack');
    await designed(page, () => page.getByLabel('Round edges').uncheck());
    await page.evaluate(() => window.dispatchEvent(new Event('release')));
    const { 'settings.txt': settings, ...files } = unzipSync(await readFile((await (await file).path())!));
    assert.match(Buffer.from(settings).toString(), /^My rack,/);
    assert.match(Buffer.from(settings).toString(), /"round": true/);
    for (const name of Object.keys(files)) assert.ok(name.replace(/stl$/, 'step') in files, `${name} has no STEP file`);
    assert.equal(await page.getByText(/couldn’t be finished/).count(), 0);
    await page.close();
  });

  test('a device with its own settings', { timeout: 120_000 }, async () => {
    const page = await open();
    await addBox(page, 0);
    const code = () => page.getByRole('img', { name: /Pairing code/ }).innerText().then((text) => text.replace(/\s/g, ''));
    const panel = () => page.getByRole('img', { name: /Panel code/ }).innerText().then((text) => text.replace(/\s/g, ''));
    const original = await code();
    const group = await panel();
    assert.match(original, /^[A-Z]{2}\d{2}$/);
    assert.match(group, /^[A-Z]\d$/);
    const air = page.getByLabel('Air under device').first();
    const project = async () => (await page.evaluate(() => JSON.parse(localStorage.getItem('snugrack.doc')!))).project;
    // Empty, showing the project's, until it has its own.
    assert.equal(await air.inputValue(), '');
    assert.equal(await air.getAttribute('placeholder'), String((await project()).build.air));
    await designed(page, () => air.fill('0'));
    const changed = await code();
    assert.notEqual(changed, original);
    const files = unzipSync(await download(page, /^All parts/));
    const record = Buffer.from(files['settings.txt']).toString();
    const stamp = /Cage · Box · ([A-Z]{2}\d{2}) · Joint [a-f0-9]{16} · Panel code ([A-Z]\d) · Faceplate [a-f0-9]{16}/.exec(record);
    assert.equal(stamp?.[1], changed);
    assert.equal(stamp?.[2], await panel());
    assert.deepEqual(await download(page, /· Cage/), Buffer.from(files['panel-1-cage-box.stl']));
    await page.waitForFunction(() => JSON.parse(localStorage.getItem('snugrack.doc')!).project.overrides.length === 1);
    assert.deepEqual((await project()).overrides.map((o: { air: number }) => o.air), [0]);
    // Its walls closed too; with no air of its own any more, it still has that.
    await designed(page, () => page.getByLabel('Open cage walls').selectOption({ label: 'No' }));
    assert.equal(await code(), changed);
    await designed(page, () => air.fill(''));
    assert.equal(await code(), original);
    assert.equal(await panel(), group);
    await page.waitForFunction(() => JSON.parse(localStorage.getItem('snugrack.doc')!).project.overrides[0]?.air === null);
    assert.deepEqual((await project()).overrides.map((o: { vents: boolean }) => o.vents), [false]);
    await page.screenshot({ path: 'test-results/own-settings.png' });
    await designed(page, () => page.getByLabel('Open cage walls').selectOption({ index: 0 }));
    assert.equal(await code(), original);
    await page.waitForFunction(() => JSON.parse(localStorage.getItem('snugrack.doc')!).project.overrides.length === 0);

    // Compare across panels, then find the first cage by the code on the print.
    await designed(page, () => page.getByRole('button', { name: 'Add panel' }).click());
    await addBox(page, 1);
    assert.equal(await panel(), group);
    await page.getByText('Compare joints (1)').click();
    const first = page.getByRole('complementary').getByRole('button', { name: /Panel 1 · Cage · Box/ });
    assert.match(await first.innerText(), /Same joint/);
    const width = page.getByRole('complementary').getByLabel('Width');
    await width.fill('200.2');
    await designed(page, () => width.press('Tab'));
    assert.notEqual(await code(), original);
    assert.notEqual(await panel(), group);
    assert.match(await first.innerText(), /0\.11 mm difference/);
    await page.getByRole('complementary').screenshot({ path: 'test-results/compare-joints.png' });
    await first.click();
    assert.equal(await code(), original);
    await page.getByRole('navigation').getByRole('button', { name: /^Rack/ }).click();
    await page.getByText('Find a panel or pairing code').click();
    const search = page.getByRole('searchbox', { name: 'Panel or pairing code' });
    await page.getByRole('complementary').screenshot({ path: 'test-results/pairing-codes.png' });
    await search.fill(group.toLowerCase());
    assert.ok(await first.isVisible());
    assert.equal(await page.getByRole('complementary').getByRole('button', { name: /Panel 2 · Cage/ }).count(), 0);
    await search.fill(`${group} ${original}`);
    assert.ok(await first.isVisible());
    await search.fill('OO');
    assert.ok(await page.getByText('No matching code in this rack.').isVisible());
    await search.fill(original.slice(0, 2).toLowerCase() + ' ' + original.slice(2));
    assert.equal(await page.getByRole('complementary').getByRole('button', { name: /Panel 2 · Cage · Box/ }).count(), 0);
    await first.click();
    assert.equal(await code(), original);
    await page.close();
  });

  test('machined rack ears export as STEP with the case as datum', { timeout: 120_000 }, async () => {
    const page = await open();
    const panel = page.getByRole('complementary');
    await designed(page, () => panel.getByRole('combobox', { name: 'Width' }).selectOption({ label: 'Custom' }));
    await designed(page, () => panel.getByLabel('Rail opening').fill('338.02'));
    await page.getByRole('button', { name: 'Add rack device' }).click();
    const menu = page.locator('#add-rack');
    const model = process.env.SNUGRACK_MODELS?.split(',').find((path) => basename(path) === 'USW-Pro-Max-16-PoE.glb');
    if (model) await designed(page, () => menu.locator('input[type=file]').setInputFiles(model));
    else {
      await designed(page, () => menu.getByRole('button', { name: 'New box' }).click());
      await panel.getByLabel('Name').fill('USW-Pro-Max-16-PoE');
      await panel.getByLabel('Width').fill('325.14');
      await designed(page, () => panel.getByLabel('Width').press('Tab'));
    }
    const enable = panel.getByLabel('Generate rack ears');
    const change = async (label: string, value: string) => {
      const input = panel.getByLabel(label);
      await input.fill(value);
      await input.press('Tab');
    };
    const seat = panel.getByLabel('Screw seat');
    const pads = panel.locator('summary').filter({ hasText: 'Recess pad' });
    assert.ok(!await enable.isChecked());
    await designed(page, () => enable.check());
    assert.deepEqual(await problems(page), []);
    await page.screenshot({ path: 'test-results/machined-ears.png' });
    await pads.click();
    assert.match(oneLine(await panel.innerText()), /Pad start 21\.90 mm/);
    const files = unzipSync(await download(page, /^All parts/));
    const left = 'rack-device-1-left-ear-usw-pro-max-16-poe.step';
    const right = left.replace('left', 'right');
    assert.deepEqual(Object.keys(files).sort(), [left, right, 'settings.txt']);
    assert.match(Buffer.from(files['settings.txt']).toString(), /338\.02 mm opening with 352\.27 mm/);
    assert.deepEqual(files[left], files[right]);
    assert.deepEqual(await download(page, /Left ear/), Buffer.from(files[left]));
    using kernel = await OcctKernel.init();
    const ear = kernel.importStep(Buffer.from(files[right]).toString());
    assert.ok(kernel.isValid(ear));
    assert.equal(kernel.getSubShapes(ear, 'solid').length, 1);
    const box = kernel.getBoundingBox(ear);
    assert.ok(Math.abs(box.xmax - 59) < 0.001 && Math.abs(box.zmin + 2) < 0.001 && Math.abs(box.zmax - 25.44) < 0.001);
    const checkPad = (part: typeof ear, depth: number, inset: number) => {
      const below = kernel.translate(kernel.makeBox(62, 50, 3), -1, -25, -3 - depth);
      const island = kernel.getBoundingBox(kernel.common(part, below));
      assert.ok(Math.abs(island.xmin - 21.9) < 0.001 && Math.abs(island.xmax - 56.9) < 0.001);
      assert.ok(Math.abs(island.ymin + 6.5 - inset) < 0.001 && Math.abs(island.ymax - 6.5 + inset) < 0.001);
    };
    checkPad(ear, 1.99, 0);
    const slot = (r: number, travel: number) => Math.PI * r ** 2 + 2 * r * travel;
    const angle = 3 * (59 + box.zmax - 3) + 2.5 ** 2 * (1 - Math.PI / 4);
    const corner = 3 * 1.5 ** 2 * (1 - Math.PI / 4);
    const pad = 2 * (35 * 13 - (4 - Math.PI) * 3 ** 2);
    const cone = Math.PI * (4.2 - 2.25) / 3 * (4.2 ** 2 + 4.2 * 2.25 + 2.25 ** 2);
    const removed = cone + Math.PI * 2.25 ** 2 * (5 - (4.2 - 2.25));
    // Both the flange and the arm end in a pair of R1.5 corners.
    const rear = kernel.translate(kernel.makeBox(2, 50, 5), 57.5, -25, -1);
    assert.ok(Math.abs(kernel.getVolume(kernel.common(ear, rear)) - (1.5 * 43.65 * 3 - 2 * corner)) < 0.001);
    const volume = angle * 43.65 + pad - 2 * (removed + 3 * slot(3.3, 3) + 2 * corner);
    assert.ok(Math.abs(kernel.getVolume(ear) - volume) < 0.001, `${kernel.getVolume(ear)} vs ${volume}`);
    const middle = kernel.translate(kernel.makeCylinder(1, 0.6), 39.4, 0, -0.7);
    assert.ok(kernel.getVolume(kernel.common(ear, middle)) > 1.88);
    const fdm = panel.getByLabel('Optimize for FDM');
    assert.ok(!await fdm.isChecked());
    await designed(page, () => fdm.check());
    assert.deepEqual(await problems(page), []);
    await page.reload();
    await designed(page);
    await page.getByRole('navigation').getByRole('button', { name: /USW-Pro/ }).click();
    assert.ok(await fdm.isChecked());
    await page.screenshot({ path: 'test-results/fdm-ears.png' });
    await pads.click();
    const printed = unzipSync(await download(page, /^All parts/));
    const stl = Buffer.from(printed[right.replace('.step', '.stl')]);
    assert.deepEqual(await download(page, /Right ear/), stl);
    if (slicerData) {
      const file = join(slicerData, 'fdm-ear.stl');
      await writeFile(file, stl);
      console.log(`Printed Pro Max ear${slice(file)}`);
    }
    const { leaks, zmin, zmax } = inspect(stl);
    assert.equal(leaks, 0);
    assert.ok(zmin === 0 && Math.abs(zmax - 43.65) < 0.001);
    const reinforced = kernel.importStep(Buffer.from(printed[right]).toString());
    assert.ok(kernel.isValid(reinforced));
    assert.equal(kernel.getSubShapes(reinforced, 'solid').length, 1);
    for (const depth of [0.1, 1, 1.99]) checkPad(reinforced, depth, depth);
    const reach = box.zmax - 19 - 3 - 0.25;
    for (const y of [-20, 20]) {
      const slice = kernel.translate(kernel.makeBox(1, 0.1, 12), 40, y, -1);
      assert.ok(Math.abs(kernel.getBoundingBox(kernel.common(reinforced, slice)).zmax - 3 - reach) < 0.001);
    }
    // Each pad chamfer removes a 2 × 2 triangle along the 29 mm straight, plus a wedge at each R3 corner.
    const wedge = 8 ** 1.5 / 3 - (9 * Math.acos(1 / 3) - Math.sqrt(8)) / 2;
    const chamfer = (reach ** 2 / 2 - 2.5 ** 2 * (1 - Math.PI / 4)) * 43.65;
    // Subtract the tapered rib's overlap with the corner and the rounding at the back.
    const rib = reach * ((3 + reach / 2) * 56 - 3 * reach / 2 - reach ** 2 / 3 - corner / 3);
    const expected = volume + chamfer + 2 * (rib - 29 * 2 - 2 * wedge);
    assert.ok(Math.abs(kernel.getVolume(reinforced) - expected) < 0.001, String(kernel.getVolume(reinforced) - expected));
    await change('Pad width', '9');
    await panel.getByRole('alert').filter({ hasText: /9\.5 mm wide/ }).waitFor();
    assert.equal(await panel.getByLabel('Pad width').inputValue(), '13');
    await change('Pad length', '26');
    await panel.getByRole('alert').filter({ hasText: /span both holes/ }).waitFor();
    assert.equal(await panel.getByLabel('Pad length').inputValue(), '35');
    assert.deepEqual(await problems(page), []);
    await designed(page, () => fdm.uncheck());
    await designed(page, () => change('Pad width', '9'));
    await fdm.click();
    await panel.getByRole('alert').filter({ hasText: /9\.5 mm wide/ }).waitFor();
    assert.ok(!await fdm.isChecked());
    await designed(page, () => change('Pad width', '13'));
    await pads.click();
    await designed(page, () => seat.selectOption('flat'));
    const plain = kernel.importStep((await download(page, /Right ear/)).toString());
    assert.ok(Math.abs(kernel.getVolume(plain) - volume - 2 * (removed - 5 * Math.PI * 2.25 ** 2)) < 0.001);
    for (const x of [28.4, 50.4]) {
      const stock = kernel.translate(kernel.makeBox(8, 8, 4), x - 4, -4, -1.5);
      const bore = kernel.getBoundingBox(kernel.cut(stock, plain));
      assert.ok(Math.abs(bore.xmin - x + 2.25) < 0.001 && Math.abs(bore.xmax - x - 2.25) < 0.001);
      assert.ok(Math.abs(bore.ymin + 2.25) < 0.001 && Math.abs(bore.ymax - 2.25) < 0.001);
    }
    await designed(page, () => change('Head height', '4'));
    assert.deepEqual(await problems(page), []);
    assert.equal(await panel.getByLabel('Thickness').inputValue(), '3');
    const fitted = unzipSync(await download(page, /^All parts/));
    const thin = kernel.importStep(Buffer.from(fitted[right]).toString());
    const arm = kernel.translate(kernel.makeBox(1, 1, 6), 15, 0, -1);
    const thickness = +kernel.getBoundingBox(kernel.common(thin, arm)).zmax.toFixed(2);
    assert.ok(thickness >= 2.18 && thickness <= 2.19);
    assert.ok((await panel.innerText()).includes(`${thickness} mm thick`));
    assert.ok(Buffer.from(fitted['settings.txt']).toString().includes(`"thickness": ${thickness},`));
    await change('Head height', '7');
    await panel.getByRole('alert').filter({ hasText: /clear the rail/ }).waitFor();
    assert.equal(await panel.getByLabel('Head height').inputValue(), '4');
    await page.screenshot({ path: 'test-results/machined-ears-fit.png' });
    await designed(page, () => seat.selectOption('countersunk'));
    assert.match(await panel.innerText(), /3 mm thick/);
    await panel.locator('summary').filter({ hasText: 'Device holes' }).click();
    await designed(page, () => change('Above center', '2'));
    assert.deepEqual(await problems(page), []);
    await page.getByLabel('Explode').fill('1');
    await page.getByRole('button', { name: 'Back', exact: true }).click();
    await page.screenshot({ path: 'test-results/machined-ears-back.png' });
    const pair = unzipSync(await download(page, /^All parts/));
    for (const [file, y] of [[left, -2], [right, 2]] as const) {
      const side = kernel.importStep(Buffer.from(pair[file]).toString());
      assert.ok(kernel.isValid(side));
      assert.ok(Math.abs(kernel.getVolume(side) - volume) < 0.001);
      for (const x of [28.4, 50.4]) {
        const plug = kernel.translate(kernel.makeCylinder(2.24, 7), x, y, -3);
        assert.equal(kernel.getSubShapes(kernel.common(side, plug), 'solid').length, 0);
      }
    }
    await designed(page, () => enable.uncheck());
    // A screw saved in a wider rack may no longer fit. Offer its measurement when switching seats fails.
    await page.evaluate(() => {
      const doc = JSON.parse(localStorage.getItem('snugrack.doc')!);
      doc.project.ears[0].head = 7;
      delete doc.project.ears[0].fdm;
      localStorage.setItem('snugrack.doc', JSON.stringify(doc));
    });
    await page.reload();
    await designed(page);
    await page.getByRole('navigation').getByRole('button', { name: /USW-Pro/ }).click();
    await designed(page, () => enable.check());
    assert.equal(await panel.getByLabel('Countersink').inputValue(), '8.4');
    await seat.selectOption('flat');
    await panel.getByRole('alert').filter({ hasText: /clear the rail/ }).waitFor();
    assert.equal(await seat.inputValue(), 'countersunk');
    assert.ok(await panel.getByLabel('Head height').isVisible());
    await designed(page, () => change('Head height', '3'));
    assert.equal(await seat.inputValue(), 'flat');
    await designed(page, () => seat.selectOption('countersunk'));
    await pads.click();
    await designed(page, () => change('Pad depth', '0'));
    const flat = kernel.importStep((await download(page, /Right ear/)).toString());
    assert.ok(kernel.isValid(flat) && Math.abs(kernel.getBoundingBox(flat).zmin) < 0.001);
    await page.setViewportSize({ width: 390, height: 844 });
    await page.getByRole('button', { name: 'Layout', exact: true }).click();
    assert.ok(await panel.isHidden());
    await page.getByRole('navigation').getByRole('button', { name: /USW-Pro/ }).click();
    assert.ok(await page.getByRole('navigation').isHidden());
    await seat.scrollIntoViewIfNeeded();
    await page.screenshot({ path: 'test-results/machined-ears-phone.png' });
    await page.getByRole('button', { name: /^Export / }).click();
    for (const area of [panel, page.locator('#export')]) {
      assert.ok(await area.evaluate((e) => e.scrollWidth <= e.clientWidth), `${area} clips the ear settings or STEP dimensions`);
    }
    // Keep custom pads and the original rail coverage, even in a rack from before we saved pad length.
    await page.evaluate(() => {
      const doc = JSON.parse(localStorage.getItem('snugrack.doc')!);
      delete doc.project.rails;
      const [ear] = doc.project.ears;
      delete ear.padLength;
      delete ear.padRadius;
      delete ear.flat;
      Object.assign(ear, { padWidth: 9.6, padDepth: 0.8, offset: 0, countersink: 0, head: 3 });
      localStorage.setItem('snugrack.doc', JSON.stringify(doc));
    });
    await page.reload();
    await designed(page);
    const old = kernel.importStep((await download(page, /Right ear/)).toString());
    const oldBox = kernel.getBoundingBox(old);
    assert.ok(kernel.isValid(old) && Math.abs(oldBox.xmax - 58) < 0.001 && Math.abs(oldBox.zmax - 22.315) < 0.001);
    assert.equal(kernel.getSubShapes(kernel.common(old, middle), 'solid').length, 0);

    // The first preset had two pads. The next had a shallow island with either screw seat.
    for (const [padLength, countersink] of [[0, 0], [34.6, 0], [34.6, 8.4]]) {
      await page.evaluate((pad) => {
        const doc = JSON.parse(localStorage.getItem('snugrack.doc')!);
        delete doc.project.ears[0].flat;
        Object.assign(doc.project.ears[0], pad);
        localStorage.setItem('snugrack.doc', JSON.stringify(doc));
      }, { padLength, padWidth: padLength ? 12.6 : 9.4, padRadius: padLength ? 3 : 0, padDepth: 0.8, countersink });
      await page.reload();
      await designed(page);
      const updated = kernel.importStep((await download(page, /Right ear/)).toString());
      assert.ok(kernel.getVolume(kernel.common(updated, middle)) > 1.88);
      assert.ok(Math.abs(kernel.getBoundingBox(updated).zmax - oldBox.zmax) < 0.001);
      const [saved] = await page.evaluate(() => JSON.parse(localStorage.getItem('snugrack.doc')!).project.ears);
      assert.deepEqual([saved.padLength, saved.padWidth, saved.padDepth, saved.padRadius, saved.flat, saved.countersink],
        [35, 13, 2, 3, countersink === 0, 8.4]);
    }
    // An older project can already have several conflicts. Fixing the first must expose the next.
    await page.evaluate(() => {
      const doc = JSON.parse(localStorage.getItem('snugrack.doc')!);
      Object.assign(doc.project.ears[0], { padWidth: 5, padLength: 26 });
      localStorage.setItem('snugrack.doc', JSON.stringify(doc));
    });
    await page.reload();
    await designed(page);
    await page.getByRole('navigation').getByRole('button', { name: /USW-Pro/ }).click();
    assert.match(await panel.innerText(), /No ears.*5\.5 mm wide/);
    await pads.click();
    await designed(page, () => change('Pad width', '13'));
    assert.match(await panel.innerText(), /No ears.*span both holes/);
    await designed(page, () => change('Pad length', '35'));
    assert.deepEqual(await problems(page), []);
    assert.match(await panel.innerText(), /3 mm thick/);
    await page.close();
  });

  test('the non-PoE Pro Max 16 shares its ears with the PoE model, the 24 has a flat four-hole pattern', async () => {
    const page = await open();
    const panel = page.getByRole('complementary');
    for (const [sku, padded] of [['USW-Pro-Max-16', true], ['USW-Pro-Max-24-PoE', false]] as const) {
      await page.getByRole('button', { name: 'Add rack device' }).click();
      await designed(page, () => page.locator('#add-rack').getByRole('button', { name: 'New box' }).click());
      await panel.getByLabel('Name').fill(sku);
      if (!padded) {
        for (const [label, value] of [['Width', '442.4'], ['Height', '43.7']]) {
          await panel.getByLabel(label).fill(value);
          await designed(page, () => panel.getByLabel(label).press('Tab'));
        }
      }
      await designed(page, () => panel.getByLabel('Generate rack ears').check());
      assert.equal(await panel.getByLabel('Pad width').count(), Number(padded), sku);
      const fdm = panel.getByLabel('Optimize for FDM');
      assert.ok(!await fdm.isChecked());
      if (padded) {
        assert.equal(await panel.getByLabel('Pad length').inputValue(), '35');
        await designed(page, () => fdm.check());
      }
      assert.deepEqual(await problems(page), []);
    }
    using kernel = await OcctKernel.init();
    const ear = kernel.importStep((await download(page, /Right ear.*24/)).toString());
    assert.ok(kernel.isValid(ear) && Math.abs(kernel.getBoundingBox(ear).zmin) < 0.001);
    for (const x of [17.5, 42.5]) {
      for (const y of [-12.5, 0, 12.5]) {
        const plug = kernel.translate(kernel.makeCylinder(2.2, 6), x, y, -1);
        assert.equal(kernel.getSubShapes(kernel.common(ear, plug), 'solid').length, y === 0 ? 1 : 0);
      }
    }
    await designed(page, () => panel.getByLabel('Optimize for FDM').check());
    assert.deepEqual(await problems(page), []);
    assert.equal(inspect(await download(page, /Right ear.*24/)).leaks, 0);
    await page.close();
  });

  test('custom rails keep the measured edges fixed and change coverage independently', async () => {
    const page = await open();
    const panel = page.getByRole('complementary');
    const mode = panel.getByRole('combobox', { name: 'Width', exact: true });
    const coverage = panel.getByLabel('Rail coverage');
    const width = panel.getByLabel('Rail width');
    const clearance = panel.getByLabel(/^Rail clearance/);
    assert.equal(await clearance.inputValue(), '2');
    assert.equal(await coverage.inputValue(), 'false');
    await designed(page, () => mode.selectOption({ label: 'Fit the devices' }));
    assert.equal(await coverage.inputValue(), 'true');
    await designed(page, () => mode.selectOption({ label: 'Custom' }));
    await designed(page, () => panel.getByLabel('Rail opening').fill('338'));
    await designed(page, () => width.fill('20'));
    assert.match(oneLine(await panel.innerText()), /Overall width 378\.00 mm Panel width 378\.00 mm/);
    await designed(page, () => coverage.selectOption({ label: 'Standard' }));
    await designed(page, () => panel.getByLabel('Measure between').selectOption({ label: 'Outside edges' }));
    assert.equal(Number(await panel.getByLabel('Overall width').inputValue()), 378);
    assert.match(oneLine(await panel.innerText()), /Rail opening 338\.00 mm Panel width 369\.75 mm/);
    await designed(page, () => panel.getByLabel('Overall width').fill('40'));
    assert.match((await problems(page)).join(' '), /opening between the rails/);
    await designed(page, () => panel.getByLabel('Overall width').fill('376'));
    assert.match(oneLine(await panel.innerText()), /Rail opening 336\.00 mm Panel width 367\.75 mm/);
    await designed(page, () => width.fill('10'));
    assert.match((await problems(page)).join(' '), /rails at least/);
    await designed(page, () => width.fill('19'));
    await designed(page, () => clearance.fill('1'));
    await page.reload();
    await designed(page);
    assert.equal(await clearance.inputValue(), '1');
    await clearance.scrollIntoViewIfNeeded();
    await panel.screenshot({ path: 'test-results/rail-clearance.png' });
    await designed(page, () => panel.getByRole('button', { name: 'Put Rail clearance back to 2 mm' }).click());
    assert.equal(await clearance.inputValue(), '2');
    assert.match(oneLine(await panel.innerText()), /Rail opening 338\.00 mm Panel width 369\.75 mm/);
    await designed(page, () => coverage.selectOption({ label: 'Full' }));
    await mode.scrollIntoViewIfNeeded();
    await page.screenshot({ path: 'test-results/rail-width.png' });
    await designed(page, () => mode.selectOption({ label: '10″' }));
    assert.equal(await coverage.inputValue(), 'false');
    await page.close();
  });

  test('rack rails span the panels and whole devices without adding parts', async () => {
    const page = await open();
    const panel = page.getByRole('complementary');
    const nav = page.getByRole('navigation');
    const rails = page.getByRole('button', { name: 'Rails', exact: true });
    assert.equal(await rails.getAttribute('aria-pressed'), 'true');
    await designed(page, () => panel.getByRole('combobox', { name: 'Width' }).selectOption({ label: '10″' }));
    await page.getByRole('button', { name: 'Add rack device' }).click();
    await designed(page, () => page.locator('#add-rack').getByRole('button', { name: 'New box' }).click());
    await panel.getByLabel('Height').fill('70');
    await designed(page, () => panel.getByLabel('Height').press('Tab'));
    await designed(page, () => nav.getByRole('button', { name: 'Add panel' }).click());
    await designed(page, () => panel.getByLabel('Height').fill('2'));
    assert.deepEqual(await problems(page), []);
    const count = await page.locator('#export button').count();
    await nav.getByRole('button', { name: /^Rack / }).click();
    assert.match(oneLine(await panel.innerText()), /4U · 177\.80 mm/);
    await page.getByRole('button', { name: 'Front', exact: true }).click();
    await page.getByRole('button', { name: 'Faceplates' }).click();
    await page.getByRole('button', { name: 'Cages' }).click();
    await page.getByRole('button', { name: 'Devices' }).click();
    await page.screenshot({ path: 'test-results/rails.png' });
    await rails.click();
    assert.equal(await rails.getAttribute('aria-pressed'), 'false');
    await panel.getByLabel('Rail holes').selectOption('round');
    await rails.click();
    await page.getByRole('button', { name: 'Iso' }).click();
    await page.screenshot({ path: 'test-results/rails-round.png' });
    assert.equal(await page.locator('#export button').count(), count);
    await page.reload();
    await designed(page);
    assert.equal(await panel.getByLabel('Rail holes').inputValue(), 'round');
    await page.close();
  });

  test('real models', { skip: !process.env.SNUGRACK_MODELS, timeout: 600_000 }, async () => {
    const page = await open();
    const models = process.env.SNUGRACK_MODELS!.split(',');
    for (const [panel, path] of models.entries()) {
      if (panel > 0) await designed(page, () => page.getByRole('button', { name: 'Add panel' }).click());
      const started = performance.now();
      await importModel(page, panel, path);
      // A tall model left beside a 1U panel would never exercise the cage or the slicer.
      if ((await problems(page)).some((p) => p.includes(`Panel ${panel + 1},`) && p.includes('Make the panel taller'))) {
        await page.getByRole('navigation').getByRole('button', { name: new RegExp(`^Panel ${panel + 1}\\b`) }).click();
        await designed(page, () => page.getByRole('complementary').getByLabel('Height').fill('2'));
      }
      console.log(`${path}: designed in ${((performance.now() - started) / 1000).toFixed(1)} s`);
    }
    for (const issue of await problems(page)) console.log(`warning: ${issue.trim()}`);
    await page.getByRole('button', { name: 'Iso' }).click();
    await page.screenshot({ path: 'test-results/real-models.png' });
    await measure(page, 'real-measure');
    await exportParts(page, 'real-models');
    // A box next to the first model should look made of the same plastic.
    await addBox(page, 0);
    await page.getByRole('button', { name: 'Faceplates' }).click();
    await page.getByRole('button', { name: 'Cages' }).click();
    await page.getByRole('button', { name: 'Iso' }).click();
    await page.screenshot({ path: 'test-results/real-models-box.png' });
    await page.close();
  });

  test('a split 2U faceplate closes its groove without bridging along the seam', { skip: !slicerData, timeout: 120_000 }, async () => {
    const page = await open();
    const panel = page.getByRole('complementary');
    await addBox(page, 0);
    const width = panel.getByLabel('Width');
    await width.fill('150');
    await designed(page, () => width.press('Tab'));
    await page.getByRole('button', { name: 'Add device' }).click();
    await designed(page, () => page.locator('#add-0').getByRole('button', { name: 'Box', exact: true }).click());
    await page.getByRole('navigation').getByRole('button', { name: /^Panel 1/ }).click();
    await designed(page, () => panel.getByLabel('Height').fill('2'));
    const stl = join(slicerData!, 'groove.stl');
    await writeFile(stl, await download(page, /^Panel 1 · Faceplate · Box \(2\)/));
    await page.close();

    // The groove closes in the first 5 mm, along the left edge. PrusaSlicer also marks the long diagonal
    // infill across the plate as a bridge, so both ends of a move must lie in the first 3 mm of the piece.
    let left = Infinity, longest = 0;
    for (const { type, x, fromX, y, fromY, z } of moves(toolpaths(stl))) {
      if (z > 5) break;
      if (type === 'External perimeter') left = Math.min(left, x);
      if (unsupported(type) && Math.max(x, fromX) <= left + 3) longest = Math.max(longest, Math.abs(y - fromY));
    }
    assert.ok(Number.isFinite(left), 'No external perimeter in the G-code');
    console.log(`2U groove: longest unsupported move along the seam ${longest.toFixed(2)} mm`);
    assert.ok(longest < 10, `Longest unsupported move along the seam was ${longest.toFixed(2)} mm`);
  });

  test('a panel’s faceplate is as few pieces as fit the printer bed', { timeout: 120_000 }, async () => {
    const page = await open();
    // A new rack's empty panel is one plate, wider than the bed, which isn't a problem.
    assert.deepEqual(await problems(page), []);
    await addBox(page, 0);
    const name = page.getByRole('complementary').getByLabel('Name', { exact: true });
    await name.fill('A/B');
    await addBox(page, 0);
    await name.fill('A B');
    await page.getByRole('navigation').getByRole('button', { name: /^Rack/ }).click();
    const panel = page.getByRole('complementary', { name: 'Properties' });
    await designed(page, () => panel.getByRole('combobox', { name: /^Width/ }).selectOption({ label: 'Fit the devices' }));
    await designed(page, () => panel.getByLabel('Faceplate pieces').selectOption({ label: 'As few as fit the bed' }));
    const faceplates = async () => {
      const files = unzipSync(await download(page, /^All parts/));
      const pieces = Object.keys(files).filter((name) => /faceplate.*\.stl$/i.test(name));
      const positions = Buffer.from(files['settings.txt']).toString().match(/Piece \d+ of \d+/g) ?? [];
      assert.deepEqual(positions, pieces.length === 1 ? [] : ['Piece 1 of 2', 'Piece 2 of 2']);
      return pieces;
    };
    // Side by side, the two boxes are too wide for the bed together, and get a piece each.
    assert.equal((await faceplates()).length, 2);
    await panel.getByText('Find a panel or pairing code').click();
    await panel.getByRole('button', { name: /Piece 2 of 2/ }).click();
    assert.ok(await panel.getByText('Piece 2 of 2', { exact: true }).isVisible());
    await panel.screenshot({ path: 'test-results/piece-position.png' });
    await page.getByRole('navigation').getByRole('button', { name: /^Rack/ }).click();
    assert.deepEqual(await problems(page), []);
    const width = panel.getByLabel('Bed width');
    await designed(page, () => width.fill('500'));
    await page.screenshot({ path: 'test-results/bed.png' });
    assert.equal((await faceplates()).length, 1);
    assert.deepEqual(await problems(page), []);
    // The bed goes back to its default, as any setting does, and its first field has the focus.
    await designed(page, () => panel.getByRole('button', { name: 'Put Printer bed back to 256 × 256 × 256 mm' }).click());
    assert.equal(await width.inputValue(), '256');
    assert.ok(await width.evaluate((input) => input === document.activeElement));
    assert.equal((await faceplates()).length, 2);
    // Too small for a piece, it says only what would help: here, a bigger bed.
    await designed(page, () => width.fill('150'));
    await designed(page, () => panel.getByLabel('Bed depth').fill('150'));
    await page.screenshot({ path: 'test-results/bed-too-small.png' });
    const said = await problems(page);
    assert.ok(said.length > 0 && said.every((text) => /doesn’t fit the printer bed.* Set a bigger printer bed\.$/.test(text.trim())), String(said));
    await page.close();
  });
});

/** A new page on the app once it shows its first design, so nothing we do races that. `setup` runs before it loads. */
async function open(setup?: (page: Page) => unknown) {
  const page = await browser.newPage({ viewport: { width: 1600, height: 900 } });
  // Each test starts from an empty rack, not the example a first visit opens: answered with no zip, as a server
  // without one may, there's none. A 404 would show as an error in the console.
  await page.route('**/example.snugrack', (route) => route.fulfill({ body: '' }));
  await setup?.(page);
  await page.goto(server.resolvedUrls!.local[0]);
  await designed(page);
  return page;
}

/** Text as it reads, on one line. */
const oneLine = (text: string | null) => (text ?? '').replace(/\s+/g, ' ').trim();

/** The header at rest, with the rack's name hovered, and with it focused. */
async function headers(page: Page, name: string) {
  const header = page.locator('header');
  await page.mouse.move(800, 600);
  await header.screenshot({ path: `test-results/${name}.png` });
  await page.getByLabel('Rack name').hover();
  await header.screenshot({ path: `test-results/${name}-hover.png` });
  await page.getByLabel('Rack name').focus();
  await page.mouse.move(800, 600);
  await header.screenshot({ path: `test-results/${name}-focus.png` });
  await page.getByLabel('Rack name').blur();
}

/** Export every part into test-results/parts and check it prints: watertight, little overhang. Each comes as STEP
 * too, for CAD, and says what it was made with, as the file of settings beside them does in full. */
async function exportParts(page: Page, rack: string) {
  const { 'settings.txt': settings, ...files } = unzipSync(await download(page, /^All parts/));
  // A part the kernel could only close stretched, or couldn't finish, is a bug of ours, whatever the rack.
  assert.deepEqual((await problems(page)).filter((problem) => /stretched|couldn’t be finished/.test(problem)), []);
  const text = Buffer.from(settings).toString();
  assert.match(text, /made with SnugRack \d{4}\./);
  const ids = /Settings and models \(S\) ([0-9a-f]{16}) · Source \(C\) ([0-9a-f]{16})/.exec(text);
  assert.ok(ids);
  assert.match(text, /"cage": [\d.]+/);
  const most = Number(/"overhang": ([\d.]+)/.exec(text)![1]);
  const parts = join('test-results/parts', rack);
  await mkdir(parts, { recursive: true });
  for (const [name, bytes] of Object.entries(files)) {
    const stl = Buffer.from(bytes);
    const path = join(parts, name);
    await writeFile(path, stl);
    if (name.endsWith('.step')) {
      assert.ok(stl.subarray(0, 12).toString() === 'ISO-10303-21' && name.replace(/step$/, 'stl') in files, `${name} is no STEP file of a part`);
      continue;
    }
    assert.ok(name.replace(/stl$/, 'step') in files, `${name} has no STEP file`);
    const header = stl.subarray(0, 80).toString();
    assert.match(header, /^SnugRack \d{4}\.\S+ S[0-9a-f]{16} C[0-9a-f]{16} [\d.]+(\/[\d.]+){4}\0*$/, name);
    assert.ok(header.includes(`S${ids[1]} C${ids[2]}`), name);
    const { grams, overhang, leaks, sharp, zmax } = inspect(stl, most);
    console.log(`${name}: ${grams.toFixed(1)} g, ${overhang.toFixed(0)} mm² overhang, ${sharp.toFixed(0)} mm sharp${slice(path, name.includes('-cage-') ? zmax : undefined)}`);
    assert.equal(leaks, 0, `${name} is not watertight`);
    // What's left are bridges: the tops of the cage's openings (18 mm at most; at the open sides
    // they span the ledges the device rests on too), and the latch holes.
    assert.ok(overhang < 1200, `${name} has ${overhang.toFixed(0)} mm² of overhang`);
  }
  return files;
}

/** What the export menu item `name` downloads. */
async function download(page: Page, name: RegExp) {
  await page.getByRole('button', { name: /^Export / }).click();
  const [file] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name }).click()]);
  return readFile((await file.path())!);
}

/** The design's problems, as they read. */
async function problems(page: Page) {
  return page.getByRole('list', { name: 'Problems' }).getByRole('listitem').allTextContents();
}

/** Measure between whatever two things are at either side of the view's middle, and leave a
 * screenshot with a third under the pointer, lit up. */
async function measure(page: Page, name: string) {
  // Once the parts are finished: each takes the place in the view of what it was built as, as it comes, and what's
  // picked with it.
  await page.getByText(/Finishing \d/).waitFor({ state: 'hidden', timeout: 120_000 });
  const button = page.getByRole('button', { name: 'Measure' });
  await button.click();
  const view = page.getByRole('img', { name: '3D view of the rack' });
  const { width, height } = (await view.boundingBox())!;
  for (const x of [0.4, 0.6]) await view.click({ position: { x: width * x, y: height / 2 } });
  await page.getByRole('status').filter({ hasText: /\d( mm|°)/ }).waitFor({ timeout: 5_000 });
  await view.hover({ position: { x: width / 2, y: height * 0.55 } });
  // The pointer is looked at on the next frame, and what it found drawn on the one after.
  await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  await page.screenshot({ path: `test-results/${name}.png` });
  await button.click();
}

/** Import a model into a panel through its Add device menu, and wait for the design. */
async function importModel(page: Page, panel: number, file: Parameters<Page['setInputFiles']>[1]) {
  await page.getByRole('button', { name: 'Add device' }).nth(panel).click();
  await designed(page, () => page.locator(`#add-${panel} input[type=file]`).setInputFiles(file));
}

/** Add a box of the default size to a panel through its Add device menu, and wait for the design. */
async function addBox(page: Page, panel: number) {
  await page.getByRole('button', { name: 'Add device' }).nth(panel).click();
  await designed(page, () => page.locator(`#add-${panel}`).getByRole('button', { name: 'New box' }).click());
}

async function editHole(page: Page, label: string, value: string) {
  const field = page.getByRole('complementary').getByLabel(label);
  await field.fill(value);
  await designed(page, () => field.press('Enter'));
}

/** Do something, then wait for the design it starts to finish, not for the one already shown.
 * Without an action, wait for the page's first design. */
async function designed(page: Page, action?: () => Promise<unknown>) {
  const before = action ? Number(await page.locator('[data-designs]').getAttribute('data-designs')) : 0;
  await action?.();
  await page.waitForFunction(
    (n) => {
      const el = document.querySelector('[data-designs]');
      return Number(el?.getAttribute('data-designs')) > n && el?.textContent?.includes('Designed in');
    },
    before,
    { timeout: 120_000 },
  );
}

// The configured bed is checked separately in the planner. Slice even the largest test part and never
// mistake stale output for a successful slice. PrusaSlicer can exit zero without creating the file.
let sliced = 0;
function toolpaths(stl: string) {
  const gcode = join(slicerData!, `${++sliced}-${basename(stl)}.gcode`);
  execFileSync(SLICER, ['--datadir', slicerData!, '--export-gcode', '--bed-shape', '0x0,600x0,600x600,0x600',
    '--max-print-height', '600', '--center', '300,300', '--nozzle-diameter', '0.4', '--first-layer-height', '0.2',
    '--layer-height', '0.2', '--perimeters', '3', '--perimeter-generator', 'arachne', '--seam-position', 'aligned',
    '--no-support-material', '--use-relative-e-distances', '--output', gcode, stl],
    { timeout: 60_000, stdio: 'pipe' });
  const text = readFileSync(gcode, 'utf8');
  assert.match(text, /;TYPE:External perimeter/, `No external perimeter for ${stl}`);
  return text;
}

const unsupported = (type: string) => type === 'Bridge infill' || type === 'Overhang perimeter';

function* moves(text: string) {
  let x = 0, y = 0, z = 0, type = '';
  for (const line of text.split('\n')) {
    if (line.startsWith(';Z:')) z = Number(line.slice(3));
    if (line.startsWith(';TYPE:')) type = line.slice(6).trim();
    if (!line.startsWith('G1 ') && !line.startsWith('G0 ')) continue;
    const [fromX, fromY] = [x, y];
    x = Number(/ X([\d.-]+)/.exec(line)?.[1] ?? x);
    y = Number(/ Y([\d.-]+)/.exec(line)?.[1] ?? y);
    const e = Number(/ E([\d.-]+)/.exec(line)?.[1] ?? 0);
    if (e > 0 && (x !== fromX || y !== fromY)) yield { x, y, z, fromX, fromY, type, e };
  }
}

// The latch often slices as an ordinary perimeter. At the default collar depth the vent closes 26 mm
// from the tip and the latch starts 1 mm later. Sample the actual extrusion every 0.1 mm, with one nozzle
// width of overlap against the layer below. Follow consecutive moves until the bead lands or travels.
function spans(text: string, top: number) {
  const vent = { mm: 0, z: 0, supported: false }, latch = { ...vent };
  let layer = 0, x = 0, y = 0, gap = 0, anchored = false;
  type Line = { x: number; y: number; dx: number; dy: number; length: number };
  let below: Line[] = [], here: Line[] = [];
  function rests(x: number, y: number) {
    return below.some((p) => {
      const a = x - p.x, b = y - p.y;
      const t = Math.max(0, Math.min(p.length, a * p.dx + b * p.dy));
      return (a - t * p.dx) ** 2 + (b - t * p.dy) ** 2 <= 0.4 ** 2;
    });
  }
  for (const m of moves(text)) {
    const depth = top - m.z;
    if (depth > 26.6) continue;
    if (depth < 24.4) break;
    if (layer !== m.z || x !== m.fromX || y !== m.fromY) {
      gap = 0;
      anchored = false;
    }
    if (layer !== m.z) {
      layer = m.z;
      below = here;
      here = [];
    }
    x = m.x;
    y = m.y;
    const dx = x - m.fromX, dy = y - m.fromY;
    const length = Math.hypot(dx, dy), n = Math.ceil(length * 10);
    here.push({ x: m.fromX, y: m.fromY, dx: dx / length, dy: dy / length, length });
    if (!below.length) continue;
    const worst = depth > 25.4 ? vent : latch;
    for (let i = 1; i <= n; i++) {
      if (rests(m.fromX + dx * i / n, m.fromY + dy * i / n)) {
        if (gap && gap >= worst.mm) worst.supported = anchored;
        gap = 0;
        anchored = true;
      } else {
        gap += length / n;
        if (gap > worst.mm) Object.assign(worst, { mm: gap, z: layer, supported: false });
      }
    }
  }
  return { vent, latch };
}

function slice(stl: string, top?: number): string {
  if (!slicerData) return '';
  const text = toolpaths(stl);
  const by: Record<string, number> = {};
  for (const { type, e } of moves(text)) by[type] = (by[type] ?? 0) + e;
  const span = (s: { mm: number; z: number; supported: boolean }) =>
    `${s.mm.toFixed(2)} mm at Z${s.z}${s.supported ? ' anchored' : ' (check ends)'}`;
  let runs = '';
  if (top) {
    const { vent, latch } = spans(text, top);
    runs = `, vent ${span(vent)}, latch ${span(latch)}`;
  }
  const time = text.match(/estimated printing time \(normal mode\) = (.*)/)?.[1];
  const mm = (k: string) => (by[k] ?? 0).toFixed(0);
  return ` | sliced: ${time}, bridges ${mm('Bridge infill')} mm, overhangs ${mm('Overhang perimeter')} mm, gap fill ${mm('Gap fill')} mm`
    + runs;
}

/**
 * Weight in grams (at 1.25 g/cm³); the overhang, the area of faces off the bed that lean out more
 * than a degree past `most` from upright, the slopes the part was made to print without support; and the
 * edges where the surface doesn't close: walked one way more often than the other, once identical
 * float32 vertices merge. A pinch, where a window's corner just touches the cavity and four faces
 * share an edge, still closes and slices. And how much stays sharp on uprights and on each slope of a vent.
 */
function inspect(stl: Buffer, most = 45) {
  const slope = Math.cos((most * Math.PI) / 180);
  let zmin = Infinity, zmax = -Infinity;
  let [volume, overhang, sharp, lower, upper] = [0, 0, 0, 0, 0];
  const edges = new Map<string, number>();
  // Each directed edge: its face's normal, and the face's third corner.
  const faces = new Map<string, [number[], number[]]>();
  for (let t = 0; t < stl.readUInt32LE(80); t++) {
    const [a, b, c] = [0, 1, 2].map((k) => [0, 1, 2].map((i) => stl.readFloatLE(84 + t * 50 + 12 + k * 12 + i * 4)));
    zmin = Math.min(zmin, a[2], b[2], c[2]);
    zmax = Math.max(zmax, a[2], b[2], c[2]);
    const u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    const v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    const n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    volume += (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6;
    const twice = Math.hypot(...n);
    if (twice > 0 && n[2] / twice < -Math.sin(((most + 1) * Math.PI) / 180) && Math.max(a[2], b[2], c[2]) > 0.01) overhang += twice / 2;
    const keys = [a, b, c].map(String);
    const corners = [a, b, c];
    for (let k = 0; k < 3; k++) {
      const key = `${keys[k]}>${keys[(k + 1) % 3]}`;
      edges.set(key, (edges.get(key) ?? 0) + 1);
      if (twice > 0) faces.set(key, [n.map((x) => x / twice), corners[(k + 2) % 3]]);
    }
  }
  const leaks = [...edges].filter(([key, n]) => n !== edges.get(key.split('>').reverse().join('>'))).length;
  const dot = (p: number[], q: number[]) => p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
  for (const [key, [n1]] of faces) {
    const [from, to] = key.split('>');
    const twin = faces.get(`${to}>${from}`);
    if (!twin || from > to) continue;
    const [n2, w] = twin;
    const [p, q] = [from, to].map((s) => s.split(',').map(Number));
    const along = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
    const length = Math.hypot(...along);
    const sharpish = dot(n1, n2) < 0.5 && dot(n1, [w[0] - p[0], w[1] - p[1], w[2] - p[2]]) <= 1e-6;
    if (!sharpish) continue;
    if (Math.abs(along[2]) > 0.99 * length) sharp += length;
    // A lower chamfer faces up into the opening. The upper one faces the bed.
    if (Math.abs(Math.abs(along[2]) / length - slope) < 0.001) {
      if (n1[2] + n2[2] > 0) lower += length;
      else upper += length;
    }
  }
  return { grams: (volume / 1000) * 1.25, overhang, leaks, sharp, lower, upper, zmin, zmax };
}

/** A 150 x 30 x 100 mm device with its four vertical edges chamfered 5 mm, as a GLB in meters. */
function standInDevice(): Buffer {
  const ring = (w: number, z: number) => [[-w, 0, z], [w, 0, z], [w, 30, z], [-w, 30, z]];
  const rings = [ring(70, 0), ring(75, -5), ring(75, -95), ring(70, -100)];
  const tris: number[][][] = [];
  for (let r = 0; r < 3; r++) {
    for (let i = 0; i < 4; i++) {
      const [a, b, c, d] = [rings[r][i], rings[r + 1][i], rings[r + 1][(i + 1) % 4], rings[r][(i + 1) % 4]];
      tris.push([a, b, c], [a, c, d]);
    }
  }
  const [f, k] = [rings[0], rings[3]];
  tris.push([f[0], f[1], f[2]], [f[0], f[2], f[3]], [k[0], k[2], k[1]], [k[0], k[3], k[2]]);
  const positions = new Float32Array(tris.flat(2).map((v) => v / 1000));
  const bin = Buffer.from(positions.buffer);
  const text = JSON.stringify({
    asset: { version: '2.0' },
    scenes: [{ nodes: [0] }],
    nodes: [{ mesh: 0 }],
    meshes: [{ primitives: [{ attributes: { POSITION: 0 } }] }],
    accessors: [{ bufferView: 0, componentType: 5126, count: positions.length / 3, type: 'VEC3', min: [-0.075, 0, -0.1], max: [0.075, 0.03, 0] }],
    bufferViews: [{ buffer: 0, byteLength: bin.length }],
    buffers: [{ byteLength: bin.length }],
  });
  // GLB chunks are 4-byte aligned; JSON pads with spaces.
  const json = Buffer.from(text.padEnd(Math.ceil(text.length / 4) * 4));
  const chunk = (type: number, data: Buffer) => {
    const head = Buffer.alloc(8);
    head.writeUInt32LE(data.length, 0);
    head.writeUInt32LE(type, 4);
    return Buffer.concat([head, data]);
  };
  const body = Buffer.concat([chunk(0x4e4f534a, json), chunk(0x004e4942, bin)]);
  const header = Buffer.alloc(12);
  header.write('glTF', 0);
  header.writeUInt32LE(2, 4);
  header.writeUInt32LE(12 + body.length, 8);
  return Buffer.concat([header, body]);
}
