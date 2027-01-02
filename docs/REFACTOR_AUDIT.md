# 重构分支方案与代码一致性审计报告（REFACTOR_AUDIT）

## 审计范围与方法 / 时刻

- **审计对象**：`docs/REFACTOR_PLAN.md` 中 R1-1、R1-2、R1-3、R1-4、R1-5、R1-6、R1-7、R2-6、R3-1、R3-2、R3-3 共 11 条，与 `crates/` 下实际源码逐条核对。
- **审计时刻**：2026-12-31（UTC+8），只读审计；未运行 cargo、未执行 git、未修改任何源码或其它文档。
- **方法**：Grep/Glob 定位符号与行号，局部 Read 核对逻辑；`rquickjs-core-0.15.0` 源码用于核对 API 是否存在。
- **重要前提**：审计时有多个开发 Agent 正在并行修改相关文件，审计过程中多次读到同一文件的不同版本（中间态/半成品）。下文每条均标注“审计时刻状态”，判定以本次最终读到的快照为准；半成品不判为 bug，但会在差异风险中注明悬空引用/未接线点。
- **判定口径**：已实现 / 部分实现 / 未实现 / 计划描述与代码不符。

---

## R1-1 重型舞台预热逻辑修复（B1）

| 项 | 内容 |
| --- | --- |
| 计划描述 | 位置 `app_view.rs:4023-4024、4063-4133、4120-4124`；`!visible` 分支补 prewarm 开关判断，`allowed = heavy && visible_window && (wants_stage && now_playing || heavy_stage_prewarm)`；新增 `prewarm_suppressed`，预热满 300s `stop()` 后置位，直到再次切入 Stage 或重开 Now Playing 才清除；顺手修 `folia_stage.rs:345` 挤一行格式。 |
| 实际代码 | `app_view.rs:3993-4145`（`sync_heavy_stage`）。`allowed`：4031 `heavy && visible_window && ((wants_stage && self.now_playing) || prewarm)`；`prewarm = heavy_stage_prewarm && !prewarm_suppressed`（4030）；300s 超时：4127-4131 `stop()` + `prewarm_suppressed = true`；suppressed 清除：4145（visible 分支）、804 附近（最小化路径）；字段定义 224、初始化 1517。设置项 `heavy_stage_prewarm` 存在于 settings.rs:972、默认 true（1345）。 |
| 判定 | **已实现（接近完成）** |
| 差异与风险 | ① 行号偏移：计划 4023-4024/4063-4133/4120-4124，实际函数起于 3993，相关分支在 4022-4024、4055-4068、4070-4142。② suppressed 清除条件比计划窄：仅在切入 Stage（visible 分支 4145）与最小化时清除；**“重新打开 Now Playing 也清除”这一路径未见清除逻辑**，存在预热被长期抑制的可能。③ `folia_stage.rs:345` 当前为单行单语句（原挤行问题不在该行）；但该文件仍有多处 `if … { return; }` 挤一行的残留（37、425、464、469、476、528、569、759、802、818、853、903、914、1081、1087、1508 等）。 |
| 对并行开发影响 | 低。预热自重启循环从当前逻辑看已被 suppressed 标志堵住；建议补一个“重开 Now Playing 清除 suppressed”的分支即可。 |

## R1-2 插件死循环可打断 + 不泄漏线程（B2）

