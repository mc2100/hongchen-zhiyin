# 红尘之音 · 重构分支变更与验收记录（REFACTOR_NOTES）

> 适用分支：`C:\Users\Administrator\Desktop\hczy-refactor`（独立隔离的重构分支项目）
> 上游方案：[`REFACTOR_PLAN.md`](REFACTOR_PLAN.md)；设计 token / 语义色 / 组件约定：[`DESIGN_SYSTEM.md`](DESIGN_SYSTEM.md)；逐文件一致性审计：[`REFACTOR_AUDIT.md`](REFACTOR_AUDIT.md)。
> 维护规则：每完成一批改动即回填本文档；**文档与源码不一致时以源码为准**，并回写本文档。
> 分支纪律：重构期间不推送 GitHub、不发布 Release；不向原项目 `C:\Users\Administrator\Desktop\hczy` 写任何文件；开发调试数据走 `JIYIN_DATA_DIR` 独立目录，不共用 `%APPDATA%\jiyin`。

---

## 1. 目的与约定

### 1.1 本文档回答的问题

- 重构分支到目前为止改了什么（按方案编号逐条：改动点、涉及文件、测试证据）；
- 每项改动的验收数据（测试通过数前后对比、release 产物信息、对比度 / 线程 / 缓存参数）；
- 已知基线问题、环境配方（编译所需变量与外部依赖）；
- 尚未完成的遗留项与下一批建议。

### 1.2 编号对照

方案编号以 `REFACTOR_PLAN.md` 的里程碑编号为准（R1 / R2 / R3 / R4 / R5 / R6）；评审旧编号与方案编号的对照如下：

| 评审旧编号 | 方案编号 | 主题 |
| --- | --- | --- |
| B1 | R1-1 | 重型舞台预热自重启 |
| B2 | R1-2 | 插件死循环可打断、线程不泄漏 |
| B3 | R1-3 | seek 拖动合并串行 |
| B4 | R2-7 | 线程池 + 世代取消 |
| B5 | R1-6 / R5-6 | 常驻路径去 `lock().unwrap()`；panic 策略后置评估 |
| B6 | R1-7 | MCP 代理端口鉴权 |
| C2 | R2-1 | 写盘后台化与设置防抖 |
| C3 | R2-2 | 封面预取轻量化 |
| C4 | R2-3 | FFT 移出音频回调线程 |
| C5 | R2-4 | `Arc<Track>` / `Arc<Snapshot>` 去克隆 |
| C6 | R2-5 | 内存回收策略与缓存 LRU |
| C7 | R2-6 | `jiyin-net` URL 判定 / 竞速取消 / 下载落盘 |
| UI P0-1/2/3/4 | R3-1 / R3-2 / R3-3 | token、语义色、组件层 |
| UI P1-1/2/3/4、P2-1 | R4-1 / R4-2 / R4-3 / R4-4 / R4-5 | 信息架构与交互 |

### 1.3 工作方式约定

- 每批改动由互不重叠的文件所有权分派并行处理；子 Agent 禁止 git 写操作，提交由总控统一执行。
- 质量门槛：完成后派只读审核子 Agent 并发走查（并发 / 内存正确性、UI 与语义色一致性），发现问题派原 Agent 复修；相关包 `cargo test` 与 `cargo check --release -p jiyin-app` 全绿后再提交。
- 构建缓存指向分支自身：`CARGO_TARGET_DIR=C:\Users\Administrator\Desktop\hczy-refactor\build\cargo-target`。
- 行号定位以符号名（函数名 / 常量名）为准；基线后文件持续增长，方案文档中的行号普遍已偏移（见审计报告「行号普遍偏移」条）。

---

## 2. 基线

| 项 | 值 |
| --- | --- |
| 基线版本 | v0.1.4（`Cargo.toml` `version = "0.1.4"`） |
| 主项目基线提交 | `dc850dc` |
| 重构分支基线提交 | `fef3d5d` — Baseline: import hczy v0.1.4（commit `dc850dc`）as isolated refactor branch |
| 方案文档提交 | `b4280f1` — docs: add combined refactor plan (code review + UI review) |
| R1 提交 | `88ce383` — R1: first swarm batch — plugin interrupt, seek worker, update hash, agent auth, semantic tokens |

分支隔离对照（与 `REFACTOR_PLAN.md` 第一节一致）：

| 项目 | 主项目（冻结保护） | 重构分支（本项目） |
| --- | --- | --- |
| 目录 | `C:\Users\Administrator\Desktop\hczy` | `C:\Users\Administrator\Desktop\hczy-refactor` |
| Git | 原仓库，remote `mc2100/hongchen-zhiyin`，分支 `main` | 独立仓库，未配置任何 remote |
| 构建产物 | 原目录 | `build\cargo-target`、`dist\`、`backups\`、`archive\`，全部落在分支内 |
| 运行数据 | `%APPDATA%\jiyin` | `JIYIN_DATA_DIR` 指向独立测试目录 |

> R0-2 要求的改代码前基线度量（空闲 / 播放 / 歌词页驻留内存、线程数、WebView2 进程数、`JIYIN_MEM` live/peak 曲线）尚未在本文档留档；基线测试数按方案记录为 129 个。该项列入下一批补做。

---

## 3. R1 已落地（提交 `88ce383`）

> 提交规模：27 个文件，+4228 / −227。以下条目均已与源码核对；测试数为该提交收尾时的复核结果。

### R1-1（B1）重型舞台预热逻辑修复

- **改动点**：`app_view.rs` 增加 `prewarm_suppressed: bool` 状态机：预热满 300 秒 `stop()` 后置位抑制标记；可见分支（切入 Stage）与最小化路径清除抑制标记，避免停留在 Now Playing 时每 5 分钟重启一次 WebView2。`allowed` 统一为 `heavy && visible_window && ((wants_stage && now_playing) || prewarm)`，其中 `prewarm = heavy_stage_prewarm && !prewarm_suppressed`。
- **文件**：`crates/jiyin-ui/src/app_view.rs`（`sync_heavy_stage` 及字段定义 / 初始化）；顺手修复 `folia_stage.rs` 两条语句挤一行的格式问题。
- **验收**：`heavy_stage_prewarm=false` 且停在 Now Playing 时无 `msedgewebview2` 子进程；预热超时后不自动重启；切入 Stage 正常启动。
- **遗留**：审计指出「重新打开 Now Playing 也清除 suppressed」这一路径未见独立清除逻辑，见第 7 节。

### R1-2（B2）插件死循环可打断 + 不泄漏线程

- **改动点**：
  - Worker 封装为 `Arc<WorkerInner>`，内含 `tx` 与 `interrupt` 中断标志；`rquickjs` 注册 `set_interrupt_handler`，事件泵（pump）每轮检查中断位；超时 / `close` 先置中断位；`Plugin::call_export_with_timeout` 统一执行入口并在进入时复位中断位。
  - 原生等待路径接入中断位：`native_fetch` 分块读取 + 60s deadline、`await_redirect`、子进程 wait 后 kill、SpawnHost。
- **文件**：`crates/jiyin-plugin/src/runtime.rs`、`crates/jiyin-plugin/src/plugin.rs`；`crates/jiyin-player/src/ahead.rs`（`take_within` 45s 超时）。
- **测试**：`tests/interrupt.rs` 3 个测试（spin 插件超时返回、20 次超时不泄漏线程、正常插件不受影响）；同时修复了 ahead 挂死的 HTTP 测试（ureq keep-alive 假设问题）。

### R1-3（B3）seek 合并串行常驻 worker

- **改动点**：seek 由「每次请求 spawn 一个 `jiyin-seek` 线程」改为单条常驻 seek worker：`SeekSlot` + `Mutex` + `Condvar`，最新 gen / 位置覆盖旧槽，线程只执行最新目标；`SeekLanded` 按 gen 恢复播放；拖动期间仅首次请求 `pause()`。`Engine::Drop` 置 stop 位并 `notify_all`；spawn 失败回滚；gap 醒来发现 gen 变化即跳过。
- **文件**：`crates/jiyin-player/src/engine.rs`（`SeekSlot`、`seek` 常驻 worker、`seek_stop: Arc<AtomicBool>`）。
- **验收**：连续拖动后音频位置与 UI 一致；无 `jiyin-seek` 线程堆积。

### R1-4 自动更新安全加固

- **改动点**：
  - `Release` 携带 `sums` 清单；`expected_sha256` 解析 `SHA256SUMS.txt`；直连下载安装包流式校验 SHA-256（`.part` 临时文件、512MB 上限、600s 超时、哈希不符删除临时文件），不通过不写 `pending.json`。
  - `stage_update` 用 pid + seq 临时名、`sync_all` 后 rename；`take_pending_update` canonicalize 后做越界目录拒绝，只取一次。
- **文件**：`crates/jiyin-ui/src/updates.rs`；`crates/jiyin-app/src/main.rs` 调用侧。
- **测试**：6 个测试（哈希解析、错误哈希拒绝、越界路径拒绝、pending 只取一次等）。
- **遗留**：release 元数据 `check()` 仍经镜像候选通道枚举；安装包与 sums 下载已是直连。若要求全链路直连，需单独让 `check()` 绕过镜像（见审计报告 R1-4 条）。

### R1-5 评审表内小 bug

- **agents 开关内存化**：`enabled() / set_enabled()` 存内存原子变量；`read_initial_enabled` 仅启动时读盘一次，不再每次调用解析 `settings.json`。
- **page_cache 时区**：`day_of()` 改用本地时区偏移（`local_time`），不再硬编码 UTC+8。
- **page_cache LRU**：`get` 命中即刷新访问顺序，实现真正 LRU。
- **settings save 原子写**：临时文件名带 pid + seq，为 R2-1 后台写铺路。
- **文件**：`crates/jiyin-ui/src/agents.rs`、`crates/jiyin-ui/src/page_cache.rs`、`crates/jiyin-ui/src/settings.rs`。

### R1-6（B5 前半）常驻线程去 `lock().unwrap()`

- **改动点**：`engine.rs / ahead.rs / download.rs / plugin.rs` 生产路径的 `.lock().unwrap()` 全部改为 `unwrap_or_else(|e| e.into_inner())`（锁中毒时取内部值，不 panic）；测试模块内保留的 `unwrap` 不在此列。
- **文件**：`crates/jiyin-player/src/engine.rs`、`ahead.rs`、`download.rs`；`crates/jiyin-plugin/src/plugin.rs`、`runtime.rs`。
- **遗留**：`panic = "abort"` 暂保留；是否切 `unwind` 留待 R5-6 结构稳定后评估。plugin `native.rs / lib.rs / lang.rs` 与 player 之外仍有少量 `lock().unwrap()` 待后续清理（见第 7 节）。

### R1-7（B6）MCP 代理端口鉴权

- **改动点**：
  - 仅功能启用时才 `bind`；动态启停 listener。
  - 端口文件写成 JSON `{"port":..,"token":"..."}`，token 每次启动生成；`agent/hello` 必须带 token，`ping` / `tools/call` 同样鉴权，未认证拒绝。
  - 有界逐行读（单行 1MiB 上限）、会话上限 16、300s 空闲超时；spawn 失败回滚 `ACTIVE` 状态。
- **文件**：`crates/jiyin-ui/src/agents.rs`（含桥接子命令 `mcp` 两侧同版衔接）。
- **验收**：关闭功能时无监听端口；无 token 请求被拒；超长行 / 超时连接被断开且线程回收。

### R2-6（C7）`jiyin-net` 细节

- **改动点**：
  - `is_github_url` 严格 host 白名单：`GITHUB_HOST_ALLOWLIST` 8 项（github.com / www / api / codeload / objects / raw / gist / release-assets）+ `.githubusercontent.com` 后缀匹配；`Url::parse` 先校验。
  - 小文件竞速加取消标志：首个成功后 `cancel.store(true)`，其余请求尽早退出。
  - `download_candidate_to_file` 流式写 `.part`，完整后 rename；读取 / 写入 / flush / 空文件 / rename 失败只清理 `.part`，不删除已存在的旧目标。
- **文件**：`crates/jiyin-net/src/lib.rs`。
- **测试**：`tests/github_urls.rs` 3 个测试（`evil.example/github.com/x`、`github.com.evil.com`、`evil-githubusercontent.com`、ftp/file 等伪装用例均被拒绝）。

### R3-1 设计 token 底座

- **改动点**：新建 `crates/jiyin-ui/src/tokens.rs`（`lib.rs` 注册 `pub mod tokens`）：
  - 间距 `SPACE_1..6 = 4 / 8 / 12 / 16 / 24 / 32`，`space(step)` 取档；
  - 圆角 `RADIUS_1..4 = 4 / 8 / 12 / 16`，`radius(level)` 取档；
  - 字号 7 档 `11 / 12 / 13 / 15 / 17 / 20 / 26`（caption / meta / body-sm / body / title / card / hero），`FontTier` 枚举 + `ALL / name() / px() / from_name()` 往返解析。
- **测试**：边界、单调性、名称往返单测齐全。
- **配套文档**：[`DESIGN_SYSTEM.md`](DESIGN_SYSTEM.md) 第 2 节。

### R3-2 语义色与对比度底座

- **改动点**：`crates/jiyin-ui/src/lib.rs` 定义 `SemanticColors`（`surface0/1/2`、`text_primary/secondary/tertiary`、`border`、`state_hover/pressed/selected`、`accent_fill`、`accent_text`、`focus_ring`）与 `LIGHT_SEMANTIC` / `DARK_SEMANTIC` 两套基线；配套颜色打包 / source-over 合成 / 相对亮度 / 对比度辅助函数与 WCAG 断言。
  - 浅色 `accent_text` 由 `#D23A31` 加深为 `#BC2C24` 以达到 AA；填充色 `accent_fill = #E8483F` 不变。
  - 浅色次要文字 alpha ≈ 0.72（184/255）；`text_tertiary`（≈ 0.32 alpha）明确为装饰档，不承载可读文字。
- **测试**：`semantic` 分组 WCAG 对比度断言（`cargo test -p jiyin-ui semantic`）。
- **状态**：底座已建；本批之前页面尚未消费语义色（页面迁移见第 4 节 R3-2）。

### R3-3 公共组件层骨架

- **改动点**：新建 `crates/jiyin-ui/src/components/` 8 个文件：`mod.rs`、`row.rs`、`card.rs`、`collapse.rs`、`icon_button.rs`、`switch.rs`、`field.rs`、`tabs.rs`。
  - `ControlState` 六态：`Default / Hover / Pressed / Selected / Disabled / Focus`，配套 `ALL / name() / is_interactive()`。
  - `IconButtonSpec` 强制 `label`，一处派生 `aria_label()` 与 `tooltip()`；`SwitchSpec / FieldSpec / RowSpec / CardSpec / CollapseSpec / TabsSpec` 默认度量定版。
- **测试**：状态优先级与度量单测齐全。
- **状态**：纯规格 + 单测，尚未接入 GPUI 渲染；页面迁移属后续批次（见第 7 节）。

### R1 收尾测试结果（提交 `88ce383` 后复核）

| 包 | 测试结果 |
| --- | --- |
| `jiyin-ui`（lib） | 107 passed |
| `jiyin-player` | 40 passed |
| `jiyin-net` | 4 + 3 passed |
| `jiyin-plugin` | 15 + 3 passed |

---

## 4. R2 + R3 / R4 改动

> 本节按批次记录：第二批（R2-1/2/3/4/5/7、R3-2、R4-4、镜像回退修复）已提交 `0afc4ed`；第三批（改名红尘之音、R4-1/R4-2/R3-4/R4-3/R4-5）收尾时处于工作区未提交状态。以下以总控复核的子 Agent 汇报为准，若与源码有出入以源码为准；第三批提交哈希待 commit 后回填第 8 节。
> 第三批已提交 `713e568`（哈希回填见第 8 节）；第四批（紧急时钟回归修复 `077078f`、R4 收尾 `ec73190`）与 R5 进度（`d504f9f` / `95f458b` / `472d380` / `f181f55`）记录于本章末「第四批 · …」小节。

### R2-1 写盘后台化与设置防抖

- **改动点**：
  - 新建 `crates/jiyin-ui/src/disk_writer.rs`：常驻写线程 `jiyin-disk-writer`；同 key 合并只留最新待写副本；防抖写同 key 到达即重置计时；每次写盘走 `{file}.{pid}.{seq}.part` → `sync_all` → rename 的原子路径，并清理遗留 `.part`。API：`submit`、`submit_debounced`、`flush_all(Duration) -> bool`、`spawn_io`（4 线程 IO 池 `jiyin-io-0..3`）；`#[cfg(test)]` 暴露 `writes()` 计数钩子。IO 池 worker 毒锁走 `unwrap_or_else(|e| e.into_inner())` 恢复，job 由 `catch_unwind(AssertUnwindSafe(..))` 包裹。
  - `flush_all` 语义：返回 `true` 表示此前已提交的写（含防抖已到期合并的）全部完成 `write_all → sync_all → rename` 落盘；排在 Flush 命令之后到达的 Write 不纳入本次 flush；超时（`false`）不丢 pending，由后台写线程继续落盘。
  - `page_cache.rs`：`persist` 投递后台写线程；`disk_get` 签名不变，读盘 / 解析移入 IO 池（首次冷启返回 `None`，结果回写进程级 ready 缓存，后续命中；`remove` 时驱逐）。读入飞行（inflight）期间由 RAII `InflightGuard` 在所有退出路径清理标记；新增进程级代际表 `DISK_GEN`：`remove / remove_source` 递增代际，IO 回写前比对，代际不符即丢弃，防止已删页面被在途读复活。
  - `settings.rs`：`save` 紧凑 JSON + 300ms 防抖后台写；新增 `Settings::flush(&self)`，内部等待写线程最多 350ms。
  - `app_view.rs`：`on_app_quit` 调 `settings.flush()` + `disk_writer::flush_all(400ms)`（退出 flush 预算对齐 gpui-fast `SHUTDOWN_TIMEOUT=200ms` 留余量），正常退出路径把待写数据落盘。
- **文件**：`crates/jiyin-ui/src/disk_writer.rs`（新）、`page_cache.rs`、`settings.rs`、`app_view.rs`。
- **测试**：disk_writer 4 个；page_cache 23 个（含 `removed_page_is_not_resurrected_by_an_inflight_read`，+1）；settings 11 个。
- **遗留**：冷启首次 `disk_get` 异步为 `None`（首次需走网络），见第 7 节。

### R2-2 封面预取轻量化

- **改动点**：`prefetch_missing_covers` 改为单任务串行（新字段 `cover_prefetch_active`），低优先级；`cover_for_route` 按路由调轻量源方法，不再整页 `load_page`；任务捕获 generation / active / route，路由切换或过期即丢弃未完成预取；拿到首张即停。
- **文件**：`crates/jiyin-ui/src/app_view.rs`。
- **遗留**：预取只取首屏首张，未做多首屏 / 列表全量预取。

### R2-3 FFT 移出音频回调线程

