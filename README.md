# 红尘之音 · Hongchen Zhiyin

<p align="center">
  <img src="ico/icon.png" alt="红尘之音图标" width="128" />
</p>

<p align="center">
  <strong>本地优先、可扩展、高性能的 Rust + GPUI 桌面音乐播放器</strong><br />
  Windows 10 / 11 (x64) · Rust 1.89+ · AGPL-3.0-or-later
</p>

<p align="center">
  <a href="https://github.com/mc2100/hongchen-zhiyin/releases/latest">下载最新版本</a> ·
  <a href="docs/PLUGINS.md">插件开发</a> ·
  <a href="docs/STYLE_PACKS.md">美化样式包</a> ·
  <a href="docs/FOLIA_STAGE.md">Folia 重型舞台</a> ·
  <a href="docs/ATTRIBUTION.md">上游与致谢</a>
</p>

---

## 简介

**红尘之音**（曾用内部代号 `jiyin`）是一款面向 Windows 的本地桌面音乐播放器，使用 Rust 从零重写，界面基于 GPUI / GPUI Kit。项目追求原生性能、低内存占用与可扩展的插件体系：本地曲库开箱即用，在线音源通过兼容 MyGo Music 的插件接入，播放条 / 音量条 / 音乐律动与重型舞台通过可下载的样式包和舞台组件按需安装。

> 本项目是一个独立实现，**不是 MyGo Music 或 Folia 的官方版本，也不是它们的 fork**。项目参考了 MyGo Music 的界面组织与插件接口约定，并集成了 Folia 的原版重型舞台渲染器与社区样式生态；所有上游致谢、许可与自身贡献边界见 [docs/ATTRIBUTION.md](docs/ATTRIBUTION.md)。

## 主要特性

- **本地音乐**：MP3 / FLAC / Ogg Vorbis / WAV，以及 M4A / AAC；读取标签、封面与同名 `.lrc` 歌词。
- **在线音源插件**：兼容 MyGo Music 插件清单、导出方法与 `host` 运行时接口，可直接安装社区 JS / TS 音源插件；内置轻量原生 `.jplug` 插件格式，无需 JS 引擎即可运行。
- **播放系统**：队列、随机 / 循环、播放列表、喜欢、电台 / 播客接口、音频缓存、淡入淡出、响度与恢复上次会话。
- **Now Playing**：歌词 / 舞台双视图、逐字歌词、专辑封面滑动切换、评论与歌曲信息。
- **原生轻量舞台**：Flow、Steps、Tilt 等实时歌词舞台，使用真实音频频谱驱动律动与进度条效果。
- **Folia 重型舞台**：按需下载的 WebView2 同进程宿主，嵌入 Folia 原版渲染器与演出界面（不重绘界面），支持社区创意工坊样式与演出参数；沿用红尘之音原有顶栏、标签栏与底部播放栏。
- **美化样式包**：进度条 / 音量条只内嵌「极简圆角」「极简方条」两种；其余条样式与全部音乐律动样式以 `.jpack` 插件形式在「插件 → 美化」在线下载。
- **悬浮歌词**：单实例桌面悬浮歌词，横排 / 竖排、逐字高亮、翻译 / 注音、工具条自动隐藏与锁定、透明度硬上限。
- **多语言与 MCP**：简体中文 / English；内置 MCP 桥接，可让编码智能体查询正在播放、控制播放与创建播放列表。
- **集中式插件存储**：可在「设置 → 常规 → 插件集中存储位置」选择目录，下载的样式包、舞台组件、Folia 社区样式与 WebView2 缓存统一存放在该目录的 `style-packs/` 下并按类别分目录。

## 下载与安装

