//! Everything a front end shows and does, with no front end in it: the published collection as
//! a browsable index, one release or artist with its database record, editing with a preview,
//! data health, artwork, and background jobs with logs, progress and questions.
//!
//! The macOS app (`desktop/`) calls it in process. Reads are blocking (SQLite and files): call them off
//! the async workers and off the main thread. Anything that calls a service or writes in bulk
//! is a job ([`actions`]), started from inside a tokio runtime.
//!
//! Module map:
//! - [`views`]: typed reads, one per screen.
//! - [`actions`]: what starts a job.
//! - [`commands`]: the CLI's command tree for generated forms; argv → job.
//! - [`edit`]: record editing with a before/after preview of the published files.
//! - [`health`]: data-health checks and the commands that fix them.
//! - [`jobs`]: the job registry, its event feed and interactive prompts.
//! - [`library`]: the browsable index built from collection.json.
//! - [`media`]: artwork from the data directory, resized on demand.

pub mod actions;
pub mod commands;
pub mod edit;
pub mod health;
pub mod jobs;
pub mod library;
pub mod media;
pub mod views;

use std::path::{Path, PathBuf};

use anyhow::Result as AnyResult;
use serde_json::Value;

use crate::{Config, Db};
use jobs::Jobs;
use library::LibraryCache;
use media::Media;

/// Shared by every screen; keep it in an `Arc`.
pub struct Workbench {
    pub cfg: Config,
    pub db: Db,
    pub jobs: Jobs,
    pub library: LibraryCache,
    pub media: Media,
}

impl Workbench {
    /// Open the database and set up the caches for `cfg`.
    pub fn open(cfg: Config) -> AnyResult<Self> {
        Ok(Self {
            db: Db::open(cfg.db_path())?,
            library: LibraryCache::new(cfg.data_dir()),
            media: Media::new(cfg.data_dir(), cfg.base_dir.join(".cache").join("artwork")),
            jobs: Jobs::new(),
            cfg,
        })
    }

    /// The site's repo: the data directory's parent (`public/` → repo).
    pub fn repo_root(&self) -> PathBuf {
        let data_dir = absolute(self.cfg.data_dir());
        data_dir.parent().map(Path::to_path_buf).unwrap_or(data_dir)
    }
}

/// Why something couldn't be shown or started.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    NotFound(String),
    /// The caller's input is wrong: a bad date, an unknown field, an unrecognised URL.
    #[error("{0}")]
    Invalid(String),
    /// A job of the same kind is running already.
    #[error("already running as job {0}")]
    Busy(u64),
    #[error("{0:#}")]
    Failed(#[from] anyhow::Error),
}

impl Error {
    /// Everything but a missing record is the input's fault (edits, folder removal).
    fn or_invalid(self) -> Self {
        match self {
            Error::Failed(e) => Error::Invalid(format!("{e:#}")),
            other => other,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Slugs reach the file system: keep them to one folder name.
pub fn check_slug(slug: &str) -> Result<()> {
    let ok = !slug.is_empty() && !slug.contains(['/', '\\']) && slug != "." && slug != "..";
    if ok {
        Ok(())
    } else {
        Err(Error::Invalid("invalid slug".into()))
    }
}

/// Read a published JSON file; `None` when it doesn't exist.
fn read_json(path: &Path) -> AnyResult<Option<Value>> {
    match std::fs::read(path) {
        Ok(b) => Ok(Some(serde_json::from_slice(&b)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn absolute(p: PathBuf) -> PathBuf {
    std::fs::canonicalize(&p).unwrap_or(p)
}
