# scrapper

A Rust music-collection enrichment tool: a **macOS app**, Scrapper, for working on the collection,
and a **command line**, `scrapper`, for automation. It replaced the original Python implementation, reuses the
same data assets verbatim, and preserves the static data contract the React frontend in `public/`
depends on.

## Why

The original Python tool grew over years into multiple entry points (`main.py`, `run_web.py`,
a pile of `tools/*` scripts) and a parallel FastAPI web admin. This Rust version puts all
of that in one library with an app and a command line on top.

## Design

- **One library, two faces.** Scrapper.app ([docs](../docs/backend/desktop-app.md)) and the
  `scrapper` command run the same code; `scrapper collection --resume` suits cron/CI.
- **Reuse, don't re-fetch.** The 358MB `collection_cache.db`, `discogs_cache/`, `config.json`,
  `album_matching_filters.json`, and `secrets/` are copied in as-is. The SQLite schema is
  unchanged from the Python tool.
- **Preserve the data contract.** Folder slugs and the album/artist JSON shapes written into
  `../public` must match what already exists. The folder sanitizer is a verified byte-for-byte
  port of the Python one (see Testing).
- **Concurrent, rate-limited.** Service fetches use `tokio`. Discogs requests share one
  schedule across all jobs in the process. Other clients use per-service limiters.

## Location & paths

`scrapper/` sits at the repo root, so the config's `data.path = "../public"` resolves to
`<repo>/public`. Output goes to `../public/album/<slug>/` and `../public/artist/<slug>/`.

## Layout

```
src/
  main.rs        Entry point of the command line
  config.rs      config.json + env-var overrides + secrets resolution
  db.rs          rusqlite/r2d2 layer over collection_cache.db (schema unchanged)
  sanitize.rs    Folder-name sanitizer (verified port) + filename helpers
  logging.rs     tracing setup
  util.rs        Timestamps and small helpers
  cli/           clap command surface (all commands + flags)
  ops/           Command implementations shared by the command line and the app
  services/      API clients (Discogs, Apple Music, Spotify, Last.fm, Wikipedia,
                 TheAudioDB, Perplexity) with rate limiting
  output/        JSON writer, image manager, collection generator
  workbench/     What the app shows and does: reads, editing, jobs, checks, artwork
desktop/         Scrapper.app (GPUI): its screens, icon and bundle script
tests/
  sanitizer_corpus.rs   Gate: every existing public/ folder must be reproducible
  json_fidelity.rs      Gate: regenerated JSON matches public/ semantically
```

## Commands

```
scrapper                       # list the commands
scrapper status                # database + processing status
scrapper db search <release|artist> <query>
scrapper db list <releases|artists> [--limit N] [--sort date_added|title|year|name]
scrapper db delete <release|artist> <id> --force   # auto-backs up first
scrapper db stats | backup [--name F]
scrapper backup [--backup-path P]
scrapper init [--output P]
scrapper test                  # service credential / connectivity check
scrapper collection [--resume] [--from N --to N] [--limit N] [--dry-run] ...
scrapper release <discogs_id> [--save] [--prefer …] [--output json]   # live: fetch+enrich
scrapper artist <name> [--save] [--interactive] [--theaudiodb] [--perplexity] ...
scrapper artist-batch --from N --to N [--save] [--interactive] [--stats] ...
scrapper enrich-description [<id>] [--list-missing] [--force] [--from <id>] ...
scrapper backfill-videos [--masters | --theaudiodb | --check] [--dry-run] [--limit N] ...  # tv.json sources + playability
scrapper backfill-original-years [--dry-run] [--limit N] [--force]   # Discogs master years
scrapper backfill-formats [--dry-run] [--limit N] [--force]          # pressing detail / vinyl colours
scrapper backfill-fanart [--dry-run] [--limit N] [--force]           # TheAudioDB fanart beside artist photos
scrapper artist "Radiohead" --fanart 1,2                              # which fanart the site may use (off / numbers / auto)
scrapper artist "4 Non Blondes" --hero fanart01 --photo fanart01      # the site's hero and artist photo (no file changes)
scrapper upscale [--artists|--fanart|--albums] [--only slugs] [--dry-run]  # Real-ESRGAN via Upscayl; originals kept
scrapper report | generate-collection
scrapper maintenance find-missing [--show-orphaned] | reconcile [--threshold F]
```

Run `scrapper --help` or `scrapper <command> --help` for the full flag set.

## Build, install & run

Install the command and the app together:

```
./install.sh
```

This installs `scrapper` to `~/.cargo/bin`, copies Scrapper.app to `/Applications` (replacing the
one there, so quit it first) and writes a central pointer at `~/.config/scrapper/config.json` (`{ "root": "<this folder>" }`). Both find their real `config.json` + database + secrets via that pointer, so `scrapper status`
works from anywhere. Re-run `./install.sh` after pulling changes to rebuild.

Config discovery order: `--config <path>` → `./config.json` (in-folder dev) → the central
`~/.config/scrapper/config.json` pointer.

