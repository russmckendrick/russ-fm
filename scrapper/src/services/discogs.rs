//! Every Discogs API endpoint goes through `DiscogsService::get` for token auth,
//! pacing and retries. This includes catalogue search and artist listings.

use std::time::Duration;

use reqwest::header::{HeaderMap, AUTHORIZATION, RETRY_AFTER};
use serde_json::Value;
use tokio::sync::Mutex;
use tokio::time::{sleep_until, Instant};

use super::http::{build_client, with_retry, ServiceError, ServiceResult};
use crate::config::Config;

const BASE: &str = "https://api.discogs.com";
const USER_AGENT: &str = "MusicCollectionManager/1.0";
const REQUEST_INTERVAL: Duration = Duration::from_secs(1);
const RATE_WINDOW: Duration = Duration::from_secs(60);

// Each web job constructs its own Services. Share the 60/min budget and any server
// cooldown across jobs, without allowing a fresh burst every time a job starts.
static NEXT_REQUEST: Mutex<Option<Instant>> = Mutex::const_new(None);

fn rate_limit_delay(status: u16, headers: &HeaderMap) -> Option<Duration> {
    let exhausted = headers.get("x-discogs-ratelimit-remaining").is_some_and(|v| v == "0");
    let retry_after = headers.get(RETRY_AFTER);
    if status != 429 && !exhausted && !(matches!(status, 401 | 403) && retry_after.is_some()) {
        return None;
    }
    let delay = retry_after.and_then(|v| v.to_str().ok()).and_then(|s| {
        if let Ok(seconds) = s.parse::<u32>() {
            return Some(Duration::from_secs(u64::from(seconds)));
        }
        let date = chrono::DateTime::parse_from_rfc2822(s).ok()?;
        date.signed_duration_since(chrono::Utc::now()).to_std().ok()
    });
    Some(delay.unwrap_or(RATE_WINDOW).max(REQUEST_INTERVAL))
}

#[derive(Clone)]
pub struct DiscogsService {
    client: reqwest::Client,
    base: String,
    token: String,
    pub username: String,
    retries: u32,
    retry_delay: Duration,
}

impl DiscogsService {
    pub fn new(cfg: &Config) -> Self {
        Self {
            client: build_client(USER_AGENT),
            base: BASE.into(),
            token: cfg.discogs.access_token.trim().to_owned(),
            username: cfg.discogs.username.clone(),
            retries: cfg.processing.retry_attempts,
            retry_delay: Duration::from_secs(cfg.processing.retry_delay),
        }
    }

    pub fn is_configured(&self) -> bool {
        !self.token.is_empty()
    }

    async fn get(&self, path: &str, query: &[(&str, String)]) -> ServiceResult<Value> {
        if self.token.is_empty() {
            return Err(ServiceError::Auth("set discogs.access_token or DISCOGS_ACCESS_TOKEN".into()));
        }
        let url = format!("{}{path}", self.base);
        with_retry(self.retries, self.retry_delay, || async {
            // Hold the slot until the headers arrive so queued jobs see any new cooldown.
            let mut next = NEXT_REQUEST.lock().await;
            if let Some(deadline) = *next {
                sleep_until(deadline).await;
            }
            *next = Some(Instant::now() + REQUEST_INTERVAL);
            let resp = self.client
                .get(&url)
                .query(query)
                .header(AUTHORIZATION, format!("Discogs token={}", self.token))
                .send()
                .await?;
            let status = resp.status().as_u16();
            if let Some(delay) = rate_limit_delay(status, resp.headers()) {
                *next = Some(Instant::now() + delay);
                tracing::warn!("Discogs quota reached (HTTP {status}). Pausing Discogs requests for {delay:?}.");
                if matches!(status, 401 | 403 | 429) {
                    return Err(ServiceError::RateLimited);
                }
            }
            drop(next);
            match status {
                200 => Ok(resp.json::<Value>().await?),
                401 | 403 => Err(ServiceError::Auth(format!(
                    "Discogs denied access to {path} (HTTP {status}). Check discogs.access_token or DISCOGS_ACCESS_TOKEN."
                ))),
                404 => Err(ServiceError::NotFound),
                s => Err(ServiceError::Unexpected(format!("discogs status {s}"))),
            }
        })
        .await
    }