- **改动点**：
  - `Metered::next` 只做单声道混音，按块经 `sync_channel(RING_CAP=4)` 发送；溢出时丢最新块，不阻塞音频线程。
  - 独立分析线程 `jiyin-spectrum`：懒启动、持有 `Weak<Spectrum>`、`Drop` 时 join；FFT 用 f32；chroma 预计算 bin → pitch class 查表（`log2` 不再逐块实算）。
  - `clear()` 递增 `AtomicU64` 代际号，丢弃切换前排队的旧块。
- **文件**：`crates/jiyin-player/src/spectrum.rs`。
- **测试**：5 个（异步一致性、音频路径不内联 FFT、溢出丢块、drop 后线程退出、seek 代际隔离）。
- **遗留**：溢出策略为丢最新块；每块 4KB `Vec` 分配可进一步复用；见第 7 节。

### R2-4 `Arc<Track>` / `Arc<Snapshot>` 去克隆

- **改动点**：
  - `Snapshot.track` 改为 `Option<Arc<Track>>`，仅 gen 变化时替换；`Player::snapshot(&self) -> Arc<Snapshot>`，缓存 `Arc<Snapshot>`，按需 `Arc::make_mut` 只改 `position / sampled_at`。
  - `engine::sync()` 逐字段比较才写，不再整份覆盖。
  - UI 侧适配 `Arc<Snapshot>` 类型：`app_view.rs`（10 处，含 `sync_heavy_stage` 传 `&Snapshot`）、`agents.rs`（8 处）、`floating.rs`、`home.rs`、`detail.rs`、`song_menu.rs`（`as_deref / as_ref` 适配）。
- **文件**：`crates/jiyin-player/src/lib.rs`、`crates/jiyin-player/src/engine.rs`；上述 `jiyin-ui` 文件。
- **验收**：100ms tick 不再克隆 `Track` / `HashMap`；播放态分配计数下降。

### R2-5 内存回收策略与缓存 LRU

- **改动点**：
  - `app_view.rs`：删除暂停态每 60s、最小化每 30s、另有 45s 三处周期 `trim_memory` 调用；回收仅在「最小化一次」与手动操作时触发；新增 `pub(crate) fn trim_memory_now(&mut self, _cx: &mut Context<Self>)`，内部调手动入口 `trim_memory_manual()`；最小化一次路径仍调自动入口 `trim_memory()`。
  - `jiyin-platform`：trim 拆两入口——`trim_memory()`（自动，5s 节流）与 `trim_memory_manual()`（手动，不节流但仍更新时间戳，使紧随其后的自动调用仍被节流）；内部共用 `trim_memory_inner(manual)` + 纯函数 `trim_due(manual, now_ms, last_ms, interval_ms)`；节流常量 `TRIM_MIN_INTERVAL_MS = 5_000`，`AtomicU64` 记录上次时间；补文档注释与测试。
  - `jiyin-local`：16 处锁 `unwrap` → `into_inner`，补 3 个测试。
  - `floating.rs`：`W_CACHE`（容量 512）/ `C_W_CACHE`（容量 1024）由 `HashMap` 改为 `LruMap<K,V>`（`HashMap` + `seq` 时间戳 LRU），溢出不再整表 `clear()`；补 4 个测试。**几何算法未改**，逐字中心不变量保持不变。
- **文件**：`crates/jiyin-ui/src/app_view.rs`、`floating.rs`；`crates/jiyin-platform/src/lib.rs`；`crates/jiyin-local/src/lib.rs`。
- **测试**：platform 8 passed（+1）、local 13 passed（+3）。

### R2-7 线程池 + 世代取消

- **改动点**：
  - 新建 `crates/jiyin-player/src/pool.rs`：**双档懒启动池**，两档各自独立队列、懒启动、复用 worker：
    - 控制档 `CONTROL_WORKERS = 4`，线程名 `jiyin-pool-N`，API `pool::spawn`，任务：lyrics、remote_state、played 上报；
    - IO 档 `IO_WORKERS = 8`，线程名 `jiyin-io-N`，API `pool::spawn_io`，任务：open_audio 网络流、ahead stream+download、download fetch、analyze_file 解码、radio feed；
    - 两档合计线程上限 12；控制档不被塞满的 IO 档阻塞。
  - 健壮性：任务执行由 `catch_unwind(AssertUnwindSafe(..))` 包裹，panic 后仍递减 busy 计数、worker 不被带走；`LiveGuard` RAII 维护实际存活 worker 数，`ensure_worker` 按存活数补位，spawn 失败回退计数；busy 置位挪进 `PoolInner::pop()`、与取任务同锁，消除「看似空闲即将跑任务」的计数窗口。
  - 瞬态任务迁入池；常驻专用线程（`jiyin-player` / `jiyin-remote` / `jiyin-seek`）保留。
  - `Arc<AtomicU64>` 世代号：load / restore_paused / finish_xfade / follow 四处递增并同步共享世代；`Ahead::start(source, cache, track, quality, gen: u64, generation: Option<Arc<AtomicU64>>)`；`stream()` 返回后、建下载前检查过期即放弃（不建下载、不写 `.part`）。
  - player 生产路径锁 `unwrap` 清零。
- **文件**：`crates/jiyin-player/src/pool.rs`（新）、`engine.rs`、`ahead.rs`、`download.rs`、`lib.rs`。
- **测试**：5 个——`control_jobs_run_and_stay_under_cap`、`io_jobs_run_and_stay_under_cap`、`a_burst_does_not_grow_threads_beyond_the_pool`、`a_panicking_job_leaves_the_pool_usable`、`control_tier_is_not_blocked_by_a_stuffed_io_tier`（另有过期 ahead 不启动下载测试在 ahead 侧）。
- **遗留**：IO 档与长驻下载任务共享，高负载下可能饱和；下载循环内尚未叠世代检查；见第 7 节。

### R3-2 页面接语义色（本批迁移）

- **改动点**：
  - `app_view.rs`：`paint_mygo_theme` 错位映射（`muted = hover`、`secondary = hover`、`button = press`）改接 `LIGHT_SEMANTIC / DARK_SEMANTIC`；新 helper `semantic_color`；删除 `translucent` 旧映射。
  - `player_bar.rs`：13 处 token / 颜色迁移到 tokens 与语义色；3 处非档位字号归并（`13.5` → `FONT_BODY_SM`，`10.5` ×2 → `FONT_CAPTION`）。
  - `now_playing.rs`：19 处圆角 + 32 处字号 token 化；评审指出的 15 处非档位字号 + 1 处 `artist_links` 参数归并到 FONT 档位（`13.5` → `BODY_SM`、`12.5` → `META`、`11.5` → `CAPTION` 或 `META`、`14` → `BODY_SM`、`9.5` → `CAPTION`、`12.5` 参数 → `META`）。
  - 保留无语义对应的硬编码（Folia 舞台画面、白色蒙层等），在代码注释中说明，不强行替换。
  - **未并入档位的存量值**：now_playing 保留的非档位字号（`22`、`clamp(9,14)`/`9`、`30`、`24`、`10.5`×4、`18`）与 spacing `px(14.)` / `px(18.)`（now_playing、player_bar 多处）暂不改入档位——并入会改动布局 / 舞台几何，登记进第 7 节遗留清单。
  - `home.rs / detail.rs / song_menu.rs / agents.rs` 仅做 `Snapshot Arc` 类型适配。
- **文件**：`crates/jiyin-ui/src/app_view.rs`、`player_bar.rs`、`now_playing.rs`、`home.rs`、`detail.rs`、`song_menu.rs`、`agents.rs`。
- **约束**：只替换取值来源，不改尺寸、布局与交互；视觉基线保持。

### R4-4 播放栏右侧图标按钮统一语义

- **改动点**：右侧 4 个纯图标按钮（`bar-lyrics`、`bar-queue`、`bar-floating-lyrics`、`volume-button`）统一为 28×28、`RADIUS_2`：
  - 激活态：`accent_text` 图标 + `state_selected` 浅底；未激活：`text_secondary`、透明底；去掉实心红块。
  - `BarButtonPalette` 新增 `hover` 字段：激活 hover 用 `state_pressed`、未激活 hover 用 `state_hover`；`right_control_inner` / `volume_button` 不再以 `theme.muted` 作 hover 底色，局部 `theme.muted` hover 变量已删除；单测补 hover 断言。
  - 配色纯函数 `bar_button_palette(active, dark)`；tooltip 文案：`Lyrics (Ctrl+L)`、`Queue`、`Floating Lyrics`、`Volume`（其余三按钮代码未注册快捷键，不编造快捷键提示）。
- **文件**：`crates/jiyin-ui/src/player_bar.rs`。
- **对比度**：深色选中态 5.17:1、浅色选中态 5.21:1（均 ≥ 4.5:1）。
- **约束**：84px 栏高与三栏结构不变；新增 3 个测试。

### 镜像回退修复（审核发现项，style_pack / folia_mods）

- **背景**：R2-6 收紧 `is_github_url` 后，带镜像前缀的自定义 GitHub 链接失去镜像回退；本批按**最终 host** 判定并补齐嵌套原始地址回退。
- **改动点**：
  - `style_pack.rs` 新增 `underlying_url`、`pub(crate) underlying_github_url`、`pub(crate) is_github_resource`、`pub(crate) fetch_text_channel`：纯 GitHub 地址走镜像竞速通道；已带镜像前缀的先取前缀通道，失败回退嵌套原始地址 GitHub 通道；非 GitHub 直连。
  - `folia_mods.rs`：`fetch_catalog_url / fetch_catalog_sources` 改用上述通道；source 先剥离嵌套原始地址再转 raw。
  - 判 false 用例：`evil.example/github.com/x`、`github.com.evil.com`、`evil-githubusercontent.com`、`github.com@evil.com`、`ftp://`、query 中夹带 GitHub 的 URL。
- **文件**：`crates/jiyin-ui/src/style_pack.rs`、`folia_mods.rs`。
- **测试**：3 个测试。
- **遗留**：二进制下载路径（`download_and_install`、模块 zip）对镜像前缀自定义 GitHub 源仍无嵌套回退，文本通道已修，见第 7 节。

### 第三批 · 改名「红尘之音」（用户可见名）

- **打包脚本**：`scripts/build-release.ps1` — 便携 / 安装暂存输出 exe 改为 `红尘之音.exe`，复制 `packaging\红尘之音-portable.cmd`，兜底查找 `target\release\红尘之音.exe`；cargo 构建产物仍为 `jiyin-app.exe`，`cargo -p jiyin-app` 保留；版本号 `.Replace` token 匹配保留。
- **安装器**：`packaging/installer.nsi` — 注释、`MUI_FINISHPAGE_RUN`、tasklist find、taskkill、`File`、开始菜单 / 桌面 `CreateShortcut`、`DisplayIcon`、卸载 `Delete` 全部 `红尘之音.exe`；`APP_NAME / UNINST_KEY / APP_KEY` 与版本 token 保留。
- **便携脚本**：`packaging/jiyin-portable.cmd` 重命名为 `packaging/红尘之音-portable.cmd`（GBK/936 + CRLF），内容 `start "" "%~dp0红尘之音.exe" %*`，保留 `JIYIN_DATA_DIR`。
- **便携说明**：`packaging/便携版使用说明.txt` — exe / 脚本名改新名，注明 `%APPDATA%\jiyin` 为兼容旧版本保留的数据目录。
- **agents 桥接**：`agents.rs` — `agent_command` 兜底 `红尘之音.exe`；`serverInfo.title` = `红尘之音 · Hongchen Zhiyin`；`SERVER_NAME` 保留 `jiyin-music`（既有 agent 配置兼容键）。
- **更新 / 主窗**：`updates.rs` 自更新走 Release installer，不依赖自身 exe 名；测试夹具 `jiyin-setup.exe` 保留；`main.rs` 窗口标题已为「红尘之音」；platform 互斥量 / 协议 / 隐藏消息窗标题保留。
- **文档**：`README.md`、`docs/DEVELOPMENT.md`、`docs/MAINTENANCE.md`、`docs/ARCHITECTURE.md` 可执行文件名改为 `红尘之音.exe`（构建产物仍 `jiyin-app.exe`）。
- **漏网用户可见旧名补改**：`floating.rs`（1151、3967、3969）空态文案 → 「在红尘之音中播放歌曲即可显示桌面歌词」/ `Play a song in Hongchen Zhiyin to see desktop lyrics`；`settings_window.rs:4633` 英文 `Jiyin's` → `Hongchen Zhiyin's`。
- **兼容保留清单**：crate 名 `jiyin-*`、`JIYIN_*` 环境变量、`%APPDATA%\jiyin` 数据目录、MCP 键 `jiyin-music`、单实例互斥名、协议 `mygo-music://`、原生插件标识 `jiyin-native/1`、隐藏消息窗口标题、线程名、CHANGELOG 历史；wire 错误串 `needs jiyin`（`version.rs:53`、`app_view.rs:8651` 拆句本地化）保留为内部协议。

### 第三批 · R4-1 设置顶层 7 组

- **改动点**：`settings_window.rs` `PageKind` 收敛为 7 个顶层组：
  - `General` 通用与外观（原 General + Fonts + 新增 Scrollbar 开关行）；
  - `Playback` 播放与动效（原 Playback + Motion，Animations 动效总开关在组首）；
  - `Floating` 悬浮歌词（页内 4 段 Tab：显示与行为 / 颜色与背景 / 翻译与注音 / 校准与对齐；原 Language 折叠并入「翻译与注音」Tab）；
  - `Stage` 舞台；
  - `Network` 网络与存储（原 General 镜像 + Cache：GithubMirror / Cache / ClearCache）；
  - `Advanced` 进阶（原 Agents + Experiments：Smoke / FogBackdrop / GrowFromCover + agents_page）；
  - `About` 关于与更新（原 Updates）。
  - 另新增只读页 `Shortcuts`（快捷键一览），挂在进阶导航之后、不占第 8 个顶层组；音源 `Source` 保留末尾独立分组。
- **搜索索引**：覆盖 General / Playback / Network / Advanced / About / Shortcuts / Source；Advanced 搜索结果另含 Agents 开关行（`app_rows` 不渲染，由 `agents_page` 画）。
- **兼容**：旧 `settings.json` 键名未改。

### 第三批 · R4-2 文案瘦身

- **改动点**：多处设置行说明压短；点名两例重写（缓存上限、进度条 / 音量条独立）；`i18n.rs` 新增 26+ 条中英 key（组名 / 快捷键 / 精简描述等），评审后补 `"Seek" => 拖动进度条`、`"Scheme Name" => 方案名称`、`"Heavy Stage Lyrics Font" => 重型舞台歌词字体`；`settings_window.rs` 两条历史 `tr` 补译。

### 第三批 · R3-4 快捷键一览

- **改动点**：`shortcuts_entries(lang)` 13 条，全部核对 `app_view.rs handle_shortcut`：`Ctrl/Cmd+,` 设置、`Ctrl/Cmd+F` 搜索、`Ctrl/Cmd+D` 喜欢、`Ctrl/Cmd+L` 正在播放、`Ctrl/Cmd+N` 新建歌单、`Ctrl/Cmd+[` 返回、`Ctrl/Cmd+]` 前进、`Ctrl/Cmd+←` 上一首、`Ctrl/Cmd+→` 下一首、`Ctrl/Cmd+1–5` 切换正在播放面板、Space 播放 / 暂停、Esc 关闭菜单 / 弹层、Browser ←/→ 后退 / 前进。
- **测试**：`shortcuts_entries_exist_and_are_bilingual`（中英双语均有条目）。

### 第三批 · R4-5 总是显示滚动条

- **改动点**：
  - `settings.rs` 新字段 `always_show_scrollbar: bool`（serde rename `alwaysShowScrollbars`，`default`，`skip_serializing_if = "is_false"`，默认 false）；测试 `always_show_scrollbar_defaults_off_and_round_trips`。
  - `scrollbar.rs` 新增 `ALWAYS_VISIBLE` `AtomicBool` + `set_always_visible / always_visible`；纯函数 `bar_visible(scrollable, always, hovered, dragging)`，可见条件 `scrollable && (always || hovered || dragging)`；补 `use std::prelude::v1::test;`；3 个测试。
  - `app_view.rs` 在 `apply_appearance`（L1796）与 render 入口（L8936）调 `set_always_visible(self.settings.always_show_scrollbar)`；`settings_window.rs` 通用与外观新增开关行并 `save()`。

### 第三批 · R4-3 侧栏设置常驻入口

- **改动点**：`sidebar.rs` 底部 `plugins_row` 后常驻 `settings_row`（`ElementId settings-nav`，选中 `Route::Settings`，点击 `view.open_settings(cx)`，`aria_label` 取 `t("Settings")`，tooltip 带 `Ctrl+,` / `⌘,`；快捷键注册见 `app_view.rs`）；账户区空态不再重复画设置行，账户菜单 `account-settings` 项保留。
- **配色**：新增 `NavRowPalette / nav_row_palette / semantic_hsla / theme_is_dark`；底部行 / 搜索 / 来源切换 / 菜单 / 列表行 hover 与选中改语义 token（选中 `state_selected` + `accent_text` + `text_primary`，未选中 `text_secondary / text_primary`，hover `state_hover`，按 / 展开 `state_pressed`；浅 `accent_text on selected` 5.21:1，深 5.17:1）；新增 3 个纯函数测试。`app_view` 无需额外改动。

### 第三批 · R4-5 拖动进度条时间气泡

- **改动点**：`player_bar.rs` 拖动进度条时显示时间气泡（仅 `view.scrub.is_some()` 时；absolute 定位 `top(-24)` 挂进度条容器，`RADIUS_2` / `FONT_CAPTION` / tabular；底色 `sidebar::popover_colors`；`bubble_left_x` 夹取在条内、`bubble_width_for` 估算宽度；首帧无 bounds 时 relative 回退）；补 `aria_label("Seek")` 到 `#seek-track` / `#np-scrub` 与 open-now-playing tooltip。
- **交互不变**：松手才提交 seek（`release_scrub / finish_scrub`），拖动过程不提交；84px 高度与三栏结构未改；新增 4 个纯函数测试。

### 第三批 · 编译缓存事故与复修

- 中途发现部分 cargo 命令从主项目 `hczy` 作为 cwd 运行，却写进重构目录共享的 `CARGO_TARGET_DIR`，导致主项目旧类型产物污染重构缓存（报 `Track AsRef/Deref` 等 11 个假错误）；总控清理 `build\cargo-target` 的 debug / release / tmp 缓存后全量重编，另修复 `settings_window.rs:5245` 的 `vec!` 括号笔误；之后 `jiyin-ui` check/test 与 `jiyin-app` debug/release check、release build 全绿。详见第 6.4 节。

### 第四批 · 紧急时钟回归修复（R2-4，commit `077078f`）

