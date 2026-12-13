//! `release` command and the reusable single-release processing pipeline used by `collection`.
//!
//! `process_release` fetches a release from Discogs, enriches it across services, and (when
//! asked) persists to the DB and writes the public JSON + hi-res artwork.

use anyhow::{bail, Context, Result};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Map, Value};

use crate::cli::{ImageSource, OutputFormat, ReleaseArgs};
use crate::db::{boxset_section_headers, Db, ReleaseRecord};
use crate::output::{images, release_to_value, to_pretty_sorted};
use crate::sanitize::release_folder_name;
use crate::services::{http::ServiceError, Services};
use crate::util::now_iso;
use crate::Config;
use tokio::sync::{mpsc::UnboundedSender, oneshot};

/// Requests sent from the enrichment pipeline to an interactive UI (the TUI, or a web UI job).
pub enum UiRequest {
    Pick(PickRequest),
    Describe(DescribeRequest),
}

/// An interactive Perplexity description round: show the current preview and collect the next
/// action (regenerate with edited context, accept, or skip).
pub struct DescribeRequest {
    pub artist: String,
    pub album: String,
    pub preview: String,
    pub context: String,
    pub reply: oneshot::Sender<DescribeAction>,
}

/// What the user chose in a [`DescribeRequest`].
pub enum DescribeAction {
    /// (Re)generate the description using this context.
    Generate(String),
    /// Keep the current description.
    Accept,
    /// Don't add a description.
    Skip,
}

/// A request for the user to choose among candidate matches (used by the TUI modal picker).
pub struct PickRequest {
    /// What is being matched, e.g. "Spotify · BASIC — BASIC".
    pub prompt: String,
    /// Column headers, e.g. ["Title", "Artist", "Year", "Type"].
    pub header: Vec<&'static str>,
    /// One row of cells per candidate.
    pub rows: Vec<Vec<String>>,
    pub reply: oneshot::Sender<Option<usize>>,
}

/// How a release's service matches are chosen.
pub enum MatchPicker {
    /// Always take the first (best) result — non-interactive.
    First,
    /// Prompt on the terminal via dialoguer (CLI `--interactive`).
    Cli,
    /// Ask an interactive UI to show a picker and await the reply: the TUI's modal, or a
    /// prompt in the web UI (see `web::jobs::JobCtx::picker`).
    Tui(UnboundedSender<UiRequest>),
}

impl MatchPicker {
    /// The picker for `--interactive`: the web UI's prompts when this run is a web UI job
    /// (see [`super::out`]), else dialoguer on the terminal.
    pub fn interactive() -> Self {
        match super::out::current().and_then(|c| c.prompts) {
            Some(tx) => MatchPicker::Tui(tx),
            None => MatchPicker::Cli,
        }
    }

    /// True when matches are chosen interactively (so enrichment must run sequentially).
    pub fn is_interactive(&self) -> bool {
        !matches!(self, MatchPicker::First)
    }

    /// Choose a row index, or `None` to skip the match.
    pub async fn pick(&self, prompt: &str, header: &[&'static str], rows: &[Vec<String>]) -> Option<usize> {
        match self {
            MatchPicker::First => Some(0),
            MatchPicker::Cli => cli_pick(prompt, header, rows),
            MatchPicker::Tui(tx) => {
                let (reply, rx) = oneshot::channel();
                let req = PickRequest { prompt: prompt.into(), header: header.to_vec(), rows: rows.to_vec(), reply };
                if tx.send(UiRequest::Pick(req)).is_err() {
                    return None;
                }
                rx.await.ok().flatten()
            }
        }
    }

    /// One round of interactive description: show `preview`/`context`, return the user's action.
    pub(crate) async fn describe(&self, artist: &str, album: &str, preview: &str, context: &str) -> DescribeAction {
        match self {
            MatchPicker::First => DescribeAction::Skip,
            MatchPicker::Cli => cli_describe(artist, album, preview, context),
            MatchPicker::Tui(tx) => {
                let (reply, rx) = oneshot::channel();
                let req = DescribeRequest {
                    artist: artist.into(),
                    album: album.into(),
                    preview: preview.into(),
                    context: context.into(),
                    reply,
                };
                if tx.send(UiRequest::Describe(req)).is_err() {
                    return DescribeAction::Skip;
                }
                rx.await.unwrap_or(DescribeAction::Skip)
            }
        }
    }
}

/// Where a long-running op reports lines and per-item progress: stdout for the CLI, the
/// message channel for the TUI. Trait objects (not generics) keep the op futures `Send` for
/// `tokio::spawn` and keep `ops` free of any UI type.
pub struct ProgressSink<'a> {
    pub log: &'a (dyn Fn(String) + Send + Sync),
    pub progress: &'a (dyn Fn(usize, usize) + Send + Sync),
}

impl ProgressSink<'_> {
    pub fn log(&self, line: impl Into<String>) {
        (self.log)(line.into())
    }

    pub fn progress(&self, done: usize, total: usize) {
        (self.progress)(done, total)
    }
}

/// Options for [`discover_boxset`] (the `--save` / `--prefer` / `--force-refresh` flags).
#[derive(Clone, Copy, Debug)]
pub struct BoxsetDiscoveryOptions {
    pub save: bool,
    /// Preferred artwork source key (see [`prefer_key`]); `None` keeps existing artwork.
    pub prefer: Option<&'static str>,
    /// Refetch the box itself from Discogs even when the stored record has section headers.
    pub force_refresh: bool,
}

/// What a [`discover_boxset`] run achieved.
#[derive(Clone, Copy, Debug, Default)]
pub struct BoxsetDiscoveryOutcome {
    /// Albums processed and linked as members.
    pub linked: usize,
    /// Album titles found in the box.
    pub total: usize,
    /// Entries written to collection.json (`None` when not saving).
    pub regenerated: Option<usize>,
}

/// CLI description loop step via dialoguer.
fn cli_describe(artist: &str, album: &str, preview: &str, context: &str) -> DescribeAction {
    use dialoguer::{theme::ColorfulTheme, Input, Select};
    tokio::task::block_in_place(|| {
        if preview.is_empty() {
            let ctx: String = Input::with_theme(&ColorfulTheme::default())
                .with_prompt(format!("Perplexity context for {artist} — {album} (blank for none)"))
                .allow_empty(true)
                .with_initial_text(context)
                .interact_text()
                .unwrap_or_default();
            DescribeAction::Generate(ctx)
        } else {
            crate::say!("\n{preview}\n");
            let choice = Select::with_theme(&ColorfulTheme::default())
                .with_prompt("Description")
                .items(["Accept", "Regenerate (new context)", "Skip"])
                .default(0)
                .interact_opt()
                .ok()
                .flatten();
            match choice {
                Some(0) => DescribeAction::Accept,
                Some(1) => {
                    let ctx: String = Input::with_theme(&ColorfulTheme::default())
                        .with_prompt("New context (blank for none)")
                        .allow_empty(true)
                        .interact_text()
                        .unwrap_or_default();
                    DescribeAction::Generate(ctx)
                }
                _ => DescribeAction::Skip,
            }
        }
    })
}

/// Interactive Perplexity description. Headless (`First`) skips; otherwise loops
/// generate → preview → accept/regenerate/skip. Returns the stored description object.
async fn enrich_perplexity(
    services: &Services,
    picker: &MatchPicker,
    artist: &str,
    album: &str,
    genres: &[String],
    labels: &[String],
    initial_context: Option<&str>,
) -> Option<Value> {
    if !services.perplexity.is_configured() || matches!(picker, MatchPicker::First) {
        return None;
    }
    let mut context = initial_context.unwrap_or("").to_string();
    let mut preview = String::new();
    let mut data: Option<Value> = None;
    loop {
        match picker.describe(artist, album, &preview, &context).await {
            DescribeAction::Generate(ctx) => {
                context = ctx;
                let ctx_opt = (!context.trim().is_empty()).then_some(context.as_str());
                match services.perplexity.generate_album_description(artist, album, genres, labels, ctx_opt).await {
                    Ok(v) => {
                        preview = v.get("description").and_then(|d| d.as_str()).unwrap_or("").to_string();
                        data = Some(v);
                    }
                    Err(e) => {
                        preview = format!("(generation failed: {e})");
                        data = None;
                    }
                }
            }
            DescribeAction::Accept => return data,
            DescribeAction::Skip => return None,
        }
    }
}

/// The primary artist's Wikipedia summary, from the article Wikidata links to its Discogs
/// artist ID (never guessed from the name); returns (url, biography).
async fn enrich_wikipedia(services: &Services, discogs_artist_id: Option<&str>) -> Option<(Option<String>, String)> {
    let identity = crate::ops::identity::resolve(services, discogs_artist_id?).await.ok()?;
    let summary = crate::ops::artist::wikipedia_summary(services, identity.wikipedia_title.as_deref()?).await?;
    let bio = summary.get("biography").and_then(|b| b.as_str())?.to_string();
    Some((summary.get("url").and_then(|u| u.as_str()).map(String::from), bio))
}

/// Which services contributed enrichment for a release, and whether artwork was saved.
#[derive(Clone, Copy, Default)]
pub struct EnrichFlags {
    pub apple: bool,
    pub spotify: bool,
    pub lastfm: bool,
    pub wikipedia: bool,
    pub perplexity: bool,
    pub image: bool,
}

/// Strip a Discogs disambiguation suffix like " (2)" from an artist name.
pub(crate) fn clean_artist_name(name: &str) -> String {
    static SUFFIX: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s*\(\d+\)$").unwrap());
    SUFFIX.replace(name.trim(), "").to_string()
}

pub fn prefer_key(p: Option<ImageSource>) -> Option<&'static str> {
    p.map(|s| match s {
        ImageSource::AppleMusic => "apple_music",
        ImageSource::Spotify => "spotify",
        ImageSource::Theaudiodb => "theaudiodb",
        ImageSource::Discogs => "discogs",
        ImageSource::V1 => "v1",
    })
}

/// Shared HTTP client for artwork downloads.
pub fn image_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("MusicCollectionManager/1.0")
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .expect("building image client")
}

fn str_field(v: &Value, path: &[&str]) -> Option<String> {
    let mut cur = v;
    for p in path {
        cur = cur.get(p)?;
    }
    cur.as_str().map(String::from)
}