| 项 | 内容 |
| --- | --- |
| 计划描述 | `runtime.rs:147-149、234-265`；`plugin.rs:298-306`；`ahead.rs:135-150`。`Runtime::new()` 后 `set_interrupt_handler` 读 `AtomicBool`；`Worker::call` 超时置位、`close()` 同样置位；引擎侧 `Ahead::take` 改 `wait_timeout`，超时返回 `None`；新增死循环/20 次超时/正常插件三类集成测试。 |
| 实际代码 | runtime.rs：中断标志 `Arc<AtomicBool>`（42、85）；`set_interrupt_handler` 196-198；`Worker::call` 超时 `self.interrupt()` 144-151；`Drop for WorkerInner` 置位 55-59；`pump` 每轮检查中断 294-296；`execute` 233-267。plugin.rs：`close()` 取走并 drop worker 231-237；超时错误后 `self.close()` 301-303；`call_export_with_timeout` 288。ahead.rs：`take_within` + `wait_timeout` 148-183，`TAKE_TIMEOUT = 45s`（15）。测试：`tests/interrupt.rs`（spin 超时返回、20 次超时不泄漏线程、正常插件不受影响）、`tests/runtime.rs` 均存在。 |
| 判定 | **已实现** |
| 差异与风险 | ① API 可行性已核实：`rquickjs-core-0.15.0/src/runtime/base.rs:124` 确有 `set_interrupt_handler(&self, Option<InterruptHandler>)`，计划假设成立。② 行号小幅偏移：runtime.rs 计划 147-149/234-265，实际 144-151/233-267；ahead.rs 计划 135-150，实际 148-183。③ 残留格式问题：runtime.rs:626 `let shared_fetch = shared.clone();    ctx.globals()` 双语句挤一行；plugin.rs:281 同类残留。 |
| 对并行开发影响 | 低。中断位不会跨正常调用误置（测试 B2-3 覆盖）；注意 `while(true)` 被 QuickJS 中断后 worker 线程退出依赖 Drop，重复调用前需 `ensure_worker` 重建。 |

## R1-3 进度条 seek 合并串行（B3）

| 项 | 内容 |
| --- | --- |
| 计划描述 | `engine.rs:1350-1401`。改为单条常驻 seek 线程 + `Mutex<(u64, Duration)>` 最新目标槽 + `Condvar`；新请求覆盖旧值，只执行最新 `(gen, pos)`；`SeekLanded` 按 gen 恢复播放；拖动期间只在第一次请求时 `pause()`。 |
| 实际代码 | `engine.rs:1350-1401` `fn seek`：仍在 1390-1399 **每次 seek spawn 一个 `jiyin-seek` 线程**，线程内 `sleep(gap)` → `out.try_seek(position)` → 发送 `SeekLanded { gen }`。`seek_gen`（388、1377、1404）只用于丢弃过期 `SeekLanded`，无常驻线程、无最新目标槽、无 Condvar 覆盖语义。 |
| 判定 | **未实现** |
| 差异与风险 | 连续拖动仍会产生线程堆积；每次 `pause()` 在旧逻辑下随请求重复触发（1383-1388），未实现“仅第一次 pause”。计划行号 1350-1401 与当前函数位置吻合，属于方案尚未动工而非行号错位。 |
| 对并行开发影响 | 高风险未闭环：拖动进度条时线程数与反复掐断输出的问题仍在，建议优先排期；改动会触及 engine 播放状态机，需与 R2-7 线程池/世代取消统筹。 |

## R1-4 自动更新安全加固

| 项 | 内容 |
| --- | --- |
| 计划描述 | `updates.rs:83-110、135-148`；`main.rs:106-108`。下载后强制校验 `SHA256SUMS.txt`，不通过不写 `pending.json`；自更新默认直连不走镜像；`pending.json` 原子写（唯一临时名 + rename）；启动执行前校验 `path` 位于 `updates/` 目录内。 |
| 实际代码 | updates.rs：Release 携带 sums URL（26-29、66-69）；`download` 254-288 先取 sums、`expected_sha256` 139-159 解析清单，缺 sums / 哈希不符 / 空文件均拒绝；`direct_get_bytes` 163-189、`direct_download_hashed` 194-249 经共享 `agent()` 直连；`stage_update` 306-330：pid+seq 临时名 `pending.json.{pid}.{seq}.tmp`、`sync_all`、rename；`take_pending_update` 336-364：canonicalize 目录与目标、`starts_with` 校验、`is_file`、只取一次。main.rs:106-108 调用 `take_pending_update(&data_dir.join("updates"))`，校验通过才 `open_path`。测试：哈希解析、错误哈希拒绝、越界路径拒绝、pending 只取一次等用例齐全（396-615）。 |
| 判定 | **已实现（一处小缺口）** |
| 差异与风险 | ① **缺口**：`check()` 48-76 经 `github_api_json`（lib.rs:495-529）→ `github_download_urls` 仍会枚举镜像候选；计划“自更新默认直连”在 release 元数据检查环节未完全直连（安装包与 sums 下载已是直连）。② 行号偏移：计划 83-110/135-148，实际 80-90/139-159/254-288。 |
| 对并行开发影响 | 低。路径越界与哈希失败两条拒绝路径均有测试兜底；若产品要求元数据也直连，需单独让 `check` 绕过镜像候选。 |

