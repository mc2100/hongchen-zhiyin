//! Offline phonetic annotation: Chinese pinyin and Japanese romaji computed
//! locally, with zero network access and no dictionary download.
//!
//! The built-in tables cover the kana set fully (gōjūon, dakuten, handakuten,
//! yōon digraphs) and a high-frequency set of Chinese characters. Rarer
//! characters resolve through an optional dictionary supplied by the downloaded
//! pronunciation component; characters still unresolved keep an empty reading
//! instead of failing the whole line. Latin words and punctuation are grouped
//! into tokens with an empty reading so the ruby layout keeps the original
//! alignment.
//!
//! When the pronunciation feature is disabled the caller constructs no
//! phoneticizer at all, so this module contributes no load, CPU or memory.

use crate::enrich::{EnrichContext, Phoneticizer, PhoneticToken};
use std::collections::HashMap;

/// Built-in high-frequency Chinese character → pinyin (tone marks, lowercase).
/// The downloadable pronunciation dictionary supplements this table for
/// characters that do not appear here.
const BUILTIN_PINYIN: &[(char, &str)] = &[
    ('你', "nǐ"), ('好', "hǎo"), ('是', "shì"), ('我', "wǒ"), ('不', "bù"),
    ('一', "yī"), ('人', "rén"), ('他', "tā"), ('这', "zhè"), ('那', "nà"),
    ('歌', "gē"), ('词', "cí"), ('爱', "ài"), ('心', "xīn"), ('夜', "yè"),
    ('梦', "mèng"), ('星', "xīng"), ('月', "yuè"), ('风', "fēng"), ('云', "yún"),
    ('天', "tiān"), ('地', "dì"), ('山', "shān"), ('水', "shuǐ"), ('花', "huā"),
    ('火', "huǒ"), ('光', "guāng"), ('影', "yǐng"), ('声', "shēng"), ('来', "lái"),
    ('去', "qù"), ('说', "shuō"), ('想', "xiǎng"), ('见', "jiàn"), ('再', "zài"),
    ('会', "huì"), ('没', "méi"), ('有', "yǒu"), ('什', "shén"), ('么', "me"),
    ('时', "shí"), ('候', "hòu"), ('今', "jīn"), ('年', "nián"), ('明', "míng"),
    ('日', "rì"), ('昨', "zuó"), ('白', "bái"), ('黑', "hēi"), ('红', "hóng"),
    ('蓝', "lán"), ('绿', "lǜ"), ('黄', "huáng"), ('大', "dà"), ('小', "xiǎo"),
    ('多', "duō"), ('少', "shǎo"), ('上', "shàng"), ('下', "xià"), ('中', "zhōng"),
    ('左', "zuǒ"), ('右', "yòu"), ('前', "qián"), ('后', "hòu"), ('里', "lǐ"),
    ('外', "wài"), ('开', "kāi"), ('起', "qǐ"), ('落', "luò"), ('飞', "fēi"),
    ('走', "zǒu"), ('哭', "kū"), ('笑', "xiào"), ('唱', "chàng"), ('跳', "tiào"),
    ('等', "děng"), ('待', "dài"), ('追', "zhuī"), ('寻', "xún"), ('离', "lí"),
    ('别', "bié"), ('重', "chóng"), ('新', "xīn"), ('旧', "jiù"), ('远', "yuǎn"),
    ('近', "jìn"), ('高', "gāo"), ('低', "dī"), ('长', "cháng"), ('冷', "lěng"),
    ('温', "wēn"), ('暖', "nuǎn"), ('寒', "hán"), ('甜', "tián"), ('苦', "kǔ"),
    ('香', "xiāng"), ('美', "měi"), ('真', "zhēn"), ('假', "jiǎ"), ('好', "hǎo"),
    ('难', "nán"), ('深', "shēn"), ('清', "qīng"), ('静', "jìng"), ('快', "kuài"),
    ('慢', "màn"), ('早', "zǎo"), ('晚', "wǎn"), ('永', "yǒng"), ('歌', "gē"),
];

