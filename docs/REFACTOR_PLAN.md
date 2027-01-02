# 红尘之音 · 重构分支优化方案（结合代码评审 + UI 设计评审）

> 适用分支：`C:\Users\Administrator\Desktop\hczy-refactor`（独立隔离的重构分支项目）
> 基线版本：v0.1.4（对应主项目 commit `dc850dc`）
> 输入文档：《红尘之音（寂音）项目代码评审与优化建议》《红尘之音 UI 设计评审：优点、问题与改进路线》
> 状态：**方案待确认，尚未改任何业务代码**

---

## 一、分支隔离与工作方式（已落实）

| 项目 | 主项目（冻结保护） | 重构分支（新项目） |
| --- | --- | --- |
| 目录 | `C:\Users\Administrator\Desktop\hczy` | `C:\Users\Administrator\Desktop\hczy-refactor` |
| Git | 原仓库，remote `mc2100/hongchen-zhiyin`，分支 `main` | 独立 `git init -b main`，只有 1 个基线提交，**未配置任何 remote**（不会误推） |
| 源码 | 原样保留 | 仅复制 Git 跟踪的 4249 个文件（`crates/`、`vendor/`、`style-packs/`、`docs/`、`packaging/`、`scripts/`、`ico/`、`.github/`、`Cargo.*` 等），文件哈希与主项目逐项一致 |
| 不复制的内容 | — | `build/`（24GB 构建缓存）、`archive/`（2.2GB）、`backups/`（2.2GB）、`dist/`、原 `.git` 历史 |
| 本地工作目录 | 原样 | 新建空目录 `build\cargo-target`、`dist\`、`backups\`、`archive\`，构建/打包/备份/归档全部落在重构分支自己的目录内 |
| 运行数据 | `%APPDATA%\jiyin` | 开发调试统一用 `JIYIN_DATA_DIR` 指向独立测试目录，避免与原版共用 `settings.json` / 插件目录 |

**工作规则**

1. 重构分支内所有开发、编译、备份、打包只作用于 `hczy-refactor`，**不向 `hczy` 写入任何文件**；主项目保持冻结，只应对线上致命问题做最小修复。
2. 构建缓存指向分支自身：`$env:CARGO_TARGET_DIR = "C:\Users\Administrator\Desktop\hczy-refactor\build\cargo-target"`；`scripts\build-release.ps1` 已按仓库根目录推导 `build\cargo-target` 与 `dist`，天然隔离。
3. 节奏：每批改动先 `cargo check --release -p jiyin-app`（必要时 `cargo test`），**一步或一批改完再统一做 release 构建**，不零碎全量编译。
4. 每个里程碑结束：`git commit` + 本地 tag（`r1`…）；出可执行版本时按现有硬规则做备份（分支自己的 `backups\jiyin.exe` + `jiyin.rNN.bak.exe`）。
5. 重构期间**不推送 GitHub、不发布 Release**；发布规则（本地备份 → 推 `main` → 新建对应 tag 与 Release 资产）只在“重构版晋升为主项目”时执行一次。
6. 晋升条件：下文第七节回归清单全部通过 + 性能指标不劣于基线；晋升后原 `hczy` 目录保留作为可回退存档。

---

## 二、总原则

- **先止血、再提速、再立底座、后拆结构**：正确性缺陷最便宜，先修；性能与离线 I/O 次之；设计 token/组件层是后续所有 UI 改动的地基；巨型文件与 `AppView` 拆分放最后（收益大但风险高，需在前面建好测试与 token 护栏）。
- **行为不变式**：所有既有功能 1:1 保留；用户已确认的布局尺寸、交互逻辑、悬浮歌词字形算法、Folia 原生 UI 嵌入方式等基线不动；只做评审指出的问题项。
- **小步可回退**：每一步都对应独立 commit；结构拆分类步骤只搬不改逻辑（pure move），保证 `cargo check` 通过、测试全绿。
- **可度量**：每个性能/稳定性结论都要有前后对比（线程数、`JIYIN_MEM` live/peak 曲线、WebView2 进程数、拖动一致性、CPU 占用）。
- **规范落档**：新增 `docs/DESIGN_SYSTEM.md`（token/组件/状态矩阵约定）与 `docs/REFACTOR_NOTES.md`（每步改了什么、怎么验证）。

---

## 三、里程碑总览

| 里程碑 | 主题 | 对应评审项 | 预估 | 风险 |
| --- | --- | --- | --- | --- |
| R0 | 基线准备（已完成复制，补基线度量） | — | 0.5 天 | 低 |
| R1 | 正确性与稳定性止血 | B1 B2 B3 B5 更新校验 小 bug 表 B6 | 2–3 天 | 低 |
| R2 | 性能与内存 | C2 C3 C4 C5 C6 C7 B4 | 3–4 天 | 中 |
| R3 | 设计系统底座 | UI P0-1/2/3/4、选中态、可访问名 | 2–3 天 | 中（视觉回归） |
| R4 | 信息架构与交互 | UI P1-1/2/3/4、P2-1、焦点、滚动条、动效层级 | 3–4 天 | 中 |
| R5 | 结构拆分与重绘粒度 | A3 → A4 → A1+C1 → A2 → A5 | 6–8 天 | 高（需分批） |
| R6 | 全量验收、发布与晋升 | 回归清单、Release、备份、GitHub | 1–2 天 | 中 |

> R1–R4 每完成一个里程碑即可独立出一个候选版本备份；R5 按子步骤拆成 3–4 个内部小版本。

---

## 四、分里程碑详细步骤

### R0 · 基线准备（复制已完成，剩余度量）

- **R0-1 分支已建**：`hczy-refactor` 已初始化、基线提交 `fef3d5d`、`cargo metadata` 校验 11 个 workspace 包解析正常、index 与主项目一致。
- **R0-2 基线度量（改代码前先记录）**：
  - 用分支构建一次现状 release（只此一次），记录：空闲/播放/歌词页驻留内存、线程数、WebView2 子进程数、播放态 CPU/GPU。
  - 打开 `JIYIN_MEM` 打点跑 2 小时播放与 30 分钟歌词页停留，存一份 live/peak 曲线作为 C5/C6 对比基线。
  - 记录 `cargo test` 基线（129 个测试）通过情况。
- **验收**：`docs/REFACTOR_NOTES.md` 写入基线数据表。

---

### R1 · 正确性与稳定性止血（P0，局部可回退）

#### R1-1 重型舞台预热逻辑修复（B1）
- 位置：`crates/jiyin-ui/src/app_view.rs:4023-4024、4063-4133、4120-4124`；顺手修 `folia_stage.rs:345` 两条语句挤一行的格式。
- 做法：
  1. `!visible` 分支首行补 `heavy_stage_prewarm` 开关判断，把 `allowed` 统一为 `heavy && visible_window && (wants_stage && now_playing || heavy_stage_prewarm)`。
  2. 增加 `prewarm_suppressed: bool`：预热满 300 秒 `stop()` 后置位，直到用户再次切入 Stage 或重新打开 Now Playing 才清除，杜绝“停歌词页每 5 分钟重启一次 WebView2”。
- 验收：`heavy_stage_prewarm=false` 且停在 Now Playing 时无 `msedgewebview2` 子进程；预热超时后 10 分钟内不自动重启；切入 Stage 正常启动。

#### R1-2 插件死循环可打断 + 不泄漏线程（B2）
- 位置：`crates/jiyin-plugin/src/runtime.rs:147-149、234-265`；`plugin.rs:298-306`；`crates/jiyin-player/src/ahead.rs:135-150`。
- 做法：
  1. `Runtime::new()` 后 `rt.set_interrupt_handler(...)`，读取 `Arc<AtomicBool>`（或截止时刻）。
  2. `Worker::call` 超时置位中断标志；`close()` 同样置位，线程可自行退出。
  3. 引擎侧 `Ahead::take` 改 `wait_timeout`，超时返回 `None` 走正常失败/跳过路径。
- 验收：新增集成测试——加载 `while(true){}` 插件，调用在超时内返回错误；重复 20 次超时后进程线程数与内存不增长；`Ahead` 超时不再卡“永远加载”。

#### R1-3 进度条 seek 合并串行（B3）
- 位置：`crates/jiyin-player/src/engine.rs:1350-1401`。
- 做法：改为**单条常驻 seek 线程** + `Mutex<(u64, Duration)>` 最新目标槽 + `Condvar`；新请求覆盖旧值，线程只执行最新 `(gen, pos)`；`SeekLanded` 按 gen 恢复播放；拖动期间只在第一次请求时 `pause()`。
- 验收：连续拖动 100 次松手后音频位置与 UI 完全一致；期间输出不被反复掐断；无 `jiyin-seek` 线程堆积。

#### R1-4 自动更新安全加固
- 位置：`crates/jiyin-ui/src/updates.rs:83-110、135-148`；`crates/jiyin-app/src/main.rs:106-108`。
- 做法：
  1. 下载安装包后强制校验 Release 的 `SHA256SUMS.txt`，不通过不写 `pending.json`。
  2. 自更新默认直连，不走镜像。
  3. `pending.json` 原子写（唯一临时名 + rename）；启动执行前校验 `path` 必须位于 `updates/` 目录内。
- 验收：构造错误哈希/越界路径/镜像源三种用例均被拒绝；正常更新流程走通。

#### R1-5 评审表内小 bug 四处
- `page_cache.rs:72-80`：`day_of()` 改用 `jiyin_platform::local_time()` 本地偏移（或本地日期字符串），不再硬编码 UTC+8。
- `page_cache.rs:199-210`：`get` 命中即刷新顺序（移到末尾/访问时间戳），实现真正 LRU。
- `agents.rs:237-246`：开关状态改存 `AgentHost` 内存原子变量，不再每次调用读盘解析 `settings.json`。
- `settings.rs:2349-2363`：临时文件名带 pid/序号（与 `page_cache` 一致），为 C2 后台写铺路。

#### R1-6 常驻线程去 `lock().unwrap()`（B5 前半）
- 位置：`engine.rs / ahead.rs / download.rs / plugin.rs` 中常驻线程路径的 `.lock().unwrap()`，全部改 `unwrap_or_else(|e| e.into_inner())`（与 `folia_stage.rs` 现有风格统一）。`panic = "abort"` 暂保留，等 R5 结构稳定后再评估是否切 `unwind`。

#### R1-7 MCP 代理端口鉴权（B6）
- 位置：`crates/jiyin-ui/src/agents.rs:197-229、248-330`。
- 做法：仅功能开启时才 `bind`；`agents.port` 写成 `{"port":..,"token":"..."}`（同步更新本仓库内读取端）；`agent/hello` 必须带 token；`set_read_timeout`、连接数上限 16、单行 1MB 上限。
- 验收：关闭功能时无监听端口；无 token 请求被拒；超长行/超时连接被断开且线程回收。

**R1 收尾**：`cargo check` → `cargo test` → 一次 release 构建 → 按控件级验收逐条手测 → commit `R1` → 备份 `backups\jiyin.exe`。

---

### R2 · 性能与内存（不动结构，先拿收益）

#### R2-1 写盘后台化与设置防抖（C2）
- 位置：`page_cache.rs:408-435、271-288`；`settings.rs:2349-2363`（84 处调用）；`app_view.rs:3770-3786`。
- 做法：
  1. 一个常驻写线程收 `(key, json)`，同 key 只留最新合并写入；`persist` 只做轻量拷贝投递。
  2. `disk_get` 改 `background_spawn`，`prefetch_missing_covers` 调用链不再同步读盘。
  3. `Settings::save()` 加 300ms 防抖 + 紧凑 JSON + 后台原子写，滑杆/舞台调参连续触发只落盘一次。
- 验收：拖滑杆时 UI 线程无文件写入（打点验证）；杀进程前 300ms 内的改动在正常退出路径 flush；设置保存次数降一个量级。

#### R2-2 封面预取轻量化（C3）
- 位置：`app_view.rs:3735、3754、3793-3818`。
- 做法：封面预取走轻量调用（只取首屏或直接 `cover` 字段），串行低优先级，拿到第一张即停；路由切换丢弃未完成任务。
- 验收：冷启动首页/侧栏首个可见封面出现时间不劣于基线且不再排在用户点击请求之前。

#### R2-3 FFT 移出音频回调线程（C4）
- 位置：`crates/jiyin-player/src/spectrum.rs:118-193、274-288`。
- 做法：`Metered::next` 只做单声道混音 + 拷入无锁环形缓冲（或每块 mpsc 发一次）；FFT/色度分析放独立分析线程；改 f32；`chroma` 的 `log2` 预计算成频率→音级查表。
- 验收：音频线程每块耗时 < 50µs（打点）；高负载下无爆音；频谱律动观感与基线一致。

#### R2-4 `Arc<Track>` / `Arc<Snapshot>`（C5）
- 位置：`engine.rs:2160-2185`；`app_view.rs:1078`。
- 做法：`Snapshot.track` 改 `Option<Arc<Track>>`，仅 `gen` 变化时替换；`sync()` 只在字段变化时写入；`snapshot()` 返回 `Arc<Snapshot>`（写时 `Arc::make_mut`）。
- 验收：100ms tick 不再克隆 `Track`/`HashMap`；播放态 CPU 与分配计数下降。

#### R2-5 内存回收策略与泄漏点排查（C6）
- 位置：`crates/jiyin-platform/src/lib.rs:552-564`；`app_view.rs:1035-1045、1230-1237`。
- 做法：
  1. `trim_memory` 只在“最小化一次”和用户手动操作时执行，取消暂停态每 60 秒/最小化每 30 秒的周期调用。
  2. 用 `JIYIN_MEM` live/peak 曲线定位真实增长：`link_covers / playlist_covers / missing_covers`、`line_covers`、`W_CACHE`、`next_est` 是否存在只增不减键。
  3. `W_CACHE / C_W_CACHE` 溢出整表 `clear()` 改简单 LRU，避免整轮重新 `shape_line`。
- 验收：播放 2 小时 live 堆增长趋平；暂停→播放、最小化→还原无集中硬缺页卡顿；内存不再随时间持续抬升。

#### R2-6 `jiyin-net` 细节（C7）
- 位置：`crates/jiyin-net/src/lib.rs:84-86、209-228、339-345`。
- 做法：`is_github_url` 改 `Url::parse` 校验 host；小文件竞速加取消标志（首个成功后其余尽早退出 `take()`）；`download_candidate_to_file` 直接 rename，失败再走删除重试（或 `MoveFileExW(REPLACE_EXISTING)`）。
- 验收：`https://evil.example/github.com/x` 不再被识别为 GitHub 资源；竞速请求取消后连接提前关闭；下载失败回退路径不丢已成功文件。

