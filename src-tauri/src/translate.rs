//! Fast local translation of recognised on-screen text.
//!
//! Talks to any **local** OpenAI-compatible server (Ollama, LM Studio, llama.cpp `llama-server`)
//! running a small model (e.g. `qwen2.5:1.5b`, `gemma3:1b`). Nothing leaves the machine.
//! Several blocks are translated in one request (numbered lines) and results are memoised, so a
//! sign that stays on screen is translated only once.

use std::collections::HashMap;
use std::time::Duration;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::{AppError, AppResult};

/// Translator settings (part of the app settings).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TranslatorConfig {
    /// `builtin` (offline Marian models inside the app) or `external` (OpenAI-compatible server).
    pub engine: String,
    /// Server root, e.g. `http://127.0.0.1:11434` (Ollama) or `http://127.0.0.1:1234` (LM Studio).
    pub endpoint: String,
    /// Model name.
    pub model: String,
    /// Target language name in English (used in the prompt), e.g. `Russian`.
    pub target_lang: String,
}

impl Default for TranslatorConfig {
    /// Ollama on the default port with a 1.5B Qwen model, translating to Russian.
    fn default() -> Self {
        Self { engine: "builtin".into(), endpoint: "http://127.0.0.1:11434".into(), model: "qwen2.5:1.5b".into(), target_lang: "Russian".into() }
    }
}

/// Translator health for the settings page.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TranslatorStatus {
    /// Server answered.
    pub reachable: bool,
    /// Models reported by the server.
    pub models: Vec<String>,
    /// Configured model is present.
    pub model_found: bool,
    /// Error text when unreachable.
    pub error: Option<String>,
}

/// Translator with memoisation.
pub struct Translator {
    http: reqwest::Client,
    memo: Mutex<HashMap<String, String>>,
}

impl Default for Translator {
    /// Same as [`Translator::new`].
    fn default() -> Self {
        Self::new()
    }
}

/// Human-readable source language name for the prompt.
fn lang_name(code: &str) -> &'static str {
    match code {
        "ja" => "Japanese",
        "en" => "English",
        _ => "the source language",
    }
}

/// Builds chat messages for a batch.
///
/// # Arguments
/// * `texts` – source texts (may contain newlines; they are flattened to ` / `).
/// * `source` – `ja` or `en`.
/// * `target` – target language name.
///
/// # Returns
/// OpenAI `messages` array.
pub fn build_messages(texts: &[String], source: &str, target: &str) -> Value {
    let system = format!(
        "You translate short on-screen text from anime frames (signs, captions, titles, notes) from {} to {}. \
         Translate every numbered line. Keep names, be concise and natural. \
         Answer ONLY with the same numbered lines in the form `N. translation`, nothing else.",
        lang_name(source),
        target
    );
    let user: String = texts.iter().enumerate().map(|(i, t)| format!("{}. {}\n", i + 1, t.replace('\n', " / "))).collect();
    json!([{ "role": "system", "content": system }, { "role": "user", "content": user.trim_end() }])
}

/// Strips `<think>…</think>` blocks that reasoning models may emit.
pub fn strip_thinking(s: &str) -> String {
    let mut out = s.to_owned();
    while let (Some(a), Some(b)) = (out.find("<think>"), out.find("</think>")) {
        if b < a {
            break;
        }
        out.replace_range(a..b + "</think>".len(), "");
    }
    out.trim().to_owned()
}

/// Parses `N. text` lines back into a vector of length `n`.
///
/// # Arguments
/// * `reply` – model output.
/// * `n` – expected number of items.
///
/// # Returns
/// `Some(text)` for every number found; a single unnumbered reply is accepted when `n == 1`.
pub fn parse_numbered(reply: &str, n: usize) -> Vec<Option<String>> {
    let reply = strip_thinking(reply);
    let mut out = vec![None; n];
    for line in reply.lines() {
        let line = line.trim().trim_start_matches(['-', '*', ' ']);
        let digits: String = line.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            continue;
        }
        let rest = line[digits.len()..].trim_start_matches(['.', ')', ':', ' ']).trim();
        if let Ok(i) = digits.parse::<usize>() {
            if (1..=n).contains(&i) && !rest.is_empty() {
                out[i - 1] = Some(rest.replace(" / ", "\n"));
            }
        }
    }
    if n == 1 && out[0].is_none() && !reply.trim().is_empty() {
        out[0] = Some(reply.trim().to_owned());
    }
    out
}

