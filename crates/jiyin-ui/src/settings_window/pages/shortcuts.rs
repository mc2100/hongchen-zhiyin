use super::*;

/// One registered keyboard shortcut shown on the read-only Shortcuts page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutEntry {
    /// Key chord shown in the control rail.
    pub keys: String,
    /// Shortcut label.
    pub label: String,
    /// What the shortcut does.
    pub description: String,
}

/// Registered app shortcuts, mirrored from `AppView::handle_shortcut` in
/// `app_view.rs` (verified against the real key match; no invented keys).
/// This is plain data with no GPUI types, so it can be unit-tested directly.
pub fn shortcuts_entries(lang: Language) -> Vec<ShortcutEntry> {
    let zh = lang == Language::Chinese;
    // (chord, English label, Chinese label, English description, Chinese description)
    let raw: &[(&'static str, &'static str, &'static str, &'static str, &'static str)] = &[
        ("Ctrl/Cmd + ,", "Open Settings", "打开设置", "Open the settings window", "打开设置窗口"),
        ("Ctrl/Cmd + F", "Focus Search", "聚焦搜索", "Move focus to the search field", "光标移到搜索框"),
        ("Ctrl/Cmd + D", "Like / Unlike", "喜欢 / 取消喜欢", "Like or unlike the current song", "喜欢或取消喜欢当前歌曲"),
        ("Ctrl/Cmd + L", "Now Playing", "正在播放", "Open or close the Now Playing page", "打开或关闭正在播放页"),
        ("Ctrl/Cmd + N", "New Playlist", "新建歌单", "Create a new playlist", "创建新的歌单"),
        ("Ctrl/Cmd + [", "Back", "返回", "Go back", "返回上一视图"),
        ("Ctrl/Cmd + ]", "Forward", "前进", "Go forward", "前进到下一视图"),
        ("Ctrl/Cmd + ←", "Previous Track", "上一首", "Play the previous track", "播放上一首歌曲"),
        ("Ctrl/Cmd + →", "Next Track", "下一首", "Play the next track", "播放下一首歌曲"),
        ("Ctrl/Cmd + 1–5", "Switch Pane", "切换面板", "Choose a Now Playing pane (when open)", "在正在播放页切换面板"),
        ("Space", "Play / Pause", "播放 / 暂停", "Play or pause the current song", "播放或暂停当前歌曲"),
        ("Esc", "Close Panel", "关闭弹层", "Close the open menu or Now Playing", "关闭打开的菜单或正在播放页"),
        ("Browser ← / →", "Back / Forward", "后退 / 前进", "Browser back and forward keys", "浏览器后退、前进键"),
    ];
    raw.iter()
        .map(|(keys, en_label, zh_label, en_desc, zh_desc)| ShortcutEntry {
            keys: (*keys).to_string(),
            label: if zh { zh_label } else { en_label }.to_string(),
            description: if zh { zh_desc } else { en_desc }.to_string(),
        })
        .collect()
}

impl SettingsWindow {
    /// Read-only page listing every registered keyboard shortcut; it has no
    /// input controls and reuses the standard settings row style.
    pub(in crate::settings_window) fn shortcuts_page(&self, theme: &Theme, lang: Language, _cx: &mut Context<Self>) -> AnyElement {
        let rows: Vec<AnyElement> = shortcuts_entries(lang)
            .into_iter()
            .map(|entry| {
                let badge = div()
                    .flex_shrink_0()
                    .text_size(px(12.))
                    .text_color(theme.muted_foreground)
                    .child(entry.keys)
                    .into_any_element();
                row(&entry.label, &entry.description, badge, theme)
            })
            .collect();
        card(rows, theme)
    }
}
