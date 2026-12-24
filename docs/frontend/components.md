# Components Reference

This document covers the React components in the russ.fm frontend.

> **Player redesign.** The site uses the "player" design: a dark ground,
> colour floods lifted from each sleeve, big Archivo display type and
> records drawn as physical objects. [`design-system.md`](./design-system.md)
> is the canonical design reference (tokens, type, principles, page
> patterns). This document lists the components that implement it.

## Player components (`src/components/player/`)

All exported from `@/components/player`.

| Component | File | Role |
|-----------|------|------|
| `FloodProvider` | `FloodContext.tsx` | Wraps the app in `App.tsx`. Holds the page's current flood and writes it to `--flood` / `--flood-ink` on `<html>`. Provides two contexts: `FloodValueContext` (the flood / ink value) and `FloodSetterContext` (the setter). |
| `usePageFlood`, `useFloodValue` | `flood-context.ts` | Set / read the page flood. `usePageFlood` reads only the setter context, so a page that sets the flood does not re-render when it changes; `useFloodValue` (the navigation) reads the value. See [Hooks](./hooks.md#flood-hooks). |
| `CoverHero`, `AFTER_HERO` | `CoverHero.tsx` | Cover-led hero section. |
| `HeroRecord` | `HeroRecord.tsx` | Big sleeve with the disc out to the right, shrink-wrap and an optional sticker. The home hero passes `spinning={on}` so only the visible record spins. The album page passes `scene` (from `useScrobbleScene`) and `ringColour` for the scrobble scene; `ringColour` lights the ring on black vinyl, while a coloured disc gets cream (or ink when `look.light`). |
| `Sleeve` | `Sleeve.tsx` | Cover art with a card edge and drop shadow. |
| `Vinyl` | `Vinyl.tsx` | Grooved disc with a coloured centre label, spinning at 33⅓ (or 45). |
| `Sticker` | `Sticker.tsx` | Price-gun label (white stock with notched ends, mono print, a little crooked) stuck inside the sleeve's top-right corner. The home hero, album page and box sets no longer show an "Added" one (the date is in their metadata rows); it is the `HeroRecord` scene's "Scrobbled · 11 tracks" stamp and Wrapped's labels (the album room's scrobble shows as clouds instead). |
| `RecordTile` | `RecordTile.tsx` | A record in a row or grid. Its disc takes the pressing's colour on hover. |
| `FitTitle` | `FitTitle.tsx` | Display title sized to its column: starts at `max` px and shrinks (binary search on `scrollWidth`) until the longest word fits; wraps only between words, balanced. Refits on column resize and once fonts load. A word too long even at `min` (default 20) may break; the artist hero uses `min={28}` so a long single-word name ("HOUSEMARTINS", "65DAYSOFSTATIC") fits a phone column whole. `fitHeight` also shrinks it until the parent's content fits the parent's height (the fixed-height artist hero on desktop), refitting as siblings resize or are added; where the parent's height is auto it never binds. Used for the artist name. |
| `PillLink` | `Pill.tsx` | Rounded link button, outline or solid; external service links get their brand icon. |
| `SectionHeading` | `SectionHeading.tsx` | Plain section title with optional note and "see all" link. |

The class-based pieces (`.sleeve`, `.vinyl`, `.rec`, `.sticker`, `.pill*`,
`.icon-btn`, `.chip`, `.tile` / `.tile-cap`, `.shelf-scroll`,
`.flood-surface`) live in `src/styles/player.css`.

### CoverHero

```tsx
import { AFTER_HERO, CoverHero, HeroRecord } from '@/components/player';

<CoverHero flood={flood} art={<HeroRecord ... />}>
  {/* title, meta, actions */}
</CoverHero>
<div className={cn('mx-auto max-w-[1640px] px-5', AFTER_HERO)}>…</div>
```

| Prop | Type | Description |
|------|------|-------------|
| flood | `Flood` | From `floodFor()`; paints the section background and text |
| art | `ReactNode` | Cover object, usually `HeroRecord`. Sits flush on the bottom edge and hangs over the next section |
| artClassName | `string` | Extra classes for the art column (the album page widens it to the full content width below `md`) |
| splitAt | `'md' \| 'lg'` | Where cover and text go side by side; default `lg`. The album page passes `md` so tablets get a 40vw cover beside the text and the whole hero fits the first screen |
| children | `ReactNode` | Text column (right of the cover once split, above it before that) |
| className | `string` | Optional |

The section after a `CoverHero` must add the `AFTER_HERO` top padding
(`pt-24 lg:pt-36`) to clear the overhanging cover.

### HeroRecord

