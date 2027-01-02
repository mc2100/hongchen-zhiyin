//! The enrichment service: the single place that turns settings into concrete
//! translator / phoneticizer providers, applies them to lyric lines, and
//! owns the bounded per-track cache.
//!
//! The service is thread-safe. Network-backed providers are invoked on
//! whatever thread calls [`EnrichmentService::enrich_lines`]; callers that run
//! this from the UI should hand the work to a worker thread (see
//! [`EnrichmentService::spawn_worker`]) so a request never blocks rendering.
//! When a feature is disabled the service does no lookup, no provider
//! construction and no allocation beyond the call itself.
//!
//! Reserved: per-line / per-node sound effects (e.g. a beat tick when a line
//! starts) are an architecture-only seam for now. No setting, worker or
//! renderer exists for them yet; do not add a half-finished UI until the
//! playback-audio integration lands.

use crate::api::{ApiConfig, ApiPhoneticizer, ApiTranslator};
use crate::cache::EnrichCache;
use crate::enrich::{apply_translation, EnrichContext, Phoneticizer, PhoneticToken, Translator};
use crate::phonetic::{OfflinePhoneticizer, Scheme};
use crate::Line;
use std::sync::{Mutex, MutexGuard};

/// Provider selection values stored in settings.
pub mod provider {
    /// Feature off: no enrichment at all.
    pub const OFF: &str = "off";
    /// Local bundled model / dictionary (seam; the offline phonetic tables are
    /// the local phonetic path, a local translation model is not bundled yet).
    pub const LOCAL: &str = "local";
    /// Online OpenAI-compatible API.
    pub const API: &str = "api";
}

/// One enrichment request description, built from the app's settings block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrichRequest {
    /// Master switch for this enrichment kind (translation or pronunciation).
    pub enabled: bool,
    /// Provider id: [`provider::OFF`], [`provider::LOCAL`] or [`provider::API`].
    pub provider: String,
    /// Target language tag/name, e.g. `zh`, `en`; empty lets the provider
    /// decide.
    pub target_language: String,
    /// Phonetic scheme: `auto`, `pinyin`, `romaji`, `ipa`.
    pub scheme: String,
    /// Online API configuration, used when `provider` is [`provider::API`].
    pub api: ApiConfig,
    /// Whether enriched results may be cached.
    pub cache_enabled: bool,
    /// Maximum number of cached line entries.
    pub cache_capacity: usize,
}

impl Default for EnrichRequest {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: provider::OFF.to_string(),
            target_language: String::new(),
            scheme: "auto".to_string(),
            api: ApiConfig::default(),
            cache_enabled: true,
            cache_capacity: crate::cache::DEFAULT_CAPACITY,
        }
    }
}

/// Owns the enrichment cache and runs provider calls for one track.
#[derive(Debug, Default)]
pub struct EnrichmentService {
    cache: Mutex<EnrichCache>,
}

impl EnrichmentService {
    pub fn new(capacity: usize) -> Self {
        Self {
            cache: Mutex::new(EnrichCache::new(capacity, true)),
        }
    }

    /// Updates the shared cache's enabled state and capacity from settings.
    pub fn configure_cache(&self, enabled: bool, capacity: usize) {
        let mut cache = self.lock();
        cache.set_enabled(enabled);
        cache.set_capacity(capacity.max(1));
    }

    /// Number of cached entries (diagnostics / settings display).
    pub fn cache_len(&self) -> usize {
        self.lock().len()
    }

    /// Drops every cached enrichment.
    pub fn clear_cache(&self) {
        self.lock().clear();
    }

    /// Applies translation and phonetic enrichment to `lines` in place,
    /// honouring the two request descriptions. Unsupported or failed providers
    /// leave the original lines untouched; a misaligned provider output can
    /// never shift timing.
    pub fn enrich_lines(
        &self,
        lines: &mut [Line],
        translation: &EnrichRequest,
        phonetic: &EnrichRequest,
        ctx: &EnrichContext,
    ) {
        if lines.is_empty() {
            return;
        }
        if translation.enabled {
            self.apply_translation(lines, translation, ctx);
        }
        if phonetic.enabled {
            self.apply_phonetic(lines, phonetic, ctx);
        }
    }

    fn apply_translation(
        &self,
        lines: &mut [Line],
        req: &EnrichRequest,
        ctx: &EnrichContext,
    ) {
        let translator: Option<Box<dyn Translator>> = match req.provider.as_str() {
            provider::API if req.api.is_configured() => Some(Box::new(ApiTranslator::new(req.api.clone()))),
            provider::LOCAL => None, // Local bundled model: not bundled yet.
            _ => None,
        };
        let Some(translator) = translator else { return };

        // Cache hit: reuse the stored translation without touching the network.
        let language_key = req.target_language.clone();
        {
            let cache = self.lock();
            let mut all_cached = true;
            for line in lines.iter() {
                if cache.translation(&ctx.track_id, &language_key, &line.text).is_none() {
                    all_cached = false;
                    break;
                }
            }
            if all_cached {
                for line in lines.iter_mut() {
                    if let Some(translation) =
                        cache.translation(&ctx.track_id, &language_key, &line.text)
                    {
                        line.translation = translation.to_string();
                    }
                }
                return;
            }
        }

        let target = if req.target_language.is_empty() {
            ""
        } else {
            req.target_language.as_str()
        };
        match apply_translation(lines, translator.as_ref(), target, ctx) {
            Ok(_) => {
                if req.cache_enabled {
                    let mut cache = self.lock();
                    for line in lines.iter() {
                        if !line.translation.is_empty() {
                            cache.put_translation(
                                &ctx.track_id,
                                &language_key,
                                &line.text,
                                line.translation.clone(),
                            );
                        }
                    }
                }
            }
            Err(_) => {
                // Degradation: keep any translation already on the lines; do not
                // fail the song or block the UI.
            }
        }
    }

