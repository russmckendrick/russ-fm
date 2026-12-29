//! What starts a job. Each returns the job's ID, or [`Error::Busy`] when one of its kind is
//! running. Call them inside a tokio runtime: the job is spawned on it.

use std::path::Path;

use serde_json::{json, Value};

use super::jobs::JobCtx;
use super::{absolute, check_slug, commands, edit, Error, Result, Workbench};
use crate::ops::artist::{self, ArtistField};
use crate::ops::collection::{newest_candidates, process_candidates, replace_release, CollectionCandidate};
use crate::ops::release::{self, ProgressSink, ReleaseField};
use crate::output::collection;
use crate::services::{Probe, Services};

/// Which releases to process.
pub enum Process {
    /// Picked from [`Workbench::new_in_collection`].
    Picked(Vec<CollectionCandidate>),
    /// The newest N in the collection, processed or not.
    Newest(usize),
}

/// The site's own asset scripts: they read what the scrapper wrote into `public/` and write
/// beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SiteScript {
    Colors,
    ArtistImages,
    /// Always rebuilds the whole graph: no single-folder or redo-everything run.
    Explore,
}

impl SiteScript {
    /// Its name in the repo's package.json.
    pub fn name(self) -> &'static str {
        match self {
            Self::Colors => "generate-colors",
            Self::ArtistImages => "generate-artist-images",
            Self::Explore => "generate-explore",
        }
    }

    /// The flag that redoes everything, when there is one.
    fn redo_all(self) -> Option<&'static str> {
        match self {
            Self::Colors => Some("--force"),
            Self::ArtistImages => Some("--full"),
            Self::Explore => None,
        }
    }
}

fn started(result: std::result::Result<u64, u64>) -> Result<u64> {
    result.map_err(Error::Busy)
}

impl Workbench {
    /// `scrapper test`: probe every configured service. The job's result is
    /// `{"services": [{name, status, detail}]}`.
    pub fn probe_services(&self) -> Result<u64> {
        let cfg = self.cfg.clone();
        started(self.jobs.spawn("probe", "Test services", |ctx| async move {
            ctx.log("Probing services…");
            let results = Services::new(&cfg).test_all().await;
            let mut rows = Vec::new();
            for (name, probe) in results {
                let (status, detail) = match probe {
                    Probe::Ok(d) => ("ok", d),
                    Probe::Failed(d) => ("failed", d),
                    Probe::Skipped(d) => ("skipped", d),
                };
                let mark = match status {
                    "ok" => "✓",
                    "failed" => "✗",
                    _ => "–",
                };
                ctx.log(format!("{mark} {name:<12} {detail}"));
                rows.push(json!({ "name": name, "status": status, "detail": detail }));
            }
            let healthy = rows.iter().filter(|r| r["status"] == "ok").count();
            let configured = rows.iter().filter(|r| r["status"] != "skipped").count();
            ctx.log(format!("{healthy}/{configured} configured services healthy"));
            Ok(Some(json!({ "services": rows })))
        }))
    }

    /// `scrapper generate-collection`: rebuild `collection.json` from the database.
    pub fn generate_collection(&self) -> Result<u64> {
        let (cfg, db) = (self.cfg.clone(), self.db.clone());
        started(self.jobs.spawn("generate-collection", "Generate collection.json", |ctx| async move {
            let output = cfg.data_dir().join("collection.json");
            ctx.log(format!("Generating {}…", output.display()));
            let out = output.clone();
            let count = tokio::task::spawn_blocking(move || collection::generate(&cfg, &db, &out)).await??;
            ctx.log(format!("Wrote {count} entries to {}", output.display()));
            Ok(Some(json!({ "entries": count })))
        }))
    }