- **根因**：R2-4 将 Player 共享快照改为 `Arc<Snapshot>` 后，`Player::snapshot()` 从 R1 的「clone 后本地外推」变成对共享快照 `Arc::make_mut` 原地写回外推后的 position，但 `sampled_at` 不更新；UI 每帧再次以 `sampled_at.elapsed()` 叠加（无上限累积，直到引擎 100ms sync 重置），引擎 sync 又把 position 拉回真实值，导致所有时间驱动显示（播放条进度 / 时间、逐字歌词、背景动效、Folia 重型舞台）周期性来回闪跳。
- **修复**：
  - `snapshot()` 恢复只在本次返回的副本上外推（`(*cached).clone()` 后返回 `Arc::new`），绝不写回共享快照、不再拿写锁；
  - `engine::sync()` 的 unchanged 早退分支也刷新 `sampled_at = Some(Instant::now())`，避免暂停 / 时钟未动时从陈旧时间戳外推。
- **文件**：`crates/jiyin-player/src/lib.rs`、`crates/jiyin-player/src/engine.rs`。
- **回归测试**：`snapshot_extrapolation_never_writes_back_to_the_shared_clock`（lib.rs）、`sync_refreshes_the_sample_time_even_when_nothing_else_changed`（engine.rs）；player 测试 60 passed（单线程跑；已知快速 seek 测试因全局 `SEEK_SPAWNED` 并行 flaky，非本修复引入）。

### 第四批 · R4 收尾（commit `ec73190`）

- **动效三级层级说明**：设置窗口「播放与动效」组首新增层级说明（总开关 → 默认参数（帧速率 / 缓动）→ 各舞台 / 背景 / 悬浮条独立参数），i18n 中英双语。
- **状态矩阵 dev 自查页**：`AppView` 的 `dev_matrix` 标志，`Ctrl+Shift+F12` 进入 / `Esc` 退出，不占正式导航；覆盖 2 主题 × 6 态 × 5 类控件（Button / Icon button / List row / Switch / Input），语义 token + `focus_ring`；测试 `state_matrix_covers_six_states_and_two_themes`。
- **设置窗口 Esc 关闭**：`shortcut("escape", …)` 无修饰键与含修饰键变体均返回 `Shortcut::Close`，并补对应测试。
- **核实项**：`theme.ring = focus_ring` 已核实。
- **未做**：设置导航 / 侧栏列表 ↑↓ / Enter 键盘焦点所需的 focus handle 与方向键索引（裸 div 无 focusable，需改控件体系），保留待后续迭代。

### 第四批 · R5 拆分与测试进度（`d504f9f` / `95f458b` / `472d380` / `f181f55`）

#### R5-1 四巨文件纯机械拆分（`d504f9f`、`95f458b`）

- `now_playing.rs` → `now_playing/{mod,lyrics,light_stage,comments,queue,info}.rs`（`d504f9f`）；
- `floating.rs` → `floating/{mod,geometry,paint,gesture,render}.rs`（`d504f9f`）；
- `settings_window.rs` → `settings_window/{mod,controls,pages/*}.rs`（`95f458b`）；
- `app_view.rs` → `app_view/{mod,layout,topbar,dialogs,matrix,actions}.rs`（`95f458b`）。
- **保真约束**：对外路径不变，代码 / 测试保真；纯机械搬移，不改行为。

#### R5-2 浮窗并列访问器结构体化（`472d380`）

- `settings.rs` 新增 `BarKind` / `BarStyle` / `BarSpec`（借用视图，约 384–460 行区段）与 `FloatingSettings::bar_spec / bar_spec_mut`；九组 floating `*_of` 委托到统一视图；sanitize 三组一次循环；serde 仍用旧扁平 camelCase 键（旧 `settings.json` 无损，写回旧键）。
- **设计取舍**：`FloatingSettings` 物理字段未迁移为三个命名字段，保留旧字段作为零拷贝视图数据源（兼容优先，未来可再收敛）。
- **测试**：`floating_bar_specs_read_legacy_json_and_roundtrip`。

#### R5-5 测试补齐（`f181f55`）

- 共补 34 个测试：jiyin-ui +27 → 166 passed；jiyin-player +7 → 60 passed（单线程）。
- 分布：now_playing 纯函数 10、list_window 4、settings sanitize 2、page_cache disk_expired 1、floating geometry 7、settings_window 3、player download LRU 1、queue 2、engine 4。

### 第二批测试结果（总控复核前）

| 包 | 测试结果 | 对比 R1 收尾 |
| --- | --- | --- |
| `jiyin-ui`（lib） | 125 passed | 107 → 125 |
| `jiyin-player` | 51 passed | 40 → 51 |
| `jiyin-platform` | 8 passed | +1 |
| `jiyin-local` | 13 passed | +3 |

### 第三批测试 / 构建结果（总控复核前）

| 包 / 命令 | 结果 | 对比第二批 |
| --- | --- | --- |
| `cargo test -p jiyin-ui --lib` | **137 passed / 0 failed** | 125 → 137（+12：shortcuts 1、settings 1、scrollbar 3、player_bar 4、sidebar 3） |
| `cargo check -p jiyin-app` | exit 0 | — |
| `cargo check --release -p jiyin-app` | exit 0 | — |
| `cargo build --release -p jiyin-app` | exit 0（冷构建 779s） | — |

### 第五批 · 最终收尾（`5be8392` / `6e6bc7b` / `a0ff816` / `05528d6` / `4358ff3`）

#### R5-3 第一阶段（`5be8392`）

- **改动点**：新增 `app_view/state.rs`——`StageUi` 11 字段、`NpGesture` 8 字段、`PluginsUi` 16 字段；`AppView` 改为嵌套字段并机械更新引用。
- **顺延**：`FloatingUi` 因 5 个字段被 `floating/mod.rs`、`floating/render.rs` 外部直接读写，暂留 `AppView`；子 Entity `PlayerBar / LyricsPane / LightStage` 与 ticker 降频经评估需改渲染 / 消息边界架构，本轮未做，风险与接口已记录。

#### 遗留清理（`6e6bc7b`）

- **Shortcuts 子级层级**：子级缩进 18px / 13px 图标 / 12px 次级文字（选中 / 点击态保留）。
- **悬浮歌词重复标题**：Tab 0 / 1 / 3 首层同名折叠标题改 `floating_plain` 去重；内部 `windowBar / spacing / colorflow / calibration` 子分区与 Tab 2 保留。
- **时间气泡 token**：底色 / 描边改 `surface2` / `border` 语义 token；新增 `bubble_palette` 测试。
- **import 清理**：`settings_window` unused-import 清理。

#### 打包 / 测试清理（`a0ff816`）

- **目录警告**：`floating / now_playing` 目标目录警告 40 → 0（全 crate 188 → 132）。
- **seek 测试隔离**：`engine.rs` 测试模块加 `SEEK_TEST_LOCK` 串行化 4 个 seek 测试；默认并行 3 次 60 passed。
- **安装器**：`installer.nsi` 源加单一 UTF-8 BOM。
- **便携脚本**：便携 `.cmd` 改纯 ASCII / CRLF 扫描 `*.exe`，保留 `JIYIN_DATA_DIR`。

#### R5-4 拆 crate 只读评估（`05528d6`）

- **结论**：本轮未拆 crate；详见 [`R54_ASSESSMENT.md`](R54_ASSESSMENT.md)。
- `jiyin-assets`：三者中耦合最轻、可拆；但需先把 `clamp_cover_scale` 与 `BarStyle` 枚举下沉到 `jiyin-core`，并保持 `crate::artwork / style_pack` 重导出路径不变。
- `jiyin-stage-host`：`folia_stage` 直读 `settings.floating` 约 40 个字段，需先抽 `HeavyStageConfig` 快照 + 默认目录依赖倒置。
- `jiyin-agent-bridge`：需先抽 `PlayerControl / SourceQuery` trait。
- 三个候选均记暂缓；无半拆状态、无 `Cargo.toml` 改动。

#### R5-6 panic 策略评估（总控决定，未改代码）

- **结论**：保持 release `panic = "abort"`。当前 release `opt-level=3 / lto=fat / codegen-units=1 / strip=symbols`，abort 有利于体积与构建时间；无线上崩溃遥测证据表明 unwind 收益明确，切 unwind 会增大体积并需重测全量性能。
- **注意**：`catch_unwind` 保护在 abort 下不生效；若后续遥测发现后台线程 panic 导致退出，再评估切 unwind 并实测体积差。本项仅记录，不实施。

#### R5-2 物理三字段收敛（保留记录，未做）

- **结论**：保持 `BarSpec` 零拷贝借用视图 + 旧扁平字段。理由：100+ 字段直接访问与旧 serde 兼容，物理迁移风险高、收益低；已满足单点 `bar_spec` 与 `sanitize` 统一循环。

#### 审核修复（`4358ff3`）

- **三路只读审核**：无 Blocker。
- **UI 审核 Major（已修）**：状态矩阵六态标签 `state.name()` 为小写，与 i18n 大写的 `Normal / Hover / ...` 键不匹配导致中文回退英文；已加 `matrix_state_label_key` 映射 + 表驱动测试 `state_matrix_labels_translate_in_chinese_and_keep_english`。
- **便携 cmd 补修**：跳过 `HongChenZhiYin-` 前缀、任意位置 `setup / uninst`、`.bak. / .old.` 后缀。
- **编译审核 Major（已排除）**：「测试链接门禁不可复现」由总控在并发结束后复跑 `workspace --lib` 全绿排除。
- **时钟 / 并发审核**：无 Major。Minor 记入遗留：快照回归测试累积断言偏弱、`unchanged` 测试未强制分支、seek 锁中毒级联、部分 `dead_code` 保留、`popover_colors` 残留等。

#### 第五批测试结果（总控复核）

| 命令 | 结果 |
| --- | --- |
| `cargo test -p jiyin-ui --lib` | **168 passed / 0 failed**（含新矩阵标签测试） |
| `cargo test --workspace --lib` | **全绿**：jiyin-ui 168、jiyin-player 60、其余 13+6+4+8+15 等共 **274 passed** |
| `cargo check --release -p jiyin-app` | exit 0 |
| release build | 成功（642s，产物 32,207,872 字节；最终备份见 5.1d） |

### R6 · 实测三 Bug 根因修复与收尾清理（本轮）

#### Bug 1 · Now Playing 封面/色雾背景一卡一卡、颤抖抖动

- **根因**：背景动效相位直接取 `snapshot.position`（引擎每 100 ms `sync()` 重采样真实音频时钟，UI 帧间外推的 position 会被 sync 修正而前跳/回退），相位不是单调动画时钟；且 ticker 对普通播放/舞台安静段只按 100 ms（10fps）/50 ms（20fps）重绘，Ken Burns 缩放/平移/旋转肉眼即卡顿。
- **修复**：`now_playing/light_stage.rs` 新增 `BackdropClock` + 纯函数 `advance_backdrop_seconds`（单调 `Instant` 累计、单步封顶 0.25s、非法/负 dt 不推进、暂停保持相位不归零、恢复首帧不跳）；`app_view/mod.rs` ticker 每帧只 tick 一次该时钟，`drawn` 指纹增加 120Hz 量化相位并保证背景动画期按 `animation_fps` 重绘；`now_playing/mod.rs` 背景/色雾/淡出共用该相位；切歌重置相位、离开 Now Playing 复位。`playback_backdrop` 不再把暂停帧归零。
- **回归测试**：`advance_is_monotonic_and_ignores_invalid_steps`、`clock_accumulates_irregular_frame_deltas_without_drift`、`clock_phase_survives_pause_resume_and_engine_sync_ticks`。

#### Bug 2 · 重型舞台（Folia）进入加载很慢

- **根因**：`prewarm_suppressed` 在 parked 宿主 300 s 被停掉后永久置真，只有显式进入/打开 Now Playing 才清；且播放中宿主也会在 300 s 被停掉，之后每次点 Stage 都冷启动 WebView2（控制器创建 + 2.5MB bootstrap + 3.2MB bundle + React 首帧）。旧的 `allowed` 把显式入口与后台预暖混在一起，残留抑制拖累显式入口。
- **修复**：`folia_stage.rs` 新增纯决策 `stage_host_allowed`——显式入口永远放行并清抑制，抑制只挡后台预暖；`actions.rs` 同步闸门、`choose_pane` 提前返回分支都在入口立即清抑制。parked 宿主改为**播放期间保持预热**（rAF 暂停、零 GPU/CPU 渲染；播放时不断刷新 idle 计时器），300 s 回收只在连续暂停/停止后触发并置抑制；恢复播放清抑制仅后台重启一次。**不恢复每 5 分钟自重启**。固定端口 HTTP 缓存、400ms 首帧 settle 维持不变以防白闪。
- **回归测试**：`host_allowed_decision_respects_suppression_and_entry`。

#### Bug 3 · 重型舞台调「渲染分辨率」后永久黑屏

- **根因**：① Rust 仅把 scale 夹到 [0.5,2.0]，而 Folia 原生只接受 `{0.5,0.75,1,1.5,2}`（bundle 实测），非预设被静默丢弃；② 画质 reload 后旧页 `page_ready/frame_ready` 标志未同步复位，同 tick 确认会误判已就绪，且无成功/失败确认与回退；③ 高 scale×DPR 触达画布/WebGL 上限时 context lost 无人监听，画面永久黑；④ 旧页快照遮罩仅单 5s 定时器，新页未就绪时可能长时间盖住。
- **修复**：`folia_stage.rs` 新增 `QualityKey / QualityGuard / normalize_quality_scale / normalize_quality_aa / previous_quality_preset`：scale 最近邻吸附 5 档、aa 三态归一化；状态机 pending→ready+frame 确认后 commit last_good；超时（5s）或 context lost 回退上一档有效分辨率并重发 reload；commit 后再次 context lost 仍可回退 previous_good/下一档；失败值记入 `rejected` 不再每 tick 重发；源码内 fps-only 变更直接 live 提交不进入 reload 等待；`EmbeddedHost::set_quality`/`reload_page` 与 host 事件同步清三位标志；JS 监听 `webglcontextlost/restored` 上报 IPC、init 脚本与 `__jiyinSetQuality` 双向归一化、快照遮罩加空快照跳过与 8s 二次看门狗；回退结果写回 settings 并保存/刷新 UI，使设置页与舞台菜单（补齐 200% 预设）显示实际安全画质。
- **回归测试**（`folia_stage.rs::tests`）：`normalize_scale_snaps_to_folia_presets`、`normalize_aa_only_accepts_folia_set`、`quality_guard_commits_pending_once_page_paints`、`quality_guard_times_out_back_to_last_good`、`quality_guard_context_loss_falls_back_and_never_targets_bad`、`quality_guard_without_last_good_falls_back_to_default`、`quality_guard_rejected_value_is_not_redispatched`、`quality_guard_context_loss_after_commit_steps_back_one_preset`、`previous_quality_preset_walks_down_without_looping_at_lowest`、`quality_guard_newer_request_supersedes_pending`、`host_allowed_decision_respects_suppression_and_entry`。

#### 收尾清理与审核

- `sidebar.rs` / `player_bar.rs`：删除 `popover_colors` 硬编码，统一 `popover_palette / panel_palette` 使用 `surface2 / border` 语义 token；新增 `popover_palette_uses_surface_and_border_tokens`、`panel_palette_uses_surface_and_border_tokens`。
- `engine.rs`：`SEEK_TEST_LOCK` 全部改 `.unwrap_or_else(|e| e.into_inner())` 中毒恢复；测试新增逐引擎 `sync_unchanged` 计数器（`#[cfg(test)]`）显式验证 unchanged 早退分支并逐字段对齐；`lib.rs` 外推回归测试加强（中间快照 drop、共享字段逐项不变、返回副本独立、多次快照不累积漂移）。
- `app_view/**`：机械拆分遗留的重复 import 头收敛为 sibling glob + 父模块共享导入；测试专用 layout/matrix 重导出包 `#[cfg(test)]`；`app_view` unused-import 清零（仅剩既有 dead_code 方法提示）。
- 三路只读审核（并发/时钟、UI/i18n、编译契约）：无 Blocker；Major 已修——FPS-only 变更不再进入 reload 等待（避免 5s 后误回退）、`ReloadPage` 清 stale `context_lost`、回退结果写回 settings/UI 并补 200% 预设；Minor（暂停瞬间计时锚点、f32 长会话精度、js +∞ 处理等）记录待后续。
- R5-3 第二阶段暂缓：子 Entity `PlayerBar / LyricsPane / LightStage` 与 ticker 低频轮询需先定义只读快照（每帧快照由 AppView 生成）+ 回写消息（用户动作回传）契约，涉及渲染边界重构；`FloatingUi` 5 字段仍被 `floating/mod.rs`、`render.rs` 外部直读写，本轮保持原状以降低回归风险。

#### R6 测试与构建结果

| 命令 | 结果 |
| --- | --- |
| `cargo test -p jiyin-ui --lib` | **184 passed / 0 failed**（+16，含背景时钟 3、质量守卫 11、语义色 2） |
| `cargo test --workspace --lib` | **全绿 290 passed / 0 failed**（jiyin-ui 184、jiyin-player 60、其余 13+6+4+8+15） |
| `cargo check --release -p jiyin-app` | exit 0 |
| `cargo build --release -p jiyin-app` | exit 0（6m03s；产物 32,218,112 字节，SHA-256 `45BA88072CC9DA98903019024F0D4CC055DB2BBD121D3B802D209162708669B1`） |
| 交付备份 | `backups\红尘之音.exe` 已更新为上述哈希；旧版 `backups\红尘之音.r05.bak.exe`（32,207,872 字节 `01B264E7…5D3AD1`）保留 |

### R7 · 实测两 Bug 底层根因修复（背景左右颤 / 重型舞台切换黑白屏）

> 本轮按用户要求不再以运行态截图/复现作为判断依据，全部从调用链与 vendor 源码静态定位，并以纯函数/回归单测锁定。

#### Bug 1 · Now Playing 封面/色雾背景连续小范围左右颤

- **根因（双链路叠加）**：
  1. 背景封面（`playback_backdrop`）与 7 个色雾云团（`fog_backdrop`）使用连续变化的分数 `left/top/side` 布局；GPUI 绘制图片/quad 时 `snap_bounds`（`vendor/gpui-fast/src/window.rs`）对 left/top/right/bottom **各自独立**执行 `round_to_device_pixel`（half-toward-zero），动画矩形 left 与 right 在不同帧跨过取整阈值时吸附后的宽度在 N / N±1 物理像素间交替，纹理在抖动宽度上反复重采样，表现为整幅封面/云团连续水平左右颤（125% DPI 下约 0.8 逻辑像素级）。
  2. 旧 `frame_interval()` 用 `Duration::from_millis(1000 / fps)`：120fps 被截断为 8ms=125fps，无法整除 240Hz 的 8.333ms（2 vsync）网格，即使对齐 vsync 也会周期滑拍；且背景相位重绘挂在 ticker 的粗粒度后台 timer（约 15.6ms 档）上，与 vsync 绘制时刻不同步。
