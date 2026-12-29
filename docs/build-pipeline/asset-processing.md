# Asset Processing

This document covers the image processing, color extraction, and OG image generation pipelines.

## Image Processing

### Overview

```mermaid
flowchart LR
    Source[Hi-Res Images<br>1400px+] --> Sharp[Sharp Library]
    Sharp --> Medium[Medium<br>800px]
    Sharp --> Avatar[Avatar<br>128px]
```

### Process Images Script

**File:** `scripts/process-images.js`

**Usage:**
```bash
# Process all images
pnpm run process-images

# With caching
pnpm run process-images -- --cache-dir node_modules/.cache/assets/images
```

**What it does:**
1. Scans `/public/album/` and `/public/artist/` for hi-res images
2. Generates medium (800px) versions for albums
3. Generates medium (800px) and avatar (128px) for artists
4. Copies processed images to dist directory

An artist's `medium` and `avatar` are made from its photo source: the fanart
chosen as the artist photo in the scrapper (`source` in its `-image.json`,
`src/lib/artistPhotoSource.ts`), else the `-hi-res.jpg`. The `avatar` is cut
round the faces from the notes (`avatarCrop`: room for hair and shoulders,
never tighter than the short side over 1.8), not from the middle; the crop is
part of the cache key, and is scaled when an upscaled photo kept its
proportions. The dev server's on-demand sizes (`vite.config.ts`) do the same.

After processing (or copying from the cache), the script hard-links every
`*-hi-res.jpg` from `public/` into the output directory next to the
generated `medium` and `avatar` files, plus, for an artist, the fanart its
`-image.json` uses: the artist poster's (`fanart.file`) and a chosen artist
photo (`source`), served as they are; the other fanart files stay local. So
the output tree is the complete set the R2 sync uploads. Hard links cost no disk space; it falls back to a
copy across filesystems.

### Image Sizes

| Size | Dimensions | Use Case | Exists For |
|------|------------|----------|------------|
| hi-res | 1400px | Detail views, hero | Albums, Artists |
| medium | 800px | Cards, thumbnails | Albums, Artists |
| avatar | 128px | Small artist icons | Artists only |

**Important:** There is NO `small` size. Never reference it.

### Sharp Configuration

```javascript
// Medium size (800px)
await sharp(hiResPath)
  .resize(800, 800, {
    fit: 'inside',
    withoutEnlargement: true
  })
  .jpeg({ quality: 85 })
  .toFile(mediumPath);

// Avatar size (128px square)
await sharp(hiResPath)
  .resize(128, 128, {
    fit: 'cover'
  })
  .jpeg({ quality: 85 })
  .toFile(avatarPath);
```

### Caching

Outputs are written to the `--cache-dir` (CI) or straight to `dist/`. Before
processing, each hi-res source is SHA-1 hashed and compared with a sidecar
file that sits next to the outputs, e.g.
`album/<slug>/<slug>.hi-res.sha1`:

```javascript
const sourceHash = await hashFile(hiResPath);

if (outputsExist(outputPaths) && readSidecar(outputPaths) === sourceHash) {
  // Skipping (cached)
} else {
  await processImage(hiResPath, outputPaths);
  writeSidecar(outputPaths, sourceHash);
}
```

The check is content-based on purpose. An earlier version compared mtimes,
but a fresh git checkout stamps every source with the current time, so in CI
the whole cache looked stale and all ~4,700 images were re-encoded on every
run. Hashing also means replaced artwork (same filename, new bytes) is
regenerated, which an existence-only check would miss.

The sidecar files are copied into `dist/` along with the images, but the R2
sync only globs image extensions, so they are never uploaded.

---

## Color Extraction

### Overview

```mermaid
flowchart LR
    Image[Hi-res sleeve] --> Resize[Resize to 72x72]
    Resize --> Lab[Pixels to OKLab]
    Lab --> Swatches[k-means k=8: swatches, dark area, tint]
    Lab --> Candidates[k-means k=6 on colourful pixels]
    Apple[Apple Music artwork colours] --> Candidates
    Candidates --> Score[Score and pick flood]
    Swatches --> Palette[Palette]
    Score --> Palette
    Palette --> JSON[album-colors.json]
    Swatches --> SW[album-swatches.json]
```