/// Fetch, enrich and assemble a release. When `write_files` is set, also download the hi-res
/// artwork, persist to the DB and write the public JSON. Returns the (possibly DB-reloaded)
/// record and the enrichment flags.
///
/// `boxset_parent` links this release as a member of a boxset (`raw_data.boxset`); when `None`,
/// any link already stored on the release is preserved so refreshes don't silently unlink it.
///
/// `keep_existing_artwork` leaves an already-downloaded hi-res cover untouched (boxset runs:
/// skipped service pickers would otherwise let a low-res Last.fm/Discogs image replace it).
#[allow(clippy::too_many_arguments)]
pub async fn process_release(
    cfg: &Config,
    services: &Services,
    db: &Db,
    client: &reqwest::Client,
    discogs_id: &str,
    write_files: bool,
    prefer: Option<&str>,
    picker: &MatchPicker,
    collection_date_added: Option<&str>,
    boxset_parent: Option<&str>,
    keep_existing_artwork: bool,
) -> Result<(ReleaseRecord, EnrichFlags)> {
    let discogs = services
        .discogs
        .get_release(discogs_id)
        .await
        .with_context(|| format!("fetching Discogs release {discogs_id}"))?;

    let title = str_field(&discogs, &["title"]).unwrap_or_default();
    let primary_artist = discogs
        .get("artists")
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .and_then(|a| a.get("name"))
        .and_then(|n| n.as_str())
        .map(clean_artist_name)
        .unwrap_or_default();

    let mut artists_json: Vec<Value> = discogs
        .get("artists")
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .map(|a| {
                    json!({
                        "name": clean_artist_name(a.get("name").and_then(|n| n.as_str()).unwrap_or("")),
                        "role": a.get("role").cloned().unwrap_or_else(|| json!("")),
                        "discogs_id": a.get("id").map(|i| json!(i.to_string())).unwrap_or(Value::Null),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let name_list = |key: &str| -> Vec<Value> {
        discogs
            .get(key)
            .and_then(|a| a.as_array())
            .map(|arr| arr.iter().filter_map(|x| x.get("name").cloned()).collect())
            .unwrap_or_default()
    };

    let images_json: Vec<Value> = discogs
        .get("images")
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .map(|img| {
                    json!({
                        "url": img.get("uri").cloned().unwrap_or(Value::Null),
                        "type": img.get("type").cloned().unwrap_or(Value::Null),
                        "width": img.get("width").cloned().unwrap_or(Value::Null),
                        "height": img.get("height").cloned().unwrap_or(Value::Null),
                        "resource_url": img.get("resource_url").cloned().unwrap_or(Value::Null),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let tracklist_json = tracklist_from_discogs(&discogs);

    let videos = crate::services::discogs::DiscogsService::extract_video_uris(&discogs);
    let discogs_url = str_field(&discogs, &["uri"]);

    // Enrich. Interactive runs sequentially (it prompts); otherwise concurrently.
    let (apple, spotify, lastfm) = if picker.is_interactive() {
        let lastfm = enrich_lastfm(services, &primary_artist, &title).await;
        let apple = enrich_apple(services, &primary_artist, &title, picker).await;
        let spotify = enrich_spotify(services, &primary_artist, &title, picker).await;
        (apple, spotify, lastfm)
    } else {
        tokio::join!(
            enrich_apple(services, &primary_artist, &title, picker),
            enrich_spotify(services, &primary_artist, &title, picker),
            enrich_lastfm(services, &primary_artist, &title),
        )
    };
    let mut flags = EnrichFlags {
        apple: apple.is_some(),
        spotify: spotify.is_some(),
        lastfm: lastfm.is_some(),
        ..Default::default()
    };

    // Wikipedia bio for the primary artist. This belongs to the ARTIST record (single source of
    // truth — release JSONs join it at write time); it is seeded onto the artist row below once
    // save_release has created it, never embedded into the release.
    let primary_artist_id = discogs.pointer("/artists/0/id").map(|i| i.to_string());
    let wiki = enrich_wikipedia(services, primary_artist_id.as_deref()).await;
    flags.wikipedia = wiki.is_some();

    // Assemble raw_data + external IDs.
    let mut raw = Map::new();
    raw.insert(
        "discogs".into(),
        json!({
            "images": discogs.get("images").cloned().unwrap_or(json!([])),
            // The full per-disc formats (colour lives in `text`); `release.formats` keeps only names.
            "formats": discogs.get("formats").cloned().unwrap_or(json!([])),
            // Full video objects (title, duration, embed) for tv.json; `release.videos` keeps URLs.
            "videos": crate::services::discogs::DiscogsService::videos_of(&discogs),
            // Release-level `extraartists` (producers, engineers, players) → album JSON `credits`.
            "credits": crate::credits::release_credits(&discogs),
        }),
    );
    if let Some(a) = &apple {
        raw.insert("apple_music".into(), a.clone());
    }
    if let Some(s) = &spotify {
        raw.insert("spotify".into(), s.clone());
    }
    if let Some(l) = &lastfm {
        raw.insert("lastfm".into(), l.clone());
    }

    // Perplexity album description (interactive; headless skips).
    let genre_strs: Vec<String> = discogs
        .get("genres")
        .and_then(|g| g.as_array())
        .map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect())
        .unwrap_or_default();
    let label_strs: Vec<String> = name_list("labels").iter().filter_map(|v| v.as_str().map(String::from)).collect();
    if let Some(desc) = enrich_perplexity(services, picker, &primary_artist, &title, &genre_strs, &label_strs, None).await {
        raw.insert("perplexity".into(), desc);
        flags.perplexity = true;
    }

    let existing = db.get_release_by_discogs_id(discogs_id)?;

    // Discogs master: keep the release's master_id and the master's original year (the
    // release's own year is the pressing, which for reissues can be decades later).
    if let Some(d) = raw.get_mut("discogs").and_then(|d| d.as_object_mut()) {
        d.extend(discogs_master_fields(services, &discogs, existing.as_ref()).await);
    }

    // Boxset membership: a new link wins, otherwise carry over the stored one — raw_data is
    // rebuilt from scratch here, so without this a refresh would drop the link.
    let boxset_link = boxset_parent
        .map(|p| json!({ "parent_discogs_id": p }))
        .or_else(|| existing.as_ref().and_then(|r| r.raw_data.get("boxset").cloned()));
    let parent_discogs_id = boxset_link
        .as_ref()
        .and_then(|b| b.get("parent_discogs_id"))
        .and_then(|p| p.as_str())
        .map(String::from);
    if let Some(link) = boxset_link {
        raw.insert("boxset".into(), link);
    }
    // Hand-set overrides (the vinyl colour Discogs is missing) outlive a re-scrape the same way.
    if let Some(overrides) = existing.as_ref().and_then(|r| r.raw_data.get("overrides").cloned()) {
        raw.insert("overrides".into(), overrides);
    }

    let raw_data = Value::Object(raw);

    // Keep hand-set credit roles across a re-scrape, then flag a band's line-up as members.
    if let Some(prev) = existing.as_ref() {
        crate::credits::carry_over_roles(&mut artists_json, &prev.artists);
    }
    crate::credits::mark_band_members(&mut artists_json);

    let now = now_iso();
    let created_at = existing.as_ref().and_then(|r| r.created_at.clone()).unwrap_or_else(|| now.clone());
    // Prefer the authoritative Discogs collection date; fall back to any existing DB value.
    // Boxset members aren't Discogs collection items, so they inherit the parent's date and
    // cluster with the box wherever anything sorts by date_added.
    let date_added = collection_date_added
        .map(String::from)
        .or_else(|| existing.as_ref().and_then(|r| r.date_added.clone()))
        .or_else(|| {
            parent_discogs_id
                .as_deref()
                .and_then(|p| db.get_release_by_discogs_id(p).ok().flatten())
                .and_then(|p| p.date_added)
        });

    let folder = release_folder_name(&title, discogs_id);
    let local_images = release_local_images(cfg, &folder);

    let mut rec = ReleaseRecord {
        id: discogs_id.to_string(),
        discogs_id: Some(discogs_id.to_string()),
        title: title.clone(),
        artists: Value::Array(artists_json),
        year: discogs.get("year").and_then(|y| y.as_i64()),
        released: str_field(&discogs, &["released"]),
        country: str_field(&discogs, &["country"]),
        formats: Value::Array(name_list("formats")),
        labels: Value::Array(name_list("labels")),
        genres: discogs.get("genres").cloned().unwrap_or_else(|| json!([])),
        styles: discogs.get("styles").cloned().unwrap_or_else(|| json!([])),
        images: Value::Array(images_json),
        tracklist: Value::Array(tracklist_json),
        videos: json!(videos),
        apple_music_id: apple.as_ref().and_then(|a| a.get("id")).and_then(|v| v.as_str()).map(String::from),
        spotify_id: spotify.as_ref().and_then(|s| s.get("id")).and_then(|v| v.as_str()).map(String::from),
        lastfm_mbid: lastfm.as_ref().and_then(|l| l.get("mbid")).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from),
        discogs_url,
        apple_music_url: apple.as_ref().and_then(|a| a.get("url")).and_then(|v| v.as_str()).map(String::from),
        spotify_url: spotify.as_ref().and_then(|s| s.get("url")).and_then(|v| v.as_str()).map(String::from),
        lastfm_url: lastfm.as_ref().and_then(|l| l.get("url")).and_then(|v| v.as_str()).map(String::from),
        release_name_discogs: Some(title.clone()),
        release_name_apple_music: apple.as_ref().and_then(|a| a.get("name")).and_then(|v| v.as_str()).map(String::from),
        release_name_spotify: spotify.as_ref().and_then(|s| s.get("name")).and_then(|v| v.as_str()).map(String::from),
        enrichment_data: json!({}),
        local_images,
        raw_data,
        created_at: Some(created_at),
        updated_at: Some(now),
        date_added,
    };

    if write_files {
        let album_dir = cfg.releases_dir();
        // If the stored title produced a different folder (manual edit, or the Discogs title
        // changed upstream), move the old folder along so its images and JSON aren't stranded.
        if let Some(prev) = existing.as_ref() {
            let old_folder = release_folder_name(&prev.title, discogs_id);
            if let Some(plan) = crate::ops::rename::plan(&album_dir, &old_folder, &folder) {
                if let Err(e) = crate::ops::rename::apply(&plan, crate::ops::rename::RELEASE_SUFFIXES) {
                    tracing::warn!("could not move {old_folder} to {folder}: {e}");
                }
            }
        }
        let target = cfg.image_sizes.hi_res.split('x').next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(2000);
        let existing_art = album_dir.join(&folder).join(format!("{folder}-hi-res.jpg"));
        flags.image = if keep_existing_artwork && existing_art.exists() {
            tracing::info!("keeping existing hi-res artwork for {folder}");
            true
        } else {
            images::download_release_hires(client, &album_dir, &folder, &rec.raw_data, target, prefer).await.is_some()
        };

        db.save_release(&rec).context("saving release to database")?;
        // A newly added record: refetch its artists' TheAudioDB videos so a new album's
        // official videos reach tv.json (save_release has just seeded any new artist rows).
        if existing.is_none() {
            crate::ops::videos::refresh_release_artist_videos(services, db, &rec).await;
            // Its artists' Discogs members/groups/aliases (for /explore), when the row only has
            // the seeded release credit or the old scrapper's failed-fetch stub.
            crate::ops::artist_discogs::refresh_release_artists(cfg, services, db, &rec).await;
        }
        // save_release seeded any missing artist rows; give the primary artist the Wikipedia
        // find when it has no biography yet, so the release JSON join picks it up right away.
        if let Some((url, bio)) = &wiki {
            if let Ok(Some(mut artist)) = db.get_artist_by_name(&primary_artist) {
                if artist.biography.as_deref().is_none_or(str::is_empty) {
                    artist.biography = Some(bio.clone());
                    if artist.wikipedia_url.is_none() {
                        artist.wikipedia_url = url.clone();
                    }
                    artist.updated_at = Some(now_iso());
                    let _ = crate::ops::artist::persist_artist(cfg, db, &artist);
                }
            }
        }
        if let Some(saved) = db.get_release_by_discogs_id(discogs_id)? {
            rec = saved;
        }
        let value = release_to_value(&rec, db);
        let release_folder = album_dir.join(&folder);
        std::fs::create_dir_all(&release_folder)?;
        std::fs::write(release_folder.join(format!("{folder}.json")), to_pretty_sorted(&value))?;
    }

    Ok((rec, flags))
}

/// Map the `--field` CLI value onto the internal field enum.
fn release_field(field: crate::cli::RefreshField) -> ReleaseField {
    use crate::cli::RefreshField;
    match field {
        RefreshField::Tracks => ReleaseField::Tracks,
        RefreshField::Videos => ReleaseField::Videos,
        RefreshField::Discogs => ReleaseField::Discogs,
        RefreshField::Apple => ReleaseField::Apple,
        RefreshField::Spotify => ReleaseField::Spotify,
        RefreshField::Lastfm => ReleaseField::Lastfm,
        RefreshField::Images => ReleaseField::Images,
    }
}

pub async fn run(cfg: &Config, args: ReleaseArgs) -> Result<()> {
    let services = Services::new(cfg);
    let db = Db::open(cfg.db_path())?;
    if !services.discogs.is_configured() {
        bail!("Discogs is not configured — set discogs.access_token in config.json");
    }
    let client = image_client();

    // No positional release ID + --boxset = interactive boxset discovery.
    let Some(discogs_id) = args.discogs_id.clone() else {
        let Some(box_id) = args.boxset.clone() else {
            bail!("provide a Discogs release ID, or use --boxset <BOX_ID> alone to discover and link a boxset's albums");
        };
        return run_boxset_discovery(cfg, &services, &db, &client, &args, &box_id).await;
    };

    if let Some(parent_id) = args.boxset.as_deref() {
        if parent_id == discogs_id {
            bail!("--boxset must reference a different release than the one being processed");
        }
        if db.get_release_by_discogs_id(parent_id)?.is_none() {
            bail!(
                "boxset parent {parent_id} is not in the database — process the boxset first: scrapper release {parent_id} --save"
            );
        }
    }

    // --vinyl sets (or clears) the hand-set pressing text, the same edit as the detail editor.
    if let Some(text) = args.vinyl.as_deref() {
        let Some(rec) = db.get_release_by_discogs_id(&discogs_id)? else {
            bail!("release {discogs_id} is not in the database — process it first: scrapper release {discogs_id} --save");
        };
        let rec = set_release_value(cfg, &db, &rec, ReleaseField::Vinyl, text)?;
        let colours = crate::formats::vinyl_colours(&rec.raw_data);
        match (text.trim().is_empty(), colours.is_empty()) {
            (true, _) => crate::say!("Cleared the vinyl override for {} [{discogs_id}].", rec.title),
            (false, true) => crate::say!("Saved; {} [{discogs_id}] now reads as black vinyl.", rec.title),
            (false, false) => crate::say!("Saved; {} [{discogs_id}] → {}", rec.title, colours.join(", ")),
        }
        if crate::formats::details_from_raw(&rec.raw_data).is_none() {
            crate::say!("Note: no Discogs formats are stored yet, so the override shows once `scrapper backfill-formats` has run.");
        }
        let n = crate::output::collection::regenerate(cfg, &db)?;
        crate::say!("Refreshed collection.json ({n} entries)");
        return Ok(());
    }

    // --field refreshes one field in place. It reuses the TUI's per-field refresh rather than
    // process_release, so raw_data is edited rather than rebuilt and the interactive-only
    // enrichment on the record (notably the Perplexity description) survives.
    if let Some(field) = args.field {
        let field = release_field(field);
        let Some(rec) = db.get_release_by_discogs_id(&discogs_id)? else {
            bail!("release {discogs_id} is not in the database — process it first: scrapper release {discogs_id} --save");
        };
        crate::say!("Refreshing {} for release {discogs_id}...", field.label());
        let picker = if args.interactive { MatchPicker::interactive() } else { MatchPicker::First };
        let (rec, _) = refresh_release_field(cfg, &services, &db, &client, &rec, field, &picker).await?;

        print_summary(&rec, EnrichFlags::default());
        if matches!(args.output, OutputFormat::Json) {
            crate::say!("{}", to_pretty_sorted(&release_to_value(&rec, &db)));
        }
        let folder = release_folder_name(&rec.title, &discogs_id);
        crate::say!("\nSaved to DB and wrote {}/{folder}/", cfg.releases_dir().display());
        let n = crate::output::collection::regenerate(cfg, &db)?;
        crate::say!("Refreshed collection.json ({n} entries)");
        return Ok(());
    }

    // A forced refresh exists to replace stale stored data, so it implies --save — every run
    // fetches the sources fresh anyway, making a non-persisting force-refresh meaningless.
    let save = args.save || args.force_refresh;
    if args.force_refresh && !args.save {
        crate::say!("--force-refresh implies --save: refreshed data will be persisted.");
    }

    let picker = if args.interactive { MatchPicker::interactive() } else { MatchPicker::First };
    crate::say!("Fetching & enriching Discogs release {discogs_id}...");
    // Look up the collection date so a freshly-added release sorts correctly.
    let date_added = if cfg.discogs.username.is_empty() {
        None
    } else {
        services.discogs.collection_date_added(&cfg.discogs.username, &discogs_id).await
    };
    // In --boxset runs existing artwork is kept; an explicit --prefer re-downloads anyway.
    let keep_artwork = args.boxset.is_some() && args.prefer.is_none();
    let (rec, flags) = process_release(
        cfg, &services, &db, &client, &discogs_id, save, prefer_key(args.prefer), &picker, date_added.as_deref(),
        args.boxset.as_deref(), keep_artwork,
    )
    .await?;

    if let Some(parent_id) = args.boxset.as_deref() {
        crate::say!("Linked as boxset member of release {parent_id}.");
    }

    print_summary(&rec, flags);
    if matches!(args.output, OutputFormat::Json) {
        crate::say!("{}", to_pretty_sorted(&release_to_value(&rec, &db)));
    }
    if save {
        let folder = release_folder_name(&rec.title, &discogs_id);
        crate::say!("\nSaved to DB and wrote {}/{folder}/", cfg.releases_dir().display());
        let n = crate::output::collection::regenerate(cfg, &db)?;
        crate::say!("Refreshed collection.json ({n} entries)");
    } else {
        crate::say!("\n(dry view — pass --save to write to the database, JSON and artwork)");
    }
    Ok(())
}

/// Interactive boxset discovery (`scrapper release --boxset <BOX_ID>` with no release ID): the
/// CLI front for [`discover_boxset`] — prompts via dialoguer and prints to stdout.
async fn run_boxset_discovery(
    cfg: &Config,
    services: &Services,
    db: &Db,
    client: &reqwest::Client,
    args: &ReleaseArgs,
    box_id: &str,
) -> Result<()> {
    use std::io::IsTerminal;
    if !super::out::captured() && !std::io::stdin().is_terminal() {
        bail!("boxset discovery is interactive — run it from a terminal");
    }
    let log = |s: String| crate::say!("{s}");
    let progress = |d: usize, t: usize| super::out::progress(d, t);
    let sink = ProgressSink { log: &log, progress: &progress };
    let opts = BoxsetDiscoveryOptions {
        save: args.save || args.force_refresh,
        prefer: prefer_key(args.prefer),
        force_refresh: args.force_refresh,
    };
    discover_boxset(cfg, services, db, client, box_id, opts, &MatchPicker::interactive(), &sink).await.map(|_| ())
}

/// Boxset discovery, independent of the front end: process the box itself (when it is unknown,
/// has no usable tracklist, or `force_refresh` is set), then walk its tracklist section headers,
/// search Discogs masters for each album, let the user match or skip via `picker`, and process
/// every match as a linked member. Lines and per-album progress go to `sink`; when `opts.save`
/// is set, collection.json is regenerated once at the end.
#[allow(clippy::too_many_arguments)]
pub async fn discover_boxset(
    cfg: &Config,
    services: &Services,
    db: &Db,
    client: &reqwest::Client,
    box_id: &str,
    opts: BoxsetDiscoveryOptions,
    picker: &MatchPicker,
    sink: &ProgressSink<'_>,
) -> Result<BoxsetDiscoveryOutcome> {
    // In boxset runs existing artwork is kept; an explicit --prefer re-downloads anyway.
    let keep_artwork = opts.prefer.is_none();

    // The box is usually already in the collection — go straight to member discovery with the
    // stored record. Only (re)process the box when it's unknown, has no usable tracklist, or a
    // refetch was explicitly requested.
    let stored_box = db.get_release_by_discogs_id(box_id)?;
    let (box_rec, refreshed) = match stored_box {
        Some(rec) if !opts.force_refresh && !boxset_section_headers(&rec.tracklist).is_empty() => {
            sink.log(format!(
                "Boxset already in the database: {} ({}) — searching for its albums. (--force-refresh refetches the box itself.)",
                rec.title,
                rec.year.unwrap_or(0)
            ));
            (rec, false)
        }
        _ => {
            sink.log(format!("Fetching & enriching boxset {box_id}..."));
            let date_added = if cfg.discogs.username.is_empty() {
                None
            } else {
                services.discogs.collection_date_added(&cfg.discogs.username, box_id).await
            };
            let (rec, flags) = process_release(
                cfg, services, db, client, box_id, opts.save, opts.prefer, picker, date_added.as_deref(), None, keep_artwork,
            )
            .await?;
            for line in summary_lines(&rec, flags) {
                sink.log(line);
            }
            (rec, true)
        }
    };

    let titles = boxset_section_headers(&box_rec.tracklist);
    if titles.is_empty() {
        bail!(
            "no album section headers found in the boxset tracklist — link members individually: scrapper release <ALBUM_ID> --save --boxset {box_id}"
        );
    }
    let first_artist = box_rec.artists.as_array().and_then(|a| a.first());
    let artist = first_artist.and_then(|a| a.get("name")).and_then(|n| n.as_str()).unwrap_or("").to_string();
    let total = titles.len();
    sink.log(format!("\nFound {total} albums in the box:"));
    for t in &titles {
        sink.log(format!("  · {t}"));
    }
    sink.progress(0, total);

    let artist_id = first_artist.and_then(|a| a.get("discogs_id")).and_then(|d| d.as_str());
    let ctx = BoxsetContext { cfg, services, db, client, box_id, opts, picker, sink, artist: &artist };
    let mut linked = 0usize;
    let result = link_boxset_members(&ctx, artist_id, &titles, &mut linked).await;

    // Each successful member has already been saved. Publish those links even if a
    // later request failed, then propagate the failure to the Jobs page.
    let regenerated = if opts.save && (result.is_ok() || refreshed || linked > 0) {
        let n = crate::output::collection::regenerate(cfg, db)?;
        sink.log(format!("\nLinked {linked}/{total} albums to boxset {box_id}. Refreshed collection.json ({n} entries)."));
        Some(n)
    } else {
        if !opts.save {
            sink.log(format!("\nMatched {linked}/{total} albums (dry view — pass --save to write to the database, JSON and artwork)."));
        }
        None
    };
    result.with_context(|| format!("Boxset {box_id} discovery failed after {linked}/{total} matches"))?;
    Ok(BoxsetDiscoveryOutcome { linked, total, regenerated })
}

/// Everything one album of a boxset discovery run needs (shared across titles).
struct BoxsetContext<'a> {
    cfg: &'a Config,
    services: &'a Services,
    db: &'a Db,
    client: &'a reqwest::Client,
    box_id: &'a str,
    opts: BoxsetDiscoveryOptions,
    picker: &'a MatchPicker,
    sink: &'a ProgressSink<'a>,
    artist: &'a str,
}

async fn link_boxset_members(
    ctx: &BoxsetContext<'_>,
    artist_id: Option<&str>,
    titles: &[String],
    linked: &mut usize,
) -> Result<()> {
    let artist = ctx.artist;
    let mut masters = Vec::new();
    if let Some(id) = artist_id {
        // A large catalogue can span dozens of pages. Keep all candidates on the
        // final page, including different masters with the same title.
        let complete = |rows: &[Value]| {
            titles.iter().all(|title| rows.iter().any(|row| {
                row.get("title").and_then(Value::as_str).is_some_and(|t| t.eq_ignore_ascii_case(title))
            }))
        };
        match ctx.services.discogs.artist_masters_until(id, complete).await {
            Ok(rows) => {
                ctx.sink.log(format!("Loaded {} Discogs masters for {artist}.", rows.len()));
                masters = rows;
            }
            Err(e @ (ServiceError::Auth(_) | ServiceError::RateLimited)) => {
                return Err(e).with_context(|| format!("Could not list Discogs masters for {artist}"));
            }
            Err(e) => ctx.sink.log(format!("Could not list Discogs masters for {artist} ({e}) — falling back to search.")),
        }
    }

    let mut failed = 0;
    for (i, title) in titles.iter().enumerate() {
        match link_boxset_album(ctx, &masters, title).await {
            Ok(true) => *linked += 1,
            Ok(false) => {}
            Err(e) => {
                ctx.sink.log(format!("  {title} failed — {e:#}"));
                if matches!(e.downcast_ref::<ServiceError>(), Some(ServiceError::Auth(_) | ServiceError::RateLimited)) {
                    return Err(e).with_context(|| format!("Discogs request failed for {title}"));
                }
                failed += 1;
            }
        }
        ctx.sink.progress(i + 1, titles.len());
    }
    if failed > 0 {
        bail!("Could not process {failed} album(s). See the job log for details.");
    }
    Ok(())
}

/// Match one section-header title against Discogs masters, let the user pick, and process the
/// chosen master's main release as a member of the box. `Ok(true)` when a member was linked;
/// `Ok(false)` when the title was skipped (every skip reason is logged).
async fn link_boxset_album(ctx: &BoxsetContext<'_>, artist_masters: &[Value], title: &str) -> Result<bool> {
    let BoxsetContext { cfg, services, db, client, box_id, opts, picker, sink, artist } = *ctx;
    let normalize = |s: &str| s.to_lowercase().trim().trim_end_matches(['.', ':', '-', ' ']).to_string();
    // Trailing punctuation in section headers ("Real To Real Cacophony.") hurts matching.
    let query = title.trim_end_matches(['.', ':', '-', ' ']);
    let mut candidates: Vec<Value> = Vec::new();
    if !artist_masters.is_empty() {
        let target = normalize(query);
        let mut scored: Vec<(f64, &Value)> = artist_masters
            .iter()
            .filter_map(|m| {
                let t = m.get("title").and_then(|v| v.as_str())?;
                let score = crate::ops::dice_similarity(&normalize(t), &target);
                (score >= 0.4).then_some((score, m))
            })
            .collect();
        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        candidates = scored.into_iter().take(10).map(|(_, m)| m.clone()).collect();
    }
    if candidates.is_empty() {
        let v = services.discogs.search_masters(artist, query, 10).await.context("Discogs search failed")?;
        candidates = v.get("results").and_then(|r| r.as_array()).context("Discogs search returned no results field")?.clone();
    }
    if candidates.is_empty() {
        sink.log(format!("  {title}: no Discogs masters found — skipping"));
        return Ok(false);
    }
    let rows: Vec<Vec<String>> = candidates
        .iter()
        .map(|r| {
            vec![
                r.get("title").and_then(|v| v.as_str()).unwrap_or("?").to_string(),
                r.get("year").and_then(|v| v.as_str().map(String::from).or_else(|| v.as_i64().map(|y| y.to_string()))).unwrap_or_default(),
                r.get("id").and_then(Value::as_u64).map(|id| id.to_string()).unwrap_or_default(),
                r.get("format")
                    .map(|v| match v {
                        Value::Array(f) => f.iter().filter_map(|x| x.as_str()).take(3).collect::<Vec<_>>().join(", "),
                        Value::String(s) => s.clone(),
                        _ => String::new(),
                    })
                    .unwrap_or_default(),
            ]
        })
        .collect();
    let Some(idx) = picker.pick(&format!("Discogs master · {artist} — {title}"), &["Title", "Year", "Master ID", "Format"], &rows).await else {
        sink.log(format!("  {title}: skipped"));
        return Ok(false);
    };
    let candidate = candidates.get(idx).context("Invalid Discogs master selection")?;
    // Artist listings usually include the release ID. Search results need a master lookup.
    let release_id = |m: &Value| m.get("main_release").and_then(Value::as_u64).filter(|&id| id > 0);
    let main_release = match release_id(candidate) {
        Some(id) => id,
        None => {
            let master_id = candidate.get("id").and_then(Value::as_u64).context("Missing Discogs master ID")?;
            let master = services.discogs.master(&master_id.to_string()).await
                .with_context(|| format!("Fetching Discogs master {master_id}"))?;
            release_id(&master).with_context(|| format!("Discogs master {master_id} has no main release"))?
        }
    }.to_string();
    if db.get_release_by_discogs_id(&main_release)?.is_some() {
        sink.log(format!("  {title}: release {main_release} already in the database — refreshing and linking"));
    }
    sink.log(format!("\nProcessing {title} (release {main_release})..."));
    let keep_artwork = opts.prefer.is_none();
    let (rec, flags) = process_release(cfg, services, db, client, &main_release, opts.save, opts.prefer, picker, None, Some(box_id), keep_artwork).await?;
    for line in summary_lines(&rec, flags) {
        sink.log(line);
    }
    Ok(true)
}

/// The post-processing summary block, one entry per line. The leading blank keeps the CLI's
/// spacing unchanged; the TUI log sink drops blank lines.
fn summary_lines(rec: &ReleaseRecord, flags: EnrichFlags) -> Vec<String> {
    let mark = |b: bool| if b { "✓" } else { "–" };
    vec![
        String::new(),
        format!("  {}  ({})", rec.title, rec.year.unwrap_or(0)),
        format!("  discogs_id: {}", rec.discogs_id.as_deref().unwrap_or("?")),
        format!("  tracks: {}", rec.tracklist.as_array().map(|a| a.len()).unwrap_or(0)),
        format!(
            "  enrichment: apple {} | spotify {} | lastfm {} | wikipedia {} | perplexity {}",
            mark(flags.apple), mark(flags.spotify), mark(flags.lastfm), mark(flags.wikipedia), mark(flags.perplexity)
        ),
    ]
}

fn print_summary(rec: &ReleaseRecord, flags: EnrichFlags) {
    for line in summary_lines(rec, flags) {
        crate::say!("{line}");
    }
}

/// CLI fallback picker: render a simple table and read a choice (Esc / blank skips).
fn cli_pick(prompt: &str, header: &[&str], rows: &[Vec<String>]) -> Option<usize> {
    use dialoguer::{theme::ColorfulTheme, Select};
    let widths: Vec<usize> = (0..header.len())
        .map(|c| rows.iter().map(|r| r.get(c).map(|s| s.chars().count()).unwrap_or(0)).chain(std::iter::once(header[c].len())).max().unwrap_or(0).min(40))
        .collect();
    let fmt = |cells: &[String]| -> String {
        cells.iter().enumerate().map(|(c, s)| {
            let s: String = s.chars().take(40).collect();
            format!("{:<width$}", s, width = widths.get(c).copied().unwrap_or(0))
        }).collect::<Vec<_>>().join("  ")
    };
    let mut items: Vec<String> = rows.iter().map(|r| fmt(r)).collect();
    items.push("Skip this service".into());
    tokio::task::block_in_place(|| {
        let choice = Select::with_theme(&ColorfulTheme::default())
            .with_prompt(prompt)
            .items(&items)
            .default(0)
            .interact_opt()
            .ok()
            .flatten();
        match choice {
            Some(i) if i < rows.len() => Some(i),
            _ => None,
        }
    })
}

/// Derive an Apple "type" from a title suffix (Apple appends " - Single" / " - EP").
fn apple_type(title: &str) -> &'static str {
    let t = title.to_lowercase();
    if t.ends_with("- single") {
        "single"
    } else if t.ends_with("- ep") {
        "ep"
    } else {
        "album"
    }
}

fn year_of(date: &str) -> String {
    date.chars().take(4).collect()
}

/// Apple Music: search by artist+album; pick the match (interactive) or take the first.
async fn enrich_apple(services: &Services, artist: &str, album: &str, picker: &MatchPicker) -> Option<Value> {
    if !services.apple_music.is_configured() {
        return None;
    }
    let resp = services.apple_music.search_release(artist, album).await.ok()?;
    let data = resp.get("results")?.get("albums")?.get("data")?.as_array()?;
    if data.is_empty() {
        return None;
    }
    let idx = if picker.is_interactive() {
        let rows: Vec<Vec<String>> = data
            .iter()
            .map(|i| {
                let a = i.get("attributes");
                let name = a.and_then(|a| a.get("name")).and_then(|v| v.as_str()).unwrap_or("?");
                vec![
                    name.to_string(),
                    a.and_then(|a| a.get("artistName")).and_then(|v| v.as_str()).unwrap_or("?").to_string(),
                    year_of(a.and_then(|a| a.get("releaseDate")).and_then(|v| v.as_str()).unwrap_or("")),
                    apple_type(name).to_string(),
                ]
            })
            .collect();
        picker.pick(&format!("Apple Music · {artist} — {album}"), &["Title", "Artist", "Year", "Type"], &rows).await?
    } else {
        0
    };
    let item = data.get(idx)?;
    Some(map_apple_album(item))
}

/// Map an Apple Music album resource (search hit or `get_album` item — same shape) into the
/// stored `raw_data.apple_music` dict.
fn map_apple_album(item: &Value) -> Value {
    let attrs = item.get("attributes").cloned().unwrap_or(json!({}));
    json!({
        "id": item.get("id").cloned().unwrap_or(Value::Null),
        "name": attrs.get("name").cloned().unwrap_or(Value::Null),
        "url": attrs.get("url").cloned().unwrap_or(Value::Null),
        "artwork_url": attrs.get("artwork").and_then(|a| a.get("url")).cloned().unwrap_or(Value::Null),
        "preview_url": Value::Null,
        "copyright": attrs.get("copyright").cloned().unwrap_or(Value::Null),
        "editorial_notes": attrs.get("editorialNotes").and_then(|e| e.get("standard")).cloned().unwrap_or(Value::Null),
        "is_complete": attrs.get("isComplete").cloned().unwrap_or(json!(false)),
        "content_rating": attrs.get("contentRating").cloned().unwrap_or(Value::Null),
        "raw_attributes": attrs,
    })
}

/// Spotify: search by artist+album; pick the match (interactive) or take the first.
async fn enrich_spotify(services: &Services, artist: &str, album: &str, picker: &MatchPicker) -> Option<Value> {
    if !services.spotify.is_configured() {
        return None;
    }
    let resp = services.spotify.search_release(artist, album).await.ok()?;
    let items = resp.get("albums")?.get("items")?.as_array()?;
    if items.is_empty() {
        return None;
    }
    let idx = if picker.is_interactive() {
        let rows: Vec<Vec<String>> = items
            .iter()
            .map(|i| {
                let artists = i
                    .get("artists")
                    .and_then(|a| a.as_array())
                    .map(|a| a.iter().filter_map(|x| x.get("name").and_then(|n| n.as_str())).collect::<Vec<_>>().join(", "))
                    .unwrap_or_default();
                vec![
                    i.get("name").and_then(|v| v.as_str()).unwrap_or("?").to_string(),
                    artists,
                    year_of(i.get("release_date").and_then(|v| v.as_str()).unwrap_or("")),
                    i.get("album_type").and_then(|v| v.as_str()).unwrap_or("—").to_string(),
                ]
            })
            .collect();
        picker.pick(&format!("Spotify · {artist} — {album}"), &["Title", "Artist", "Year", "Type"], &rows).await?
    } else {
        0
    };
    let item = items.get(idx)?;
    Some(map_spotify_album(item))
}

/// Map a Spotify album object (search hit or full `get_album` response — same shape, the full
/// object additionally carries `popularity`) into the stored `raw_data.spotify` dict.
fn map_spotify_album(item: &Value) -> Value {
    json!({
        "id": item.get("id").cloned().unwrap_or(Value::Null),
        "name": item.get("name").cloned().unwrap_or(Value::Null),
        "url": item.get("external_urls").and_then(|e| e.get("spotify")).cloned().unwrap_or(Value::Null),
        "images": item.get("images").cloned().unwrap_or(json!([])),
        "album_type": item.get("album_type").cloned().unwrap_or(Value::Null),
        "total_tracks": item.get("total_tracks").cloned().unwrap_or(Value::Null),
        "release_date": item.get("release_date").cloned().unwrap_or(Value::Null),
        "release_date_precision": item.get("release_date_precision").cloned().unwrap_or(Value::Null),
        "popularity": item.get("popularity").cloned().unwrap_or(Value::Null),
    })
}

/// Last.fm: album.getInfo, build the public service dict.
async fn enrich_lastfm(services: &Services, artist: &str, album: &str) -> Option<Value> {
    if !services.lastfm.is_configured() {
        return None;
    }
    let resp = services.lastfm.get_album_info(artist, album).await.ok()?;
    map_lastfm_album(&resp)
}

/// Map a Last.fm `album.getInfo` response into the stored `raw_data.lastfm` dict.
fn map_lastfm_album(resp: &Value) -> Option<Value> {
    let a = resp.get("album")?;
    let tags: Vec<Value> = a
        .get("tags")
        .and_then(|t| t.get("tag"))
        .and_then(|t| t.as_array())
        .map(|arr| arr.iter().filter_map(|t| t.get("name").cloned()).collect())
        .unwrap_or_default();
    let images: Vec<Value> = a
        .get("image")
        .and_then(|i| i.as_array())
        .map(|arr| {
            arr.iter()
                .map(|img| json!({
                    "size": img.get("size").cloned().unwrap_or(Value::Null),
                    "url": img.get("#text").cloned().unwrap_or(Value::Null),
                }))
                .collect()
        })
        .unwrap_or_default();
    Some(json!({
        "mbid": a.get("mbid").cloned().unwrap_or(Value::Null),
        "url": a.get("url").cloned().unwrap_or(Value::Null),
        "listeners": a.get("listeners").cloned().unwrap_or(Value::Null),
        "playcount": a.get("playcount").cloned().unwrap_or(Value::Null),
        "tags": tags,
        "wiki_summary": a.get("wiki").and_then(|w| w.get("summary")).cloned().unwrap_or(Value::Null),
        "wiki_content": a.get("wiki").and_then(|w| w.get("content")).cloned().unwrap_or(Value::Null),
        "images": images,
    }))
}

/// Map a Discogs release's `tracklist` into the stored
/// `[{position,title,duration,artists}]` shape.
///
/// Two Discogs row types are not plain tracks and keep their kind in `type`:
///
/// - `heading` — a side, disc or box set album title ("Bonus Tracks", "Low").
/// - `index` — a suite whose movements Discogs nests in `sub_tracks` ("2112" with
///   "A-I Overture" … "A-VII Grand Finale"). The suite row is kept for display, then each
///   movement follows it as an ordinary track carrying `parent` (the suite's title), so the
///   movements can be shown and scrobbled one by one. A movement without its own credits
///   inherits the suite's.
///
/// Plain tracks carry no `type`, so existing releases keep their exact shape.
pub(crate) fn tracklist_from_discogs(discogs: &Value) -> Vec<Value> {
    let row = |t: &Value, artists: Vec<Value>| {
        let mut r = json!({
            "position": t.get("position").cloned().unwrap_or_else(|| json!("")),
            "title": t.get("title").cloned().unwrap_or_else(|| json!("")),
            "duration": t.get("duration").cloned().unwrap_or_else(|| json!("")),
            "artists": artists,
        });
        // Per-track players and producers; only on rows Discogs credits.
        let extra = crate::credits::track_credits(t);
        if !extra.is_empty() {
            r["extraartists"] = json!(extra);
        }
        r
    };
    let mut out = Vec::new();
    for t in discogs.get("tracklist").and_then(|a| a.as_array()).into_iter().flatten() {
        let kind = t.get("type_").and_then(|k| k.as_str()).unwrap_or("track");
        let artists = track_artists(t);
        let mut r = row(t, artists.clone());
        if matches!(kind, "heading" | "index") {
            r["type"] = json!(kind);
        }
        out.push(r);
        if kind != "index" {
            continue;
        }
        let parent = t.get("title").cloned().unwrap_or_else(|| json!(""));
        for sub in t.get("sub_tracks").and_then(|s| s.as_array()).into_iter().flatten() {
            let own = track_artists(sub);
            let mut r = row(sub, if own.is_empty() { artists.clone() } else { own });
            r["parent"] = parent.clone();
            out.push(r);
        }
    }
    out
}

/// Per-track artist credits from one Discogs tracklist row.
///
/// Compilations credit each track separately while the release artist stays "Various";
/// without these the track can only be scrobbled as "Various", which Last.fm filters out.
///
/// These credits stay *on the track row only*. They are never merged into
/// `ReleaseRecord::artists`, so they are not seeded into the artists table by
/// [`Db::seed_release_artists`] and never reach `collection.json` — no artist pages, no
/// collection stats. Enrichment fields are omitted for the same reason: this is display
/// and scrobble metadata, not a collection artist.
fn track_artists(t: &Value) -> Vec<Value> {
    t.get("artists")
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let name = clean_artist_name(a.get("name").and_then(|n| n.as_str()).unwrap_or(""));
                    if name.is_empty() {
                        return None;
                    }
                    Some(json!({
                        "name": name,
                        "role": a.get("role").cloned().unwrap_or_else(|| json!("")),
                        "discogs_id": a.get("id").map(|i| json!(i.to_string())).unwrap_or(Value::Null),
                    }))
                })
                .collect()
        })
        .unwrap_or_default()
}