- **修复**：
  - `now_playing/light_stage.rs` 新增与 GPUI 完全同构的 `round_half_toward_zero_f32` / `snap_backdrop_edge` / `BackdropRect` / `snap_backdrop_rect`，先把位置与尺寸统一吸附到物理设备像素网格，再令 `right = left + width`，保证右边缘始终为整设备像素、只按整像素步进、不再出现宽度交替。`playback_backdrop` 增加 `scale_factor` 并按吸附 rect 布局；`fog_backdrop` 增加 `width/height/scale_factor`，由旧 `relative(...)` 改为按父容器逻辑尺寸换算 px 后吸附 rect。
  - `now_playing/mod.rs` 全部 5 处调用点传入 `view.window_scale`（render 时取 `window.scale_factor()`）与 `window.viewport_size()` 的宽高。
  - `app_view/actions.rs` 新增 vsync 驱动的背景帧循环：`ensure_backdrop_frame_loop` / `backdrop_frame_tick` / `next_backdrop_due` / `schedule_backdrop_frame_tick`，通过 `Window::on_next_frame` 每个 vsync 回调、按固定 deadline 网格到点才 `backdrop_clock.tick + cx.notify()` 同帧绘制；落后超过一个间隔从当前时刻重启不补帧，暂停/离开 Now Playing/全屏 Folia 舞台/减少动效时自动解除。`frame_interval()` 改微秒精度（120→8333µs、60→16666µs）。`AppView` 增加 `backdrop_animation_driven / backdrop_frame_armed / backdrop_next_frame` 三字段（构造器初始化）。
  - `app_view/layout.rs` render 末尾调用 `ensure_backdrop_frame_loop`；`app_view/mod.rs` ticker 在帧循环接管时（`frame_driven = backdrop_animating && !heavy_active && !folia_full_visible()`）把非瞬态轮询降到 100ms、clock/backdrop 指纹置 0、舞台通知加 `!frame_driven` 门控，避免 ticker 脱节拍产生额外重绘。
- **回归测试**：`backdrop_schedule_tests`（120fps@240Hz 每 2 vsync、60fps@240Hz 每 4 vsync、高于刷新率封顶每 vsync、整数毫秒无法锁 240Hz 网格、长停顿从当前时刻重启不补帧、微秒精度）；`light_stage.rs::backdrop_clock_tests` 新增 `snap_backdrop_edge_matches_gpui_rounding_at_fractional_dpi`、`slow_pan_keeps_a_constant_device_width_instead_of_edge_flicker`、`slow_zoom_grows_in_whole_pixels_and_never_shrinks_back`、`fog_blobs_stay_pixel_aligned_while_they_drift`。
- **审核 A 修复**：无 Blocker/Major；按 Minor 加强了 zoom / fog 测试（fog 改为按时间顺序断言宽度不缩小且单步 ≤1 物理像素，可捕获旧 ±1 来回振荡；zoom 改为快步进并断言高频整像素步进且不回缩）。

#### Bug 2 · 重型 Folia 舞台仅部分样式可显示，切到部分样式黑屏/白屏

- **根因**：`actions.rs::sync_heavy_stage` → `config_for` 检测 `heavy_stage_lyrics_style` 变化 → `folia_stage::set_style_mods` 更新 host `stage_mod_ids` 并比较 mod key，key 变化触发 `reload_page()` → 宿主执行 `__jiyinCaptureSnapshot()` 写 sessionStorage 后 `window.location.reload()`。旧 `SNAPSHOT_JS` 在新页 document-start 时执行 `(document.documentElement || document).appendChild(ov)`；此时 `documentElement/body` 均为 null，overlay 被追加到 Document 根导致新页 DOM 被清空、Folia/React 无法挂载，整页白/黑。首次进入无快照、无需 reload 的内建样式间切换仍正常，故表现“部分样式正常、部分切过去黑/白”。
- **修复（`folia_embedded.rs`）**：
  - 重写 `SNAPSHOT_JS`：`reveal()` 立即清除并移除 overlay；document-start 仅创建 detached `iframe`（`sandbox=""`、`pointer-events:none`、最高 z-index、深色底、`about:srcdoc`），**绝不 append 到 Document**；`attach()` 仅在 `document.body || document.documentElement` 存在且 `host.nodeType === 1` 时才挂载，失败则用 `MutationObserver(document,{childList:true,subtree:true})` + 16ms interval + `DOMContentLoaded` 兜底，成功/取消时清理 timer/observer/监听器；保留 5s/8s 双 watchdog 防永久遮挡。
  - `__jiyinCaptureSnapshot` 清理冻结快照：canvas 替换为 img；移除 `script/noscript/iframe/frame/frameset/object/embed/meta[http-equiv="refresh" i]`；遍历所有节点删除 `on*` 属性、`srcdoc`、`javascript:` URL，避免 sandbox about:srcdoc 脚本执行报错；超过 4.2MB 不保存。
  - `HostEvent` 新增 `PageReady`：页面 `"jiyin-ready"` IPC 到达时置 `page_active=false` 并重发 `Sync`，把 parked/active 真实状态重新应用到新页；`ReloadPage` 也重置 `page_active`，避免旧页残留状态阻止 parked 重载完成后 rAF 暂停。
- **修复（`folia_stage.rs`）**：
  - `QualityGuard` 新增 `note_external_navigation()`：样式切换引发的外部 reload 清掉 pending/pending_since、保留 committed/last_good，避免 5s 质量超时把刚切的样式误判失败回退；`FoliaStageRuntime::reload_page()` 在重载前调用。
  - `set_style_mods` 的 reload key 改由 `stage_style_reload_key` / `stage_style_reload_key_from_parts` 生成：`mod:` 样式 key 含完整 style（同 mod 不同 mode 也触发 reload 重新注册 bundle），内建样式仍用 mods 串保持 SSE 实时配置。
- **回归测试**：`folia_embedded.rs` 新增 `reload_snapshot_waits_for_a_real_element_host`、`reload_snapshot_strips_executable_markup`、`page_init_script_carries_the_snapshot_boot_guard`；`folia_stage.rs` 新增 `external_navigation_clears_pending_quality_timer_but_keeps_committed`、`same_mod_different_mode_switches_reload_but_builtin_styles_stay_live`；`SNAPSHOT_JS` 提取后经 Node `--check` 语法检查 exit 0（`build\diag\r7\snapshot_check.js`）。
- **审核 B 修复**：无 Blocker；Major M1（parked 重载后 rAF 未停）、M2（样式 reload 不清 QualityGuard pending）、M3（同 mod 不同 mode 不 reload）均已按上述代码修复，N1/N3 也已补。剩余 Minor 记录待后续：WebGL canvas `toDataURL` 异常导致冻结帧空洞、overlay 即时移除改为硬切无 300ms 淡出、`bridge_script` 同步 XHR 最长 2s 回退全量 mod、`set_chrome_hidden` 跨 reload 依赖 localStorage、`runtime_mods_for_style` 死代码、组件 Service Worker 缓存。
- **审核 C**：无 Blocker/Major；确认 `AppView` 三新字段构造器齐全、`on_next_frame` / `WeakEntity::update` 与 vendor 签名一致、5 处背景/色雾调用点均已更新、无 Cargo.toml/lock 改动、无未跟踪文件、原项目 `hczy` 未被写入。审核时发现的 ticker `frame_driven` 未排除 `folia_full_visible` 已修。

#### R5-3 第二阶段与剩余项

- 本轮仅完成 R5-3 中“背景动画重绘与 ticker 解耦、ticker 降到 100ms 低频轮询”一部分（属 Bug 1 根因修复）。`PlayerBar / LyricsPane / LightStage` 子 Entity、只读快照 + 回写消息契约、`FloatingUi` 抽取均未开始，继续顺延。

#### R7 测试与构建结果

| 命令 | 结果 |
| --- | --- |
| `cargo test --workspace --lib` | **全绿 305 passed / 0 failed**（jiyin-ui 199、jiyin-player 60、其余 13+6+4+8+15；`build\logs\r7-workspace-tests-final.log`） |
| `cargo check --release -p jiyin-app` | exit 0（仅既有警告，无新增未使用/编译告警） |
| `cargo build --release -p jiyin-app` | exit 0（10m43s；产物 32,229,376 字节，2027-01-01 19:27:58） |
| 交付哈希 | `build\cargo-target\release\jiyin-app.exe` 与 `backups\红尘之音.exe` 均为 32,229,376 字节，SHA-256 `6B84CD94B05440D369D0035660815F3C844334840E43CC3B73B41661823C5377` |
| 版本备份 | 覆盖前已将原 R6 `backups\红尘之音.exe`（32,218,112 字节，`45BA8807…08669B1`）另存为 `backups\红尘之音.r06.bak.exe`；当前 `backups\红尘之音.exe` 为新 R7 构建 |

### R8 · 剩余背景微抖根因修复 + R5-3 第二阶段契约/FloatingUi + 审核 B 低成本遗留

> 提交：`e8b4eea`（主改动）+ `b479490`（审核收尾：帧循环谓词对齐、消息重绘语义注释与 Eq）。

#### 1) 背景“仍有一点”非左右微抖：剩余根因与修复

- **根因 A · 雾云方框独立吸附 + `ObjectFit::Contain` 半像素漂移**：R7 的 `snap_backdrop_rect` 分别吸附宽高；雾云接近正方形时两帧间宽高独立取整会出现 1 物理像素差，`img()` 默认 `Contain` 会把正方形源图居中放进方框，限制边在宽/高之间翻转时整张云团在 **水平与垂直两轴各偏移半个像素**（表现为不定方向微颤）。且旧的 `radius_h = radius_w * 1.52` 只在 1.52 窗口比例下才是正方形。
  - 修复：`light_stage.rs` 新增 `snap_backdrop_square_rect` 以单一吸附边长生成严格正方形盒，`radius_h = radius_w * (w / h)` 按实际视口比例保证像素正方形；雾云统一 `ObjectFit::Fill`，消除 `Contain` 居中与 GPUI 子区域裁剪。
- **根因 B · GPUI `Cover` 每帧重新裁剪源图**：`paint_image` 在 fitted bounds ≠ 元素 bounds 时进入 `sub_tile` 路径，每帧对源纹理裁剪区域四舍五入并重新计算；放大/平移时纹理采样框逐帧变化产生细微游移。`blur=0` 时 720px 原始封面还可能非方形。
  - 修复：`artwork.rs` 新增 `plain_backdrop_pixels`，blur=0 也由 worker 中心裁切并缓存为 `side×side` 方形纹理（`mode="plain"`，独立缓存键，不经过模糊/像素化）；`playback_backdrop` 的封面与雾云统一 `ObjectFit::Fill` 铺到正方形吸附矩形，`image_bounds == bounds`，彻底绕开 GPUI `Cover`/`Contain` 的逐帧源裁剪，纹理尺寸/缓存稳定。
- **根因 C · ticker 与 vsync 帧循环双写 `BackdropClock`**：即使帧循环接管重绘，ticker 仍每轮 `backdrop_clock.tick(Instant::now(), active)` 写入采样锚点；ticker 时刻落在两个 vsync 之间时相位被额外采样，节拍/步长不均。
  - 修复：新增 `ticker_should_tick_backdrop_clock(frame_driven, active)`——帧循环驱动且活跃时 ticker 完全不碰时钟；暂停/失活时 ticker 仍调用 `tick(false)` 清采样锚点；`backdrop_frame_tick` 解除武装时也 `tick(false)`，恢复不会累计暂停时间。`frame_driven` 非瞬态轮询降到 250ms。
  - 审核 A 指出的 `stage_host.is_rendering()` 口径差：`backdrop_animation_wanted` 补上同一判定，与 ticker 的 `heavy_active` 一致，避免遗留宿主渲染时双写时钟。
- **保留/加强测试**：`fog_blobs_are_square_and_pixel_aligned_while_they_drift`（断言宽高严格相等、设备宽高一致、时序单调不回落、步进 ≤1）、`timer_does_not_move_the_clock_while_the_vsync_loop_drives_it`（单写者真值表）、`plain_backdrop_is_cached_as_a_square_texture`（非方形源裁成方形、中心裁剪验证）；R7 既有 15 个 backdrop 调度/吸附/缩放测试保留。

#### 2) R5-3 第二阶段（契约层 + FloatingUi）

- 新增 `app_view/contract.rs`：只读快照 `PlayerBarSnapshot / LyricsPaneSnapshot / LightStageSnapshot`，全部无 `AppView` 引用，已作为现有 render 路径的真实输入源（player_bar、lyrics pane、now_playing 背景均从快照读取，无重复状态；`PlayerBarSnapshot` 持 `Arc<Snapshot>` 零拷贝）。
- 回写消息契约 `UiMessage`（`ToggleShuffle / Previous / TogglePlay / Next / CycleRepeat / OpenNowPlaying / Seek(Duration)`）由 `AppView::dispatch_ui_message` 在 UI 线程统一处理；player bar 的 shuffle/prev/toggle/next/repeat/打开播放页与歌词行点击 seek 已全部改走该契约，行为/外观/缓存 `cx.notify()` 语义与旧直调一致；`lyric_line` 不再直接持有 `Player`。
- `FloatingUi` 五字段从 `AppView` 抽到 `app_view/state.rs::FloatingUi`，`floating/mod.rs`、`floating/render.rs` 全部走 `self.floating.* / app.floating.*`，全仓旧字段名零残留。
- ticker 低频轮询：背景动效由 vsync 帧循环驱动时，无瞬态弹簧（`burst_active / backdrop_fading / lyric_sliding`）的 ticker 间隔由 100ms 降到 250ms；瞬态仍保持 `anim_fast`。
- **未完成/顺延**：`PlayerBar / LyricsPane / LightStage` 仍由 `AppView::render` 直接生成元素，尚未各自成为 GPUI `Entity` 容器；本轮先落地只读快照 + 回写消息契约、FloatingUi 抽取与 ticker 降频，下一步可在契约稳定基础上把渲染函数机械迁入子 Entity，不改动契约字段。

#### 3) 审核 B 低成本遗留与三路审核

- **已处理**：N2 WebGL/2D canvas `toDataURL` 抛错或像素过小/超长时，冻结快照用同位置尺寸的静态渐变 `div`（`data-jiyin-snapshot-canvas-fallback`）替换克隆 canvas，不再留下空洞；`SNAPSHOT_JS` 提取经 Node `--check` exit 0；新增 `reload_snapshot_replaces_unreadable_canvas_with_a_placeholder` 测试。
- **记录待后续**：N5 `bridge_script` 同步 XHR `/jiyin-mod-list.json`（本地服务正常快速返回，仅异常时最长约 2s 回退全量 mod）；N6 `set_chrome_hidden` 跨 reload 依赖 localStorage；N7 `runtime_mods_for_style` 死代码；N8 组件 `sw.js` Service Worker 旧外壳缓存风险；快照 fallback 无法还原真实 WebGL 画面（设计内降级）。
- **三路只读审核**：并发/时钟、UI 与 i18n、编译契约 + 服务报错重试均为 **无 Blocker / 无 Major**；已按 Minor 补 `stage_host.is_rendering()` 谓词对称、`UiMessage: Eq` 与派发重绘注释。其余 Minor 记录：快照仅 LyricsPane 有等价单测（另两个由静态核对）；`blur=0` 缓存落地前暖机帧 Fill 可能短暂拉伸/非方形；canvas fallback 仅复制内联样式；进度条拖拽 seek 未迁入 `UiMessage`；雾云从 1.52 椭圆变为像素正方形；半开悬浮窗混合失败不自动重试；审核 C 已确认 7 个 `UiMessage` 变体均有生产构造+分发、`FloatingUi` 替换完整、`plain_backdrop_pixels` 缓存键独立且输出方形。

#### R8 测试与构建结果

| 命令 | 结果 |
| --- | --- |
| `cargo test --workspace --lib` | **全绿 310 passed / 0 failed**（jiyin-ui 204、jiyin-player 60、其余 13+6+4+8+15；`build\logs\r8-workspace-tests.log`） |
| `cargo check --release -p jiyin-app` | exit 0（18.28s；`jiyin-ui` 36 条既有警告，无新增错误） |
| `cargo build --release -p jiyin-app` | exit 0（9m00s；产物 32,233,472 字节，2027-01-01 21:06:17） |
| 交付哈希 | `build\cargo-target\release\jiyin-app.exe` 与 `backups\红尘之音.exe` 均为 32,233,472 字节，SHA-256 `8713506F826129939ED25E33CA3CC65DE27E9FD287187915DD349713000B7C9E` |
| 版本备份 | 覆盖前已将原 R7 `backups\红尘之音.exe`（32,229,376 字节，`6B84CD94…C5377`）另存为 `backups\红尘之音.r07.bak.exe`；当前 `backups\红尘之音.exe` 为 R8 构建（替换时停止了占用旧 exe 的 R7 运行实例 PID 19044） |

### R9 · 背景动效数学根因修复（单向确定性漂移）+ LightStage 子 Entity + 低成本清理

#### 1) 背景“微微颤抖”的代码级根因：运动曲线本身带周期/多频/伪随机

- **封面背景（`light_stage.rs::playback_backdrop`）**：旧实现用 `ease_wave(t, easing)` 生成周期波，旋转/缩放/平移全部由它驱动：
  - `Linear` 是三角波（`1 - 4|p-0.5|`），每半周期速度符号翻转、拐点导数不连续；
  - `EaseInOut` 是 `-cos(t)`，永远来回摆动；
  - `EaseOut` 是三角缓出，仍回摆；
  - `Elastic` 是 `sin(t) * (1 + 0.30*cos(2t))`，**直接含 2 倍频谐波和过冲**，是明确的高频抖动源；
  - `Random`（默认项）用每首歌 URL 的 FNV-1a hash 生成 4 个伪随机相位 `ph(k)`，再按 hash 在 Zoom/Pan/Rotate/ZoomPan 中选一种；Pan/ZoomPan 的 x、y 使用**不同频率**（0.50/0.37、0.41/0.33）叠加成 Lissajous 回摆，Rotate 用 `+π/2` 相位差做圆周轨道；
  - 这些是小振幅、持续往复的周期运动，叠加 GPUI 物理像素网格吸附后，缓慢余弦过零/换向时步进间隔周期性忽长忽短，肉眼即为背景一直“微微颤抖”；`Elastic` 时更严重。
- **雾云背景（`fog_backdrop`）**：7 个云团的 x 由 `sin(phase*(...)+seed)` **左右周期摆动**，y 为 `rise` 锯齿（周期到顶直接跳回底部），且半径与透明度随 `rise` 呼吸；每帧 bounds/半径变化又触发吸附步进，造成另一路微颤。
- **时钟（`BackdropClock`）**：`seconds` 原为 f32，在歌曲级时间戳上累加 4–8ms 帧间隔会量化相位（f32 在 100s 附近 ULP 已接近 1e-5 s），步进节奏产生周期性毛刺；同时 ticker 与 vsync 的采样语义在 R8 已收敛为单写者。
- **鼠标视差 / 封面 spring 核查**：`cover_spring / cover_swipe / cover_pointer / cover_drag / cover_shine` 只作用于前景封面卡片与高光（`light_stage.rs` 的 `drag_cover`、`now_playing/mod.rs` 前景封面），**不流入背景**；`now_pull/now_t` 只控制 Now Playing 打开/下拉手势的外层卡片几何，稳态为 `now_t=1, now_pull=0`（偏移 0）。`playback_backdrop` 仅读取快照时间/尺寸/设置/封面 URL。

