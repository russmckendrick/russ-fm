//! Typed reads, one per screen. All blocking.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::{json, Value};

use super::library::{LibraryArtist, LibraryItem};
use super::{absolute, check_slug, read_json, Error, Result, Workbench};
use crate::db::{ArtistRecord, ArtistSummary, BoxsetSummary, ReleaseRecord, ReleaseSummary, Stats};
use crate::ops::collection::{classify_candidates, new_candidates, ClassifiedCandidate};
use crate::output::images::{photo_fanart, FanartChoice, HeroChoice};
use crate::upscale::{self, Done, Kind, Upscaler};

/// A label with how many releases have it, commonest first.
pub type Counts = Vec<(String, usize)>;

/// Dashboard numbers: database counts, library facets and the latest additions.
#[derive(Debug)]
pub struct Overview {
    pub stats: Stats,
    pub artists: ArtistCounts,
    pub boxsets: BoxsetCounts,
    pub library: Facets,
    pub recent: Vec<LibraryItem>,
    pub paths: Paths,
}

#[derive(Debug)]
pub struct ArtistCounts {
    pub enriched: i64,
    pub total: i64,
}

#[derive(Debug)]
pub struct BoxsetCounts {
    pub total: usize,
    pub processed: usize,
}

#[derive(Debug)]
pub struct Facets {
    pub releases: usize,
    pub artists: usize,
    pub coloured_vinyl: usize,
    pub genres: Counts,
    pub formats: Counts,
    /// Oldest first.
    pub decades: Counts,
}

#[derive(Debug)]
pub struct Paths {
    pub data_dir: PathBuf,
    pub db: PathBuf,
    pub config_dir: PathBuf,
}

/// How many of the latest additions the overview lists.
const RECENT: usize = 18;

/// One release: the published album JSON, the database record and its library row.
#[derive(Debug)]
pub struct ReleasePage {
    pub slug: String,
    pub public: Option<Value>,
    pub record: Option<ReleaseRecord>,
    pub item: Option<LibraryItem>,
}

/// One artist: the published artist JSON, the database record and their releases.
#[derive(Debug)]
pub struct ArtistPage {
    pub slug: String,
    pub public: Option<Value>,
    pub record: Option<ArtistRecord>,
    pub summary: Option<LibraryArtist>,
    pub releases: Vec<LibraryItem>,
    pub photo: Photo,
}

/// The artist photo the site shows (a fanart chosen as it, else the hi-res) and where its faces
/// are, from the photo notes.
#[derive(Debug)]
pub struct Photo {
    pub file: String,
    pub focus: Value,
}

/// An artist's photo and fanart, or an album's cover, and what the upscaler would make of them.
#[derive(Debug)]
pub struct ImageSet {
    pub images: Vec<ImageFile>,
    /// The hero, photo and fanart picked by hand (artists only).
    pub choices: Value,
    /// Why upscaling isn't available, when it isn't.
    pub upscaler: Option<String>,
    pub model: String,
}

#[derive(Debug)]
pub struct ImageFile {
    /// Under the data directory: `artist/<slug>/<file>` or `album/<slug>/<file>`.
    pub path: String,
    pub file: String,
    pub kind: &'static str,
    pub width: u32,
    pub height: u32,
    pub target: Option<(u32, u32)>,
    pub upscaled: bool,
    /// The site's artist poster uses it.
    pub hero: bool,
    /// The site uses it as the artist photo.
    pub photo: bool,
}