// ── Per-field editing (TUI database editor) ──────────────────────────────────

/// A single editable/refreshable field of a [`ReleaseRecord`], used by the TUI detail editor.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReleaseField {
    Title,
    Year,
    Released,
    Country,
    /// The release's artist credits (name / discogs id / role rows).
    Artists,
    /// Re-fetch the Discogs release (refreshes tracklist, videos and artwork sources).
    Discogs,
    Apple,
    Spotify,
    Lastfm,
    Labels,
    Formats,
    /// Hand-set pressing text for coloured vinyl Discogs doesn't describe
    /// (`raw_data.overrides.vinyl`, see `crate::formats::vinyl_override`).
    Vinyl,
    Genres,
    Styles,
    Tracks,
    Videos,
    Description,
    /// Apple Music editorial notes (`raw_data.apple_music.editorial_notes`).
    AppleNotes,
    /// Last.fm wiki summary (`raw_data.lastfm.wiki_summary`).
    WikiSummary,
    /// Last.fm wiki content (`raw_data.lastfm.wiki_content`).
    WikiContent,
    /// Last.fm tags (`raw_data.lastfm.tags`).
    LastfmTags,
    /// Spotify popularity (`raw_data.spotify.popularity`).
    SpotifyPop,
    DateAdded,
    /// The source image list (`images[]` in the public JSON).
    Images,
}