## R1-5 评审表内小 bug 四处

| 子项 | 计划描述 | 实际代码（审计时刻） | 判定 |
| --- | --- | --- | --- |
| day_of 时区 | `page_cache.rs:72-80` 改用本地偏移，不再硬编码 UTC+8 | `page_cache.rs:74-76` 仍为 `((secs as i64) + 8 * 3600).div_euclid(86400)`，注释仍写 UTC+8；未调用 `local_time` | **未实现** |
| get LRU | `page_cache.rs:199-210` 命中即刷新顺序，实现真 LRU | `get` 184-186 命中不触碰 `order`；`order` 仅在 `insert` 262-263 重排；`shrink_memory` 199-210 按现存 order 保留最近 3 个 | **未实现** |
| 开关不读盘 | `agents.rs:237-246` 开关状态存内存原子变量，不再每次调用读 `settings.json` | 新代码：`ENABLED: AtomicBool`（40）、`enabled()` 237-239、`tools/call` 用 `enabled()` 564；`read_initial_enabled` 仅启动时读盘一次 263-272；`settings.rs:2357` save 回写 `set_enabled`。审计过程中曾读到中间态：532 行残留 `config_enabled(...)` 旧调用名，随后快照已改为 `enabled()` | **已实现（注意并行中间态）** |
| save 临时名 | `settings.rs:2349-2363` 临时文件带 pid/序号 | `settings.rs:2354-2383`：`{file_name}.{pid}.{seq}.part` + rename；`SAVE_SEQ` 原子计数 2367。防抖/后台写未做（属 R2-1） | **已实现** |

- **差异与风险**：day_of 在非 UTC+8 时区会把每日缓存页提前/延后一天过期；page_cache 非真 LRU 时，被淘汰的可能是近期高频页。agents.rs 在并行收工后需统一编译确认无 `config_enabled` 悬空引用。
- **对并行开发影响**：中。前两项与 R2-1（写盘后台化、缓存回收）耦合，可合并批次处理。

## R1-6 常驻线程去 `lock().unwrap()`（B5 前半）

计划：`engine.rs / ahead.rs / download.rs / plugin.rs` 常驻线程路径的 `.lock().unwrap()` 全部改 `unwrap_or_else(|e| e.into_inner())`。

审计时刻 `.lock().unwrap()` 计数（Grep 精确匹配）：

| 文件 | `.lock().unwrap()` 数 | 位置与性质 | 生产路径处理 |
| --- | --- | --- | --- |
| engine.rs | 9 | 2568、2579、2589、2617、2651、2662、2665、2841、2867，**全部在 `#[cfg(test)]` 测试模块** | 生产 4 处已用 `into_inner` |
| ahead.rs | 2 | 235、287，**全部测试** | 生产 76、108、157 用 `into_inner`；131 `ok()`；189 `if let Ok` |
| download.rs | 2 | 590、593，**全部测试** | 生产 131、179、206、260、284 已用 `into_inner` |
| plugin.rs | 0 | — | 生产 12 处全部 `into_inner`（215、222、235、246、252、264、316、355、418、449、460、748） |

附带核对（计划未列入，但一并统计）：runtime.rs 无 `.lock().unwrap()`，18 处锁均为 `into_inner`（356、376、392、415、432、480、645、877、939、950、957、963、976、984、993、1007、1064、1159）。

