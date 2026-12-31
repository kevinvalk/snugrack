<h1><img src="public/logo.svg" alt="SnugRack" height="56"></h1>

3D-printable rack mounts for gear that was never made for a rack: switches, gateways, mini PCs. SnugRack designs each
mount around the device's own 3D model, so it fits snugly, prints without supports, and clicks together without tools.
Everything runs in your browser; nothing is uploaded.

## Why

Most small network gear comes without rack ears. Printed mounts exist, but each is made for one device and one rack,
and a generic tray lets things slide around. SnugRack makes a mount for whatever you have, from its maker's model or
just its size, and lays out a whole rack of them at once.

## Using it

1. **Lay out your rack.** Add panels (one rack unit each, or taller) and put devices in them: pick one from the library,
   import its model (GLB or STL), or describe it as a box. With Set front, click the side of it that goes against the
   faceplate. If it comes in the wrong size, measure a feature you know in the view and type its real length. A power
   supply goes in as a box too (New power supply): it lies behind a blank faceplate, in a cage with room for its plugs
   and spare cable wherever you give it some: at either end, in front and behind. With room in front it sits that far
   behind the faceplate, against two posts on it. Any device can sit behind a blank faceplate that way.
   **Add device** keeps each model and its settings for reuse. After removing its last copy, you can forget it there
   to leave it out of the rack file.
2. **Check the warnings.** A device that doesn't fit its panel, or has no room for the latch, says so and why. Set
   your **Printer bed** under Rack: a part too big for it, even turned or across it, says so too. **Faceplate pieces**
   cuts each panel's faceplate into one piece per device, or as few as fit the bed, neighbors sharing a piece where
   they fit on it together. Use **Hole** to cut through the faceplate. Unlink **Width** and **Height** with the
   chain button to make a horizontal or vertical slot. Both sizes include the round ends. Equal sizes link again.
   A cable hole can open onto an edge. Check any warning about a catch, locating slot
   or joint before printing. Holes and device dimensions apply to every copy of that model.
3. **Export parts** downloads printable parts as STLs. Print faceplates front down and cages back down, without
   supports. Tune the clearances under Fit after a test print. If a device is left out, **Available parts**
   still downloads what fits. The ZIP includes STEP files for CAD and lists settings and warnings in `settings.txt`.
   If the cage seats but won't click, increase **Latch play** under **Fit**. It leaves 0.2 mm in front
   of and behind each catch by default. It changes only the holes in the tongues, so the cage stays the same height.
   Tune tongue bend and preload under **Fit**. Each catch widens from 5 to 7 mm where the tongue has room.
   Its center slopes up from the collar wall at **Max overhang** or 50° from vertical, whichever is lower.
   Reprint the cage and faceplate together when the catches change.
   Each changed setting has a button to restore its default. **Reset** restores a whole section.
4. **Assemble.** First snap the tie at each tongue's tip in a cage: the dab across the slit beyond its free end that
   holds the tongue up as it prints. Lay the panel pieces face down. Fit each tapered tongue into its groove and
   check that the fronts sit flush. Slide a clip over both ribs from the bottom, closed end last, until it clicks
   under both ribs. The clip stays on for good. Slide each device into its cage, and the cage
   into its faceplate, its tongues squeezed in, until it clicks: the tab on the cage's top goes into the slot in the
   rim of the faceplate's collar. To take it out again, squeeze the cage's top and bottom just behind the faceplate
   and pull.

With **Open cage walls** on, the top edges of vent openings bridge up to 18 mm in the design. The latch spans
a separate, longer gap. Flared braces steady long side openings during printing. Where the
wall can spare 0.5 mm and still leave 2 mm, small grooves inside the cage give the slicer a place to hide the seam.
The slicer's seam setting still decides where each perimeter starts.

**Fit** frames the selected device or the rack without changing the viewing angle. On a phone, use **Layout**
to select a device and **Properties** to edit it. Press Enter or leave a box dimension or scale field to apply it.
Escape cancels the draft.

Click the logo or version for **What’s new**. A blue dot marks changes since your first visit or the last time
you closed the list. The latest two months open first. Each month shows how many changes are new, even when
collapsed. We remember the last commit you saw only in this browser, separately from your rack. The GitHub button
beside the theme switch opens the repository.

Replacing an older faceplate with a flat-backed tongue? The tapered tongue needs a different groove. Reprint both
sides of each affected seam together. **Max overhang** limits both slopes to your setting or 55°, whichever is lower.

