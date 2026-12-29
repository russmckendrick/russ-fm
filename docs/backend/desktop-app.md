# Scrapper.app

The macOS app for the scrapper: browse the collection, edit any record, bring in new ones and
run every command. It is written in Rust with [GPUI](https://www.gpui.rs) and GPUI-Kit, and
calls the same code as the command line in its own process. There is no server.

```bash
cd scrapper && ./install.sh      # builds it and copies it to /Applications
open -a Scrapper
```

It reads the same `config.json`, database and `public/` as the `scrapper` command, through
`~/.config/scrapper/config.json`. It is for this Mac only: signed ad hoc, not notarised.
Reopen it after changing `config.json`, which is read once at launch.

## Screens

| Screen | | What it does |
|--------|--|--------------|
| **Overview** | ⌘1 | Counts, the latest additions, and genres, decades and formats that open Records filtered |
| **Records** | ⌘2 | Every record as covers or a list; search, filters (genre, format, decade, coloured vinyl) and sorting |
| **Artists** | ⌘3 | Every artist, searchable |
| **Box sets** | ⌘4 | Boxes to open, opened, or marked as single albums; see [Box sets](./README.md#box-sets) |
| **Arrivals** | ⌘5 | What is new in the Discogs collection; see [Arrivals](./README.md#arrivals) |
| **Gaps** | ⌘6 | What is missing or mismatched, with a fix for each record and, where a command does it, for all |
| **Activity** | ⌘7 | Jobs since the app opened, with their logs |
| **Commands** | ⌘8 | A form for each `scrapper` command, or type one |
| **Site assets** | | The site's own scripts: colours, artist photo notes, the explore graph |
| **Database** | ⌘9 | Search, list and delete rows; back up |
| **Services** | | `scrapper test` |

⌘K finds any record, artist, screen or command. ⌘N adds a release by Discogs ID or URL, ⌘F
goes to the screen's search, ⌘R reloads it, and ⌘[ and ⌘] go back and forward.

A record or artist has four sides:

- **Overview**: artwork, links, pressing, tracks and videos, with **Fetch again** (the whole
  record) and **Fetch only** (one field). A record's vinyl colour can be set here.
- **Images**: see [below](#images-and-the-upscaler).
- **Edit**: every field; see [Editing](#editing).
- **Data**: the database record and the published JSON.

**Gaps** checks releases (no Apple Music, Spotify or Last.fm match, no description, tracklist,
videos or artwork file, original year not looked up, album folder without a database record) and
artists (not enriched, no photo, biography, Wikidata identity, Discogs detail or Wikipedia link).
Each lists the newest 300. An album folder is only removed when no record has its Discogs ID.

## Architecture

```
scrapper/
├── src/workbench/      # What the app shows and does, with no interface in it
│   ├── views.rs        # typed reads, one per screen
│   ├── actions.rs      # what starts a job
│   ├── edit.rs         # editing, with a before and after
│   ├── health.rs       # the Gaps checks
│   ├── jobs.rs         # job registry, event feed, questions
│   ├── commands.rs     # the clap command tree as forms; words → job
│   ├── library.rs      # index of collection.json
│   └── media.rs        # artwork from public/, resized on demand
└── desktop/            # the app: the `scrapper-desktop` crate
    ├── src/            # main.rs has the module map; one file a screen in pages/
    └── packaging/      # icon, Info.plist, bundle.sh
```

`desktop/` is a member of the scrapper's Cargo workspace but not a default one, so plain
`cargo build`, `cargo test` and `cargo install --path .` leave GPUI out. GPUI-Kit is pinned to an
exact version because it brings the exact GPUI it was made for.

The workbench is blocking (SQLite and files), so screens call it through `desk::read`, which
runs it on a background thread. `Store` holds the library, the gaps and the jobs for every
screen, and tells them when a job has ended or `collection.json` has changed. Colours are only
written down in `look.rs`: the site's Listening Room palette, light and dark, following the system.

### Memory

The database's raw service data is well over a gigabyte once parsed. The gaps check therefore
reads one record at a time (`Db::filter_map_releases`) and keeps only what it needs. Writing
`collection.json` still loads everything, and each sleeve is unpacked at full size before it is
shrunk. macOS's own allocator holds on to much of that once it is freed, so the app uses mimalloc,
which gives back more of it, and few threads (`READERS` in `desk.rs`), as each keeps some for
itself. Pages drop what the services sent word for word (`pages::lighten`), and the Data side reads
its own copy when it is opened. Up to 128 MB of pictures are kept on purpose (`BUDGET` in
`artwork.rs`). Expect 400 to 500 MB in Activity Monitor after a lot of browsing.

### Artwork

The scrapper only writes `-hi-res.jpg`. The app shows smaller copies, made when first needed and
kept in `scrapper/.cache/artwork/` (gitignored, safe to delete). It never writes them into
`public/`. An artist's copies come from the chosen photo (`source` in `-image.json`) with the
avatar cut round the faces, as the site's build does. A copy is made again when the photo or its
notes are newer.

### Images and the upscaler

The Images side lists an artist's photo and every TheAudioDB fanart, or a record's cover, with
their sizes. **Make it 2560 by 1440** (or whatever its target is) runs `src/upscale.rs`: Upscayl's `upscayl-bin` goes 4×, then the result
is brought to its target (photos and covers under 1000px to 2000px on the long side, fanart to
2560×1440). The original is kept in `scrapper/backups/upscale-originals/` and can be put back.
Without Upscayl installed the side says so. `scrapper upscale` does the same in bulk.

An artist's images can also be chosen as the site's hero (**Lead with this**) or artist photo
(**Use as artist photo**). That saves
`raw_data.overrides.hero` / `.photo` and starts `generate-artist-images --only <slug>`. No image
file is replaced or deleted. Which fanart the site may use at all is the **Fanart** field on the
Edit side.

### Editing

**Review changes** shows the difference in each published file (the album or artist JSON, and the
record's `collection.json` entry), with notes such as a folder rename or how many release pages
an artist change rewrites. Nothing is written until it is saved there. A value that can't be
used, such as a bad date, is refused before that.

In `ops::release` and `ops::artist`:

- `apply_*_value` and `apply_*_rows` validate and change a record in memory.
- `fetch_*_service` looks up a pasted URL or ID, and reports whether new artwork arrived.
- `commit_*_edit` writes: it moves the folder when the slug changes, then saves the database row
  and the JSON (an artist also rewrites every release that embeds it).

`workbench::edit` runs the first two on a copy for the preview, and all three to save, then
regenerates `collection.json`.

### Jobs and questions

Anything that calls a service or writes in bulk is a job: a tokio task with a log (5,000 lines),
progress and a result. Two jobs of the same kind never overlap. The last 50 are kept until the
app quits.

- **Commands run the real CLI code.** The forms come from walking `Cli::command()`, so a new flag
  appears once it is in `cli/mod.rs`, and clap parses what is submitted. `--config` and `init`
  are refused.
- **Output is captured per job.** Command code writes with `say!` (`ops/out.rs`): stdout in a
  terminal, the job's log in the app. `logging.rs` copies warnings and errors there too.
- **`--interactive` asks in the app.** `MatchPicker::interactive()` returns the job's channel when
  there is one, and a terminal prompt otherwise. The question appears under the current screen;
  if several are waiting, they come in the order they were asked.

Quitting with a job running or edits unsaved asks first.

## Development

```bash
cd scrapper
cargo run -p scrapper-desktop                         # uses ./config.json
cargo run -p scrapper-desktop -- --appearance dark
cargo test -p scrapper-desktop
cargo clippy --workspace --all-targets
desktop/packaging/bundle.sh                           # target/bundle/Scrapper.app, not installed
```

The `driver` feature lets a script click, type and take screenshots, with one command a line on
stdin. Point `--config` at a copy of the data, because what it clicks is real:

```bash
echo 'key cmd-2
wait 800
screenshot /tmp/records.png
quit' | GPUI_KIT_DRIVER=stdin cargo run -p scrapper-desktop --features driver -- --config /path/to/copy/config.json
```

The icon is drawn in `desktop/packaging/icon.svg`, around the record in the site's
`public/favicon.svg`. After changing it, run `desktop/packaging/icon.sh` (needs Google Chrome) and
commit the new `AppIcon.icns`.
