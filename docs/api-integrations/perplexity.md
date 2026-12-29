# Perplexity AI Integration

Perplexity AI provides AI-generated album descriptions. When a release has one, the
album page shows it ahead of Apple Music's editorial notes and the Last.fm wiki, which
are the fallback (see [pages.md](../frontend/pages.md), AlbumDetailPage).

## Overview

- **Endpoint**: `POST https://api.perplexity.ai/v1/agent` ([Agent API](https://docs.perplexity.ai/docs/agent-api/quickstart.md))
- **Auth**: API key
- **Rate Limit**: 20 requests/minute
- **Effort level**: `fast` (default)

The Agent API replaced the Sonar chat models, which Perplexity stopped supporting on
27 September 2026.

## Configuration

```json
{
  "perplexity": {
    "api_key": "YOUR_API_KEY",
    "effort": "fast",
    "rate_limit": 20
  }
}
```

`effort` picks the model, search settings and limits together: `fast`, `low`, `medium`, `high`,
`xhigh` or `ultra`. Higher levels research more deeply, and cost more and take longer. An old
`model` setting is ignored, so existing config files keep working.

### Getting Credentials

1. Go to [perplexity.ai](https://www.perplexity.ai/)
2. Navigate to API settings
3. Generate an API key

## Service

**Source**: `scrapper/src/services/perplexity` (Rust)

The Perplexity service generates album/artist descriptions. The request, prompt, and
response shapes documented here describe its behaviour.

## Methods

### is_available()

Check if API key is configured.

```python
if service.is_available():
    # Use service
else:
    print("Perplexity not configured")
```

---

### generate_album_description(artist, album, year=None, genres=None, labels=None)

Generate an AI description for an album.

```python
result = service.generate_album_description(
    artist="Radiohead",
    album="OK Computer",
    year=1997,
    genres=["Alternative Rock", "Art Rock"],
    labels=["Parlophone", "Capitol"]
)
```

**Parameters:**
| Name | Type | Required | Description |
|------|------|----------|-------------|
| artist | string | Yes | Artist name |
| album | string | Yes | Album title |
| year | int | No | Release year |
| genres | list | No | Genre list |
| labels | list | No | Record labels |

**Response:**
```python
{
    "description": "OK Computer, released in 1997 by Radiohead, marked a pivotal moment in alternative rock history. The album departed from the more conventional guitar-driven sound of their earlier work, incorporating electronic elements, atmospheric textures, and themes of modern alienation.\n\nCritically acclaimed upon release, OK Computer is widely regarded as one of the greatest albums ever made. Tracks like 'Paranoid Android,' 'Karma Police,' and 'No Surprises' showcase the band's ability to blend complex arrangements with emotionally resonant songwriting.\n\nThe album's exploration of technology, disconnection, and anxiety proved prescient, influencing countless artists and remaining culturally relevant decades after its release.",
    "generated_at": "2024-01-15T10:30:00Z",
    "model": "openai/gpt-6-luna",
    "source": "perplexity"
}
```

---

## Prompt Engineering

### System Prompt

```python
system_prompt = """You are a music journalist writing album descriptions for a record collection database. Write informative, engaging descriptions that:
1. Highlight the album's significance and sound
2. Mention critical reception and cultural impact
3. Reference notable tracks or themes
4. Are 2-3 paragraphs long
5. Use an objective, encyclopedic tone"""
```

### User Prompt Template

```python
user_prompt = f"""Write a description of the album "{album}" by {artist}.

Context:
- Release Year: {year or 'Unknown'}
- Genres: {', '.join(genres) if genres else 'Unknown'}
- Labels: {', '.join(labels) if labels else 'Unknown'}

Write 2-3 paragraphs focusing on the album's sound, significance, and reception."""
```

### API Request

```json
{
  "effort": "fast",
  "instructions": "You are a knowledgeable music critic and historian...",
  "input": "Write a 2-3 paragraph description of \"OK Computer\" by Radiohead..."
}
```

- `instructions` replaces the effort level's own prompt, which is what normally tells the model to
  search. The scrapper's prompts therefore ask for a web search themselves.
- No output limit is sent. The search step would use up part of it and could cut the text short.
- Requests time out after 120 seconds.

### API Response

The text is in the `output_text` parts of the `message` items in `output`; other items list the
searches that were run. Citation markers (`[1]` or `[web:1]`) and markdown emphasis are removed.
A response whose `status` is not `completed` counts as an error, so a cut-off description is never
saved.

---

## CLI Commands

### List Albums Missing Descriptions

```bash
scrapper enrich-description --list-missing
```

**Output:**
```
Albums without descriptions:
1. 12345678 - Artist Name - Album Title (1999)
2. 23456789 - Another Artist - Another Album (2005)
...
Total: 42 albums
```

### Generate for Single Album

```bash
# By Discogs ID
scrapper enrich-description 12345678

# Preview without saving
scrapper enrich-description 12345678 --dry-run

# Force regenerate existing
scrapper enrich-description 12345678 --force
```

### Generate by Title/Artist

```bash
scrapper enrich-description "OK Computer" --artist "Radiohead"
```

### Batch Processing

```bash
# Multiple IDs
scrapper enrich-description 123,456,789

# Process backwards from ID
scrapper enrich-description --from 33817755

# Custom batch size (pause every N)
scrapper enrich-description --from 33817755 --batch-size 25
```

---

## Fallback Behavior

Perplexity is used as a fallback when other sources fail:

```mermaid
flowchart TD
    Start[Check Description] --> Apple{Apple Music Editorial?}
    Apple -->|Yes| Done[Use Apple Music]
    Apple -->|No| LastFM{Last.fm Wiki?}
    LastFM -->|Yes| Done2[Use Last.fm]
    LastFM -->|No| Perplexity{Generate with AI?}
    Perplexity -->|Yes| Generate[Call Perplexity]
    Perplexity -->|No| NoDesc[No Description]
    Generate --> Done3[Use AI Description]
```

### Orchestrator Integration

```python
# In orchestrator.py
def enrich_release(self, release):
    # Try other sources first
    description = None

    if self.apple_music:
        am_data = self.apple_music.get_release_details(...)
        description = am_data.get("editorialNotes", {}).get("short")

    if not description and self.lastfm:
        lf_data = self.lastfm.get_album_info(...)
        description = lf_data.get("wiki", {}).get("summary")

    # Fallback to Perplexity
    if not description and self.perplexity and self.perplexity.is_available():
        result = self.perplexity.generate_album_description(
            artist=release.artist,
            album=release.title,
            year=release.year,
            genres=release.genres,
            labels=release.labels
        )
        release.raw_data["services"]["perplexity"] = result
```

---

## Data Storage

### Database

```python
# Store in SQLite
db.update_release_perplexity_description(
    discogs_id=123456,
    description={
        "description": "Generated text...",
        "generated_at": "2024-01-15T10:30:00Z",
        "model": "openai/gpt-6-luna"
    }
)
```

### JSON File

```python
# Update album JSON
updater.update_album_perplexity_description(
    discogs_id=123456,
    title="OK Computer",
    artists=["Radiohead"],
    description_data={
        "description": "Generated text...",
        "generated_at": "2024-01-15T10:30:00Z",
        "model": "openai/gpt-6-luna"
    }
)
```

### JSON Structure

```json
{
  "raw_data": {
    "services": {
      "perplexity": {
        "description": "OK Computer, released in 1997...",
        "generated_at": "2024-01-15T10:30:00Z",
        "model": "openai/gpt-6-luna",
        "source": "perplexity"
      }
    }
  }
}
```

---

## Error Handling

```python
try:
    result = service.generate_album_description(artist, album)
except RateLimitError:
    # 20/min limit
    time.sleep(60)
    result = service.generate_album_description(artist, album)
except ServiceError as e:
    print(f"Generation failed: {e}")
    result = None
```

---

## Usage

When a Perplexity API key is configured, the backend generates an album description
from the artist, album, year, genres, and labels, and stores the returned text plus
`generated_at`, `source` and `model` (the model that wrote it; older records say `sonar`) under
`raw_data.services.perplexity` (see [JSON Structure](#json-structure) above). It is only
invoked as a fallback when no editorial notes or wiki content are available.

---

## Frontend Usage

```typescript
// Description priority in AlbumDetailPage.tsx
const description =
  // Apple Music editorial (preferred)
  album.raw_data?.services?.apple_music?.editorial_notes?.short ||
  album.raw_data?.services?.apple_music?.editorial_notes?.standard ||
  // Last.fm wiki
  album.raw_data?.services?.lastfm?.wiki_summary ||
  album.raw_data?.services?.lastfm?.wiki_content ||
  // AI fallback
  album.raw_data?.services?.perplexity?.description ||
  null;

{description && (
  <div className="album-description">
    <p>{description}</p>
    {album.raw_data?.services?.perplexity?.description && (
      <span className="text-muted text-sm">AI-generated description</span>
    )}
  </div>
)}
```

---

## Cost Considerations

- Monitor token usage
- Batch processing with pauses
- Cache results to avoid regeneration
- Use `--dry-run` to preview

## Related Documentation

- [Backend CLI](../backend/cli-commands.md) - enrich-description command
- [Data Schemas](../data/schemas.md) - Perplexity data structure
- [Orchestration](../backend/orchestration.md) - Fallback behavior
