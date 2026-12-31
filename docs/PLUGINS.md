# 音源 / 脚本插件开发（MyGo Music 兼容）

红尘之音的音源插件运行时以 **MyGo Music 的 `plugin.json` 清单、模块导出函数与 `host` 全局接口** 为兼容基准。社区中发布在 GitHub topic `mygo-music-plugin` 下的 JS / TS 音源插件，原则上可直接安装并由红尘之音加载；同时红尘之音提供独立的原生 `.jplug` 插件格式（见 [native-plugins.md](native-plugins.md)）。

> 兼容目标来自 MyGo Music（`egoist/mygo-music`）的公开插件约定；红尘之音使用 Rust + QuickJS 重新实现了运行时，不包含 MyGo Music 的 Go 源码。

## 1. 插件目录结构

一个音源插件是一个文件夹或 zip 压缩包：

```text
my-plugin/
├── plugin.json          # 必需：清单
├── index.js             # 默认入口（或 main 指定的 JS / TS / .jplug）
├── icon.png             # 可选：方形图标，建议 ≥120px
└── locales/
    ├── zh-CN.json       # 可选：host.t() 翻译表
    └── en.json
```

安装位置：`%APPDATA%\jiyin\plugins\<插件 id>\`。来自 GitHub 的插件会额外写入 `.origin.json` 记录来源。

## 2. `plugin.json` 清单

```json
{
  "id": "example-source",
  "name": "Example Source",
  "version": "1.0.0",
  "main": "index.js",
  "icon": "icon.png",
  "minAppVersion": "0.1.0",
  "playback": "stream",
  "permissions": {
    "network": ["api.example.com", "*.cdn.example.com"],
    "process": ["ffmpeg"]
  },
  "settings": [
    { "key": "cookie", "label": "Cookie", "type": "password", "help": "登录后从浏览器复制" }
  ],
  "navigation": [
    { "builtin": "home" },
    { "page": "daily", "title": "每日推荐" }
  ]
}
```

### 字段说明

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `id` | string | 必填，插件唯一标识，只允许安全字符，不能包含路径分隔符 |
| `name` | string | 显示名；省略时回退为 `id` |
| `version` | string | 插件版本 |
| `main` | string | 入口文件，默认 `index.js`；指向 `.jplug` 时使用原生解释器 |
| `icon` | string | 插件目录内的图标文件名 |
| `minAppVersion` | string | 允许加载的最低红尘之音版本，例如 `0.1.0` |
| `playback` | `"stream"` \| `"remote"` | 播放方式，默认 `stream`（返回可播放 URL）；`remote` 用于控制远端播放器设备 |
| `permissions.network` | string[] | `fetch` 可访问的主机白名单；支持精确主机、`*.example.com` 与 `*` |
| `permissions.process` | string[] \| bool | 允许 `host.spawn` 启动的程序：插件目录相对路径、通配符、PATH 中的程序名或 `*` |
| `settings` | Setting[] | 在界面展示并持久化的插件配置项（`key`、`label`、`type`: `text`/`password`/`boolean`/`select`、可选 `help` / `link` / `options`），值通过 `host.setting(key)` 读取 |
| `navigation` | NavItem[] | 激活该音源时侧栏显示的入口（`title`、`page`、内置 `builtin`: `home`/`liked`/`savedAlbums`/`stations`/`shows`、可选 `icon`） |
| `requestHeaders` | RequestHeaders[] | 按 URL / 主机为请求附加请求头（音频、图片或全部请求） |

## 3. JavaScript / TypeScript 运行时

- 运行时：QuickJS，每个插件在独立线程与独立上下文内执行，内存上限约 256 MB；调用超时会丢弃并重建插件上下文。
- 模块：使用 ES Module 语法 `export ...`；TypeScript 由内置 Oxc 做类型剥离后加载，无需外部 `tsc`（也可选用随包提供的 `jiyin-tsc` 组件）。
- 全局能力：标准 `fetch`、`URL`、`crypto`、计时器与 `console`；没有 Node.js API。
- 网络：`fetch` 仅能访问 `permissions.network` 允许的主机；授权状态、请求头规则与超时由宿主统一管理。
- 语言：应用语言变化时会通知运行时；`host.t(text)` 按 `locales/<lang>.json` 查找翻译，`host.language()` 返回当前语言。

### 3.1 `host` 全局对象

| 成员 | 说明 |
| --- | --- |
| `host.platform` / `host.arch` | 当前平台与 CPU 架构 |
| `host.dir` / `host.dataDir` | 插件安装目录 / 插件私有数据目录 |
| `host.storage.get(key)` / `.set(key, value)` / `.remove(key)` | 持久化 JSON 键值存储（写入插件数据目录） |
| `host.setting(key)` | 读取当前插件 `settings` 的值（字符串） |
| `host.language()` / `host.t(text)` | 当前界面语言 / 本地化翻译 |
| `host.openURL(url)` | 用系统浏览器打开 `http(s)` 链接，用于登录或授权 |
| `host.spawn(...)` | 启动受 `permissions.process` 约束的辅助进程，用于本地解密或转码 |
| `host.log` / `console.*` | 输出到应用日志 |

### 3.2 导出函数（Source 接口）

插件按需导出下列函数；宿主只在功能被使用时调用对应导出。参数与返回值为 JSON，字段命名与 MyGo Music 插件接口保持一致（主要使用 camelCase）。

| 导出 | 入参 | 返回值 / 作用 |
| --- | --- | --- |
| `search({ query, kind, offset })` | 关键词、类型、偏移 | `SearchResult`（`tracks` / `playlists` / `artists` / `albums` 等） |
| `suggest({ query })` | 关键词 | `string[]` 搜索建议 |
| `home()` | — | `Browse` 首页区块 |
| `browse({ page })` | 自定义页面 key | `Browse` 分页内容 |
| `playlists()` / `playlist({ id })` | — / 歌单 id | 歌单列表 / 歌单详情 |
| `album({ id })` / `artist({ id })` | 专辑 / 艺术家 id | 专辑页 / 艺术家页 |
| `liked({ offset })` | 偏移 | 喜欢的歌曲分页 |
| `recent()` | — | 最近播放 `Track[]` |
| `isLiked({ ids })` | 歌曲 id 数组 | `{ [id]: boolean }` |
| `like({ id, on })` | 歌曲 id、是否喜欢 | 设置喜欢状态 |
| `createPlaylist({ name })` / `renamePlaylist` / `deletePlaylist` | 歌单操作参数 | 创建 / 重命名 / 删除歌单 |
| `addToPlaylist({ id, trackIds })` / `removeFromPlaylist` / `movePlaylistTrack` | 歌单与曲目操作 | 修改歌单内容 |
| `savePlaylist` / `followArtist` / `saveAlbum` / `savedAlbums` | 收藏操作参数 | 收藏歌单 / 艺术家 / 专辑，读取已收藏专辑 |
| `stream({ id, quality })` | 歌曲 id、音质（`standard` / `high` / `lossless`） | `{ url, headers?, ... }` 播放地址 |
| `lyrics({ id })` | 歌曲 id | `Lyrics`（LRC / 逐行 / 逐字结构） |
| `comments({ trackId, offset })` / `postComment` / `likeComment` | 评论参数 | 评论列表、发表评论、点赞评论 |
| `shows()` / `show({ id, offset })` / `subscribeShow` / `likeEpisode` | 播客参数 | 播客节目、分集与订阅 |
| `stations()` / `stationNext({ id })` | 电台参数 | 电台列表与下一批曲目 |
| `signIn()` / `signOut()` / `account()` | — | 登录流程、退出登录、当前账号信息 |
| `remotePlay` / `remotePause` / `remoteResume` | 远端播放参数 | `playback: "remote"` 时的设备控制 |

各返回对象的精确 JSON 形状以 `crates/jiyin-core/src/model.rs` 中的 Rust 结构体（`Track`、`Playlist`、`AlbumPage`、`ArtistPage`、`Browse`、`Lyrics`、`CommentPage` 等）为准；这些结构与 MyGo Music 的 JSON 约定兼容。

## 4. 安装与分发

支持三种安装入口：

1. **GitHub 仓库安装**：仓库根目录放 `plugin.json`；应用优先读取 Release 资源，其次读取默认分支压缩包。社区列表来自 GitHub topic [`mygo-music-plugin`](https://github.com/topics/mygo-music-plugin)，也支持自定义音源社区链接（GitHub 仓库 / 用户 / topic / 搜索链接或 JSON 索引）。
2. **本地 zip / 文件夹导入**：在「插件 → 已安装」或音源页导入。压缩包内 `plugin.json` 可位于根目录或唯一一层子目录。
3. **链接安装**：沿用 MyGo Music 协议
   `mygo-music://install-plugin?repo=owner/repo`（也接受 `mygo-music:install-plugin?repo=...` 与 GitHub 仓库 URL）。安装前会展示清单与权限并请求确认。

## 5. 权限与安全注意事项

- 网络访问必须显式声明 `permissions.network`，不要在插件里硬编码绕过宿主 `fetch` 的通道。
- `permissions.process` 只授予必要程序，避免使用 `*` 或 `true`。
- 不要在插件日志、`host.storage` 或仓库中明文提交 Cookie / Token；使用应用设置项保存用户凭据。
- 插件在主进程之外的工作线程中运行，但并非强安全沙箱；只安装你信任的第三方插件。
- 插件必须自行处理接口失败并返回清晰错误；宿主会在超时或非法 JSON 时终止本次调用。

## 6. 兼容性注意事项

- `minAppVersion` 用于阻止旧版应用加载需要更新接口的插件；开发版应用版本号为空时会放宽该检查。
- 不同插件的 id 必须唯一；卸载后重新安装会保留或清理私有数据目录由应用安装流程决定。
- `host` 全局对象只提供本文列出的能力；依赖 Electron / Node.js / 浏览器 DOM 的代码需要改写成纯 JS + `fetch` + `host`。
- 原生 `.jplug` 插件与 JS 插件共用同一份 `plugin.json` 与权限模型；两者接口目标是等价的。