### Generate Colors Script

**File:** `scripts/generate-album-colors.js`

**Usage:**
```bash
pnpm run generate-colors

# Redo every album (about a minute for ~3,700 albums)
node scripts/generate-album-colors.js --force

# Redo one album, e.g. after replacing its sleeve
pnpm run generate-colors --only fudge-38794683
```

Both scripts can also be run from Scrapper.app (a record's or artist's own menu, and **Site
assets**); see [desktop-app.md](../backend/desktop-app.md).

**What it does:**
1. Loads the existing `album-colors.json` and `album-swatches.json` (cache)
2. Walks `collection.json`, reusing any entry whose `v` matches the script's `VERSION`
   and which has swatches
3. Extracts the rest from `public/album/<slug>/<slug>-hi-res.jpg`, with Apple Music
   artwork colours from `public/album/<slug>/<slug>.json`
4. Writes `public/album-colors.json` (palettes) and `public/album-swatches.json`
   (swatches). There is no generated stylesheet.

Everything the frontend needs (flood, ink, ground, glow, secondary, hue, vividness) is
decided here, Apple Music colours included, so every page (tiles, walls, nav, album page,
home hero) shows the same flood for a sleeve.

### Algorithm

All colour work is done in OKLab / OKLCH so "colourful" and "light" match what the eye sees.

1. **Swatches.** The sleeve is downsampled to 72×72 and k-means (k=8) runs over every
   pixel. Near-identical clusters are merged. This gives the sleeve's main swatches
   (with the share of the sleeve each covers), its darkest area and its overall tint.
2. **Flood candidates.** A second k-means (k=6) runs over only the colourful pixels
   (OKLCH chroma ≥ 0.05). Each candidate is the mean of the more colourful half of its
   cluster rather than the whole cluster, so a small bright area (a red logo on black)
   is not averaged away.
3. **Apple Music colours.** `services.apple_music.raw_attributes.artwork` `bgColor`,
   `textColor1` and `textColor2` join as candidates when they cover at least 1% of the
   sleeve, with their score multiplied by 1.1.
4. **Scoring.** Candidates are scored on chroma, lightness (best between OKLab L 0.45
   and 0.8) and coverage; small areas only count when they are properly colourful. The
   best candidate becomes the flood if it scores at least 0.3. Otherwise the flood is a
   pale neutral tinted with the sleeve's own cast (L 0.84–0.92, depending on the
   sleeve's mean lightness).
5. **The rest of the palette:**
   - `ground`: the sleeve's darkest substantial cluster, clamped to OKLab L 0.17–0.24
     and chroma ≤ 0.045. Never pure black.
   - `glow`: the flood, lightened (keeping its hue) until it reaches 3:1 on the ground.
   - `secondary`: the next candidate that differs from the flood by at least 40° of hue
     or 0.18 of lightness, else `null`.
   - `ink`: `#0e0d0c` or `#fbf7ef`, whichever has more contrast on the flood.
   - `hue`: the flood's OKLCH hue as 0–1; `vivid`: the winning score (0 for monochrome
     sleeves, up to about 2.6).

k-means is seeded, so re-running on the same sleeve gives the same palette. Albums with
no hi-res artwork get a default palette (flood `#e8e2d6`, ground `#1c1916`) and no
swatches.

### Output Files