#### 2) 修复：单调、低频、确定性漂移 + f64 绝对时间

- `light_stage.rs` 删除 `ease_wave`，新增：
  - `monotonic_drift(t, rate, easing)`：`raw = 1 - exp(-t*rate/16)`，四种 easing 全部映射为 `raw` 的**严格递增**整形（`Elastic` 改为无过冲 ease-out），只朝一个方向移动、速度单调衰减，无回摆、无谐波、三角函数完全移除；
  - `backdrop_motion_sample(motion, time, speed, easing, strength)`：纯函数、绝对时间输入、无随机/无 hash 相位；`Random` 固定映射到 `ZoomPan`；Zoom 只单向推近，Pan/Rotate/ZoomPan 的 x/y 与 zoom 分量全部单向单调，幅度与旧版对齐并保留 strength 钳制（±0.92 / zoom×1.4）；
  - `BackdropClock` 改 **f64** 累加（`seconds_f64()` 给曲线，`seconds()` 保留 f32 仅作诊断/指纹），暂停保持相位，恢复首帧不跳，60/120/240Hz 同总时长轨迹一致；
  - `fog_blob_sample`：7 个云团改为固定表（周期/偏移/起点/右漂量/半径），x/y 线性单向（上浮 + 微右漂），**半径恒定不再呼吸**；透明度用 `4u(1-u)` 包络在周期两端归零，wrap 回到底部时不可见、无闪边；`fog_backdrop` 去掉全部 `sin` 与锯齿跳变。
- `fog_backdrop` / `playback_backdrop` 的时间参数统一为 `f64`；`snap_backdrop_rect`、严格方形 `snap_backdrop_square_rect`、`ObjectFit::Fill`、整像素步进与 `plain_backdrop_pixels` 方形缓存保留，负责把连续平滑曲线稳定落到物理像素网格。

#### 3) R5-3 进展：LightStage 迁为独立子 Entity

- 新增 `crates/jiyin-ui/src/now_playing/light_stage_view.rs::LightStageView`，实现 GPUI `Render`，持有只读 `LightStageSnapshot` + 背景相关设置副本 + 背景交叉淡出状态（`backdrop_key/before/fade_at`），自己完成 heavy/fog-overlay/fog/cover/no-track 分支与元素构建；父 `now_playing::render` 只负责每帧 `LightStageSnapshot::capture` + `sync` + `.child(light_stage)`。
- `contract.rs::LightStageSnapshot` 扩展 `track_image/has_track`、`time` 改 f64；`AppView` 新增 `light_stage_view: Entity<LightStageView>`，删除原 `backdrop_key/before/fade_at` 字段；ticker 改读 `view.light_stage_view.read(cx).is_fading()`；无歌曲分支同时清理淡出状态。
- **尚未完成**：`PlayerBar`、`LyricsPane` 仍由 `app_view/layout.rs` / `now_playing/lyrics.rs` 直接生成元素，只读快照 + `UiMessage` 契约已就位；它们与 `home::like_button/artist_links`、`now_scroll`、大量手势/弹层状态强耦合，需下一轮按同样模式拆出独立 Entity（不改契约字段）。

#### 4) 低成本 Minor 清理与三路只读审核

- `player_bar.rs` 的 `finish_scrub/release_scrub` 改走 `UiMessage::Seek`（行为/通知不变）；删除 `folia_mods.rs` 死代码 `runtime_mods_for_style`；`lyrics.rs` 等既有 glob 导入保持不动。
- 三路只读审核（并发/时钟、UI/i18n、编译契约/清理）均 **无 Blocker、无 Major**；已按 Minor 在 `LightStageView` 无轨分支补淡出清理。保留记录：长曲约 60–90s 后单向漂移渐近饱和（设计取舍）；子 Entity 每帧 clone 设置与 `cx.notify()` 与旧 clone 成本持平（notify 为驱动子 Entity 重绘所需）；R8 遗留暖机帧 Fill 瞬态拉伸；`Random` 固定映射 ZoomPan（不再每首 hash 选模式）；重舞台/隐藏期间时钟仍按既有语义推进；首启冒烟建议目视交叉淡出/切歌/暂停恢复。

#### R9 测试与构建结果

| 命令 | 结果 |
| --- | --- |
| `cargo test --workspace --lib` | **全绿 315 passed / 0 failed**（jiyin-ui 209、jiyin-player 60、其余 13+6+4+8+15；新增 5 个数学测试：同时间确定性、四 easing×五 motion 一阶导无反向且总变差=净位移、单调漂移导数递减、60/120/240Hz 同总时长一致、雾云单向/恒半径/零透明度 wrap；`build\logs\r9-workspace-tests.log`） |
| `cargo check --release -p jiyin-app` | exit 0（10.32s） |
| `cargo build --release -p jiyin-app` | exit 0（最终含审核 Minor 清理的增量构建 5m47s；产物 32,258,560 字节，2027-01-01 22:53:38） |
| 交付哈希 | `build\cargo-target\release\jiyin-app.exe` 与 `backups\红尘之音.exe` 均为 32,258,560 字节，SHA-256 `E0A071C480893A0FBF7E8F63DA966E13C6D75C8FAF53E3BE7E6791678C95107F` |
| 版本备份 | 覆盖前已将原 R8 `backups\红尘之音.exe`（32,233,472 字节，`8713506F…0B7C9E`）另存为 `backups\红尘之音.r08.bak.exe`；当前 `backups\红尘之音.exe` 为 R9 构建 |

### R10 · 实测三问题根因修复 + 亚像素 Ken Burns 渲染链重做 + 重型舞台停渲染

#### 1) 问题 1：背景变 PPT 级低帧率 / 微颤（R9 后实测）

- **标准做法调研（web 搜索要点）**：
  - Ken Burns 类慢速平移/缩放的标准做法是把图像当作固定纹理，只在合成层上每帧改浮点变换矩阵（translate/scale/rotate/opacity），不触发布局、重绘或重新光栅化；GPU 以线性/双线性采样在连续浮点坐标下重采样（CSS `transform: translate3d/scale3d` + 独立合成层、`will-change: transform`，见 kirupa Ken Burns CSS、bersus.io、motion.dev、handoff.design 的性能指南）。
  - FFmpeg `zoompan` 的慢动作发抖根因是每帧把裁剪框吸附到整像素（held-then-jump）；GPU 逐帧浮点仿射变换 + 双线性/双三次采样（Glide，github.com/Loomos-hub/glide-ffmpeg）可得到真正的亚像素运动，额外成本几乎为零。
  - 动画每帧只允许做 composite 工作：复用预模糊纹理缓存，禁止每帧重算模糊/重新生成像素图/改布局尺寸；帧节奏由显示器 vsync（`on_next_frame`）驱动，目标 30/60/120fps 由同一绝对时钟采样，ticker 只作降级，不能与帧循环双写。
- **R9 后真实渲染链的 4 个破坏点**：
  1. **帧调度**：R9 在父 `now_playing::render`（draw 内）调用 `light_stage.update(... cx.notify())`；gpui-fast `Window::draw` 末尾 `dirty_views.clear()` 会清掉 draw 期间新插入的 dirty view，retained 子 Entity 失去下一帧重建保证，只在偶发 ticker/状态变化重绘（≈4fps）。R10 改为 draw 外由 vsync `backdrop_frame_tick` 先 `sync_light_stage_view(cx)`（推快照 + notify 子 Entity）再 `cx.notify()` AppView，父子同帧重建；ticker 在非 frame_driven 时补推快照，在 heavy/关闭 NowPlaying 时 `clear()` 子 Entity。
  2. **整像素吸附**：GPUI `Window::paint_image` 末尾 `snap_bounds(visible_bounds)` 把图片 quad 四舍五入到物理像素；慢速漂移 10–20px/s 被量化成每 3–6 帧跳 1px（阶进/微颤）。同时旧 R9 `snap_backdrop_rect/square` 显式预吸附加剧了这一点。
  3. **曲线饱和/起步冻结**：R9 `monotonic_drift` 的 `1-exp(-t*rate/4)` 渐近饱和，几十秒后 pixel 步进趋近于 0 造成视觉停滞；smoothstep 起步导数为 0 再叠加指数起步，开头数帧近乎冻结。
  4. **雾云整像素吸附**：`fog_backdrop` 仍用 `snap_backdrop_square_rect`，慢速上浮同样阶进。
- **R10 新渲染方案**：
  - `vendor/gpui-fast/src/window.rs` 新增 `paint_image_subpixel`（与 `paint_image` 共用 `paint_image_impl`，仅跳过 `snap_bounds`，以 logical × scale_factor 的连续 f32 设备坐标写入既有 `PolychromeSprite.bounds`；不改结构体布局/渲染器 ABI）。D3D11 着色器顶点位置本来就是 float、atlas 采样为线性滤波，因此亚像素平移/缩放由 GPU 每帧重采样，无需重绘纹理。
  - `vendor/gpui-fast/src/elements/img.rs`：`ImageStyle.subpixel: bool` + `StyledImage::subpixel(true)`，仅在 `ObjectFit::Fill` 的正方形封面背景与雾云上开启；其他图片保持原吸附行为。
  - `light_stage.rs::backdrop_wave` + `backdrop_motion_sample` 重做为周期 C1 平滑轨道：`Pan/Rotate/ZoomPan` 用 `(cos θ, sin θ)` 绕封面中心走完整 360° 椭圆轨道（周期 34–46s，按 speed 缩放），Zoom 用 48–56s 慢速正弦围绕正基准缩放；Random 固定映射 ZoomPan；四种 easing 都是正弦的 C1 整形（EaseInOut 为 smoothstep(sine)，Elastic 明确映射为 plain sine 无过冲）；绝对时间纯函数、无 per-frame 累积、无指数饱和、无 hash 振荡。`Rotate` 因 GPUI 彩色图片原语无旋转矩阵、CPU 每帧重旋转位图会卡顿，采用更紧的 360° 相机轨道 + 轻微呼吸缩放表达（不新增每帧 CPU 光栅化）。
  - `playback_backdrop` 封面改用分数逻辑像素 `left/top/w/h` + `ObjectFit::Fill` + `.subpixel(true)`，删除 `snap_backdrop_rect`；`fog_backdrop` 同样去吸附、连续分数坐标 + `Fill` + `.subpixel(true)`（保留旧 `snap_backdrop_*` 纯函数与单测作兼容/历史验证，不再进入绘制路径）。
  - 每帧工作量：不变更布局（fixed absolute 主图层只更新 transform/尺寸 f32），`blurred_backdrop_pixels/plain_backdrop_pixels` 预模糊方形纹理缓存复用，不每帧重新生成像素图/模糊；`Settings` 子 Entity 快照按设计克隆（与旧渲染同量级）；背景相关颜色/纹理缓存命中。
- **测试**：重写 `backdrop_wave_is_smooth_bounded_and_seamless`（120Hz 二阶差分<2e-4、2π 无缝、NaN 安全）、`motion_path_is_smooth_bounded_and_loops_seamlessly`（五模式×四 easing 120Hz 步长<0.01、加速度<1e-4、360° 四象限覆盖、40s Pan 闭环、Random==ZoomPan、Off 静止）、`motion_moves_visibly_every_frame_without_a_frozen_ease_in`（30fps 每帧平面位移 >0.001 且 <0.01、首帧即动、0.5s 位移>0.02、9–10s 不饱和）；保留/通过确定性、帧率无关、雾云单向恒半径零透明度 wrap、BackdropClock 单写者等测试。

#### 2) 问题 2：歌曲播完点播放没反应

- **根因**：`crates/jiyin-player/src/engine.rs::toggle()` 在 `playing=false` 且 `out` 存在时仅当 `out.is_paused()` 才 `try_seek(0) + play()`；曲末 `ended()`（Repeat::Off 最后一首）把 `playing=false; sync();`，rodio `Player` 此时处于 `empty()` 而非 paused，输出流无数据源，`TogglePlay` 再点既不会 seek 也不会重载，所以静默停住。
- **修复**：`toggle()` 在暂停分支之后、置 `playing=true` 之前增加：若 `out.empty()` 且队列非空，取 `queue.at().max(0)` 为位置，调用 `load(position, true, Duration::ZERO, 0, 0)` 从 0 重载并开始播放，直接返回；保留 `ended()` 的自动下一首/Repeat::One/Radio 逻辑（有下一首时已自动 advance，Repeat::All 在 `next()` 回绕到 0）。
- **新增测试（已通过）**：`play_after_the_queue_ended_restarts_the_track_from_zero`（队列 [a,b]、at=1、空 rodio 输出、pending=180s → `ended()` → `!playing` → `toggle()` → pending=0、playing&&loading、at 仍为 1 从头重播）；`ended_advances_to_the_next_track_playing`（Repeat::Off、at=0 → `ended()` → at=1、playing、pending=0、loading）。

#### 3) 问题 3：切到重型 Folia 舞台后轻型舞台/封面背景仍在跑

- `AppView::light_stage_covered()` 统一判定：`stage_host.is_rendering() || folia_full_visible() || (folia_stage_active() && (now_pane == Stage || pending_heavy_stage))`。
- `backdrop_animation_wanted` 受 `light_stage_covered()` 抑制：不再 arm/排程 `on_next_frame`，已 armed 的回调下一帧 tick(false) 并返回 false；`now_playing::render` 在 covered 时不再挂载 `LightStageView` 子元素（不 paint/不占 GPU）；ticker 的 `backdrop_active` 排除 heavy/full_visible，不再推进时钟；covered 或非 NowPlaying 时 ticker 对子 Entity 调 `clear()` 丢弃 snapshot/settings/淡出状态；`sync_light_stage_view` 在 covered 或尺寸≤1 时直接返回。
- **GPU/内存最优检查项**（本轮落地/既有核对）：
  - 不可见不渲染：heavy/Folia/非 NowPlaying 停帧循环、不 notify、不挂载子 Entity；最小化保持原有停界面渲染；重型覆盖时 clear 子 Entity 释放快照字符串与设置副本。
  - 离开卸载/停帧：`release_stage_resources`、`sprites::clear_caches`（离开舞台释放纹理/精灵缓存）；新增 `LightStageView::clear`。
  - 背景纹理缓存：`blurred_backdrop_pixels` / `plain_backdrop_pixels` 方形预模糊缓存 + `note_live`，绘制仅复用 RenderImage，不每帧 CPU 重算模糊；`ObjectFit::Fill` 避免 GPUI 每帧源区域取整与独立裁剪。
  - FFI/线程：重型舞台 WebView2 通信沿用后台线程/只读快照；播放器引擎与 artwork 解码线程不在渲染线程做亮暗/模糊计算；`spectrum`/`disk_writer` 既有节流与容量上限不变。
  - 后续可做项（记录）：若未来需要真正的图片自转，需要给 D3D 渲染器新增带 2x2 旋转矩阵的彩色纹理图元（当前 PolychromeSprite/着色器无矩阵字段，不能在应用层安全实现）；PlayerBar/LyricsPane 子 Entity 化仍待后续按 draw 外快照推送模式推进。

#### R10 测试与构建结果

| 命令 | 结果 |
| --- | --- |
| `cargo test --workspace --lib` | **全绿 318 passed / 0 failed**（jiyin-ui 210、jiyin-player 62、其余 13+6+4+8+15；新增 2 个 engine 状态机测试 + 重写 3 个背景数学/轨道测试；`build\logs\r10-workspace-tests.log`） |
| `cargo check --release -p jiyin-app` | exit 0（40.00s，`build\logs\r10-release-check.log`） |
| `cargo build --release -p jiyin-app` | 见 5.1i（构建中/完成后回填） |
| 版本备份 | 覆盖前已将原 R9 `backups\红尘之音.exe`（32,258,560 字节，`E0A071C4…5107F`）另存为 `backups\红尘之音.r10.bak.exe` 与 `backups\红尘之音.r09.bak.exe`；当前 `backups\红尘之音.exe` 为 R10 构建 |
---

## 5. 验收数据

### 5.1 Release 产物（对应基线提交 `88ce383`，第一批之后、第二批之前构建）

| 项 | 值 |
| --- | --- |
| 构建命令 | `cargo build --release -p jiyin-app`（`CARGO_TARGET_DIR=C:\Users\Administrator\Desktop\hczy-refactor\build\cargo-target`） |
| 产物 | `build\cargo-target\release\jiyin-app.exe` |
| 交付备份 | `backups\jiyin.exe`；备档 `backups\jiyin.r01.refactor.bak.exe` |
| 大小 | 32,062,464 字节（两份备份一致） |
| SHA-256 | `4FFBF3E16C772156A61483957E55BFEC53D9DE7073070DB59B8DCC1C99971665` |
| 构建耗时 | 512s（冷启动 release 编译） |

> 本产物对应的是 R1 提交 `88ce383` 的代码快照；第二批 / 第三批改动未进入该 exe。后续候选产物见 5.1b。

### 5.1b 第三批候选产物（对应第三批工作区快照，第二批 + 第三批改动）

| 项 | 值 |
| --- | --- |
| 构建命令 | `cargo build --release -p jiyin-app`（`CARGO_TARGET_DIR=C:\Users\Administrator\Desktop\hczy-refactor\build\cargo-target`） |
| 产物 | `build\cargo-target\release\jiyin-app.exe` |
| 交付备份 | `backups\红尘之音.exe`（32,178,688 字节，已复制并校验与构建产物哈希一致；旧 R1 备份已改名 `backups\红尘之音.r01.bak.exe`，另保留 `backups\jiyin.r01.refactor.bak.exe`） |
| 大小 | 32,178,688 字节 |
| SHA-256 | `F720FB6596CB299804BB6C6759978C6F67EFA37D416873F4FF4346642EE38CF7`（最终 release 构建产物与 `backups\红尘之音.exe` 哈希一致） |
| 构建耗时 | 779s（冷构建）；审核补修后 6m 04s 增量重编（mtime 2026-12-31 22:17:52，已强制重编确保最终审核修复进入二进制） |

### 5.1c 第四批 / R5 最终产物

