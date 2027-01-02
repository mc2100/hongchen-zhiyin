//! Online translation and phonetic providers against an OpenAI-compatible
//! chat-completions endpoint.
//!
//! The architecture is provider-agnostic: the endpoint URL, API key, model,
//! target language, timeout and retry count are all configured in
//! [`ApiConfig`]. Adding another online channel means implementing
//! [`crate::enrich::Translator`] / [`crate::enrich::Phoneticizer`] the same
//! way; the service picks the provider from settings.
//!
//! Every network call goes through the shared `jiyin-net` agent (its keep-alive
//! connection pool and user agent). The call itself is synchronous and must be
//! invoked from a worker thread by the service; the UI thread never blocks on
//! it. Failures degrade to an empty result: malformed JSON, wrong status codes,
//! timeouts and retries exhausted all return `Err`/`empty`, never a panic.

use crate::enrich::{EnrichContext, PhoneticToken, Phoneticizer, Translator};
use serde_json::Value;
use std::io::Read;
use std::time::Duration;

/// Hard ceiling on a single response body: lyric enrichment answers are a
/// few KiB at most.
const MAX_RESPONSE_BYTES: u64 = 1 << 20;

/// Online provider configuration, mirrored one-to-one from the app's settings
/// block. All string fields are free-form; blank values mean "unset".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiConfig {
    /// Base URL of the OpenAI-compatible service, e.g. `https://api.example.com/v1`.
    pub base_url: String,
    /// Bearer API key. Blank sends no `Authorization` header (local gateways).
    pub api_key: String,
    /// Model name sent to the endpoint.
    pub model: String,
    /// Target language tag or name, e.g. `zh`, `en`, `日语`.
    pub target_language: String,
    /// Per-request timeout in milliseconds.
    pub timeout_ms: u64,
    /// Extra retries after the first attempt (0 = single attempt).
    pub retries: u8,
}

impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            base_url: String::new(),
            api_key: String::new(),
            model: String::new(),
            target_language: String::new(),
            timeout_ms: 8000,
            retries: 1,
        }
    }
}

impl ApiConfig {
    /// A provider is usable only when an endpoint is configured. A blank URL
    /// means the online channel is off even if the other fields are set.
    pub fn is_configured(&self) -> bool {
        !self.base_url.trim().is_empty()
    }

    /// Builds the full chat-completions endpoint URL from the base URL.
    ///
    /// A base URL ending in `/chat/completions` is used as-is; otherwise the
    /// completions path is appended, tolerating a trailing slash.
    pub fn endpoint(base_url: &str) -> String {
        let trimmed = base_url.trim().trim_end_matches('/');
        if trimmed.ends_with("/chat/completions") {
            trimmed.to_string()
        } else {
            format!("{trimmed}/chat/completions")
        }
    }

    fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms.clamp(500, 60_000))
    }
}

/// Online lyric translator.
pub struct ApiTranslator {
    config: ApiConfig,
}

impl ApiTranslator {
    pub fn new(config: ApiConfig) -> Self {
        Self { config }
    }
}

impl Translator for ApiTranslator {
    fn name(&self) -> &str {
        "api"
    }

    fn translate(
        &self,
        lines: &[String],
        target_language: &str,
        ctx: &EnrichContext,
    ) -> Result<Vec<String>, String> {
        if !self.config.is_configured() || lines.is_empty() {
            return Ok(Vec::new());
        }
        let target = if target_language.is_empty() {
            self.config.target_language.as_str()
        } else {
            target_language
        };
        let instruction = if target.is_empty() {
            "Translate every input line into the listener's language. Keep the line order and the number of lines identical. Output only the translation, one line per input line: no numbering, no punctuation notes, no commentary."
                .to_string()
        } else {
            format!(
                "Translate every input line into {target}. Keep the line order and the number of lines identical. Output only the translation, one line per input line: no numbering, no punctuation notes, no commentary."
            )
        };
        let body = completion_body(&self.config.model, &instruction, &lines.join("\n"), ctx);
        let content = post_with_retries(&self.config, body)?;
        let answer = content
            .as_str()
            .ok_or_else(|| "response has no text content".to_string())?;
        let translated: Vec<String> = answer
            .split('\n')
            .map(|line| line.trim().trim_start_matches('-').trim().to_string())
            .collect();
        if translated.len() != lines.len() {
            return Err(format!(
                "api translator returned {} lines for {} lyric lines",
                translated.len(),
                lines.len()
            ));
        }
        Ok(translated)
    }
}

/// Online phonetic reader.
pub struct ApiPhoneticizer {
    config: ApiConfig,
}

impl ApiPhoneticizer {
    pub fn new(config: ApiConfig) -> Self {
        Self { config }
    }
}

impl Phoneticizer for ApiPhoneticizer {
    fn name(&self) -> &str {
        "api"
    }

    fn phoneticize(&self, text: &str, ctx: &EnrichContext) -> Result<Vec<PhoneticToken>, String> {
        if !self.config.is_configured() || text.trim().is_empty() {
            return Ok(Vec::new());
        }
        let scheme = self.config.target_language.clone();
        let instruction = format!(
            "For the input lyric, output the ruby reading ({}): one reading per character or word, separated by ' | '. Keep the original order. Output nothing else.",
            if scheme.is_empty() { "pinyin or romaji" } else { &scheme }
        );
        let body = completion_body(&self.config.model, &instruction, text, ctx);
        let content = post_with_retries(&self.config, body)?;
        let answer = content.as_str().unwrap_or_default();
        let readings: Vec<&str> = answer
            .split('|')
            .map(|part| part.trim())
            .filter(|part| !part.is_empty())
            .collect();
        // Align readings back onto the original tokens: CJK/kana one token each,
        // latin grouped. If counts disagree, keep original tokens with empty
        // readings rather than misaligning the ruby row.
        let original = split_original_tokens(text);
        if readings.len() == original.len() {
            Ok(original
                .into_iter()
                .zip(readings)
                .map(|(text, reading)| PhoneticToken { text, reading: reading.to_string() })
                .collect())
        } else {
            Ok(original
                .into_iter()
                .map(|text| PhoneticToken { text, reading: String::new() })
                .collect())
        }
    }
}

