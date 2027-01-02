# 架构说明

红尘之音是单仓库 Rust workspace，应用层使用 GPUI（通过本地 `vendor/gpui-fast` 与平台绑定构建）实现 Windows 原生桌面界面。整体目标是：核心模型与平台无关、插件运行时隔离、样式与舞台资源可插拔、不可见即停止渲染。

## 1. Crate 划分

| Crate | 职责 |
| --- | --- |
| `jiyin-core` | 音乐领域模型（`Track`、`Playlist`、`AlbumPage`、`Lyrics`、`Stream` 等）、`Source` trait、设置项与权限类型 |
| `jiyin-net` | 统一网络传输层：全局复用的 keep-alive `ureq::Agent`、GitHub API JSON、统一的 GitHub 镜像 / 加速通道与自动候选竞速、流式落盘下载 `download_to_file`（.part 原子替换与体积上限）、URL 编码与镜像来源设置；`agent_for_url`（远程流媒体共享代理连接池）、`image_agent`（封面短超时无重定向）、`get_github_bytes` 小文件竞速胜出后取消落败镜像线程。播放器下载与封面/插件 HTTP 均复用该层 |
| `jiyin-plugin` | 音源插件：`plugin.json` 清单解析、QuickJS 运行时、TypeScript 类型剥离、`.jplug` 原生解释器、GitHub / zip 安装与社区索引 |
| `jiyin-player` | 播放队列、解码输出、缓存、淡入淡出、真实音频频谱采样与遥测；`AudioEffect` / `EffectChain` 音效扩展点 |
| `jiyin-local` | 本地文件音源（标签、封面、同名 LRC） |
| `jiyin-lyrics` | LRC 解析、逐行与逐字时间轴；`enrich` 模块预留翻译（`Translator`）与注音（`Phoneticizer`）provider 接口 |
| `jiyin-speech` | 播客字幕接口（预留 / 本地转写能力） |
| `jiyin-platform` | Windows 平台层：无边框窗口、托盘、媒体键、单实例、协议注册、WebView2 宿主与子窗口 Z 序 |
| `jiyin-ui` | GPUI 界面与状态：主视图、Now Playing、设置、插件管理、悬浮歌词、主题、轻量 / 重型舞台、样式包、Folia 兼容层 |
| `jiyin-app` | 可执行入口：初始化数据目录、单实例、播放器、托盘、主窗口与后台任务 |
| `jiyin-tsc` | 可选的外置 TypeScript 编译组件 |

## 2. 启动与主循环

```text
jiyin-app/main.rs
  ├─ data_dir()                         %APPDATA%\jiyin（或 JIYIN_DATA_DIR）
  ├─ single_instance / URL scheme       只允许一个实例；处理 mygo-music:// 链接
  ├─ App::load(plugins_dir, data_dir)   jiyin-core + jiyin-plugin + jiyin-player
  ├─ style_pack::init(..., storage_dir) 加载已安装样式包与集中存储位置
  ├─ AppView::new(...)                  GPUI 主视图状态
  ├─ 托盘 / 媒体键 / MCP 桥接线程
  └─ 后台任务：封面、歌词、更新检查、插件社区、Folia 舞台宿主
```

- 每个插件在自己的线程中运行，宿主通过消息通道发起 `Source` 调用并设置超时。
- 界面状态集中在 `AppView`；重型舞台是独立宿主线程，通过同步事件 / 本地 SSE 与主进程交换状态。
- 设置持久化为 `%APPDATA%\jiyin\settings.json`；模型字段序列化为 camelCase。

## 3. 插件体系

### 3.1 音源 / 脚本插件

```text
插件文件夹（plugin.json + index.js/.ts/.jplug）
        │ jiyin-plugin::discover()
        ▼
  Plugin: impl jiyin_core::Source
        │ 调用导出函数（QuickJS 或 .jplug 解释器）
        ▼
  Track / Playlist / Stream / Lyrics ...
```

- JS / TS 运行时以 MyGo Music 插件约定为兼容目标（见 [PLUGINS.md](PLUGINS.md)）。
- `.jplug` 是红尘之音自有的 JSON 指令格式，无需 JS 引擎，适合轻量 API 音源（见 [native-plugins.md](native-plugins.md)）。
- 网络访问遵循 `permissions.network`，进程启动遵循 `permissions.process`。

### 3.2 美化样式包