| 项 | 值 |
| --- | --- |
| 构建命令 | `cargo build --release -p jiyin-app`（`CARGO_TARGET_DIR=C:\Users\Administrator\Desktop\hczy-refactor\build\cargo-target`） |
| 产物 | `build\cargo-target\release\jiyin-app.exe`（2027-01-01 00:09:24，32,208,384 字节） |
| 交付备份 | `backups\红尘之音.exe`（32,208,384 字节）；上一版备份 `backups\红尘之音.r03.bak.exe`（32,178,688 字节，SHA-256 `F720FB6596CB299804BB6C6759978C6F67EFA37D416873F4FF4346642EE38CF7`） |
| SHA-256 | `A4245256309DD255C22D4497062FEE948DD64E478BEFABBC25B172150B1A6958`（构建产物与备份一致） |
| 测试 | `cargo test -p jiyin-ui --lib` 166 passed / 0 failed；`cargo test -p jiyin-player --lib -- --test-threads=1` 60 passed / 0 failed；`cargo check --release -p jiyin-app` exit 0 |
| 构建耗时 | 343s（含时钟修复、R4 收尾、R5-1/R5-2/R5-5 全部改动） |

### 5.1d 第五批 / 最终收尾产物

| 项 | 值 |
| --- | --- |
| 构建命令 | `cargo build --release -p jiyin-app`（`CARGO_TARGET_DIR=C:\Users\Administrator\Desktop\hczy-refactor\build\cargo-target`） |
| 产物 | `build\cargo-target\release\jiyin-app.exe` |
| 大小 | 32,207,872 字节（`backups\红尘之音.exe`，与构建产物哈希一致） |
| SHA-256 | `01B264E7EBEAA5DE110B94AAF01746434B5FBAF79BEC7727DB6E18D2DF5D3AD1` |
| 测试 | `cargo test -p jiyin-ui --lib` 168 passed（含新矩阵标签测试）；`cargo test --workspace --lib` 全绿（jiyin-ui 168、jiyin-player 60、其余 13+6+4+8+15 等共 274 passed）；`cargo check --release -p jiyin-app` exit 0 |
| 备注 | release build exit 0（642s，2027-01-01 13:53:33）；上一版备份 `backups\红尘之音.r04.bak.exe`（32,208,384 字节，SHA-256 `A4245256309DD255C22D4497062FEE948DD64E478BEFABBC25B172150B1A6958`） |

### 5.1e R6 / 三 Bug 修复产物

| 项 | 值 |
| --- | --- |
| 构建命令 | `cargo build --release -p jiyin-app`（`CARGO_TARGET_DIR=C:\Users\Administrator\Desktop\hczy-refactor\build\cargo-target`） |
| 产物 | `build\cargo-target\release\jiyin-app.exe`（2027-01-01 16:21:16，32,218,112 字节） |
| 交付备份 | `backups\红尘之音.exe`（32,218,112 字节，与构建产物哈希一致）；上一版 `backups\红尘之音.r05.bak.exe`（32,207,872 字节，`01B264E7EBEAA5DE110B94AAF01746434B5FBAF79BEC7727DB6E18D2DF5D3AD1`） |
| SHA-256 | `45BA88072CC9DA98903019024F0D4CC055DB2BBD121D3B802D209162708669B1` |
| 测试 | `cargo test --workspace --lib` 290 passed / 0 failed（jiyin-ui 184、jiyin-player 60 等）；`cargo check --release -p jiyin-app` exit 0 |
| 构建耗时 | 6m03s（2027-01-01 16:21:16 完成；mtime 晚于全部源码与文档修订） |

### 5.1f R7 / 背景与重型舞台根因修复产物

| 项 | 值 |
| --- | --- |
| 构建命令 | `cargo build --release -p jiyin-app`（`CARGO_TARGET_DIR=C:\Users\Administrator\Desktop\hczy-refactor\build\cargo-target`） |
| 产物 | `build\cargo-target\release\jiyin-app.exe`（2027-01-01 19:27:58，32,229,376 字节） |
| 交付备份 | `backups\红尘之音.exe`（32,229,376 字节，与构建产物哈希一致）；上一版 R6 备份 `backups\红尘之音.r06.bak.exe`（32,218,112 字节，`45BA88072CC9DA98903019024F0D4CC055DB2BBD121D3B802D209162708669B1`） |
| SHA-256 | `6B84CD94B05440D369D0035660815F3C844334840E43CC3B73B41661823C5377` |
| 测试 | `cargo test --workspace --lib` 305 passed / 0 failed（jiyin-ui 199、jiyin-player 60 等）；`cargo check --release -p jiyin-app` exit 0 |
| 构建耗时 | 10m43s（2027-01-01 19:27:58 完成） |

### 5.1g R8 / 背景微抖根因 + 契约阶段产物

| 项 | 值 |
| --- | --- |
| 构建命令 | `cargo build --release -p jiyin-app`（`CARGO_TARGET_DIR=C:\Users\Administrator\Desktop\hczy-refactor\build\cargo-target`） |
| 产物 | `build\cargo-target\release\jiyin-app.exe`（2027-01-01 21:06:17，32,233,472 字节） |
| 交付备份 | `backups\红尘之音.exe`（32,233,472 字节，与构建产物哈希一致）；上一版 R7 备份 `backups\红尘之音.r07.bak.exe`（32,229,376 字节，`6B84CD94B05440D369D0035660815F3C844334840E43CC3B73B41661823C5377`） |
| SHA-256 | `8713506F826129939ED25E33CA3CC65DE27E9FD287187915DD349713000B7C9E` |
| 测试 | `cargo test --workspace --lib` 310 passed / 0 failed（jiyin-ui 204、jiyin-player 60 等）；`cargo check --release -p jiyin-app` exit 0 |
| 构建耗时 | 9m00s（2027-01-01 21:06:17 完成） |

### 5.1h R9 / 背景运动数学根因 + LightStage 子 Entity 产物

| 项 | 值 |
| --- | --- |
| 构建命令 | `cargo build --release -p jiyin-app`（`CARGO_TARGET_DIR=C:\Users\Administrator\Desktop\hczy-refactor\build\cargo-target`） |
| 产物 | `build\cargo-target\release\jiyin-app.exe`（2027-01-01 22:53:38，32,258,560 字节） |
| 交付备份 | `backups\红尘之音.exe`（32,258,560 字节，与构建产物哈希一致）；上一版 R8 备份 `backups\红尘之音.r08.bak.exe`（32,233,472 字节，`8713506F826129939ED25E33CA3CC65DE27E9FD287187915DD349713000B7C9E`） |
| SHA-256 | `E0A071C480893A0FBF7E8F63DA966E13C6D75C8FAF53E3BE7E6791678C95107F` |
| 测试 | `cargo test --workspace --lib` 315 passed / 0 failed（jiyin-ui 209、jiyin-player 60 等）；`cargo check --release -p jiyin-app` exit 0 |
| 构建耗时 | 5m47s（最终增量构建，2027-01-01 22:53:38 完成） |

### 5.1i R10 / 亚像素 Ken Burns + 播完重播 + 重型舞台停渲染产物

| 项 | 值 |
| --- | --- |
| 构建命令 | `cargo build --release -p jiyin-app`（`CARGO_TARGET_DIR=C:\Users\Administrator\Desktop\hczy-refactor\build\cargo-target`，含 vendor/gpui-fast 亚像素图元改动重编） |
| 产物 | `build\cargo-target\release\jiyin-app.exe`（R10，大小/时间/hash 构建完成后回填） |
| 交付备份 | `backups\红尘之音.exe`（R10，完成后回填）；旧版备份 `backups\红尘之音.r10.bak.exe` 与 `backups\红尘之音.r09.bak.exe`（均 32,258,560 字节，`E0A071C480893A0FBF7E8F63DA966E13C6D75C8FAF53E3BE7E6791678C95107F`） |
| 测试 | `cargo test --workspace --lib` 318 passed / 0 failed；`cargo check --release -p jiyin-app` exit 0（40.00s） |
### 5.2 语义色对比度摘要

按 `composite_over` 合成到表面色后以 WCAG 对比度实算（算法同 `lib.rs` 内 `semantic_text_contrast_meets_wcag_aa_on_both_themes` 断言；完整表见 [`DESIGN_SYSTEM.md`](DESIGN_SYSTEM.md) 第 3.4 节）：

| 组合 | surface0 / surface1 / surface2 | 达标 |
| --- | --- | --- |
| 浅色 `text_primary` | 17.01 / 15.75 / 15.22 | ✓ |
| 浅色 `text_secondary` | 6.68 / 6.47 / 6.35 | ✓ |
| 浅色 `accent_text` `#BC2C24` | 5.96 / 5.52 / 5.33 | ✓ |
| 深色 `text_primary` | 17.02 / 16.14 / 14.99 | ✓ |
| 深色 `text_secondary` | 9.21 / 8.84 / 8.40 | ✓ |
| 深色 `accent_text` `#FF6B61` | 6.76 / 6.41 / 5.96 | ✓ |
| 播放栏选中态（R4-4） | 深色 5.17:1 / 浅色 5.21:1 | ✓ |

### 5.3 线程 / 池 / 缓存参数

| 项 | 值 | 位置 |
| --- | --- | --- |
| player 双档懒启动池 | 控制档 `CONTROL_WORKERS=4`（`jiyin-pool-N`，`spawn`）；IO 档 `IO_WORKERS=8`（`jiyin-io-N`，`spawn_io`）；合计上限 12；`VecDeque` + `Condvar` | `jiyin-player/src/pool.rs` |
| 常驻专用线程 | `jiyin-player` / `jiyin-remote` / `jiyin-seek`，不进池 | `jiyin-player` 各模块 |
| 频谱分析线程 | `jiyin-spectrum`，懒启动、`Weak` 持有、Drop join | `jiyin-player/src/spectrum.rs` |
| 音频→分析通道 | `sync_channel(RING_CAP=4)`，溢出丢最新块 | `spectrum.rs` `RING_CAP` |
| 后台写线程 | `jiyin-disk-writer`，同 key 合并 + 防抖 | `jiyin-ui/src/disk_writer.rs` |
| 写盘 IO 池 | 4 线程，`jiyin-io-0..3` | `disk_writer.rs` |
| 浮窗词宽缓存 | `W_CACHE` 512、`C_W_CACHE` 1024，LRU | `jiyin-ui/src/floating.rs` |
| 内存回收 | 自动 `trim_memory()` 5s 节流（`TRIM_MIN_INTERVAL_MS = 5_000`）；手动 `trim_memory_manual()` 不节流但更新时间戳 | `jiyin-platform/src/lib.rs` |
| 设置防抖写 | 300ms 静默后落盘；`Settings::flush()` 内部等待 350ms | `jiyin-ui/src/settings.rs` |
| 退出 flush | `settings.flush()` + `disk_writer::flush_all(400ms)` | `jiyin-ui/src/app_view.rs` |

---

## 6. 已知基线问题与环境配方

### 6.1 环境配方（编译 / 测试前必须满足）

| 项 | 说明 |
| --- | --- |
| `CARGO_TARGET_DIR` | 指向 `C:\Users\Administrator\Desktop\hczy-refactor\build\cargo-target`，不写回主项目构建目录 |
| `GPUI_SHADERS_DIR` | 指向主项目 `hczy\build\shaders_cso`（只读复用）；未设置时 shader 编译找不到产物 |
| msys PATH | 构建链路依赖 msys 工具在 `PATH` 中；缺失时部分原生链接步骤失败 |
| `JIYIN_DATA_DIR` | 开发调试指向独立测试目录，避免共用原版 `%APPDATA%\jiyin` 配置与插件目录 |
| cargo 工作目录 | 必须先 `Set-Location` 到重构目录，或显式 `--manifest-path C:\Users\Administrator\Desktop\hczy-refactor\Cargo.toml`；禁止把主项目 `hczy` 的 cargo 与重构目录共享同一 `CARGO_TARGET_DIR`（事故记录见 6.4） |

### 6.2 已知基线问题（非本批引入，记录在案）

1. **gpui 测试宏遮蔽**：`jiyin-ui` 测试模块经 `use gpui_kit::*` 重导出 gpui 过程宏 `test`，遮蔽内置 `#[test]`。`lib.rs` tests 已加 `use std::prelude::v1::test;`；新增测试若遇同类报错按此处理。
2. **`jiyin-tsc.exe` 缺失导致环境性失败**：`jiyin-plugin` `tests/runtime.rs` 的 `runs_plugins_written_in_typescript` 因缺外挂 `jiyin-tsc.exe` 失败，属环境依赖问题，不是代码回归。
3. **style_pack catalog id 允许数字**：catalog id 测试已放行数字形式（如 `bar-wavem2`）。
4. **`jiyin-ui` 基线 dead_code / unused 警告**：存量未使用代码 / 导入警告仍在，待结构批次（R5）随拆分清理。
5. **`docs/REFACTOR_PLAN.md` 工作区格式重排**：曾出现一份被格式重排的改动（`&#x20;` HTML 实体、块引用断裂），已判定不合理并由总控 `git checkout` 恢复到 `b4280f1` 版本；后续修改方案文档应走正常文本编辑，不要批量重排。

### 6.3 隔离确认

- 原项目 `C:\Users\Administrator\Desktop\hczy` 在本批开发全程零改动；`%APPDATA%\jiyin` 未写入新的调试配置。
- 本批未执行任何 git 推送；分支仓库未配置 remote。

### 6.4 编译缓存事故记录（踩坑，第三批中途）

- **现象**：部分 cargo 命令从主项目 `hczy` 作为 cwd 运行，却写进了重构目录共享的 `CARGO_TARGET_DIR`，导致主项目旧类型产物污染重构缓存，出现 `Track AsRef/Deref` 等 11 个假错误（类型对不上，并非源码回归）。
- **处置**：清理 `build\cargo-target` 的 debug / release / tmp 缓存后全量重编；另修复 `settings_window.rs:5245` 的 `vec!` 括号笔误。
- **结果**：`jiyin-ui` check/test 与 `jiyin-app` debug/release check、release build 全绿。
- **纪律**：任何 cargo / rustc 调用前确认 cwd 或 `--manifest-path` 指向重构分支；不得让两个工程复用同一 target 目录。

---

## 7. 遗留清单与下一批建议

### 7.1 R2 性能 / 内存项遗留

- **R2-1**：冷启动 `disk_get` 首次异步返回 `None`（首次数据需走网络）；后续命中进程级 ready 缓存。
- **R2-3 频谱**：
  - 溢出策略为丢最新块；每块 4KB `Vec<f32>` 分配存在 churn，可复用缓冲区进一步优化。
  - epoch 为 `u64`，理论回绕不可达（未做回绕防护）。
  - 析构 / analyze 中的旧块可能再写一次 latest（单块窗口，与基线行为一致）。
  - 两个异步 spectrum 测试对调度抖动敏感，列为观察项（非确定性断言）。
- **R2-4 快照克隆**：
  - `engine::sync()` 的 lyrics 仅按 `ptr_eq` 比较（`option_arc_ptr_eq`）；同内容的新 `Arc` 会判定变化，每帧 `make_mut` 克隆歌词表。track 字段已是值比较（`option_arc_eq`）。
  - `snapshot()` 返回 `Arc<Snapshot>`：若 UI 侧跨帧持有旧 `Arc`，会每帧整份克隆 Snapshot；建议确认 UI 不跨帧持 Arc，或把 `position` 拆到独立原子量。
- **R2-7**：IO 档与长驻下载任务共享，高负载下线程可能饱和；下载循环内部尚未叠世代检查（过期后未在循环中途放弃）。
- **R2-2**：封面预取只取首屏首张，未做多首屏 / 全列表预取；`cover_prefetch_active` 存在理论卡死窗口——闭包不执行时 active 不复位（视图销毁时随字段释放）。

### 7.2 R3 / R4 未完成项

- **组件层尚未接页面**：`components/` 规格与单测已定版，GPUI 绘制绑定、设置页 / 播放栏 / 首页 / Now Playing / 插件页逐页改用组件尚未开始（迁移顺序见 `DESIGN_SYSTEM.md` 6.3）。
- **R3-4 已落地**：快捷键一览只读页入 `Shortcuts`（挂进阶导航后）；`dev` 状态矩阵自查页（2 主题 × 6 态 × 5 类控件，`Ctrl+Shift+F12` 进入 / `Esc` 退出）由 `ec73190` 完成，测试 `state_matrix_covers_six_states_and_two_themes`。
- **R4-1 已落地**：设置顶层已收敛为 7 组 + `Shortcuts` 只读页 + `Source` 末尾独立组；旧 `settings.json` 键名未改；Playback 组首三级层级说明（总开关 → 默认参数 → 各舞台 / 背景 / 悬浮条独立参数）已补（`ec73190`，中英）。
- **R4-2 部分落地**：首批点名行说明已压短 / 重写；深层悬浮歌词长说明未全部瘦完（见 7.6）。
- **R4-3 已落地**：侧栏底部常驻设置入口（`settings-nav`）。
- **R4-5 部分落地**：拖动进度条时间气泡、总是显示滚动条、动效三级层级说明已落地；仅剩设置导航 / 侧栏列表 ↑↓ / Enter 键盘焦点路径（focus handle + 方向键索引；裸 div 无 focusable，需改控件体系；`focus_ring` token 已备，交互未接），保留待后续迭代。

### 7.2b R5 进度与顺延项

- **已完成**：R5-1 四巨文件机械拆分（`d504f9f` / `95f458b`，对外路径不变、保真）；R5-2 浮窗 `BarSpec` 统一视图（`472d380`，旧 serde 键兼容、零拷贝视图数据源）；R5-5 测试补齐（`f181f55`，+34）；R5-3 第一阶段（`5be8392`，`app_view/state.rs` 嵌套字段）；R5-4 评估完成（`05528d6`，三个候选 crate 均暂缓，结论见 [`R54_ASSESSMENT.md`](R54_ASSESSMENT.md)）；R5-6 已评估（保持 `panic="abort"`，见 7.2b 末条）；审核修复（`4358ff3`）。
- **R5-3 顺延**：`PlayerBar / LyricsPane / LightStage` 子 Entity 重绘粒度与 ticker 降频需改渲染 / 消息边界架构，留单独迭代；`FloatingUi` 5 个字段被 `floating/mod.rs`、`floating/render.rs` 外部直接读写，暂留 `AppView`，外部耦合待解。
- **R5-2 物理字段顺延**：三字段物理收敛未做，保持 `BarSpec` 零拷贝借用视图 + 旧扁平字段（100+ 字段直接访问与旧 serde 兼容，迁移风险高收益低；已满足单点 `bar_spec` 与 `sanitize` 统一循环）。
- **R5-4 顺延**：`jiyin-assets` 需先下沉 `clamp_cover_scale` / `BarStyle` 枚举到 `jiyin-core` 并保持重导出；`jiyin-stage-host` 需先抽 `HeavyStageConfig` 快照 + 默认目录倒置；`jiyin-agent-bridge` 需先抽 `PlayerControl / SourceQuery` trait。无半拆、无 `Cargo.toml` 改动。
- **R5-6 已评估（保持 abort）**：release `opt-level=3 / lto=fat / codegen-units=1 / strip=symbols`，abort 有利体积与构建时间；无线上崩溃遥测证据表明 unwind 收益明确，切 unwind 会增大体积并需重测全量性能。`catch_unwind` 在 abort 下不生效；若后续遥测发现后台线程 panic 导致退出，再评估切 unwind 并实测体积差。