/// One-row kana → romaji. Keys are hiragana; katakana resolve to the same
/// reading through the katakana table below.
const HIRAGANA: &[(char, &str)] = &[
    ('あ', "a"), ('い', "i"), ('う', "u"), ('え', "e"), ('お', "o"),
    ('か', "ka"), ('き', "ki"), ('く', "ku"), ('け', "ke"), ('こ', "ko"),
    ('さ', "sa"), ('し', "shi"), ('す', "su"), ('せ', "se"), ('そ', "so"),
    ('た', "ta"), ('ち', "chi"), ('つ', "tsu"), ('て', "te"), ('と', "to"),
    ('な', "na"), ('に', "ni"), ('ぬ', "nu"), ('ね', "ne"), ('の', "no"),
    ('は', "ha"), ('ひ', "hi"), ('ふ', "fu"), ('へ', "he"), ('ほ', "ho"),
    ('ま', "ma"), ('み', "mi"), ('む', "mu"), ('め', "me"), ('も', "mo"),
    ('や', "ya"), ('ゆ', "yu"), ('よ', "yo"),
    ('ら', "ra"), ('り', "ri"), ('る', "ru"), ('れ', "re"), ('ろ', "ro"),
    ('わ', "wa"), ('を', "o"), ('ん', "n"),
    ('が', "ga"), ('ぎ', "gi"), ('ぐ', "gu"), ('げ', "ge"), ('ご', "go"),
    ('ざ', "za"), ('じ', "ji"), ('ず', "zu"), ('ぜ', "ze"), ('ぞ', "zo"),
    ('だ', "da"), ('ぢ', "ji"), ('づ', "zu"), ('で', "de"), ('ど', "do"),
    ('ば', "ba"), ('び', "bi"), ('ぶ', "bu"), ('べ', "be"), ('ぼ', "bo"),
    ('ぱ', "pa"), ('ぴ', "pi"), ('ぷ', "pu"), ('ぺ', "pe"), ('ぽ', "po"),
    ('ゃ', "ya"), ('ゅ', "yu"), ('ょ', "yo"),
    ('っ', ""), ('ー', ""), ('・', ""),
];

/// Japanese kana (hiragana or katakana).
fn is_kana(ch: char) -> bool {
    matches!(ch as u32, 0x3040..=0x309F | 0x30A0..=0x30FF)
}

/// A unified ideograph (CJK Unified / Extension A / Compatibility).
fn is_ideograph(ch: char) -> bool {
    matches!(ch as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2FA1F)
}

fn to_hiragana(ch: char) -> char {
    let code = ch as u32;
    if (0x30A0..=0x30FF).contains(&code) {
        char::from_u32(code - 0x60).unwrap_or(ch)
    } else {
        ch
    }
}

/// Scheme strings accepted by the offline phoneticizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scheme {
    #[default]
    Auto,
    Pinyin,
    Romaji,
    /// IPA is not produced offline; kept as a recognized scheme so settings can
    /// record the choice while the online provider supplies it later.
    Ipa,
}

impl Scheme {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pinyin" | "hanzi" | "zh" => Self::Pinyin,
            "romaji" | "kana" | "ja" => Self::Romaji,
            "ipa" => Self::Ipa,
            _ => Self::Auto,
        }
    }
}

/// Offline phonetic provider. Built once per enrichment request; cheap to
/// construct (the built-in tables are static).
#[derive(Debug, Clone, Default)]
pub struct OfflinePhoneticizer {
    scheme: Scheme,
    /// Optional extra character dictionary supplied by the downloaded
    /// pronunciation component; wins over the built-in pinyin table.
    dict: Option<HashMap<char, String>>,
}

impl OfflinePhoneticizer {
    pub fn new(scheme: Scheme) -> Self {
        Self { scheme, dict: None }
    }

    /// Replaces the supplementary character dictionary (e.g. loaded from a
    /// downloaded pronunciation pack).
    pub fn with_dict(mut self, dict: HashMap<char, String>) -> Self {
        self.dict = Some(dict);
        self
    }

    fn pinyin(&self, ch: char) -> String {
        if let Some(dict) = &self.dict {
            if let Some(value) = dict.get(&ch) {
                return value.clone();
            }
        }
        BUILTIN_PINYIN
            .iter()
            .find(|(c, _)| *c == ch)
            .map(|(_, p)| p.to_string())
            .unwrap_or_default()
    }
}

