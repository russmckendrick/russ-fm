# Backend Documentation

The russ.fm backend is a Rust-based data collection and enrichment system (a binary named `scrapper` with a web UI, a TUI and a CLI) that processes Discogs collections and enriches them with data from multiple music services.

## Quick Links

| Document | Description |
|----------|-------------|
| [CLI Commands](./cli-commands.md) | All available commands and options |
| [Web UI](./web-ui.md) | The browser interface `scrapper` opens by default: architecture, API, jobs |
| [Services](./services.md) | API service implementations |
| [Orchestration](./orchestration.md) | Data flow and coordination |
| [discogs-sub](./discogs-sub.md) | Separate binary: draft Discogs submissions for records not yet on Discogs |

## Overview

The backend processes music collection data through a multi-stage pipeline:

```mermaid
flowchart TB
    subgraph CLI["CLI Layer"]
        Commands[Commands]
    end

    subgraph Core["Core Processing"]
        Orchestrator[Orchestrators]
        Matcher[Matching Engine]
    end

    subgraph Services["API Services"]
        Discogs
        AppleMusic[Apple Music]
        Spotify
        LastFM[Last.fm]
        Wikipedia
        TheAudioDB
        Perplexity
    end

    subgraph Storage["Storage"]
        DB[(SQLite)]
        JSON[JSON Files]
        Images[Image Files]
    end

    Commands --> Orchestrator
    Orchestrator --> Services
    Orchestrator --> Matcher
    Matcher --> DB
    Orchestrator --> JSON
    Orchestrator --> Images
```

## Project Structure

```
scrapper/
├── Cargo.toml                       # Crate manifest
├── install.sh                       # Build & install to ~/.cargo/bin
├── config.json                      # API credentials (not in git)
├── config.example.json              # Configuration template
├── collection_cache.db              # SQLite database (not in git)
├── discogs_cache/                   # Cached Discogs responses (not in git)
├── web/                             # Web UI: Vite + React app, embedded into the binary
└── src/                             # Rust source
    ├── main.rs                      # Entry point: web UI when bare (--tui for the TUI), CLI dispatch otherwise
    ├── lib.rs                       # Library crate root
    ├── config.rs                    # config.json + env overrides + path resolution
    ├── db.rs                        # rusqlite/r2d2 layer over collection_cache.db
    ├── sanitize.rs                  # Folder-name sanitizer (data-contract critical)
    ├── logging.rs                   # tracing setup (stderr)
    ├── cli/                         # clap command surface (all commands + flags)
    ├── ops/                         # Command implementations (output via say!, see out.rs): release, artist, collection,
    │                                #   report, descriptions, videos, maintenance, services
    ├── services/                    # API clients: discogs, apple_music, spotify, lastfm,
    │                                #   wikipedia, theaudiodb, perplexity (+ rate limiting)
    ├── output/                      # JSON writer, image manager, collection.json + tv.json + compilations.json generators
    ├── tui/                         # ratatui app, screens (incl. screens/boxsets.rs), detail
    │                                #   views, modals, runners
    └── web/                         # axum server for the web UI: API, jobs + SSE, artwork
```

> The installed `scrapper` binary registers `~/.config/scrapper/config.json` pointing
> at this folder, so the command works from any directory.

## Quick Start

### Setup