- **判定**：**已实现**（生产常驻路径 unwrap 已清理；剩余 unwrap 仅存在于测试代码，panic=abort 下风险可控）。
- **差异与风险**：测试模块保留 unwrap 可接受；`panic = "abort"` 是否切 unwind 留待 R5-6，符合计划。

## R1-7 MCP 代理端口鉴权（B6）

| 项 | 内容 |
| --- | --- |
| 计划描述 | `agents.rs:197-229、248-330`。仅功能开启才 bind；`agents.port` 写成 `{"port":..,"token":"..."}`，同步更新读取端；`agent/hello` 必须带 token；`set_read_timeout`、连接数上限 16、单行 1MB 上限。 |
| 实际代码 | `start` 278-307：仅 `read_initial_enabled` 为真才 `bind_listener()`，否则删除 stale port 文件；`set_enabled` 244-259 动态启停 listener。`bind_listener` 320-347 生成 token、写 JSON port 文件；`encode_port_file` 443-444、`parse_port_file` 450-463（兼容旧纯数字、空 token 不可通过）。`agent/hello` 校验 token 528-537；未认证 `tools/call` 拒绝 549-557、591。`set_read_timeout`/`set_write_timeout` 477-478（300s 空闲）；`MAX_SESSIONS = 16`（30、410-415）；`MAX_LINE_BYTES = 1<<20`（27、499-507，超限断开）。桥接侧：`Upstream::connect(port, token, …)` 2780、hello 带 token 2794；`read_port` 2839-2842 返回 `(u16, token)`；run_bridge 2922-2923、2952-2953、2963-2964 同步新格式。 |
| 判定 | **已实现（审计时刻；过程中曾为半成品）** |
| 差异与风险 | ① 全仓 Grep 确认：`agents.port` 读取端仅 agents.rs 一处（其余命中为 REFACTOR_PLAN.md 描述），无遗漏读取方。② 空闲超时 300s 为代码定值，计划未指定数值。③ 审计期间文件处于并行编辑：先后读到过“无条件 bind / 无 token / read_port 纯数字”的旧快照，最终快照已全部接线；收工后需复编译确认。 |
| 对并行开发影响 | 中。token 机制改动涉及桥接子命令（`mcp`），bridge 与宿主两侧必须同版发布；旧纯数字 port 文件仅作向后兼容读取，不可通过鉴权。 |

## R2-6 `jiyin-net` 细节（C7）

| 项 | 内容 |
| --- | --- |
| 计划描述 | `lib.rs:84-86、209-228、339-345`。`is_github_url` 改 `Url::parse` 校验 host；小文件竞速加取消标志（首个成功后其余尽早退出）；`download_candidate_to_file` 直接 rename，失败再走删除重试，不丢已成功文件。 |
| 实际代码 | `is_github_url` 150-166：`Url::parse` + host 精确匹配（github.com/www/api/codeload/objects/raw/gist/release-assets）与 `.githubusercontent.com` 后缀匹配；伪装用例测试 562-598（`evil.example/github.com/x`、`github.com.evil.com`、`evil-githubusercontent.com`、ftp/file 等均拒绝）。竞速取消：`get_github_bytes` 316-328 `AtomicBool cancel`，首个成功后 `cancel.store(true)`；`get_bytes_inner` 267、274 两轮检查取消标志。`download_candidate_to_file` 401-479：流式写 `.part`，完整后 `rename` 覆盖；读取/写入/flush/空文件/rename 失败均只清 `.part`，不删除已存在的旧目标（461-477）。 |
| 判定 | **已实现** |
| 差异与风险 | 行号偏移明显：计划 84-86/209-228/339-345，实际 150-166/305-356/401-479（文件增长所致）。rename 失败后未做 `MoveFileExW(REPLACE_EXISTING)` 重试，但 Windows 上 `std::fs::rename` 本身原子替换已存在目标，满足计划不变量。 |
| 对并行开发影响 | 低。竞速取消只覆盖小文件元数据通道；大文件下载链路（download.rs）的世代取消属 R2-7。 |

