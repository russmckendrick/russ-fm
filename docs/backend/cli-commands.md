# CLI Commands Reference

Complete reference for all backend CLI commands.

The backend is the `scrapper` Rust binary. Once installed via `cd scrapper && ./install.sh`
it runs from any directory (it registers `~/.config/scrapper/config.json` pointing at the
scrapper folder). To run against source without installing, substitute `cargo run -- <cmd>`
(from inside `scrapper/`) for `scrapper <cmd>` below. Run `scrapper <cmd> --help` for the
authoritative flag list of any subcommand.

## Subcommands

`status`, `test`, `init`, `backup`, `db`, `release`, `collection`, `artist`,
`artist-batch`, `report`, `generate-collection`, `enrich-description`,
`backfill-videos`, `backfill-original-years`, `backfill-formats`, `backfill-tracklists`,
`backfill-credits`, `backfill-identities`, `backfill-artist-discogs`, `backfill-fanart`, `upscale`,
`maintenance`.

## Bare invocation

With no subcommand, `scrapper` starts the [web UI](./web-ui.md) and opens it in the browser.

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `--tui` | FLAG | `false` | Open the terminal UI instead of the web UI |
| `--port` | NUMBER | `7878` | Web UI port; the next free port is used if it's taken |
| `--no-open` | FLAG | `false` | Start the web UI without opening a browser |

## Global Options

Options available for all commands:

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `--config` | PATH | central config | Configuration file path |
| `--log-level` | CHOICE | `INFO` | Logging level |

**Log Levels:** `DEBUG`, `INFO`, `WARNING`, `ERROR`

**Example:**
```bash
scrapper --log-level DEBUG --config /path/to/config.json collection
```

---

## release

Process and enrich a single Discogs release.

```bash
scrapper release <DISCOGS_ID> [OPTIONS]
```

### Arguments

| Argument | Required | Description |
|----------|----------|-------------|
| `DISCOGS_ID` | No* | Discogs release ID. *Omit it together with `--boxset <BOX_ID>` to run interactive boxset discovery (see below) |

