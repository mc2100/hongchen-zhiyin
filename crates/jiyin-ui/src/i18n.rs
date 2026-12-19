//! What the app says, in the language the listener chose. The English is the
//! key, so a string this file does not know stays as it was written.

use crate::settings::Language;

/// `key` in `language`, or in English where there is no Chinese for it.
pub fn tr(language: Language, key: &'static str) -> &'static str {
    if language != Language::Chinese {
        return key;
    }
    match key {
        "Settings" => "设置",
        "Settings…" => "设置…",
        "General" => "通用",
        "Sources" => "来源",
        "Search" => "搜索",
        "Clear Search" => "清除搜索",
        "Recent Searches" => "最近搜索",
        "Clear Recent Searches" => "清除最近搜索",
        "Suggestions" => "搜索建议",
        "Volume" => "音量",
        "Home" => "首页",
        "Liked Songs" => "喜欢的音乐",
        "Search Results" => "搜索结果",
        "Album" => "专辑",
        "Artist" => "艺人",
        "Playlist" => "歌单",
        "Songs" => "歌曲",
        "Albums" => "专辑",
        "Artists" => "艺人",
        "Playlists" => "歌单",
        "My Playlists" => "我的歌单",
        "Saved Playlists" => "收藏的歌单",
        "Recently Played" => "最近播放",
        "Podcasts" => "播客",
        "Podcast" => "播客",
        "Go to Podcast" => "查看播客",
        "Podcasts you subscribe to will show here" => "订阅的播客会显示在这里",
        "Subscribe" => "订阅",
        "Subscribed" => "已订阅",
        "Unsubscribed" => "已取消订阅",
        "Episodes" => "节目",
        "No episodes yet" => "暂无节目",
        "About" => "简介",
        "This episode has no description" => "这期节目没有简介",
        "Radio" => "电台",
        "Music without end" => "无尽音乐",
        "No stations yet" => "暂无电台",
        "Stations" => "电台",
        "Hear something new" => "听见更多好音乐",
        "Start Listening" => "开始收听",
        "Tuning in…" => "正在调频…",
        "This station can't play right now. Try again later." => "电台暂时无法播放，请稍后再试",
        "Play" => "播放",
        "Shuffle" => "随机播放",
        "See All" => "查看全部",
        "Load more" => "加载更多",
        "Retry" => "重试",
        "Nothing found" => "没有找到",
        "Nothing here yet." => "这里还什么都没有",
        "Loading…" => "加载中…",
        "Add music folders" => "添加音乐文件夹",
        "Looking for music…" => "正在查找音乐…",
        "Not Playing" => "未在播放",
        "Mute" => "静音",
        "Open Now Playing" => "打开正在播放",
        "Lyrics" => "歌词",
        "Up Next" => "播放队列",
        "Stage" => "舞台",
        "Wall" => "歌词墙",
        "Nothing queued yet." => "队列还是空的",
        "No lyrics" => "没有歌词",
        "No lyrics. Enjoy the music." => "没有歌词，享受音乐吧。",
        "Buffering…" => "正在缓冲…",
        "Lyrics will show here." => "歌词会显示在这里。",
        "Songs you like will show here" => "喜欢的歌曲会显示在这里",
        "No songs" => "暂无歌曲",
        "No albums" => "暂无专辑",
        "Saved Albums" => "收藏的专辑",
        "Albums you save will show here" => "收藏的专辑会显示在这里",
        "Couldn't load your albums" => "专辑加载失败",
        "Couldn't load your liked songs" => "喜欢的音乐加载失败",
        "Couldn't load this podcast" => "播客加载失败",
        "Save" => "保存",
        "Saved" => "已收藏",
        "Added to Liked Songs" => "已添加到我喜欢的音乐",
        "Removed from Liked Songs" => "已取消喜欢",
        "Remove from Saved" => "取消收藏",
        "Removed from Saved" => "已取消收藏",
        "Follow" => "关注",
        "Following" => "已关注",
        "Appearance" => "外观",
        "Light, dark, or whatever the system is set to." => "浅色、深色，或跟随系统。",
        "System" => "跟随系统",
        "Light" => "浅色",
        "Dark" => "深色",
        "Language" => "语言",
        "The language the app speaks." => "应用界面使用的语言。",
        "On" => "开",
        "Off" => "关",
        "More" => "更多",
        "Play Next" => "下一首播放",
        "Add to Queue" => "添加到播放队列",
        "Copy Title" => "复制歌名",
        "Copy Title and Artists" => "复制歌名和歌手",
        "Copy Link" => "复制链接",
        "Add to Playlist" => "添加到歌单",
        "Remove from Playlist" => "从歌单中移除",
        "Move Up" => "上移",
        "Move Down" => "下移",
        "Playing next" => "将在下一首播放",
        "Added to the queue" => "已添加到播放队列",
        "Added to the playlist" => "已添加到歌单",
        "Couldn't add it to the playlist. Try again later." => "添加失败，请稍后再试",
        "Couldn't remove it from the playlist. Try again later." => "移除失败，请稍后再试",
        "Couldn't move the song. Try again later." => "移动失败，请稍后再试",
        "Unfollowed" => "已取消关注",
        "That didn't work. Try again later." => "操作失败，请稍后再试",
        "Cancel" => "取消",
        "Create" => "创建",
        "Creating…" => "正在创建…",
        "Delete" => "删除",
        "Playlist Name" => "歌单名称",
        "New Playlist" => "新建歌单",
        "New Playlist…" => "新建歌单…",
        "Rename Playlist" => "重命名歌单",
        "Rename…" => "重命名…",
        "Delete Playlist" => "删除歌单",
        "Delete Playlist…" => "删除歌单…",
        "Playlist deleted" => "已删除歌单",
        "Couldn't create the playlist. Try again later." => "创建歌单失败，请稍后再试",
        "Couldn't rename the playlist. Try again later." => "重命名失败，请稍后再试",
        "Couldn't delete the playlist. Try again later." => "删除失败，请稍后再试",
        "My Page" => "我的主页",
        "Sign In" => "登录",
        "Sign Out" => "退出登录",
        "Couldn't sign out" => "退出登录失败",
        "Couldn't reach this plugin" => "无法连接这个插件",
        "You'll finish signing in with the plugin, on a page it opens." => {
            "你将在插件打开的页面中完成登录。"
        }
        "Continue in the window that opened." => "请在打开的窗口中继续。",
        "Waiting for you to finish signing in…" => "正在等待你完成登录…",
        _ => key,
    }
}

/// The button that adds a playlist or an album to the listener's library, as
/// `TC("Save", "library")` writes it: keeping a name is another word.
pub fn save_to_library(language: Language) -> &'static str {
    if language == Language::Chinese {
        "收藏"
    } else {
        "Save"
    }
}