For local development without installing:

```
cargo build
cargo run -- status          # uses ./config.json from this folder
cargo run -p scrapper-desktop  # the app
cargo test --workspace && cargo clippy --workspace --all-targets
```

Requires `config.json` (copy `config.example.json`) plus the data assets (`collection_cache.db`,
`secrets/`, `discogs_cache/`) in this folder. All assets, secrets, and build artifacts are
git-ignored.

## Discogs authentication

**Use the personal access token for every request to `api.discogs.com`.** This includes
artist releases, catalogue searches, master versions and boxset discovery. Set
`discogs.access_token` in `scrapper/config.json` or supply `DISCOGS_ACCESS_TOKEN` in the
environment that starts the process. The environment takes precedence. Set
`discogs.username` for collection lookups. Keep credentials out of Git and logs.

Run `scrapper test` or use **Services** in the app to check the Discogs result. After
changing credentials, quit the app and open it again.

When adding an endpoint, put it in [`DiscogsService`](src/services/discogs.rs) and call
`self.get(path, query)`. The client sends `Authorization: Discogs token=…`, paces calls
and handles quota waits. Never fall back to an anonymous request. See the
[Discogs integration guide](../docs/api-integrations/discogs.md) for 401/403 and 429 handling.

## Testing

```
cargo test            # unit tests + sanitizer corpus gate
cargo clippy --all-targets
```

The **sanitizer corpus gate** (`tests/sanitizer_corpus.rs`) enumerates every folder under
`public/album` and `public/artist` and asserts each is reproducible from its JSON via the Rust
sanitizer. A short, documented allowlist covers legacy folders that predate certain sanitizer
rules (the current Python sanitizer doesn't reproduce them either) plus one macOS NFC/NFD
filesystem artifact; both sides are NFC-normalized before comparison.

The **JSON fidelity gate** (`tests/json_fidelity.rs`) regenerates album/artist JSON from the DB
and compares it *semantically* against the on-disk `public/` files (album ~98%, artist ~95%).
Excluded from the comparison are fields a DB-only regenerate cannot reproduce (`resource_url`,
per-track `artists`, the `services`/`raw_data` blobs — which in the old files are Python
dataclass-repr strings) and volatile timestamps. The residual misses are stale snapshots where
the DB has moved on (ids assigned, albums re-matched, videos backfilled), not serializer errors.

## Status

| Area | State |
|---|---|
| Scaffold, config, logging, assets | ✅ done |
| Folder sanitizer + corpus gate | ✅ verified against 4,509 folders |
| Database read layer + resume + maintenance | ✅ done |
| CLI surface (all commands/flags) | ✅ done |
| Local commands (status, db, backup, init, dry-runs, list-missing, maintenance) | ✅ working |
| API services (7) | ✅ done — `test` probes all 7 concurrently |
| Public JSON serializer (album + artist) | ✅ done — fidelity-tested vs `public/` |
| Image manager (hi-res download + source fallback) | ✅ done |
| Live `release <id>` (fetch → enrich → save → JSON + artwork) | ✅ done |
| Live `collection` (resume-aware, reuses the release pipeline) | ✅ done |
| Live `artist` (Discogs + Apple/Spotify/Last.fm/Wikipedia/TheAudioDB) | ✅ done |
| `generate-collection` (collection.json index) | ✅ done — 99.8% match vs existing |
| `artist-batch`, `enrich-description` (Perplexity), `backfill-videos`, `report` | ✅ done |
| `backfill-original-years` (Discogs master year → `year_original`) | ✅ done |
| `backfill-formats` (Discogs `formats[].text` → `format_details` / `vinyl_colours`) | ✅ done |
| `backfill-fanart` (TheAudioDB fanart → `{slug}-fanart01.jpg` …) | ✅ done |
| `upscale` (Upscayl / Real-ESRGAN, and the app's Images side) | ✅ done |
| Scrapper.app (browse, edit, arrivals, gaps, box sets, every command) | ✅ done |

### Enriching a release

Each release is enriched across Discogs, Apple Music, Spotify, Last.fm and **Wikipedia** (artist
bio). In the app, or with `--interactive`, you choose between the matches and can have
**Perplexity** write the description: add context, generate, and accept it or go without.
(TheAudioDB is artist-only; it's used by the `artist` command.)

### Services

`scrapper test` probes all seven concurrently with the real credentials:

| Service | Auth | Rate limit |
|---|---|---|
| Discogs | `Authorization: Discogs token=…` | 60/min |
| Apple Music | ES256 JWT (from the `.p8`), 12h expiry | 60/min |
| Spotify | client-credentials OAuth, cached token | 100/min |
| Last.fm | `api_key` param (+ MD5 signing available) | 60/min |
| Wikipedia | none (User-Agent only) | 120/min |
| TheAudioDB | token in URL path | 30/min |
| Perplexity | Bearer key; Agent API, `fast` effort | from config (20/min) |
