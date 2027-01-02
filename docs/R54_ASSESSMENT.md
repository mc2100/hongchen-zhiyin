# R5-4 `jiyin-ui` 拆 crate 依赖耦合评估（只读评估 + 落地结论）

- 范围仓库：`C:\Users\Administrator\Desktop\hczy-refactor`（主项目 `hczy` 未触碰）。
- 评估对象：`jiyin-assets`（`artwork.rs` + `style_pack.rs`）、`jiyin-stage-host`（`folia_stage.rs` / `folia_embedded.rs` / `folia_mods.rs`）、`jiyin-agent-bridge`（`agents.rs`）。
- 规则：不一致依赖立即回滚；仅在 `cargo check -p jiyin-ui --lib`、`cargo check -p jiyin-app`、`cargo test -p jiyin-ui --lib`（基线 167 passed）全绿、改动可控且无循环依赖时才保留拆分；强耦合项只写结论，不硬拆、不留半拆状态。
- 本轮未修改 `app_view/`、`settings_window/`、`floating/`、`now_playing/`、`player_bar.rs`、`i18n.rs`、`engine.rs`、`packaging/`；未做任何 git 写操作；未改动根 `[profile.release]`。

## 1. 本轮门禁实测

环境说明：`cargo` 不在 PATH；`CARGO_TARGET_DIR=build/cargo-target`；本机 Windows SDK / `fxc` 不可用，GPUI d3d11 build script 通过 `GPUI_SHADERS_DIR` 复用预编译 `.cso`（副本在被忽略的 `build/shaders-prebuilt/`）。

| 命令（debug） | 结果 | 说明 / 日志 |
| --- | --- | --- |
| `cargo check -p jiyin-ui --lib` | 通过 | 仅既有 warning（约 134 条）；`build/logs/r54-lib-check-2.log` |
| `cargo check -p jiyin-app` | 通过 | 1 条 manifest warning（`jiyin-speech` 未用）；`build/logs/r54-check-app-2.log` |
| `cargo test -p jiyin-ui --lib` | **阻塞于测试二进制链接** | `collect2.exe: error: ld returned 53 exit status`，无 `undefined reference` / `cannot find -l` 诊断文本；见下 |
| `cargo check --release -p jiyin-app` | 未运行 | 本轮未新增 crate；release 门禁留待拆分落地时补跑 |

测试链接阻塞的判断：
- 同一 debug target 今日早些时候测试曾通过：`build/logs/r55-test-ui-final.log`（11:58，166 passed）、`build/logs/r53-baseline-test.log`（13:16，166 passed）。
- 本轮未改动任何源码；失败发生在链接阶段，所有 `-L` 搜索路径与原生库（`libgpui.a`、`libring_core_…a`、`libquickjs.a`、WebView2 加载库）均在位，ld 却以 53 静默退出。结合另有 agent 并发改源码/构建、共享 target 目录被反复重建与清理，判断为**并发构建/清理导致的共享 debug target 环境问题**，非本轮代码引入。
- 受此影响，本轮无法取得「lib test 全绿」的落地门禁，按规则不保留任何新拆分。

## 2. 候选一：`jiyin-assets`（`artwork.rs` 1574 行 + `style_pack.rs` 929 行）

### 2.1 外部依赖（workspace crate / 第三方）

**`artwork.rs`**
- workspace crate：`jiyin_core::Source`（`SOURCES` 静态持有 `Arc<dyn Source>`）；`jiyin_platform::data_dir`；`jiyin_net::image_agent`。
- 第三方：`gpui_kit::{App, Image, ImageFormat, ImageSource}`；`image`；`url`；`ureq`；`std`。

**`style_pack.rs`**
- workspace crate：`jiyin_net::{download_to_file, is_github_url, get_github_text, get_text, NetError}`。
- 第三方：`zip`；`serde_json`；`std`（collections / io / path / sync / time）。