Your rack saves in this browser as you go. **Save rack**, beside its name, keeps it as a file with the models you
imported. Library models travel as links to their makers. Missing imports stay missing even if another rack used
the same ID. **Open rack** replaces this rack. **New rack**, on the Rack row of the layout, starts an empty one.
Both ask first.
If browser storage is blocked, use **Save rack** before leaving. It keeps imported files even if a model cannot be shown.

### Grouping faceplates and matching cages

Look under the collar. Read the extra column on the left from top to bottom (for example **K5**) to group the
pieces of a panel. Then match the square on the right, two letters above two digits (**CP63**), to the cage.
The same square reads upright on both sides of the cage near the device's back, wherever there's a flat wall.
Each collar on a shared plate matches its own cage. A narrow collar keeps just the square. If the collar or both
cage walls lack room for the square, the pair stays plain.

The codes use [Sono Bold](https://github.com/googlefonts/sono), a rounded monospaced font. The letters stand
0.4 mm proud and count toward the printer bed footprint. On the collar they use part of the gap between rows,
leaving the panel height and collar depth unchanged.

On a split panel, the dashes under the left column show one position per faceplate piece. The larger dash marks
this piece, counting from the left as you face the rack. Separate ears and clips don't count. All collars on one
piece share its position. If the dashes would run off the flat wall, look up the position in **Mount** or `settings.txt`.

The left column comes from the shapes of all the faceplate pieces in order, including their joints. Identical
panels keep their code anywhere in the rack. Lettering, separate ears, cable holes and edge finishing don't affect it.
Panels made before the switch to Sono can have a different two-character code. The four-character pairing code
stays the same. There are 200 panel codes. If different designs share one in the same rack, both panels show a warning.

Under **Rack → Find a panel or pairing code**, type either code or both together (`K5 CP63`). The first few
characters also work. Select a device to see its mount. Under **Mount**, **Compare
joints** lists other marked joints in this rack within 1 mm at every sampled point, closest first. The distance is
the largest sampled difference between corresponding profiles, including the latch and locating tab. It isn't a fit
tolerance. Check the device and depth even for identical joints.

The first letter groups similar plug sizes in 2 mm steps, taking the latch and tab into account. It's a hint.
Small changes can cross a boundary. The other three characters come from the joint geometry. Changing vents or edge
finishing leaves the code alone. There are 40,000 codes. If different joints share one in the same rack, both devices
show a warning. Keep the ZIP to compare the longer joint IDs across prints.

The ZIP's `settings.txt` lists the codes, full faceplate and joint IDs, and two hashes also in every STL header.
**S** covers the rack settings and models. **C** covers the generator source and dependency locks, including local
edits when rebuilt. When space permits, the header also lists nest, cage and collar clearances, wall thickness
and air under the device in millimeters, separated by slashes.

### Rails and rack ears

Under **Rack**, set **Rail width** to the front width of one rail. For **Custom**, measure between the inside edges
(the clear opening) or the outside edges (the overall width). Changing rail width keeps the chosen measurement fixed.
The screw centers stay the same distance from the inside edges. **Fit the devices** finds the opening for you.

Under **Fit**, **Rail clearance** sets how close a printed collar can sit to each rail, **2 mm** by default.
Ribs on the faceplate’s detachable ears stop 1 mm farther in. Brackets bolted to a device have their own 0.25 mm
rail allowance.

**Full** rail coverage extends the panels and generated ears to the outer edges of the rails. Check for clearance
beside the rails. New custom and fitted racks start with full coverage. The 10″ and 19″ presets and older racks keep
standard panel widths. The black rails follow the total height of the rows. Choose square or round holes, measure
the rails in the view or hide them with **Rails**. The rails themselves are excluded from exports.

Use **Add rack device** for a device without a panel. It keeps its existing ears unless you turn on **Generate rack
ears**. Measure from the case front to the first hole, then center to center. **Row spacing** is the vertical distance
between rows, zero for one row. **Above center** moves the pattern up or down. At zero, make two copies and flip one.
Both ears seat on the rails even if their stock differs in thickness from the faceplate.

Starting dimensions are estimates. Check both sides, screw seats, usable thread depth and rails before machining.
Many full-width UniFi models start with four holes per side. The **Pro Max 16** and **Pro Max 16 PoE** share a
[mounting kit](https://dl.ui.com/qig/uacc-pro-max-16-rm/). SnugRack centers a 35 × 13 mm pad at mid-height.
It projects 2 mm into the side recess and has 3 mm corner radii. **Pad start** is 21.9 mm behind the case front.
The outer M4 hole centers are 28.4 and 50.4 mm from the front. Check the recess with the cover removed.
Opening either older Pro Max 16 preset updates the pad and keeps the screw seats. Custom dimensions stay as saved.
Set **Pad length** to zero for two separate pads. Keep any additional supports the manufacturer specifies.

The device screws use round holes. The rail screws have slots for alignment. Choose **Screw seat** and enter
the outer diameter for a 90° countersink or the height of the head and washer for a flat seat. Older flat seats
also get round holes. Check the center positions under **Device holes** before using a new export.

Set the preferred stock thickness and inside radius under **Bracket preferences**. SnugRack fits the radius first,
then changes the thickness if needed to clear the screws and rails or support a countersink. It keeps the hole
pattern, recess and screw measurements fixed. Only **Fit the devices** resizes the rack. An impossible edit to a
working ear leaves the previous value in place and explains why. The arm dimensions shown and exported are the
ones that fit. The rack remembers your preferences for when space allows. Check the strength of the chosen stock
before machining, especially if the arm got thinner.

By default **Export parts** downloads an ear as STEP for machining, with a round inside corner and the full pad.
In Fusion, X runs back from the case front, Y along its height and Z out from the side. Pads extend below Z zero.

Turn on **Optimize for FDM** for a printed pair. A chamfer fills the inside corner up to the rail allowance.
Ribs along the top and bottom use the same space where screw access permits. Their inside faces and both long edges
of the pad slope at 45°. This leaves a 9 mm flat on the Pro Max 16 pad. For flat seats we allow a head diameter
twice the bore. Check your screws and washers before printing.

The switch is saved per device model. It changes individual ear downloads to STL, already standing on the L-shaped
side so each layer runs from the flange into the arm. The zip includes both ears and their matching STEP files.

## Development

Requires [rustup](https://rustup.rs) (`rust-toolchain.toml` brings the rest of Rust) and Node 26 (`nvm install` reads
`.nvmrc`).

```sh
npm install
npm run dev        # http://localhost:5173
npm run build      # a static site in dist/
```

The Rust core (`src/`) designs each part from outlines, extrusions, lofts and cuts. The npm scripts compile it to
WebAssembly in `ui/wasm` for the Svelte app (`ui/`). Workers use [OpenCascade](https://dev.opencascade.org)
(occt-wasm) to build the parts, show them immediately and round their edges. Only ZIP and machining exports need
STEP. Repeated copies share the same finished solid. OpenCascade ships as a replaceable file under LGPL-2.1
with an exception.

```sh
cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check
npm run check                                  # types
npx playwright install --only-shell chromium   # once, and after each Playwright update
npm run e2e                                    # the app in a browser, down to exported parts
```

CI runs on every push, canceling an earlier run on the same branch. It publishes passing builds of `main` to GitHub
Pages. The commit time (`YYYY.MM.DD.HHmm`, Amsterdam time) shows next to the logo. **What’s new** groups commit
subjects by month and drops prefixes like `feat:` and `fix:`. Write the subject for the person using the app.

The e2e builds its own copy in `target/e2e`, so it runs beside `npm run dev`, and leaves screenshots and STLs in
`test-results/`. With PrusaSlicer installed (or `PRUSASLICER` pointing at it) it slices the test parts on a large
virtual bed. The tests sample extrusions against the previous layer at the vent and latch and check the groove on a
split 2U faceplate.
`SNUGRACK_MODELS=fixtures/a.glb,...` adds your own models, kept in `fixtures/`, which is never committed.

**Feedback notes.** `npm run dev` adds a Feedback button for developing with an agent: pin a note to spots on parts
(the corner, edge or face under the pointer lights up, and an edge says why it's sharp), to an element of the
interface, or write a free one. Notes go to `.feedback/` (not committed) with a screenshot of each spot, the code
that made what they point at, and the rack as it was, its device models included. The agent reads and answers them
through an MCP server (`.mcp.json`, which Claude Code asks you to approve once), and opens a note's rack in a
headless app of its own to see what it changed.

**Example rack.** A first visit opens the UniFi rack in `public/example.snugrack`. Returning visitors keep their
saved rack and can choose **Open example** on the Rack row. To replace the example, use boxes and library links
so the file contains no device models.

**Device library.** `public/library.json` lists devices whose makers publish 3D models; see `library/README.md` to
refresh it.