#### R2-7 线程池 + 世代取消（B4）
- 位置：`engine.rs:1080/1114`、`ahead.rs:63`、`download.rs:117`、`page_cache.rs:425`。
- 做法：4–8 线程小池（mpsc + 固定 worker）+ `Arc<AtomicU64>` 世代号；`stream()` 返回后、开始下载前检查过期则放弃。
- 验收：连点「下一首」30 次无线程数增长，过期下载提前终止。

**R2 收尾**：同 R1，记录前后对比数据 → commit `R2` → 备份。

---

### R3 · 设计系统底座（UI P0）

#### R3-1 新建 `tokens.rs`
- 位置：`crates/jiyin-ui/src/tokens.rs`（`lib.rs` 注册）；同步写 `docs/DESIGN_SYSTEM.md`。
- 做法：
  - 间距：`SPACE = 4/8/12/16/24/32`；圆角：`RADIUS = 4/8/12/16`；字号：收敛为 `11/12/13/15/17/20/26` 档（评审的“6 档”实列 7 个值，按此 7 值定版，每档给出语义名 `caption/meta/body-sm/body/title/card/hero`）。
  - 先建常量并让新代码引用；存量 `px(...)` 按文件分批替换（设置页 → 播放栏 → 侧栏/首页 → Now Playing → 插件页），不做一次性全局替换，避免大面积视觉漂移。