    /// Validate the token against the same data endpoint used by collection runs.
    pub async fn health_check(&self) -> ServiceResult<String> {
        if self.username.is_empty() {
            // Fall back to a token-authorized resource fetch.
            self.get("/releases/1", &[]).await?;
            return Ok("token accepted".into());
        }
        let path = format!("/users/{}/collection/folders/0/releases", self.username);
        let v = self
            .get(&path, &[("per_page", "1".into()), ("page", "1".into())])
            .await?;
        let total = v
            .get("pagination")
            .and_then(|p| p.get("items"))
            .and_then(|i| i.as_i64())
            .unwrap_or(0);
        Ok(format!("authenticated as {} ({total} items)", self.username))
    }

    /// Fetch full release details by Discogs release ID.
    pub async fn get_release(&self, release_id: &str) -> ServiceResult<Value> {
        self.get(&format!("/releases/{release_id}"), &[]).await
    }

    /// Fetch artist details by Discogs artist ID.
    pub async fn get_artist(&self, artist_id: &str) -> ServiceResult<Value> {
        self.get(&format!("/artists/{artist_id}"), &[]).await
    }

    /// Search releases by free-text query.
    pub async fn search_release(&self, query: &str) -> ServiceResult<Value> {
        self.get(
            "/database/search",
            &[("q", query.to_string()), ("type", "release".into()), ("per_page", "10".into())],
        )
        .await
    }

    /// Search masters by artist and release title (boxset member discovery).
    pub async fn search_masters(&self, artist: &str, title: &str, limit: u32) -> ServiceResult<Value> {
        self.get(
            "/database/search",
            &[
                ("artist", artist.to_string()),
                ("release_title", title.to_string()),
                ("type", "master".into()),
                ("per_page", limit.min(100).to_string()),
            ],
        )
        .await
    }

    /// Releases carrying a barcode (any identifier Discogs indexes as `barcode`, which includes
    /// matrix/runout text).
    pub async fn search_barcode(&self, barcode: &str) -> ServiceResult<Value> {
        self.get(
            "/database/search",
            &[("barcode", barcode.to_string()), ("type", "release".into()), ("per_page", "50".into())],
        )
        .await
    }

    /// Releases by artist and release title (every format and version); an empty `artist`
    /// searches by title alone.
    pub async fn search_releases(&self, artist: &str, title: &str, limit: u32) -> ServiceResult<Value> {
        let mut query = vec![
            ("release_title", title.to_string()),
            ("type", "release".into()),
            ("per_page", limit.min(100).to_string()),
        ];
        if !artist.trim().is_empty() {
            query.push(("artist", artist.to_string()));
        }
        self.get("/database/search", &query).await
    }

    /// Every version (release) of a master, one page of up to 100.
    pub async fn master_versions(&self, master_id: &str) -> ServiceResult<Value> {
        self.get(&format!("/masters/{master_id}/versions"), &[("per_page", "100".into())]).await
    }

    /// Fetch a master with the personal token.
    pub async fn master(&self, master_id: &str) -> ServiceResult<Value> {
        self.get(&format!("/masters/{master_id}"), &[]).await
    }

    /// The original release year of a master (see [`Self::master_year_of`]).
    pub async fn master_year(&self, master_id: &str) -> ServiceResult<Option<i64>> {
        Ok(Self::master_year_of(&self.master(master_id).await?))
    }

    /// A master's `year`, which Discogs sets to 0 when unknown (→ `None`).
    pub fn master_year_of(master: &Value) -> Option<i64> {
        master.get("year").and_then(|y| y.as_i64()).filter(|y| *y > 0)
    }

    /// A release's `master_id` (a number on the wire; 0 or absent = no master).
    pub fn master_id_of(release: &Value) -> Option<String> {
        match release.get("master_id")? {
            Value::Number(n) => n.as_i64().filter(|i| *i > 0).map(|i| i.to_string()),
            Value::String(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty() && s != "0"),
            _ => None,
        }
    }

    /// Fetch a master by ID to resolve its `main_release`.
    pub async fn get_master(&self, master_id: &str) -> ServiceResult<Value> {
        self.master(master_id).await
    }