/// What the dialog asks before deleting a playlist, as
/// `Tf("Delete the playlist “%s”? This can't be undone.", name)` writes it.
pub fn delete_playlist_question(language: Language, name: &str) -> String {
    if language == Language::Chinese {
        format!("确定删除歌单“{name}”吗？删除后无法恢复。")
    } else {
        format!("Delete the playlist “{name}”? This can't be undone.")
    }
}

/// The menu item that opens an artist's page, as `Tf("Go to Artist: %s", name)`
/// writes it.
pub fn go_to_artist(language: Language, name: &str) -> String {
    if language == Language::Chinese {
        format!("查看歌手：{name}")
    } else {
        format!("Go to Artist: {name}")
    }
}

/// The menu item that opens an album's page, as `Tf("Go to Album: %s", name)`
/// writes it.
pub fn go_to_album(language: Language, name: &str) -> String {
    if language == Language::Chinese {
        format!("查看专辑：{name}")
    } else {
        format!("Go to Album: {name}")
    }
}

/// The account row's way to sign in, as `Tf("Sign in to %s", name)` writes it.
pub fn sign_in_to(language: Language, name: &str) -> String {
    if language == Language::Chinese {
        format!("登录 {name}")
    } else {
        format!("Sign in to {name}")
    }
}

/// What a page says when the source wants the listener to sign in to see it,
/// as `Tf("Sign in to %s to see this", name)` writes it.
pub fn sign_in_to_see(language: Language, name: &str) -> String {
    if language == Language::Chinese {
        format!("登录 {name} 后才能查看")
    } else {
        format!("Sign in to {name} to see this")
    }
}

