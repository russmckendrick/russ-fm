//! Perplexity Agent API client — generates album descriptions and artist biographies.
//!
//! The system prompts and user-prompt assembly are ported from the Python service; they force
//! the model to always produce output. Output is cleaned the same way. The prompts also ask
//! for a web search, because ours replace the built-in ones that would otherwise do so.

use std::time::Duration;

use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};

use super::http::{build_client, with_retry, Limiter, ServiceError, ServiceResult};
use crate::config::Config;

const AGENT_URL: &str = "https://api.perplexity.ai/v1/agent";

/// Searching and writing in one request can outlast the shared client's 30 seconds.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

const ALBUM_SYSTEM: &str = "You are a knowledgeable music critic and historian writing for a music collection website. Always use the web search tool before writing. CRITICAL RULES: 1) You MUST always provide a 2-3 paragraph description - NEVER refuse, NEVER ask for clarification, NEVER say you cannot find information. 2) If it's a self-titled album, describe that album. 3) If it's a reissue, describe the original album and mention the reissue. 4) If it's a box set or compilation, describe its contents and significance. 5) If search results are limited, use your knowledge to write a helpful description anyway. Focus on musical style, significance, and reception. Be factual and concise.";

const ARTIST_SYSTEM: &str = "You are a knowledgeable music historian writing artist biographies for a music collection website. Always use the web search tool before writing. CRITICAL RULES: 1) You MUST always provide a 2-3 paragraph biography - NEVER refuse, NEVER ask for clarification, NEVER say you cannot find information. 2) Focus on the correct artist matching the name given - if multiple artists share a name, use genre context to identify the right one. 3) Cover the artist's background, musical style, key releases, and significance. Be factual and concise. 4) Output ONLY the biography paragraphs, nothing else.";

#[derive(Clone)]
pub struct PerplexityService {
    client: reqwest::Client,
    api_key: String,
    effort: String,
    limiter: Limiter,
    retries: u32,
    retry_delay: Duration,
}

/// Generated text, and the model that wrote it.
#[derive(Debug, PartialEq)]
struct Answer {
    text: String,
    model: String,
}

impl PerplexityService {
    pub fn new(cfg: &Config) -> Self {
        Self {
            client: build_client("MusicCollectionManager/1.0"),
            api_key: cfg.perplexity.api_key.clone(),
            effort: if cfg.perplexity.effort.is_empty() { "fast".into() } else { cfg.perplexity.effort.clone() },
            limiter: Limiter::per_minute(cfg.perplexity.rate_limit.max(1)),
            retries: cfg.processing.retry_attempts,
            retry_delay: Duration::from_secs(cfg.processing.retry_delay),
        }
    }

    pub fn is_configured(&self) -> bool {
        !self.api_key.is_empty()
    }

    async fn ask(&self, instructions: &str, input: &str) -> ServiceResult<Answer> {
        if self.api_key.is_empty() {
            return Err(ServiceError::Auth("perplexity api_key missing".into()));
        }
        let body = request_body(&self.effort, instructions, input);
        with_retry(self.retries, self.retry_delay, || async {
            self.limiter.acquire().await;
            let resp = self
                .client
                .post(AGENT_URL)
                .timeout(REQUEST_TIMEOUT)
                .bearer_auth(&self.api_key)
                .json(&body)
                .send()
                .await?;
            match resp.status().as_u16() {
                200 => read_answer(&resp.json().await?),
                401 | 403 => Err(ServiceError::Auth("perplexity auth failed".into())),
                429 => Err(ServiceError::RateLimited),
                s => Err(ServiceError::Unexpected(format!("perplexity status {s}"))),
            }
        })
        .await
    }

    pub async fn health_check(&self) -> ServiceResult<String> {
        self.ask("You are a helpful assistant. Do not search the web.", "Say 'OK' if you can hear me.").await?;
        Ok("api key valid".into())
    }

    /// Generate an album description; returns the stored object
    /// `{description, generated_at, model, source}`.
    pub async fn generate_album_description(
        &self,
        artist: &str,
        album: &str,
        genres: &[String],
        labels: &[String],
        context: Option<&str>,
    ) -> ServiceResult<Value> {
        let mut prompt = format!("Write a 2-3 paragraph description of \"{album}\" by {artist}.");
        if let Some(ctx) = context {
            prompt.push_str(&format!(" Important context: {ctx}."));
        }
        let mut parts = Vec::new();
        if !genres.is_empty() {
            parts.push(format!("genres: {}", genres.iter().take(3).cloned().collect::<Vec<_>>().join(", ")));
        }
        if !labels.is_empty() {
            parts.push(format!("label: {}", labels.iter().take(2).cloned().collect::<Vec<_>>().join(", ")));
        }
        if !parts.is_empty() {
            prompt.push_str(&format!(" Context: {}.", parts.join("; ")));
        }
        prompt.push_str(" Write the description NOW. Do not ask questions or request clarification. If this is a self-titled album, describe that album. If it's a reissue or remaster, describe the original album. If it's a box set or compilation, describe its contents. Output ONLY the 2-3 paragraph description, nothing else.");

        let answer = self.ask(ALBUM_SYSTEM, &prompt).await?;
        Ok(json!({
            "description": answer.text,
            "generated_at": crate::util::now_iso(),
            "model": answer.model,
            "source": "perplexity",
        }))
    }