Both files are keyed by `uri_release`, one album per line, in `collection.json` order.
Albums no longer in the collection are dropped. See
[schemas.md](../data/schemas.md#album-colorsjson) for the fields.

**album-colors.json:**
```json
{
  "/album/glastonbury-1994-38527017/": {"v":2,"flood":"#05abcb","ink":"#0e0d0c","ground":"#0a232b","glow":"#05abcb","secondary":"#0f5a97","hue":0.605,"vivid":0.94}
}
```

**album-swatches.json:** up to six `[hex, percentOfSleeve]` pairs, largest first.
```json
{
  "/album/glastonbury-1994-38527017/": [["#183139",23],["#465428",23],["#135084",11],["#efc74e",11],["#9c7f32",10],["#39b7b0",9]]
}
```

The swatches live in their own file because only the album page shows them; in the
palette map they would roughly double the gzipped size of a file every page loads
(about 138 KB for the map, 178 KB for the swatches).

The frontend reads palettes only from these files, through `useAlbumColors`,
`useAlbumColorMap`, `useAlbumSwatches` and `src/lib/sleeveColour.ts`. The old
`album-colors.css` (around 510KB of per-album classes, render-blocking and
unused by any component) is no longer generated or imported.

### Incremental Processing

```javascript
const VERSION = 2; // bump when the algorithm or output shape changes

for (const album of collection) {
  const uri = album.uri_release;
  const kept = existing[uri];
  if (!force && kept?.v === VERSION && existingSwatches[uri]) {
    colours[uri] = kept;             // reuse
    swatches[uri] = existingSwatches[uri];
    continue;
  }
  // ...extract palette and swatches from the sleeve
}

// Rebuilt from collection.json each run, so removed albums drop out
await writeOnePerLine(jsonPath, colours);
await writeOnePerLine(swatchesPath, swatches);
```

Bump `VERSION` whenever the algorithm changes: every older entry is then redone on the
next run, as if `--force` had been passed.

---

### Keeping the committed palettes current

`public/album-colors.json` and `public/album-swatches.json` are committed, and
the CI build only extracts palettes for albums missing from them (or at an older
`VERSION`). If the
committed files fall behind the collection, CI re-extracts the backlog on
every run (at one point 215 albums), and in any incremental build that lacks
the hi-res sources those albums would get the default neutral palette instead.

Two things keep the files current:

- **The output is deterministic.** The JSON carries no timestamp, k-means is
  seeded and entries follow `collection.json` order, so running the script with
  no new albums leaves both files byte-identical.
- **A pre-commit hook regenerates it.** `scripts/git-hooks/pre-commit`
  runs `generate-album-colors.js` and stages both `album-colors.json` and
  `album-swatches.json` whenever a
  commit includes album artwork (`public/album/*/*-hi-res.jpg`) or
  `public/collection.json`. `pnpm install` installs it into `.git/hooks`
  via the `prepare` script (`scripts/install-git-hooks.js`); run
  `pnpm run hooks:install` to install it by hand. The installer never
  overwrites a hook it did not create, and does nothing in CI.

---

## Artist Image Notes

**Files:** `scripts/generate-artist-images.js`, with the Vision helper
`scripts/lib/vision-detect.swift`

Every artist photo gets a small JSON file next to it,
`public/artist/<slug>/<slug>-image.json` (about 4 KB), saying where the faces
and subject are, what colours its backdrop and edges are, how colourful the photo
is, the colours across it, and which TheAudioDB fanart (if any) the artist poster
uses and where its faces are. The artist page uses it to pick the poster's photo and
crop it round the faces (see [artist-wall.md](../frontend/artist-wall.md)); the
artist card uses it to place the photo in its round frame. The shape is in
[schemas.md](../data/schemas.md#artist-image-json-artistslugslug-imagejson).

### Requirements

The face and subject detection uses Apple's Vision framework, so the script runs
**on a Mac only**:

| Need | Why | Check / install |
|------|-----|-----------------|
| macOS 12 or later | Vision's person detection (`VNDetectHumanRectanglesRequest`) | `sw_vers` |
| Xcode Command Line Tools (for `swiftc`) | Compiles the Vision helper on first run | `swiftc --version`, else `xcode-select --install` |
| Node.js + `pnpm install` | Runs the script; `sharp` measures the colours | as for the rest of the repo |

Full Xcode is not needed. On first run (and whenever `vision-detect.swift` is newer
than the binary) the script compiles the helper to
`node_modules/.cache/russfm/vision-detect`, which takes a few seconds. On Linux or
Windows the script prints a warning and writes nothing.

### When to run it

It is **not** part of `pnpm run build` and does not run in CI (GitHub Actions runs on
Linux), so the files are generated locally and committed, like the scrapper's own
output. Run it whenever the scrapper adds artists:

```bash
# 1. Scrapper adds or updates artists (writes public/artist/<slug>/<slug>-hi-res.jpg)
scrapper collection --resume

# 2. Measure the new photos (any without an -image.json; the rest aren't read)
pnpm run generate-artist-images

# 3. Commit the new -image.json files with the scrapper output
git add public/artist
```

Options:

| Command | Does |
|---------|------|
| `pnpm run generate-artist-images` | Default: only artists with no `-image.json` yet (a no-op run takes well under a second) |
| `pnpm run generate-artist-images -- --full` | Redo every artist (two or three minutes for ~1,270 photos and ~2,000 fanart). `--force` is an alias |
| `pnpm run generate-artist-images -- --only genesis` | Redo one artist (folder slug), whether or not it has a file. Takes a comma-separated list too (`--only 'genesis,yes'`) and can be repeated |

Because the default run only looks for missing files, **a replaced photo is not
picked up by it**: rerun that artist with `--only <slug>`, or everything with
`--full`. Likewise, after bumping `VERSION` in the script (do that whenever the
measurements or output shape change), run `--full`; the default run prints how
many files are from an older `VERSION` as a reminder. Each file records the
photo's `hash` (first 16 hex chars of its sha1) for reference.

### What it measures

0. **Bars cut first** (`scripts/lib/letterbox.js`, sharp on the full-size photo):
   letterbox or pillarbox bars, flat near-black or near-white bands a photo was
   pasted onto, are cut off the `-hi-res.jpg` itself (rewritten as a quality 92
   JPEG) before anything is measured. Printed into the flood the bars vanish, so
   the photo looked short and floating (Cream's was 1200×1200 with 152px of black
   above and below). A bar has to be at least 1.5% of the photo, nearly every pixel
   on each of its lines within 18 of one colour, and end in a straight edge where
   at least half the next line changes; so a real black studio backdrop, whose
   first non-black line is just the top of a head, is kept. When one side passes
   but the opposite side starts the same shade and fails (a scanned print's ragged
   border, an album cover floating on black), neither is cut, to avoid a lopsided
   crop. Two extra lines go with each bar for the JPEG fringe. The run logs
   `✂️  <slug>: cut bars, W×H → W×H`; a photo without bars is left alone, so reruns
   change nothing. The build's `avatar`/`medium` sizes follow on their own (the
   image cache is keyed on the hi-res file's content).
1. **Faces, people, subject** (Vision, via the Swift helper): the script starts the
   helper once, writes every photo path to its stdin, and reads one JSON line back
   per photo (`faces`, `people`, `salient` boxes, normalised, origin top-left). Faces
   under 0.5 confidence and people under 0.3 are dropped.
2. **Placement**: `subject` is the union of the people and faces (or padded faces,
   or the salient box when nobody is found); `focus` is the centre of the faces, or
   the upper part of the subject.
3. **Colour** (sharp, on a 48×48 sample): the backdrop (top quarter plus the outer
   columns) and each edge get an average colour, relative luminance and evenness;
   the backdrop also gets a `tone` (`light` at relative luminance ≥ 0.214, about
   0.5 in sRGB). The left, right and top edges also get a 12-stop `profile`: the
   outer two pixels averaged and smoothed along the edge. The page draws these as
   soft gradients to carry the photo on past its edge. The whole sample also gives
   `chroma`, the 95th percentile of each pixel's channel spread: 0 for a
   black-and-white photo, a little above for a toned print.
4. **Colour strips** (sharp): the average colour of 32 vertical strips across the
   photo (`columns`), and of the bottom eighth of each strip (`bottoms`). Fanart
   gets both too. (The artist hero used them for its flood until the poster wall
   replaced it on 2026-11-04; `phoneCrop` still returns the crop's bottom colour.)
5. **Fanart** (v5): when the scrapper has stored TheAudioDB fanart beside the photo
   (`{slug}-fanart01.jpg` …, `scrapper backfill-fanart`), and the artist's
   `raw_data.overrides.fanart` (set with `scrapper artist "<name>" --fanart 1,2` or the
   **Fanart** field, for when TheAudioDB files someone else's photo under them) allows it,
   every one goes through
   Vision and gets its chroma and colour strips. One is
   picked for the artist poster: colour photos only unless all are black and
   white; among those TheAudioDB's own order, the first with faces and a third
   of the photo clear beside them, else the best scored (faces, room beside them,
   bigger faces). Its notes are written as `fanart`, except when the pick is
   black and white and the artist's own photo is in colour: colour wins across
   both. 764 artists have fanart and 732 use it; 51 only have black-and-white
   fanart, and 19 of those keep it (their own photo is black and white too).
6. **Hand-set choices** (from the scrapper, `raw_data.overrides` in `<slug>.json`;
   no file is ever changed for them): `hero` (`photo` or `fanart02`) forces the
   poster's image over the automatic pick; `photo` (`fanart01`) makes a
   fanart the artist photo: the notes then measure that file instead of the
   `-hi-res.jpg` and say so in `source`, and the site's build makes the
   `medium` and `avatar` sizes from it (below).

The Vision helper runs in batches of 300 photos, one process each: a single
process for the ~3,250 photos and fanart ran out of memory part way and stopped
answering, silently. The run warns if any photo gets no answer.

### Finding photos to replace

`pnpm run report-artist-images` reads every `-image.json` and lists the photos that
don't suit the artist hero, most-collected artists first: no photo, tiny (under
500px), low resolution (under 800px; the poster is up to about 900px wide, so these
look soft on a retina screen), no person found, black and white, no face found
(the poster can't crop round anyone), and faces under 7% of the photo's height. Only
the artist's own photo is judged: the 732 artists whose hero uses fanart show that on desktop.
`--all` adds dark backdrops, which make a dark flood (hundreds, so opt-in). `--issue <name>` narrows it,
`--limit 0` lists everyone, and `--csv` writes the lot as CSV. After each group,
and once at the end for everything listed, it prints the command to re-measure
those artists, ready to paste once their photos are replaced, e.g.
`pnpm run generate-artist-images -- --only 'pixies,suede'`.

### Output and deployment

The files ship with the site: the worker build keeps JSON under `public/artist/`,
so they are served from the site origin, not R2. Only the artist page fetches one,
for the artist being shown.

Committing them has one side effect on deploy. The R2 sync treats any changed file
under `public/artist/<slug>/` as a changed artist and re-uploads that artist's images
(`--force`). A normal run touches only the artists that changed, but committing the
full set, or a `--full` run, re-uploads every artist's images once.
It's harmless, just a longer sync.

### Troubleshooting

- **`Vision helper unavailable` / `swiftc` not found**: install the Command Line
  Tools (`xcode-select --install`), or point at them with
  `sudo xcode-select -s /Library/Developer/CommandLineTools`.
- **Helper misbehaves after a macOS or Xcode update**: delete
  `node_modules/.cache/russfm/vision-detect`; the next run recompiles it.
- **A new artist's poster shows their own photo, centred**: its `-image.json` is
  missing (no fanart pick, no faces), so run the script and commit. The page
  falls back cleanly, so nothing breaks in the meantime.
- **Replaced a photo but the placement didn't change**: the default run only fills
  in missing files, so rerun that artist with `--only <slug>`.
- **The poster crops an artist badly**: rerun with `--only <slug>` after
  replacing the photo. The crop rules live in `phoneCrop()` in
  `src/lib/artistImage.ts`, not in the script.

## OG Image Generation

### Overview

```mermaid
flowchart LR
    Photo[Room / wall / ledge photo] --> Scene[cutoutScene: artwork in the cut-outs, shade, flood tint]
    Art[Sleeve or artist photo] --> Scene
    Scene --> Card[Satori card: scene + flood band]
    Colors[Album colours] --> Card
    Card --> Sharp[Sharp]
    Sharp --> PNG[og-image.png]
```

### Generate OG Script

**File:** `scripts/generate-og-images.ts` (run with `tsx`), sharing its pieces with the
TV and genre cards through `scripts/lib/og-kit.ts`: the Archivo / JetBrains Mono
fonts in `scripts/og-fonts/`, the satori helpers, and `cutoutScene()`, which
composites real artwork into a site photo's cut-outs (the album page's listening
rooms, the artists' poster walls, the /albums ledge), multiplies the photo's shade
layer over it where it has one, tints the room with the sleeve's flood (soft-light)
and crops a 1200×420 window. Every card is that scene over a 210px flood band.

**Usage:**
```bash
pnpm run generate-og                                   # everything, into dist/

# With caching (CI)
pnpm run generate-og -- --cache-dir node_modules/.cache/assets/og

# One kind, or the cards whose name or slug contains some text (handy for checking a design)
pnpm run generate-og -- /tmp/og --only album --match "requiem"
```

### Image Types

| File | Caching | Card |
|------|---------|------|
| `album/<slug>/og-image.png` | Cached | The record's listening room (`tvRoomFor` → `src/config/release-rooms.json`, as the album page's hero): the sleeve on its stand and a black disc on the platter with the sleeve printed on its label, framed so stand and turntable fill the card; band with year · label · format in mono, the title in Archivo condensed and the artist |
| `artist/<slug>/og-image.png` | Cached | The artist's poster wall (the room most of their records play in, `src/config/artist-walls.json`): their fanart (else their photo, else their newest sleeve) cropped round the faces into the poster, under the wall's shade; band with "Artist · N records · top style" and the name |
| `og-image.png` | **Always redrawn** | The /albums ledge (`src/config/index-headers.json`) with the eight newest sleeves (box set members excluded) on the shelf; band with "RUSS.FM" in Archivo extended and the record and artist counts |

The band takes the lead sleeve's flood and ink (`album-colors.json`): the record's
own, the artist's newest record's, and for the site the most vivid of the newest
three. Text goes through `latin()`, since the font subsets only draw Latin.

Cards are PNG with a dithered 256-colour palette, about 250KB each (a full-colour
PNG of the same scene is about 1MB). The file names stay `og-image.png` because
`generate-static-meta.mjs`, `build-worker.js` and the R2 sync all expect them.

### Design versions and the cache

Album and artist cards already in the target are kept, so CI only draws new
records. The target holds `og-version.txt`; when it doesn't match `OG_VERSION` at
the top of the script, every card is drawn again and the file is rewritten at the
end of a full run. **Bump `OG_VERSION` whenever the card design changes**, or the
cache keeps serving the old cards. A full redraw takes about 0.27s a card (roughly
20 minutes for the whole collection). `--only` and `--match` runs never write the
version file.

### Artist Skip List

`scripts/og-skip.json` lists artist slugs that should never get an OG card,
for example session musicians with no artwork anywhere:

```json
{ "artists": ["chris-hague", "joel-white", "ocean-machine"] }
```

`generate-og-images.ts` skips them before doing any work, and
`generate-static-meta.mjs` points their page's `og:image` at the site-wide
`/og-image.png` instead of the per-artist card, so social previews never reference
a missing file. Artists with no image at all are reported ("no artwork") and
skipped too.

### TV and genre cards

**File:** `scripts/generate-og-sections.ts` (`pnpm run generate-og-sections`, add
`-- --only tv` or `-- --only genres` for one set). It shares `scripts/lib/og-kit.ts` with
`generate-og-images.ts`, runs in `pnpm run build` and in the deploy workflow after
`generate-og`, and writes 1200×630 JPEGs to `public/og/`
(gitignored, rebuilt every run in about 30 seconds) so the worker build ships them:

| File | Page | Card |
| --- | --- | --- |
| `og/tv/index.jpg` | `/tv` | Latest additions' room with a sleeve on the set, "russ.fm/tv" band |
| `og/tv/<channel>.jpg` | `/tv/<channel>` | The channel's room, tinted, with its newest bold sleeve on the set; band with the channel number and name |
| `og/tv/guide.jpg` | `/tv/guide` | Guide band and seven channels' programme blocks in sleeve colours |
| `og/genres.jpg` | `/genres` | "Genres" with the 14 biggest genres as chips in their lead sleeves' colours |
| `og/genre/<slug>.jpg` | `/genre/<slug>` | Lead sleeve's flood, the name in condensed type, a record slid out of its sleeve with two sleeves behind, counts and year span |
| `og/manifest.json` | — | Channel list and counts for `generate-static-meta.mjs` |

- It imports `buildChannels` from `src/lib/tv.ts`, so the channels match the site.
  Genre slugs and groups copy `generate-static-meta.mjs` (genre names plus styles).
- The lead sleeve is the most vivid of a page's first three records, as on the site.
- Room shots are composited with Sharp: the room photo from `public/tv-rooms/`, a
  40% soft-light wash of the sleeve's flood cut back to the room's alpha, and the
  sleeve in the cut-out screen. Sharp extracts before it composites, so the shot is
  flattened first and then cropped.
- Type uses static instances of the site fonts in `scripts/og-fonts/`, because
  Satori can't use variable fonts or woff2: Archivo condensed black (62% width),
  extended black (125%) and semi-expanded extrabold (112%), JetBrains Mono 500 and
  Hanken Grotesk 600. They were cut from the `@fontsource-variable` files with
  fontTools' `varLib.instancer`; redo that if the site's fonts change.
- Characters the Latin subsets can't draw are dropped from titles, so they don't
  render as boxes.

`generate-static-meta.mjs` points `/genre/<slug>` at its card when the file exists
(else the site card) and writes `/tv`, `/tv/guide`, `/tv/<channel>` and `/genres`
pages from the manifest. Video links (`/tv/<channel>/<video>`) aren't static: the
worker (`injectTvVideoMeta` in `_worker.js`) titles them from `tv.json`
("Playgirl – Ladytron | Russ.fm TV") with the video's YouTube still as the image
(`maxresdefault` when YouTube has one, checked once per isolate, else `hqdefault`).
Artist channels are dynamic too: `injectTvArtistMeta` gives `/tv/artist/<slug>`
"Steven Wilson on TV | Russ.fm" with the artist's OG card, and
`/tv/artist/<slug>/<video>` the video's title and still ("Playing on Steven Wilson's
channel"). Artist names come from `collection.json`, cached per isolate.

### Image Specifications

- **Dimensions:** 1200x630px (standard OG size)
- **Format:** PNG
- **Layout:**
  - Left: Album artwork (550x550px)
  - Right: Album info (title, artist, year, genres). The year is `year_original`,
    falling back to `date_release_year`

### Satori Template

Album cards take their colours from the album's `album-colors.json` palette through
`ogColours()`: the sleeve's `ground` as the background, cream (`#fbf7ef`) text, and
`glow` for accents (the artist name and the site mark).

```javascript
function ogColours(palette) {
  if (!palette) return null;
  return { background: palette.ground, foreground: '#fbf7ef', accent: palette.glow };
}
```

Cards already in the CI cache (`node_modules/.cache/assets/og`) are not redrawn, so
they keep their old colours until that cache is cleared.

```jsx
const template = (
  <div style={{
    display: 'flex',
    width: '1200px',
    height: '630px',
    background: colors.background
  }}>
    {/* Album artwork */}
    <div style={{
      width: '630px',
      height: '630px',
      display: 'flex',
      alignItems: 'center',
      justifyContent: 'center'
    }}>
      <img
        src={albumImageBase64}
        width={550}
        height={550}
        style={{ objectFit: 'cover' }}
      />
    </div>

    {/* Album info */}
    <div style={{
      flex: 1,
      padding: '40px',
      display: 'flex',
      flexDirection: 'column',
      justifyContent: 'center',
      color: colors.foreground
    }}>
      <h1 style={{ fontSize: '48px', fontWeight: 'bold' }}>
        {album.title}
      </h1>
      <p style={{ fontSize: '32px', color: colors.accent }}>
        {album.artist}
      </p>
      <p style={{ fontSize: '24px' }}>
        {album.year}
      </p>
      <div style={{ display: 'flex', gap: '8px', marginTop: '16px' }}>
        {album.genres.slice(0, 3).map(genre => (
          <span style={{
            background: colors.accent,
            padding: '4px 12px',
            borderRadius: '4px'
          }}>
            {genre}
          </span>
        ))}
      </div>
    </div>
  </div>
);
```

### Font Loading

```javascript
import { readFileSync } from 'fs';
import { resolve } from 'path';

// Load Inter font
const interRegular = readFileSync(
  resolve('./node_modules/@fontsource/inter/files/inter-latin-400-normal.woff')
);

const interBold = readFileSync(
  resolve('./node_modules/@fontsource/inter/files/inter-latin-700-normal.woff')
);

// Use in Satori
const svg = await satori(template, {
  width: 1200,
  height: 630,
  fonts: [
    { name: 'Inter', data: interRegular, weight: 400 },
    { name: 'Inter', data: interBold, weight: 700 }
  ]
});
```

### SVG to PNG Conversion

```javascript
import sharp from 'sharp';

// Convert SVG to PNG
await sharp(Buffer.from(svg))
  .png()
  .toFile(`dist/og-images/${slug}.png`);
```

---

## Wrapped Data Generation

### Overview

**File:** `scripts/generate-wrapped-data.ts`

**Usage:**
```bash
pnpm run build:wrapped
```

### What it Generates

- `wrapped.json` with year-by-year data
- Sleeve palettes copied from `album-colors.json` (each release's `colors` and the theme palettes)
- Timeline and insight calculations
- Each release carries `year_original`; `insights.decades` counts by it,
  falling back to `date_release_year`
- A `story` block per year for the /wrapped chapters (`scripts/lib/wrapped-story.ts`):
  per-record UK time added, run time, discs and weight, pressing colours,
  credits and editions, plus the year's artists and their explore-graph links.
  It reads `public/explore/explore.json`, so `generate-explore` runs first.
  Shape: [schemas.md](../data/schemas.md#the-story-block)

### Data Structure

```typescript
interface WrappedYear {
  year: number;
  summary: {
    totalAlbums: number;
    totalArtists: number;
    newArtists: number;
  };
  releases: WrappedRelease[];
  insights: {
    genres: { top: [...], distribution: {...} };
    decades: { "2020s": 15, "2010s": 10, ... };
    timeline: { "January": 5, "February": 3, ... };
    topArtists: [...];
  };
}
```

---

## Development Mode

### On-Demand Processing

In development, images are processed on-demand via Vite middleware:

```typescript
// vite.config.ts
function imageProcessingMiddleware() {
  return {
    name: 'image-processing',
    configureServer(server) {
      server.middlewares.use(async (req, res, next) => {
        // Check if requesting medium/avatar
        if (req.url.includes('-medium.') || req.url.includes('-avatar.')) {
          const sourcePath = getHiResPath(req.url);
          if (existsSync(sourcePath)) {
            const processed = await processOnDemand(sourcePath, req.url);
            res.setHeader('Content-Type', 'image/jpeg');
            res.setHeader('Cache-Control', 'no-cache');
            res.end(processed);
            return;
          }
        }
        next();
      });
    }
  };
}
```

### Benefits

- No need to pre-process for development
- Faster startup
- Only process what's viewed

---

## Utility Scripts

### Check Corrupted Images

```bash
node scripts/check-corrupted-images.js
```

Validates all images and reports any that fail to load.

### Cleanup Old Images

```bash
node scripts/cleanup-old-images.js
```

Removes orphaned processed images not in source.

---

## Performance Tips

### Parallel Processing

```javascript
// Process albums in parallel batches
const BATCH_SIZE = 10;
for (let i = 0; i < albums.length; i += BATCH_SIZE) {
  const batch = albums.slice(i, i + BATCH_SIZE);
  await Promise.all(batch.map(processAlbum));
}
```

### Skip Unchanged

```javascript
// Content hash of the source, recorded in a sidecar next to the outputs
const sourceHash = sha1(readFileSync(sourcePath));
const recorded = existsSync(sidecarPath) ? readFileSync(sidecarPath, 'utf8').trim() : null;

if (outputsExist && recorded === sourceHash) {
  return; // Already processed from this exact source
}
```

### Memory Management

```javascript
// Clear Sharp cache periodically
if (processedCount % 100 === 0) {
  sharp.cache(false);
  sharp.cache(true);
}
```