## R3-1 新建 `tokens.rs`

| 项 | 内容 |
| --- | --- |
| 计划描述 | `crates/jiyin-ui/src/tokens.rs`（lib.rs 注册）；同步写 `docs/DESIGN_SYSTEM.md`。间距 4/8/12/16/24/32；圆角 4/8/12/16；字号 11/12/13/15/17/20/26 七档，语义名 caption/meta/body-sm/body/title/card/hero；先建常量，存量 `px(...)` 分批替换。 |
| 实际代码 | `tokens.rs` 存在，`lib.rs:11` 已 `pub mod tokens`。SPACE 4/8/12/16/24/32（27-40）、RADIUS 4/8/12/16（58-67）、字号七档 + `FontTier` 枚举/语义名/往返解析（85-161）；边界与单调性测试齐全（164-242）。 |
| 判定 | **部分实现**（底座已建，存量未迁移） |
| 差异与风险 | ① 存量 `px()`/零散字号的分批替换尚未开始（计划明确允许分批，属正常进度）。② `docs/DESIGN_SYSTEM.md` 在审计期间由并行 Agent 补建（审计中途 Glob 尚缺，收尾时已存在，40+ 行，含 token 档位/分批迁移顺序约定）。③ 全仓 Grep：`tokens::` 仅被 `components/` 内部引用，页面尚未消费。 |
| 对并行开发影响 | 低。后续替换需按计划批次走（设置页 → 播放栏 → 侧栏/首页 → Now Playing → 插件页），每批截图对比。 |

## R3-2 统一语义色 + 对比度达标

| 项 | 内容 |
| --- | --- |
| 计划描述 | `lib.rs:189-220`（Palette/LIGHT/DARK）、`paint_mygo_theme`、app_view/player_bar/now_playing 19 处硬编码色。定义 surface0/1/2、text-primary/secondary/tertiary、border、state-hover/pressed/selected、accent-fill、accent-text；删除错位映射与第二套真值；浅色次要文字透明度 0.62 → 0.70-0.72；浅色强调文字用更深红；深色主题单独验证选中态。 |
| 实际代码 | `SemanticColors` 结构 232-259 含计划全部语义槽位（含 focus_ring）；`LIGHT_SEMANTIC` 262-276、`DARK_SEMANTIC` 279-293；WCAG 亮度/对比度工具函数 318-348。浅色次要文字 alpha 184/255 ≈ 0.72；tertiary 82/255 ≈ 0.32 装饰档；浅色 accent_text `#BC2C24`（计划示例 `#D23A31`，同为更深红，未取该 exact 值）。 |
| 判定 | **部分实现** |
| 差异与风险 | ① **旧 Palette/LIGHT/DARK 仍保留**（192-224），第二套真值未删除；错位映射（muted/secondary/button）是否清理需逐字段复核。② 语义色目前仅被 lib.rs 自身引用（全 crate 13 处命中均在 lib.rs）；player_bar.rs 仍有 5 处、now_playing.rs 仍有 9 处 6 位 hex 硬编码，页面迁移未开始。③ 深色主题选中态弱 alpha 叠加问题未见专门验证用例。 |
| 对并行开发影响 | 中。旧 palette 与新语义色并存期间，页面改动易继续引用旧值；建议先完成消费方迁移再下线旧 Palette。 |

## R3-3 公共组件层 `ui::components`

