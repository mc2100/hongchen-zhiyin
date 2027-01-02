use super::*;

impl SettingsWindow {
    /// Wide free-text control bound to one of the shared floating inputs.
    fn trans_text_input(
        &self,
        key: &'static str,
        theme: &Theme,
        width: f32,
    ) -> AnyElement {
        self.floating_inputs
            .get(key)
            .map(|input| flat_input_box(input, width, theme))
            .unwrap_or_else(|| div().into_any_element())
    }

    /// The top-level Translation & Pronunciation settings page.
    ///
    /// These settings were previously the third in-page tab of the Floating
    /// Lyrics page. They own two independent mounted channels: lyric translation
    /// and phonetic annotation (pinyin / romaji / IPA). Every control here
    /// edits the single `floatingLyrics` settings block through `update_floating`,
    /// so the overlay, Now Playing and stage lyric renderers stay in step.
    pub(in crate::settings_window) fn translation_page(
        &self,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let zh = lang == Language::Chinese;
        let t = move |en: &'static str, cn: &'static str| -> String {
            if zh { cn.to_string() } else { en.to_string() }
        };
        let f = self.app.read(cx).settings.floating.clone();

        let mut trans_rows: Vec<AnyElement> = Vec::new();
        trans_rows.push(row(
            &t("Translation", "歌词翻译"),
            &t("Mounted feature: off makes no requests and starts no worker. The online API channel calls the configured OpenAI-compatible endpoint; local models are a future download.", "挂载型功能：关闭后不发请求、不启动线程。在线 API 通道调用配置好的 OpenAI 兼容接口；本地模型为后续下载项。"),
            self.floating_switch("translation", f.show_translation, theme, |s, next| s.show_translation = next),
            theme,
        ));
        if f.show_translation {
            trans_rows.push(row(
                &t("Translation Mode", "翻译模式"),
                &t("Bilingual keeps the original with the translation under it; Replace shows the translation only.", "对照翻译：原文保留、译文附在下方；完全翻译：只显示译文。"),
                h_flex()
                    .gap(px(6.))
                    .child(self.floating_action("fl-trans-bilingual", t("Bilingual", "对照翻译"), f.translation_mode == TranslationMode::Bilingual, |s| s.translation_mode = TranslationMode::Bilingual, cx))
                    .child(self.floating_action("fl-trans-replace", t("Replace", "完全翻译"), f.translation_mode == TranslationMode::Replace, |s| s.translation_mode = TranslationMode::Replace, cx))
                    .into_any_element(),
                theme,
            ));
            trans_rows.push(row(
                &t("Translation Alignment", "翻译对齐"),
                &t("Vertical layout: align the translation column with the original line's top, centre or bottom.", "竖排时译文列相对原句的对齐方式：对齐原句顶部、居中或底部。"),
                h_flex()
                    .gap(px(6.))
                    .child(self.floating_action("fl-trans-top", t("Top", "顶部"), f.translation_align == TranslationAlign::Top, |s| s.translation_align = TranslationAlign::Top, cx))
                    .child(self.floating_action("fl-trans-center", t("Centre", "居中"), f.translation_align == TranslationAlign::Center, |s| s.translation_align = TranslationAlign::Center, cx))
                    .child(self.floating_action("fl-trans-bottom", t("Bottom", "底部"), f.translation_align == TranslationAlign::Bottom, |s| s.translation_align = TranslationAlign::Bottom, cx))
                    .into_any_element(),
                theme,
            ));
            trans_rows.push(row(
                &t("Translation Follows Original Colours", "翻译颜色跟随原句"),
                &t("On: the translation uses the played / unplayed / read-previous colours of the original line and fills character by character with the line's percentage progress. Off: fixed translation colour.", "开启：译文使用原句的播放色、未播放色、已播放上一句颜色，并按原句进度百分比逐字填充。关闭：使用固定的译文颜色。"),
                self.floating_switch("translation-follow", f.translation_follow_colors, theme, |s, next| s.translation_follow_colors = next),
                theme,
            ));
        }
        trans_rows.push(row(
            &t("Translation Source", "翻译来源"),
            &t("Online OpenAI-compatible API, a user-downloaded local model, or off. Nothing is downloaded automatically.", "在线 OpenAI 兼容接口、用户手动下载的本地模型，或关闭；不会自动下载任何模型。"),
            h_flex()
                .gap(px(4.))
                .child(self.floating_action("fl-src-off", t("Off", "关闭"), f.translation_provider == "off", |s| s.translation_provider = "off".into(), cx))
                .child(self.floating_action("fl-src-api", t("Online API", "在线 API"), f.translation_provider == "api", |s| s.translation_provider = "api".into(), cx))
                .child(self.floating_action("fl-src-local", t("Local Model", "本地模型"), f.translation_provider == "local", |s| s.translation_provider = "local".into(), cx))
                .into_any_element(),
            theme,
        ));
        if f.translation_provider == "api" {
            trans_rows.push(row(
                &t("API Endpoint", "接口地址"),
                &t("OpenAI-compatible chat-completions base URL, e.g. https://api.example.com/v1.", "OpenAI 兼容的对话补全基础地址，例如 https://api.example.com/v1。"),
                self.trans_text_input("translationApiUrl", theme, 260.0),
                theme,
            ));
            trans_rows.push(row(
                &t("API Key", "API 密钥"),
                &t("Bearer key sent only to the configured endpoint; leave blank for local gateways.", "仅发送到所配置接口的 Bearer 密钥；本地网关可留空。"),
                self.trans_text_input("translationApiKey", theme, 260.0),
                theme,
            ));
            trans_rows.push(row(
                &t("Model", "模型"),
                &t("Model name sent to the endpoint.", "发送给接口的模型名称。"),
                self.trans_text_input("translationModel", theme, 260.0),
                theme,
            ));
            trans_rows.push(row(
                &t("Target Language", "目标语言"),
                &t("Language tag or name, e.g. zh, en, 日本語. Empty lets the provider decide.", "语言标签或名称，例如 zh、en、日本語；留空由接口自动判断。"),
                self.trans_text_input("translationTarget", theme, 260.0),
                theme,
            ));
            trans_rows.push(row(
                &t("Request Timeout", "请求超时"),
                &t("Per-request timeout in milliseconds, 500–60000.", "单次请求超时时间（毫秒），范围 500–60000。"),
                self.trans_text_input("transTimeout", theme, 120.0),
                theme,
            ));
            trans_rows.push(row(
                &t("Retries", "失败重试"),
                &t("Extra attempts after the first, 0–3.", "首次失败后的额外重试次数，0–3。"),
                self.trans_text_input("transRetries", theme, 120.0),
                theme,
            ));
        }
        if f.show_translation {
            trans_rows.push(row(
                &t("Cache Translations", "缓存译文"),
                &t("Keep translated lines in the bounded in-memory cache; off recomputes on every play.", "把译文保存在有界内存缓存中；关闭后每次播放重新获取。"),
                self.floating_switch("translation-cache", f.translation_cache, theme, |s, next| s.translation_cache = next),
                theme,
            ));
        }

        let mut pron_rows: Vec<AnyElement> = Vec::new();
        pron_rows.push(row(
            &t("Pronunciation", "注音"),
            &t("Mounted feature: off loads no dictionary and uses no CPU. When enabled it picks pinyin for Chinese, romaji for Japanese and IPA for English from local dictionaries or an online API.", "挂载型功能：关闭后不加载词典、不占用 CPU。开启后按语言自动选择：中文拼音、日文罗马音、英文音标；来源为本地词典或在线 API。"),
            self.floating_switch("pronunciation", f.show_pronunciation, theme, |s, next| s.show_pronunciation = next),
            theme,
        ));
        if f.show_pronunciation {
            pron_rows.push(row(
                &t("Pronunciation Layout", "注音布局"),
                &t("Whole-line annotation above the lyric, or ruby text attached to each word/character.", "整行注音显示在歌词上方，或逐词/逐字 ruby 注音贴在每个字词旁。"),
                h_flex()
                    .gap(px(6.))
                    .child(self.floating_action("fl-pron-line", t("Whole Line", "整行"), f.pronunciation_layout == PronunciationLayout::WholeLine, |s| s.pronunciation_layout = PronunciationLayout::WholeLine, cx))
                    .child(self.floating_action("fl-pron-ruby", t("Ruby", "逐字"), f.pronunciation_layout == PronunciationLayout::Ruby, |s| s.pronunciation_layout = PronunciationLayout::Ruby, cx))
                    .into_any_element(),
                theme,
            ));
            pron_rows.push(row(
                &t("Reading Scheme", "注音方案"),
                &t("Auto detects the lyric language; pinyin / romaji / IPA force one scheme.", "自动识别歌词语言；拼音 / 罗马音 / 音标可强制指定单一方案。"),
                h_flex()
                    .gap(px(4.))
                    .child(self.floating_action("fl-pron-auto", t("Auto", "自动"), f.pronunciation_scheme == "auto", |s| s.pronunciation_scheme = "auto".into(), cx))
                    .child(self.floating_action("fl-pron-pinyin", t("Pinyin", "拼音"), f.pronunciation_scheme == "pinyin", |s| s.pronunciation_scheme = "pinyin".into(), cx))
                    .child(self.floating_action("fl-pron-romaji", t("Romaji", "罗马音"), f.pronunciation_scheme == "romaji", |s| s.pronunciation_scheme = "romaji".into(), cx))
                    .child(self.floating_action("fl-pron-ipa", t("IPA", "音标"), f.pronunciation_scheme == "ipa", |s| s.pronunciation_scheme = "ipa".into(), cx))
                    .into_any_element(),
                theme,
            ));
        }
        pron_rows.push(row(
            &t("Pronunciation Source", "注音来源"),
            &t("Local dictionary (user-downloaded) or online phonetic API; dictionaries are never downloaded automatically.", "本地词库（用户手动下载）或在线注音 API；默认不下载任何词典。"),
            h_flex()
                .gap(px(4.))
                .child(self.floating_action("fl-pron-off", t("Off", "关闭"), f.pronunciation_provider == "off", |s| s.pronunciation_provider = "off".into(), cx))
                .child(self.floating_action("fl-pron-dict", t("Local Dict", "本地词库"), matches!(f.pronunciation_provider.as_str(), "dict" | "local"), |s| s.pronunciation_provider = "local".into(), cx))
                .child(self.floating_action("fl-pron-api", t("Online API", "在线 API"), f.pronunciation_provider == "api", |s| s.pronunciation_provider = "api".into(), cx))
                .into_any_element(),
            theme,
        ));
        if f.pronunciation_provider == "api" {
            pron_rows.push(row(
                &t("API Endpoint", "接口地址"),
                &t("OpenAI-compatible chat-completions base URL for the phonetic channel.", "注音通道使用的 OpenAI 兼容对话补全基础地址。"),
                self.trans_text_input("pronunciationApiUrl", theme, 260.0),
                theme,
            ));
            pron_rows.push(row(
                &t("Target Language", "目标语言"),
                &t("Preferred reading language; empty lets the provider decide.", "偏好的注音语言；留空由接口自动判断。"),
                self.trans_text_input("pronunciationTarget", theme, 260.0),
                theme,
            ));
            pron_rows.push(row(
                &t("Request Timeout", "请求超时"),
                &t("Per-request timeout in milliseconds, 500–60000.", "单次请求超时时间（毫秒），范围 500–60000。"),
                self.trans_text_input("pronTimeout", theme, 120.0),
                theme,
            ));
            pron_rows.push(row(
                &t("Retries", "失败重试"),
                &t("Extra attempts after the first, 0–3.", "首次失败后的额外重试次数，0–3。"),
                self.trans_text_input("pronRetries", theme, 120.0),
                theme,
            ));
        }
        if f.show_pronunciation {
            pron_rows.push(row(
                &t("Cache Readings", "缓存注音"),
                &t("Keep phonetic readings in the bounded in-memory cache; off recomputes on every play.", "把注音保存在有界内存缓存中；关闭后每次播放重新计算。"),
                self.floating_switch("pronunciation-cache", f.pronunciation_cache, theme, |s, next| s.pronunciation_cache = next),
                theme,
            ));
        }

        v_flex()
            .w_full()
            .gap(px(14.))
            .child(floating_section("trans", t("Translation", "翻译"), trans_rows, self.floating_collapsed.contains("trans"), theme, cx))
            .child(floating_section("pron", t("Pronunciation", "注音"), pron_rows, self.floating_collapsed.contains("pron"), theme, cx))
            .into_any_element()
    }
}