- 验收：每批替换后截图对比，同语义字号/间距不再出现 11/11.5/12/12.5 并存。

#### R3-2 统一语义色 + 对比度达标
- 位置：`lib.rs:189-220`（`Palette` / `LIGHT` / `DARK`）、`paint_mygo_theme`、`app_view.rs / player_bar.rs / now_playing.rs` 19 处硬编码色值。
- 做法：
  1. 定义语义 token：`surface0/1/2`、`text-primary/secondary/tertiary`、`border`、`state-hover/pressed/selected`、`accent-fill`、`accent-text`；删除错位映射（`muted = hover`、`secondary = hover`、`button = press`）与旧的 `LIGHT/DARK` 第二套真值，只保留一份单一真源。
  2. 对比度达标：浅色次要文字透明度 0.62 → 0.70–0.72（目标 ≥ 4.5:1）；浅色强调文字单独用更深红（如 `#D23A31`），填充色仍 `#E8483F`；0.32 alpha 那一档明确只做装饰不可承载可读文字。
  3. 深色主题单独验证“正在播放行/选中态”是否仍清晰可见（弱 alpha 叠加问题）。
- 验收：WCAG 对比度脚本核验浅/深两主题关键文字 ≥ 4.5:1；深浅主题切换无硬编码色残留。