### 2.2 `crate::` 内部依赖清单（逐项）

| 模块 | 内部符号 | 性质 | 定义位置 |
| --- | --- | --- | --- |
| `artwork.rs` | `crate::settings::clamp_cover_scale` | 纯函数，`percent.clamp(10, 200)` | `settings.rs:2347` |
| `style_pack.rs` | `crate::settings::FloatingBarStyle` | 纯 serde 枚举（`Serialize/Deserialize`，单位变体） | `settings.rs:456` |
| `style_pack.rs` | `crate::settings::FloatingRhythmStyle` | 纯 serde 枚举 | `settings.rs:486` |

除上述 3 项外，两个模块不引用 `crate::` 下任何其他模块。

### 2.3 与 AppView / settings / i18n 的耦合点

- **AppView**：无直接引用；不持有 `AppView` / `Window` / `View` 句柄。
- **settings**：仅上述 1 个纯函数 + 2 个纯 serde 枚举；不读取 `Settings` 结构体字段，无回调/监听器。
- **i18n**：无功能耦合；`PackInfo` 内置静态 `zh/en` 文案，不调用 `i18n.rs`。
- 其他内部模块：无。

### 2.4 最小依赖倒置方案（若下一轮落地）

1. **下沉纯数据/纯函数到基础层**（`jiyin-core` 或新建 `jiyin-common`）：
   - 枚举 `FloatingBarStyle`、`FloatingRhythmStyle`（连同 derive）；
   - 纯函数 `clamp_cover_scale`。
   - `settings.rs` 以 `pub use jiyin_core::{…}` 重导出，保持 `crate::settings::FloatingBarStyle` / `…RhythmStyle` / `…clamp_cover_scale` 既有路径不变，`floating/`、`settings_window/` 等调用点零改动。
2. **新建 `crates/jiyin-assets`**：
   - 迁移 `src/artwork.rs`、`src/style_pack.rs`；
   - 依赖：`jiyin-core`、`jiyin-platform`、`jiyin-net`、`gpui-kit`、`image`、`url`、`ureq`、`zip`、`serde_json`、`serde`；
   - 原 `pub(crate)` 项放宽为 `pub`；模块内 `#[cfg(test)]` 测试随文件迁移。
3. **`jiyin-ui` 侧保持原路径**：
   - `Cargo.toml` 增加 `jiyin-assets` 依赖；
   - `lib.rs`：`mod artwork { pub use jiyin_assets::artwork::*; }`、`mod style_pack { pub use jiyin_assets::style_pack::*; }`，外部既有 `crate::artwork::…`、`crate::style_pack::…` 路径不变；
   - 删除旧 `src/artwork.rs`、`src/style_pack.rs`。
4. **依赖图**：`jiyin-assets → {core, platform, net, gpui-kit, 第三方}`；`jiyin-ui → jiyin-assets`。无环（`core/platform/net` 不依赖 ui）。

### 2.5 工作量与风险

- 工作量：前置下沉基础层约半小时到一个专注时段；新 crate 接线 + debug check / lib test / release 冒烟约一个专注时段。
- 风险点：`artwork` 的 `ImageSource` 资产生命周期挂在 `gpui-kit` 句柄上，跨 crate 后语义不变；`style_pack` 全局目录槽位 `init(..)` 仍须在启动早期调用（现状不变）。
- 静态判断：**可拆、三者中耦合最轻**。

### 2.6 本轮结论

本轮未能在全绿门禁（debug check + app check + lib test 166 全过）下验证，按「不一致依赖立即回滚」**不落地新 crate**。建议测试链接环境恢复后，把 `jiyin-assets` 作为 R5-4 首个落地 crate，按 2.4 方案执行。

## 3. 候选二：`jiyin-stage-host`（`folia_stage.rs` 1667 / `folia_embedded.rs` 1205 / `folia_mods.rs` 2006 行）

### 3.1 外部依赖