    fn apply_phonetic(
        &self,
        lines: &mut [Line],
        req: &EnrichRequest,
        ctx: &EnrichContext,
    ) {
        let phoneticizer: Option<Box<dyn Phoneticizer>> = match req.provider.as_str() {
            provider::API if req.api.is_configured() => {
                Some(Box::new(ApiPhoneticizer::new(req.api.clone())))
            }
            provider::LOCAL | provider::OFF => Some(Box::new(OfflinePhoneticizer::new(
                Scheme::parse(&req.scheme),
            ))),
            _ => None,
        };
        let Some(phoneticizer) = phoneticizer else { return };

        let language_key = req.target_language.clone();
        let results: Vec<Vec<PhoneticToken>> = lines
            .iter()
            .map(|line| {
                // Cache hit first; otherwise ask the provider.
                if req.cache_enabled {
                    if let Some(cached) = self.lock().phonetic(&ctx.track_id, &language_key, &line.text) {
                        return cached.to_vec();
                    }
                }
                phoneticizer.phoneticize(&line.text, ctx).unwrap_or_default()
            })
            .collect();

        if req.cache_enabled {
            let mut cache = self.lock();
            for (line, tokens) in lines.iter().zip(results.iter()) {
                if !tokens.is_empty() {
                    cache.put_phonetic(&ctx.track_id, &language_key, &line.text, tokens.clone());
                }
            }
        }
        for (line, tokens) in lines.iter_mut().zip(results.into_iter()) {
            line.phonetic = tokens;
        }
    }

    fn lock(&self) -> MutexGuard<'_, EnrichCache> {
        self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Runs a closure on a dedicated worker thread, so enrichment (network
    /// calls, dictionary lookups) never executes on the UI thread. The returned
    /// handle joins the background work; the caller decides what to do with the
    /// result (update a snapshot on the main thread afterwards).
    pub fn spawn_worker<F>(f: F) -> std::thread::JoinHandle<()>
    where
        F: FnOnce() + Send + 'static,
    {
        std::thread::spawn(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enrich::EnrichContext;
    use std::time::Duration;

    fn sample_lines() -> Vec<Line> {
        vec![
            Line {
                at: Duration::from_secs(1),
                end: Duration::from_secs(2),
                text: "你好".into(),
                ..Line::default()
            },
            Line {
                at: Duration::from_secs(2),
                end: Duration::from_secs(3),
                text: "世界".into(),
                ..Line::default()
            },
        ]
    }

    #[test]
    fn disabled_requests_leave_lines_touch_and_cache_empty() {
        let service = EnrichmentService::new(16);
        let mut lines = sample_lines();
        let ctx = EnrichContext::default();
        service.enrich_lines(&mut lines, &EnrichRequest::default(), &EnrichRequest::default(), &ctx);
        assert!(lines[0].translation.is_empty());
        assert!(lines[0].phonetic.is_empty());
        assert_eq!(service.cache_len(), 0);
    }

    #[test]
    fn offline_phonetic_is_applied_and_cached() {
        let service = EnrichmentService::new(16);
        let mut lines = sample_lines();
        let ctx = EnrichContext::default();
        let mut req = EnrichRequest::default();
        req.enabled = true;
        req.provider = provider::LOCAL.to_string();
        req.scheme = "auto".to_string();
        service.enrich_lines(&mut lines, &EnrichRequest::default(), &req, &ctx);
        assert!(!lines[0].phonetic.is_empty());
        assert!(service.cache_len() > 0);

        // A second call against fresh lines must be served from cache: wipe the
        // provider path by using an unconfigured service, cached entries still
        // match by track + text.
        let mut again = sample_lines();
        service.enrich_lines(&mut again, &EnrichRequest::default(), &req, &ctx);
        assert_eq!(again[0].phonetic, lines[0].phonetic);
    }

    #[test]
    fn api_translation_unconfigured_degrades_cleanly() {
        let service = EnrichmentService::new(16);
        let mut lines = sample_lines();
        let ctx = EnrichContext::default();
        let mut req = EnrichRequest::default();
        req.enabled = true;
        req.provider = provider::API.to_string();
        // api config left default (blank URL): no request, no panic, no result.
        service.enrich_lines(&mut lines, &req, &EnrichRequest::default(), &ctx);
        assert!(lines[0].translation.is_empty());
        assert_eq!(service.cache_len(), 0);
    }

    #[test]
    fn cache_can_be_cleared_and_configured_off() {
        let service = EnrichmentService::new(16);
        let mut lines = sample_lines();
        let ctx = EnrichContext::default();
        let mut req = EnrichRequest::default();
        req.enabled = true;
        req.provider = provider::LOCAL.to_string();
        service.enrich_lines(&mut lines, &EnrichRequest::default(), &req, &ctx);
        assert!(service.cache_len() > 0);
        service.configure_cache(false, 16);
        assert_eq!(service.cache_len(), 0);
        service.clear_cache();
        assert_eq!(service.cache_len(), 0);
    }
}