impl Phoneticizer for OfflinePhoneticizer {
    fn name(&self) -> &str {
        "offline"
    }

    fn phoneticize(&self, text: &str, ctx: &EnrichContext) -> Result<Vec<PhoneticToken>, String> {
        if self.scheme == Scheme::Ipa {
            return Ok(Vec::new());
        }
        let chars: Vec<char> = text.chars().collect();
        if chars.is_empty() {
            return Ok(Vec::new());
        }
        // Decide the script once for the line, honouring the selected scheme.
        let has_kana = chars.iter().any(|c| is_kana(*c));
        let has_hanzi = chars.iter().any(|c| is_ideograph(*c));
        let wants_romaji = match self.scheme {
            Scheme::Romaji => true,
            Scheme::Pinyin => false,
            Scheme::Ipa => false,
            Scheme::Auto => has_kana,
        };
        let wants_pinyin = match self.scheme {
            Scheme::Pinyin => true,
            Scheme::Romaji => false,
            Scheme::Ipa => false,
            Scheme::Auto => !has_kana && has_hanzi,
        };
        if !wants_romaji && !wants_pinyin {
            return Ok(Vec::new());
        }

        let mut tokens: Vec<PhoneticToken> = Vec::new();
        let mut latin_run: String = String::new();
        let flush_latin = |run: &mut String, tokens: &mut Vec<PhoneticToken>| {
            if !run.is_empty() {
                tokens.push(PhoneticToken { text: std::mem::take(run), reading: String::new() });
            }
        };

        let mut i = 0;
        while i < chars.len() {
            let ch = chars[i];
            if ch.is_whitespace() {
                flush_latin(&mut latin_run, &mut tokens);
                i += 1;
                continue;
            }
            if is_kana(ch) && wants_romaji {
                flush_latin(&mut latin_run, &mut tokens);
                let (reading, consumed) = romaji_at(&chars, i);
                tokens.push(PhoneticToken {
                    text: chars[i..i + consumed].iter().collect(),
                    reading,
                });
                i += consumed;
                continue;
            }
            if is_ideograph(ch) && wants_pinyin {
                flush_latin(&mut latin_run, &mut tokens);
                let reading = self.pinyin(ch);
                tokens.push(PhoneticToken { text: ch.to_string(), reading });
                i += 1;
                continue;
            }
            // Kana/ideographs the current scheme cannot serve are dropped, not
            // folded into the latin run; everything else groups together.
            if is_kana(ch) || is_ideograph(ch) {
                i += 1;
                continue;
            }
            latin_run.push(ch);
            i += 1;
        }
        flush_latin(&mut latin_run, &mut tokens);

        // Provider context language hint: if the caller declared the line in a
        // language the offline scheme cannot serve, drop the whole result.
        if let Some(language) = &ctx.language {
            match language.as_str() {
                "ja" if !wants_romaji => return Ok(Vec::new()),
                "zh" if !wants_pinyin => return Ok(Vec::new()),
                _ => {}
            }
        }
        Ok(tokens)
    }
}

/// Reads the romaji for the kana sequence starting at `index`, handling yōon
/// digraphs (きゃ → kya, しゅ → shu) and the geminate っ. Returns (reading, char count).
fn romaji_at(chars: &[char], index: usize) -> (String, usize) {
    let first = chars[index];
    let base = hiragana_reading(first);
    // Yōon: small ゃ/ゅ/ょ after an i-row kana merges into one reading. The
    // digraph keeps the consonant and takes the small kana's vowel: ki + ゃ =
    // kya, shi + ゅ = shu.
    let next = chars.get(index + 1).copied().unwrap_or('\0');
    if matches!(next, 'ゃ' | 'ゅ' | 'ょ' | 'ャ' | 'ュ' | 'ョ') {
        let vowel = match to_hiragana(next) {
            'ゃ' => "a",
            'ゅ' => "u",
            'ょ' => "o",
            _ => "",
        };
        // Hepburn yōon: most rows keep a "y" between consonant and vowel
        // (kya, kyu, kyo); the s/t/z irregulars merge it (sha, shu, sho /
        // cha, chu, cho / ja, ju, jo).
        let (consonant, glide) = match base.as_str() {
            "shi" => ("sh", ""),
            "chi" => ("ch", ""),
            "ji" => ("j", ""),
            other => (other.trim_end_matches(|v| "aiueo".contains(v)), "y"),
        };
        return (format!("{consonant}{glide}{vowel}"), 2);
    }
    // Geminate っ/ッ: the following consonant is doubled; the small itself
    // contributes no reading.
    if first == 'っ' || first == 'ッ' {
        if let Some(next_ch) = chars.get(index + 1) {
            let next_base = hiragana_reading(*next_ch);
            if let Some(consonant) = next_base.chars().next() {
                return (consonant.to_string(), 1);
            }
        }
        return (String::new(), 1);
    }
    (base, 1)
}