    /// Run `scrapper <args>`: output becomes the job log, `--interactive` questions become
    /// prompts. Jobs of the same command don't overlap.
    pub fn run_command(&self, args: &[String]) -> Result<u64> {
        let cli = commands::parse(args).map_err(Error::Invalid)?;
        let kind = args.first().cloned().unwrap_or_default();
        let cfg = self.cfg.clone();
        started(self.jobs.spawn(&kind, commands::display(args), |ctx| async move {
            crate::ops::out::capture(ctx.console(), crate::cli::run(cli, cfg)).await?;
            Ok(None)
        }))
    }

    /// Move a library release onto the Discogs ID now in the collection.
    pub fn replace_release(&self, old_id: String, item: CollectionCandidate) -> Result<u64> {
        let (cfg, db) = (self.cfg.clone(), self.db.clone());
        let title = format!("Replace [{old_id}] with [{}] {}", item.release_id, item.title);
        started(self.jobs.spawn("collection", title, |ctx| async move {
            let (log, progress) = ctx.sink_fns();
            let sink = ProgressSink { log: &log, progress: &progress };
            replace_release(&cfg, &db, &old_id, &item, &ctx.picker(), &sink).await?;
            Ok(None)
        }))
    }

    /// Force-refresh and save releases with interactive match-picking.
    pub fn process_releases(&self, what: Process) -> Result<u64> {
        let title = match &what {
            Process::Newest(n) => format!("Process the {n} newest release(s)"),
            Process::Picked(items) if items.is_empty() => {
                return Err(Error::Invalid("pick some releases, or give `newest`".into()));
            }
            Process::Picked(items) if items.len() == 1 => format!("Process {} — {}", items[0].artist, items[0].title),
            Process::Picked(items) => format!("Process {} release(s)", items.len()),
        };
        let (cfg, db) = (self.cfg.clone(), self.db.clone());
        started(self.jobs.spawn("collection", title, |ctx| async move {
            let items = match what {
                Process::Newest(n) => {
                    ctx.log(format!("Fetching collection for {}…", cfg.discogs.username));
                    newest_candidates(&cfg, n.max(1)).await?
                }
                Process::Picked(items) => items,
            };
            let (log, progress) = ctx.sink_fns();
            let sink = ProgressSink { log: &log, progress: &progress };
            process_candidates(&cfg, &db, &items, &ctx.picker(), &sink).await?;
            Ok(None)
        }))
    }

    /// Enrich the first N un-enriched artists with interactive match-picking.
    pub fn enrich_artists(&self, limit: usize) -> Result<u64> {
        let (cfg, db) = (self.cfg.clone(), self.db.clone());
        let limit = limit.clamp(1, 500);
        started(self.jobs.spawn("enrich-artists", format!("Enrich {limit} artist(s)"), |ctx| async move {
            let (log, progress) = ctx.sink_fns();
            let sink = ProgressSink { log: &log, progress: &progress };
            artist::enrich_unenriched(&cfg, &db, limit, &ctx.picker(), &sink).await?;
            Ok(None)
        }))
    }

    /// `pnpm run <script>` in the site's repo: for the `only` folder, or everything again with
    /// `all`, or just what's new.
    pub fn site_script(&self, script: SiteScript, only: Option<&str>, all: bool) -> Result<u64> {
        let name = script.name();
        let mut args = vec!["run".to_string(), name.to_string()];
        let mut title = format!("pnpm {name}");
        let only = only.map(str::trim).filter(|s| !s.is_empty() && script.redo_all().is_some());
        if let Some(slug) = only {
            check_slug(slug)?;
            if slug.starts_with('-') {
                return Err(Error::Invalid("invalid slug".into()));
            }
            args.extend(["--only".to_string(), slug.to_string()]);
            title = format!("{title} --only {slug}");
        } else if let Some(flag) = script.redo_all().filter(|_| all) {
            args.push(flag.to_string());
            title = format!("{title} {flag}");
        }
        let root = self.repo_root();
        started(self.jobs.spawn(name, title, |ctx| async move { run_process(&ctx, "pnpm", &args, &root).await }))
    }