    /// Main-role masters credited to an artist, oldest first (up to ten pages).
    pub async fn artist_masters(&self, artist_id: &str) -> ServiceResult<Vec<Value>> {
        self.artist_masters_until(artist_id, |_| false).await
    }

    /// Stop at a page boundary once the caller has all the masters it needs.
    pub(crate) async fn artist_masters_until(
        &self,
        artist_id: &str,
        complete: impl Fn(&[Value]) -> bool,
    ) -> ServiceResult<Vec<Value>> {
        let mut out = Vec::new();
        let mut page = 1u32;
        loop {
            let v = self
                .get(
                    &format!("/artists/{artist_id}/releases"),
                    &[("per_page", "100".into()), ("page", page.to_string())],
                )
                .await?;
            if let Some(rows) = v.get("releases").and_then(|r| r.as_array()) {
                out.extend(
                    rows.iter()
                        .filter(|r| {
                            r.get("type").and_then(|t| t.as_str()) == Some("master")
                                && r.get("role").and_then(|x| x.as_str()) == Some("Main")
                        })
                        .cloned(),
                );
            }
            let pages = v
                .get("pagination")
                .and_then(|p| p.get("pages"))
                .and_then(|p| p.as_u64())
                .unwrap_or(1);
            if u64::from(page) >= pages || page >= 10 || complete(&out) {
                break;
            }
            page += 1;
        }
        out.sort_by_key(|r| r.get("year").and_then(|y| y.as_i64()).unwrap_or(i64::MAX));
        Ok(out)
    }

    /// Search artists by name.
    pub async fn search_artist(&self, name: &str, limit: u32) -> ServiceResult<Value> {
        self.get(
            "/database/search",
            &[
                ("q", name.to_string()),
                ("type", "artist".into()),
                ("per_page", limit.min(100).to_string()),
            ],
        )
        .await
    }

    /// Fetch the user's full collection (folder 0), paginated, newest first. Returns the raw
    /// release entries (each has top-level `id` = release id, `instance_id`, `date_added`, etc.).
    pub async fn get_user_collection(&self, username: &str) -> ServiceResult<Vec<Value>> {
        let mut out = Vec::new();
        let mut page = 1u32;
        loop {
            let (releases, pages) = self.get_user_collection_page(username, page).await?;
            out.extend(releases);
            if page >= pages {
                break;
            }
            page += 1;
        }
        Ok(out)
    }

    /// One page (100 releases, newest added first) of the user's collection, plus the total
    /// page count.
    pub async fn get_user_collection_page(&self, username: &str, page: u32) -> ServiceResult<(Vec<Value>, u32)> {
        let path = format!("/users/{username}/collection/folders/0/releases");
        let v = self
            .get(
                &path,
                &[
                    ("page", page.to_string()),
                    ("per_page", "100".into()),
                    ("sort", "added".into()),
                    ("sort_order", "desc".into()),
                ],
            )
            .await?;
        let releases = v.get("releases").and_then(|r| r.as_array()).cloned().unwrap_or_default();
        let pages = v
            .get("pagination")
            .and_then(|p| p.get("pages"))
            .and_then(|p| p.as_u64())
            .unwrap_or(1) as u32;
        Ok((releases, pages))
    }

    /// Look up when a release was added to the user's collection (`date_added`), if present.
    pub async fn collection_date_added(&self, username: &str, release_id: &str) -> Option<String> {
        let path = format!("/users/{username}/collection/releases/{release_id}");
        let v = self.get(&path, &[]).await.ok()?;
        v.get("releases")
            .and_then(|r| r.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.get("date_added"))
            .and_then(|d| d.as_str())
            .map(String::from)
    }

    /// The full `videos[]` objects (uri, title, description, duration, embed) of a release or
    /// master payload — what `raw_data.discogs.videos` / `master_videos` store for tv.json.
    pub fn videos_of(payload: &Value) -> Value {
        payload.get("videos").filter(|v| v.is_array()).cloned().unwrap_or_else(|| Value::Array(Vec::new()))
    }