impl ReleaseField {
    /// Every field in detail-view display order.
    pub fn all() -> &'static [ReleaseField] {
        use ReleaseField::*;
        &[
            Title, Year, Released, Country, Artists, Discogs, Apple, Spotify, Lastfm, Labels, Formats, Vinyl, Genres, Styles,
            Tracks, Videos, Description, AppleNotes, WikiSummary, WikiContent, LastfmTags, SpotifyPop,
            DateAdded, Images,
        ]
    }

    /// Stable identifier for APIs (the web UI's editor), e.g. `wiki_summary`.
    pub fn key(self) -> &'static str {
        match self {
            ReleaseField::Title => "title",
            ReleaseField::Year => "year",
            ReleaseField::Released => "released",
            ReleaseField::Country => "country",
            ReleaseField::Artists => "artists",
            ReleaseField::Discogs => "discogs",
            ReleaseField::Apple => "apple",
            ReleaseField::Spotify => "spotify",
            ReleaseField::Lastfm => "lastfm",
            ReleaseField::Labels => "labels",
            ReleaseField::Formats => "formats",
            ReleaseField::Vinyl => "vinyl",
            ReleaseField::Genres => "genres",
            ReleaseField::Styles => "styles",
            ReleaseField::Tracks => "tracks",
            ReleaseField::Videos => "videos",
            ReleaseField::Description => "description",
            ReleaseField::AppleNotes => "apple_notes",
            ReleaseField::WikiSummary => "wiki_summary",
            ReleaseField::WikiContent => "wiki_content",
            ReleaseField::LastfmTags => "lastfm_tags",
            ReleaseField::SpotifyPop => "spotify_popularity",
            ReleaseField::DateAdded => "date_added",
            ReleaseField::Images => "images",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::all().iter().copied().find(|f| f.key() == key)
    }

    /// Long free text, edited in a multi-line box.
    pub fn multiline(self) -> bool {
        matches!(self, ReleaseField::Description | ReleaseField::AppleNotes | ReleaseField::WikiSummary | ReleaseField::WikiContent)
    }

    /// Human label used in row headers and log lines.
    pub fn label(self) -> &'static str {
        match self {
            ReleaseField::Title => "Title",
            ReleaseField::Year => "Year",
            ReleaseField::Released => "Released",
            ReleaseField::Country => "Country",
            ReleaseField::Artists => "Artists",
            ReleaseField::Discogs => "Discogs",
            ReleaseField::Apple => "Apple Music",
            ReleaseField::Spotify => "Spotify",
            ReleaseField::Lastfm => "Last.fm",
            ReleaseField::Labels => "Labels",
            ReleaseField::Formats => "Formats",
            ReleaseField::Vinyl => "Vinyl colour",
            ReleaseField::Genres => "Genres",
            ReleaseField::Styles => "Styles",
            ReleaseField::Tracks => "Tracks",
            ReleaseField::Videos => "Videos",
            ReleaseField::Description => "Description",
            ReleaseField::AppleNotes => "Apple notes",
            ReleaseField::WikiSummary => "Wiki summary",
            ReleaseField::WikiContent => "Wiki content",
            ReleaseField::LastfmTags => "Lastfm tags",
            ReleaseField::SpotifyPop => "Spotify pop.",
            ReleaseField::DateAdded => "Added",
            ReleaseField::Images => "Images",
        }
    }

    /// How the field is edited/validated.
    pub fn kind(self) -> crate::ops::FieldKind {
        use crate::ops::FieldKind::*;
        match self {
            ReleaseField::Title | ReleaseField::Country | ReleaseField::Description | ReleaseField::Vinyl => Text,
            ReleaseField::AppleNotes | ReleaseField::WikiSummary | ReleaseField::WikiContent => Text,
            ReleaseField::Apple | ReleaseField::Spotify | ReleaseField::Lastfm => Service,
            ReleaseField::Year | ReleaseField::SpotifyPop => Int,
            ReleaseField::Released | ReleaseField::DateAdded => DateYmd,
            ReleaseField::Labels | ReleaseField::Formats | ReleaseField::Genres | ReleaseField::Styles | ReleaseField::LastfmTags => CsvList,
            ReleaseField::Artists | ReleaseField::Tracks | ReleaseField::Videos | ReleaseField::Images => Structured,
            ReleaseField::Discogs => RefreshOnly,
        }
    }

    /// True when `refresh_release_field` can re-fetch this field from its source.
    pub fn refreshable(self) -> bool {
        matches!(
            self,
            ReleaseField::Discogs
                | ReleaseField::Apple
                | ReleaseField::Spotify
                | ReleaseField::Lastfm
                | ReleaseField::Tracks
                | ReleaseField::Videos
                | ReleaseField::Description
                | ReleaseField::Images
        )
    }

    /// True when the field can be edited by hand.
    pub fn editable(self) -> bool {
        self.kind() != crate::ops::FieldKind::RefreshOnly
    }

    /// Current stored value as editable text (the edit overlay's initial buffer).
    pub fn get(self, rec: &ReleaseRecord) -> String {
        let opt = |o: &Option<String>| o.clone().unwrap_or_default();
        let csv = |v: &Value| v.as_array().map(|a| a.iter().filter_map(|s| s.as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        match self {
            ReleaseField::Title => rec.title.clone(),
            ReleaseField::Year => rec.year.map(|y| y.to_string()).unwrap_or_default(),
            ReleaseField::Released => opt(&rec.released),
            ReleaseField::Country => opt(&rec.country),
            ReleaseField::Artists => rec
                .artists
                .as_array()
                .map(|a| a.iter().filter_map(credit_label).collect::<Vec<_>>().join(", "))
                .unwrap_or_default(),
            ReleaseField::Discogs => opt(&rec.discogs_id),
            // Fall back to the bare ID when no URL is stored — both display and the service
            // editor accept either form, and a checked-but-blank row reads as missing data.
            ReleaseField::Apple => rec.apple_music_url.clone().or_else(|| rec.apple_music_id.clone()).unwrap_or_default(),
            ReleaseField::Spotify => rec.spotify_url.clone().or_else(|| rec.spotify_id.clone()).unwrap_or_default(),
            ReleaseField::Lastfm => opt(&rec.lastfm_url),
            ReleaseField::Labels => csv(&rec.labels),
            ReleaseField::Formats => csv(&rec.formats),
            ReleaseField::Vinyl => raw_service_str(rec, "overrides", "vinyl"),
            ReleaseField::Genres => csv(&rec.genres),
            ReleaseField::Styles => csv(&rec.styles),
            ReleaseField::Tracks => rec.tracklist.as_array().map(|a| a.len().to_string()).unwrap_or_default(),
            ReleaseField::Videos => rec.videos.as_array().map(|a| a.len().to_string()).unwrap_or_default(),
            ReleaseField::Images => rec.images.as_array().map(|a| a.len().to_string()).unwrap_or_default(),
            ReleaseField::Description => release_description(rec).unwrap_or_default(),
            ReleaseField::AppleNotes => raw_service_str(rec, "apple_music", "editorial_notes"),
            ReleaseField::WikiSummary => raw_service_str(rec, "lastfm", "wiki_summary"),
            ReleaseField::WikiContent => raw_service_str(rec, "lastfm", "wiki_content"),
            ReleaseField::LastfmTags => rec
                .raw_data
                .get("lastfm")
                .and_then(|l| l.get("tags"))
                .and_then(|t| t.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(", "))
                .unwrap_or_default(),
            ReleaseField::SpotifyPop => rec
                .raw_data
                .get("spotify")
                .and_then(|s| s.get("popularity"))
                .and_then(|v| v.as_i64())
                .map(|n| n.to_string())
                .unwrap_or_default(),
            ReleaseField::DateAdded => opt(&rec.date_added),
        }
    }

    /// Whether the field currently holds data (drives the ✓/· badge).
    pub fn present(self, rec: &ReleaseRecord) -> bool {
        let has_items = |v: &Value| v.as_array().map(|a| !a.is_empty()).unwrap_or(false);
        match self {
            ReleaseField::Title => !rec.title.is_empty(),
            ReleaseField::Year => rec.year.is_some(),
            ReleaseField::Apple => rec.apple_music_id.is_some() || rec.apple_music_url.is_some(),
            ReleaseField::Spotify => rec.spotify_id.is_some() || rec.spotify_url.is_some(),
            ReleaseField::Lastfm => rec.lastfm_mbid.is_some() || rec.lastfm_url.is_some(),
            // Counts render "0" — the badge must reflect the list, not the string.
            ReleaseField::Tracks => has_items(&rec.tracklist),
            ReleaseField::Videos => has_items(&rec.videos),
            ReleaseField::Images => has_items(&rec.images),
            ReleaseField::Description => release_description(rec).is_some(),
            _ => !self.get(rec).is_empty(),
        }
    }
}

/// A string value nested under `raw_data.<service>.<key>`.
fn raw_service_str(rec: &ReleaseRecord, service: &str, key: &str) -> String {
    rec.raw_data
        .get(service)
        .and_then(|s| s.get(key))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

/// The stored local-image paths for a release folder.
pub(crate) fn release_local_images(cfg: &Config, folder: &str) -> Value {
    let data_rel = format!("{}/{}", cfg.data.path, cfg.releases.path);
    json!({
        "hi-res": format!("{data_rel}/{folder}/{folder}-hi-res.jpg"),
        "medium": format!("{data_rel}/{folder}/{folder}-medium.jpg"),
        "small": format!("{data_rel}/{folder}/{folder}-small.jpg"),
    })
}

/// The stored Perplexity description (canonical top-level key, legacy `services` fallback).
fn release_description(rec: &ReleaseRecord) -> Option<String> {
    rec.raw_data
        .get("perplexity")
        .or_else(|| rec.raw_data.get("services").and_then(|s| s.get("perplexity")))
        .and_then(|p| p.get("description"))
        .and_then(|d| d.as_str())
        .filter(|s| !s.is_empty())
        .map(String::from)
}

/// A credit's display name, tagged when it is a band member rather than a headliner.
pub fn credit_label(entry: &Value) -> Option<String> {
    let name = entry.get("name").and_then(|n| n.as_str())?;
    Some(if crate::credits::is_member(entry) { format!("{name} (member)") } else { name.to_string() })
}

fn first_artist_name(rec: &ReleaseRecord) -> String {
    rec.artists
        .as_array()
        .and_then(|a| a.first())
        .and_then(|a| a.get("name"))
        .and_then(|n| n.as_str())
        .map(clean_artist_name)
        .unwrap_or_default()
}

fn string_list(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|arr| arr.iter().filter_map(|s| s.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// Rewrite the public `{folder}/{folder}.json` for an already-saved release record.
pub(crate) fn write_release_json(cfg: &Config, db: &Db, rec: &ReleaseRecord) -> Result<()> {
    let id = rec.discogs_id.clone().unwrap_or_else(|| rec.id.clone());
    let folder = release_folder_name(&rec.title, &id);
    let value = release_to_value(rec, db);
    let dir = cfg.releases_dir().join(&folder);
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join(format!("{folder}.json")), to_pretty_sorted(&value))?;
    Ok(())
}

/// Persist an edited release: save to the DB, reload, and rewrite the public `{folder}.json`.
fn write_release(cfg: &Config, db: &Db, rec: ReleaseRecord) -> Result<ReleaseRecord> {
    let id = rec.discogs_id.clone().unwrap_or_else(|| rec.id.clone());
    db.save_release(&rec).context("saving release to database")?;
    let rec = db.get_release_by_discogs_id(&id)?.unwrap_or(rec);
    write_release_json(cfg, db, &rec)?;
    Ok(rec)
}

/// Re-fetch a single source for an existing release and merge it into the record, leaving every
/// other field untouched. Returns the saved record and whether the source yielded data. Failed
/// lookups (or a skipped match) leave the existing value in place — use [`set_release_value`] to
/// clear a field.
#[allow(clippy::too_many_arguments)]
pub async fn refresh_release_field(
    cfg: &Config,
    services: &Services,
    db: &Db,
    client: &reqwest::Client,
    rec: &ReleaseRecord,
    field: ReleaseField,
    picker: &MatchPicker,
) -> Result<(ReleaseRecord, bool)> {
    let mut rec = rec.clone();
    let id = rec.discogs_id.clone().unwrap_or_else(|| rec.id.clone());
    let artist = first_artist_name(&rec);
    let title = rec.title.clone();
    let mut raw: Map<String, Value> = rec.raw_data.as_object().cloned().unwrap_or_default();
    let mut found = false;
    let mut download_image = false;

    match field {
        ReleaseField::Discogs | ReleaseField::Tracks | ReleaseField::Videos => {
            let discogs = services
                .discogs
                .get_release(&id)
                .await
                .with_context(|| format!("fetching Discogs release {id}"))?;
            rec.tracklist = Value::Array(tracklist_from_discogs(&discogs));
            rec.videos = json!(crate::services::discogs::DiscogsService::extract_video_uris(&discogs));
            let mut d = Map::new();
            d.insert("images".into(), discogs.get("images").cloned().unwrap_or(json!([])));
            d.insert("formats".into(), discogs.get("formats").cloned().unwrap_or(json!([])));
            d.insert("videos".into(), crate::services::discogs::DiscogsService::videos_of(&discogs));
            d.insert("credits".into(), json!(crate::credits::release_credits(&discogs)));
            d.extend(discogs_master_fields(services, &discogs, Some(&rec)).await);
            raw.insert("discogs".into(), Value::Object(d));
            download_image = true;
            found = true;
        }
        ReleaseField::Apple => {
            if let Some(a) = enrich_apple(services, &artist, &title, picker).await {
                rec.apple_music_id = a.get("id").and_then(|v| v.as_str()).map(String::from);
                rec.apple_music_url = a.get("url").and_then(|v| v.as_str()).map(String::from);
                rec.release_name_apple_music = a.get("name").and_then(|v| v.as_str()).map(String::from);
                raw.insert("apple_music".into(), a);
                download_image = true;
                found = true;
            }
        }
        ReleaseField::Spotify => {
            if let Some(s) = enrich_spotify(services, &artist, &title, picker).await {
                rec.spotify_id = s.get("id").and_then(|v| v.as_str()).map(String::from);
                rec.spotify_url = s.get("url").and_then(|v| v.as_str()).map(String::from);
                rec.release_name_spotify = s.get("name").and_then(|v| v.as_str()).map(String::from);
                raw.insert("spotify".into(), s);
                download_image = true;
                found = true;
            }
        }
        ReleaseField::Lastfm => {
            if let Some(l) = enrich_lastfm(services, &artist, &title).await {
                rec.lastfm_mbid = l.get("mbid").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from);
                rec.lastfm_url = l.get("url").and_then(|v| v.as_str()).map(String::from);
                raw.insert("lastfm".into(), l);
                found = true;
            }
        }
        ReleaseField::Description => {
            let genres = string_list(&rec.genres);
            let labels = string_list(&rec.labels);
            if let Some(desc) = enrich_perplexity(services, picker, &artist, &title, &genres, &labels, None).await {
                raw.insert("perplexity".into(), desc);
                found = true;
            }
        }
        ReleaseField::Images => {
            download_image = true;
            found = true;
        }
        // Hand-edited-only fields have no online source of their own (their parent service row
        // or the Discogs row re-fetches the lot).
        ReleaseField::Title
        | ReleaseField::Year
        | ReleaseField::Released
        | ReleaseField::Country
        | ReleaseField::Artists
        | ReleaseField::Labels
        | ReleaseField::Formats
        | ReleaseField::Vinyl
        | ReleaseField::Genres
        | ReleaseField::Styles
        | ReleaseField::AppleNotes
        | ReleaseField::WikiSummary
        | ReleaseField::WikiContent
        | ReleaseField::LastfmTags
        | ReleaseField::SpotifyPop
        | ReleaseField::DateAdded => {}
    }

    rec.raw_data = Value::Object(raw);
    rec.updated_at = Some(now_iso());

    if download_image {
        let folder = release_folder_name(&rec.title, &id);
        let target = cfg.image_sizes.hi_res.split('x').next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(2000);
        let _ = images::download_release_hires(client, &cfg.releases_dir(), &folder, &rec.raw_data, target, None).await;
    }
    let rec = write_release(cfg, db, rec)?;
    Ok((rec, found))
}

/// Manually set (or clear, when `text` is blank) one release field. Validates before saving —
/// a returned `Err` carries a user-readable message and leaves the record untouched.
/// No network access.
pub fn set_release_value(cfg: &Config, db: &Db, rec: &ReleaseRecord, field: ReleaseField, text: &str) -> Result<ReleaseRecord> {
    let mut edited = rec.clone();
    apply_release_value(&mut edited, field, text)?;
    commit_release_edit(cfg, db, rec, edited)
}

/// The record's public folder name (its slug), e.g. `fudge-38794683`.
pub fn release_folder(rec: &ReleaseRecord) -> String {
    release_folder_name(&rec.title, rec.discogs_id.as_deref().unwrap_or(&rec.id))
}

/// Persist an edited release: when the edit changed the slug (a new title), move the public
/// folder first (images carried, stale JSON dropped), then save to the DB and write the fresh
/// `{folder}.json`. `before` is the record as it was loaded.
pub fn commit_release_edit(cfg: &Config, db: &Db, before: &ReleaseRecord, mut after: ReleaseRecord) -> Result<ReleaseRecord> {
    let (old_folder, new_folder) = (release_folder(before), release_folder(&after));
    if old_folder != new_folder {
        if let Some(plan) = crate::ops::rename::plan(&cfg.releases_dir(), &old_folder, &new_folder) {
            crate::ops::rename::apply(&plan, crate::ops::rename::RELEASE_SUFFIXES)?;
            after.local_images = release_local_images(cfg, &new_folder);
        }
    }
    after.updated_at = Some(now_iso());
    write_release(cfg, db, after)
}

/// Set (or clear, when `text` is blank) one hand-editable field on `rec` in memory, validating
/// first; nothing is written. Structured fields go through [`apply_release_rows`], service
/// identities through [`fetch_release_service`], and Discogs is refresh-only.
pub fn apply_release_value(rec: &mut ReleaseRecord, field: ReleaseField, text: &str) -> Result<()> {
    let t = text.trim();
    let opt = (!t.is_empty()).then(|| t.to_string());
    match field {
        ReleaseField::Title => {
            let Some(title) = opt else { bail!("the title cannot be blank") };
            // collection.json prefers the Discogs-sourced name, so a manual title covers both.
            rec.title = title.clone();
            rec.release_name_discogs = Some(title);
        }
        ReleaseField::Year => rec.year = crate::ops::parse_year(t)?,
        ReleaseField::Released => rec.released = crate::ops::parse_date_ymd(t)?,
        ReleaseField::Country => rec.country = opt,
        ReleaseField::DateAdded => rec.date_added = crate::ops::parse_date_or_datetime(t)?,
        ReleaseField::Apple => rec.apple_music_url = opt,
        ReleaseField::Spotify => rec.spotify_url = opt,
        ReleaseField::Lastfm => rec.lastfm_url = opt,
        ReleaseField::Labels => rec.labels = crate::ops::csv_list(t),
        ReleaseField::Formats => rec.formats = crate::ops::csv_list(t),
        ReleaseField::Vinyl => {
            crate::ops::set_raw_service_key(&mut rec.raw_data, "overrides", "vinyl", opt.map(Value::String));
            if let Some(raw) = rec.raw_data.as_object_mut() {
                if raw.get("overrides").and_then(Value::as_object).is_some_and(|o| o.is_empty()) {
                    raw.remove("overrides");
                }
            }
        }
        ReleaseField::Genres => rec.genres = crate::ops::csv_list(t),
        ReleaseField::Styles => rec.styles = crate::ops::csv_list(t),
        ReleaseField::Description => {
            let mut raw: Map<String, Value> = rec.raw_data.as_object().cloned().unwrap_or_default();
            match opt {
                Some(text) => {
                    let mut p = raw.get("perplexity").and_then(|v| v.as_object().cloned()).unwrap_or_default();
                    p.insert("description".into(), json!(text));
                    if !p.contains_key("source") {
                        p.insert("source".into(), json!("manual"));
                    }
                    raw.insert("perplexity".into(), Value::Object(p));
                }
                None => {
                    raw.remove("perplexity");
                }
            }
            rec.raw_data = Value::Object(raw);
        }
        ReleaseField::AppleNotes => crate::ops::set_raw_service_key(&mut rec.raw_data, "apple_music", "editorial_notes", opt.map(Value::String)),
        ReleaseField::WikiSummary => crate::ops::set_raw_service_key(&mut rec.raw_data, "lastfm", "wiki_summary", opt.map(Value::String)),
        ReleaseField::WikiContent => crate::ops::set_raw_service_key(&mut rec.raw_data, "lastfm", "wiki_content", opt.map(Value::String)),
        ReleaseField::LastfmTags => {
            let tags = crate::ops::csv_list(t);
            crate::ops::set_raw_service_key(&mut rec.raw_data, "lastfm", "tags", Some(tags));
        }
        ReleaseField::SpotifyPop => {
            let pop = if t.is_empty() {
                None
            } else {
                match t.parse::<i64>() {
                    Ok(n) if (0..=100).contains(&n) => Some(json!(n)),
                    _ => bail!("Spotify popularity is a number from 0 to 100"),
                }
            };
            crate::ops::set_raw_service_key(&mut rec.raw_data, "spotify", "popularity", pop);
        }
        // Structured fields are edited in the list overlay; Discogs identity is refresh-only.
        ReleaseField::Artists | ReleaseField::Discogs | ReleaseField::Tracks | ReleaseField::Videos | ReleaseField::Images => {}
    }
    Ok(())
}

/// Column headers of a structured field's row editor (empty for other fields).
pub fn release_columns(field: ReleaseField) -> &'static [&'static str] {
    match field {
        ReleaseField::Artists => &["Name", "Discogs ID", "Role"],
        ReleaseField::Tracks => &["Position", "Title", "Duration"],
        ReleaseField::Videos => &["URL"],
        ReleaseField::Images => &["Type", "URL", "Width", "Height"],
        _ => &[],
    }
}

/// A structured field's current rows (see [`release_columns`]).
pub fn release_rows(rec: &ReleaseRecord, field: ReleaseField) -> Vec<Vec<String>> {
    match field {
        ReleaseField::Artists => artists_to_rows(&rec.artists),
        ReleaseField::Tracks => tracklist_to_rows(&rec.tracklist),
        ReleaseField::Videos => videos_to_rows(&rec.videos),
        ReleaseField::Images => images_to_rows(&rec.images),
        _ => Vec::new(),
    }
}

/// Replace a structured field from editor rows in memory, validating first; nothing is written.
pub fn apply_release_rows(rec: &mut ReleaseRecord, field: ReleaseField, rows: &[Vec<String>]) -> Result<()> {
    match field {
        ReleaseField::Artists => rec.artists = rows_to_release_artists(&rec.artists, rows)?,
        ReleaseField::Tracks => rec.tracklist = rows_to_tracklist(&rec.tracklist, rows),
        ReleaseField::Videos => rec.videos = rows_to_videos(rows)?,
        ReleaseField::Images => rec.images = rows_to_images(&rec.images, rows)?,
        other => bail!("{} isn't edited as rows", other.label()),
    }
    Ok(())
}

/// Rows for the structured tracklist editor: `[position, title, duration]` per track.
pub fn tracklist_to_rows(tracklist: &Value) -> Vec<Vec<String>> {
    let cell = |t: &Value, key: &str| t.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string();
    tracklist
        .as_array()
        .map(|arr| arr.iter().map(|t| vec![cell(t, "position"), cell(t, "title"), cell(t, "duration")]).collect())
        .unwrap_or_default()
}

/// Editor rows back to the stored `[{position,title,duration}]` shape; all-blank rows dropped.
///
/// The editor only exposes position/title/duration, so per-track `artists` (compilation
/// credits, see [`track_artists`]) and `extraartists` (players, producers) are carried over from `original` by re-matching each row
/// on position, then case-insensitive title. Without this, hand-editing a compilation's
/// tracklist would silently strip its credits and leave every track scrobbling as "Various".
pub fn rows_to_tracklist(original: &Value, rows: &[Vec<String>]) -> Value {
    let originals = original.as_array().map(Vec::as_slice).unwrap_or_default();
    let find = |position: &str, title: &str| -> Option<&Value> {
        let matches = |t: &&Value, key: &str, want: &str| {
            !want.is_empty()
                && t.get(key)
                    .and_then(|v| v.as_str())
                    .is_some_and(|v| v.trim().eq_ignore_ascii_case(want))
        };
        originals
            .iter()
            .find(|t| matches(t, "position", position))
            .or_else(|| originals.iter().find(|t| matches(t, "title", title)))
    };

    Value::Array(
        rows.iter()
            .filter(|r| r.iter().any(|c| !c.trim().is_empty()))
            .map(|r| {
                let cell = |i: usize| r.get(i).map(|s| s.trim()).unwrap_or("");
                let (position, title) = (cell(0), cell(1));
                let mut track = json!({ "position": position, "title": title, "duration": cell(2) });
                let original = find(position, title);
                let artists = original
                    .and_then(|t| t.get("artists"))
                    .filter(|a| a.as_array().is_some_and(|a| !a.is_empty()));
                if let Some(artists) = artists {
                    track["artists"] = artists.clone();
                }
                if let Some(extra) = original
                    .and_then(|t| t.get("extraartists"))
                    .filter(|a| a.as_array().is_some_and(|a| !a.is_empty()))
                {
                    track["extraartists"] = extra.clone();
                }
                // Heading/suite kinds and suite membership aren't editable columns either.
                for key in ["type", "parent"] {
                    if let Some(v) = original.and_then(|t| t.get(key)) {
                        track[key] = v.clone();
                    }
                }
                track
            })
            .collect(),
    )
}

/// Rows for the structured artist-credits editor: `[name, discogs_id, role]` per credit.
pub fn artists_to_rows(artists: &Value) -> Vec<Vec<String>> {
    let cell = |a: &Value, key: &str| {
        a.get(key)
            .map(|v| v.as_str().map(String::from).unwrap_or_else(|| if v.is_null() { String::new() } else { v.to_string() }))
            .unwrap_or_default()
    };
    artists
        .as_array()
        .map(|arr| arr.iter().map(|a| vec![cell(a, "name"), cell(a, "discogs_id"), cell(a, "role")]).collect())
        .unwrap_or_default()
}

/// Editor rows back to the stored artist-credit entries. Extra keys carried on an existing entry
/// (embedded biography / wikipedia_url from enrichment) are preserved by re-matching rows to the
/// original entries via discogs_id first, then case-insensitive name.
pub fn rows_to_release_artists(original: &Value, rows: &[Vec<String>]) -> Result<Value> {
    let originals: Vec<Value> = original.as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for r in rows {
        let cell = |i: usize| r.get(i).map(|s| s.trim()).unwrap_or("");
        let (name, discogs_id, role) = (cell(0), cell(1), cell(2));
        if name.is_empty() && discogs_id.is_empty() && role.is_empty() {
            continue;
        }
        if name.is_empty() {
            bail!("every artist credit needs a name");
        }
        let matched = originals
            .iter()
            .find(|o| !discogs_id.is_empty() && o.get("discogs_id").and_then(|d| d.as_str()) == Some(discogs_id))
            .or_else(|| {
                originals
                    .iter()
                    .find(|o| o.get("name").and_then(|n| n.as_str()).is_some_and(|n| n.eq_ignore_ascii_case(name)))
            });
        let mut entry = matched.and_then(|o| o.as_object().cloned()).unwrap_or_default();
        entry.insert("name".into(), json!(name));
        if discogs_id.is_empty() {
            entry.remove("discogs_id");
        } else {
            entry.insert("discogs_id".into(), json!(discogs_id));
        }
        entry.insert("role".into(), json!(role));
        out.push(Value::Object(entry));
    }
    if out.is_empty() {
        bail!("a release needs at least one artist credit");
    }
    Ok(Value::Array(out))
}

/// Save hand-edited artist credits from the structured editor.
pub fn set_release_artists(cfg: &Config, db: &Db, rec: &ReleaseRecord, rows: &[Vec<String>]) -> Result<ReleaseRecord> {
    let mut edited = rec.clone();
    apply_release_rows(&mut edited, ReleaseField::Artists, rows)?;
    commit_release_edit(cfg, db, rec, edited)
}

/// Rows for the structured videos editor: one URL column (the stored/published shape is a flat
/// string array — the frontend types `videos?: string[]`).
pub fn videos_to_rows(videos: &Value) -> Vec<Vec<String>> {
    videos
        .as_array()
        .map(|arr| arr.iter().filter_map(|v| v.as_str()).map(|u| vec![u.to_string()]).collect())
        .unwrap_or_default()
}

/// Editor rows back to the stored flat URL array; blank rows dropped, non-URLs rejected.
pub fn rows_to_videos(rows: &[Vec<String>]) -> Result<Value> {
    let mut out = Vec::new();
    for r in rows {
        let url = r.first().map(|s| s.trim()).unwrap_or("");
        if url.is_empty() {
            continue;
        }
        if !url.starts_with("http://") && !url.starts_with("https://") {
            bail!("\"{url}\" is not an http(s) URL");
        }
        out.push(Value::String(url.to_string()));
    }
    Ok(Value::Array(out))
}

/// Rows for the structured source-images editor: `[type, url, width, height]` per image.
pub fn images_to_rows(images: &Value) -> Vec<Vec<String>> {
    let cell = |img: &Value, key: &str| {
        img.get(key)
            .map(|v| v.as_str().map(String::from).unwrap_or_else(|| if v.is_null() { String::new() } else { v.to_string() }))
            .unwrap_or_default()
    };
    images
        .as_array()
        .map(|arr| arr.iter().map(|i| vec![cell(i, "type"), cell(i, "url"), cell(i, "width"), cell(i, "height")]).collect())
        .unwrap_or_default()
}

/// Editor rows back to stored image entries. `resource_url` (and any other extra key) is
/// preserved by re-matching rows to original entries via the URL; blank rows are dropped.
pub fn rows_to_images(original: &Value, rows: &[Vec<String>]) -> Result<Value> {
    let originals: Vec<Value> = original.as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for r in rows {
        let cell = |i: usize| r.get(i).map(|s| s.trim()).unwrap_or("");
        let (kind, url, width, height) = (cell(0), cell(1), cell(2), cell(3));
        if kind.is_empty() && url.is_empty() && width.is_empty() && height.is_empty() {
            continue;
        }
        if !url.starts_with("http://") && !url.starts_with("https://") {
            bail!("every image needs an http(s) URL");
        }
        let dim = |s: &str| -> Result<Value> {
            if s.is_empty() {
                Ok(Value::Null)
            } else {
                s.parse::<i64>().map(Value::from).map_err(|_| anyhow::anyhow!("width/height must be whole numbers"))
            }
        };
        let matched = originals.iter().find(|o| o.get("url").and_then(|u| u.as_str()) == Some(url));
        let mut entry = matched.and_then(|o| o.as_object().cloned()).unwrap_or_default();
        entry.insert("type".into(), json!(if kind.is_empty() { "secondary" } else { kind }));
        entry.insert("url".into(), json!(url));
        entry.insert("width".into(), dim(width)?);
        entry.insert("height".into(), dim(height)?);
        out.push(Value::Object(entry));
    }
    Ok(Value::Array(out))
}

/// Save a hand-edited source-image list from the structured editor.
pub fn set_release_images(cfg: &Config, db: &Db, rec: &ReleaseRecord, rows: &[Vec<String>]) -> Result<ReleaseRecord> {
    let mut edited = rec.clone();
    apply_release_rows(&mut edited, ReleaseField::Images, rows)?;
    commit_release_edit(cfg, db, rec, edited)
}

/// Save a hand-edited tracklist from the structured editor.
pub fn set_release_tracklist(cfg: &Config, db: &Db, rec: &ReleaseRecord, rows: &[Vec<String>]) -> Result<ReleaseRecord> {
    let mut edited = rec.clone();
    apply_release_rows(&mut edited, ReleaseField::Tracks, rows)?;
    commit_release_edit(cfg, db, rec, edited)
}

/// Save a hand-edited video URL list from the structured editor.
pub fn set_release_videos(cfg: &Config, db: &Db, rec: &ReleaseRecord, rows: &[Vec<String>]) -> Result<ReleaseRecord> {
    let mut edited = rec.clone();
    apply_release_rows(&mut edited, ReleaseField::Videos, rows)?;
    commit_release_edit(cfg, db, rec, edited)
}

/// Set a release's service identity from user input (a pasted URL or bare ID), re-fetching the
/// full payload so the public `services{}` block stays consistent with the flat columns.
/// Blank input clears the service entirely. Errors leave the record untouched.
pub async fn set_release_service(
    cfg: &Config,
    services: &Services,
    db: &Db,
    client: &reqwest::Client,
    rec: &ReleaseRecord,
    field: ReleaseField,
    input: &str,
) -> Result<ReleaseRecord> {
    let mut edited = rec.clone();
    let download_image = fetch_release_service(services, &mut edited, field, input).await?;
    if download_image {
        let folder = release_folder(&edited);
        let target = cfg.image_sizes.hi_res.split('x').next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(2000);
        let _ = images::download_release_hires(client, &cfg.releases_dir(), &folder, &edited.raw_data, target, None).await;
    }
    commit_release_edit(cfg, db, rec, edited)
}

/// Point a service identity at user input (a pasted URL or bare ID; blank clears it), fetching
/// the full payload so the public `services{}` block stays consistent with the flat columns.
/// Changes `rec` in memory only. Returns whether new artwork sources arrived (so the caller
/// should download the cover).
pub async fn fetch_release_service(services: &Services, rec: &mut ReleaseRecord, field: ReleaseField, input: &str) -> Result<bool> {
    use crate::ops::service_input;

    let mut raw: Map<String, Value> = rec.raw_data.as_object().cloned().unwrap_or_default();
    let t = input.trim();
    let mut download_image = false;

    match field {
        ReleaseField::Apple => {
            if t.is_empty() {
                rec.apple_music_id = None;
                rec.apple_music_url = None;
                rec.release_name_apple_music = None;
                raw.remove("apple_music");
            } else {
                let id = service_input::apple_album_id(t)
                    .ok_or_else(|| anyhow::anyhow!("expected an Apple Music album URL or numeric album id"))?;
                let resp = services.apple_music.get_album(&id).await.with_context(|| format!("fetching Apple Music album {id}"))?;
                let item = resp
                    .get("data")
                    .and_then(|d| d.as_array())
                    .and_then(|a| a.first())
                    .ok_or_else(|| anyhow::anyhow!("Apple Music returned no album for id {id}"))?;
                let a = map_apple_album(item);
                rec.apple_music_id = a.get("id").and_then(|v| v.as_str()).map(String::from);
                rec.apple_music_url = a.get("url").and_then(|v| v.as_str()).map(String::from);
                rec.release_name_apple_music = a.get("name").and_then(|v| v.as_str()).map(String::from);
                raw.insert("apple_music".into(), a);
                download_image = true;
            }
        }
        ReleaseField::Spotify => {
            if t.is_empty() {
                rec.spotify_id = None;
                rec.spotify_url = None;
                rec.release_name_spotify = None;
                raw.remove("spotify");
            } else {
                let id = service_input::spotify_album_id(t)
                    .ok_or_else(|| anyhow::anyhow!("expected a Spotify album URL, spotify:album: URI or 22-char id"))?;
                let album = services.spotify.get_album(&id).await.with_context(|| format!("fetching Spotify album {id}"))?;
                let s = map_spotify_album(&album);
                rec.spotify_id = s.get("id").and_then(|v| v.as_str()).map(String::from);
                rec.spotify_url = s.get("url").and_then(|v| v.as_str()).map(String::from);
                rec.release_name_spotify = s.get("name").and_then(|v| v.as_str()).map(String::from);
                raw.insert("spotify".into(), s);
                download_image = true;
            }
        }
        ReleaseField::Lastfm => {
            if t.is_empty() {
                rec.lastfm_mbid = None;
                rec.lastfm_url = None;
                raw.remove("lastfm");
            } else {
                let (artist, album) = service_input::lastfm_album_parts(t)
                    .ok_or_else(|| anyhow::anyhow!("expected a Last.fm album URL like last.fm/music/<artist>/<album>"))?;
                let resp = services
                    .lastfm
                    .get_album_info(&artist, &album)
                    .await
                    .with_context(|| format!("fetching Last.fm album {artist} — {album}"))?;
                let l = map_lastfm_album(&resp).ok_or_else(|| anyhow::anyhow!("Last.fm returned no album for {artist} — {album}"))?;
                rec.lastfm_mbid = l.get("mbid").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from);
                rec.lastfm_url = l.get("url").and_then(|v| v.as_str()).map(String::from);
                raw.insert("lastfm".into(), l);
            }
        }
        other => anyhow::bail!("{} is not a service identity field", other.label()),
    }

    rec.raw_data = Value::Object(raw);
    Ok(download_image)
}