fn hiragana_reading(ch: char) -> String {
    let h = to_hiragana(ch);
    HIRAGANA
        .iter()
        .find(|(c, _)| *c == h)
        .map(|(_, r)| r.to_string())
        .unwrap_or_default()
}

/// Converts a whole kana string to romaji, for diagnostics and tests.
pub fn kana_to_romaji(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let (reading, consumed) = romaji_at(&chars, i);
        out.push_str(&reading);
        i += consumed.max(1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hiragana_and_katakana_basic_rows_map_to_romaji() {
        assert_eq!(kana_to_romaji("あいうえお"), "aiueo");
        assert_eq!(kana_to_romaji("カタカナ"), "katakana");
        assert_eq!(kana_to_romaji("さくら"), "sakura");
    }

    #[test]
    fn yoon_digraphs_merge() {
        assert_eq!(kana_to_romaji("きょう"), "kyou");
        assert_eq!(kana_to_romaji("しゅ"), "shu");
        assert_eq!(kana_to_romaji("みゃ"), "mya");
    }

    #[test]
    fn geminate_small_tsu_doubles_the_next_consonant() {
        assert_eq!(kana_to_romaji("かった"), "katta");
        assert_eq!(kana_to_romaji("がっこう"), "gakkou");
    }

    #[test]
    fn pinyin_resolves_builtin_characters_and_skips_unknown() {
        let ph = OfflinePhoneticizer::new(Scheme::Auto);
        let ctx = EnrichContext::default();
        let tokens = ph.phoneticize("你好", &ctx).unwrap();
        let readings: Vec<_> = tokens.iter().map(|t| t.reading.as_str()).collect();
        assert_eq!(readings, vec!["nǐ", "hǎo"]);
        // A character outside the built-in table keeps an empty reading.
        let tokens = ph.phoneticize("龘", &ctx).unwrap();
        assert_eq!(tokens[0].reading, "");
    }

    #[test]
    fn supplementary_dict_wins_over_builtin_table() {
        let mut dict = HashMap::new();
        dict.insert('好', "hǎo3".to_string());
        let ph = OfflinePhoneticizer::new(Scheme::Pinyin).with_dict(dict);
        let ctx = EnrichContext::default();
        let tokens = ph.phoneticize("好", &ctx).unwrap();
        assert_eq!(tokens[0].reading, "hǎo3");
    }

    #[test]
    fn latin_runs_group_with_empty_reading_and_keep_alignment() {
        let ph = OfflinePhoneticizer::new(Scheme::Auto);
        let ctx = EnrichContext::default();
        let tokens = ph.phoneticize("hello 世界", &ctx).unwrap();
        let texts: Vec<_> = tokens.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, vec!["hello", "世", "界"]);
        assert!(tokens[0].reading.is_empty());
    }

    #[test]
    fn scheme_pinyin_skips_kana_and_romaji_skips_hanzi() {
        let ctx = EnrichContext::default();
        let pinyin = OfflinePhoneticizer::new(Scheme::Pinyin);
        assert!(pinyin.phoneticize("さくら", &ctx).unwrap().is_empty());
        let romaji = OfflinePhoneticizer::new(Scheme::Romaji);
        assert!(romaji.phoneticize("你好", &ctx).unwrap().is_empty());
    }

    #[test]
    fn context_language_can_disallow_a_result() {
        let ctx = EnrichContext {
            track_id: String::new(),
            language: Some("ja".to_string()),
        };
        let pinyin = OfflinePhoneticizer::new(Scheme::Pinyin);
        assert!(pinyin.phoneticize("さくら", &ctx).unwrap().is_empty());
    }
}