| 项 | 内容 |
| --- | --- |
| 计划描述 | 新 `crates/jiyin-ui/src/components/`（row/card/collapse/icon_button/switch/field/tabs），从 settings_window 私有函数迁出；`icon_button` 强制要求 label，一处传入同时产出 aria_label 与 tooltip；其余页面逐页改用。 |
| 实际代码 | `components/` 已存在：mod.rs、row、card、collapse、icon_button、switch、field、tabs。`ControlState` 六态（Default/Hover/Pressed/Selected/Disabled/Focus）47-77。`IconButtonSpec` 强制 `label`，`aria_label()`/`tooltip()` 同源于 label（19-51）；状态优先级与度量测试齐全（108-185）。 |
| 判定 | **部分实现**（骨架规格 + 测试，未接页面） |
| 差异与风险 | ① 各组件为纯 Rust 数据规格/度量，**无 GPUI 绘制绑定**（mod.rs 注释明确“渲染后续页面迁移阶段再绑定”）。② 尚未从 settings_window 迁出私有函数，插件页/首页/Now Playing 也未改用组件。③ `components::` 仅在组件内部互相引用，页面零消费。 |
| 对并行开发影响 | 低。组件层定型后再迁页面，可避免重复返工；tooltip 覆盖现状（设置页/侧栏为 0）要等页面迁移阶段才能补齐。 |

---

## 计划自身与代码不一致之处（汇总）

1. **行号普遍偏移**：R1-1、R1-2、R1-4、R1-5、R2-6 引用的行号与当前代码均有 ±几十行偏移（文件在基线后持续增长）。后续派单/审计应以符号名（函数名/常量名）定位，不要按计划行号。
2. **缺失交付文档**：R0-2 要求的 `docs/REFACTOR_NOTES.md`（基线度量）在 `docs/` 下不存在；`docs/DESIGN_SYSTEM.md` 审计中途已由并行 Agent 补建（R3-1 文档项不再缺失）。
3. **R1-4 “自更新直连”口径不完全一致**：安装包与 sums 下载已直连，但 release 元数据 `check()` 仍走镜像候选通道。
4. **评审项编号映射**：计划以 B1/B2/B3/B5/B6、C7、UI P0-x 标注；代码注释以 `R1-x`/`R3-x` 标注，两套编号需在 REFACTOR_NOTES 里建对照表。
5. **R1-1 附带的格式项范围过窄**：计划只点名 folia_stage.rs:345，但同类挤一行语句在 folia_stage.rs、runtime.rs:626、plugin.rs:281 仍有残留。

## 主要偏差与建议（10 条）

1. **R1-3 未动工，风险最高**：仍是线程-per-seek，拖动进度条的线程堆积与反复掐断输出问题未解决，建议下一批优先排期，并与 R2-7 世代取消统筹。
2. **R1-5 三项未做**：`day_of` UTC+8 硬编码、page_cache 非真 LRU 仍在；建议并入 R2-1 写盘后台化/缓存回收批次处理。
3. **R1-4 元数据通道未直连**：若要求自更新全链路绕开镜像，`check()` 需改走直连路径；当前安装包与 sums 校验已安全。
4. **R3 层底座零消费**：tokens / 语义色 / 组件均已建但页面尚未引用，注意不要让 token 层沦为死代码；迁移顺序按计划分批并截图对比。
5. **交付文档未齐**：`DESIGN_SYSTEM.md` 已补建；`REFACTOR_NOTES.md`（基线度量、R1/R2 改动记录、B/C 编号对照表）仍需补建。
6. **agents.rs 并行中间态需复编译确认**：审计期间读到过 `config_enabled` 旧调用名残留、旧版无条件 bind 等快照；本轮并行 Agent 收工后必须统一 `cargo check`，排除悬空引用与新旧两套结构并存。
7. **挤一行格式残留**：folia_stage.rs 多处、runtime.rs:626、plugin.rs:281，可随 R1-6 收尾统一 `rustfmt`，不必单独立项。
8. **prewarm_suppressed 清除条件偏窄**：当前仅切入 Stage / 最小化时清除，缺“重开 Now Playing 清除”路径，建议补齐以免预热被长期抑制。
9. **计划行号已失效**：后续审计与派单一律用符号名；建议在 REFACTOR_PLAN 每步补函数名锚点。
10. **本报告判定基于审计时刻快照**：17 个并行 Agent 仍在修改文件，标“已实现”的条目需在各自批次收尾、`cargo check`/测试通过后再作为最终结论；半成品项（R1-5 开关、R1-7、R3 系列）尤其要复核最终状态。