| Prop | Type | Default | Description |
|------|------|---------|-------------|
| src / srcSet | `string` | – | Sleeve image (use `image-utils`, `hi-res`) |
| alt | `string` | – | Alt text |
| labelColour | `string` | – | Vinyl centre label, normally `flood.ground` |
| looks | `Array<VinylLook \| null>` | – | The pressing's colour for each disc, in order (see [Vinyl colours](./utilities.md#vinyl-colours-srclibvinyllookts)); black without any. The first is the front record and scrobbles; the rest (up to four discs in all) are tucked behind it, each pulled out a little further, the last at `discOut`, so the fan never reaches past a single disc |
| labelText | `string` | – | Small text printed on the label |
| discOut | `number` | `15` | How far the disc sits out of the sleeve, % of width |
| spinning / fast | `boolean` | `true` / `false` | Spin, and spin at 45 (used while scrobbling) |
| sticker | `{ date, background, color, label? }` | – | Optional `Sticker` on the corner |
| stickerOnMobile | `boolean` | `true` | `false` hides the sticker below `md` (the home hero) |
| eager | `boolean` | `true` | Eager-load the image |

**Hover.** On hover-capable devices (and not with reduced motion) hovering the record sets
`--pull: 6%` on `.hero-record`, and every disc slides out that much further, the deeper ones of
a multi-disc set further still so the fan opens. It's a nudge: the discs stay clear of the title
beside the record (18% used to cover it). It only applies while the scrobble scene is idle. The
hero disc idles at a slow 6s turn (`.hero-disc .spin-33`) rather than a true 33⅓, which looked
frantic at that size; the scrobble scene's `spin-45` is unchanged. Each disc's offset is
`calc(<resting shift> + var(--pull) * <lean>)` set inline by `HeroRecord`; the rule is in
`player.css`.

### Sleeve, Vinyl, Sticker

- `Sleeve` — `src`, `alt`, optional `shrinkwrap`, `loading`, `srcSet`,
  `sizes`, `children` (overlays such as the title on an unlinked box set sleeve).
  Uses `handleImageError` for fallbacks.
- `Vinyl` — `label` (centre-label colour, usually the sleeve's dark
  background swatch), `look` (a `VinylLook`: the disc body, pattern, groove
  ink and rim of a coloured pressing, applied as `--vinyl-body` /
  `--vinyl-pattern` / `--vinyl-groove` / `--vinyl-rim`; `.vinyl-lit` honours
  them too), `spin`, `fast`, `text`. Always `aria-hidden`.
- `Sticker` — `date` (ISO), `label` (default `Added`), `footer` (joins the
  top line), `size` (`lg` / `sm` padding and type). `background` and `color`
  are accepted but not printed. Renders nothing for an invalid date; carries
  an `aria-label` with the full date.

### RecordTile

```tsx
<RecordTile album={album} palette={colourMap?.[album.uri_release]} meta="1977 · Vinyl" />
```

Until its cover loads, the sleeve holds a dim wash of the record's flood (`--card`,
`.rec .sleeve` in `player.css`); `ArtistCard` photos do the same with `--accent`.

| Prop | Type | Description |
|------|------|-------------|
| album | `Pick<Album, 'uri_release' \| 'release_name' \| 'release_artist' \| 'vinyl_colours' \| 'vinyl_discs' \| 'boxset_contents'>` | Record to show. `vinyl_colours` (optional) paints the disc as the pressing's colour; `vinyl_discs` and `boxset_contents` are read by the `flood` variant |
| palette | `AlbumColorPalette \| null` | Sets the colour bar (the flood, two-tone with the secondary colour when the sleeve has one) and the disc label (the ground) |
| meta | `ReactNode` | Mono line under the artist |
| showArtist / showText | `boolean` | Default `true` |
| to | `string` | Override the link (defaults to the album page) |
| variant | `'plain' \| 'flood'` | Default `plain`. `flood` mounts the sleeve in a mat of its flood colour (see below) |