/// Splits the original text into alignment units: one CJK/kana character per
/// token, latin/digit runs grouped, whitespace skipped.
fn split_original_tokens(text: &str) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut latin: String = String::new();
    let flush = |run: &mut String, tokens: &mut Vec<String>| {
        if !run.is_empty() {
            tokens.push(std::mem::take(run));
        }
    };
    for ch in text.chars() {
        if ch.is_whitespace() {
            flush(&mut latin, &mut tokens);
        } else if is_unit_char(ch) {
            flush(&mut latin, &mut tokens);
            tokens.push(ch.to_string());
        } else {
            latin.push(ch);
        }
    }
    flush(&mut latin, &mut tokens);
    tokens
}

fn is_unit_char(ch: char) -> bool {
    matches!(ch as u32,
        0x3040..=0x309F | 0x30A0..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF
        | 0xF900..=0xFAFF)
}

fn completion_body(model: &str, instruction: &str, input: &str, ctx: &EnrichContext) -> Value {
    let context = if ctx.track_id.is_empty() {
        Value::Null
    } else {
        Value::String(format!("track {}", ctx.track_id))
    };
    serde_json::json!({
        "model": model,
        "temperature": 0,
        "messages": [
            { "role": "system", "content": instruction },
            { "role": "user", "content": input },
        ],
        "_enrich_context": context,
    })
}

/// Calls the endpoint, retrying network/5xx/429 failures up to the configured
/// retry count. Other status errors return immediately.
fn post_with_retries(config: &ApiConfig, body: Value) -> Result<Value, String> {
    let url = ApiConfig::endpoint(&config.base_url);
    let attempts = 1 + config.retries.min(3) as usize;
    let mut last_error = String::new();
    for attempt in 0..attempts {
        match post_once(&url, &config.api_key, config.timeout(), body.clone()) {
            Ok(value) => return Ok(value),
            Err(error) => {
                last_error = error;
                // Do not retry on the last attempt.
                if attempt + 1 < attempts {
                    continue;
                }
            }
        }
    }
    Err(last_error)
}

fn post_once(
    url: &str,
    bearer: &str,
    timeout: Duration,
    body: Value,
) -> Result<Value, String> {
    let mut request = jiyin_net::agent()
        .post(url)
        .timeout(timeout)
        .set("Content-Type", "application/json")
        .set("Accept", "application/json");
    if !bearer.trim().is_empty() {
        request = request.set("Authorization", &format!("Bearer {bearer}"));
    }
    let response = request.send_json(body).map_err(|err| match err {
        ureq::Error::Status(status, _) => format!("HTTP {status}"),
        other => other.to_string(),
    })?;
    let mut reader = response.into_reader().take(MAX_RESPONSE_BYTES);
    let mut bytes = Vec::with_capacity(4096);
    reader
        .read_to_end(&mut bytes)
        .map_err(|err| format!("read failed: {err}"))?;
    let parsed: Value = serde_json::from_slice(&bytes)
        .map_err(|err| format!("invalid response JSON: {err}"))?;
    let content = parsed
        .pointer("/choices/0/message/content")
        .cloned()
        .unwrap_or(Value::Null);
    Ok(serde_json::json!({ "content": content, "raw": parsed }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_accepts_base_url_and_full_completions_path() {
        assert_eq!(
            ApiConfig::endpoint("https://api.example.com/v1/"),
            "https://api.example.com/v1/chat/completions"
        );
        assert_eq!(
            ApiConfig::endpoint("https://api.example.com/v1/chat/completions"),
            "https://api.example.com/v1/chat/completions"
        );
        assert_eq!(
            ApiConfig::endpoint("  https://api.example.com/v1  "),
            "https://api.example.com/v1/chat/completions"
        );
    }

    #[test]
    fn configured_only_when_base_url_is_set() {
        let mut config = ApiConfig::default();
        assert!(!config.is_configured());
        config.base_url = "https://api.example.com/v1".to_string();
        assert!(config.is_configured());
    }

    #[test]
    fn translation_body_carries_model_and_context() {
        let ctx = EnrichContext {
            track_id: "song-7".to_string(),
            language: Some("zh".to_string()),
        };
        let body = completion_body("gpt-test", "translate me", "你好", &ctx);
        assert_eq!(body["model"], "gpt-test");
        assert_eq!(body["temperature"], 0);
        assert!(body["messages"].is_array());
        assert_eq!(body["_enrich_context"], "track song-7");
    }

    #[test]
    fn original_tokens_split_cjk_and_latin() {
        let tokens = split_original_tokens("Hello 世界");
        assert_eq!(tokens, vec!["Hello", "世", "界"]);
    }

    #[test]
    fn original_tokens_split_kana_one_per_unit() {
        let tokens = split_original_tokens("さくら");
        assert_eq!(tokens, vec!["さ", "く", "ら"]);
    }

    #[test]
    fn unconfigured_provider_returns_empty_without_network() {
        let translator = ApiTranslator::new(ApiConfig::default());
        let ctx = EnrichContext::default();
        let result = translator.translate(&["hello".into()], "zh", &ctx).unwrap();
        assert!(result.is_empty());
        let ph = ApiPhoneticizer::new(ApiConfig::default());
        assert!(ph.phoneticize("hello", &ctx).unwrap().is_empty());
    }
}