- `folia_stage.rs`：`std`（io / net / path / sync / thread / time）；不直接链接第三方渲染库。
- `folia_embedded.rs`：`tao`（event_loop / window / platform / windows）、`wry`（WebViewBuilder / raw_window_handle / dpi / http）、`std`。
- `folia_mods.rs`：`jiyin_net`（`get_text` / `download_to_file`）、`zip`、`serde`、`serde_json`、`std`。

### 3.2 `crate::` 内部依赖清单

| 模块 | 内部符号 | 说明 |
| --- | --- | --- |
| `folia_stage.rs` | `crate::settings::Settings` | 函数参数 `&settings`，直接按字段名读 `settings.floating` 下重型舞台切片（见 3.3） |
| `folia_stage.rs` | `crate::settings::{hv_get, hv_str}` | 参数化取值 + 默认目录兜底 |
| `folia_stage.rs` | `crate::folia_mods`、`crate::folia_embedded`、`crate::style_pack` | 模块内聚调用 |
| `folia_embedded.rs` | `crate::folia_mods::bridge_script`；目录助手经 `style_pack::install_dir` | 无 settings / i18n 直接引用 |
| `folia_mods.rs` | `crate::style_pack::{install_dir, fetch_text_channel, is_github_resource, underlying_github_url}` | 无 settings / i18n 直接引用 |

模块内聚方向：`style_pack ← folia_mods ← folia_embedded ← folia_stage`；`folia_stage` 同时直连 `folia_embedded`。

### 3.3 与 AppView / settings / i18n 的耦合点

- **settings 强耦合**：`folia_stage` 直接读取 `FloatingSettings` 中约 40 个重型舞台字段——`heavy_stage_params`（`BTreeMap<String,f32>`）、`heavy_stage_text_params`（`BTreeMap<String,String>`）、`heavy_stage_lyrics_style`、`heavy_stage_style`，以及 `translation` / `lyrics` / `font` / `bar_*` / `rhythm_*` 等字段；`hv_get/hv_str/hv_def` 又依赖 `settings.rs` 内的 `hv_bg_defs / hv_common_defs / hv_mode_defs` 默认目录（纯数据，但体积不小）。
- **AppView**：舞台宿主由 AppView 持有与交接（轻量舞台让位、启动/停止/配置推送），模块本身不写 `AppView` 类型名；状态路由跨 `app_view / now_playing / floating`。
- **i18n**：无 `rust-i18n` 调用；`zh: bool` 由调用方传入。

### 3.4 倒置方案（本轮之外）与工作量

1. 在基础 crate 定义重型舞台配置快照结构体 `HeavyStageConfig`（或 trait `HeavyStageProvider`），把 `folia_stage` 读取的字段集合整体搬入；`app_view/settings` 在调用前填充。
2. `hv_get/hv_str/hv_def` + 默认目录一并下沉到基础 crate（纯数据/纯函数）。
3. `stage-host` 依赖：`core`、`assets`（目录/文本通道助手）、`tao`、`wry`；不再依赖 `settings`。
4. 前置改动涉及 `settings.rs` / `floating` 类型（本轮其他 agent 禁止改动范围），并需回归重型舞台启动、中途切换、参数调节全链路。

工作量：**中到大**；需先完成配置结构体抽取与调用点改造，再迁移 crate。

### 3.5 本轮结论

**暂缓 / 需先依赖倒置**。与 `settings.floating` 重型舞台切片及默认目录强耦合，本轮不硬拆、不留半拆状态。

## 4. 候选三：`jiyin-agent-bridge`（`agents.rs` 3707 行）

### 4.1 外部依赖

- workspace crate：`jiyin_core`（`Album/AlbumPage/Artist/ArtistPage/Playlist/SearchKind/Show/Source/Station/Track/Playback` 等模型）；`jiyin_player::{Player, Repeat}`。
- 第三方：`serde_json`；`std`（net / io / collections / hash / time）。
- 备注：`use gpui_kit::*;` 为遗留 glob，未实际使用任何 GPUI 运行时类型（后续可单独清理）。

