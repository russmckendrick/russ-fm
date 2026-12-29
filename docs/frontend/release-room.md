# Release room (album and home heroes)

The album page and the home page open on a listening room: a photo of a
room with the record's sleeve on a stand and the record playing on a
turntable, the room tinted with the sleeve's flood, and the credit on a
glass band over the bottom of the photo. Box sets with linked albums share this band.

The [header motion](./index-headers.md#header-motion) keeps the sleeve,
vinyl and 3D arm together. In all fifteen rooms, the background moves
independently of the foreground. Tabletop objects move with the cabinet
so their bases stay aligned as the room pans. These include the `prog-art`
lava lamp, the `shelves` plant, the `pop` cassette deck and plant, and the
`soul-funk` lamp and plant. The neon star in `pop` stays with the plant
because its cable runs behind the leaves.
The scrobble canvas follows the turntable to keep its origin on the spindle.
Box sets move the cover and its fan together. The glass band and controls
stay in place.

## Box set table

`BoxTable` in `src/components/album/BoxSet.tsx` draws a top-down view of a
walnut table. Its 2:1 photo and [depth layers](./index-headers.md#separated-photographs)
share one crop. The covers sit above the photo, so the fan can grow on a
phone and change with the selection. The bottom inset comes from
`useGlassBand`, leaving space for a long title. The table has no stand
or spindle coordinates and stays out of the home page’s room rotation.

The original and prompts live in `assets/textures/box-table.{png,txt}`.
To rebuild the static photo, run the following from the repository root.

```bash
node -e "require('sharp')('assets/textures/box-table.png').webp({quality:88}).toFile('public/release-rooms/box-table-hi-res.webp')"
```

Use Nano Banana 3 Layer Decomposition at the original aspect ratio. Keep
the walnut as the opaque background, the headphones and turntable on a
transparent layer, and the leaves in the foreground. Save the three PNGs
in `<staging>/release-rooms/box-table/` as `0.png`, `1.png` and `2.png`.
Then run `node scripts/process-header-depth.mjs <staging> release-rooms/box-table`.
The converter recognises the leaves by their smaller opaque area and
uses them to mask the moving layers. Reduced motion loads just the static
photo and the real covers.

## How it is drawn

`ReleaseRoom` (`src/components/album/ReleaseRoom.tsx`) takes a list of
records and the active one. Each room photo has the stand's board and the
record on the turntable cut out (transparent), and sits over:

- **the sleeve**, an `<img>` in the board's cut-out, so the stand's lip stays
  in front of it;
- **the record**, the site's `Vinyl` (`room-vinyl`) round the photo's spindle,
  squashed with `scaleY` into the turntable's perspective and sized past the
  cut-out (`cover`), so the tonearm and the platter's rim stay on top. Only
  the pressing's pattern and the label turn (6s a turn; 45 when `fast`).
  The sleeve on the label is zoomed 1.15x, not the small records' 1.45x, so
  most of the artwork shows.
  The grooves and the light on the record are round, so they are still layers
  (`::before` / `::after`), pinned to the photo's record outline rather than
  the spindle (in perspective the two are apart). Inside the outline they
  are warped with a projective `matrix3d` (`--face-warp`, worked out in
  `layout()` from the room's geometry), because a ring's centre moves off
  the spindle with the square of its radius: the outer grooves follow the
  outline while the run-out closes in evenly round the label. The grooves are white on
  black vinyl and `mix-blend-mode: overlay` on a coloured pressing, so a
  colour isn't washed out.

### The tonearm

The photos have no tonearm, only its base pillar. `RoomArm`
(`src/components/album/RoomArm.tsx`) draws the arm in 3D over the photo with
three.js (`src/lib/tonearm.ts`, loaded lazily on first use):

- **Camera.** An orthographic camera tilted down by `asin(ry / rx)`: that is
  the angle at which the record's circle becomes the photo's ellipse, so the
  arm lines up with no per-room tuning beyond the pivot. World units are the
  photo's pixels at 1536 × 1024, with the origin at the spindle on the
  record's surface.
- **Model.** Built in code: an S-shaped brushed tube, a gimbal, a knurled
  counterweight, an anodised headshell, a cartridge with its lead wires, and
  an arm rest. It is built to prog-art's proportions and scaled to each room
  by the pivot-to-spindle distance. The stylus sits on the record's surface.
  The same scene draws the centre spindle: a chrome pin with a rounded tip
  standing out of the label, sized to the record (`R * 0.024` across,
  `R * 0.085` tall), whose shadow falls on the label.
- **Light.** A neutral studio environment for the reflections, so the metal
  reads as steel, with warm key and rim lights for the room. Shadow-catcher
  planes on the record and the plinth darken the photo under the arm.
- **One renderer.** Every room's arm is drawn by a single shared WebGL
  renderer, environment map and arm model (`getEngine` in `tonearm.ts`).
  An intersection observer delays loading the renderer until the deck
  enters the crop and pauses the arm when it goes offscreen. The first room
  runs `compileAsync` and draws a warm-up frame with a 1024px shadow map.
  A WebGL fence lets the page keep responding while the GPU finishes setup.
  Each room adds its own shadow catchers, arm rest, spindle and camera. Each `RoomArm` canvas is a 2D canvas: a draw renders into a
  corner of the shared canvas and copies the frame across. The home hero
  mounts a new room on most switches, and a renderer per room made every
  switch stutter. The renderer is disposed 30 s after the last room lets go.
- **Motion.** The arm is either down on the lead-in or parked on its rest.
  Between the two it lifts on the cue, swings, and lowers with a soft settle
  (`LIFT_MS`, `SWING_MS`, `LOWER_MS`). Once down, it rides a slight warp in
  the record: a faint rise and fall (`WARP_LIFT`, about 1–2 px at the stylus)
  once a turn, timed to the record's spin (`TURN_MS`, or `TURN_FAST_MS` at 45).
  It samples 60 times a turn and redraws only after the lift changes by
  at least `WARP_STEP`. The cue delay holds the last frame. Reduced motion
  jumps straight to the pose with no warp; without WebGL there is no arm.

`ReleaseRoom` drives it. The arm cues in once its room shows. Before the
next record it lifts and parks, whichever room that record is in: then the
record swaps under it (same room) or the whole room crossfades (another room,
once its photo has loaded), and the arm cues back in. If the arm never reports
back, the swap goes ahead after 3.5 s anyway.

When the park happens depends on who knows the change is coming. The home
hero sets `ending` about two seconds before its timer is up
(`ARM_MOVE_MS` plus a little), so the arm parks at its normal pace and the
swap lands the moment `active` changes. A change with no warning (a click on
next, previous or a numbered bar) parks at twice the speed (`quick`) and then
swaps. Either way `onShown` reports the record actually on show, which the
hero uses for its credit and colours, so the text never runs ahead of the
room. Of the hero's 10 s per record, the arm cues in for about 2.5 s, plays
for about 5.5 s and parks for 2 s.

### Scrobble clouds

Scrobbling from the album band doesn't speed the record up. Instead
`ScrobbleSky` (`src/components/album/ScrobbleSky.tsx`), passed as
`ReleaseRoom`'s `overlay`, lifts each track off the record as a small 3D
cloud with its position and title on it. It is drawn with three.js
(`src/lib/scrobbleClouds.ts`), which loads on the first scrobble:

- **Camera.** A perspective camera placed so the z = 0 plane maps 1:1 onto
  the room's box, so clouds start at the record's centre (the photo's
  `fx`, `fy`) wherever the layout puts it.
- **Clouds.** Each one is built from lumpy, smooth-shaded spheres: a
  flat-bottomed base, a row of puffs along the label, billows of uneven size
  on top (one of them a taller crown, off-centre), small puffs tucked in round
  the ends, and some fill behind so it reads round as it turns. A soft glow
  on a plane behind hazes the silhouette. The label is a canvas texture
  (display font, mono position) on a plane just in front, with an empty
  ring that fills with a red tick once the count passes the track.
- **Light.** The puffs have their own shader (`PUFF_FRAGMENT`), not a lit
  three.js material: lit puff by puff a cloud looks like a pile of balls. Each
  puff's normal is blended with the normal of the whole cloud (an ellipsoid
  round its centre), so the cloud takes the light as one soft volume and the
  puffs only add relief. A warm key from the upper left, a cool mauve shadow
  that deepens towards the underside, darker creases between puffs, the
  room's flood from the upper right and bounced up from below, and a faint
  glow at the silhouette. There are no scene lights or environment map.
- **Motion.** A cloud pops up off the record, rises on a gentle S-curve while
  it turns, edges towards the camera, and evaporates puff by puff, the edges
  first (`CLOUD_DRIFT_MS`, 6s). Each rise is capped so the cloud has gone before it reaches the header (`ReleaseRoom` passes its `topInset` as the ceiling). When Last.fm answers, a bigger cloud
  ("Scrobbled 12 tracks", or "12 of 14") rises more slowly, hangs, and goes.
  A failed scrobble evaporates whatever is in the air. It draws only while
  clouds are up. Reduced motion draws nothing (the band's readout says the
  same), and nor does a browser without WebGL.

The album page paces the button for the clouds: the first track lifts after
`CLOUD_LEAD_IN_MS` (300 ms), then one every `cloudTrackMs(tracks)`: 850 ms for
an LP, quicker for a long tracklist (about 9s in all, never under 380 ms).
There is no sleeve sticker in the room.

A translucent wash tints the room with the flood, as on `/tv`. The
[room tint mask](./utilities.md#getroomtinturl) protects the sleeve and record. The page sets `room: true` in `usePageFlood`, and the header is
see-through over the room until it scrolls (`overRoom` in `Navigation.tsx`);
the room is pulled up under it with `-mt-16`.

The layout is a port of `TvRoom`'s: the photo covers the box, the sleeve
is sized against the box, and the stand and turntable are framed together
when both fit (just the stand on phones).

### Several records (home)

The home hero passes its latest additions. Records in the same room
crossfade in place; a record in another room crossfades the whole room.
A room only shows once its photo has loaded and decoded, and the previous
record stays up until then, so switching never fades through black. Before the first room arrives the
box holds a dim wash of the flood (`--room-wash`, set from `tint`; `.release-room`
in `player.css`). The next room preloads just its photo at low priority.
Only the room on show, a requested room and the outgoing room mount
their additional layers, vinyl and tonearm.

### The band

The credit sits on the room itself, on glass, rather than on a solid band of
the flood (`.glass-band` in `player.css`). The moving photo fades into the
page ground behind the band, the text is cream, and the flood only
warms the glass (`--band-tint`). From `lg` the whole band lies over the photo,
and the shared `.release-hero` targets `80svh` with a width-based minimum
to keep the sleeve clear of the links on short screens. Below `lg` the
room targets `62svh` and the stacked credit straddles the
photo's bottom edge by 120px (`--glass-over`). `useGlassBand`
(`src/hooks/useGlassBand.ts`) measures the band and gives the room its
`bottomInset`, so the stand centres in what the header and the band leave.
The scrobble pill is cream (`GLASS_TONE`, `src/lib/glassBand.ts`).

One row: a details line, the title in `.room-title-box` (a
fixed-height, one-line box the title scales into with `FitTitle fitHeight`
and `whitespace-nowrap`, so the band keeps its height between records), the
artist line, and actions on the right. The album band's actions are
`AlbumScrobbleButton` and icon buttons with the services' brand icons
(`serviceIconFor`) and the Thread. While scrobbling, the genres give way
to the track being scrobbled. The home band's actions are the 01–08
progress bars with previous / next.

## Which room

`releaseRoomFor()` (`src/lib/releaseRooms.ts`) picks the record's `/tv`
room: `tvRoomFor(genre_names, styles)` in `src/lib/tv.ts`, the room of its
first genre channel (the living room, `shelves`, when it has none). So a
record plays in the same room on its album page, the home page and TV.

## Assets

- `public/release-rooms/<room>-{hi-res,medium}.webp`: 4608 and 3072 wide,
  3:2, one per `/tv` room id. `getReleaseRoomUrl(room, size)`.
- `public/release-rooms/vinyl-{grooves,sheen}.webp`: the record textures.
- `src/config/release-rooms.json`: each room's board, record and arm-pivot
  geometry, written by the script below.
- `assets/release-rooms/arms.json`: the arm pivots, by hand.

### Making or redoing a room

1. Generate the photo with Codex (`codex-image`, 1536×1024). The prompt
   needs, square to camera, a record stand holding a square board filled
   with flat chroma-key green (`#00FF00`), left of centre, about 30% of the
   width; and a turntable right of centre, seen from slightly above, with a
   flat green record and a small white centre label. The turntable has **no
   tonearm**: only its short round base pillar, behind and right of the
   platter. Nothing else green. (The current originals were made by giving
   Codex the earlier photo, which had an arm, and asking it to take the arm
   off; their prompt logs say so.) Generate into a folder of its own (a running
   `codex-image.sh` collects every new image in its output folder), then save
   it as `assets/release-rooms/<room-id>.png` with its prompt log as
   `<room-id>.txt`. All the originals and their prompts are there (see
   [assets/README.md](../../assets/README.md)).
2. Key it:

   ```bash
   uv run --with numpy --with scipy --with opencv-python-headless --with pillow \
     scripts/process-release-rooms.py <room-id>
   ```

   With no id it does every room. The script upscales the original 4× first
   (the `codex-image` finisher, cached in `assets/.upscaled/release-rooms/`).

   The record's outline is an ellipse fitted to its green, drawn
   anti-aliased. The script warns when key green is still visible.

   Before keying, add the room to `assets/release-rooms/arms.json`: the
   centre of the arm pillar's top, in px at 1536 × 1024, measured by eye.
   The script copies it into the room's geometry as `arm`. A room without
   it has no 3D arm.
3. A new room id must exist in `TV_ROOMS` (`src/lib/tv.ts`).

`scripts/make-vinyl-textures.py` redraws the record textures (seeded, so a
rerun gives the same record).