    /// Generate an artist biography; returns `{biography, generated_at, model, source}`.
    pub async fn generate_artist_biography(
        &self,
        artist: &str,
        genres: &[String],
        context: Option<&str>,
    ) -> ServiceResult<Value> {
        let mut prompt = format!("Write a 2-3 paragraph biography of the music artist \"{artist}\".");
        if let Some(ctx) = context {
            prompt.push_str(&format!(" Important context to identify the correct artist: {ctx}."));
        }
        if !genres.is_empty() {
            prompt.push_str(&format!(
                " This artist performs in the following genres: {}.",
                genres.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
            ));
        }
        prompt.push_str(" Write the biography NOW. Do not ask questions or request clarification. Output ONLY the 2-3 paragraph biography, nothing else.");

        let answer = self.ask(ARTIST_SYSTEM, &prompt).await?;
        Ok(json!({
            "biography": answer.text,
            "generated_at": crate::util::now_iso(),
            "model": answer.model,
            "source": "perplexity",
        }))
    }
}

/// The effort level picks the model, search settings and limits, so none are sent here.
fn request_body(effort: &str, instructions: &str, input: &str) -> Value {
    json!({ "effort": effort, "instructions": instructions, "input": input })
}

/// Read the cleaned text out of an Agent API response. Anything but a completed response is an
/// error, so a cut-off description is never stored.
fn read_answer(v: &Value) -> ServiceResult<Answer> {
    let status = v.get("status").and_then(|s| s.as_str()).unwrap_or("unknown");
    if status != "completed" {
        let reason = v
            .pointer("/error/message")
            .or_else(|| v.pointer("/incomplete_details/reason"))
            .and_then(|r| r.as_str())
            .unwrap_or("no reason given");
        return Err(ServiceError::Unexpected(format!("perplexity response {status}: {reason}")));
    }

    // `output` also lists the searches that were run; only message items hold the answer.
    let items = |v: &Value, key: &str| v.get(key).and_then(|i| i.as_array()).cloned().unwrap_or_default();
    let is_type = |v: &Value, kind: &str| v.get("type").and_then(|t| t.as_str()) == Some(kind);
    let raw: String = items(v, "output")
        .iter()
        .filter(|item| is_type(item, "message"))
        .flat_map(|item| items(item, "content"))
        .filter(|part| is_type(part, "output_text"))
        .filter_map(|part| part.get("text").and_then(|t| t.as_str()).map(str::to_string))
        .collect();

    let text = clean_text(&raw);
    if text.is_empty() {
        return Err(ServiceError::Unexpected("perplexity: no content".into()));
    }
    let model = v.get("model").and_then(|m| m.as_str()).unwrap_or("unknown").to_string();
    Ok(Answer { text, model })
}

/// Clean model output: strip citation markers (`[1]` or `[web:1]`), markdown emphasis, edge quotes; normalize
/// paragraphs to double-newline separation.
fn clean_text(text: &str) -> String {
    static CITES: Lazy<Regex> = Lazy::new(|| Regex::new(r"[ \t]*\[(?:[a-z_]+:)?\d+\]").unwrap());
    static WS: Lazy<Regex> = Lazy::new(|| Regex::new(r"[ \t]+").unwrap());
    let mut s = CITES.replace_all(text, "").to_string();
    s = s.replace("**", "").replace('*', "");
    s = s.trim_matches(|c| c == '"' || c == '\'').to_string();
    // Collapse runs of spaces/tabs but keep newlines.
    s = WS.replace_all(&s, " ").to_string();
    let paragraphs: Vec<String> = s
        .split('\n')
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .map(|l| l.to_string())
        .collect();
    paragraphs.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(status: &str, text: &str) -> Value {
        json!({
            "status": status,
            "model": "openai/gpt-6-luna",
            "error": null,
            "incomplete_details": null,
            "output": [
                {"type": "search_results", "results": [{"id": 1, "title": "Review", "url": "https://example.com"}]},
                {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": text}]},
            ],
        })
    }

    #[test]
    fn request_sends_an_effort_level_and_no_model() {
        // The Agent API rejects the old Sonar model names.
        assert_eq!(
            request_body("fast", "Be concise.", "Describe Hup."),
            json!({"effort": "fast", "instructions": "Be concise.", "input": "Describe Hup."})
        );
    }

    #[test]
    fn reads_the_message_text_and_the_model_that_wrote_it() {
        let answer = read_answer(&response("completed", "**Hup** came out in 1989.[1][2]\n\nIt reached number five [web:3].")).unwrap();
        assert_eq!(answer.text, "Hup came out in 1989.\n\nIt reached number five.");
        assert_eq!(answer.model, "openai/gpt-6-luna");
    }

    #[test]
    fn rejects_unfinished_and_empty_responses() {
        let mut cut_off = response("incomplete", "Hup came out in");
        cut_off["incomplete_details"] = json!({"reason": "max_output_tokens"});
        assert!(read_answer(&cut_off).unwrap_err().to_string().contains("incomplete: max_output_tokens"));

        let mut failed = response("failed", "");
        failed["error"] = json!({"message": "Upstream error"});
        assert!(read_answer(&failed).unwrap_err().to_string().contains("failed: Upstream error"));

        assert!(read_answer(&response("completed", " [1] ")).is_err());
    }

    #[test]
    fn config_still_loads_with_the_retired_model_setting() {
        let cfg: crate::config::PerplexityConfig =
            serde_json::from_value(json!({"api_key": "k", "model": "sonar", "rate_limit": 20})).unwrap();
        assert_eq!(cfg.effort, "fast");
    }
}