### Options

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `--save` | FLAG | `false` | Save to public directory |
| `--force-refresh` | FLAG | `false` | Refetch everything from the source APIs (Discogs included) and persist it — implies `--save` |
| `--interactive` | FLAG | `false` | Manual match selection |
| `--prefer` | CHOICE | - | Preferred data/image source: `apple-music`, `spotify`, `theaudiodb`, `discogs`, `v1` |
| `--boxset` | STRING | - | Link this release as a member of a boxset (the parent's Discogs ID) |
| `--field` | CHOICE | - | Refresh one field in place: `tracks`, `videos`, `discogs`, `apple`, `spotify`, `lastfm`, `images`. Implies `--save` |
| `--vinyl` | STRING | - | Set the vinyl colour by hand when Discogs doesn't say, written as Discogs would (`"Red Translucent, 180 Gram"`, `"Disc 1 White, Disc 2 Black"`, `\|` between Vinyl entries). Survives re-scrapes; `""` clears it. No network access |

> Run `scrapper release --help` for the full, authoritative flag list.

> **`--field` vs `--force-refresh`.** `--force-refresh` rebuilds `raw_data` from scratch, and
> the Perplexity description is interactive-only — so a headless force-refresh **drops the
> stored album description**. `--field` re-fetches just the named field and writes it back
> into the existing record, leaving descriptions, service matches and artwork alone. Prefer
> it whenever you only need to correct one thing. The release must already be in the
> database.
>
> `--field tracks` is the fix for a compilation whose tracks show no artists: it restores the
> per-track credits from Discogs, without which every track scrobbles as the release artist
> ("Various") and Last.fm filters it out.

> `--interactive` shows the match picker for **every** candidate list, including a single
> candidate, so you can always confirm or skip a source. `--save` also regenerates
> `public/collection.json` after writing the release.

> `--boxset <BOX_ID>` with a release ID requires the parent release to already be in the
> database (process the box itself first). The link is stored at
> `raw_data.boxset.parent_discogs_id`, survives refreshes, and makes the member inherit the
> parent's `date_added` when it has none of its own. The collection generator turns it into
> `boxset` / `boxset_contents` fields in `collection.json` — see
> [data schemas](../data/schemas.md). Members get full enrichment (artwork, tracklist,
> streaming links) and stay searchable, but the frontend excludes them from stats,
> recently-added, browse listings, and wrapped.

### Boxset discovery

`scrapper release --save --boxset <BOX_ID>` (no release ID) reads the album titles from the
stored tracklist headings. It fetches the box if missing, if there are no headings or if
you pass `--force-refresh`. The CLI needs a terminal for the interactive choices.

All [Discogs lookups use the personal token](../api-integrations/discogs.md#authentication).
Discovery reads the artist's masters until every title has an exact match or the page
limit is reached. It ranks candidates locally and searches Discogs for titles with no
local candidates. Use **Master ID** to distinguish same-title releases from the same year.
Choose a master or skip. Each selected main release gets its own enrichment and artwork
choices, including Apple Music and Spotify matches.

If Discogs denies access or the quota retries run out, discovery stops and Jobs shows
**Failed**. Already saved members remain linked and the collection index reflects them.
After checking credentials or waiting for quota, use **Discover albums** again without
**Refetch**. Skip albums already linked to avoid refreshing them. A deliberate skip or
an empty search result counts as a skip.

The same workflow is available inside the TUI from the **Boxsets** screen (Unprocessed view →
`Enter`; `Ctrl+F` = `--force-refresh`), where the pickers are modal overlays — see
[README.md](./README.md#boxsets-tui). Both fronts call `ops::release::discover_boxset`, so the
matching rules and output are identical.

In every `--boxset` run (discovery or manual linking), **existing hi-res artwork is kept**:
skipping a service picker would otherwise let a low-res Last.fm/Discogs image replace a
good cover. Fresh members with no artwork still download one, and passing `--prefer`
explicitly always re-downloads from that source.

### Examples

```bash
# Basic processing
scrapper release 123456

# Save to public directory
scrapper release 123456 --save

# Force refresh cached data (rebuilds raw_data — drops the description when headless)
scrapper release 123456 --force-refresh --save

# Refresh only the tracklist, leaving description/service matches intact
# (restores per-track artists on compilations so they can be scrobbled)
scrapper release 38185662 --field tracks

# Coloured pressing Discogs doesn't describe (stored as an override; "" clears it)
scrapper release 38807484 --vinyl "Purple Translucent"

# Interactive mode for manual matching
scrapper release 123456 --interactive --save

# Prefer Apple Music as the source
scrapper release 123456 --prefer apple-music --save

# Interactive boxset discovery: process the box, then search-and-match every album in it
scrapper release --save --boxset 34349962

# Or link individual albums into a box manually
scrapper release 12811757 --save
scrapper release 414374 --save --boxset 12811757
```

---

## collection

Process entire Discogs collection.

```bash
scrapper collection [OPTIONS]
```

### Options

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `--limit` | INT | - | Maximum items to process |
| `--from` | INT | 0 | Start index |
| `--to` | INT | - | End index |
| `--resume` | FLAG | `false` | Resume previous run |
| `--dry-run` | FLAG | `false` | Preview without saving |
| `--force-refresh` | FLAG | `false` | Ignore cache |
| `--interactive` | FLAG | `false` | Drop into the interactive TUI |
| `--save` | FLAG | `false` | Save to public directory |
| `--prefer` | CHOICE | - | Preferred data/image source |

Plain `collection` runs headless; `collection --interactive` opens the TUI, processes the
newest N releases (`--limit`, default 1), then shows the Collection picker of releases not yet
processed (see [Collection picker](./README.md#collection-picker-tui)).

### Examples

```bash
# Process entire collection (headless)
scrapper collection

# Interactive TUI
scrapper collection --interactive

# Resume interrupted processing
scrapper collection --resume

# Process specific range
scrapper collection --from 100 --to 200

# Limit the number of items
scrapper collection --limit 5

# Dry run (preview)
scrapper collection --dry-run

# Force re-process everything
scrapper collection --force-refresh
```

### Resume Behavior

The `--resume` flag:
1. Loads existing database state
2. Skips already-processed items
3. Continues from last position
4. Preserves previous results

---

## artist

Get comprehensive artist information.

```bash
scrapper artist <ARTIST_NAME> [OPTIONS]
```

### Arguments

| Argument | Required | Description |
|----------|----------|-------------|
| `ARTIST_NAME` | Yes | Artist name to search |

### Options

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `--save` | FLAG | `false` | Save to public directory |
| `--force-refresh` | FLAG | `false` | Ignore cache |
| `--interactive` | FLAG | `false` | Manual selection (picker appears even for a single candidate) |
| `--prefer` | CHOICE | - | Preferred data/image source |
| `--theaudiodb` | FLAG | `false` | Include TheAudioDB |
| `--perplexity` | FLAG | `false` | Use Perplexity for artist descriptions |
| `--perplexity-context` | STRING | - | Extra artist identity context for Perplexity |
| `--fanart` | STRING | - | Which TheAudioDB fanart the site may use, without re-scraping: `off`, the numbers to use (`1,2`), or `auto` for all. Saved as `raw_data.overrides.fanart` (the **Fanart** field in the TUI and web UI editors) |
| `--hero` | STRING | - | The image on the site's artist poster: `auto`, `photo` (the artist photo), or a fanart (`fanart02`). Saved as `raw_data.overrides.hero` (**Hero image** field) |
| `--photo` | STRING | - | A fanart the site uses as the artist photo (avatar, cards) instead of the downloaded one: `fanart01`, or `auto`. Saved as `raw_data.overrides.photo` (**Artist photo** field) |

> `--fanart`, `--hero` and `--photo` change no file on disk and skip the scrape: they only
> record a choice, kept across re-scrapes, on the record the artist's public JSON was written
> from (an artist can have duplicate records). Re-measure afterwards with
> `pnpm run generate-artist-images -- --only <slug>`, which follows them; the site's build then
> makes the avatar and medium sizes from the chosen photo.

> `--save` also rewrites every release JSON that embeds the artist (their biography and service
> IDs are joined into release files at write time) and regenerates `public/collection.json`.
> The same applies to `artist-batch --save`.

### Examples

```bash
# Basic artist lookup
scrapper artist "Radiohead"

# Save artist data
scrapper artist "Radiohead" --save

# Interactive selection
scrapper artist "The Beatles" --interactive --save

# Include TheAudioDB data
scrapper artist "Daft Punk" --theaudiodb --save

# Generate a Perplexity description
scrapper artist "Björk" --perplexity --save

# Generate a Perplexity description with identity context
scrapper artist "Steve White Trio" --perplexity --perplexity-context "UK acid jazz trio behind Soul Drums" --save
```

---

## artist-batch

Process multiple artists in a batch.

```bash
scrapper artist-batch [OPTIONS]
```

### Options

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `--from` | INT | 0 | Start index |
| `--to` | INT | - | End index |
| `--save` | FLAG | `false` | Save to public directory |
| `--interactive` | FLAG | `false` | Manual selection |
| `--include-various` | FLAG | `false` | Include "Various Artists" |
| `--stats` | FLAG | `false` | Show statistics |
| `--force-refresh` | FLAG | `false` | Ignore cache |
| `--prefer` | CHOICE | - | Preferred data/image source |
| `--theaudiodb` | FLAG | `false` | Include TheAudioDB |
| `--perplexity` | FLAG | `false` | Use Perplexity for artist descriptions |
| `--perplexity-context` | STRING | - | Shared artist identity context for Perplexity |

### Examples

```bash
# Process all artists
scrapper artist-batch --save

# Process a range
scrapper artist-batch --from 0 --to 50 --save

# Show processing statistics
scrapper artist-batch --stats
```

`artist-batch` reads from the SQLite `artists` table. Before listing work it
backfills missing placeholder rows from saved release credits, and saving
releases through `collection` or `release` keeps seeding new credited artists as
unenriched rows.

---

## enrich-description

Generate album descriptions using Perplexity AI.

```bash
scrapper enrich-description [TARGET] [OPTIONS]
```

### Arguments

| Argument | Required | Description |
|----------|----------|-------------|
| `TARGET` | No | Discogs ID(s) or album title |

### Options

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `--list-missing` | FLAG | `false` | List albums without descriptions |
| `--force` | FLAG | `false` | Regenerate existing |
| `--dry-run` | FLAG | `false` | Preview without saving |
| `--from` | INT | - | Process from Discogs ID backwards |
| `--batch-size` | INT | 50 | Pause every N items |
| `--artist` | STRING | - | Artist name (with title) |

### Examples

```bash
# List albums missing descriptions
scrapper enrich-description --list-missing

# Generate for single album by ID
scrapper enrich-description 12345678

# Generate for multiple IDs
scrapper enrich-description 123,456,789

# Generate by title and artist
scrapper enrich-description "OK Computer" --artist "Radiohead"

# Dry run (preview)
scrapper enrich-description 12345678 --dry-run

# Force regenerate existing
scrapper enrich-description 12345678 --force

# Batch process backwards from ID
scrapper enrich-description --from 33817755

# Custom batch size
scrapper enrich-description --from 33817755 --batch-size 25
```

### Description Priority

The system checks multiple sources before generating:
1. Apple Music editorial notes
2. Last.fm wiki content
3. Perplexity AI (fallback)

---

## backfill-videos

Backfill the videos behind `tv.json`, from one of three sources, then regenerate
`collection.json` and `tv.json`.

```bash
scrapper backfill-videos [OPTIONS]
```

| Mode | Source | Stored at |
|------|--------|-----------|
| default | The Discogs release's own `videos[]` | `videos` column + album JSON (URLs), `raw_data.discogs.videos` (full objects) |
| `--masters` | The Discogs master's `videos[]`, which covers every edition and usually lists far more than one pressing | `raw_data.discogs.master_videos` |
| `--theaudiodb` | Each artist's official music videos from TheAudioDB (`mvid.php`), with album names resolved from `album.php` | the artist's `raw_data.theaudiodb_videos` |
| `--wikidata` | The YouTube video IDs (P1651) Wikidata records on each artist's songs, singles and music videos, 50 artists per SPARQL query. Needs the artist's Wikidata item from `backfill-identities` | the artist's `raw_data.wikidata_videos` |
| `--check` | Whether each video `tv.json` could list plays in an embed, read from YouTube's public embed page (`previewPlayabilityStatus`, no API key) | `video_playability` table; unplayable ids are left out of `tv.json` |

### Options

| Option | Short | Type | Default | Description |
|--------|-------|------|---------|-------------|
| `--masters` | | FLAG | `false` | Fetch Discogs master videos instead |
| `--theaudiodb` | | FLAG | `false` | Fetch TheAudioDB artist music videos instead |
| `--wikidata` | | FLAG | `false` | Fetch Wikidata artist music videos instead (`--batch-size` artists per query) |
| `--check` | | FLAG | `false` | Check playability instead: new ids plus those last checked over 30 days ago (`--force`: all) |
| `--batch-size` | `-b` | INT | `25` | Rows per batch (used with `--pause`) |
| `--limit` | `-l` | INT | all | Maximum releases (or artists) to process |
| `--dry-run` | | FLAG | `false` | Show what would be fetched |
| `--from` | | STRING | - | Start from this Discogs ID (default mode only) |
| `--force` | `-f` | FLAG | `false` | Re-fetch rows that are already done |
| `--pause` | `-p` | INT | - | Pause for N seconds between batches |

### Examples

```bash
# Preview which releases still need their Discogs video objects
scrapper backfill-videos --dry-run --limit 5

# Releases' own Discogs videos
scrapper backfill-videos

# Discogs master videos (one request per master, about an hour for the whole collection)
scrapper backfill-videos --masters

# TheAudioDB music videos for every artist with a TheAudioDB id
scrapper backfill-videos --theaudiodb

# Music videos Wikidata records on each artist's songs (after backfill-identities; under a minute)
scrapper backfill-videos --wikidata --batch-size 50

# Check which videos still play in an embed (about 8 a second)
scrapper backfill-videos --check

# Re-fetch everything
scrapper backfill-videos --force
```

### Behavior

- Resumable. The default mode skips releases that already have `raw_data.discogs.videos`.
  `--masters` skips those with `master_videos`, and releases already found to have no master.
  `--theaudiodb` skips artists with `theaudiodb_videos` and artists without a TheAudioDB id.
  `--wikidata` skips artists with `wikidata_videos` and artists without a Wikidata item.
  `--force` redoes them all.
- `--wikidata` only keeps statements on items that are a single, song, musical work, music
  track with vocals or music video (not albums, so no full-album uploads), skips statements
  qualified with another role (trailers), and drops a song with more than three IDs as
  ambiguous. The song's album comes from its `part of` (P361) when that is an album or EP.
  Every artist queried gets the key, `[]` when Wikidata has nothing.
- `--masters` fetches each master once per run, even when several releases share it. A
  release with no stored `master_id` is fetched first to find its master. A master that
  404s is stored as empty; `backfill-original-years --force` re-points the release.
- New releases and refreshes get the full video objects and master videos from
  `process_release`. Saving a *new* release also refetches its headline artists'
  TheAudioDB videos, because a new album's official videos are often added after the
  artist was last fetched. An artist with no TheAudioDB match yet, such as a brand-new one,
  is searched by name, and the match is kept only when the names agree. Artist refreshes
  keep the stored TheAudioDB match and videos.
- These writes don't bump `updated_at`. The video data only feeds `tv.json`, and the
  album and artist JSON show `updated_at`, so a backfill doesn't rewrite every JSON file.
- Every mode ends by checking the playability of any video ids it added, then
  regenerates. `scrapper collection` does the same for new ids. The check stops early
  and keeps what it has if YouTube starts asking for a bot check. It never marks a
  video dead on that answer.
- How `tv.json` merges the three sources: see [tv.json](../data/schemas.md#tvjson).

---

## backfill-original-years

Look up each release's Discogs master and store its original release year,
then regenerate `collection.json` so `year_original` reaches the frontend.

```bash
scrapper backfill-original-years [OPTIONS]
```

### Options

| Option | Short | Type | Default | Description |
|--------|-------|------|---------|-------------|
| `--limit` | `-l` | INT | all | Only process this many releases (newest additions first) |
| `--dry-run` | | FLAG | `false` | List what would be looked up without calling Discogs |
| `--force` | `-f` | FLAG | `false` | Look up every release again, including ones already done |

### Examples

```bash
# Preview how many releases still need an original year
scrapper backfill-original-years --dry-run

# Try the newest 20 additions
scrapper backfill-original-years --limit 20

# Full run (resumable; stop and re-run at any point)
scrapper backfill-original-years

# Redo every release
scrapper backfill-original-years --force
```

### Behavior

- Writes `raw_data.discogs.master_id` and `raw_data.discogs.master_year` on
  each release row, keeping every other `raw_data` key. `master_year: null`
  means "looked up, no master or no year"; no SQLite schema change.
- Uses the stored `master_id` when the row has one; otherwise fetches the
  release first to read it. Each master is looked up once per run, so
  releases sharing a master cost one request.
- Stored master IDs can go stale when Discogs merges or deletes a master.
  If a stored ID returns "not found", the release is fetched again and its
  current `master_id` is used instead (or the row is marked as having no
  master if it no longer has one).
- `/masters/{id}` is called with the personal token, so it runs in the
  authed 60/min bucket. A full run from scratch is roughly 2,900 master
  lookups plus 500 release lookups, about an hour.
- Resumable: rows that already have a `master_year` key are skipped unless
  `--force`. Failed lookups leave the key absent, so a re-run retries them.
- Prints one line per release: `→ 1991`, `· no master`, or `✗ … failed`,
  then a summary.
- Regenerates `collection.json` when at least one release was updated.
  Album JSON files are unchanged.
- New and refreshed releases get the same fields from `process_release`, so
  this is only needed for rows written before that.

---

## backfill-identities

Find each artist's Wikidata item, MusicBrainz ID and Wikipedia article from its Discogs ID, store
them as `raw_data.identity`, and fix what an earlier name lookup got wrong: TheAudioDB matches,
Wikipedia links and the biographies that came from them.

```bash
scrapper backfill-identities [OPTIONS]
```

### Options

| Option | Short | Type | Default | Description |
|--------|-------|------|---------|-------------|
| `--limit` | `-l` | INT | all | Only resolve this many artists (by name); artists already resolved are still checked |
| `--artist` | `-a` | TEXT | all | Only this artist (exact name, any case) |
| `--dry-run` | | FLAG | `false` | Resolve and print what would change for each artist, without writing anything |
| `--force` | `-f` | FLAG | `false` | Resolve every artist again, including ones with a stored identity |

### Examples

```bash
# What would change for one artist?
scrapper backfill-identities --dry-run --artist "Stevie Wonder"

# Everything (resumable)
scrapper backfill-identities
```

### Behavior

- Skips "Various": Wikidata knows Discogs 194 as the "Various artists" concept, not a
  performer (see `maintenance various`).
- Resolves artists with a Discogs ID and no stored identity: one Wikidata query per 200
  artists, then one MusicBrainz request (one a second) for each artist whose MBID Wikidata didn't
  settle, so a full run over ~1,250 artists takes about four minutes. An artist whose
  MusicBrainz lookup fails isn't stored, so a re-run retries it.
- For each resolved artist, works out what is wrong without further requests, then fixes it:
  - **TheAudioDB:** a stored match whose MBID differs from the resolved one (or, without MBIDs,
    whose name doesn't match) is re-matched by MBID or dropped, and its music videos are
    re-fetched or dropped with it. Empty "not found" placeholders are left alone.
  - **Wikipedia link:** set to the resolved article; cleared when Wikidata knows the artist and
    it has no article. Links on artists Wikidata doesn't know are left, and listed at the end
    for checking by hand.
  - **Biography:** re-derived (Wikipedia → Last.fm → TheAudioDB) only when it came from the
    wrong TheAudioDB match or the wrong Wikipedia page, or is empty and an article exists.
    Perplexity and Last.fm biographies are kept.
  - **`lastfm_mbid`:** set to the resolved MBID.
- Changed artists are saved with `persist_artist`, which rewrites the artist JSON and every
  release JSON that embeds the artist; artists with nothing to fix only get the identity stored
  in the DB. Then regenerates `collection.json`. Rebuild `tv.json` afterwards if any TheAudioDB
  match changed.
- New artists resolve their identity in `process_artist`, and `process_release` finds the primary
  artist's Wikipedia article the same way, so this is only needed for artists stored before.

---

## backfill-artist-discogs

Re-fetch the Discogs artist (members, groups, aliases, profile, urls) for artist rows that only
hold a placeholder where it belongs, so /explore can draw their band links.

```bash
scrapper backfill-artist-discogs [OPTIONS]
```

### Options

| Option | Short | Type | Default | Description |
|--------|-------|------|---------|-------------|
| `--limit` | `-l` | INT | all | Only fetch this many artists (by name) |
| `--artist` | `-a` | TEXT | all | Only this artist (exact name, any case) |
| `--dry-run` | | FLAG | `false` | List the artists that would be fetched, without calling Discogs or writing anything |
| `--force` | `-f` | FLAG | `false` | Fetch every artist again, including ones with a real Discogs payload |

### Examples

```bash
# Who is on a placeholder?
scrapper backfill-artist-discogs --dry-run

# One artist
scrapper backfill-artist-discogs --artist Sleep

# Everything (resumable), then rebuild the graph
scrapper backfill-artist-discogs && pnpm run generate-explore
```

### Behavior

- Two placeholders count as "no Discogs artist": the Python scrapper's failed-fetch stub
  (`raw_data.discogs.raw_data = {id, note: "Failed to fetch data automatically", resource_url}`)
  and the `{id, original_name, role}` release credit a new artist row is seeded with. Neither has
  a `name`, which every real payload does (`ops::artist_discogs::has_discogs_detail`).
- Fetches `/artists/{id}` by the stored Discogs ID (the column, else the placeholder's `id`).
  There is no name search, so no wrong match. Artists with no Discogs ID are listed at the end.
- Replaces `raw_data.discogs` with the payload (the Rust shape, not the Python
  `discogs.raw_data` wrapper), keeps a seeded `original_name`, fills a missing `discogs_url`,
  and persists the artist. That rewrites the artist JSON and the album JSONs that embed it (only
  their `processed_at` changes). Nothing else on the row is touched.
- A new release does this for its own artists after `save_release`
  (`refresh_release_artists`), so new records don't need the backfill.
- The web UI's Data health page flags these artists ("No Discogs artist detail") with a per-artist
  and a batch fix.

---

## backfill-fanart

Download each artist's TheAudioDB fanart next to its hi-res photo, as
`public/artist/{slug}/{slug}-fanart01.jpg`, `-fanart02.jpg`, … (up to four, in TheAudioDB's
order). Fanart are wide background photos with no text on them, 1280×720 in practice (the stored
metadata says 1920×1080; the files aren't).

```bash
scrapper backfill-fanart [OPTIONS]
```

### Options

| Option | Short | Type | Default | Description |
|--------|-------|------|---------|-------------|
| `--limit` | `-l` | INT | all | Only download for this many artists (by name) |
| `--artist` | `-a` | TEXT | all | Only this artist (exact name, any case) |
| `--dry-run` | | FLAG | `false` | Print what would be downloaded, without downloading |
| `--force` | `-f` | FLAG | `false` | Download every artist's fanart again, including files on disk |
| `--concurrency` | | INT | `6` | Downloads in flight at once |

### Examples

```bash
# How many are missing?
scrapper backfill-fanart --dry-run

# Everything (resumable; ~2,000 images take a few minutes)
scrapper backfill-fanart
```

### Behavior

- Reads the fanart URLs already stored in `raw_data.theaudiodb`, so no API is called. Both stored
  shapes count: the API's `strArtistFanart`…`strArtistFanart4`, and the `images` list
  (`type: fanart`) the Python scrapper saved.
- Skips artists with every fanart file on disk (unless `--force`) and artists with no public
  folder. Only JPEGs are written, and nothing is ever deleted: every fanart is downloaded and
  kept, whatever `raw_data.overrides.fanart` says (it only decides what the site uses).
  Duplicate artist records sharing one folder are handled once, from the record with the most
  fanart.
- Old stored URLs on `www.theaudiodb.com/images/media/artist/` (now 404) are rewritten to
  `r2.theaudiodb.com`, where TheAudioDB moved them. Each download is tried three times.
- The first full run fetched 1,991 images for 764 artists (about 380 MB) in a few minutes; 506
  artists have no fanart on TheAudioDB.
- New artists, and any artist whose photo is downloaded again (`artist`, a service edit, a
  rename in the web UI), get their fanart at the same time, so this is only needed for artists
  stored before. A rename carries the fanart files with the folder.
- The files sit beside the photo but nothing uses them yet: the site build only reads
  `-hi-res.jpg`, so they don't reach R2 or the worker bundle.

---

## upscale

AI-upscale the site's small images with Upscayl's bundled `upscayl-bin` (Real-ESRGAN, local,
on the GPU): artist photos and album covers under 1000px on the short side (to 2000px on the
long side, at most 4×), and the fanart artist heroes use (1280×720 to 2560×1440).

```bash
scrapper upscale [OPTIONS]
```

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `--artists` | FLAG | | Artist photos. With none of `--artists`, `--fanart`, `--albums`, all three |
| `--fanart` | FLAG | | The fanart each artist hero uses (from its `-image.json`) |
| `--all-fanart` | FLAG | | Every fanart file (implies `--fanart`) |
| `--albums` | FLAG | | Album covers |
| `--only` | TEXT | all | Only these artist or album folders (comma-separated slugs) |
| `--limit` | INT | all | Only this many images |
| `--dry-run` | FLAG | `false` | List what would be upscaled |
| `--restore` | TEXT | - | Put these images (paths under `public/`, comma-separated) back to their kept originals |

```bash
# What would change, and how long it would take
scrapper upscale --dry-run

# Everything (about 1,700 images, roughly 1¾ hours; resumable)
scrapper upscale

# Undo one
scrapper upscale --restore artist/johnny-cash/johnny-cash-hi-res.jpg
```

- Needs Upscayl (`brew install --cask upscayl`). The binary is found from `upscale.bin` in
  `config.json`, `UPSCAYL_BIN`, `upscayl-bin` on the PATH, then `/Applications/Upscayl.app`;
  models from `upscale.models` or the app's `models/` folder. `upscale.model` defaults to
  `upscayl-standard-4x`, which cleans up JPEG damage without inventing texture
  (`high-fidelity-4x` added grain and scratchy skin to small press photos in testing).
- Each image is upscaled 4× to a PNG, resized to its target (Lanczos3) and written back as a
  quality-90 JPEG. The original is copied first to `backups/upscale-originals/<path>` (once:
  a second upscale keeps the first original) with a line in `log.jsonl`.
- Only images under their target are listed, so a run that stops can simply be started again.
  Upscaled artist photos and fanart keep their proportions, so `-image.json` placement stays
  right; the command prints the `generate-artist-images --only` line to refresh their sizes.
- The same upscale is the **Upscale** button on the web UI's Images tab
  ([web-ui.md](./web-ui.md#images-and-the-upscaler)).

---

## backfill-formats

Store each release's Discogs pressing detail (vinyl colour lives in a format's `text`), write
`format_details` / `vinyl_colours` into the album JSON files, and regenerate `collection.json`.

```bash
scrapper backfill-formats [OPTIONS]
```

### Options

| Option | Short | Type | Default | Description |
|--------|-------|------|---------|-------------|
| `--limit` | `-l` | INT | all | Only fetch this many releases from Discogs (newest additions first); album JSON is still synced for everything already stored |
| `--dry-run` | | FLAG | `false` | Report how many releases need a Discogs lookup and how many already have stored formats, without calling Discogs or writing anything |
| `--force` | `-f` | FLAG | `false` | Fetch every release again, including ones that already have stored formats |

### Examples

```bash
# How many releases still need their formats fetched?
scrapper backfill-formats --dry-run

# Try the newest 20 additions
scrapper backfill-formats --limit 20

# Full run (resumable; stop and re-run at any point)
scrapper backfill-formats
```

### Behavior

- Writes the Discogs `formats[]` to `raw_data.discogs.formats` on each release row, keeping every
  other `raw_data` key. Rows that already have it (all Python-era rows) make no Discogs request.
- Then syncs every release's album JSON from the DB: `format_details` is set once the formats are
  stored and `vinyl_colours` only when the pressing is coloured. Only those two keys are touched,
  and a file that already holds the right values is not rewritten.
- One `GET /releases/{id}` per release that needs it, in the authed 60/min bucket, so a run over
  the ~450 rows the Rust scrapper wrote before formats were stored takes about eight minutes.
- Resumable: a failed lookup leaves the row without formats, so a re-run retries only those.
- Prints one line per fetched release (`→ Red, Yellow` when coloured), then a summary of fetched,
  failed, updated and already-current files, and regenerates `collection.json`.
- New and refreshed releases store the formats through `process_release` / the Discogs refresh,
  so this is only needed for rows written before that.

---

## backfill-tracklists

Re-fetch the Discogs tracklist of releases stored before headings and suites were told apart,
and of compilations stored without their per-track artists, and patch the result into their
album JSON. Older rows kept only the top-level Discogs rows, so a suite (Discogs `index` track,
e.g. Rush's "2112") was stored as a bare title and its movements were lost. The old scrapper
also dropped the track credits of releases credited to "Various", so every track there could
only be shown and scrobbled as "Various".

```bash
scrapper backfill-tracklists [OPTIONS]
```

### Options

| Option | Short | Type | Default | Description |
|--------|-------|------|---------|-------------|
| `--limit` | `-l` | INT | all | Only fetch this many releases from Discogs (newest additions first) |
| `--dry-run` | | FLAG | `false` | List the releases that would be fetched, without calling Discogs or writing anything |
| `--force` | `-f` | FLAG | `false` | Fetch every release again, including ones whose tracklist is already typed |

### Behavior

- Candidates are releases with a position-less row that has no `type` (only those can hide a
  suite; 393 releases when this was added), plus compilations (a headliner is "Various") with
  no track carrying its own `artists` (103 on 2026-10-31; 99 came back with track artists).
  A few compilations have no per-track artists on Discogs either, so a re-run asks for them again.
- One `GET /releases/{id}` per candidate. The tracklist is mapped by the same
  `tracklist_from_discogs()` as `process_release`: headings and suites get `type`, and movements
  are flattened in after their suite with `parent` set (see
  [Tracklist rows](../data/schemas.md#tracklist-rows-headings-suites-and-movements)). This
  replaces the stored tracklist, so hand edits to those releases are overwritten.
- Then every release whose tracklist is typed, and every compilation with track artists, has its
  album JSON `tracklist` patched from the DB, with keys sorted. Only that key is touched, and a
  file that is already current is not rewritten. `collection.json` doesn't use tracklists, so it
  isn't regenerated; run `generate-collection` afterwards to refresh `compilations.json`.
- Resumable: a failed lookup keeps the old tracklist, and a re-run retries only those.
- Prints `→ N movement(s)` for releases with suites and `→ track artists` for compilations that
  gained their credits.

---

## backfill-credits

Store each release's Discogs credits (`extraartists`: producers, engineers, mixers, session
players, sleeve designers) and write them into the album JSON as `credits`, with per-track
credits as `extraartists` on the tracklist rows (see
[Release credits](../data/schemas.md#release-credits-credits-tracklistextraartists)).

```bash
scrapper backfill-credits [OPTIONS]
```

### Options

| Option | Short | Type | Default | Description |
|--------|-------|------|---------|-------------|
| `--limit` | `-l` | INT | all | Only fetch this many releases from Discogs (newest additions first); releases mapped from a stored payload and ones already stored are still written |
| `--dry-run` | | FLAG | `false` | Report how many releases need a Discogs lookup, how many can be mapped from a stored payload and how many are already stored, without calling Discogs or writing anything |
| `--force` | `-f` | FLAG | `false` | Fetch every release again, including ones that already have stored credits |
| `--release` | `-r` | ID | all | Only this release (Discogs release id); repeat for more |

### Examples

```bash
# How many releases still need their credits fetched?
scrapper backfill-credits --dry-run

# Try a couple of releases first ("Heroes" and Close To The Edge)
scrapper backfill-credits -r 1326123 -r 431005

# Full run (resumable; stop and re-run at any point)
scrapper backfill-credits
```

### Behavior

- Writes the mapped release credits to `raw_data.discogs.credits` on each release row, keeping
  every other `raw_data` key (`[]` when Discogs lists none, so the row isn't fetched again).
  Rows the Python scrapper wrote keep the whole Discogs payload in `raw_data.discogs`, so their
  credits are mapped from its `extraartists` and `tracklist` without a request (2,796 of 3,719
  releases when this was added).
- Per-track credits are merged into the stored tracklist as `extraartists`. Rows line up by index
  when the positions match the Discogs tracklist, otherwise by position and title, so hand-edited
  titles, durations and kinds are kept. Unmatched rows are left alone.
- One `GET /releases/{id}` per release without stored credits or a stored payload, in the authed
  60/min bucket with the client's retries, so the 923 such releases take about 16 minutes.
- Then every release with stored credits has its album JSON patched from the DB: `credits`
  always, and `tracklist` only when a row carries `extraartists`. When the file's tracklist rows
  match the DB's (position and title), only `extraartists` is set on them, so keys a few older
  files hold that the DB doesn't (per-track artists) are kept; otherwise the tracklist is written
  from the DB. Values are key-sorted like a full write, only those keys are touched, and a file
  that is already current is not rewritten.
  `collection.json` doesn't use credits, so it isn't regenerated.
- Resumable: a failed lookup leaves the row without credits, so a re-run retries only those.
- Prints one line per fetched or mapped release (`→ N credit(s), M track(s) with credits`), then
  a summary of fetched, mapped, failed, updated and already-current files.
- New and refreshed releases store credits through `process_release` / the Discogs refresh, so
  this is only needed for rows written before that.

---

## generate-collection

Generate collection.json for React frontend. A `tv.json` video index for the `/tv` page and
`compilations.json` (who plays on the records credited to "Various") are written alongside it,
in the same directory as `--output` (see [tv.json](../data/schemas.md#tvjson) and
[compilations.json](../data/schemas.md#compilationsjson)).

```bash
scrapper generate-collection [OPTIONS]
```

### Options

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `--output` | PATH | `public/collection.json` | Output path |
| `--data-path` | PATH | `public` | Album data directory |

### Examples

```bash
# Generate with defaults
scrapper generate-collection

# Custom output location
scrapper generate-collection --output /path/to/collection.json
```

### Output Format

```json
{
  "generated_at": "2024-01-15T10:30:00Z",
  "total_albums": 1234,
  "albums": [
    {
      "release_name": "Album Title",
      "release_artist": "Artist Name",
      "uri_release": "/album/slug",
      "date_added": "2024-01-10T15:00:00Z",
      "date_release_year": 2024,
      "year_original": 1997,
      "genre_names": ["Genre1", "Genre2"],
      "images_uri_release": {
        "hi-res": "/album/slug/slug-hi-res.jpg",
        "medium": "/album/slug/slug-medium.jpg"
      }
    }
  ]
}
```

---

## report

Generate album matching report.

```bash
scrapper report [OPTIONS]
```

### Options

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `--output-file` | PATH | `report.txt` | Output file |
| `--format` | CHOICE | `text` | Output format (text/json) |
| `--limit` | INT | - | Maximum albums |
| `--filter-config` | PATH | - | Filter configuration |
| `--include-unprocessed` | FLAG | `false` | Include unprocessed items |

### Examples

```bash
# Basic report
scrapper report

# JSON format
scrapper report --format json --output-file report.json

# Limited report
scrapper report --limit 100
```

---

## test

Test API service connections.

```bash
scrapper test
```

### Output

```
Testing Discogs... OK
Testing Apple Music... OK
Testing Spotify... OK
Testing Last.fm... OK
Testing Wikipedia... OK
Testing TheAudioDB... OK
Testing Perplexity... OK (optional)

All required services are working.
```

---

## status

Show database and processing status.

```bash
scrapper status
```

### Output

```
Database Statistics:
  Database path: collection_cache.db
  Database size: 45.2 MB

Releases:
  Total: 1234
  Enriched: 1200
  Pending: 34

Collection Items:
  Total: 1234
  Processed: 1200
  Remaining: 34

Artists:
  Total: 456
  With images: 400

Last processed: 2024-01-15 10:30:00
```

---

## backup

Backup SQLite database.

```bash
scrapper backup
```

### Output

```
Backing up database...
Created backup: collection_cache.db.backup.2024-01-15-103000
Backup size: 45.2 MB
```

---

## init

Create example configuration file.

```bash
scrapper init [OPTIONS]
```

### Options

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `--output` | PATH | `config.json` | Output path |

### Example

```bash
scrapper init
# Creates config.json with template values
```

---

## db

Inspect and manage the SQLite database.

```bash
scrapper db <SUBCOMMAND>
```

### Subcommands

| Subcommand | Description |
|------------|-------------|
| `search` | Search stored releases/artists |
| `list` | List database entries |
| `delete` | Delete entries |
| `stats` | Show database statistics |
| `backup` | Back up the database |

Run `scrapper db --help` (or `scrapper db <sub> --help`) for flags.

### Removing a release

```bash
scrapper db delete release <discogs_id> --force   # backs up to backups/ first
scrapper generate-collection                      # drop it from collection.json
rm -r public/album/<slug>-<discogs_id>/
```

`delete release` removes the `releases` row and its `collection_items` row. The
collection sync is driven by the live Discogs collection, so also remove the release
from your Discogs collection, or the next `scrapper collection --resume` will re-add it.

---

## maintenance

Data maintenance utilities.

```bash
scrapper maintenance <SUBCOMMAND>
```

### Subcommands

| Subcommand | Description |
|------------|-------------|
| `find-missing` | Find releases/artists with missing data |
| `reconcile` | Reconcile the database against the static JSON output |
| `band-members` | Flag band line-up credits as `role: "member"` on stored releases, rewrite their album JSON and regenerate `collection.json`. `--dry-run` lists matches without saving |
| `various` | Reset the "Various" artist (Discogs 194) that compilations are credited to. The old scrapper matched it by name to a dubstep duo called Various, so it carried their biography, Apple Music, Spotify, Last.fm and Wikipedia links, genres and remote photos. Clears all of that, keeps the Discogs ID, `raw_data.overrides` and the photo files, sets the page's own one-line biography, then rewrites `various.json`, every compilation's album JSON and `collection.json`. `--dry-run` lists what would be cleared |

Run `scrapper maintenance --help` for flags.

---

## Common Workflows

### Initial Setup

```bash
# 1. Create config
scrapper init
# Edit config.json with your credentials

# 2. Test services
scrapper test

# 3. Process collection
scrapper collection
```

### Resume After Interruption

```bash
# Check status
scrapper status

# Resume processing
scrapper collection --resume
```

### Re-process Specific Album

```bash
# Force refresh and save
scrapper release 123456 --force-refresh --save
```

### Add Missing Descriptions

```bash
# List albums needing descriptions
scrapper enrich-description --list-missing

# Generate descriptions
scrapper enrich-description --from 33817755
```

### Regenerate Frontend Data

```bash
# Regenerate collection index
scrapper generate-collection
```

### Troubleshooting

```bash
# Debug mode
scrapper --log-level DEBUG release 123456

# Prefer a specific source when matching
scrapper release 123456 --prefer apple-music --save
```