Requires a Rust toolchain (install via [rustup](https://rustup.rs/)).

```bash
cd scrapper

# Build and install the `scrapper` binary to ~/.cargo/bin.
# Also registers ~/.config/scrapper/config.json -> this folder,
# so `scrapper` runs from any directory.
./install.sh

# Create config file
cp config.example.json config.json
# Edit config.json with your API credentials
```

> To run against source without installing, use `cargo run -- <cmd>` from inside `scrapper/`.

### Open the web UI

```bash
scrapper            # opens http://127.0.0.1:7878 in your browser
scrapper --tui      # the terminal UI instead
```

See [web-ui.md](./web-ui.md) for what it covers, its API and how to develop it.

### Test Services

```bash
scrapper test
```

### Process Collection

```bash
# Full collection (headless)
scrapper collection

# Resume previous run
scrapper collection --resume

# Process specific range
scrapper collection --from 100 --to 200

# Interactive TUI
scrapper collection --interactive
```

After a run that adds or replaces artist photos, generate their placement and colour
notes from the repo root (macOS only) and commit them with the scrapper output:

```bash
pnpm run generate-artist-images
```

The scrapper does not write these itself. See
[asset-processing.md](../build-pipeline/asset-processing.md#artist-image-notes).

### Process Single Release

```bash
scrapper release 123456 --save
```

## Detail Editor (TUI)

Launching `scrapper --tui` opens the interactive TUI (bare `scrapper` opens the [web UI](./web-ui.md)). From the **Releases** or
**Artists** browser, press `Enter` on a row to open its **detail editor** — a per-field view over
the record in `collection_cache.db` and the matching files under `public/`.

Every stored field is a row, and every row that isn't purely derived is editable:

| Key   | Action                                                                          |
|-------|---------------------------------------------------------------------------------|
| `↑/↓` | Move the cursor between fields                                                   |
| `r`   | **Refresh this line** — re-query just that one source online and merge the result. In interactive mode the match picker always appears, even for a single candidate, with a "Skip this service" row |
| `Enter` / `e` | **Edit this line** — type/paste a value, or leave blank to clear it. Saves immediately on Enter; a "✓ saved" status line confirms what was written |
| `a`   | **Refresh all** — re-enrich the whole record (artists and releases alike)       |
| `Esc` | Back to the list                                                                |

Field behaviour is declared on the `ReleaseField` / `ArtistField` enums (`kind()`,
`refreshable()`, `editable()`, `get()`, `present()`) and falls into these kinds:

- **Text / numbers / dates** — releases: title, year, released, country, description, date added,
  Apple editorial notes, Last.fm wiki summary/content, and Spotify popularity; artists: name,
  country, formed date, popularity, followers, biography, and the Last.fm bio summary/content.
  Service-block fields write into `raw_data.<service>.<key>`, which is what the public
  `services{}` block (and the frontend detail pages) render. Input is validated (year bounds,
  `YYYY[-MM[-DD]]` dates, numeric ranges) and the edit overlay stays open showing the message
  until it passes. Blank clears a nullable field.
- **Artist biography lives on the artist, not the release.** Release JSONs join the biography
  and Wikipedia URL from the artists table at write time (a legacy embedded copy is only a
  fallback), so there is one bio per artist — edit or refresh it from the **artist** detail view
  and every embedding release JSON is rewritten automatically. `r` on the artist Biography row
  offers an interactive **Perplexity-generated biography** (context → generate → preview →
  `Tab` accept / `Esc` skip, the same flow as release descriptions), falling back to
  Wikipedia → Last.fm → TheAudioDB when skipped or running headless. `process_release`'s
  Wikipedia lookup now seeds the artist record (when it has no bio) instead of embedding a copy
  into the release.
- **Artist identity.** Wikipedia, TheAudioDB and Last.fm are matched through the artist's
  Discogs ID, not its name: Wikidata (and MusicBrainz as a fallback) give the Wikipedia article
  and MusicBrainz ID, stored as `raw_data.identity` (`ops/identity.rs`). The Last.fm, Wikipedia
  and Biography refreshes use the stored identity, resolving it first when missing; changing the
  Discogs identity drops it so it is resolved again. A stored TheAudioDB match that isn't this
  artist is not carried over by a refresh. See
  [Wikidata and MusicBrainz](../api-integrations/others.md#wikidata-and-musicbrainz).
- **Comma-separated lists** — labels, formats, genres, styles and Last.fm tags (releases);
  genres and Last.fm tags (artists).
- **Service identities** (`FieldKind::Service`) — Apple Music / Spotify / Last.fm on releases;
  Discogs / Apple Music / Spotify / Last.fm / Wikipedia on artists. Paste a share URL, bare ID or
  `spotify:` URI: the editor parses it (`ops/service_input.rs`), fetches the **full payload** from
  the API, sets the ID and URL columns plus the service block in `raw_data`, and re-downloads
  artwork where relevant. Blank clears the service entirely. `r` remains the "search again" path.
- **Structured lists** — the release artist credits (name/discogs id/role), tracklist
  (position/title/duration), videos (URL per row) and the source image list
  (type/url/width/height, on releases and artists) open a table editor: `↑/↓/←/→` move, `Enter`
  edits the focused cell, `a` adds a row, `d` deletes the selected row, `s` saves, `Esc` discards.
  Editing a credit or image preserves its extra keys (embedded biography, `resource_url`);
  videos are stored/published as a flat URL array (the frontend types `videos?: string[]`), so
  there is no title column. A credit role of `member` marks a band line-up credit (see below).

### Band-member credits

`src/credits.rs` separates headline artists from a band's line-up. When a release's first credit
is an ensemble ("X Trio", "The X Quartet", "X Band", …) and X is also credited, every credit
after the ensemble gets `role: "member"`. `process_release` runs this on every fetch, after
carrying over any non-empty roles stored on the previous version of the release (so hand edits
survive a re-scrape). A credit list that already has any role set is left alone. To stop
auto-detection on a release, set a non-member role such as `main` on the headliner in the
credit editor.

Members are skipped when seeding artist placeholder rows, and `collection.json` lists them under
`members` instead of `artists` (see [data schemas](../data/schemas.md)). For releases saved
before detection existed, run `scrapper maintenance band-members` (`--dry-run` first).
- **Refresh-only** — only the Discogs identity itself; `r` on it re-pulls tracklist, videos and
  artwork sources from Discogs.

Persistence guarantees after **every** mutating action (edit, field refresh, refresh-all):

- The record is saved to the DB and the public `{folder}.json` is rewritten through the same
  writers the full pipeline uses (`artist_to_value` / `release_to_value` + `to_pretty_sorted`).
- **`public/collection.json` is regenerated** (debounced, off the UI thread) so the frontend list
  view never drifts. CLI saves (`release --save`, `artist --save`, `artist-batch`) do the same.
- **Artist edits fan out**: every release JSON embedding that artist is rewritten too (biography,
  Wikipedia URL and service IDs are joined from the artists table at write time).
- **Title/name edits rename the public folder**: the directory is moved, slug-prefixed images are
  renamed, the stale JSON is dropped and a fresh one written under the new slug
  (`ops/rename.rs`). Artist renames also update the artist's name inside every embedding release
  row so `collection.json`'s `uri_artist` follows. A rename that would collide with an existing
  folder is refused. Note: the public URL for that item changes (static site, no redirects).

Implementation:

- **Per-field refresh / manual set / service set** live in `ops/artist.rs`
  (`refresh_artist_field`, `set_artist_value`, `set_artist_service`, `persist_artist`,
  `ArtistField`) and `ops/release.rs` (`refresh_release_field`, `set_release_value`,
  `set_release_service`, `set_release_tracklist`, `set_release_videos`, `ReleaseField`).
- The TUI side is `tui/detail.rs` (rows generated from `Field::all()`), `tui/modals.rs`
  (`PendingEdit` + `PendingListEdit` overlays), `tui/app.rs` (dispatch + debounced
  `schedule_collection_regen`), and `tui/runners.rs` (background refresh/service/regen tasks).

## Original release year

A release's own year is the pressing, and the Apple Music / Spotify dates the collection index
used to prefer often list the remaster, so `date_release_year` in `collection.json` is frequently
a reissue date. The original year comes from the Discogs **master**:

- `process_release` and the detail editor's Discogs refresh (`r` on the Discogs identity) keep
  the release's `master_id` and add the master's `year` as `master_year` in `raw_data.discogs`
  (`discogs_master_fields()` in `ops/release.rs`, `DiscogsService::master_year` /
  `master_id_of` in `services/discogs.rs`). The stored year is reused while the master is
  unchanged. `master_year: null` means "looked up, no master or no year"; when the lookup
  fails the key is left out so the backfill retries it. No SQLite schema change.
- Rows written before this (including Python-era rows, and the ones where the Rust scrapper had
  dropped `master_id`) are filled by `scrapper backfill-original-years`
  (see [cli-commands.md](./cli-commands.md#backfill-original-years)).
- `collection.json` emits `year_original` after `date_release_year`: the master year when set,
  otherwise the earliest year from the Discogs `year` / `released`, Apple `releaseDate` or
  Spotify `release_date`, including years parsed from Python-era repr strings
  (`year_original()` / `legacy_repr_year()` in `output/collection.rs`). `date_release_year` and
  the album JSON files are unchanged.

## Pressing detail and vinyl colour

`release.formats` keeps only each Discogs format's `name` (`["Vinyl"]`), but the colour of a
coloured pressing lives in the format's free-text `text` (`"Red Translucent"`, `"Yellow And Black
Marble [Memphis Dust]"`). The pressing detail is kept alongside it:

- `process_release` and the detail editor's Discogs refresh store the full Discogs `formats[]` as
  `raw_data.discogs.formats` (`{name, qty, descriptions, text}` per entry). Python-era rows
  already carry the whole Discogs payload there; rows the Rust scrapper wrote before this only
  have `images` / `master_*` and are filled by `scrapper backfill-formats`
  (see [cli-commands.md](./cli-commands.md#backfill-formats)). No SQLite schema change.
- The colour vocabulary (colour words, pattern prefixes, the words that are not colours) is one
  file shared with the site, `src/config/vinyl-colours.json`, embedded into `formats.rs` at build time
  (`include_str!`); see [Vinyl colours](../frontend/utilities.md#vinyl-colours-srclibvinyllookts).
  Change it and rebuild, then run `scrapper backfill-formats` to re-derive.
- `formats.rs` normalises that array and derives the colours (`details_from_raw()`,
  `colours_from_details()`, `vinyl_colours()`). Each Vinyl entry is one disc set, so it gets one
  `colour` (its colour parts joined, `Yellow, Transparent` → `Yellow Transparent`) and
  `vinyl_colours` lists one per entry. The derivation is a heuristic over free text, unit
  tested against real Discogs values; see the rules in
  [Pressing detail](../data/schemas.md#pressing-detail-format_details--vinyl_colours).
- The album JSON gains `format_details` and `vinyl_colours` (`output::format_fields()` in
  `output/json.rs`, called by `release_to_value()`), and `collection.json` gains `vinyl_colours`
  after `format_primary` (`output/collection.rs`). Both are omitted when there is nothing to
  say, so uncoloured releases are unchanged.
- `collection.json` also gains `vinyl_discs` (`formats::vinyl_discs()`: the summed `qty` of the
  Vinyl entries) after `vinyl_colours`, only for multi-disc vinyl. It needs no backfill: any
  `scrapper generate-collection` writes it from the stored formats.
- The backfill patches existing album JSON files in place (`patch_album_fields()`), touching only
  those two keys, so a re-run leaves already-current files byte-identical.
- The release refresh replaces `raw_data.discogs` wholesale, so it must keep writing `formats`
  there or the colour is lost on the next refresh.
- **Vinyl override.** When Discogs doesn't record the colour, set it by hand: the **Override
  colour** button in the web UI's Pressing section, the **Vinyl colour** field in the Edit tab or
  TUI detail editor, or `scrapper release <ID> --vinyl "<text>"`. It is stored at
  `raw_data.overrides.vinyl` (no schema change, never emitted publicly) and `process_release`
  carries `raw_data.overrides` over a re-scrape, as it does `raw_data.boxset`. The text is written
  the way Discogs writes a format's `text` and replaces the `text` of every Vinyl entry before the
  colour is derived (`formats::vinyl_override()`); `|` separates the texts of several Vinyl entries.
  A colour the vocabulary doesn't know is kept as written, and plain `Black` forces black vinyl.

## Release credits

Discogs lists the people behind a release besides its artists (producers, engineers, mixers,
session players, sleeve designers) as `extraartists`, on the release and on individual tracks.
They connect far more of the collection than member and alias links, which is what the Explore
prototypes need.

- `credits.rs` maps them: `release_credits()` gives `{name, discogs_id, role, tracks}` per
  release-level entry and `track_credits()` gives `{name, discogs_id, role}` per track entry.
  Names lose the Discogs `(2)` suffix like release artists do; the role and `tracks` scope are
  kept as Discogs writes them.
- `process_release` and the detail editor's Discogs refresh store the release credits at
  `raw_data.discogs.credits`, and `tracklist_from_discogs()` puts per-track credits on each row as
  `extraartists`, so new releases from `scrapper collection` get both. The tracklist editor carries
  `extraartists` over like it does per-track `artists`. No SQLite schema change.
- Older rows are filled by `scrapper backfill-credits`
  (see [cli-commands.md](./cli-commands.md#backfill-credits)), which maps Python-era rows from the
  stored Discogs payload and fetches the rest.
- The album JSON gains `credits` (`output::credit_fields()`, called by `release_to_value()`) once
  credits are stored, and tracklist rows gain `extraartists` (`output::json::track()`) when they
  have any. Credit people aren't added to the artists table or `collection.json`.
- The release refresh replaces `raw_data.discogs` wholesale, so it must keep writing `credits`
  there or they are lost on the next refresh.

## Collection picker (TUI)

The **Collection** home-menu entry lists the newest releases in your Discogs collection that
aren't enriched in the database yet, so you choose what to process instead of setting a count.
Each row shows the date added, artist — title (year), the first format with its descriptions,
and the Discogs release ID.

- `Space` ticks the highlighted release, `a` ticks all (or clears them when all are ticked).
- `Enter` (or `r`) processes the ticked releases in list order on the processing page, with
  the usual interactive pickers; with nothing ticked it processes the highlighted one. Runs are
  force-refreshed, like the old count-based runner.
- `l` reloads the list. It also reloads when a run finishes, so processed releases drop off.

Loading pages the collection newest-first (`DiscogsService::get_user_collection_page`) and
filters out IDs in `Db::enriched_release_ids()`, the same test `collection --resume` uses. It
stops at the first page with nothing new on it, after 3 pages (300 releases), or at 50
releases, so it usually costs one Discogs request. Older unprocessed stragglers are left to
`scrapper collection --resume`. Implementation: `run_collection_candidates_task` and
`CollectionCandidate` in `tui/runners.rs`; the run itself is `run_collection_task` with
`CollectionRun::Picked`.

`scrapper collection --interactive` still processes the first N of the collection on startup
(`CollectionRun::Newest`, N from `--limit` / `--to`, default 1). The screen then shows the
picker.

## Boxsets (TUI)

The **Boxsets** home-menu entry lists the box-set releases in the database (any `formats[]`
entry containing "box" — the same rule `collection.json` uses for `format_primary: "Box Set"`)
**whose Discogs tracklist has album section headers**. A "Box Set" with a flat tracklist is
almost always a single album in a box edition, so it is not offered; a real box without headers
can still be linked by hand with `scrapper release <ALBUM_ID> --save --boxset <BOX_ID>` and then
appears under Processed. Three views, cycled with `Tab`:

- **Unprocessed** — boxes with no linked member albums yet. `Enter` runs **boxset discovery**
  for the selected box on the processing page: the same workflow as
  `scrapper release --save --boxset <BOX_ID>` (see [cli-commands.md](./cli-commands.md#boxset-discovery)),
  with the Discogs-master picker per album and the Apple Music / Spotify / Perplexity modals
  per member appearing as TUI overlays. `Ctrl+F` refetches the box itself from Discogs first
  (the CLI's `--force-refresh`).
  Discogs section headers are not always album titles (some multi-disc sets use "Disc 1"-style
  headers), so a box that turns out to be one album can be hidden with `Ctrl+X`.
- **Processed** — boxes with at least one release whose `raw_data.boxset.parent_discogs_id`
  points at them, with the member count. `Enter` opens the box's detail editor; `Ctrl+R` re-runs
  discovery (useful after skipping an album, or when the box gained titles).
- **Single release** — boxes you flagged with `Ctrl+X` as a single album in a box edition. They
  are kept out of Unprocessed; `Ctrl+X` here clears the flag and moves the box back, `Enter`
  opens its detail. The flag is stored as `raw_data.boxset.single_release: true` on the release
  row (`Db::set_boxset_single_release`) — beside the member link, which `process_release`
  already preserves across refreshes — and is never emitted to public JSON.

The list is searchable like the Releases browser (type to filter by title, artist or Discogs
ID — which is why the run actions take `Ctrl`). The last run's progress gauge and log also sit
under the list. Only one interactive run (collection, artist batch, detail refresh or boxset
discovery) can be active at a time, because they share the single modal picker. When a run
finishes the list reloads (the box moves to Processed) and, since discovery saves,
`collection.json` has already been regenerated by the run itself.

## Processing page (TUI)

Every background run — the Collection and Enrich-artists runners, boxset discovery, and the
detail view's enrich / field-refresh / service-set actions — switches the TUI to a full-screen
**processing page**: a title saying what is being processed, a spinner with elapsed time, the
progress gauge and the run's full log. Pickers and the Perplexity description modal overlay
this page and return to it when answered, so there is always feedback between prompts. When the
run finishes the page stays up with the summary until `Esc`; pressing `Esc` while it is still
running only hides the page (the task carries on, its pickers still appear, and the originating
screen keeps its own gauge/log). Implementation: `App::processing` / `RunKind` /
`begin_processing` in `tui/app.rs`, `tui/screens/processing.rs`, and the precedence check in
`tui/mod.rs::draw` + `tui/keys.rs`.

Implementation: `ops/release.rs::discover_boxset` is the front-end-agnostic core (takes a
`MatchPicker` plus a `ProgressSink` of log/progress callbacks; the CLI wrapper
`run_boxset_discovery` feeds it dialoguer + stdout), `db.rs::list_boxsets` /
`boxset_member_counts` / `is_boxset_format` / `boxset_section_headers` supply the rows,
`tui/screens/boxsets.rs` renders, and `tui/runners.rs::run_boxset_task` streams
`Msg::BoxsetLog` / `Msg::BoxsetProgress` back to the app.

## Configuration

All calls to `api.discogs.com` use [the Discogs personal token](../api-integrations/discogs.md#authentication),
including search, artist listings and boxset discovery. Use the shared Rust
`DiscogsService` for new calls. Check the Discogs result in **Services** or `scrapper test`.

### config.json Structure

```json
{
  "discogs": {
    "access_token": "YOUR_TOKEN",
    "username": "YOUR_USERNAME"
  },
  "apple_music": {
    "key_id": "KEY_ID",
    "team_id": "TEAM_ID",
    "private_key_path": "/path/to/AuthKey.p8",
    "storefront": "us",
    "rate_limit": 1000
  },
  "spotify": {
    "client_id": "CLIENT_ID",
    "client_secret": "CLIENT_SECRET",
    "market": "US",
    "rate_limit": 100
  },
  "lastfm": {
    "api_key": "API_KEY",
    "shared_secret": "SECRET",
    "rate_limit": 60
  },
  "perplexity": {
    "api_key": "API_KEY",
    "model": "sonar",
    "rate_limit": 20
  },
  "database": {
    "path": "collection_cache.db"
  },
  "logging": {
    "level": "INFO",
    "file": "logs/music_collection_manager.log"
  },
  "processing": {
    "batch_size": 10,
    "retry_attempts": 3,
    "retry_delay": 5
  },
  "data": {
    "path": "../public"
  }
}
```

### Environment Variables

Configuration can be overridden with environment variables:

```bash
export DISCOGS_ACCESS_TOKEN="your_token"
export DISCOGS_USERNAME="your_username"
export APPLE_MUSIC_KEY_ID="your_key_id"
export SPOTIFY_CLIENT_ID="your_client_id"
```

## Data Flow

### Collection Processing

```mermaid
sequenceDiagram
    participant User
    participant CLI
    participant Orchestrator
    participant Discogs
    participant Services
    participant DB
    participant Files

    User->>CLI: scrapper collection
    CLI->>Discogs: Fetch collection items
    Discogs-->>CLI: Collection list

    loop For each item
        CLI->>DB: Check if processed
        alt Not processed
            CLI->>Orchestrator: Process release
            Orchestrator->>Discogs: Get release details
            Discogs-->>Orchestrator: Release data

            par Enrich from services
                Orchestrator->>Services: Apple Music search
                Orchestrator->>Services: Spotify search
                Orchestrator->>Services: Last.fm search
            end

            Orchestrator->>DB: Cache result
            Orchestrator->>Files: Write JSON
            Orchestrator->>Files: Download images
        end
    end

    CLI-->>User: Processing complete
```

### Resume Capability

The SQLite database tracks processing state:

```text
# Check if release is already enriched -> skip
# After successful processing -> save release and mark the
# collection item as processed
```

## Logging

The binary logs to **stderr** (no log files are written). The interactive TUI shows progress in
an in-app log pane instead. Control verbosity with `--log-level` (or the `RUST_LOG` env var); to
keep a record, redirect stderr yourself, e.g. `scrapper collection 2> run.log`.

### Log Levels

```bash
# Default (INFO)
scrapper collection

# Debug output
scrapper --log-level DEBUG collection

# Quiet mode
scrapper --log-level WARNING collection
```

## Error Handling

### Rate Limiting

Each service respects API rate limits:

| Service | Rate Limit |
|---------|------------|
| Discogs | One request per second across all jobs in the process, with [quota waits](../api-integrations/discogs.md#rate-limiting) |
| Apple Music | 1000/hour |
| Spotify | 100/minute |
| Last.fm | 60/minute |
| Perplexity | 20/minute |

### Retry Logic

The shared retry helper defaults to three total attempts (`processing.retry_attempts`)
with waits of five and ten seconds (`processing.retry_delay` multiplied by the attempt
number). Discogs quota waits can extend those delays. Discogs access failures without
a quota signal stop immediately. Jobs reports failed boxset discovery requests.

### Graceful Degradation

If a service fails, processing continues with available data: a failed enrichment
call is logged as a warning and the release is saved with whatever data the other
services returned.

## Database Management

### Check Status

```bash
scrapper status
```

Output:
```
Database Statistics:
  Total releases: 1234
  Enriched releases: 1200
  Pending releases: 34
  Collection items: 1234
  Processed items: 1200
```

### Backup

```bash
scrapper backup
# Creates: collection_cache.db.backup.2024-01-15
```

### Force Refresh

```bash
# Re-process even if cached
scrapper release 123456 --force-refresh --save
```

## Output Files

### Album JSON (`public/album/{slug}/index.json`)

```json
{
  "release_name": "OK Computer",
  "release_artist": "Radiohead",
  "discogs_id": "123456",
  "date_release_year": 1997,
  "genre_names": ["Rock", "Electronic"],
  "uri_release": "/album/radiohead-ok-computer",
  "images_uri_release": {
    "hi-res": "/album/radiohead-ok-computer/radiohead-ok-computer-hi-res.jpg",
    "medium": "/album/radiohead-ok-computer/radiohead-ok-computer-medium.jpg"
  },
  "tracklist": [...],
  "raw_data": {
    "services": {
      "discogs": {...},
      "apple_music": {...},
      "spotify": {...},
      "lastfm": {...}
    }
  }
}
```

### Collection Index (`public/collection.json`)

```json
{
  "generated_at": "2024-01-15T10:30:00Z",
  "total_albums": 1234,
  "albums": [
    {
      "release_name": "OK Computer",
      "release_artist": "Radiohead",
      "uri_release": "/album/radiohead-ok-computer",
      "date_added": "2024-01-10T15:00:00Z",
      "date_release_year": "2017-06-23",
      "year_original": 1997,
      "genre_names": ["Rock", "Electronic"],
      "images_uri_release": {...}
    }
  ]
}
```

Every write of `collection.json` also writes `tv.json` beside it (same directory), the
video index for the `/tv` page, built by `output/tv.rs` from each release's Discogs videos
(`raw_data.discogs.videos` and the master's `master_videos`) plus the artists' official
music videos from TheAudioDB and Wikidata (`raw_data.theaudiodb_videos`, `raw_data.wikidata_videos`,
favoured over Discogs uploads). Both files go through `output::collection::generate`, so every command
that refreshes the collection index refreshes the TV index too. See
[tv.json](../data/schemas.md#tvjson) for the format and filtering rules.

## Best Practices

### Processing Large Collections

1. **Use resume capability**
   ```bash
   scrapper collection --resume
   ```

2. **Process in batches**
   ```bash
   scrapper collection --from 0 --to 100
   scrapper collection --from 100 --to 200
   ```

3. **Monitor logs** (the binary logs to stderr — redirect to capture)
   ```bash
   scrapper --log-level DEBUG collection 2> run.log &
   tail -f run.log
   ```

### Handling Failures

1. **Check status after processing**
   ```bash
   scrapper status
   ```

2. **Re-process failed items**
   ```bash
   scrapper release 123456 --force-refresh --save
   ```

3. **Backup before major changes**
   ```bash
   scrapper backup
   ```

## Related Documentation

- [CLI Commands Reference](./cli-commands.md)
- [Services Documentation](./services.md)
- [Orchestration Patterns](./orchestration.md)
- [API Integrations](../api-integrations/)
- [Data Schemas](../data/schemas.md)