### 4.2 `crate::` 内部依赖清单

| 内部符号 | 性质 | 定义位置 |
| --- | --- | --- |
| `crate::radio_name` / `crate::radio_parts` | 纯字符串助手 | `lib.rs` |
| `crate::settings::Language` | 纯 serde 枚举（`lib.rs` 已在 crate 根 `pub use settings::Language`） | `settings.rs:49` |

### 4.3 与 AppView / settings / i18n 的耦合点

- **AppView 通道契约**：`AgentHost`（`Arc`）由 `AppView` 持有；`AgentUiCall` 的 mpsc 通道枚举各变体由 `app_view/actions` 路由到 UI 动作（Show / Search / Playlist / Toast 等）；`settings_window` 读取 `AgentActivity` 状态列表。
- **Player 耦合**：`ServeCtx` 直接持有 `Player`，20+ 个工具处理器直接调用播放 / 搜索 / 音源方法；同时持有 `Arc<dyn Source>` 列表。
- **settings**：仅 `Language` 枚举；不读 `Settings` 字段；`set_enabled` 读写自身静态开关，初始值直读 `settings.json`（不依赖 `Settings` 结构）。
- **i18n**：无 `i18n.rs` 调用；`ago` / `localize_activity` 由调用方传入 `Language` / `zh`。

### 4.4 倒置方案（本轮之外）与工作量

1. `radio_name/radio_parts`、`Language` 下沉基础 crate。
2. `AgentUiCall` 命令枚举现状已自包含，可保留在 bridge crate；`AppView` 侧只做消费者，桥接与 UI 之间仅过通道消息。
3. 为工具处理器定义 `PlayerControl` / `SourceQuery` trait（播放控制、搜索、单曲/专辑/歌单/电台查询），app 层实现后注入 trait 对象，替换 `ServeCtx` 对具体 `Player` 的直接调用。

工作量：**中**；Player 调用面广，trait 抽取需逐一核对返回类型。

### 4.5 本轮结论

**暂缓 / 需先依赖倒置**。与 AppView 通道契约、Player 直接调用面耦合，本轮不硬拆。

## 5. 总体结论与建议顺序

| 候选 crate | 内部耦合 | AppView 耦合 | settings 耦合 | i18n 耦合 | 本轮结论 |
| --- | --- | --- | --- | --- | --- |
| `jiyin-assets` | 1 纯函数 + 2 纯枚举 | 无 | 仅纯数据/纯函数 | 无 | 可拆；门禁恢复后优先落地 |
| `jiyin-stage-host` | 三模块互调 + 依赖 assets 目录助手 | 舞台生命周期交接 | 强：约 40 字段 + 默认目录 | 无 | 暂缓 / 先抽配置快照与下沉默认目录 |
| `jiyin-agent-bridge` | 2 纯助手 + 1 纯枚举 | 通道契约 + 状态列表 | 仅枚举 | 无 | 暂缓 / 先抽 Player/Source 控制 trait |

建议落地顺序：`jiyin-assets` →（基础层沉淀可复用类型后）`jiyin-agent-bridge` → `jiyin-stage-host`。

## 6. 本轮改动与回滚情况

- **实际拆出 crate**：无。
- **新增文件**：仅本文件 `docs/R54_ASSESSMENT.md`。
- **未做**：新建 crate、迁移源模块、修改既有源码 / 任何 `Cargo.toml`；未触碰主项目 `hczy`；未做 git 写操作；未改根 release profile。
- **回滚**：无需回滚（未产生待回滚的源码 / 配置改动）。
- **环境临时产物**（均在被 `.gitignore` 忽略的 `build/` 下）：`build/shaders-prebuilt/`（预编译 `.cso` 副本）；`build/logs/r54-*.log`（本轮门禁日志）。