#### R3-3 公共组件层 `ui::components`
- 位置：新 `crates/jiyin-ui/src/components/`（`row / card / collapse / icon_button / switch / field / tabs`），从 `settings_window.rs` 私有函数迁出，其余页面（插件页、首页、Now Playing）逐页改用。
- 做法：`icon_button` **强制要求 `label`**，一处传入同时产出 `aria_label` 与 `tooltip`，从源头补齐可访问名；补充设置页与侧栏的 tooltip（现状为 0）。
- 验收：纯图标可点控件 aria/tooltip 覆盖率 100%；组件高度/圆角/边框只来自 token。

#### R3-4 快捷键一览 + 控件状态矩阵
- 设置 → “快捷键一览”只读页（`Ctrl+, / F / D / L / N / [ ] / ←→ / 1–5 / 空格 / Esc` 等），现有 tooltip 补快捷键提示。
- `dev` 路由“状态矩阵”自查页：每个控件在 default / hover / pressed / selected / disabled / focus 六态 × 深浅两主题逐一过一遍，作为新控件签约页（仅开发路由，不占正式导航）。

**R3 收尾**：截取浅/深两主题设置页、播放栏、首页、Now Playing 对比图 → commit `R3` → 备份。

---

### R4 · 信息架构与交互（UI P1 / P2）

