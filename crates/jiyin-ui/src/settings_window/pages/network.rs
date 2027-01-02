use super::*;

impl SettingsWindow {
    /// Uses what was typed into the custom cache capacity field. The value is
    /// in GB (decimals allowed); it is converted to MB and kept inside the
    /// accepted range, and bad text is put back to what is in force.
    pub(in crate::settings_window) fn commit_cache_size_input(
        &mut self,
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = input.read(cx).value().to_string();
        let cleaned = raw.trim().trim_end_matches("GB").trim_end_matches("gb").trim();
        let current = self.app.read(cx).settings.cache_mb;
        let shown = if current >= CACHE_UNLIMITED_MB {
            2048
        } else {
            current
        };
        let parsed = cleaned
            .replace(',', ".")
            .parse::<f32>()
            .ok()
            .filter(|gb| gb.is_finite() && *gb > 0.0)
            .map(|gb| crate::settings::clamp_cache_mb((gb * 1024.0).round() as u64));
        let app = self.app.clone();
        if let Some(mb) = parsed {
            app.update(cx, |view, cx| view.set_cache_limit(mb, cx));
            input.update(cx, |state, cx| {
                state.set_value(cache_gb_text(mb), window, cx)
            });
        } else {
            input.update(cx, |state, cx| {
                state.set_value(cache_gb_text(shown), window, cx)
            });
        }
        self.cache_size_custom_open = false;
        cx.notify();
    }
    /// Uses what was typed into the custom most-played count field; bad text
    /// is put back to the count in force.
    pub(in crate::settings_window) fn commit_cache_count_input(
        &mut self,
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = input.read(cx).value().to_string();
        let cleaned = raw.trim();
        let current = self.app.read(cx).settings.play_cache_limit;
        let shown = current.max(1);
        let parsed = cleaned
            .parse::<u32>()
            .ok()
            .map(crate::settings::clamp_play_cache_limit);
        let app = self.app.clone();
        if let Some(count) = parsed {
            app.update(cx, |view, cx| view.set_play_cache_limit(count, cx));
            input.update(cx, |state, cx| {
                state.set_value(count.to_string(), window, cx)
            });
        } else {
            input.update(cx, |state, cx| {
                state.set_value(shown.to_string(), window, cx)
            });
        }
        self.cache_count_custom_open = false;
        cx.notify();
    }
    /// Uses what was typed into the mirror field: an http(s) prefix, `direct`,
    /// or nothing for automatic; text is put back to what is in force.
    pub(in crate::settings_window) fn commit_mirror_input(
        &mut self,
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = input.read(cx).value().to_string();
        let trimmed = raw.trim();
        let wanted = if trimmed.is_empty() || trimmed == "auto" {
            String::new()
        } else if trimmed.eq_ignore_ascii_case("direct") {
            "direct".to_string()
        } else if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            trimmed.to_string()
        } else {
            let current = self.app.read(cx).settings.github_mirror.clone();
            let app = self.app.clone();
            app.update(cx, |view, cx| view.set_github_mirror(current.clone(), cx));
            input.update(cx, |state, cx| state.set_value(current, window, cx));
            self.mirror_custom_open = false;
            cx.notify();
            return;
        };
        let app = self.app.clone();
        app.update(cx, |view, cx| view.set_github_mirror(wanted.clone(), cx));
        if raw != wanted {
            input.update(cx, |state, cx| state.set_value(wanted, window, cx));
        }
        self.mirror_custom_open = false;
        cx.notify();
    }
}
