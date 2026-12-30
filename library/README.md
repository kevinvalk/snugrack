# Device library

`public/library.json` lists devices whose 3D models their makers publish, one entry a line: its `name`, `manufacturer`,
`model` (the SKU, optional), `category`, a link to its `glb` (absolute, or relative to the library) and, if known, which
way the model's `front` and `up` face, as the app's Turn buttons would set them (`posX`, `negX`, `posY`, `negY`, `posZ`
or `negZ`). Add device › From library… in the app searches it; picking one downloads its model in the user's browser and
imports it as if dropped in, facing that way, or else the way a GLB does by default.

## Refresh

Every Monday at 04:17 UTC, **Update the device library** runs `python3 library/unifi.py`. You can also run it from
Actions on `main`. If `public/library.json` changes, the job pushes just that file to `main` and calls CI on the new
commit. If the checks pass, CI deploys the build it tested.

The script walks `CATEGORIES` on techspecs.ui.com and looks for each product's model on its store page, a second
between requests. We keep devices that disappear from the store and any corrections to how a model faces while its
link stays the same.

To find a model's front, it reads only the start of its GLB, the JSON that names its parts, and lets each part vote
for the side it's on: drive bays and screens for the front, fans and power sockets against, ports and lights a little
for. A side with at least 3 votes and twice the next one's is the front; about three in five entries get one. Their
top is +Y, glTF's up, in all of Ubiquiti's models, so `up` stays out. Wrong guesses are the user's to turn.

## Ubiquiti's content

Ubiquiti's terms don't allow republishing their content, so we don't: the library holds product names and links, and
the user's browser downloads a model from Ubiquiti's own servers when it's picked, as their store does. Nothing of
theirs is in this repository or served by the app.

## Remove

Delete `library/`, `public/library.json`, `.github/workflows/library.yml` and `ui/Library.svelte`. Remove `workflow_call`
and the checkout `ref` from `ci.yml`, the library from `ui/RackPanel.svelte`, its test from `e2e.test.ts` and the
Device library paragraph from the README.