/// `raw_data.discogs` master fields for a freshly fetched Discogs release: `master_id` (null
/// when the release has none), `master_year`, the master's original release year (null =
/// looked up, unknown), and `master_videos`, the master's full `videos[]` (usually far more
/// than one pressing lists; tv.json merges them in). Stored values are reused when the master
/// hasn't changed and both are present; otherwise the master is fetched once for both. When
/// the lookup fails they are left out so `backfill-original-years` / `backfill-videos --masters`
/// pick them up later.
pub(crate) async fn discogs_master_fields(
    services: &Services,
    discogs: &Value,
    existing: Option<&ReleaseRecord>,
) -> Map<String, Value> {
    use crate::services::discogs::DiscogsService;
    let mut out = Map::new();
    let Some(master_id) = DiscogsService::master_id_of(discogs) else {
        out.insert("master_id".into(), Value::Null);
        out.insert("master_year".into(), Value::Null);
        return out;
    };
    out.insert("master_id".into(), json!(master_id.parse::<i64>().map(Value::from).unwrap_or_else(|_| json!(master_id))));
    let stored = existing
        .and_then(|r| r.raw_data.get("discogs"))
        .filter(|d| DiscogsService::master_id_of(d).as_deref() == Some(master_id.as_str()));
    if let Some(d) = stored {
        for key in ["master_year", "master_videos"] {
            if let Some(v) = d.get(key) {
                out.insert(key.into(), v.clone());
            }
        }
        if out.contains_key("master_year") && out.contains_key("master_videos") {
            return out;
        }
    }
    match services.discogs.master(&master_id).await {
        Ok(master) => {
            out.insert("master_year".into(), DiscogsService::master_year_of(&master).map(Value::from).unwrap_or(Value::Null));
            out.insert("master_videos".into(), DiscogsService::videos_of(&master));
        }
        Err(e) => tracing::warn!("discogs master {master_id}: {e}"),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty release record for tests that only care about a few fields.
    fn blank_record() -> ReleaseRecord {
        ReleaseRecord {
            id: String::new(),
            discogs_id: None,
            title: String::new(),
            artists: json!([]),
            year: None,
            released: None,
            country: None,
            formats: json!([]),
            labels: json!([]),
            genres: json!([]),
            styles: json!([]),
            images: json!([]),
            tracklist: json!([]),
            videos: json!([]),
            apple_music_id: None,
            spotify_id: None,
            lastfm_mbid: None,
            discogs_url: None,
            apple_music_url: None,
            spotify_url: None,
            lastfm_url: None,
            release_name_discogs: None,
            release_name_apple_music: None,
            release_name_spotify: None,
            enrichment_data: json!({}),
            local_images: json!({}),
            raw_data: json!({}),
            created_at: None,
            updated_at: None,
            date_added: None,
        }
    }

    /// Compilations credit each track separately; those credits must survive the mapping,
    /// otherwise the track can only be scrobbled as the release artist ("Various").
    #[test]
    fn tracklist_keeps_per_track_artists_for_compilations() {
        let discogs = json!({
            "tracklist": [
                {"position": "A1", "title": "Til I Hear It From You", "duration": "3:46",
                 "artists": [{"name": "Gin Blossoms", "id": 123, "role": ""}]},
                {"position": "A2", "title": "Liar", "duration": "2:21",
                 "artists": [{"name": "The Cranberries (2)", "id": 456, "role": ""}]}
            ]
        });
        let tl = tracklist_from_discogs(&discogs);
        assert_eq!(tl[0]["artists"][0]["name"], json!("Gin Blossoms"));
        assert_eq!(tl[0]["artists"][0]["discogs_id"], json!("123"));
        // The Discogs "(n)" disambiguator is stripped, as for release-level artists.
        assert_eq!(tl[1]["artists"][0]["name"], json!("The Cranberries"));
    }

    /// Regular albums carry no per-track credits: the field must still exist as `[]` so the
    /// public JSON shape is identical for every release.
    #[test]
    fn tracklist_artists_default_to_empty_array() {
        let discogs = json!({
            "tracklist": [
                {"position": "A1", "title": "Airbag", "duration": "4:44", "artists": []},
                {"position": "A2", "title": "Paranoid Android", "duration": "6:23"},
                {"position": "A3", "title": "Exit Music", "duration": "4:24",
                 "artists": [{"name": "   ", "id": 1}]}
            ]
        });
        let tl = tracklist_from_discogs(&discogs);
        for t in &tl {
            assert_eq!(t["artists"], json!([]), "track {t:?} should have an empty artists array");
        }
    }

    /// Discogs nests a suite's movements under an `index` row ("2112", Discogs 38066922);
    /// dropping `sub_tracks` used to leave a bare "2112" with all of side A missing.
    #[test]
    fn tracklist_flattens_index_sub_tracks_under_their_suite() {
        let discogs = json!({
            "tracklist": [
                {"position": "", "type_": "heading", "title": "Side One", "duration": ""},
                {"position": "", "type_": "index", "title": "2112", "duration": "",
                 "artists": [{"name": "Rush", "id": 1}],
                 "sub_tracks": [
                    {"position": "A-I", "type_": "track", "title": "Overture", "duration": "4:32"},
                    {"position": "A-II", "type_": "track", "title": "The Temples Of Syrinx", "duration": "2:13",
                     "artists": [{"name": "Geddy Lee", "id": 2}]}
                 ]},
                {"position": "B1", "type_": "track", "title": "A Passage To Bangkok", "duration": "3:30"}
            ]
        });
        let tl = tracklist_from_discogs(&discogs);
        let titles: Vec<_> = tl.iter().map(|t| t["title"].as_str().unwrap()).collect();
        assert_eq!(titles, ["Side One", "2112", "Overture", "The Temples Of Syrinx", "A Passage To Bangkok"]);
        assert_eq!(tl[0]["type"], json!("heading"));
        assert_eq!(tl[1]["type"], json!("index"));
        assert_eq!(tl[2]["position"], json!("A-I"));
        assert_eq!(tl[2]["duration"], json!("4:32"));
        assert_eq!(tl[2]["parent"], json!("2112"));
        // A movement without its own credit takes the suite's; one with a credit keeps it.
        assert_eq!(tl[2]["artists"][0]["name"], json!("Rush"));
        assert_eq!(tl[3]["artists"][0]["name"], json!("Geddy Lee"));
        // Plain tracks keep the old shape: no `type`, no `parent`.
        assert!(tl[4].get("type").is_none() && tl[4].get("parent").is_none());
        assert!(tl[2].get("type").is_none());
    }

    #[test]
    fn summary_lines_start_with_a_blank_separator_and_report_every_service() {
        let mut rec = blank_record();
        rec.title = "The Vinyl Collection 79-84".into();
        rec.year = Some(2015);
        rec.discogs_id = Some("7709507".into());
        rec.tracklist = json!([{"position": "", "title": "Life In A Day"}, {"position": "A1", "title": "Someone"}]);
        let flags = EnrichFlags { apple: true, ..EnrichFlags::default() };
        let lines = summary_lines(&rec, flags);
        assert_eq!(lines[0], "");
        assert_eq!(lines[1], "  The Vinyl Collection 79-84  (2015)");
        assert_eq!(lines[2], "  discogs_id: 7709507");
        assert_eq!(lines[3], "  tracks: 2");
        assert_eq!(lines[4], "  enrichment: apple ✓ | spotify – | lastfm – | wikipedia – | perplexity –");
        assert_eq!(lines.len(), 5);
    }

    /// Headless contract: `MatchPicker::First` never prompts and always takes the first
    /// candidate, so widening the interactive picker gate cannot change CLI/cron output.
    #[tokio::test]
    async fn first_picker_is_non_interactive_and_takes_index_zero() {
        let picker = MatchPicker::First;
        assert!(!picker.is_interactive());
        let rows = vec![vec!["A".to_string()], vec!["B".to_string()]];
        assert_eq!(picker.pick("test", &["Title"], &rows).await, Some(0));
    }

    #[test]
    fn tracklist_rows_round_trip_and_drop_blank_rows() {
        let stored = json!([
            { "position": "A1", "title": "Girls & Boys", "duration": "4:50" },
            { "position": "A2", "title": "Tracy Jacks", "duration": "" },
        ]);
        let rows = tracklist_to_rows(&stored);
        assert_eq!(rows, vec![vec!["A1", "Girls & Boys", "4:50"], vec!["A2", "Tracy Jacks", ""]]);
        assert_eq!(rows_to_tracklist(&stored, &rows), stored);

        let with_blank = vec![vec!["A1".into(), "Song".into(), "".into()], vec!["  ".into(), "".into(), "".into()]];
        assert_eq!(rows_to_tracklist(&stored, &with_blank).as_array().unwrap().len(), 1);
    }

    /// The tracklist editor has no artists column, so a hand-edit must not strip the
    /// compilation credits that make a track scrobbleable.
    #[test]
    fn tracklist_rows_preserve_per_track_artists() {
        let stored = json!([
            { "position": "A1", "title": "Liar", "duration": "2:21",
              "artists": [{"name": "The Cranberries", "role": "", "discogs_id": "456"}] },
            { "position": "A2", "title": "Free", "duration": "4:24", "artists": [] },
        ]);
        // Duration corrected and a title typo fixed; credits must survive both.
        let rows = vec![
            vec!["A1".into(), "Liar".into(), "2:22".into()],
            vec!["A2".into(), "Free (Edit)".into(), "4:24".into()],
        ];
        let out = rows_to_tracklist(&stored, &rows);
        assert_eq!(out[0]["duration"], json!("2:22"));
        assert_eq!(out[0]["artists"][0]["name"], json!("The Cranberries"));
        // An empty credit list stays absent rather than being written back as noise.
        assert!(out[1].get("artists").is_none());
    }

    /// Nor does it have kind/suite columns: a hand-edit keeps headings, suites and movements.
    #[test]
    fn tracklist_rows_preserve_suite_structure() {
        let stored = json!([
            { "position": "", "title": "2112", "duration": "", "type": "index" },
            { "position": "A-I", "title": "Overture", "duration": "4:32", "parent": "2112" },
        ]);
        let rows = vec![vec!["".into(), "2112".into(), "".into()], vec!["A-I".into(), "Overture".into(), "4:33".into()]];
        let out = rows_to_tracklist(&stored, &rows);
        assert_eq!(out[0]["type"], json!("index"));
        assert_eq!(out[1]["parent"], json!("2112"));
        assert_eq!(out[1]["duration"], json!("4:33"));
    }

    #[test]
    fn artist_rows_round_trip_and_preserve_enrichment_keys() {
        let stored = json!([
            { "name": "Grandaddy", "discogs_id": "12345", "role": "", "biography": "kept bio", "wikipedia_url": "https://w" },
            { "name": "Guest", "role": "featuring" },
        ]);
        let rows = artists_to_rows(&stored);
        assert_eq!(rows, vec![vec!["Grandaddy", "12345", ""], vec!["Guest", "", "featuring"]]);

        // Rename the first credit (id match) and edit the second's role (name match).
        let edited = vec![
            vec!["Granddaddy Renamed".into(), "12345".into(), "".into()],
            vec!["guest".into(), "".into(), "producer".into()],
        ];
        let back = rows_to_release_artists(&stored, &edited).unwrap();
        let arr = back.as_array().unwrap();
        assert_eq!(arr[0].get("name"), Some(&json!("Granddaddy Renamed")));
        assert_eq!(arr[0].get("biography"), Some(&json!("kept bio")), "embedded enrichment preserved");
        assert_eq!(arr[1].get("role"), Some(&json!("producer")));

        // Validation: blank rows dropped, nameless rows and empty lists rejected.
        assert!(rows_to_release_artists(&stored, &[vec!["".into(), "99".into(), "".into()]]).is_err());
        assert!(rows_to_release_artists(&stored, &[vec!["  ".into(), "".into(), "".into()]]).is_err());
    }

    #[test]
    fn image_rows_round_trip_and_preserve_resource_url() {
        let stored = json!([
            { "type": "primary", "url": "https://i.discogs.com/a.jpg", "width": 596, "height": 600, "resource_url": "https://r" },
        ]);
        let rows = images_to_rows(&stored);
        assert_eq!(rows, vec![vec!["primary", "https://i.discogs.com/a.jpg", "596", "600"]]);

        // Resize the existing image (matched by URL — resource_url survives) and add a new one.
        let edited = vec![
            vec!["primary".into(), "https://i.discogs.com/a.jpg".into(), "1200".into(), "1200".into()],
            vec!["".into(), "https://example.com/b.jpg".into(), "".into(), "".into()],
        ];
        let back = rows_to_images(&stored, &edited).unwrap();
        let arr = back.as_array().unwrap();
        assert_eq!(arr[0].get("width"), Some(&json!(1200)));
        assert_eq!(arr[0].get("resource_url"), Some(&json!("https://r")), "extra key preserved");
        assert_eq!(arr[1].get("type"), Some(&json!("secondary")), "blank type defaults");
        assert_eq!(arr[1].get("width"), Some(&Value::Null));

        assert!(rows_to_images(&stored, &[vec!["primary".into(), "not a url".into(), "".into(), "".into()]]).is_err());
        assert!(rows_to_images(&stored, &[vec!["p".into(), "https://x/a.jpg".into(), "wide".into(), "".into()]]).is_err());
    }

    #[test]
    fn video_rows_round_trip_validate_and_drop_blanks() {
        let stored = json!(["https://youtu.be/abc", "https://youtu.be/def"]);
        let rows = videos_to_rows(&stored);
        assert_eq!(rows, vec![vec!["https://youtu.be/abc"], vec!["https://youtu.be/def"]]);
        assert_eq!(rows_to_videos(&rows).unwrap(), stored);

        let with_blank = vec![vec!["https://youtu.be/abc".into()], vec!["   ".into()]];
        assert_eq!(rows_to_videos(&with_blank).unwrap().as_array().unwrap().len(), 1);
        assert!(rows_to_videos(&[vec!["not a url".into()]]).is_err());
    }
}