    /// Extract YouTube/video URIs from a release payload (`videos[].uri`).
    pub fn extract_video_uris(release: &Value) -> Vec<String> {
        release
            .get("videos")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|vid| vid.get("uri").and_then(|u| u.as_str()).map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{http::StatusCode, routing::get, Json, Router};
    use serde_json::json;

    #[test]
    fn access_denied_requires_quota_evidence_before_waiting() {
        let mut headers = HeaderMap::new();
        headers.insert("x-discogs-ratelimit-remaining", "14".parse().unwrap());
        assert_eq!(rate_limit_delay(401, &headers), None);
        assert_eq!(rate_limit_delay(403, &headers), None);
        headers.insert(RETRY_AFTER, "17".parse().unwrap());
        assert_eq!(rate_limit_delay(403, &headers), Some(Duration::from_secs(17)));
    }

    #[test]
    fn exhausted_quota_protects_the_next_request_even_after_success() {
        let mut headers = HeaderMap::new();
        assert_eq!(rate_limit_delay(429, &headers), Some(RATE_WINDOW));
        headers.insert("x-discogs-ratelimit-remaining", "0".parse().unwrap());
        assert_eq!(rate_limit_delay(200, &headers), Some(RATE_WINDOW));
        assert_eq!(rate_limit_delay(401, &headers), Some(RATE_WINDOW));
        headers.insert(RETRY_AFTER, "9".parse().unwrap());
        assert_eq!(rate_limit_delay(429, &headers), Some(Duration::from_secs(9)));
    }

    async fn local_service(app: Router) -> DiscogsService {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut cfg = Config::default();
        cfg.discogs.access_token = "test-token".into();
        cfg.processing.retry_delay = 0;
        DiscogsService { base, ..DiscogsService::new(&cfg) }
    }

    #[tokio::test]
    async fn catalogue_lookups_send_the_token_and_do_not_retry_an_auth_failure() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let app = Router::new().fallback(move |headers: HeaderMap| {
            tx.send(headers.get(AUTHORIZATION).cloned()).unwrap();
            async { StatusCode::UNAUTHORIZED }
        });
        let service = local_service(app).await;
        let listing = service.artist_masters("251595").await;
        let search = service.search_masters("Iron Maiden", "Killers", 10).await;
        let master = service.master("14360").await;
        assert!(matches!(listing, Err(ServiceError::Auth(_))));
        assert!(matches!(search, Err(ServiceError::Auth(_))));
        assert!(matches!(master, Err(ServiceError::Auth(_))));
        for _ in 0..3 {
            assert_eq!(rx.try_recv().unwrap().unwrap(), "Discogs token=test-token");
        }
        assert!(rx.try_recv().is_err(), "retried a non-transient 401");
    }

    #[tokio::test]
    async fn throttled_listing_retries_the_same_page_then_stops_when_complete() {
        use axum::response::IntoResponse;
        let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = requests.clone();
        let app = Router::new().route("/artists/251595/releases", get(move |uri: axum::http::Uri| {
            let mut records = log.lock().unwrap();
            records.push((uri, Instant::now()));
            let first = records.len() == 1;
            async move {
                if first {
                    return (StatusCode::TOO_MANY_REQUESTS, [(RETRY_AFTER, "2")]).into_response();
                }
                Json(json!({
                    "pagination": {"pages": 34},
                    "releases": [{"type": "master", "role": "Main", "title": "Killers", "main_release": 1538759}]
                })).into_response()
            }
        }));
        let service = local_service(app).await;
        let rows = service.artist_masters_until("251595", |rows| !rows.is_empty()).await.unwrap();
        assert_eq!(rows[0]["main_release"], 1538759);
        let records = requests.lock().unwrap();
        assert_eq!(records.len(), 2, "fetched another page after matching");
        assert_eq!(records[0].0, records[1].0);
        assert!(records[1].1 - records[0].1 >= Duration::from_secs(2));
    }

    #[test]
    fn master_id_of_reads_numbers_and_strings_and_ignores_zero() {
        assert_eq!(DiscogsService::master_id_of(&json!({ "master_id": 48660 })), Some("48660".into()));
        assert_eq!(DiscogsService::master_id_of(&json!({ "master_id": "48660" })), Some("48660".into()));
        assert_eq!(DiscogsService::master_id_of(&json!({ "master_id": 0 })), None);
        assert_eq!(DiscogsService::master_id_of(&json!({ "master_id": null })), None);
        assert_eq!(DiscogsService::master_id_of(&json!({})), None);
    }
}
