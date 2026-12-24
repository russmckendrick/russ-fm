# Index headers (/albums, /artists, /stats, /shuffle, /genres, /search, /tv/guide and the browse pages)

Page 1 of `/albums` and `/artists` opens on a place, like the detail pages'
[release room](./release-room.md) and [artist poster wall](./artist-wall.md):

- **/albums:** the back wall of a record shop. The page's first eight records
  stand on a ledge above the browser bins, and the grid carries on from the
  ninth. The paging doesn't change: the shelf is part of page 1.
- **/artists:** a fly-posted brick wall. The seven most collected artists each
  have a poster, printed like the artist page's.
- **/stats:** an oak cube unit in a record room, six records face out, each
  under a card with a collection fact drawn at random on every visit (see
  [pages.md](./pages.md#statspage-srcpagesstatspagetsx)). It always shows.
- **/shuffle:** the brass rail behind a shop counter at night, eight sleeves
  each under its own spotlight. A light chases along them and stops on the
  pick (see [pages.md](./pages.md#randompage-srcpagesrandompagetsx)). It
  draws its own band rather than the one below.
- **/browse and the facet lists (/labels, /decades, /countries):** a record-fair
  stall (`browse`), five crates on a trestle table with one sleeve propped in
  front of each. On /browse each crate is a section (Genres, Labels, Decades,
  Countries, Coloured vinyl) and links to it; on a list it is one of the five
  biggest values. Each crate takes the first sleeve of its fan that is not
  already out, so no record shows twice.
- **/label/:slug, /decade/:slug, /country/:slug, /genre/:slug:** a record
  shop's window at dusk (`facet`), five of that value's sleeves on easels,
  each linking to its record. It replaced the fan of sleeves beside the title.
- **/coloured-vinyl:** a pressing plant's sample wall (`coloured`), six round
  slots. Each holds a `Vinyl` in the pressing's own look, the sleeve on its
  label, for the first six records of the current filter.
- **/genres:** the record library wall of a 1970s radio studio (`genres`),
  six sleeves on a shelf under picture lights, above the desk's turntables
  and mixer. Each is the newest record of one of the six biggest families
  and links to that family on the page.
- **/search:** an archive's oak card catalogue (`search`), six sleeves stood
  along its top between two library lamps: the first album results, or the
  latest additions before anything has been searched.
- **/tv/guide:** a TV shop's window at night (`guide`), five wood-cased sets.
  Each screen (the slot follows the tube's rounded shape) shows a YouTube
  still of what is on one of the first five channels, under scanlines and
  the channel number (`.guide-set-osd`), and links to the channel.

The browse pages, /genres, /search and /tv/guide all draw theirs through `SleeveRoom`
(`src/components/browse/SleeveRoom.tsx`): an `IndexRoom` whose slots are
links, with the page's `FloodBand` below it as glass (`glass`: it straddles
the photo's bottom edge, see the band note below). `topShade` darkens the top of
a pale photo (`.room-top-shade`) so the see-through header reads over it; the
stall and the white wall use it. /genres keeps its own record, below the photo in the band.

The band is glass, not a block of the flood (`.glass-band
.glass-band-straddle` in `player.css`, as on the
[release room](./release-room.md#the-band)): it overlaps the photo's bottom
120px at every width, the photo fading into the page
ground behind it, with cream text and the flood only warming the glass.
`IndexRoom` takes `bottomInset` (`GLASS_STRADDLE_INSET`) so its row centres
above the band. The facet pages' taller band and the browse pages'
`FloodBand glass` straddle the same way. On /albums, /artists and /stats it
is one row: the `h1` with its count, then
the collection in numbers.
- `/albums`: Vinyl, Box sets, Added this year.
- `/artists`: Records, Most collected (linked), New this year.

The header is see-through over the photo (`useRecordsFlood(…, room)`).

The photo only shows on page 1 with no filters: no search, genre, year,
format or letter. On `/albums` the colour sort is also left out. Every
other view keeps the plain `FloodBand` title.

## How it is drawn

`IndexRoom` (`src/components/browse/IndexRoom.tsx`) takes a room id, a
`renderSlot(i, size)` callback and the flood. It reuses the artist wall's
layer, shade, photo and tint styles in `player.css`:

- **Slots:** one box per slot, left to right, under the photo's holes.
  - Each box runs 3px past the hole's edge.
  - `--u` is 1% of the box's width.
  - On `/albums` each slot is a sleeve, `.index-room-sleeve`, which links to
    its record.
  - On `/artists` each slot is an `.artist-poster` holding an `IndexPoster`
    (`src/components/browse/IndexPoster.tsx`). It shows:
    - the artist's fanart, else their own photo, cropped round the faces with `phoneCrop`
    - the name overprinted with that artist's own flood
    - the wear texture

    There are no sleeves. The name keeps clear of torn bottom and right
    corners.
- **Loaded:** an optional `onLoaded()` fires once the photo has decoded and
  starts to fade in (/shuffle starts its first chase from it).
- **Over:** an optional `renderOver(i)` draws above the photo in a box the
  same as slot `i`'s, not clipped (`.index-room-over`). /stats hangs its
  tags there, since anything inside a slot is covered by the photo outside
  the hole.
- **Shade:** one full-frame multiply layer. It carries the photo's own light
  over the slots: the lamp's falloff on the sleeves, the posters' wrinkles.
- **Photo:** covers the box, the row centred across and below the header. It
  fades in once it has decoded; until then the box holds a dim wash of the
  flood (`--room-wash`, from `tint`, shared with the artist wall).
- **Tint:** the page's flood in `color` blend at 16%.

On a phone the photo still covers the box, so only the middle slots show.

## Making the photos

The originals are Codex photos in `assets/index-headers/<id>.png`, with
their prompt logs beside them. Each has one row of solid chroma-key green
slots (`#00FF00`), facing the camera dead-on, with clear gaps between
them so each keys as its own blob.

```bash
uv run --with numpy --with scipy --with pillow scripts/process-index-headers.py [albums|artists|stats|shuffle|browse|facet|coloured|genres|search|guide]
```

A slot can be any shape: the hole follows the green, and the config holds its
bounding box (the discs on `coloured` are circles).

The script upscales 4× (`scripts/lib/upscale.py`, cached in
`assets/.upscaled/index-headers/`). It keys every green blob at least a
fifth the size of the biggest, and writes:

- `public/index-headers/<id>-{hi-res,medium}.webp` (4608 / 3072 wide, the
  slots transparent): `getIndexHeaderUrl(id, size)`
- `public/index-headers/<id>-shade.webp`, the full-frame shade (1536 wide):
  `getIndexHeaderUrl(id, 'shade')`
- `src/config/index-headers.json`: the aspect and each slot's box in
  percent, read through `src/lib/indexHeaders.ts`

The number of slots comes from the photo. A new photo with more or fewer
slots needs no code change.

The mockups these came from are `mockups/index-headers/` and `mockups/stats/`.

## Header motion

The live headers use `useHeaderMotion` and `src/styles/header-motion.css`.
The stationary room defines a CSS view timeline. Where named timelines or
the exit range are unavailable, the hook measures the fraction of the room
above the viewport on scroll and resize. Both paths use the same distances.

As the header leaves the viewport, the foreground moves down inside the
crop. The photo, shade, links and tags stay together. The navigation and
glass band follow their usual layout. The two masked layers add a little
more travel behind the foreground.

| Scene | Foreground | Back | Middle |
| --- | --- | --- | --- |
| Index rooms | 14%, capped at 128px | min(8svh, 96px) | min(4svh, 48px) |
| Listening rooms | 16%, capped at 176px | min(10svh, 144px) | min(5svh, 72px) |
| Both below 768px | 10% | 40px | 20px |
| Artist walls, /artists and /shuffle | 4%, capped at 24px | 12px | 6px |
| TV | Stationary cabinet and screen within the crop | 12px | 6px |

Cover and box artwork travel 12px on scroll. Only the subtle mode (index
and listening rooms and the box table) follows a mouse or trackpad. The
hook reads the latest pointer position once per frame, eases towards it
with a 275ms time constant and recentres on exit. The back moves up to
5px horizontally and 2px vertically, the middle half that. Foreground
links never follow the pointer. Shallow scenes (artist walls, Shuffle and
TV), plain bands, standalone covers and touch input use scrolling alone.

The main photo gets priority over the two decorative depth images.
Moving rooms use a translucent wash and a gradient behind the title so
the browser can composite the layers without reapplying a full-width
colour blend and backdrop blur every frame.

### Separated photographs

`src/config/header-depth.json` lists the photos with real separated layers.
It covers all ten index photos, fifteen listening rooms, the
[box set table](./release-room.md#box-set-table), fifteen artist walls and
fifteen TV sets. Browse and the facet lists share the record fair.
Plain filtered and paginated title bands move a reflection over the colour
and keep the text fixed.

`HeaderDepth` positions the new background and middle distance over the
original keyed photo. A fixed mask leaves the foreground and every live
opening clear. The two layers fade in at a fixed scale, without an opening
zoom. The original photo remains visible if either
image or the mask fails. Reduced motion skips the extra requests and
movement. The tests compare the manifest with all four scene lists and
check that every mask leaves the original openings clear.

To compare scenes, run `pnpm run dev` and open the
[header preview](http://localhost:5173/mockups/index-headers/motion.html)
or the [home preview](http://localhost:5173/mockups/index-headers/motion.html?home).
The mockup compares Still, Scroll (depth without pointer movement) and
Subtle (the live settings for each scene).

### Processing a decomposition

The [box set table](./release-room.md#box-set-table) has its own instructions
because its covers lie on top of the intact photo. For photos with openings,
follow these steps.

1. Start with the matching green-key photo from `assets/`. Use Nano Banana 3
   Layer Decomposition on FAL with its original aspect ratio. Ask for a clean
   background, a transparent middle distance and a foreground containing
   every green placeholder. Keep the camera and all object positions fixed.
2. Inspect all three PNGs. Put the full-canvas results in a local staging
   directory under `<family>/<id>/` as `0.png`, `1.png` and `2.png`.
   The order varies. The script identifies the opaque background and the
   foreground containing the green keys.
3. Run the converter from the repository root.

```bash
node scripts/process-header-depth.mjs /path/to/staging index-headers/browse release-rooms/bedroom
```

4. Inspect the results at both ends of the pointer range. Register the id in
   `src/config/header-depth.json` and keep the three generated WebPs in
   `public/header-depth/<family>/<id>/`. Run `pnpm test` to check the mask
   against the original openings.

The converter writes two 1920px-wide WebPs and a lossless 1536px-wide
inverse foreground mask. It also excludes the keyed openings using the
existing medium photo. Rerun this step after replacing a source photo.
The site needs no FAL connection at runtime.

Check objects that cross the back edge of a table at wide screen sizes.
The converter keeps the left side of `prog-art` and `shelves` visible and
fades into the moving background on the clear wall above the sleeve.

In `pop` and `soul-funk`, the middle layer contains cutouts of objects
that sit on the cabinet. The converter keeps the posters and disco ball
inside `middleBounds` and transfers the remaining silhouettes to the
foreground mask. This leaves the wall visible through gaps in the plants.
The `pop` mask also follows the rear edge of the tabletop to keep the
cassette deck's feet and shadow visible.

If a decomposition changes, recheck the cuts in 1536px mask coordinates
and verify both ends of the pan and the scrolled view. Check the prop
positions in `src/lib/__tests__/indexHeaders.test.ts` against the new photo.