The disc slides out of the sleeve on hover and focus (`.rec` in
`player.css`). It is rendered with `spin={false}`: the disc sits behind
the sleeve until hover, and a wall of spinning discs would cost a
compositor layer and a repaint each. For the same reason a coloured
pressing is only painted on first hover or focus (`discLook()` from
[`vinylLook.ts`](./utilities.md#vinyl-colours-srclibvinyllookts)), so a wall of
tiles never carries patterns it has not shown. Callers holding a Wrapped
release or a search result (no `vinyl_colours`) pass them from
[`useVinylColours`](./hooks.md#usevinylcolours). The image is always the `medium`
size.

**Flood variant** (`variant="flood"`, Random picks and the `/albums` grid): the sleeve sits in a mat of its own
flood colour, the album twin of the artists' paper prints (same 5.5% border
and shadow), with the secondary sleeve colour as a 4px lip along the foot and
the text on the ground below. On hover the mat lifts a touch and what is
inside pops out of the top, as `ArtistCard` fans its sleeves: one disc per LP
(`vinyl_discs`, capped at four, each painted with `discLook(vinyl_colours, i)`),
or for a box set the sleeves of up to four of its `boxset_contents`. Landing
spots are `POP_FAN` in `RecordTile.tsx` (after `ArtistCard`'s fan, items at
76% of the cover, on the centre label of each disc the sleeve itself); the
motion is `.rec-pop` in `player.css`. Only the hovered tile's
discs spin. Member sleeves load on first hover. On `/albums` the
`.album-shelves` grid replaces the coloured mat with a wooden rail. The
sleeve stays still while the contents rise on hover or focus.

### RecordShelf and RecordCopies

`src/components/player/RecordShelf.tsx` renders the Home and Artist shelves.
Shelves fit two, three or six items per row. On desktop, artist shelves
with fewer than six titles size the columns to fit the available titles.
Each item is a group of one or more releases. The first sleeve links to its
release. A second sleeve and a disclosure appear for multiple copies.
`RecordCopies` is also used above the album tracklist with the current copy
marked. The shared rail, divider and sleeve notes styles live in
`src/styles/shelves.css`.

The same stylesheet defines `.catalogue-grid` for Albums, Artists, Search,
Browse results, compilation grids and Random picks. It uses two columns by
default, three from 640px, four from 768px and six from 1101px. Each count
divides evenly into a 24-item page. Run dividers and featured artists still
occupy grid cells, so grouped results can have shorter rows.

### PillLink and pills

`PillLink` takes `to`, `children`, `solid?: { background, color }`,
`size` (`sm` | `md` | `lg`), `arrow` (default `true`), `serviceIcon`
(default `true`). External URLs (`http…`) open in a new tab with an
out-arrow; internal paths use `<Link>`. When an external URL's host is a
known service (Spotify, Apple Music, Last.fm, Discogs, Wikipedia, YouTube,
MusicBrainz, GitHub) the pill leads with that brand's `react-icons/si`
icon, so call sites just pass the URL. The host → icon map lives in
`service-icon.tsx` (`serviceIconFor(url)`); add new services there. Pass
`serviceIcon={false}` to drop it. The `.pill` classes are also used
directly on `<button>`s.

### SectionHeading

`title`, optional `note` (dim mono text), `link: { to, label }`, `as`
(`h1`–`h3`, default `h2`), `size` (`lg` | `md` | `sm`) and `children`
(extra controls placed before the link, e.g. sort pills).

## Release room (`src/components/album/ReleaseRoom.tsx`)

`ReleaseRoom` is the album and home hero: room photos with the sleeve on a
stand and the record (`Vinyl`, class `room-vinyl`) spinning on a turntable.
Props: `records` (`RoomRecord[]`: `key`, `room`, `cover`, `alt`, `look`,
`labelColour`, optional `href`), `active`, `tint` (the flood), `fast`
(the record at 45), `overlay` (a render prop laid over the whole room, given
its size, the header's inset and the record's centre: the album page's `ScrobbleSky`),
`topInset` (defaults to the header height), `zoom`. See
[release room](./release-room.md#scrobble-clouds).

## Poster wall (`src/components/artist/PosterWall.tsx`)

`PosterWall` is the artist hero: the artist's fly-poster on a wall photo,
with the poster cut out. Props:

- `wall` (`ArtistWall`)
- `photo`, and optional `photoPosition` and `onPhotoError`
- `name` (overprinted, the page's `h1`)
- `sleeves` (`PosterSleeve[]`: `key`, `src`, `title`, `href`, up to four)
- `tint` (the flood)
- `topInset` (defaults to the header height)
- `zoom`

See [artist poster wall](./artist-wall.md).

`IndexRoom` (`src/components/browse/IndexRoom.tsx`) is the /albums and
/artists header: a photo with a row of slots cut out. Props:

- `room` (`'albums' | 'artists'`)
- `renderSlot(i, { width, height })`: what shows through slot `i`
- `slotClassName`
- `tint` (the flood)
- `topInset` (defaults to the header height)

`IndexPoster` is one /artists poster. It is printed like `PosterWall`'s, with
no sleeves. See [index headers](./index-headers.md).

## Album components (`src/components/album/BoxSet.tsx`)

Used by `AlbumDetailPage` when the album has `boxset_contents`. The disc
list comes from `buildBoxDiscs()` in [`src/lib/boxDiscs.ts`](./utilities.md#box-set-discs-srclibboxdiscsts).

| Component | Props | Role |
|-----------|-------|------|
| `BoxTable` | `boxUri`, `boxTitle`, `discs`, `selected`, `onSelect`, `bottomInset`, `tint` | Places the box and up to four member covers on the [listening table](./release-room.md#box-set-table). |
| `BoxContents` | `boxUri`, `discs`, `selected`, `onSelect`, `colours`, `boxFlood`, `artist`, `memberDiscs`, `accent`, `spotifyIndex`, `artistPage` | Numbered sleeve tabs and one panel with the pressing, tracks and actions for the selected album. |
| `TracklistSide` | `side`, `accent`, `spotifyIndex`, `artistPage` | Shared side heading and track rows for both kinds of album page. Lives in `TracklistSide.tsx`. |

`AlbumDetailPage` owns the selection. On arrival, `null` puts the box
in front and shows the first tracklist. An explicit selection of index
zero brings the first sleeve forward too. The panel remounts on a change
so scrobble progress stays with the album it belongs to.

## Albums components (`src/components/albums/`)

| Component | Props | Role |
|-----------|-------|------|
| `ColourChips` | `albums` (the whole colour-sorted list), `colours`, `perPage`, `currentPage`, `onJump(index)` | The colour wall's header: one paint chip per colour family present (fixed chip colour, name, record count). Clicking a chip calls `onJump` with the index of the family's first record; the page goes to the page holding it. Chips for the families on the current page sit raised and ringed. On phones the row scrolls sideways and keeps the current chip in view. Families come from [`familyJumps()`](./utilities.md#colour-families-srclibcolourfamiliests). |

## Browse components (`src/components/browse/BrowseHeader.tsx`)

| Component | Props | Role |
|-----------|-------|------|
| `BrowseHeader` | `title`, `note`, `current` (`genres` \| `labels` \| `decades` \| `countries` \| `null`), `hidePills`, `children` | Page title in `t-disp` with the count in dim mono beside it, then pills linking the four browse sections (the current one solid). |
| `FacetFan` | `albums` (lead first, up to five), `linked`, `large` | A fan of sleeves that spreads further when the surrounding `.group` is hovered. `linked` makes each sleeve a link; `large` loads the lead at `hi-res`. |
| `FacetCard` | `to`, `title`, `meta`, `flood`, `albums`, `size` (`lg` \| `md`) | A facet as a colour card: the representative sleeve's flood with a `FacetFan`. |

Colours and sleeve picks come from [`facetSleeves.ts`](./utilities.md#browse-sleeve-helpers-srccomponentsbrowsefacetsleevests).

## Genre components (`src/components/genres/`)

| Component | Props | What it does |
|-----------|-------|--------------|
| `GenreDisc` | `families`, `colorMap`, `selected`, `lit`, `labelCover`, `labelColour`, `onSelect`, `onOpen` | The collection as a record on a `<canvas>`: one tile per album in its flood colour, a slice per family laid out by `layoutDisc()`. The picked slice is drawn out and the rest dimmed towards the vinyl; `lit` (a predicate) dims everything it rejects. Hover hit-tests with `hitDisc()` and shows a record card. Slice markers (A1…B6) are real buttons round the rim from `sm` up; the label is a `.vinyl-label` with `LabelCover`. The grooves are drawn once per size to an offscreen canvas. |
| `AllDetail` / `FamilyDetail` / `LitDetail` | see `GenreRecord.tsx` | The band text for each state: counts, style buttons that light a genre, most collected artists, Shuffle and All genres. |
| `FamilyList` | `families`, `selected`, `colorMap`, `onSelect` | Side A / Side B family rows with colour barcodes (a small canvas each). |

Genre colours for the lists come from [`genreColours.ts`](./utilities.md#genre-colours-srccomponentsgenresgenrecoloursts).

## TV components (`src/components/tv/`)

- `TvProvider` wraps the app (inside the router) and owns the site's one YouTube
  player plus the TV tuning, so a channel keeps playing while you browse. `useTv()`
  (`tv-context.ts`) gives pages `tune(channel, videoId?)` (a video already
  playing on another channel moves across without reloading), `go`/`next`/`prev`, `close`,
  `toggleFullscreen`, the current `channel`/`item`/`offset`, the player and
  `setSlot(el)`.
- **Dead videos.** `useTv()` also gives `dead` and `markDead(id)`: the videos found
  not to play during this visit. A video lands there when YouTube refuses it in the
  player (removed, private, embedding disabled), or when its thumbnail is YouTube's
  placeholder for a missing video. The placeholder comes with a 404 but browsers still
  draw it, so `onError` never fires; `isMissingThumb(img)` spots it by its 120 px
  width on load. Next and previous skip dead videos. When a channel runs out of
  playable ones, the TV switches off rather than leaving an error in the mini player.
  `AlbumTv`'s tiles, position and count, and /tv's "Up next" tiles, leave dead videos
  out; `AlbumTv` shows a one-line note when none are left. This catches what dies
  after a scrape; `tv.json` already leaves out what the scrapper's playability check
  found (see [tv.json](../data/schemas.md#tvjson)).
- Its layer sits over the element passed to `setSlot` (the TV page's screen, behind
  the room photo) or, with no slot, floats bottom left as a mini player with a
  sleeve-coloured bar. See [pages.md](./pages.md#tvpage-srcpagestvpagetsx).
- `useTvPlayer(host, { enabled, onEnded, onError })` wraps the YouTube IFrame Player
  API: no controls, starts muted, loads the API only when `enabled`; `time()`,
  `duration()` (YouTube's real length) and `seek(seconds)`.
- `SoundIcon` (`muted`): the TV's sound icon everywhere (band, full-screen bar, mini
  player, album page TV, the on-screen "Sound off" tag). A solid speaker with two waves
  when sound is on, crossed out when muted, so it shows the current state; the
  button's label says what a press does. Drawn solid because Lucide's outline speaker
  turns to mush at 16px.
- `TvMark` (`size`, `cover`, `screen`): the header logo on `/tv` pages, a small CRT in
  the header's text colour with the page's sleeve on its screen.
- `Scrubber` (`elapsed`, `duration`, `onSeek`): the progress line along a bar's
  edge as a `role="slider"`. Pointer click/drag (pointer capture, touch-friendly),
  a taller hit area than the line, a knob and time bubble while dragging, and arrow /
  Page / Home / End keys. `tv-scrub-inset` keeps it inside a clipped box (the
  full-screen bar); `tv-scrub-foot` runs it along the bottom edge of a glass band,
  on a pale track. Used on /tv's now-playing band, the full-screen credit and the
  album page's `AlbumTv` row.
- `AlbumTv` is the album page's YouTube tab: a mini russ.fm/tv. It builds the
  record's own channel from `tv.json` (`albumChannel()` in `src/lib/tv.ts`: release
  order, every video, the room of the record's first genre channel, `home` set to
  the album URL) and shows the room (`TvRoom` at
  `zoom={1.5}`, a little closer than /tv, so the set fills most of the box, with
  a YouTube still under the glass via its `picture` prop until switched on), a
  slim now-playing row on glass over the bottom of the room (`.glass-band
  .album-tv-band`, laid over the photo at every width; `useGlassBand` gives the
  room its `bottomInset`; the sleeve colour only warms the glass)
  (progress along the bottom edge, a `Scrubber` like /tv's once it is on, so you can
  drag or click to seek; previous/play/next, position and title, then
  icon buttons for sound, full screen, YouTube and /tv; the /tv one links to the
  video on the channel it airs on, `item.airsOn`: the record's genre channel, or
  Live for a full concert; when that video is already playing, /tv takes it
  over where it is rather than starting it again)
  and the running order as a row of tiles. Switching on tunes the site-wide TV, so
  leaving the page (or the tab) carries on in the floating player, whose link goes
  back to the record (`channel.home`). The tab is always the TV: a record missing
  from `tv.json` (the scrapper drops full-album rips and audio uploads, so some
  records have no channel-worthy video) gets a channel built from the release's own
  YouTube links (`albumVideosRelease()` + `albumChannel(…, offAir = true)`), with
  titles from YouTube oEmbed (`fetchYouTubeTitle()` in `src/lib/youtube.ts`, leading
  "Artist - " stripped). Those videos don't air on /tv (no `airsOn`, so the /tv
  button goes to /tv) and are `untimed`: no length is shown until YouTube reports it.
  `useTvPlayer` only calls the YouTube player once it is ready (its methods don't
  exist before then).

## Layout primitives (`src/components/layout/`)

| Component | Status |
|-----------|--------|
| `PageContainer` | In use. `standard` gives the `max-w-[1640px]` container with the nav's side gutters and cream text; `hero` goes edge to edge. |
| `EditorialEmpty` / `EditorialSkeleton` | `PageStates.tsx`. In use by the browse and genre pages for empty and loading states (rounded `--ground-2` panel; pulsing tile grid). |

All three are exported from `@/components/layout`.

## Core Components

### Navigation (`src/components/Navigation.tsx`)

Sticky header that shares the page's flood colour.

- Reads `useFloodValue()`: while the page is at the top the header is
  painted in the hero's flood and ink, so header and hero read as one
  surface. After 120px of scroll it turns to near-opaque dark ground
  (`rgba(14,13,12,.97)`, no backdrop blur) with cream text.
- The browser's own toolbar follows the header (the flood at the top, the
  page's `--ground` once scrolled). Desktop Safari 26+ ignores `theme-color`
  and tints its toolbar from the `<body>` background, which it watches live.
  The page is painted by the app root (`min-h-screen` on `--ground`), so the
  body's own colour only shows when overscrolling; `Navigation` sets it to the
  header's colour (`tint`), and the body's existing `transition` fades it.
  The `<meta name="theme-color">` in `index.html` is updated at the same time
  for older Safari, iOS and Chrome on Android. (A fixed strip over the header,
  WebKit's documented source on iOS, did not tint desktop Safari.)
- The logo is `SpinningMark` (a record at 33⅓) beside the `russ.fm`
  wordmark (on `/tv` pages it is `TvMark` instead, and on `/tv` and channel pages the
  header is see-through with cream text over the room until scrolled; on an
  artist page it is see-through too, so the hero photo runs up under it untouched:
  the links keep the flood's ink with a halo of the flood colour (`text-shadow`),
  and the outlined controls (search, Shuffle, Last.fm, menu) get their own pill of
  the flood with the photo blurred behind (`.nav-over-photo` in `player.css`). A
  scrim of the flood used to sit behind it, but it tinted a box across the photo). Over a
  room photo (home, album, /albums, /artists, /stats, /shuffle, /tv) the cream logo and links
  get a soft dark `text-shadow` instead (`.nav-over-room`), so they read over a pale wall. On pages that pass a `cover` to `usePageFlood` (home hero,
  album, artist) the label carries that sleeve; elsewhere the label is the
  page flood (cream on plain pages) with a printed mark so the spin reads.
  The disc uses `.vinyl-lit` (lit rim and highlights) so it reads on the
  dark ground. Once scrolled, the header is the page's tinted `--ground`, fully opaque so a
  title passing under it never shows through.
- `xl+`: Home / Albums / Artists / TV / Explore links, a Browse dropdown, Stats
  and Wrapped as pills. The current page is a solid pill: ink on the flood
  at the top, the flood itself once scrolled, so the colour follows you
  down. Then a pill search field (`/` focuses it) with `SearchOverlay`, a
  Shuffle pill and the Last.fm `UserProfileMenu`. Between `xl` and 1536px
  (iPad landscape is 1366px) the links plus the search field don't fit, so
  search stays the icon button + `MobileSearchModal` (`/` opens it) and the
  Shuffle pill drops to its icon. On the Shuffle page the
  Shuffle pill (and the mobile menu's Shuffle item) runs another shuffle in
  place instead of reloading the page (`shuffleLink()`, `src/lib/shuffleLink.ts`).
- Browse opens `BrowseMenuCards` (`src/components/browse/BrowseMenu.tsx`):
  Overview, Genres, Labels, Decades, Countries and Coloured cards, each painted in its lead
  sleeve's flood with a `FacetFan` of three sleeves. Leads are chosen so no
  two cards share a hue. The facet grouping only runs while the menu is open.
- Below `xl`: search and menu icon buttons (Shuffle and the profile menu
  from `md`). The menu opens a full-screen panel in the flood colour with
  every route in large display type and its count (records, artists,
  genres, labels, decades, countries); the current page has a small
  spinning record beside it. Body scroll is locked while it is open.
  Search opens `MobileSearchModal`.
- No theme toggle.

**Props:** none (uses router and flood context).

### Footer (`src/components/Footer.tsx`)

Dark-ground footer: a colour strip from the last 40 additions along the
top, a large `russ.fm` wordmark with record / artist counts and the date
collecting started, link columns (Collection, Browse, More), pills for the
external links in `appConfig.footer.links.external` and a data-sources and
copyright line. The footer reuses the listening room’s shelves backdrop and
`HeroRecord`. The sleeve and slowly turning record match the page artwork
and pressing, falling back to the latest addition on pages without artwork.
The backdrop fades into the page’s tinted `--ground`. Below 1024px the
record sits below the links. Where view timelines are available, the sleeve
rises into place on scroll. Reduced motion disables the rise and spin.
Counts exclude box-set members and count artists the way the
Stats page does.

### Logo (`src/components/Logo.tsx`)

Spinning record glyph with an optional `className`, used by the Wrapped
presentation.

```tsx
<Logo className="h-8 w-8" />
```

The header and footer use `SpinningMark` and `Vinyl` from
`src/components/player/` instead.

## Artist Components

### ArtistCard (`src/components/ArtistCard.tsx`)

Round artist photo with a ring in the flood colour of the artist's latest
sleeve (the ring widens on hover and focus), name in `t-dispn` and the
record count in mono.

With `records` (up to three, latest first), their sleeves sit hidden behind
the photo, small enough that their corners stay inside the circle, and fan
out above it on hover like a hand of cards: the latest in the middle and on
top, the others tilted out to each side (`.artist-fan` in `player.css`; the
landing spots are `FAN` in the component). The covers load on first hover, so
a page of cards fetches nothing it has not shown.

The photo (`ArtistPhoto`, exported for other layouts such as the ranked
Most records list) is framed from its `-image.json` notes with `circleCrop()`
(`src/lib/artistImage.ts`): every face inside the circle, sitting a little
above the middle, zoomed in up to 1.6× on small or distant subjects. When the
faces fall outside the centred square that `medium` is cut to, the card loads
the `hi-res` photo instead (about one in nine artists). On hover the photo
pushes in on the faces (1.18×, from their middle); photos without faces keep
the gentle 1.05× zoom. The photo fades in once the notes have loaded, so it
never jumps from a centre crop.

With `print` (/artists), the photo is a square print instead of a circle
(`.artist-print` in `player.css`):

- The same crop on a cream paper border, a little askew. The tilt is -2° to
  2°, worked out from the name, so it never reshuffles.
- A strip of tape in the latest sleeve's flood instead of the ring.
- The poster wear screened over it at 22%.

On hover the print straightens and lifts.

| Prop | Type | Description |
|------|------|-------------|
| artist | `{ name, uri, albumCount, image }` | `image` is built by the caller with `image-utils`; `uri` is the `/artist/<slug>/` path |
| palette | `AlbumColorPalette \| null` | Palette of the latest record; neutral ring without one |
| feature | `boolean` | Bigger tile: larger name, count and ring. The caller spans it (`sm:col-span-2 sm:row-span-2`) |
| records | `Pick<Album, 'uri_release' \| 'release_name'>[]` | Up to three records, latest first: their sleeves fan out from behind the photo on hover |
| unit | `[string, string]` | What `albumCount` counts, singular and plural (default `record`, `records`; `WhoTurnsUp` says compilations) |
| print | `boolean` | A taped, slightly tilted photo print instead of the round photo and ring |
| onClick | `() => void` | Render as a button instead of a link |

### RunDivider (`src/components/browse/RunDivider.tsx`)

A cream rack divider card inline in a grid, leading each run. It is as tall
as the tiles, with a tab on top, the label large, an optional small `year`,
and the run's count (`unit`, default artists). The card is textured card
stock (`.run-divider-card` / `.run-divider-tab` in `player.css`: an inline SVG
grain, a light fall from the top, the `poster-wear` scuffs inverted and
multiplied, a worn foot). With `sleeves` (up to three `uri_release`s; /albums
passes each run's first three, which may also be on the shelf beside it) the
records are filed behind the card with their tops showing, as in the home
page's genre bins, and rise on hover (`.run-divider-sleeves`). The runs come from
`src/lib/runs.ts`:

- `letterOf()`: a name's first letter, or `#`.
- `monthRun()`: a month.
- `albumRunOf()`: a record's run for an /albums sort.

Used by /artists and /albums.

### Compilations (`src/components/various/`)

The Various Artists page and the compilation parts of the album and artist
pages (see [pages](./pages.md)), all fed by
[compilations.json](../data/schemas.md#compilationsjson) through
`useCompilations(enabled)`.

| Component | Where | What |
|-----------|-------|------|
| `VariousShelves` | `/artist/various` | Shelf toggle (All, Soundtracks, Anthologies, Series, Tributes, with counts) over a `RecordTile` grid, 24 then Show all |
| `WhoTurnsUp` | `/artist/various` | `ArtistCard`s of the artists with a page who play on the compilations, then the most credited artists without one as name chips |
| `AlsoAppearsOn` | Every other artist page | The compilations the artist plays on, each tile's meta their tracks there |
| `CompilationFaces` | Album hero byline | Up to four overlapping avatars of a compilation's credited artists, ringed in the flood colour |
| index | `number` | Accepted; not rendered |

## Search Components

### SearchOverlay (`src/components/SearchOverlay.tsx`)

Drop-down results panel under the desktop nav search field: a rounded
`--ground-2` panel with a status line, an "All results" pill and an `Esc`
hint, then `SearchResults` in the `compact` layout.

```tsx
<SearchOverlay
  isVisible={open}
  onClose={close}
  searchTerm={term}
  setSearchTerm={setTerm}
  anchorRef={inputRef}
/>
```

### MobileSearchModal (`src/components/MobileSearchModal.tsx`)

Full-screen sheet (`role="dialog"`) with a back button, a pill search
field and `SearchResults` in the `list` layout. Props: `isOpen`,
`onClose`.

Neither `SearchOverlay` nor `MobileSearchModal` builds the Fuse index until it is opened
(`useInstantSearch('', isVisible)` / `useMobileSearch(isOpen)`), so the index is not built on
page load.

### SearchResults (`src/components/SearchResults.tsx`)

Results grouped into Albums and Artists. Every sleeve carries its flood
colour (bar on tiles, edge stripe on rows); artists borrow the colour of
their first matching record.

| Prop | Type | Description |
|------|------|-------------|
| results | `SearchResult[]` | From `searchService` |
| isLoading / isIndexing | `boolean` | Loading states |
| error | `string \| null` | Error message |
| searchTerm | `string` | Current query |
| layout | `'grid' \| 'list' \| 'compact'` | `grid`: `RecordTile`s and `ArtistCard`s (results page); `list`: rows with thumbnails (mobile); `compact`: nav drop-down |
| onResultClick | `() => void` | Called when a result is chosen |
| showLimitMessage / showViewAllLink | `boolean` | Optional footers |

## Music Player Components

### MusicPlayerSection (`src/components/MusicPlayerSection.tsx`)

Embedded player with service selection, used in the album page's
"Listen" section. Tabs, in order: YouTube (when the release has `videos`),
Apple Music, Spotify. YouTube (the `AlbumTv` mini TV) is always the opening
tab when present; only Apple Music and Spotify are remembered as the
preferred service, and that choice opens first on records without videos.

### SpotifyEmbed / AppleMusicEmbed

Service embeds. Both always request the service's dark player theme
(`theme: 'dark'`), since the site is dark-ground only, whatever the
operating system's light/dark setting.

### PlayerToggle (`src/components/PlayerToggle.tsx`)

Show or hide the Listen players (Apple Music, Spotify, YouTube).

## Scrobbling Components

### AlbumScrobbleButton (`src/components/AlbumScrobbleButton.tsx`)

Scrobbles a whole album, one side, or one box set disc to Last.fm. Renders
a `.pill` button with a progress fill (`.pill-fill`) that grows as tracks
are sent.

```tsx
import { AlbumScrobbleButton } from '@/components/AlbumScrobbleButton';
import { toScrobbleTracks } from '@/lib/scrobbleTracks';

<AlbumScrobbleButton
  album={{ artist: album.release_artist, album: album.release_name, tracks: toScrobbleTracks(tracks) }}
  tone={{ background: flood.ink, color: flood.flood }}
  onActiveChange={setScrobbling}
/>
```

| Prop | Type | Default | Description |
|------|------|---------|-------------|
| album | `{ artist, album, tracks }` | – | Payload; build `tracks` with `toScrobbleTracks` |
| label | `string` | `'Scrobble album'` | Idle label |
| tone | `{ background, color }` | – | Solid fill (flood ink on flood). Omit for an outline pill |
| pillSize | `'sm' \| 'md' \| 'lg'` | `'md'` | Pill size |
| onActiveChange | `(active: boolean) => void` | – | Called when a scrobble starts and finishes, so heroes can slide the disc out and spin it at 45 |
| fullWidth, className, style | – | – | Layout |

Build `tracks` with [`toScrobbleTracks`](./utilities.md#toscrobbletracks)
rather than mapping the tracklist inline — it strips section-header rows
and carries per-track compilation artists through.

After a run the label reads `Scrobbled N tracks`, or `Scrobbled 13 of 15`
when Last.fm ignores or the worker skips some tracks. When signed out the
button opens the Last.fm connect flow. See
[Last.fm integration](../api-integrations/lastfm.md#album-scrobbling).

## User Components

### UserProfileMenu (`src/components/UserProfileMenu.tsx`)

Last.fm account control in the nav. A round button that inherits
`currentColor`, so it sits on the nav's flood like the other icon buttons.
Signed in, the button shows the user's avatar and opens a dropdown with
the username, play count, profile link and disconnect; signed out, it
shows the Last.fm icon and opens `LastFmAuthDialog`.

### LastFmAuthDialog (`src/components/LastFmAuthDialog.tsx`)

Last.fm connect / status dialog, opened by its `children` trigger. Shows
the connected account (avatar, play count, profile link, disconnect) or a
connect button, using cream pills on the dark dialog.

## Dialogs and menus (`src/components/ui/`)

`dialog.tsx` and `dropdown-menu.tsx` are restyled for the dark ground:
rounded `--ground-2` panels with a `--cream-rule` ring, `t-disp` dialog
titles, 44px close button and menu items, and animations disabled under
`prefers-reduced-motion`.

## Removed components

| Removed | Replaced by |
|---------|-------------|
| `theme-toggle.tsx` (`ThemeToggle`), `theme-provider.tsx` (`ThemeProvider`) | Nothing; the site is dark-ground only and `index.html` sets `class="dark"` |
| `AlbumCard.tsx`, `AlbumModal.tsx`, `CollectionStats.tsx`, `SearchFAB.tsx`, `ScrobbleButton.tsx`, `ScrobbleProgress.tsx` | Nothing; they were no longer used. Use `RecordTile`, `AlbumScrobbleButton` and the nav search |
| `layout/EditorialPrimitives.tsx` (`DossierHero`, `FactGrid`, `FactCell`, `RailSection`, `CatalogueList`, `StageVinyl`), `layout/SectionHeader.tsx`, `layout/DragWall.tsx` | Player components (`CoverHero`, `SectionHeading`, `.shelf-scroll` rows). `EditorialEmpty` / `EditorialSkeleton` moved to `layout/PageStates.tsx` |
| `ui/avatar-group.tsx`, `ui/badge.tsx`, `ui/input.tsx`, `ui/metadata-badge.tsx`, `ui/progress.tsx`, `ui/separator.tsx` | Nothing; they were no longer used |
| `BrandMark.tsx` | `SpinningMark` + `t-disp` `russ.fm` wordmark in the nav |
| `FilterBar.tsx` | Inline sort pills, format chips, search and pill selects on `AlbumsPage` / `ArtistsPage` |
| `components/home/*` (`HeroSection`, `RecentAlbumsSection`, `RecentArtistsSection`, `RandomCollectionSection`, `RandomArtistsSection`, `GenresSection`, `StatsAside`) | Local sections in `HomePage.tsx` built on `CoverHero`, `HeroRecord`, `RecordTile` and `SectionHeading` |
| `ui/genre-tag.tsx` (`GenreTag`) | Outline mono genre links and `.chip` |
| `ui/pagination.tsx` | Page-local pill pagers |
| `ui/service-button.tsx` (`ServiceButton`) | `PillLink` and `.pill` buttons |

## shadcn/ui Base Components

Located in `src/components/ui/`:

| Component | File | Description |
|-----------|------|-------------|
| Button | `button.tsx` | Button variants |
| Select | `select.tsx` | Dropdown select |
| Dialog | `dialog.tsx` | Modal dialog |
| DropdownMenu | `dropdown-menu.tsx` | Dropdown menu |
| Tabs | `tabs.tsx` | Tab navigation |
| Tooltip | `tooltip.tsx` | Tooltips |
| Alert | `alert.tsx` | Alert messages |
| Switch | `switch.tsx` | Toggle switch |
| Card | `card.tsx` | Card container |
| Avatar | `avatar.tsx` | Avatar image |

---

## Component Best Practices

### Image Handling

Always use utility functions for images:

```tsx
// Correct
import { getAlbumImageFromData } from '@/lib/image-utils';
<img src={getAlbumImageFromData(album.uri_release, 'medium')} />

// Incorrect
<img src={album.images_uri_release['medium']} />
```

### Colour

Take colours from the sleeve with `floodFor()` and put text on a flood
with its `ink` / `sub` values (or `inkOn()`), never a fixed accent. See
[design-system.md](./design-system.md#colour-helpers--srclibsleevecolourts).

### Loading States

Always handle loading:

```tsx
function AlbumDetail({ slug }) {
  const [album, setAlbum] = useState(null);
  const [loading, setLoading] = useState(true);

  if (loading) return <AlbumDetailSkeleton />;
  if (!album) return <NotFound />;

  return <AlbumContent album={album} />;
}
```

### Memoization

For expensive renders:

```tsx
const MemoizedRecordTile = memo(RecordTile, (prev, next) => {
  return prev.album.uri_release === next.album.uri_release && prev.palette === next.palette;
});
```