#### R4-1 设置顶层 11 → 7 组
- 位置：`settings_window.rs` 的 `PageKind`（`General/Floating/Language/Stage/Fonts/Playback/Motion/Cache/Agents/Experiments/Updates`）与左侧导航、i18n 中英文 key。
- 目标分组与映射：

| 新分组 | 合并自 | 包含 |
| --- | --- | --- |
| 通用与外观 | General + Fonts | 语言、外观（明暗/强调色/撞色）、界面/歌词/舞台字体与字重、封面清晰度、网络/镜像 |
| 播放与动效 | Playback + Motion | 播放行为、切换过渡、淡入淡出、烟效、背景模糊、动效总开关/帧率/曲线（Reduce Motion 归此组顶部） |
| 悬浮歌词 | Floating + Language（翻译与注音） | 页内分段 Tab：显示与行为 / 颜色与背景 / 翻译与注音 / 校准与对齐（去掉“显示与行为”下的二级折叠叠加） |
| 舞台 | Stage | 舞台与 Folia 演出相关入口（参数调节仍保留在舞台内「调节」面板） |
| 网络与存储 | 部分 General + Cache | GitHub 镜像、歌曲缓存上限、清理缓存 |
| 进阶 | Agents + Experiments | 编码智能体、实验性功能 |
| 关于与更新 | Updates | 版本、检查更新、自动下载 |

  - 音源各自的设置页保持在列表末尾独立分组“音源设置”，不并入以上 7 组。
- 约束：中英文 i18n 同步（中文显中文、英文显英文）；设置页原有行内控件（304px 控件栏、`min_h 56px`、统一折叠条、固定宽度数值框）的既有规范不变；只改分组归属与导航层级。
- 验收：每个旧设置项都能在新结构 3 次点击内到达；无孤立页/空页；中英切换无缺失 key；旧 `settings.json` 键名保持不变（不迁移数据）。

#### R4-2 设置说明文案瘦身
- 做法：每行说明压到一行（≤ 36 字，中文 18 字内优先），参数范围与实现细节移入行尾 ⓘ；重写评审点名的开发者口吻句子（如“（MB，16–16384），由组件管理器统一执行回收”“进度条与音量条完全独立设置……”）。中英文同步。
- 验收：设置页逐行审读无实现术语；每行默认单行不折行。

#### R4-3 主界面“设置”常驻入口
- 做法：侧栏底部在“插件”旁给“设置”常驻按钮（或固定于账户行左侧），不再只藏在账户菜单里；保留原菜单项。

