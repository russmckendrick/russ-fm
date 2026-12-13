# Discogs API Integration

Discogs is the primary data source for russ.fm, providing collection management and release metadata.

## Authentication

**Send the configured personal access token on every request to `https://api.discogs.com`.**
This applies to collection data, individual records, every page of an artist's releases,
master versions and all searches. Public catalogue data still needs authentication.
A successful box lookup only verifies that request. The artist listing and each
subsequent lookup need the same header.

1. Generate a personal access token in [Discogs developer settings](https://www.discogs.com/settings/developers).
2. Put the raw token in the git-ignored `scrapper/config.json` or set `DISCOGS_ACCESS_TOKEN`.
   Use `discogs.username` or `DISCOGS_USERNAME` for collection lookups. Environment variables
   override the file, including when set to an empty string.
3. Restart the process after changing its configuration. Run `scrapper test` or check
   **Services** in the web UI. Inspect the Discogs result, since unconfigured services
   are skipped. The probe reads one collection item or uses a release when no username is set.

```json
{
  "discogs": {
    "access_token": "YOUR_PERSONAL_ACCESS_TOKEN",
    "username": "YOUR_DISCOGS_USERNAME"
  }
}
```

### Adding an endpoint

Use [`DiscogsService`](../../scrapper/src/services/discogs.rs) from the CLI, TUI,
web jobs and [`discogs-sub`](../backend/discogs-sub.md). Inside the service, use
`self.get(path, query)` for every request, including retries and pagination.
It adds `Authorization: Discogs token=…` and fails locally if the token is missing.
Never fall back to anonymous access, put the token in a URL or log the header.
Keep this header scoped to the Discogs API. Artwork downloads use the image client.

```rust
let release = services.discogs.get_release("39407809").await?;
let masters = services.discogs.search_masters("Iron Maiden", "Killers", 10).await?;
```

From `scrapper/`, run `cargo test --lib services::discogs` to check the header and
retry behaviour against a local HTTP server. No live credentials are needed.
For the upstream endpoint reference, see [Discogs API documentation](https://www.discogs.com/developers).

## Rate limiting

The client spaces requests at least one second apart. Jobs in the same scrapper
process share this schedule, including retries. Separate CLI processes have their
own timers. Avoid running several bulk jobs against the same account at once.

| Response | Client behaviour |
|---|---|
| 200 with `X-Discogs-Ratelimit-Remaining: 0` | Use the successful response and delay the next request. |
| 429, or 401/403 with zero remaining or `Retry-After` | Log the pause and retry the same request within the configured attempt budget. |
| 401/403 without either quota signal | Return `ServiceError::Auth` immediately. Check the active configuration and environment override. |
| 404 | Return `ServiceError::NotFound` without retrying. |

A quota pause follows `Retry-After` (seconds or HTTP date), defaulting to 60 seconds
when unavailable. The next attempt must also satisfy the normal retry delay.
`processing.retry_attempts` defaults to three total attempts. The default
`processing.retry_delay` of five seconds gives ordinary retry waits of five and ten seconds.

[Boxset discovery](../backend/cli-commands.md#boxset-discovery) stops on an access
error or an exhausted quota retry budget. Jobs marks the run as failed and keeps
any saved links. A successful search with no matches skips just that album.

## Methods

| Method | Result |
|---|---|
| `health_check()` | Authentication probe and a short status message |
| `get_artist(id)`, `get_release(id)`, `master(id)` | The full Discogs JSON object |
| `get_user_collection(username)` | All release entries, newest first, fetched in pages of 100 |
| `get_user_collection_page(username, page)` | One page of entries and the total number of pages |
| `collection_date_added(username, release_id)` | The first instance's `date_added`, when available |

### Catalogue search

- `artist_masters(id)` lists main-role masters, up to ten pages of 100 rows. Boxsets use
  `artist_masters_until` to stop after the page containing the last exact title match.
  They reuse `main_release` from the candidate when present.
- `search_masters(artist, title, limit)` supplies fallback candidates. The chosen master
  is fetched separately if its main release ID is missing.
- `search_artist(name, limit)` and `search_release(query)` search by free text.
  Search methods return the raw object containing `results` and `pagination`.
- `search_barcode(barcode)`, `search_releases(artist, title, limit)` and
  `master_versions(master_id)` support the draft builder. An empty artist searches by
  title alone. The builder merges search hits with up to 100 versions since new
  releases may appear in search before they are linked to a master.

### Example release (abridged)

```json
{
    "id": 123456,
    "title": "OK Computer",
    "artists": [
        {
            "id": 3840,
            "name": "Radiohead",
            "resource_url": "https://api.discogs.com/artists/3840"
        }
    ],
    "artists_sort": "Radiohead",
    "year": 1997,
    "released": "1997-06-16",
    "country": "UK",
    "genres": ["Electronic", "Rock"],
    "styles": ["Alternative Rock", "Art Rock"],
    "labels": [
        {
            "id": 233,
            "name": "Parlophone",
            "catno": "7243 8 55229 2 5"
        }
    ],
    "formats": [
        {
            "name": "CD",
            "qty": "1",
            "descriptions": ["Album"]
        }
    ],
    "tracklist": [
        {
            "position": "1",
            "title": "Airbag",
            "duration": "4:44"
        },
        {
            "position": "2",
            "title": "Paranoid Android",
            "duration": "6:23"
        }
    ],
    "images": [
        {
            "type": "primary",
            "uri": "https://img.discogs.com/...",
            "resource_url": "https://api.discogs.com/images/...",
            "width": 600,
            "height": 600
        }
    ],
    "uri": "https://www.discogs.com/release/123456",
    "master_id": 21491,
    "master_url": "https://api.discogs.com/masters/21491",
    "data_quality": "Correct",
    "community": {
        "have": 45000,
        "want": 8000,
        "rating": {
            "count": 3500,
            "average": 4.6
        }
    },
    "identifiers": [
        {
            "type": "Barcode",
            "value": "724385522925"
        }
    ],
    "videos": [
        {
            "uri": "https://www.youtube.com/watch?v=...",
            "title": "Radiohead - Paranoid Android"
        }
    ]
}
```

### Example collection entries

```json
[
    {
        "id": 12345,
        "instance_id": 67890,
        "folder_id": 0,
        "date_added": "2024-01-10T15:00:00-08:00",
        "rating": 0,
        "basic_information": {
            "id": 123456,
            "title": "OK Computer",
            "year": 1997,
            "artists": [
                {
                    "id": 3840,
                    "name": "Radiohead"
                }
            ],
            "labels": [{"name": "Parlophone"}],
            "formats": [{"name": "CD"}],
            "genres": ["Electronic", "Rock"],
            "styles": ["Alternative Rock", "Art Rock"],
            "thumb": "https://img.discogs.com/...",
            "cover_image": "https://img.discogs.com/..."
        }
    }
]
```

### master_year(master_id)

Original release year of a Discogs master (`GET /masters/{id}`), used for
`year_original` in `collection.json`. Rust: `DiscogsService::master_year` in
`scrapper/src/services/discogs.rs`.

```rust
let year: Option<i64> = services.discogs.master_year("48660").await?; // Some(1991)
```

- Returns the master's `year`; Discogs uses 0 for unknown, which becomes `None`.
- The lookup shares the authenticated request budget with searches and listings.
- `DiscogsService::master_id_of(&release)` reads a release's `master_id`
  (number or string; 0 or absent means no master).

`DiscogsService::master(id)` returns the whole master payload, so one request gives
both the year (`master_year_of`) and the master's `videos[]` (`videos_of`, which also
reads a release payload). The master's videos cover every edition, so there are usually
far more of them than on one pressing.

`process_release` and the detail editor's Discogs refresh store the results as
`raw_data.discogs.master_id` / `master_year` / `master_videos`, beside the release's own
full `videos` objects. Stored values are reused while the master is unchanged.
Missing master videos are filled by `scrapper backfill-videos --masters`; older rows are filled by
`scrapper backfill-original-years` (see
[CLI commands](../backend/cli-commands.md#backfill-original-years)).

## Data Mapping

### Discogs → Release Model

| Discogs Field | Model Field |
|---------------|-------------|
| id | discogs_id |
| title | title |
| year | year |
| released | released |
| country | country |
| genres | genres |
| styles | styles |
| labels[].name | labels |
| formats[].name | formats |
| formats[] (`name`, `qty`, `descriptions`, `text`) | raw_data.discogs.formats (→ album JSON `format_details`; colours from `text` → `vinyl_colours`) |
| tracklist (`type_` heading/index kept as `type`; an index row's `sub_tracks` flattened in after it with `parent`) | tracklist (see [Tracklist rows](../data/schemas.md#tracklist-rows-headings-suites-and-movements)) |
| images | images |
| artists | artists |
| uri | discogs_url |
| master_id | raw_data.discogs.master_id |
| masters/{id} → year | raw_data.discogs.master_year (→ collection.json `year_original`) |

## Related Documentation

- [Backend Services](../backend/services.md)
- [Orchestration](../backend/orchestration.md)
- [Data Models](../data/models.md)