`crates/jiyin-ui/src/style_pack.rs` 维护 `CATALOG`（`bar` / `rhythm` / `stage`）、安装目录、启用 / 停用集合与在线拉取。插件管理页拆为：

- **已安装**：音源与脚本、美化、舞台、音效四个折叠区；
- **音源 / 美化 / 舞台 / 音效** 在线社区：其中美化页分为「音乐律动」与「音量条 / 播放条」两个独立折叠区；舞台页提供重型舞台组件卡片与 Folia 社区样式列表。

详见 [STYLE_PACKS.md](STYLE_PACKS.md)。

## 4. 舞台系统

- **轻量舞台**：`crates/jiyin-ui/src/now_playing.rs` 中的原生绘制舞台，随播放状态实时渲染。
- **重型舞台**：`folia_embedded.rs`（内嵌 WebView2 宿主与注入脚本）、`folia_stage.rs`（插件管理、资源路径、状态桥接）、`folia_mods.rs`（Folia 社区样式下载、参数投影与 bridge 修补）。
- 两者互斥：重型启用时轻量舞台停止渲染并让出视口；关闭重型立即停止宿主并恢复轻量。详见 [FOLIA_STAGE.md](FOLIA_STAGE.md)。

## 5. 存储与兼容命名

对外项目名为 **红尘之音 / Hongchen Zhiyin**；为兼容既有用户数据与第三方插件，以下内部标识保持稳定：

- 应用数据目录 `%APPDATA%\jiyin` 与便携模式环境变量 `JIYIN_DATA_DIR`；
- 可执行文件名 `红尘之音.exe`（发布包内；构建产物仍为 `jiyin-app.exe`，由打包脚本重命名）；
- URL 协议 `mygo-music://install-plugin`（兼容 MyGo Music 插件链接）；
- MCP 服务器配置键 `jiyin-music`；
- 原生插件格式标识 `jiyin-native/1`。

这些标识仅用于兼容，不代表项目仍使用旧对外名称。重命名数据目录或协议会导致旧设置、插件与第三方链接失效。

## 6. 性能原则

- 不可见页面 / 最小化舞台 / 停用插件时停止渲染与轮询。
- 图片按实际显示尺寸懒加载并受封面质量设置统一约束。
- 频谱与播放遥测按变化或低频下发，不逐帧序列化完整状态。
- 滚动区域固定外层圆角，内层独立滚动，全局预留滚动条槽避免遮挡内容。
- 资源路径解析与下载缓存集中管理；WebView2 缓存可删除重建。
- 舞台社区等长卡片列表按行增量渲染，滚动接近底部自动追加，不一次性布局全部卡片。
- 高频路径避免磁盘与网络等待：舞台自定义背景元数据短 TTL 缓存，安装的 Folia 样式列表缓存并在安装/卸载/启停时失效。
- 插件下载限制体积、解压校验文件数与总展开大小，失败清理临时文件，避免磁盘泄漏与异常包拖垮主进程。

## 7. 未来模块的扩展边界

项目当前不实现翻译注音、音效与可替换播放内核，但边界已经固定，后续模块不需要改动界面状态机：

| 未来能力 | 预留接口 | 接入位置 |
| --- | --- | --- |
| 翻译 | `jiyin_lyrics::enrich::Translator` | 在 `jiyin_lyrics::enrich::apply_translation` 中按行写入 `Line::translation`，只改文本，不改时间轴；悬浮歌词 / 舞台的译文几何与颜色管线保持不变 |
| 注音 | `jiyin_lyrics::enrich::Phoneticizer` + `PhoneticToken` | 返回与原文对齐的 `text/reading` 片段，供悬浮歌词逐字 ruby 和整行注音共用同一套逐字几何算法 |
| 音效 | `jiyin_player::AudioEffect` / `EffectChain` | 解码器之后、输出之前的有序采样处理链；实时路径不得阻塞；切换歌曲时调用 `reset()` |
| 播放内核 / 解码器替换 | `jiyin_player::Player` + `Snapshot` 对外 API，`jiyin_core::Source` 音源接口 | UI、插件与 MCP 只依赖公开 API；`engine.rs` 是唯一直接依赖 rodio 解码/输出的模块，替换内核时保持 `Player` 命令语义、错误与跳曲行为不变 |

内置实现保持轻量、离线优先：翻译与注音 provider、音效处理器和重型舞台组件一样按需启用，未挂载时不加载词典、不占用 CPU、不增加常驻内存。