#### R4-4 播放栏右侧图标按钮统一语义
- 做法：4 个纯图标按钮（律动 / 队列 / 字幕歌词 / 音量）激活态统一为“主色图标 + 主色浅底”，去掉实心红块；全部配 tooltip（含快捷键）。
- 约束：按钮尺寸、播放栏 84px 高度与三栏结构不动。

#### R4-5 交互细节补齐
- **拖动进度条数值反馈**：拖动中时间气泡紧贴滑块/指针显示（松手才提交的既有逻辑不动）。
- **滚动条可发现性**：新增“总是显示滚动条”选项（默认保持自动隐藏，现有加宽命中区保留）。
- **动效开关层级**：设置内形成“总开关（减少动态效果/动效总开关）→ 各类动效默认参数 → 各舞台/背景/悬浮条独立参数”三级明确关系，说明写在对应组首行。
- **键盘焦点路径**：Tab 焦点环 token 化（`focus-ring`），列表支持 ↑↓ 选中、Enter 播放，对话框/弹层焦点陷阱与 Esc 关闭；不改变现有鼠标交互。

**R4 收尾**：全套截图 + 中英文对照检查 → commit `R4` → 备份。

---

### R5 · 结构拆分与重绘粒度（大工程，按子里程碑推进）

> 原则：每一步只做一种变化（先“搬文件不改逻辑”，再“改结构不改行为”），每步 `cargo check` + `cargo test` + 关键界面手测通过后再进下一步。

#### R5-1 三个巨文件按视图拆目录（A3，纯机械搬运）
- `now_playing.rs`（8.5k 行）→ `now_playing/{mod,lyrics,light_stage,comments,queue,info}.rs`
- `settings_window.rs`（7.5k 行）→ `settings_window/{mod,pages/*}.rs`（按 R4 分组分页）
- `floating.rs`（5.3k 行）→ `floating/{mod,geometry,paint,gesture,render}.rs`
- `app_view.rs`（10.3k 行）→ `app_view/{mod,layout,topbar,dialogs,actions}.rs`（评审 UI P2-2）
- 验收：Rust 模块路径对调用方透明，外部无 API 变化；编译产物行为一致；`git diff` 以移动为主。

#### R5-2 浮窗并列访问器结构体化（A4）
- `floating.rs:889-1030` 九组 `*_of(f, kind)` 与 `settings.rs:1688-1730` 的 `bar/vol/rhythm_params`、`*_colors`、`*_color_source` 收敛为 `struct BarSpec { style, speed, intensity, mode, custom, script, track, params, colors, color_source }`，`FloatingSettings` 存三个命名字段，`fn bar_spec(f, kind) -> &BarSpec`；`sanitize()` 收敛为一次循环。
- **兼容要求**：`serde` 字段名与旧 `settings.json` 完全兼容（用 `#[serde(alias)]`/自定义反序列化保证旧配置无损读入），加往返测试。
- 验收：旧 `settings.json` 读取后三组条参数一致；新增一个条属性只需改 1 处。

#### R5-3 `AppView` 叶子状态拆分 + 重绘粒度（A1 + C1）
- 先抽叶子状态结构体并各自提供 `tick`：`StageUi`（`pending_heavy_stage`/`heavy_stop_pending`/`heavy_warm_since`/`heavy_veil_since`/`heavy_menu_*`/`stage_view_rect`/`main_transparent` 等）、`FloatingUi`、`PluginsUi`、`NpGesture`；`AppView` 只做组合与路由，字段可见性从 `pub(crate)` 收敛到按需。
- 再把 `PlayerBar`、`LyricsPane`、`LightStage` 拆为子 `Entity`，各自 `cx.notify()`；`AppView` ticker 只保留 100–250ms 低频状态轮询（`app_view.rs:1347-1383` 现为 16–33ms 全窗重绘）。
- 验收：逐字歌词高亮期间仅歌词子树重绘（打点/帧统计）；播放态 CPU 明显下降；UI 外观无变化。

#### R5-4 `jiyin-ui` 拆 crate（A2）
- 新增 `jiyin-stage-host`（`folia_stage/folia_embedded/folia_mods`，只被 app 依赖）、`jiyin-agent-bridge`（`agents.rs`）、`jiyin-assets`（`artwork/style_pack`）；依赖方向单向 `app → ui → {player, plugin, core}`。
- 目标：改任一处不再重编 6 万行 `jiyin-ui`（叠加 fat LTO 的构建时间明显下降）。
- 验收：`cargo check -p jiyin-app` 通过、测试全绿、冷构建时间对比；不一致依赖立即回滚该 crate 拆分。