impl Translator {
    /// Creates a translator.
    pub fn new() -> Self {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(30)).build().unwrap_or_else(|_| reqwest::Client::new());
        Self { http, memo: Mutex::new(HashMap::new()) }
    }

    /// Memo key.
    fn key(cfg: &TranslatorConfig, source: &str, text: &str) -> String {
        format!("{}|{}|{}|{}", cfg.model, source, cfg.target_lang, text)
    }

    /// Translates a batch, returning results in the same order.
    ///
    /// How it works: cached items are taken from the memo; the rest go to the model in one
    /// numbered request; any item the model skipped is retried individually once.
    ///
    /// # Arguments
    /// * `cfg` – translator settings.
    /// * `texts` – source texts.
    /// * `source` – `ja` or `en`.
    ///
    /// # Errors
    /// [`AppError::Translate`] when the local server is unreachable or answers with an error.
    pub async fn translate(&self, cfg: &TranslatorConfig, texts: &[String], source: &str) -> AppResult<Vec<String>> {
        let mut out: Vec<Option<String>> = texts.iter().map(|t| self.memo.lock().get(&Self::key(cfg, source, t)).cloned()).collect();
        let pending: Vec<usize> = (0..texts.len()).filter(|i| out[*i].is_none()).collect();
        if !pending.is_empty() {
            let batch: Vec<String> = pending.iter().map(|i| texts[*i].clone()).collect();
            let parsed = parse_numbered(&self.chat(cfg, build_messages(&batch, source, &cfg.target_lang)).await?, batch.len());
            for (&slot, t) in pending.iter().zip(parsed) {
                let t = match t {
                    Some(t) => t,
                    None => {
                        // The model skipped this line in the batch: ask for it alone.
                        let single = vec![texts[slot].clone()];
                        let r = self.chat(cfg, build_messages(&single, source, &cfg.target_lang)).await?;
                        parse_numbered(&r, 1).into_iter().next().flatten().unwrap_or_default()
                    }
                };
                out[slot] = Some(t);
            }
            let mut memo = self.memo.lock();
            if memo.len() > 4000 {
                memo.clear();
            }
            for i in &pending {
                if let Some(t) = &out[*i] {
                    memo.insert(Self::key(cfg, source, &texts[*i]), t.clone());
                }
            }
        }
        Ok(out.into_iter().map(Option::unwrap_or_default).collect())
    }

    /// One chat completion call.
    async fn chat(&self, cfg: &TranslatorConfig, messages: Value) -> AppResult<String> {
        let url = format!("{}/v1/chat/completions", cfg.endpoint.trim_end_matches('/'));
        let body = json!({ "model": cfg.model, "messages": messages, "temperature": 0, "stream": false, "max_tokens": 512 });
        let res = self.http.post(&url).json(&body).send().await.map_err(|e| AppError::Translate(format!("локальная модель недоступна ({e})")))?;
        let status = res.status();
        let v: Value = res.json().await.map_err(|e| AppError::Translate(e.to_string()))?;
        if !status.is_success() {
            let msg = v.pointer("/error/message").and_then(Value::as_str).unwrap_or("ошибка сервера модели");
            return Err(AppError::Translate(format!("{status}: {msg}")));
        }
        v.pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| AppError::Translate("пустой ответ модели".into()))
    }

    /// Checks the server and lists its models.
    ///
    /// # Arguments
    /// * `cfg` – settings to test.
    pub async fn status(&self, cfg: &TranslatorConfig) -> TranslatorStatus {
        let url = format!("{}/v1/models", cfg.endpoint.trim_end_matches('/'));
        match self.http.get(&url).timeout(Duration::from_secs(3)).send().await {
            Ok(r) => {
                let v: Value = r.json().await.unwrap_or(Value::Null);
                let models: Vec<String> = v
                    .get("data")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_owned)).collect())
                    .unwrap_or_default();
                let model_found = models.iter().any(|m| m == &cfg.model || m.starts_with(&format!("{}:", cfg.model)));
                TranslatorStatus { reachable: true, models, model_found, error: None }
            }
            Err(e) => TranslatorStatus { reachable: false, models: vec![], model_found: false, error: Some(e.to_string()) },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::{get, post};
    use axum::Json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn prompt_numbers_lines_and_flattens_newlines() {
        let m = build_messages(&["つづく".into(), "次回\n予告".into()], "ja", "Russian");
        let user = m[1]["content"].as_str().unwrap_or_default();
        assert_eq!(user, "1. つづく\n2. 次回 / 予告");
        assert!(m[0]["content"].as_str().unwrap_or_default().contains("Japanese to Russian"));
    }

    #[test]
    fn parses_numbered_replies() {
        let r = parse_numbered("<think>hmm</think>\n1. Продолжение следует\n2) Анонс / следующей серии\nextra", 3);
        assert_eq!(r[0].as_deref(), Some("Продолжение следует"));
        assert_eq!(r[1].as_deref(), Some("Анонс\nследующей серии"));
        assert_eq!(r[2], None);
        assert_eq!(parse_numbered("Просто перевод", 1)[0].as_deref(), Some("Просто перевод"));
    }

    #[tokio::test]
    async fn translates_batches_and_memoises() {
        let calls = Arc::new(AtomicUsize::new(0));
        let c2 = calls.clone();
        let app = axum::Router::new()
            .route(
                "/v1/chat/completions",
                post(move |Json(body): Json<Value>| {
                    let c = c2.clone();
                    async move {
                        c.fetch_add(1, Ordering::SeqCst);
                        let user = body["messages"][1]["content"].as_str().unwrap_or_default().to_owned();
                        let reply: String = user.lines().map(|l| format!("{} [ru]\n", l)).collect();
                        Json(json!({"choices":[{"message":{"content": reply}}]}))
                    }
                }),
            )
            .route("/v1/models", get(|| async { Json(json!({"data":[{"id":"qwen2.5:1.5b"}]})) }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let cfg = TranslatorConfig { endpoint: format!("http://{addr}"), ..Default::default() };
        let t = Translator::new();
        let r = t.translate(&cfg, &["a".into(), "b".into()], "en").await.expect("tr");
        assert_eq!(r, vec!["a [ru]".to_string(), "b [ru]".to_string()]);
        let r = t.translate(&cfg, &["b".into()], "en").await.expect("tr");
        assert_eq!(r, vec!["b [ru]".to_string()]);
        assert_eq!(calls.load(Ordering::SeqCst), 1, "second call served from memo");
        let s = t.status(&cfg).await;
        assert!(s.reachable && s.model_found);
        let bad = t.status(&TranslatorConfig { endpoint: "http://127.0.0.1:1".into(), ..Default::default() }).await;
        assert!(!bad.reachable);
    }
}