/// A box-format release with its discovery state and album folder.
#[derive(Debug, Clone)]
pub struct BoxsetRow {
    pub summary: BoxsetSummary,
    pub processed: bool,
    pub slug: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ReleaseRow {
    pub summary: ReleaseSummary,
    pub slug: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ArtistRow {
    pub summary: ArtistSummary,
    pub slug: Option<String>,
}

/// Files in `<scrapper>/backups`, newest first.
#[derive(Debug)]
pub struct Backups {
    pub dir: PathBuf,
    pub backups: Vec<Backup>,
}

#[derive(Debug, Clone)]
pub struct Backup {
    pub name: String,
    pub bytes: u64,
    pub modified: Option<String>,
}

fn count_by(items: &[LibraryItem], key: impl Fn(&LibraryItem) -> Vec<String>) -> Counts {
    let mut m = HashMap::<String, usize>::new();
    for k in items.iter().flat_map(key) {
        *m.entry(k).or_default() += 1;
    }
    let mut v: Counts = m.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v
}

impl Workbench {
    pub fn overview(&self) -> Result<Overview> {
        let stats = self.db.stats()?;
        let (enriched, total) = self.db.artist_enrichment_counts()?;
        let boxsets = self.db.list_boxsets()?;
        let lib = self.library.get()?;

        let mut recent: Vec<&LibraryItem> = lib.items.iter().collect();
        recent.sort_by(|a, b| b.date_added.cmp(&a.date_added));
        recent.truncate(RECENT);

        let mut decades = count_by(&lib.items, |i| i.decade().into_iter().collect());
        decades.sort();

        Ok(Overview {
            stats,
            artists: ArtistCounts { enriched, total },
            boxsets: BoxsetCounts { total: boxsets.len(), processed: boxsets.iter().filter(|b| b.is_processed()).count() },
            library: Facets {
                releases: lib.items.len(),
                artists: lib.artists.len(),
                coloured_vinyl: lib.items.iter().filter(|i| !i.vinyl_colours.is_empty()).count(),
                genres: count_by(&lib.items, |i| i.genres.clone()),
                formats: count_by(&lib.items, |i| i.format.clone().into_iter().collect()),
                decades,
            },
            recent: recent.into_iter().cloned().collect(),
            paths: Paths {
                data_dir: absolute(self.cfg.data_dir()),
                db: absolute(self.cfg.db_path()),
                config_dir: absolute(self.cfg.base_dir.clone()),
            },
        })
    }

    pub fn release_page(&self, slug: &str) -> Result<ReleasePage> {
        check_slug(slug)?;
        let public = read_json(&self.cfg.releases_dir().join(slug).join(format!("{slug}.json")))?;
        let lib = self.library.get()?;
        let item = lib.item(slug).cloned();
        let discogs_id = public
            .as_ref()
            .and_then(|p| p.get("discogs_id"))
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .or_else(|| item.as_ref().and_then(|i| i.discogs_id.clone()));
        let record = match &discogs_id {
            Some(id) => self.db.get_release_by_discogs_id(id)?,
            None => None,
        };
        if public.is_none() && record.is_none() {
            return Err(Error::NotFound(format!("no release {slug}")));
        }
        Ok(ReleasePage { slug: slug.to_string(), public, record, item })
    }

    pub fn artist_page(&self, slug: &str) -> Result<ArtistPage> {
        check_slug(slug)?;
        let dir = self.cfg.artists_dir().join(slug);
        let public = read_json(&dir.join(format!("{slug}.json")))?;
        let lib = self.library.get()?;
        let releases = lib.releases_by(slug);
        let summary = lib.artists.iter().find(|a| a.slug == slug).cloned();
        let record = match &public {
            Some(p) => match p.get("id").and_then(Value::as_str) {
                Some(id) => self.db.get_artist_by_id(id)?,
                None => None,
            }
            .or(match p.get("name").and_then(Value::as_str) {
                Some(name) => self.db.get_artist_by_name(name)?,
                None => None,
            }),
            None => match &summary {
                Some(a) => self.db.get_artist_by_name(&a.name)?,
                None => None,
            },
        };
        if public.is_none() && record.is_none() && releases.is_empty() {
            return Err(Error::NotFound(format!("no artist {slug}")));
        }
        let notes = read_json(&dir.join(format!("{slug}-image.json")))?;
        let photo = Photo {
            file: notes
                .as_ref()
                .and_then(|n| n.get("source"))
                .and_then(Value::as_str)
                .map_or_else(|| format!("{slug}-hi-res.jpg"), String::from),
            focus: notes.as_ref().and_then(|n| n.get("focus")).cloned().unwrap_or(Value::Null),
        };
        Ok(ArtistPage { slug: slug.to_string(), public, record, summary, releases, photo })
    }

    /// `kind` is `artist` or `album`.
    pub fn images(&self, kind: &str, slug: &str) -> Result<ImageSet> {
        check_slug(slug)?;
        if kind != "artist" && kind != "album" {
            return Err(Error::Invalid("images are listed for an artist or an album".into()));
        }
        let upscaler = Upscaler::find(&self.cfg);
        let dir = self.cfg.data_dir().join(kind).join(slug);
        let mut files: Vec<String> = vec![format!("{slug}-hi-res.jpg")];
        // What the site uses now (from -image.json): the hero's image and the artist photo's file.
        let mut hero_file: Option<String> = None;
        let mut photo_file = format!("{slug}-hi-res.jpg");
        let mut choices = json!({});
        if kind == "artist" {
            let mut fanart: Vec<String> = std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|f| Kind::of(&format!("artist/{slug}/{f}")) == Some(Kind::Fanart))
                .collect();
            fanart.sort();
            files.extend(fanart);
            if let Some(notes) = read_json(&dir.join(format!("{slug}-image.json")))? {
                if let Some(source) = notes.get("source").and_then(Value::as_str) {
                    photo_file = source.to_string();
                }
                hero_file = notes.get("fanart").and_then(|f| f.get("file")).and_then(Value::as_str).map(String::from).or_else(|| {
                    // No fanart: the hero is the artist photo, once the notes have its colour strips.
                    notes.get("columns").is_some().then(|| photo_file.clone())
                });
            }
            if let Some(raw) = read_json(&dir.join(format!("{slug}.json")))?.and_then(|a| a.get("raw_data").cloned()) {
                choices = json!({
                    "hero": HeroChoice::of(&raw).stored(),
                    "photo": photo_fanart(&raw).map(|n| format!("fanart{n:02}")),
                    "fanart": FanartChoice::of(&raw).stored(),
                });
            }
        }
        let images = files
            .into_iter()
            .filter_map(|file| {
                let path = format!("{kind}/{slug}/{file}");
                let k = Kind::of(&path)?;
                let plan = upscale::plan(&dir.join(&file), k).ok()?;
                Some(ImageFile {
                    kind: k.label(),
                    width: plan.from.0,
                    height: plan.from.1,
                    target: plan.to,
                    upscaled: upscaler.as_ref().is_ok_and(|u| u.has_original(&path)),
                    hero: hero_file.as_deref() == Some(file.as_str()),
                    photo: kind == "artist" && photo_file == file,
                    path,
                    file,
                })
            })
            .collect();
        Ok(ImageSet { images, choices, upscaler: upscaler.err().map(|e| format!("{e:#}")), model: self.cfg.upscale.model.clone() })
    }

    /// Upscale one image now (a few seconds on the GPU); the original is kept. `force` goes 2×
    /// even when the image is already at its target.
    pub fn upscale_image(&self, path: &str, force: bool) -> Result<(String, Done)> {
        let rel = super::media::safe_rel(path).ok_or_else(|| Error::Invalid("invalid path".into()))?;
        let done = Upscaler::find(&self.cfg)?.upscale(&rel, force)?;
        Ok((rel, done))
    }

    /// Put an upscaled image back to its kept original.
    pub fn restore_image(&self, path: &str) -> Result<String> {
        let rel = super::media::safe_rel(path).ok_or_else(|| Error::Invalid("invalid path".into()))?;
        if !Upscaler::find(&self.cfg)?.restore(&rel)? {
            return Err(Error::NotFound(format!("no kept original for {rel}")));
        }
        Ok(rel)
    }

    pub fn boxsets(&self) -> Result<Vec<BoxsetRow>> {
        let lib = self.library.get()?;
        let slugs = lib.slugs_by_discogs_id();
        Ok(self
            .db
            .list_boxsets()?
            .into_iter()
            .map(|summary| BoxsetRow {
                processed: summary.is_processed(),
                slug: slugs.get(summary.discogs_id.as_str()).map(|s| s.to_string()),
                summary,
            })
            .collect())
    }

    /// Flag a box as a single album in a box edition (no discovery), or undo that.
    pub fn set_boxset_single(&self, discogs_id: &str, single: bool) -> Result<()> {
        if !self.db.set_boxset_single_release(discogs_id, single)? {
            return Err(Error::NotFound(format!("no release {discogs_id}")));
        }
        Ok(())
    }

    /// Search the database's releases (`db search`), or list them (`db list`) when `query` is
    /// blank, linked to their library folders.
    pub fn db_releases(&self, query: &str, sort: &str, limit: u32) -> Result<Vec<ReleaseRow>> {
        let lib = self.library.get()?;
        let slugs = lib.slugs_by_discogs_id();
        let rows = if query.trim().is_empty() { self.db.list_releases(limit, sort)? } else { self.db.search_releases(query, limit)? };
        Ok(rows
            .into_iter()
            .map(|summary| ReleaseRow { slug: summary.discogs_id.as_deref().and_then(|id| slugs.get(id)).map(|s| s.to_string()), summary })
            .collect())
    }

    pub fn db_artists(&self, query: &str, sort: &str, limit: u32) -> Result<Vec<ArtistRow>> {
        let lib = self.library.get()?;
        let slugs: HashMap<String, &str> = lib.artists.iter().map(|a| (a.name.to_lowercase(), a.slug.as_str())).collect();
        let rows = if query.trim().is_empty() { self.db.list_artists(limit, sort)? } else { self.db.search_artists(query, limit)? };
        Ok(rows.into_iter().map(|summary| ArtistRow { slug: slugs.get(&summary.name.to_lowercase()).map(|s| s.to_string()), summary }).collect())
    }

    pub fn backups(&self) -> Backups {
        let dir = self.cfg.base_dir.join("backups");
        let mut backups = Vec::new();
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            backups.push(Backup {
                name: e.file_name().to_string_lossy().into_owned(),
                bytes: meta.len(),
                modified: meta.modified().ok().map(|t| chrono::DateTime::<chrono::Local>::from(t).to_rfc3339()),
            });
        }
        backups.sort_by(|a, b| b.modified.cmp(&a.modified));
        Backups { dir: absolute(dir), backups }
    }

    /// Releases in the Discogs collection that aren't enriched yet (newest first, up to 50),
    /// each marked new, unmatched (in the database without matches) or a probable duplicate of a
    /// release stored under another Discogs ID. Calls Discogs.
    pub async fn new_in_collection(&self) -> Result<Vec<ClassifiedCandidate>> {
        let items = new_candidates(&self.cfg, &self.db).await?;
        let db = self.db.clone();
        Ok(tokio::task::spawn_blocking(move || classify_candidates(&db, items)).await.map_err(anyhow::Error::from)??)
    }
}