前往 [GitHub Releases](https://github.com/mc2100/hongchen-zhiyin/releases/latest) 下载：

| 版本 | 说明 |
| --- | --- |
| **安装版** `HongChenZhiYin-v<version>-win-x64-Setup.exe` | NSIS 安装程序，安装到当前用户目录，不需要管理员权限；创建开始菜单与可选桌面快捷方式；卸载不删除个人数据。 |
| **纯净便携版** `HongChenZhiYin-v<version>-win-x64-portable.zip` | 解压即用，**不包含任何本地预装插件、社区样式、缓存或用户配置**；只带主程序、许可证与说明。首次打开后可在「插件」页按需下载美化样式包、重型舞台组件和 Folia 社区样式。 |

**纯净版如何补全功能**

1. 启动 `jiyin.exe`（或 `jiyin-portable.cmd` 以把数据写到同目录 `data/`）。
2. 打开 **插件 → 美化**：内置 GitHub 样式包社区会自动加载，展开「音乐律动」或「音量条 / 播放条」即可逐个下载安装。
3. 打开 **插件 → 舞台**：顶部的 Folia 重型舞台组件卡片可查看详情并下载；安装后在「已安装 → 舞台」中启用 / 停用 / 卸载，舞台社区样式可在页面下方浏览安装。
4. 打开 **插件 → 音源**：浏览或添加 MyGo Music 兼容音源社区 / GitHub 仓库并安装。

> 所有下载均来自项目 `main` 分支下的 `style-packs/` 目录、Folia 社区服务或用户自行添加的社区链接；应用不随安装包分发任何第三方音源凭据或预装样式。

## 项目文档

| 文档 | 内容 |
| --- | --- |
| [docs/PLUGINS.md](docs/PLUGINS.md) | MyGo Music 兼容音源 / 脚本插件：清单字段、导出接口、`host` API、安装方式、兼容边界 |
| [docs/native-plugins.md](docs/native-plugins.md) | 红尘之音原生 `.jplug` JSON 插件语言参考 |
| [docs/STYLE_PACKS.md](docs/STYLE_PACKS.md) | `.jpack` 美化样式包、`index.json`、GitHub 托管方式与本地存储布局 |
| [docs/FOLIA_STAGE.md](docs/FOLIA_STAGE.md) | Folia 重型舞台的嵌入架构、组件目录、兼容层、社区样式与已知边界 |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | 工作区 crate 划分、播放 / 插件 / 样式 / 舞台数据流 |
| [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) | 构建环境、常用命令、调试变量、发布与打包流程 |
| [docs/MAINTENANCE.md](docs/MAINTENANCE.md) | 重构 / 性能自检提示词、提交前检查清单与未来模块边界 |
| [docs/ATTRIBUTION.md](docs/ATTRIBUTION.md) | 上游项目、第三方组件、许可与红尘之音的独立贡献说明 |
| [docs/CHANGELOG.md](docs/CHANGELOG.md) | 开发里程碑纪事（历史英文记录） |
| [CONTRIBUTING.md](CONTRIBUTING.md) / [SECURITY.md](SECURITY.md) | 参与贡献与漏洞报告说明 |

## 从源码构建

前置要求：

- Windows 10 / 11 x64
- Rust 1.89 或更新版本（stable，MSVC toolchain）
- Visual Studio Build Tools（MSVC 链接器与 Windows SDK）
- 首次运行 Folia 重型舞台时需要系统已安装 Microsoft Edge WebView2 Runtime（Windows 11 通常自带）

```powershell
# 调试运行
cargo run -p jiyin-app

# Release 构建（工作区默认成员不包含 app，需要显式指定 -p）
cargo build --release -p jiyin-app
# 产物：target\release\jiyin-app.exe，发布时重命名为 jiyin.exe
```

常用检查：

```powershell
cargo check --release -p jiyin-app
cargo test -p jiyin-core -p jiyin-plugin -p jiyin-player -p jiyin-ui
```

安装版与便携版由 `scripts/build-release.ps1` 统一生成（调用 NSIS `makensis`）。详见 [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)。

## 仓库结构

```text
.
├── crates/
│   ├── jiyin-core      音乐模型、Source trait、设置项类型
│   ├── jiyin-plugin    JS/TS 音源插件运行时、清单、安装、社区索引、原生 .jplug
│   ├── jiyin-player    队列、播放引擎、缓存、频谱采样
│   ├── jiyin-local     本地文件音源
│   ├── jiyin-lyrics    LRC 解析、逐行 / 逐字时间轴
│   ├── jiyin-speech    播客字幕接口
│   ├── jiyin-platform  Windows 窗口、托盘、媒体键、单实例、WebView2 宿主
│   ├── jiyin-ui        GPUI 界面、主题、Now Playing、悬浮歌词、Folia 嵌入与样式包
│   ├── jiyin-app       应用入口、状态与窗口装配
│   └── jiyin-tsc       可选的 TypeScript 编译辅助组件
├── docs/               架构、插件、样式包、舞台、归因与开发文档
├── examples/           原生插件示例（apple-previews）
├── ico/                应用图标
├── packaging/          NSIS 安装脚本、便携启动脚本与说明
├── scripts/            发布打包脚本
├── style-packs/        随 GitHub 发布的样式包索引与 .jpack（不含本地用户数据）
├── vendor/             随仓库构建的 GPUI 与 WebView2 绑定源码
├── Cargo.toml / Cargo.lock
└── LICENSE             AGPL-3.0
```

## 数据目录与兼容性

- 应用数据默认位于 `%APPDATA%\jiyin`（目录名保留历史内部代号，确保旧版本设置、插件与缓存升级后不丢失）。
- 插件集中存储位置可在设置中修改；默认是 `%APPDATA%\jiyin\style-packs\`。该目录下按类别存放：
  - `*.jpack`：美化样式包安装记录；
  - `stage-folia/`：Folia 重型舞台 WebView2 运行时组件；
  - `folia-mods/`：Folia 社区样式插件；
  - `.stage-folia-webview2/`：WebView2 运行缓存（可重建）。
- 为兼容既有安装，可执行文件名、URL 协议 `mygo-music://`、MCP 配置名 `jiyin-music` 与数据目录名 `jiyin` 保持稳定；对外项目名称统一为 **红尘之音 / Hongchen Zhiyin**。

## 路线图

- 持续完善 MyGo Music 兼容音源插件与 Folia 社区样式的底层兼容性（按通用机制修复，不针对单个样式打补丁）。
- 评估接入 Folia 音源能力，同时继续扩展红尘之音自有音源与第三方音源插件生态。
- 优化内存、GPU 与磁盘占用，降低大列表滚动与长时播放的开销。
- 完善安装包签名与自动更新体验。

## 许可证与致谢

本项目以 **GNU Affero General Public License v3.0 or later（AGPL-3.0-or-later）** 发布，详见 [LICENSE](LICENSE)。

特别致敬并感谢以下上游项目（详见 [docs/ATTRIBUTION.md](docs/ATTRIBUTION.md)）：

- **MyGo Music**（`egoist/mygo-music`）：界面组织、交互范式与音源插件接口的重要参考，使社区插件生态能够以兼容方式在红尘之音中运行。
- **Folia**（`chthollyphile/folia-major`）：提供原版重型舞台渲染器、演出界面与社区创意工坊样式生态；红尘之音仅实现宿主嵌入、数据下发与生命周期管理，不冒充 Folia 官方实现。
- 所有 Rust / GPUI / WebView2 / 音频编解码等开源依赖的作者与维护者。

红尘之音自身的播放内核、GPUI 界面、悬浮歌词、样式包系统、舞台宿主、原生插件语言与工程实现均为独立开发成果；详见归因文档中的贡献边界说明。
