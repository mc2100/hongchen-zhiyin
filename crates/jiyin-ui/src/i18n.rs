//! What the app says, in the language the listener chose. The English is the
//! key, so a string this file does not know stays as it was written.

use crate::settings::Language;

/// `key` in `language`, or in English where there is no Chinese for it.
pub fn tr(language: Language, key: &'static str) -> &'static str {
    if language != Language::Chinese {
        return key;
    }
    match key {
        "Back" => "返回",
        "Forward" => "前进",
        "Settings" => "设置",
        "Settings…" => "设置…",
        "All shortcuts" => "全部快捷键",
        "Restore every shortcut to its default binding" => "将全部快捷键恢复为默认绑定",
        "Reset All" => "全部恢复默认",
        "Reset" => "恢复默认",
        "Press a key…" => "请按下按键…",
        "In use by" => "已被占用",
        "Shortcuts only respond while this window is in focus." => "快捷键仅在当前窗口位于前台时响应。",
        "General" => "通用",
        "General & Appearance" => "通用与外观",
        "Seek" => "拖动进度条",
        "Scheme Name" => "方案名称",
        "Heavy Stage Lyrics Font" => "重型舞台歌词字体",
        "Playback & Motion" => "播放与动效",
        "Network & Storage" => "网络与存储",
        "Advanced" => "进阶",
        "Keyboard Shortcuts" => "快捷键一览",
        "About & Updates" => "关于与更新",
        "Always Show Scrollbars" => "总是显示滚动条",
        "Keep scrollbars visible instead of auto-hiding" => "滚动条始终可见，不自动隐藏",
        "Cover, vinyl or cassette while playing" => "播放页封面、黑胶或磁带样式",
        "Typeface across the app; System keeps the Windows font." => "界面字体；系统跟随 Windows 默认字体",
        "Cover sharpness as a share of display size; 10–200%" => "封面清晰度，按显示尺寸比例，10–200%",
        "Audio quality requested from the next song on" => "音质，下一首起生效",
        "Balance each song's loudness by plugin measurement" => "按插件测得响度平衡音量",
        "Preload next/previous songs into the cache" => "提前预加载上下首歌曲",
        "Skip songs that can't be played automatically" => "无法播放时自动跳过",
        "Crossfade the next song on a bar line" => "小节线处智能混切下一首",
        "How the volumes cross over" => "两首歌音量交叉方式",
        "Master switch for interface animations" => "界面动画总开关",
        "Frame rate for self-drawn animations" => "自绘动画帧率",
        "Download channel for plugins and updates" => "插件与更新的下载通道",
        "Cache limit by disk size or most-played count" => "按容量或常听数量限制缓存",
        "Let coding agents play and queue music over MCP" => "允许编程智能体经 MCP 控制播放",
        "Trailing smoke on the progress bar" => "进度条拖尾烟雾特效",
        "Foggy backdrop in the cover's colours" => "封面色调烟雾背景",
        "Open Now Playing from the cover" => "从封面展开播放页",
        "Download new versions in the background" => "后台自动下载新版本",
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
        "Pause" => "暂停播放",
        "Playing" => "正在播放",
        "Resume" => "继续播放",
        "Shuffle" => "随机播放",
        "See All" => "查看全部",
        "Load more" => "加载更多",
        "Retry" => "重试",
        "Nothing found" => "没有找到",
        "Nothing here yet." => "这里还什么都没有",
        "Loading…" => "加载中…",
        "Add music folders" => "添加音乐文件夹",
        "Looking for music…" => "正在查找音乐…",
        "Add a Music Folder" => "添加音乐文件夹",
        "Add a music folder" => "添加音乐文件夹",
        "Choose where your music lives, and it will all be here: MP3, FLAC, Ogg, WAV and M4A files, with their tags, covers and lyrics." => {
            "选择存放音乐的位置，歌曲都会出现在这里：MP3、FLAC、Ogg、WAV 与 M4A 文件，连同标签、封面和歌词。"
        }
        "No music found" => "没有找到音乐",
        "There are no music files in the folders you chose. Try another." => {
            "所选文件夹中没有音乐文件，请换一个试试。"
        }
        "Songs will show here as they're found." => "找到的歌曲会显示在这里。",
        "Nothing here yet" => "这里还没有内容",
        "Search for something to play." => "搜索想听的音乐。",
        "Not Playing" => "未在播放",
        "Mute" => "静音",
        "Open Now Playing" => "打开正在播放",
        "Lyrics" => "歌词",
        "About This Episode" => "节目简介",
        "Album Cover" => "专辑封面",
        "Change Repeat Mode" => "切换循环模式",
        "Queue" => "播放队列",
        "Up Next" => "播放队列",
        "Stage" => "舞台",
        "Translation & Pronunciation" => "翻译与注音",
        "Translation" => "翻译",
        "Pronunciation" => "注音",
        "Translation Mode" => "翻译模式",
        "Translation Alignment" => "翻译对齐",
        "Translation Source" => "翻译来源",
        "Pronunciation Layout" => "注音布局",
        "Reading Scheme" => "注音方案",
        "Pronunciation Source" => "注音来源",
        "Translation Follows Original Colours" => "翻译颜色跟随原句",
        "Bilingual" => "对照翻译",
        "Replace" => "完全翻译",
        "Top" => "顶部",
        "Centre" => "居中",
        "Bottom" => "底部",
        "Whole Line" => "整行",
        "Ruby" => "逐字",
        "Pinyin" => "拼音",
        "Romaji" => "罗马音",
        "IPA" => "音标",
        "Online API" => "在线 API",
        "Local Model" => "本地模型",
        "Local Dict" => "本地词库",
        "API Endpoint" => "接口地址",
        "API Key" => "API 密钥",
        "Model" => "模型",
        "Target Language" => "目标语言",
        "Request Timeout" => "请求超时",
        "Retries" => "失败重试",
        "Cache Translations" => "缓存译文",
        "Cache Readings" => "缓存注音",
        "Stage, Extensions & Performance" => "舞台、扩展与性能",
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
        "Couldn't load your playlists" => "歌单加载失败",
        "Couldn't load your liked songs" => "喜欢的音乐加载失败",
        "Couldn't load this podcast" => "播客加载失败",
        "Couldn't load this page" => "页面加载失败",
        "Couldn't load this album" => "专辑加载失败",
        "Couldn't load this artist" => "歌手加载失败",
        "Couldn't load this playlist" => "歌单加载失败",
        "Couldn't load your podcasts" => "播客加载失败",
        "Couldn't load the stations" => "电台加载失败",
        "The search failed" => "搜索失败，请稍后再试",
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
        "Experiments" => "实验性功能",
        "Coding Agents" => "编程智能体",
        "Let Coding Agents Play Music" => "允许编程智能体控制音乐",
        "Agents such as Claude Code, Codex and Cursor can see what's playing, play and queue songs, like them and make playlists, through MCP on this computer" => {
            "Claude Code、Codex、Cursor 等智能体可以通过本机的 MCP 查看正在播放的内容、播放歌曲、加入队列、标记喜欢和创建歌单"
        }
        "Connected" => "已连接",
        "Agents" => "智能体",
        "No agent is connected. Agents connect as they start, once Hongchen Zhiyin is added to them." => {
            "还没有智能体连接。将红尘之音添加到智能体后，它们会在启动时自动连接。"
        }
        "Try asking an agent to “play something calm while I refactor”, “tell me about this song” or “make a playlist of 90s Britpop”." => {
            "试着对智能体说：“重构的时候放点舒缓的音乐”“介绍一下这首歌”或“做一个 90 年代英伦摇滚歌单”。"
        }
        "Adding…" => "正在添加…",
        "Checking…" => "正在检查…",
        "Added from another place: add it again to use this app" => {
            "已从其他位置添加：重新添加以使用当前应用"
        }
        "Start a new session of it to use Hongchen Zhiyin" => "开启新会话即可使用红尘之音",
        "Not added yet" => "尚未添加",
        "Added" => "已添加",
        "Add" => "添加",
        "Update" => "更新",
        "Other Agents" => "其他智能体",
        "Add a server over stdio that runs this command, or paste the JSON into the agent's MCP settings" => {
            "添加一个通过 stdio 运行此命令的服务器，或将 JSON 粘贴到智能体的 MCP 设置中"
        }
        "Copy JSON" => "复制 JSON",
        "Copied" => "已复制",
        "Fog Backdrop" => "烟雾背景",
        "Smoke on the Progress Bar" => "进度条烟雾特效",
        "The progress bar turns into a light trailing smoke, moving with the music. Uses a little more power." => {
            "播放时进度条化作拖着烟雾的光点，随音乐起伏；会多用一些电量"
        }
        "Now Playing's backdrop turns into fog in the cover's colors, rising with the bass. Still being polished; uses a little more power." => {
            "播放页的背景化作封面色调的烟雾，缓缓升起，随低音起伏；仍在打磨，会多用一些电量"
        }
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
        "Comments" => "评论",
        "Write a comment…" => "写评论…",
        "Post" => "发送",
        "Like" => "喜欢",
        "Unlike" => "取消喜欢",
        "No comments yet" => "还没有评论",
        "Couldn't load the comments" => "评论加载失败",
        "Couldn't load. Click to try again." => "加载失败，点按重试",
        "Couldn't post your comment. Try again later." => "评论发送失败，请稍后再试",
        "That's all the comments" => "没有更多评论了",
        "Top Comments in Quiet Parts" => "间奏时显示热评",
        "In intros, breaks and outros, a song's top comments show in place of the lyrics." => {
            "在前奏、间奏和尾奏时，用歌曲的热评代替歌词显示。"
        }
        "Top Comment" => "热评",
        "View Comments" => "查看评论",
        "Download" => "下载",
        "Download…" => "下载…",
        "Downloading…" => "正在下载…",
        "Couldn't download this song" => "下载失败，请稍后再试",
        "Song" => "歌曲",
        "Playback" => "播放",
        "Motion" => "动画",
        "Interface Animations" => "界面动画",
        "Play animations across the app. Turning them off jumps every transition straight to its end and lowers CPU, GPU and memory use." => {
            "开启整个软件的界面动画；关闭后所有过渡直接跳到终点，CPU、显卡和内存占用都会更低"
        }
        "Animation Frame Rate" => "动画帧率",
        "How many frames per second self-drawn animations run at. Lower uses less CPU and GPU." => {
            "软件自绘动画每秒绘制的帧数，越低越省 CPU 和显卡"
        }
        "Animation Curve" => "动画曲线",
        "How animations ease: Smooth, Linear, Quick or Spring." => {
            "动画的缓动方式：平滑、线性、快速或弹性"
        }
        "Spring" => "弹性",
        "Quality" => "音质",
        "Standard" => "标准",
        "High" => "高",
        "Lossless" => "无损",
        "What's asked of plugins that have a choice, from the next song on" => {
            "向可选音质的插件请求的音质，下一首歌曲开始生效"
        }
        "Even Out Loudness" => "音量均衡",
        "Adjust each song's volume by what its plugin measured of it, for them to sound as loud as each other" => {
            "按插件测得的响度调整每首歌的音量，让歌曲听起来一样响"
        }
        "Cache" => "缓存",
        "Song Cache" => "歌曲缓存",
        "Choose whether the song cache is limited by disk capacity, how many of your most played songs it keeps, or both." => {
            "选择歌曲缓存按磁盘容量限制、按保留的常听歌曲数量限制，或两者同时限制"
        }
        "Both" => "两者都有",
        "How much disk the song cache may use, and how many of your most played songs it keeps; Off turns that part off." => {
            "歌曲缓存最多占用的磁盘空间，以及保留多少首最常听的歌曲；关则关闭对应限制"
        }
        "Capacity" => "容量",
        "Most Played" => "常听",
        "Preload Songs" => "预加载",
        "Fetch the next and previous songs ahead into the song cache, so starting either one is instant; the previous song uses a little more network and disk." => {
            "提前把下一首和上一首歌取到歌曲缓存，切歌可立即衔接；预加载上一首会多占一点网络与磁盘"
        }
        "Preload the Next Song" => "预加载下一首",
        "Fetch the next song's audio ahead into the song cache, so it starts at once when this one ends." => {
            "提前把下一首歌的音频取到歌曲缓存，当前歌曲播完即可立即衔接"
        }
        "Preload the Previous Song" => "预加载上一首",
        "Also fetch the previous song ahead into the song cache, so going back starts at once; uses a little more network and disk." => {
            "同时提前把上一首歌取到歌曲缓存，点上一首可立即播放；会多占一点网络与磁盘"
        }
        "Skip Unplayable Songs" => "无法播放时自动跳过",
        "This plugin can't post comments" => "当前插件不支持发送评论",
        "Give a short ding and move straight to the next song when one can't be played (VIP only, region locked or the stream failed to load); turn off to stop on that song instead." => {
            "歌曲因 VIP、地区限制或音频拉取失败而无法播放时，叮一声提示并直接跳到下一首；关闭后会停在当前歌曲并显示原因"
        }
        "Smart Transition" => "智能过渡",
        "Blend the next song in on a bar line like a DJ, lining up tempo and key, and shortening the blend when the keys are far apart; its curve can be tuned below." => {
            "像 DJ 换碟一样在小节线上把下一首混进来，按速度与调性对齐；调性相差太远时自动缩短交叉时长，曲线可在下方调整"
        }
        "Transition Length" => "过渡时长",
        "How many seconds the two songs overlap during a smart transition." => {
            "智能过渡时两首歌重叠交叉的秒数"
        }
        "Transition Curve" => "过渡曲线",
        "How the volumes cross over: Smooth keeps the loudness even, Linear moves both evenly, Quick swaps them near the middle." => {
            "两首歌音量的交叉方式：平滑保持响度均匀，线性匀速交换，快速在中间迅速切换"
        }
        "Smooth" => "平滑",
        "Linear" => "线性",
        "Quick" => "快速",
        "Most-Played Cache" => "常听歌曲缓存",
        "Keep up to this many of your most played songs and drop the least played ones when full; Off turns the limit off." => {
            "最多保留这么多首最常听的歌曲，满了以后把听得较少的挤出去；关则不限数量"
        }
        "Cover Resolution" => "封面清晰度",
        "How sharp covers load, as a share of the size they show at; lower saves network, memory and GPU. Type any percentage from 10 to 200." => {
            "按封面显示尺寸的比例加载；越低越省流量、内存与显卡，也可输入 10 到 200 的任意百分比"
        }
        "GitHub Download Channel" => "GitHub 下载通道",
        "Where plugins and updates are downloaded from GitHub; a custom mirror is a prefix put before the address." => {
            "插件与更新从 GitHub 下载时使用的线路；自定义填写拼在下载地址前的镜像前缀"
        }
        "Fonts" => "字体",
        "Interface Font" => "界面字体",
        "Lyrics Font" => "歌词页字体",
        "Floating Lyrics Font" => "悬浮歌词字体",
        "Stage Font" => "舞台字体",
        "The typeface used across the app; System keeps the Windows UI font." => {
            "整个软件使用的字体；系统则使用 Windows 默认界面字体"
        }
        "The typeface of the scrolling lyrics pane." => "歌词页滚动歌词使用的字体",
        "The typeface drawn on the stage." => "舞台渲染歌词使用的字体",
        "Interface Weight" => "界面粗细",
        "Lyrics Weight" => "歌词粗细",
        "Stage Weight" => "舞台粗细",
        "How heavy the app's own text is." => "软件界面文字的粗细",
        "How heavy the lyrics pane text is." => "歌词页文字的粗细",
        "How heavy the stage text is." => "舞台文字的粗细",
        "Light Weight" => "细",
        "Regular Weight" => "中",
        "Bold Weight" => "粗",
        "Pick a Font" => "选择字体",
        "Windows UI font" => "Windows 界面字体",
        "Thin" => "极细",
        "Regular" => "常规",
        "Medium" => "中等",
        "SemiBold" => "半粗",
        "Bold" => "粗体",
        "ExtraBold" => "特粗",
        "Auto" => "自动",
        "Direct" => "直连",
        "Custom" => "自定义",
        "Clear the Cache" => "清除缓存",
        "Delete all the songs kept here" => "删除保存在本机的全部歌曲",
        "Clear" => "清除",
        "Measuring the space used…" => "正在计算已用空间…",
        "Good night" => "夜深了",
        "Good morning" => "早上好",
        "Good afternoon" => "下午好",
        "Good evening" => "晚上好",
        "Play/Pause" => "播放/暂停",
        "Next" => "下一首",
        "Previous" => "上一首",
        "Like/Unlike" => "喜欢/取消喜欢",
        "Plugins" => "插件",
        "Built-in" => "自带",
        "Local Files" => "本地文件",
        "Add the folders where your music lives" => "添加存放音乐的文件夹",
        "Add Folder…" => "添加文件夹…",
        "Rescan" => "重新扫描",
        "Remove" => "移除",
        "Remove…" => "移除…",
        "Open on GitHub" => "在 GitHub 上打开",
        "From this computer" => "来自本机",
        "Can reach any website" => "可访问任何网站",
        "Asks for no network" => "不请求网络",
        "Opening the plugin…" => "正在打开插件…",
        "Allowed to start programs" => "已允许启动程序",
        "Allow Programs" => "允许启动程序",
        "Stop Allowing" => "停止允许",
        "This plugin wants to start programs, which can do anything you can. Only allow it if you trust it." => {
            "这个插件想要启动程序。程序能做你能做的一切，只有信任它时才允许。"
        }
        "Search Settings" => "搜索设置",
        "No settings found" => "没有找到设置",
        "Current value" => "当前值",
        "Save changes" => "保存修改",
        "Discard changes" => "放弃修改",
        "Stage Style" => "律动效果",
        "Flow" => "流光",
        "Steps" => "云阶",
        "Tilt" => "倾诉",
        "Sparks" => "火花",
        "Now Playing Style" => "播放页样式",
        "Show the song playing as its cover, or as a record or a cassette turning as it plays" => {
            "播放页中歌曲的样子：封面，或随播放转动的黑胶唱片、磁带"
        },
        "Cover" => "封面",
        "Vinyl" => "黑胶唱片",
        "Cassette" => "磁带",
        "Installed" => "已安装",
        "Community" => "社区",
        "Install" => "安装",
        "Search Plugins" => "搜索插件",
        "No plugins yet" => "暂无插件",
        "No plugins found for “%s”" => "没有找到与“%s”相关的插件",
        "Couldn't load the plugins" => "无法加载插件",
        "Plugins made by others bring music from more places. Install only those you trust." => {
            "由其他人制作的插件，可以带来更多地方的音乐。请只安装你信任的插件。"
        },
        "Install from GitHub" => "从 GitHub 安装",
        "A repository with a plugin, as owner/repo or its address on GitHub" => {
            "带有插件的仓库，填写 owner/repo 或它在 GitHub 上的地址"
        },
        "owner/repo or URL" => "owner/repo 或链接",
        "Write a repository as owner/repo, or its address on GitHub" => {
            "请填写 owner/repo，或仓库的 GitHub 地址"
        }
        "There's no such public repository on GitHub" => "GitHub 上没有这个公开仓库",
        "Install a Plugin" => "安装插件",
        "From GitHub…" => "从 GitHub…",
        "From a Folder…" => "从文件夹…",
        "From a Zip…" => "从 Zip 文件…",
        "Zip Archive" => "Zip 压缩包",
        "Show Plugins Folder" => "显示插件文件夹",
        "Check for Updates" => "检查更新",
        "Check for Updates…" => "检查更新…",
        "Check for Updates Automatically" => "自动检查更新",
        "Check for a new version once a day" => "每天检查一次是否有新版本",
        "Download and Install Automatically" => "自动下载并安装",
        "Download new versions in the background, to take effect the next time the app opens" => {
            "在后台下载新版本，下次打开时生效"
        }
        "Updates" => "更新",
        "Download Update" => "下载更新",
        "Install Update" => "安装更新",
        "Open Release Page" => "打开发布页面",
        "Update ready to install" => "更新已准备好安装",
        "Couldn't download the update" => "无法下载更新",
        "just now" => "刚刚",
        "a minute ago" => "1 分钟前",
        "an hour ago" => "1 小时前",
        "yesterday" => "昨天",
        "Show Folder" => "显示文件夹",
        "Up to date" => "已是最新",
        "Checking for updates…" => "正在检查更新…",
        "Couldn't check for updates" => "无法检查更新",
        "Couldn't change that" => "无法更改",
        "The station didn't answer" => "电台没有响应",
        "Couldn't play this song" => "无法播放这首歌",
        "Updating…" => "正在更新…",
        "Grow From the Cover" => "从封面展开",
        "Floating Lyrics" => "悬浮歌词",
        "Now Playing opens out of the cover in the player bar and shrinks back into it, rather than sliding up from the bottom" => {
            "播放页从播放条的封面展开，关闭时缩回封面，而不是从底部滑上来"
        }
        "Its folder moves to the Trash. Its settings stay, in case you install it again." => {
            "它的文件夹会移到废纸篓。它的设置会保留，以便再次安装时使用。"
        }
        // R4: three-level motion hierarchy note (Playback & Motion group head).
        "Three levels: master switch -> shared frame rate / easing -> independent toggles for cover motion, Folia stage and lyric rhythm." => {
            "三级层级：总开关 → 帧率 / 缓动等默认参数 → 封面动效、Folia 演出参数、悬浮歌词律动等独立开关。"
        }
        // R4: dev-only state matrix audit page.
        "State Matrix (Dev)" => "状态矩阵（开发）",
        "Read-only audit: six control states across light and dark themes; only reachable from the dev shortcut." => {
            "只读自查：六态 × 浅深主题；仅开发快捷键可达。"
        }
        "Light theme" => "浅色主题",
        "Dark theme" => "深色主题",
        "Normal" => "默认",
        "Hover" => "悬停",
        "Pressed" => "按下",
        "Selected" => "选中",
        "Disabled" => "禁用",
        "Focus" => "焦点",
        "Button" => "按钮",
        "Icon button" => "图标按钮",
        "List row" => "列表行",
        "Switch" => "开关",
        "Input" => "输入框",
        _ => key,
    }
}

/// The updates row's description, as `Tf("Check for a new version once a
/// day. Last checked: %s", ...)` writes it.
pub fn last_checked(language: Language, ago: &str) -> String {
    if language == Language::Chinese {
        format!("每天检查一次是否有新版本；上次检查：{ago}")
    } else {
        format!("Check for a new version once a day. Last checked: {ago}")
    }
}

/// The current version row, as `Tf("Current Version %s", version)` writes it.
pub fn current_version(language: Language, version: &str) -> String {
    if language == Language::Chinese {
        format!("当前版本 {version}")
    } else {
        format!("Current Version {version}")
    }
}

/// What the version row says once an update is downloaded for the next open.
pub fn update_ready(language: Language) -> String {
    tr(language, "Update ready to install").to_string()
}

/// What the version row says when a check found a newer version, as the
/// updater's window names it.
pub fn update_available(language: Language, version: &str) -> String {
    if language == Language::Chinese {
        format!("有可用的更新 {version}")
    } else {
        format!("Update {version} is available")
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

/// A day's month and day, as `Date` in `i18n.go` says them.
pub fn date(language: Language, month: u32, day: u32) -> String {
    if language == Language::Chinese {
        format!("{month}月{day}日")
    } else {
        const MONTHS: [&str; 12] = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        let name = MONTHS
            .get(month.saturating_sub(1) as usize)
            .copied()
            .unwrap_or("");
        format!("{name} {day}")
    }
}

/// The day as a page heading says it, as `Today` in `i18n.go` does:
/// "12月19日 星期六" or "Saturday, December 19".
pub fn today(language: Language, month: u32, day: u32, weekday: u32) -> String {
    if language == Language::Chinese {
        const WEEKDAYS: [&str; 7] = [
            "星期日", "星期一", "星期二", "星期三", "星期四", "星期五", "星期六",
        ];
        let name = WEEKDAYS.get(weekday as usize).copied().unwrap_or("");
        format!("{} {name}", date(language, month, day))
    } else {
        const WEEKDAYS: [&str; 7] = [
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
        ];
        let name = WEEKDAYS.get(weekday as usize).copied().unwrap_or("");
        format!("{name}, {}", date(language, month, day))
    }
}

/// Hello for the hour, as `greeting` in `ui_kit.go` says it.
pub fn greeting(language: Language, hour: u32) -> &'static str {
    let key = match hour {
        0..=4 => "Good night",
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        _ => "Good evening",
    };
    tr(language, key)
}

/// Says a song was saved, as `Tf("Downloaded %s", name)` writes it.
pub fn downloaded(language: Language, name: &str) -> String {
    if language == Language::Chinese {
        format!("已下载《{name}》")
    } else {
        format!("Downloaded {name}")
    }
}

/// How much space the song cache takes, as `cacheUsage` in `cache.go` says
/// it; `None` while it is being measured.
pub fn cache_usage(language: Language, used: Option<i64>) -> String {
    let chinese = language == Language::Chinese;
    match used {
        None => tr(language, "Measuring the space used…").to_string(),
        Some(bytes) if bytes >= 1 << 30 => {
            let gb = bytes as f64 / (1u64 << 30) as f64;
            if chinese {
                format!("已用 {gb:.1} GB")
            } else {
                format!("{gb:.1} GB used")
            }
        }
        Some(bytes) => {
            let mb = bytes.max(0) >> 20;
            if chinese {
                format!("已用 {mb} MB")
            } else {
                format!("{mb} MB used")
            }
        }
    }
}

/// What the song cache is for and how much space it takes, as the settings
/// page describes it.
pub fn cache_help(language: Language, used: Option<i64>) -> String {
    let usage = cache_usage(language, used);
    if language == Language::Chinese {
        format!("听过的歌曲保存在本机，再次播放无需等待，也不耗流量；{usage}")
    } else {
        format!("Songs from elsewhere are kept here to play again at once, without the network. {usage}")
    }
}

/// How many songs the local source found, as `Tf("%d songs found", n)` writes
/// it.
pub fn songs_found(language: Language, count: usize) -> String {
    if language == Language::Chinese {
        format!("找到 {count} 首歌曲")
    } else {
        format!("{count} songs found")
    }
}

/// Who is signed in to a plugin, as `Tf("Signed in as %s", name)` writes it.
pub fn signed_in_as(language: Language, name: &str) -> String {
    if language == Language::Chinese {
        format!("已登录：{name}")
    } else {
        format!("Signed in as {name}")
    }
}

/// What websites a plugin can reach, as `Tf("Can reach %s", hosts)` writes it.
pub fn can_reach(language: Language, hosts: &str) -> String {
    if language == Language::Chinese {
        format!("可访问 {hosts}")
    } else {
        format!("Can reach {hosts}")
    }
}

/// What a button that takes a folder away is called, as `Tf("Remove %s", dir)`
/// writes it.
pub fn remove_folder(language: Language, folder: &str) -> String {
    if language == Language::Chinese {
        format!("移除 {folder}")
    } else {
        format!("Remove {folder}")
    }
}

/// What a plugin asks to be allowed to start, before it may, as
/// `programsWarning` in `ui_settings.go` writes it.
pub fn programs_warning(language: Language, programs: &[String]) -> String {
    let any = programs.is_empty() || programs.iter().any(|program| program == "*");
    if language == Language::Chinese {
        if any {
            "这个插件想要启动程序。程序能做你能做的一切，只有信任它时才允许。".to_string()
        } else {
            format!(
                "这个插件想要启动 {}。程序能做你能做的一切，只有信任它时才允许。",
                programs.join(", ")
            )
        }
    } else if any {
        "This plugin wants to start programs, which can do anything you can. Only allow it if you trust it.".to_string()
    } else {
        format!(
            "This plugin wants to start {}, which can do anything you can. Only allow it if you trust it.",
            programs.join(", ")
        )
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

/// The singers the feature card names, and how many songs there are, as
/// `dailyArtists` in `ui_daily.go` writes it: up to three names, then the
/// count.
pub fn daily_artists(language: Language, names: &[String], count: usize) -> String {
    if names.is_empty() {
        return song_count(language, count);
    }
    let joined = names.join(", ");
    if language == Language::Chinese {
        format!("{joined} 等 · {}", song_count(language, count))
    } else {
        format!("{joined} and more · {}", song_count(language, count))
    }
}

/// The Install button of a plugin, as `Tf("Install %s", name)` writes it.
pub fn install_plugin(language: Language, name: &str) -> String {
    if language == Language::Chinese {
        format!("安装 {name}")
    } else {
        format!("Install {name}")
    }
}

/// Asking to install a plugin, as `Tf("Install %s?", name and version)` in
/// `installDialog` writes it.
pub fn install_question(language: Language, name: &str, version: &str) -> String {
    let asked = format!("{name} {}", version.trim()).trim().to_string();
    if language == Language::Chinese {
        format!("安装 {asked}？")
    } else {
        format!("Install {asked}?")
    }
}

/// Saying a plugin needs a newer version of the app, as
/// `Tf("%s needs MyGo Music %s or later. Update MyGo Music first.", ...)` in
/// `plugin_install.go` writes it.
pub fn needs_newer_app(language: Language, plugin: &str, version: &str) -> String {
    if language == Language::Chinese {
        format!("{plugin} 需要红尘之音 {version} 或更高版本，请先更新红尘之音。")
    } else {
        format!("{plugin} needs Hongchen Zhiyin {version} or later. Update Hongchen Zhiyin first.")
    }
}

/// Saying where a plugin on its way in came from, as `Tf("From %s", from)`
/// writes it.
pub fn install_from(language: Language, from: &str) -> String {
    if language == Language::Chinese {
        format!("来自 {from}")
    } else {
        format!("From {from}")
    }
}

/// The Update button of a plugin, as `Tf("Update to %s", version)` writes it.
pub fn update_to(language: Language, version: &str) -> String {
    if language == Language::Chinese {
        format!("更新到 {version}")
    } else {
        format!("Update to {version}")
    }
}

/// Saying a plugin needs setting up before it works, as
/// `Tf("%s needs setting up first", name)` writes it.
pub fn needs_setup(language: Language, name: &str) -> String {
    if language == Language::Chinese {
        format!("{name} 需要先进行设置")
    } else {
        format!("{name} needs setting up first")
    }
}

/// Saying which settings are still empty, as
/// `Tf("Fill in %s for it to work", labels)` writes it.
pub fn fill_in_for_work(language: Language, labels: &str) -> String {
    if language == Language::Chinese {
        format!("填写{labels}后才能使用")
    } else {
        format!("Fill in {labels} for it to work")
    }
}

/// The switch that turns a plugin on or off, as `Tf("Enable %s", name)`
/// labels it.
pub fn enable_plugin(language: Language, name: &str) -> String {
    if language == Language::Chinese {
        format!("启用 {name}")
    } else {
        format!("Enable {name}")
    }
}

/// What else can be done with a plugin, as `Tf("More for %s", name)` writes it.
pub fn more_for(language: Language, name: &str) -> String {
    if language == Language::Chinese {
        format!("{name} 的更多操作")
    } else {
        format!("More for {name}")
    }
}

/// Asking whether to remove a plugin, as `Tf("Remove %s?", name)` writes it.
pub fn remove_plugin_question(language: Language, name: &str) -> String {
    if language == Language::Chinese {
        format!("要移除 {name} 吗？")
    } else {
        format!("Remove {name}?")
    }
}

/// Leaving the radio station `label`, as `Tf("Leave %s", label)` writes it.
pub fn leave_radio(language: Language, label: &str) -> String {
    if language == Language::Chinese {
        format!("退出{label}")
    } else {
        format!("Leave {label}")
    }
}

/// Saying the radio station `label` was left, as `Tf("Left %s", label)` writes
/// it.
pub fn left_radio(language: Language, label: &str) -> String {
    if language == Language::Chinese {
        format!("已退出{label}")
    } else {
        format!("Left {label}")
    }
}

/// Saying a setting could not be kept, as `Tf("Couldn't keep the setting: %s",
/// err)` writes it.
pub fn keep_setting_failed(language: Language, error: &str) -> String {
    if language == Language::Chinese {
        format!("无法保存设置：{error}")
    } else {
        format!("Couldn't keep the setting: {error}")
    }
}

/// Why the player stopped or would not play a song, in the language the app
/// speaks, as `errorText` in MyGo's player says it.
pub fn player_error(language: Language, text: &str) -> String {
    if language != Language::Chinese {
        return text.to_string();
    }
    match text {
        "Sign in to play this song" => "登录后才能播放这首歌",
        "The plugin needs setting up" => "插件需要先进行设置",
        "The plugin of this song is gone" => "这首歌的插件已不存在",
        "The station has nothing more right now" => "电台暂时没有更多歌曲",
        "This song isn't available" => "这首歌无法播放",
        "Playing something else elsewhere" => "另一端正在播放其他内容",
        _ => text,
    }
    .to_string()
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

/// A count in a short form, as `Count` in `i18n.go` writes it: how many
/// comments or likes there are.
pub fn count_short(language: Language, n: i64) -> String {
    let n = n.max(0);
    if language == Language::Chinese {
        if n >= 100_000_000 {
            return format!("{:.1}亿", n as f64 / 100_000_000.0);
        }
        if n >= 10_000 {
            return format!("{:.1}万", n as f64 / 10_000.0);
        }
        return n.to_string();
    }
    if n >= 1_000_000_000 {
        return format!("{:.1}B", n as f64 / 1_000_000_000.0);
    }
    if n >= 1_000_000 {
        return format!("{:.1}M", n as f64 / 1_000_000.0);
    }
    if n >= 10_000 {
        return format!("{:.1}K", n as f64 / 1_000.0);
    }
    n.to_string()
}

/// When something was, as `Ago` in `i18n.go` says it.
pub fn ago(language: Language, time_ms: i64, now_ms: i64) -> String {
    let delta = now_ms.saturating_sub(time_ms);
    let minute = 60_000;
    let hour = 60 * minute;
    let day = 24 * hour;
    let chinese = language == Language::Chinese;
    if delta < minute {
        if chinese { "刚刚".into() } else { "just now".into() }
    } else if delta < 2 * minute {
        if chinese { "1 分钟前".into() } else { "a minute ago".into() }
    } else if delta < hour {
        let n = delta / minute;
        if chinese { format!("{n} 分钟前") } else { format!("{n} minutes ago") }
    } else if delta < 2 * hour {
        if chinese { "1 小时前".into() } else { "an hour ago".into() }
    } else if delta < day {
        let n = delta / hour;
        if chinese { format!("{n} 小时前") } else { format!("{n} hours ago") }
    } else if delta < 2 * day {
        if chinese { "昨天".into() } else { "yesterday".into() }
    } else if delta < 30 * day {
        let n = delta / day;
        if chinese { format!("{n} 天前") } else { format!("{n} days ago") }
    } else {
        let days = time_ms.div_euclid(day);
        let (year, month, day_of_month) = civil_from_days(days);
        let now_year = civil_from_days(now_ms.div_euclid(day)).0;
        if year == now_year {
            if chinese {
                format!("{month}月{day_of_month}日")
            } else {
                const MONTHS: [&str; 12] = [
                    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov",
                    "Dec",
                ];
                format!(
                    "{} {day_of_month}",
                    MONTHS.get((month as usize).saturating_sub(1)).copied().unwrap_or("Jan")
                )
            }
        } else {
            format!("{year:04}-{month:02}-{day_of_month:02}")
        }
    }
}

/// The year, month and day of a count of days since 1970, as the civil
/// calendar counts them.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m as u32, d as u32)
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
        assert_eq!(leave_radio(Language::Chinese, "午夜"), "退出午夜");
        assert_eq!(left_radio(Language::Chinese, "午夜"), "已退出午夜");
        assert_eq!(left_radio(Language::English, "Midnight"), "Left Midnight");
        assert_eq!(
            player_error(Language::Chinese, "Sign in to play this song"),
            "登录后才能播放这首歌"
        );
        assert_eq!(
            player_error(Language::English, "Sign in to play this song"),
            "Sign in to play this song"
        );
        assert_eq!(
            keep_setting_failed(Language::Chinese, "bad key"),
            "无法保存设置：bad key"
        );
    }
}