/// Say a source has nothing to sign in to right now, as
/// `Tf("%s isn't available right now", name)` writes it.
pub fn not_available(language: Language, name: &str) -> String {
    if language == Language::Chinese {
        format!("{name} 暂时不可用")
    } else {
        format!("{name} isn't available right now")
    }
}

/// The first suggestion of a search, which searches the query as typed, as
/// `Tf("Search for “%s”", q)` writes it.
pub fn search_for(language: Language, query: &str) -> String {
    if language == Language::Chinese {
        format!("搜索“{query}”")
    } else {
        format!("Search for “{query}”")
    }
}

/// How many songs, as the language counts them.
pub fn song_count(language: Language, count: usize) -> String {
    if language == Language::Chinese {
        return format!("{count} 首歌曲");
    }
    if count == 1 {
        "1 song".to_string()
    } else {
        format!("{count} songs")
    }
}

/// Leaving the radio station `label`, as `T("Leave %s")` writes it.
pub fn leave_radio(language: Language, label: &str) -> String {
    if language == Language::Chinese {
        format!("退出{label}")
    } else {
        format!("Leave {label}")
    }
}

/// How many episodes of a podcast, as the language counts them.
pub fn episode_count(language: Language, count: usize) -> String {
    if language == Language::Chinese {
        return format!("{count} 期");
    }
    if count == 1 {
        "1 episode".to_string()
    } else {
        format!("{count} episodes")
    }
}

/// How many albums, as the language counts them.
pub fn album_count(language: Language, count: usize) -> String {
    if language == Language::Chinese {
        return format!("{count} 张专辑");
    }
    if count == 1 {
        "1 album".to_string()
    } else {
        format!("{count} albums")
    }
}

/// A source's own title or count, in the language the app speaks: the local
/// source writes them in English, and so may a plugin.
pub fn source_text(language: Language, text: &str) -> String {
    if language != Language::Chinese {
        return text.to_string();
    }
    if let Some(title) = match text {
        "Recently Played" => Some("最近播放"),
        "Songs" => Some("歌曲"),
        "Albums" => Some("专辑"),
        "Artists" => Some("艺人"),
        "Playlists" => Some("歌单"),
        "Podcasts" => Some("播客"),
        "Liked Songs" => Some("喜欢的音乐"),
        _ => None,
    } {
        return title.to_string();
    }
    for (suffix, unit) in [
        (" songs", " 首歌曲"),
        (" tracks", " 首歌曲"),
        (" albums", " 张专辑"),
        (" artists", " 位艺人"),
        (" playlists", " 个歌单"),
    ] {
        if let Some(count) = text
            .strip_suffix(suffix)
            .filter(|count| count.chars().all(|c| c.is_ascii_digit()))
        {
            return format!("{count}{unit}");
        }
    }
    text.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chinese_is_chinese_and_the_rest_is_as_written() {
        assert_eq!(tr(Language::Chinese, "Settings"), "设置");
        assert_eq!(tr(Language::English, "Settings"), "Settings");
        // A string with no Chinese stays as it was written.
        assert_eq!(tr(Language::Chinese, "Born to Run"), "Born to Run");
        assert_eq!(song_count(Language::Chinese, 3), "3 首歌曲");
        assert_eq!(song_count(Language::English, 1), "1 song");
        assert_eq!(album_count(Language::English, 2), "2 albums");
        assert_eq!(
            search_for(Language::English, "壱雫空"),
            "Search for “壱雫空”"
        );
        assert_eq!(search_for(Language::Chinese, "壱雫空"), "搜索“壱雫空”");
    }
}