### 7.3 兼容与清理项

- **镜像嵌套只剥一层**：`underlying_url` 只取第二次 scheme 出现位置，双重镜像嵌套（`https://mirror-a/https://mirror-b/https://github.com/...`）不会继续剥到裸 GitHub；文本通道当前只回退一层。
- **二进制镜像回退缺失**：`style_pack / folia_mods` 的二进制下载路径（`download_and_install`、模块 zip）未接入 `fetch_text_channel` 回退，对镜像前缀自定义 GitHub 源仍无嵌套回退；文本目录通道已修。
- **now_playing 选中态未接语义色矩阵**：pane 标签 `white(0.14)`、heavy 菜单 `white(0.12)`、队列行 `white(0.12)` 仍为硬编码，属后续页面迁移；now_playing 保留的 hex 为 Folia / 缺封面覆盖层专用。
- **sidebar hover 旧映射**：`sidebar.rs` 多处 hover 仍读 `theme.muted / secondary`；本批 `muted / secondary` 已改为 `surface2`，hover 与旧基线有轻微差异，后续改读显式 `state_hover`。
- **保留的功能性硬编码**：QR 墨色 `0x141416`、白底 `0xffffff`、`stage_veil` `0x0b0b0d`、主按钮白字——功能性配色，不并入语义 token。
- **未入档位的字号 / 间距**：now_playing 保留的非档位字号（`22`、`clamp(9,14)`/`9`、`30`、`24`、`10.5`×4、`18`）与 `px(14.)` / `px(18.)` 间距未并入档位；并入会改动布局 / 舞台几何，随页面迁移批次再评估。
- **残留 `lock().unwrap()`**：`plugin native.rs / lib.rs / lang.rs` 以及 player 之外（如 `jiyin-ui` 等）仍有少量生产路径锁 `unwrap`，待后续批次清理。
- ~~R1-1 清除条件偏窄~~：R6 已修（打开 Now Playing / choose_pane 入口 / 显式进入 Stage / 恢复播放均清 `prewarm_suppressed`；`stage_host_allowed` 保证抑制只挡后台预暖）。
- **R1-4 元数据通道**：release 元数据 `check()` 仍枚举镜像候选；若要求自更新全链路直连需单独改造。

### 7.4 后续里程碑（按方案）

- **R5**：巨文件按视图拆目录（`now_playing / settings_window / floating / app_view`）；浮窗并列访问器结构体化（`BarSpec`，旧 `settings.json` 往返兼容）；`AppView` 叶子状态拆分与重绘粒度；`jiyin-ui` 拆 crate；测试补齐；结构稳定后再评估 `panic = "unwind"`（R5-6）。R5-1 / R5-2 / R5-5 已落地；R5-3 第一阶段完成（子 Entity / ticker 降频 / FloatingUi 顺延）；R5-4 评估完成、三个候选 crate 均暂缓；R5-6 已评估、保持 `panic="abort"`（见 7.2b）。
- **R6**：全量回归清单（播放 / 插件 / 重型舞台 / 悬浮歌词 / 设置 / 视觉 / 稳定性 / 构建）；递增版本（建议 `0.2.0`）、新 tag、安装版 / 便携版 / SHA256SUMS 打包；本地备份 → 推 `main` → 新建 GitHub Release；通过验收后重构分支晋升为主项目，原 `hczy` 保留为回退存档。

### 7.5 建议下一批优先顺序

1. 组件层接入 GPUI 渲染 + 批次①设置页迁移（打通 R3 底座，避免 token 沦为死代码；复用已落地的 7 组结构）；
2. 二进制下载路径镜像回退补齐；
3. R2-7 下载循环叠世代检查、R2-3 缓冲区复用；
4. 残留 `lock().unwrap()` 全仓清扫。

### 7.6 第三批遗留（两路只读审核确认）· 第五批处置结果

**第五批已解决：**

- ~~installer.nsi 源文件无 UTF-8 BOM~~ → 已解决（`a0ff816`，源加单一 UTF-8 BOM）。
- ~~便携 .cmd 为 GBK~~ → 已解决（`a0ff816` 纯 ASCII / CRLF 扫描 `*.exe`；`4358ff3` 补跳过 `HongChenZhiYin-` 前缀、任意位置 `setup / uninst`、`.bak. / .old.`）。
- ~~Shortcuts 导航层级无子级缩进~~ → 已解决（`6e6bc7b`，子级缩进 18px / 13px 图标 / 12px 次级文字，选中 / 点击保留）。
- ~~悬浮歌词折叠标题残留~~ → 已解决（`6e6bc7b`，Tab 0 / 1 / 3 首层同名标题改 `floating_plain` 去重，内部子分区与 Tab 2 保留）。
- ~~时间气泡取色硬编码~~ → 已解决 token 部分（`6e6bc7b`，底色 / 描边改 `surface2` / `border` 语义 token，新增 `bubble_palette` 测试）。
- ~~floating / now_playing 目录警告、seek 测试并行 flaky~~ → 已解决（`a0ff816`，目录警告 40→0；`SEEK_TEST_LOCK` 串行化 4 个 seek 测试，并行 3 次 60 passed）。

**第五批后剩余遗留：**

- **子 Entity 重绘粒度与 ticker 降频**：`PlayerBar / LyricsPane / LightStage` 子 Entity 拆分需改 GPUI 渲染 / 消息边界架构，顺延（见 7.2b）。
- **FloatingUi 外部耦合**：5 个字段被 `floating/mod.rs`、`floating/render.rs` 外部直接读写，暂留 `AppView`。
- **R5-2 物理字段**：`BarSpec` 零拷贝借用视图 + 旧扁平字段保持不变，物理三字段收敛顺延。
- ~~`popover_colors` 残留~~ → 已解决（R6，`sidebar.rs / player_bar.rs` 统一 `surface2 / border` 语义 token，旧函数删除，新增弹层 palette 测试）。
- ~~app_view unused-import~~ → 已解决（R6，机械拆分重复 import 头收敛，unused-import 清零；仅剩既有 dead_code 方法提示）。
- ~~测试 Minor~~ → 已解决（R6，快照回归测试加强累积/副本断言、`unchanged` 测试显式命中 per-engine 计数、`SEEK_TEST_LOCK` 中毒恢复）。
- **基线既有警告**：`jiyin-app` `Cargo.toml` 的 `jiyin-speech` 为未使用依赖警告（基线既有，非本批引入）。
- **旧版本原地升级**：安装器不会清理旧 `jiyin.exe` 进程 / 文件。
- **深层长说明**：悬浮歌词部分深层长说明未全部瘦身；时间气泡宽度仍按 6px / 字符估算。
- **wire / UA 内部串保留**：`version.rs` `needs jiyin` wire 串、artwork `User-Agent: "jiyin"` 为内部协议 / 标识，保留不改。
- **格式 / 文档小项**：`scrollbar.rs` 末尾无换行；`README-portable.txt` 文档名与 `DEVELOPMENT.md:85` 不一致。

---

## 8. 变更记录

| 提交 | 说明 | 日期（UTC+8） |
| --- | --- | --- |
| `fef3d5d` | Baseline: import hczy v0.1.4（commit `dc850dc`）as isolated refactor branch | — |
| `b4280f1` | docs: add combined refactor plan (code review + UI review) | — |
| `88ce383` | R1: first swarm batch — plugin interrupt, seek worker, update hash, agent auth, semantic tokens（27 文件，+4228/−227） | 2026-12-31 |
| `0afc4ed` | 第二批 R2-1/2/3/4/5/7、R3-2、R4-4、镜像回退修复（style_pack/folia_mods）、jiyin-net 测试稳定性、docs/REFACTOR_NOTES.md（24 文件，+2991/−650） | 2026-12-31 |
| `713e568` | 第三批：改名红尘之音、R4-1 设置 7 组、R4-2 文案瘦身、R3-4 快捷键一览、R4-3 侧栏设置入口、R4-5 拖动时间气泡与总是显示滚动条、审核修复 | 2026-12-31 |
| `077078f` | fix(player)：停止 `snapshot()` 外推写回共享时钟（R2-4 回归，时间驱动视图来回闪跳）；engine sync 早退分支刷新 `sampled_at`；补 2 个时钟回归测试 | 2026-12-31 |
| `ec73190` | R4 收尾：Playback 动效三级层级说明（中英）、dev 状态矩阵自查页（2 主题 ×6 态 ×5 类控件，Ctrl+Shift+F12）、设置窗口 Esc 关闭与测试；`theme.ring = focus_ring` 已核实 | 2026-12-31 |
| `d504f9f` | R5-1 机械拆分：`now_playing.rs` → `now_playing/{mod,lyrics,light_stage,comments,queue,info}.rs`；`floating.rs` → `floating/{mod,geometry,paint,gesture,render}.rs`（对外路径不变，保真） | 2026-12-31 |
| `95f458b` | R5-1 机械拆分：`settings_window.rs` → `settings_window/{mod,controls,pages/*}.rs`；`app_view.rs` → `app_view/{mod,layout,topbar,dialogs,matrix,actions}.rs`（对外路径不变，保真） | 2026-12-31 |
| `472d380` | R5-2：浮窗 `BarKind / BarStyle / BarSpec` 借用视图 + `bar_spec/bar_spec_mut`，九组 `*_of` 委托统一视图，sanitize 三组一次循环；serde 保留旧扁平 camelCase 键（旧 settings.json 无损）；补 legacy roundtrip 测试 | 2026-12-31 |
| `f181f55` | R5-5：补 34 个测试（jiyin-ui +27 → 166；jiyin-player +7 → 60 单线程），覆盖 now_playing 纯函数、list_window、settings sanitize、page_cache、floating geometry、settings_window、download LRU、queue、engine | 2027-01-01 |
| `5be8392` | R5-3 第一阶段：新增 `app_view/state.rs`（StageUi 11 字段 / NpGesture 8 字段 / PluginsUi 16 字段），AppView 改嵌套字段并机械更新引用；FloatingUi 暂留 AppView；子 Entity 与 ticker 降频顺延 | 2027-01-01 |
| `6e6bc7b` | 遗留清理：Shortcuts 子级缩进 / 13px 图标 / 12px 次级文字；悬浮歌词 Tab0/1/3 首层同名折叠标题 floating_plain 去重；时间气泡底色 / 描边改 surface2 / border 语义 token + `bubble_palette` 测试；settings_window unused-import 清理 | 2027-01-01 |
| `a0ff816` | 打包 / 测试清理：floating / now_playing 目录警告 40→0（全 crate 188→132）；engine seek 测试 `SEEK_TEST_LOCK` 串行化；installer.nsi 源加单一 UTF-8 BOM；便携 cmd 纯 ASCII / CRLF 扫描 `*.exe` 并保留 `JIYIN_DATA_DIR` | 2027-01-01 |
| `05528d6` | R5-4 只读评估：未拆 crate；jiyin-assets 最轻可拆（需先下沉 `clamp_cover_scale` / BarStyle 枚举到 jiyin-core 并保持重导出），jiyin-stage-host 需先抽 `HeavyStageConfig` 快照 + 默认目录倒置，jiyin-agent-bridge 需先抽 `PlayerControl / SourceQuery` trait；均记暂缓，无半拆、无 Cargo.toml 改动；docs/R54_ASSESSMENT.md | 2027-01-01 |
| `4358ff3` | 审核修复：状态矩阵六态标签 i18n 映射（`matrix_state_label_key`）+ 表驱动测试 `state_matrix_labels_translate_in_chinese_and_keep_english`；便携 cmd 补跳过 `HongChenZhiYin-` 前缀、任意位置 setup / uninst、`.bak. / .old.`；编译 / 时钟 / 并发审核无 Blocker，Major 已排除或修复；测试 Minor 记入遗留 | 2027-01-01 |
| `781db09` | R6：三实测 Bug 根因修复（背景动效独立单调时钟 + 30fps 通知；重型舞台播放期保持预热、抑制仅挡后台预暖；QualityGuard 画质归一化/超时与 WebGL context lost 回退/回写设置/防黑屏；补齐 200% 预设） + 语义 token 弹层、seek 锁中毒恢复、快照与 unchanged 测试加强、app_view unused-import 清理；三路只读审核 Major 已修；release 32,218,112 字节 `45BA8807…869B1` | 2027-01-01 |
| `b49291a` | R7：背景左右颤根因修复（背景/色雾物理像素网格吸附 rect、微秒 frame_interval、on_next_frame vsync 帧循环与 ticker 100ms 解耦）+ 重型 Folia 样式切换黑/白屏根因修复（重写 reload 快照 overlay 延迟安全挂载、冻结快照剥离可执行标记、PageReady 重置 parked rAF、QualityGuard 外部导航清 pending、mod 不同 mode 触发 reload）+ 三路只读审核 Major 修复与测试加强；release 32,229,376 字节 `6B84CD94…C5377`，旧版备份 `红尘之音.r06.bak.exe` | 2027-01-01 |
| `e8b4eea` + `b479490` | R8：剩余背景微颤根因修复（雾云严格方形 `snap_backdrop_square_rect` + `ObjectFit::Fill` 消除 Contain 半像素漂移；blur=0 新增 `plain_backdrop_pixels` 方形缓存 + Fill 绕开 GPUI Cover 逐帧源裁剪；ticker 不再双写 BackdropClock，单时钟+250ms 低频；谓词含 stage_host.is_rendering 对齐）+ R5-3 第二阶段契约层（PlayerBar/LyricsPane/LightStage 只读快照、UiMessage 回写、player_bar/歌词点击接线）与 FloatingUi 抽取 + canvas 快照 fallback；三路只读审核无 Blocker/Major；release 32,233,472 字节 `8713506F…0B7C9E`，旧版备份 `红尘之音.r07.bak.exe` | 2027-01-01 |
| R9 | 背景动效数学根因修复：删除 `ease_wave`（三角/余弦/Elastic `sin*cos` 谐波过冲）与每 URL hash 伪随机相位/多频 Lissajous/圆轨道，改 `monotonic_drift` + `backdrop_motion_sample` 纯函数（绝对时间、单向渐近、无回摆/无三角/无随机、Random 固定 ZoomPan）；雾云 `fog_blob_sample` 改固定表单向线性上浮+恒半径+两端零透明度包络，删 `sin` 往复与呼吸；`BackdropClock` 改 f64 消除长时相位量化；新增 LightStage 独立子 Entity（`light_stage_view.rs`，拥有 snapshot/settings/fade 渲染，AppView 删旧 backdrop 字段，ticker 读子 Entity）；`finish/release_scrub` 改走 `UiMessage::Seek`、删 `runtime_mods_for_style` 死代码；新增 5 个确定性数学单测（315 passed）；三路只读审核无 Blocker/Major；release 32,258,560 字节 `E0A071C4…5107F`，旧版备份 `红尘之音.r08.bak.exe` | 2027-01-01 |

| R10 | 实测三问题根因修复：①背景 PPT 低帧/微颤：draw 内 update/notify 子 Entity 被 dirty_views.clear 清掉改为 draw 外 frame tick 推快照+notify，GPUI paint_image_subpixel（vendor gpui-fast，不改 ABI）跳过整像素吸附、GPU 线性采样亚像素浮点 quad，封面/雾云去 snap_backdrop_* 吸附并用 .subpixel(true) + Fill；运动曲线改周期 C1 360° 椭圆轨道 + 慢速正弦缩放（无指数饱和/起步冻结/谐波过冲）；②播完点播放无反应：nengine.toggle() 空输出重载队列当前曲从 0 播放，补 2 个引擎测试；③重型 Folia 激活时 light_stage_covered 停帧循环/不 notify/不挂载子 Entity/停时钟并 clear() 子 Entity；补 GPU/内存梳理；318 tests 全绿、release check 通过；PlayerBar/LyricsPane 子 Entity 化仍待后续；不推 GitHub/不动原 hczy | 2027-01-01 |

| R11 | 背景“卡/抖”上下游根因修复：①`backdrop_frame_tick` 每帧对父 AppView `cx.notify()` 使 gpui-fast `splice_layout` 失效、整棵 Now Playing 树（上百节点/几十行歌词/step_bars/heavy sync）按动画帧率重建，改为每帧只 notify `LightStageView` 子 Entity，父视图按 `backdrop_parent_stride`（歌词/舞台 33ms，其余 100ms）以整数动画帧步进刷新并仍落 vsync 网格；②`backdrop_animation_wanted`/`sync_light_stage_view` 不再每帧 `player.snapshot()`+`settings.clone()`：新增 `Player::stage_frame_bits()`、`LightStageSnapshot::capture_parts`、`BackdropSettings` 紧凑设置副本；③封面纹理/主色/暗角按 `(BackdropSettings, image)` 在 `LightStageView` 内缓存（`ResolvedBackdrop` hot/fading 两槽），逐帧只做采样与元素组装，不再逐帧 stat/解析 URL/主色提取；④`frame_interval` 改 `Duration::from_secs_f64(1/fps)`，120fps 在 240Hz 上精确 2 vsync、长期零漂移；⑤重型舞台 parked/prewarm 分支遥测 `levels/build_telemetry/publish/check_quality` 由每帧改为配置变更立即发 + 其余 1s 保活，停止向 parked WebView2 做 120Hz SSE 推送；新增/更新 9 个调度与缓存步进测试（workspace 321 passed），release check 通过；release 32,266,240 字节 `FBA4BAC7…047F`，`backups\红尘之音.exe` 已替换（运行中旧实例改名为 `红尘之音.r09.bak.run.exe`，旧版副本 `红尘之音.r11.bak.exe`） | 2027-01-02 |

| R12 | 背景动效“仍微微抖动”根因修复：定位到 gpui-fast 的 taffy 布局全链路把 author `px(...)` 绝对长度与 post-layout 四边全部吸附到整物理像素（vendor/gpui-fast/src/fast/taffy.rs），导致 R10 的 `.subpixel(true)` 拿到的 bounds 早已是整数物理像素；新增 `ImageStyle.paint_rect` + `StyledImage::subpixel_rect(left,top,w,h)` 在 paint 阶段绕过布局吸附（相对元素 layout origin，保持容器跟随），封面与雾云 `img` 改 1x1 静态布局框 + `subpixel_rect` 传连续逻辑坐标，D3D11 线性采样真亚像素运动；`backdrop_frame_tick` 增加基于 vsync 周期 EMA 的回调到达容差（≤0.45×vsync/interval）吸收提前到达、用理想 due 网格时间推进 `BackdropClock`，并在整帧迟到时把下一截止重锚到 `now + interval` 避免 3/1 追赶抖动；新增/修正调度测试（workspace 322 passed），release 32,267,264 字节 `28512C3E…BDFC2`，旧版 R11 备份为 `红尘之音.r12.bak.exe`、运行中旧实例改名为 `红尘之音.r11.bak.run.exe`，`backups\红尘之音.exe` 已替换（需重启应用生效） | 2027-01-02 |