    /// Re-fetch one field from its source, with match-picking,
    /// then regenerate collection.json. `kind` is `release` or `artist`. Reads the record
    /// first, so it blocks briefly.
    pub fn refresh_field(&self, kind: &str, slug: &str, field: &str) -> Result<u64> {
        check_slug(slug)?;
        let unrefreshable = || Error::Invalid(format!("{field:?} can't be refreshed"));
        let (cfg, db) = (self.cfg.clone(), self.db.clone());
        match kind {
            "release" => {
                let field = ReleaseField::from_key(field).filter(|f| f.refreshable()).ok_or_else(unrefreshable)?;
                let rec = edit::release_record(self, slug)?;
                started(self.jobs.spawn("refresh", format!("Refresh {} · {}", field.label(), rec.title), |ctx| async move {
                    let services = Services::new(&cfg);
                    let client = release::image_client();
                    ctx.log(format!("▶ {} — refreshing {}…", rec.title, field.label()));
                    let (rec, found) = release::refresh_release_field(&cfg, &services, &db, &client, &rec, field, &ctx.picker()).await?;
                    ctx.log(if found { format!("✓ {} → {}", field.label(), field.get(&rec)) } else { format!("– no data for {}", field.label()) });
                    let n = tokio::task::spawn_blocking(move || collection::regenerate(&cfg, &db)).await??;
                    ctx.log(format!("✓ collection.json refreshed ({n} entries)"));
                    Ok(None)
                }))
            }
            "artist" => {
                let field = ArtistField::from_key(field).filter(|f| f.refreshable()).ok_or_else(unrefreshable)?;
                let rec = edit::artist_record(self, slug)?;
                started(self.jobs.spawn("refresh", format!("Refresh {} · {}", field.label(), rec.name), |ctx| async move {
                    let services = Services::new(&cfg);
                    let client = release::image_client();
                    ctx.log(format!("▶ {} — refreshing {}…", rec.name, field.label()));
                    let (rec, found) = artist::refresh_artist_field(&cfg, &services, &db, &client, &rec, field, &ctx.picker()).await?;
                    ctx.log(if found { format!("✓ {} → {}", field.label(), field.get(&rec)) } else { format!("– no data for {}", field.label()) });
                    let n = tokio::task::spawn_blocking(move || collection::regenerate(&cfg, &db)).await??;
                    ctx.log(format!("✓ collection.json refreshed ({n} entries)"));
                    Ok(None)
                }))
            }
            other => Err(Error::Invalid(format!("unknown kind {other:?}"))),
        }
    }
}

/// Run a program, streaming its stdout and stderr into the job log; fails on a non-zero exit.
async fn run_process(ctx: &JobCtx, program: &str, args: &[String], dir: &Path) -> anyhow::Result<Option<Value>> {
    use tokio::io::{AsyncBufReadExt, BufReader};
    ctx.log(format!("$ {program} {}", args.join(" ")));
    let mut child = tokio::process::Command::new(program)
        .args(args)
        .current_dir(absolute(dir.to_path_buf()))
        .env("FORCE_COLOR", "0")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| anyhow::anyhow!("couldn't start {program}: {e}"))?;
    let pump = |stream: Option<Box<dyn tokio::io::AsyncRead + Unpin + Send>>, ctx: JobCtx| async move {
        if let Some(s) = stream {
            let mut lines = BufReader::new(s).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if !line.trim().is_empty() {
                    ctx.log(line);
                }
            }
        }
    };
    let out = pump(child.stdout.take().map(|s| Box::new(s) as _), ctx.clone());
    let err = pump(child.stderr.take().map(|s| Box::new(s) as _), ctx.clone());
    let (status, _, _) = tokio::join!(child.wait(), out, err);
    let status = status?;
    if !status.success() {
        anyhow::bail!("{program} exited with {status}");
    }
    Ok(None)
}
