//! Extension seam for the optional translation and pronunciation modules.
//!
//! The core lyrics parser deliberately stays synchronous, offline and
//! side-effect free. Translation and phonetic annotation (pinyin / romaji /
//! IPA) are mounted features that may come from local dictionaries, an online
//! API or another plugin; they plug in here without touching timing or word
//! boundaries. A provider receives whole lines and returns aligned rows so the
//! existing horizontal/vertical layout algorithms can render them unchanged.

use crate::Line;

/// Context shared by every line of one track, so providers can cache by song.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnrichContext {
    pub track_id: String,
    /// BCP-47-ish language tag of the lyrics when known, e.g. `zh`, `ja`, `en`.
    pub language: Option<String>,
}

/// One ruby-style reading attached to a word or a single character.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PhoneticToken {
    /// Original slice this reading belongs to.
    pub text: String,
    /// Reading shown above/beside `text` (pinyin, romaji or IPA).
    pub reading: String,
}

/// Translates lyric lines into a target language. Implementations may use a
/// local model, a dictionary or a remote API; they must never mutate timing.
pub trait Translator: Send + Sync {
    /// Human-readable provider name shown in settings/diagnostics.
    fn name(&self) -> &str;

    /// Translates each line. The returned vector must either have the same
    /// length as `lines`, or be empty when the provider has no result.
    fn translate(&self, lines: &[String], target_language: &str, ctx: &EnrichContext) -> Result<Vec<String>, String>;
}

/// Produces a reading for a lyric line. Tokens should concatenate back to the
/// original line text so ruby annotations can be laid out per glyph.
pub trait Phoneticizer: Send + Sync {
    /// Human-readable provider name shown in settings/diagnostics.
    fn name(&self) -> &str;

    /// Returns tokens aligned with `text`, or an empty vector when the line is
    /// not suitable for this provider (for example an unsupported language).
    fn phoneticize(&self, text: &str, ctx: &EnrichContext) -> Result<Vec<PhoneticToken>, String>;
}

/// Optional enrichment result for one track, parallel to the parsed lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineEnrichment {
    pub translation: String,
    pub phonetic: Vec<PhoneticToken>,
}

/// Applies a translator to `lines` in place, validating row alignment so a
/// misbehaving provider can never shift lyrics against their timestamps.
pub fn apply_translation(
    lines: &mut [Line],
    translator: &dyn Translator,
    target_language: &str,
    ctx: &EnrichContext,
) -> Result<usize, String> {
    if lines.is_empty() {
        return Ok(0);
    }
    let texts: Vec<String> = lines.iter().map(|line| line.text.clone()).collect();
    let translated = translator.translate(&texts, target_language, ctx)?;
    if translated.is_empty() {
        return Ok(0);
    }
    if translated.len() != lines.len() {
        return Err(format!(
            "translator returned {} lines for {} lyric lines",
            translated.len(),
            lines.len()
        ));
    }
    let mut applied = 0;
    for (line, text) in lines.iter_mut().zip(translated) {
        let text = text.trim().to_string();
        if !text.is_empty() {
            line.translation = text;
            applied += 1;
        }
    }
    Ok(applied)
}

/// Phoneticizes every line; unsupported lines are skipped rather than failing
/// the whole song.
pub fn phoneticize_lines(
    lines: &[Line],
    provider: &dyn Phoneticizer,
    ctx: &EnrichContext,
) -> Vec<Vec<PhoneticToken>> {
    lines
        .iter()
        .map(|line| provider.phoneticize(&line.text, ctx).unwrap_or_default())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    struct Upper;
    impl Translator for Upper {
        fn name(&self) -> &str {
            "upper"
        }
        fn translate(&self, lines: &[String], _: &str, _: &EnrichContext) -> Result<Vec<String>, String> {
            Ok(lines.iter().map(|l| l.to_uppercase()).collect())
        }
    }

    struct BadLen;
    impl Translator for BadLen {
        fn name(&self) -> &str {
            "bad"
        }
        fn translate(&self, _: &[String], _: &str, _: &EnrichContext) -> Result<Vec<String>, String> {
            Ok(vec!["only one".into()])
        }
    }

    #[test]
    fn translation_keeps_line_timing_and_rejects_misaligned_output() {
        let mut lines = vec![
            Line { at: Duration::from_secs(1), end: Duration::from_secs(2), text: "hello".into(), ..Line::default() },
            Line { at: Duration::from_secs(2), end: Duration::from_secs(3), text: "world".into(), ..Line::default() },
        ];
        let ctx = EnrichContext::default();
        assert_eq!(apply_translation(&mut lines, &Upper, "en", &ctx).unwrap(), 2);
        assert_eq!(lines[1].translation, "WORLD");
        assert_eq!(lines[1].at, Duration::from_secs(2));
        assert!(apply_translation(&mut lines, &BadLen, "en", &ctx).is_err());
    }
}