#### R5-5 测试补齐（A5）
- 纯函数表驱动测试：歌词行布局、滚动目标计算、列表窗口化（`list_window.rs` 风格）、`FloatingSettings::sanitize` 往返、`page_cache::disk_expired`、浮窗几何；`settings_window.rs` 现有 3 个测试扩充。
- 集成测试：R1-2 的死循环插件中断与恢复；R1-3 seek 合并顺序；R2-5 缓存 LRU。
- 验收：核心 UI 逻辑模块（floating/now_playing/settings/floating geometry）测试覆盖从 0 到有，`cargo test` 全绿且数量显著增加。

#### R5-6 结构稳定后再评估 `panic` 策略（B5 后半）
- 若去 `unwrap` 后仍有后台线程 panic 风险，评估 `panic = "unwind"`（二进制约增几百 KB）是否值得；以实测二进制大小与稳定性决定，不强制。

**R5 收尾**：每子步单独 commit；R5-1、R5-3、R5-4 各自完成后跑一次 release 冒烟 + 备份。

---

### R6 · 全量验收、发布与晋升

1. **回归清单**（全部手测/自动化通过）：
   - 播放：本地/各音源、切歌、seek 100 次一致、暂停恢复、队列、音量、律动频谱。
   - 插件：安装/卸载/启停、死循环插件被中断、社区源（音源与脚本/美化/舞台）拉取与安装。
   - 重型舞台：Folia 原生 UI 嵌入、社区样式（静雪/Dreams/失重建筑等）加载与参数生效、鼠标隐藏/显示 UI、预热与开关行为、无白闪。
   - 悬浮歌词：横/竖排、逐字/兜底、锁定/解锁、工具条、翻译注音、跟随拖动。
   - 设置：7 组结构、中英文、搜索、所有旧设置项可达且值保留。
   - 视觉：状态矩阵页六态 × 深浅主题；对比度脚本全过。
   - 稳定性：停在歌词页 30 分钟线程数不增长、WebView2 不周期重启；播放 2 小时 `JIYIN_MEM` live 趋平。
   - 构建：`cargo test` 全绿；release 构建一次成功。
2. **发布**（按现有硬规则）：递增版本（建议 `0.2.0`）→ 新 tag → `scripts\build-release.ps1` 生成安装版/便携版/SHA256SUMS → 本地 `backups\` 备份旧 exe → 推送源码到 `mc2100/hongchen-zhiyin` main → 新建对应 GitHub Release 上传全部资产。
3. **晋升**：重构分支通过验收后成为主项目；原 `C:\Users\Administrator\Desktop\hczy` 冻结保留作为回退存档（不删除、不覆盖）。若任一步失败，可原地回退到上一里程碑 tag，不影响主项目。

---

## 五、风险与回退

| 风险 | 缓解 |
| --- | --- |
| 视觉 token 替换引起大面积细微漂移 | 分文件批次替换 + 每批截图对比 + 可单独 revert 该 commit |
| R5 结构拆分引入隐蔽回归 | 只搬不改逻辑；每子步 `cargo check`+测试+手测；大改动前打 tag |
| 插件中断机制改动影响正常插件 | 集成测试覆盖正常/超时/死循环三类；失败可回退 R1-2 单 commit |
| 设置分组调整丢失旧配置 | 不改 `settings.json` 键名，仅改 UI 组织；验收逐项核对旧值保留 |
| 重构分支误推 GitHub | 分支仓库未配置 remote；发布仅在 R6 手动执行 |
| 与原版共用 `%APPDATA%\jiyin` 数据污染 | 开发调试一律 `JIYIN_DATA_DIR` 指向独立目录 |

---

## 六、每步完成定义（DoD）

- [ ] 改动对应评审条目编号，commit message 注明（如 `R1-1 B1: fix heavy stage prewarm self-restart`）
- [ ] `cargo check --release -p jiyin-app` 通过（结构类改动同时 `cargo test` 全绿）
- [ ] 至少一条可复现的验收证据（测试、截图、打点数据或进程/内存记录）
- [ ] 里程碑结束时更新 `docs/REFACTOR_NOTES.md` 并备份