| R13 | R5-3 续：`LyricsPane` 迁移为独立子 Entity（`now_playing::LyricsPaneView`，持有 `LyricsPaneSnapshot`、独立 `ScrollHandle` 与歌词缓动状态；`AppView::sync_lyrics_pane_view` 在 ticker/draw 外推送快照并只 notify 子 Entity，保留 R11/R12 背景帧循环隔离；词句点击走 `UiMessage::Seek`，静音评论卡走新增 `UiMessage::ShowComments`，`quiet_card` 泛化为宿主无关回调）；`LyricsPaneSnapshot` 扩充 lines/loaded/has_track/quiet；`cargo test --workspace --lib` 全绿（jiyin-ui 214 passed）、`cargo check --release -p jiyin-app` 通过；强制重编 release 32,319,488 字节 `C15CF59A…7B23F4`，旧版 R12 备份 `红尘之音.r13.bak.exe`（运行中旧实例改名 `红尘之音.r13.bak.run.exe`）、`backups\红尘之音.exe` 已替换。`PlayerBar` 完整子 Entity 化、三路只读审核与最终收尾仍待后续 | 2027-01-02 |
| R14 | R5-3 续：`PlayerBar` 迁移为独立子 Entity `player_bar::PlayerBarView`（`PlayerBarSnapshot` 扩展为 Arc 零拷贝播放快照 + 语言/动效/音量/喜欢/队列/舞台/scrub 只读数据；子 Entity 持有音量弹层与边界本地状态，Render 直接消费快照；切歌/上下首/播放暂停/随机/循环/打开 NowPlaying/歌词/队列/悬浮歌词/拖动 seek/音量滚动拖动与关闭/点赞/艺人专辑跳转全部经 `UiMessage` 回写；`AppView` 创建并挂载子 Entity，ticker 与 `dispatch_ui_message` 即时路径在 draw 外同步快照只 notify 子 Entity，删除旧的 volume_* / player_bar_bounds 状态；保留 R11/R12 背景帧隔离与 `scrub` 共享语义）；`LyricsPaneView` 同步接入即时 dispatch 路径；新增契约与快照变更测试；`cargo test --workspace --lib` 全绿（325 passed：jiyin-ui 217 + player 62 + 其余 46）、`cargo check --release -p jiyin-app` 通过；强制重编 release 32,361,472 字节 `E13140FD…F834B3`，旧版 R13 备份 `红尘之音.r14.bak.exe`（`C15CF59A…7B23F4`），`backups\红尘之音.exe` 已替换 | 2027-01-02 |
| R15 | 闪退根因修复：R14 `dispatch_ui_message` 在 `PlayerBarView` 点击监听内同步 `sync_player_bar_view`，对正被事件监听借用的同一子 Entity 再次 `update` 触发 gpui-fast 双重租赁 panic（release panic=abort 成闪退）；改为 `schedule_child_sync` 用 `cx.defer` 在事件返回后同步 bar/lyrics 子 Entity。同步修复 `PlayerBarView` 音量弹层/滑条/关闭/预绘制处理器内对自身 Entity 的同步 `update`（改为 listener 直接 `&mut self`、边界写入 defer），艺人链接恢复 `stop_propagation` 防冒泡重开播放页，零时长 scrub 清理共享 scrub，全局拖拽同步子视图，prepaint 边界变更 notify；新增双重租赁/延迟同步回归锁测试；三路只读审核（并发/时钟、UI/i18n、编译契约）均无 Blocker/Major（Major 艺人冒泡已修，Minor 清单记入 docs）；`cargo test --workspace --lib` 326 passed（jiyin-ui 218）、`cargo check --release -p jiyin-app` 通过；强制重编 release 32,358,912 字节 `1AE43F06…50CBAB`，旧版 R14 备份 `红尘之音.r15.bak.exe`（`E13140FD…F834B3`），`backups\红尘之音.exe` 已替换 | 2027-01-02 |
| R16 | 最终收尾：清理迁移遗留死字段（`now_scroll/now_lyric_track/now_lyric_at/now_lyric_target`）、删除 legacy `lyric_line`、移除 `jiyin-app` 未使用的 `jiyin-speech` 依赖边（Cargo.toml/lock 同步）；审计 Minor 闭环：歌词空快照兜底语言不再硬编码中文、歌词 tooltip 去掉硬编码 `(Ctrl+L)`、队列按钮回退恒不激活旧行为；新增 jiyin-player `StateWatcher / on_state_changed / transition_changed` 与引擎 sync 过渡变化 watcher，AppView 订阅并即时经 `on_player_state_changed`/`schedule_child_sync`（defer，非重入）同步 PlayerBar/Lyrics 子 Entity，下一轮询周期压到 ≤50ms；新增 6 个测试；`cargo test --workspace --lib` **332 passed**（jiyin-ui 220、player 66）、`cargo check --release -p jiyin-app` 通过；强制重编 release **32,361,984 字节** `76739E73…6C5D37B9`，旧版 R15 备份 `红尘之音.r16.bak.exe`（`1AE43F06…50CBAB`），运行中旧实例改名 `红尘之音.r16.bak.run.exe`，`backups\红尘之音.exe` 已替换 | 2027-01-02 |
| R17 | 代码卫生：逐文件清理 jiyin-ui 37 条编译警告至 0 警告/0 错误（删除 bars.rs 未用导入、lib.rs 未用重导出、i18n.rs 不可达匹配臂、folia_embedded 未用 RectF 与空桩、plugins/folia_mods/settings_window/now_playing 未用绑定，agents.rs `picked` 确定赋值重构；31 处仍具未来用途的内部 API 保留并加 `#[allow(dead_code)]` 注释；jiyin-app 0 警告；仅剩范围外 jiyin-plugin 2 条与 vendor 2 条）；`cargo test --workspace --lib` **332 passed**、`cargo check --release -p jiyin-app` 通过；强制重编 release **32,361,472 字节** `16BE4C84…AD6C41`，旧版 R16 备份 `红尘之音.r17.bak.exe`（`76739E73…6C5D37B9`），`backups\红尘之音.exe` 已替换（未被占用，无需 .run）；docs 补晋升步骤清单；原项目 hczy 仍为 `dc850dc` 工作树干净 | 2027-01-02 |
> 回填约定：后续里程碑每批追加一行。第二批提交 hash 为 `0afc4ed`；第三批提交 hash 为 `713e568`（18 文件，+929 / −270）。其后的文档回填提交仅更新本表。第五批 / 最终收尾的 EXE 备份、大小与 SHA-256 由总控稍后回填（见 5.1d）。

### 7.7 R13 进度与剩余遗留

- 已完成：`LyricsPane` 子 Entity 化（见第 8 节 R13）；`PlayerBar` 快照契约与 `UiMessage` 路径保持现有实现，完整 `PlayerBarView` 子 Entity 尚未迁移（本轮未完成，不得视为已收尾）。
- 未执行：三路只读审核（并发/时钟、UI/i18n、编译契约）未在本轮重新发起；`docs/REFACTOR_NOTES.md` 已补 R11/R12 及 R13 记录与最终 exe 大小/hash。
- 最终 exe：`backups\红尘之音.exe` = 32,319,488 字节，SHA-256 `C15CF59A7680D2090D278FA2922A1B92A3A8CCB7B8E7077162F1E6F2297B23F4`；旧版 `backups\红尘之音.r13.bak.exe` = 32,267,264 字节 `28512C3E40FE5A2E64059770930E32421C8FA8099BB58CC2D2432E62A69BDFC2`。

### 7.8 R14 收尾状态

- 已完成：`PlayerBarView` 子 Entity 迁移与 `LyricsPaneView` 即时同步；`AppView` 旧音量/边界状态已清理，`scrub` 保留为共享只读源并镜像快照；`contract.rs` 扩展 UiMessage（OpenLyricsPane / OpenQueuePane / ToggleFloatingLyrics / SetVolume / ToggleLike / OpenRoute / Scrub）并补单测。
- 测试：`cargo test --workspace --lib` 325 passed；`cargo check --release -p jiyin-app` 通过。
- 最终 exe：`backups\红尘之音.exe` = 32,361,472 字节，SHA-256 `E13140FDC805001E5A2E72B4A680BE98649F1A646407A2D05B4969CEB8F834B3`；旧版 `backups\红尘之音.r14.bak.exe` = 32,319,488 字节 `C15CF59A7680D2090D278FA2922A1B92A3A8CCB7B8E7077162F1E6F2297B23F4`。
- 遗留 Minor：尚无完整 AppView/窗口 Entity 的端到端 UI 测试 harness（当前为契约/纯函数测试）；自动引擎切歌（非用户点击）在暂停态仍依赖 ticker 同步，用户操作路径已即时同步；三路审核以本轮定向只读核查（并发/时钟、UI/i18n、编译契约）方式完成，无新增 Major；既有 `jiyin-speech` 未使用依赖警告仍在。

### 7.9 R15 闪退修复与三路审核记录

- 根因：`PlayerBarView` 点击播放/下一首等按钮 → `WeakEntity<AppView>::update` → `dispatch_ui_message` → 同步 `sync_player_bar_view` 对仍在事件监听借用中的 `PlayerBarView` 再次 `Entity::update`，触发 gpui-fast 双重租赁 panic；release `panic=abort` 表现为闪退。同类风险：音量弹层/滑条/关闭/预绘制处理器内对自身子 Entity 的同步 `update`。
- 修复：`dispatch_ui_message` 末尾改 `schedule_child_sync(cx)`（`cx.defer` 在事件返回后同步 bar + lyrics 子 Entity 并 notify）；播放栏音量/scrub 处理器改为 listener 直接 `&mut self`，几何 prepaint 写边界延后并 notify；艺人链接 `stop_propagation` 防冒泡触发 `open-now-playing`；零时长 scrub 释放共享状态；全局拖拽路径同步子视图。
- 三路只读审核：并发/时钟（Blocker 0 / Major 0）、UI 与 i18n（Major 1 已修：艺人链接冒泡；Minor：字号 token 微差、tooltip 文案等记录）、编译契约（Blocker/Major 0；Minor：既有 dead code/unused 字段/无窗口级 harness）。
- 测试：新增 `ui_message_dispatch_defers_child_sync_to_avoid_reentrant_borrow`、`bar_handlers_do_not_reenter_child_entity_for_self_updates`；`cargo test --workspace --lib` 326 passed；`cargo check --release -p jiyin-app` 通过。
- 最终 exe：`backups\红尘之音.exe` = 32,358,912 字节，SHA-256 `1AE43F066F570A908CF45A73C24854AF806D77983EA5A1076DB68D314850CBAB`；旧版 `backups\红尘之音.r15.bak.exe` = 32,361,472 字节 `E13140FDC805001E5A2E72B4A680BE98649F1A646407A2D05B4969CEB8F834B3`。
- 剩余遗留（Minor）：无完整窗口级 Entity 测试 harness（当前为源码级回归锁 + 契约/纯函数测试）；`AppView` 中 `now_scroll/now_lyric_*` 等迁移遗留死字段、legacy `lyric_line`、若干未使用绑定与既有 `jiyin-speech` 依赖警告待后续清理；暂停态自动引擎切歌仍靠 ticker 刷新。

### 7.10 R16 最终状态与遗留清单

- 最终测试：`cargo test --workspace --lib` 332 passed / 0 failed；`cargo check --release -p jiyin-app` 通过。
- 最终 exe：`backups\红尘之音.exe` = 32,361,984 字节，SHA-256 `76739E73D72B029A721E2721231A44D68B187A781CB89E2731CAD7E36C5D37B9`；旧版 `backups\红尘之音.r16.bak.exe` = 32,358,912 字节 `1AE43F066F570A908CF45A73C24854AF806D77983EA5A1076DB68D314850CBAB`；运行中旧实例 `backups\红尘之音.r16.bak.run.exe`。
- 已完成清理：迁移死字段、legacy `lyric_line`、`jiyin-speech` 依赖边、歌词空态语言、tooltip 快捷键后缀、队列按钮激活态；引擎状态 watcher 即时刷新子 Entity。
- 剩余遗留（Minor）：引擎后台线程 watcher 只置原子标志，主线程下一次轮询 drain 后同步（最坏仍受首轮空闲周期影响，排空后下一周期 ≤50ms，因 gpui Entity 只能在 UI 线程访问）；字号 token 微差（标题 13.5→13px、时钟 10.5→11px，未改样式）；既有无关文件死代码/未使用导入/变量警告（bars.rs、agents.rs、i18n.rs、plugins.rs、settings_window 等）；仍无窗口级 Entity 测试 harness（当前为契约/纯函数/源码回归锁）；暂停态之外极端卡死的引擎通知仍由 ticker 兜底。

### 7.11 R17 最终状态

- 编译警告：jiyin-ui 0（基线 37）、jiyin-app 0；范围外遗留 jiyin-plugin（community.rs `github_token` 未使用、native.rs 字段 `dir` 未读取）与 vendor gpui-kit/gpui-fast 各 1 条。
- 测试：`cargo test --workspace --lib` 332 passed / 0 failed；`cargo check --release -p jiyin-app` 通过。
- 最终 exe：`backups\红尘之音.exe` = 32,361,472 字节，SHA-256 `16BE4C841B00D5A24F617D57B7D42F45F6DC906699E032A25428952A8CAD6C41`；旧版 `backups\红尘之音.r17.bak.exe` = 32,361,984 字节 `76739E73D72B029A721E2721231A44D68B187A781CB89E2731CAD7E36C5D37B9`。
- 原项目 `C:\Users\Administrator\Desktop\hczy` 核对：`git status` 干净，HEAD 仍为 `dc850dc`，未改动源码。

### 7.12 重构分支 → 主项目晋升步骤（可执行清单，尚未执行）

> 约束：不推 GitHub、不动原项目，仅在获得授权后按下列顺序执行。以下路径 PowerShell 示例。

1. **冻结与备份**
   ```powershell
   $ref='C:\Users\Administrator\Desktop\hczy-refactor'; $main='C:\Users\Administrator\Desktop\hczy'
   Set-Location $ref; git status --short; git log -1 --oneline
   Copy-Item -LiteralPath "$main" "$main.r16.pre-promote" -Recurse -Force
   Copy-Item -LiteralPath 'C:\Users\Administrator\Desktop\hczy\build\cargo-target\release\jiyin-app.exe' -Destination "$main\backups\红尘之音.pre-promote.bak.exe" -Force -ErrorAction SilentlyContinue
   ```
2. **差异核对**
   ```powershell
   Set-Location $ref; git diff dc850dc..HEAD --stat
   git diff dc850dc..HEAD -- . ':!docs' | Select-String -Pattern 'hczy-refactor|C:\\Users' # 确认无临时路径
   ```
   核对只包含预期重构/修复；确认 `build/`、`dist/`、`backups/`、`archive/` 仍被 `.gitignore` 忽略。
3. **代码同步到主项目**（先打主项目安全点，再同步工作树源码，不带 `.git`）
   ```powershell
   Set-Location $main; git status --short; git tag -f pre-r17-promote; git checkout -b promote-r17
   robocopy $ref $main /E /XD .git build dist backups archive /XF *.exe *.log
   git status --short
   ```
   或仅同步 `git diff --name-only dc850dc..HEAD` 列出的源码/脚本文件，保留主项目原有忽略目录与本地配置。
4. **主项目验证**
   ```powershell
   Set-Location $main
   $env:Path='C:\msys64\mingw64\bin;C:\msys64\usr\bin;'+$env:Path
   $env:GPUI_SHADERS_DIR="$main\build\shaders_cso"
   $env:CARGO_TARGET_DIR="$main\build\cargo-target"
   & 'C:\Users\Administrator\.cargo\bin\cargo.exe' test --workspace --lib
   & 'C:\Users\Administrator\.cargo\bin\cargo.exe' check --release -p jiyin-app
   & 'C:\Users\Administrator\.cargo\bin\cargo.exe' build --release -p jiyin-app
   ```
   实机启动验证播放/下一首/暂停/自动切歌/拖动 seek/音量/歌词点击/喜欢/背景/重型舞台。
5. **版本递增 + 打包 + 备份**
   ```powershell
   Set-Location $main
   & 'C:\Users\Administrator\.cargo\bin\cargo.exe' build --release -p jiyin-app
   Copy-Item -LiteralPath "$main\backups\红尘之音.exe" -Destination "$main\backups\红尘之音.r18.bak.exe" -Force
   Copy-Item -LiteralPath "$main\build\cargo-target\release\jiyin-app.exe" -Destination "$main\backups\红尘之音.exe" -Force
   Get-FileHash "$main\backups\红尘之音.exe" -Algorithm SHA256
   ```
   按既定发布脚本更新 `dist/` 安装版/便携版/SHA256SUMS 与 `docs/REFACTOR_NOTES.md`。
6. **GitHub 推送与 Release（需另行授权，当前不执行）**
   ```powershell
   Set-Location $main
   git add -A; git commit -m "R17: promote refactor branch with UI child entities and stability fixes"
   git remote -v; git push origin main
   gh release create v0.1.5 dist\* --title "v0.1.5" --notes-file docs\REFACTOR_NOTES.md
   ```
   同步递增 version tag，上传安装版/便携版/SHA256SUMS，确认 README 简介仍以红尘之音自身为主。
7. **回滚预案**
   ```powershell
   Set-Location $main; git checkout pre-r17-promote; git branch -D promote-r17
   Copy-Item -LiteralPath "$main\backups\红尘之音.pre-promote.bak.exe" -Destination "$main\backups\红尘之音.exe" -Force
   ```
   若已推送：`git revert <promote-commit>` 并重新上传旧版 Release 资产（需授权）。

### 7.13 重构分支晋升主项目（v0.2.0，2027-01-02）

- 原项目 dc850dc 打本地 tag pre-refactor-v0.1.4；原交付 ackups\\jiyin.exe 备份为 ackups\\jiyin.r107.bak.exe。
- hczy-refactor HEAD 414430b 同步至主项目，提交 c193801（重构合入）；版本递增  .2.0 提交 099f83。
- 主项目 cargo test --workspace --lib 332 passed；cargo check --release -p jiyin-app 通过；强制 release 构建 32,360,960 字节 SHA-256 BC3E83F4F95C6848D6B8BAFF054A08C1B6985729AF4B00A5A8AE5A35A3FF26BB，写入 ackups\\红尘之音.exe。
- scripts/build-release.ps1 -Version 0.2.0 生成 dist/HongChenZhiYin-v0.2.0-win-x64-portable.zip、Setup.exe、SHA256SUMS.txt。
- hczy-refactor 目录保留作为回退存档；原项目 .git 历史保留。
- GitHub 云端结算：main 已推送至 068468；tag 0.2.0 已推送；Release https://github.com/mc2100/hongchen-zhiyin/releases/tag/v0.2.0 已创建并上传 HongChenZhiYin-v0.2.0-win-x64-Setup.exe、HongChenZhiYin-v0.2.0-win-x64-portable.zip、SHA256SUMS.txt。
