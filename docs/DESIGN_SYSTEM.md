# 设计系统（Design Tokens · 语义色 · 组件约定）

> 适用分支：`C:\Users\Administrator\Desktop\hczy-refactor`
> 对应里程碑：R3-1（tokens）、R3-2（语义色 + 对比度）、R3-3（公共组件层）、R3-4（状态矩阵自查页），并承接 R4-1 / R4-4 / R4-5 中与 token 相关的约束。
> 上游方案：《REFACTOR_PLAN.md》第四节 R3、R4。
>
> **落地状态说明**：本文档描述的是设计系统的定版约定。部分符号在本批（R3-1/2/3）交付时可能仅以规格 / 单测形式存在，尚未接入 GPUI 渲染、也未替换存量调用方；**具体符号、数值与可见性以 `crates/jiyin-ui/src/tokens.rs`、`crates/jiyin-ui/src/lib.rs`、`crates/jiyin-ui/src/components/` 等源码为准**。文档与源码不一致时以源码为准，并回写本文档。

---

## 1. 目的与原则

### 1.1 单一真源

界面上所有可复用的「间距、圆角、字号、颜色、控件状态」都必须收敛到设计 token 与组件层，禁止在页面代码里散落硬编码数值与色值：

| 类别 | 真源位置 | 禁止做法 |
| --- | --- | --- |
| 间距 / 圆角 / 字号 | `crates/jiyin-ui/src/tokens.rs` | 页面内手写 `px(13.5)`、`gap(px(14.))` 等零散数值 |
| 语义色 | `crates/jiyin-ui/src/lib.rs`（`SemanticColors` / `LIGHT_SEMANTIC` / `DARK_SEMANTIC`） | 页面内直接写 `0xE8483F` 等 hex 常量 |
| 控件规格 | `crates/jiyin-ui/src/components/`（按钮 / 开关 / 输入框 / 行 / 卡片 / 折叠条 / 标签页） | 各页面自画高度、圆角、内边距、命中区 |

### 1.2 行为不变式

- 既有功能 1:1 保留；用户已确认的布局尺寸、交互逻辑、字形算法、Folia 原生 UI 嵌入方式等基线不动，只收敛评审指出的问题项。
- token 迁移只替换「取值来源」，不趁机改布局、改交互、改文案；每批迁移后必须截图对比。
- 旧的 `Palette` / `LIGHT` / `DARK` 仅作为过渡期遗留真值保留，**新代码一律引用 `SemanticColors`**，不得再向旧 Palette 新增字段。

### 1.3 分批迁移，不做全局替换

存量 `px(...)`、硬编码色值与私有组件函数按文件分批替换，**顺序固定**，避免一次性全局替换造成大面积视觉漂移：

| 批次 | 页面 / 文件 | 验收方式 |
| --- | --- | --- |
| ① 设置页 | `settings_window.rs`、`settings_page.rs` | 浅 / 深两主题截图对比，同语义字号 / 间距不再并存 |
| ② 播放栏 | `player_bar.rs` | 图标按钮 aria/tooltip 对齐、尺寸与 84px 栏高不变 |
| ③ 侧栏 / 首页 | `sidebar.rs`、`home.rs` | 截图对比，间距档位一致 |
| ④ Now Playing | `now_playing.rs`、`detail.rs` | 截图对比，选中态 / 调节面板清晰 |
| ⑤ 插件页 | `plugins.rs` | 截图对比，卡片与折叠条规格一致 |

> 本批（R3-1/2/3）**尚未执行**上述任何一批存量迁移；迁移属于后续批次工作（见第 6 节）。

### 1.4 小步可回退

- 每一批 token 替换对应独立 commit；某一批出现视觉漂移时可单独 revert 该 commit，不影响其它批次。
- 结构拆分类步骤只搬不改逻辑（pure move），`cargo check` + 测试通过后再进下一步。

---

## 2. 间距 / 圆角 / 字号 Token

> 源码：`crates/jiyin-ui/src/tokens.rs`。该模块只依赖 `std`，不引用 GPUI Kit 或其它 crate 内模块，供组件层与各页面统一引用。

### 2.1 间距（Space）

| 常量 | 档位 | 值 (px) | 取档函数 | 典型用途 |
| --- | --- | --- | --- | --- |
| `SPACE_1` | 1 | 4.0 | `space(1)` | 紧凑内边距、图标与文字间隙、命中区偏移（hit slop） |
| `SPACE_2` | 2 | 8.0 | `space(2)` | 控件内边距、同行元素间隙 |
| `SPACE_3` | 3 | 12.0 | `space(3)` | 设置行内间距、卡片内控件间隙 |
| `SPACE_4` | 4 | 16.0 | `space(4)` | 卡片内边距、页面常用间距 |
| `SPACE_5` | 5 | 24.0 | `space(5)` | 分组之间的纵向间距 |
| `SPACE_6` | 6 | 32.0 | `space(6)` | 大区块留白、页边距 |

- 数组：`SPACING: [f32; 6]`，下标 `0..5` 对应 1..6 档。
- 取档函数：`space(step: u8) -> f32`；`step == 0` 或越界（大于 6）返回 `0.0`，调用方无需额外判空。

### 2.2 圆角（Radius）

| 常量 | 等级 | 值 (px) | 取档函数 | 典型用途 |
| --- | --- | --- | --- | --- |
| `RADIUS_1` | 1 | 4.0 | `radius(1)` | 小徽章、标签、紧凑控件 |
| `RADIUS_2` | 2 | 8.0 | `radius(2)` | 图标按钮、输入框、开关 |
| `RADIUS_3` | 3 | 12.0 | `radius(3)` | 卡片、面板 |
| `RADIUS_4` | 4 | 16.0 | `radius(4)` | 大容器、弹层 |

- 数组：`RADII: [f32; 4]`，下标 `0..3` 对应 1..4 级。
- 取档函数：`radius(level: u8) -> f32`；`level == 0` 或越界（大于 4）返回 `0.0`。

### 2.3 字号（Font Tier）

| 语义名 | 枚举 `FontTier` | 常量 | 值 (px) | 典型用途 |
| --- | --- | --- | --- | --- |
| `caption` | `Caption` | `FONT_CAPTION` | 11.0 | 角注、脚注、极小号说明 |
| `meta` | `Meta` | `FONT_META` | 12.0 | 元信息、行内副文案、辅助说明 |
| `body-sm` | `BodySm` | `FONT_BODY_SM` | 13.0 | 小号正文、设置行主标签 |
| `body` | `Body` | `FONT_BODY` | 15.0 | 正文、列表主要文字 |
| `title` | `Title` | `FONT_TITLE` | 17.0 | 页面 / 区块标题 |
| `card` | `Card` | `FONT_CARD` | 20.0 | 卡片标题、强调数字 |
| `hero` | `Hero` | `FONT_HERO` | 26.0 | 主视觉、英雄字号 |

- 枚举能力：`FontTier::ALL`（按字号升序的全部 7 档）、`name() -> &'static str`、`px() -> f32`、`from_name(name: &str) -> Option<FontTier>`。
- 语义名往返：`caption / meta / body-sm / body / title / card / hero`；`from_name` 未识别返回 `None`，大小写敏感（`"BODY"` 不匹配）。

### 2.4 字号收敛目标

评审发现同一语义下存在 `11 / 11.5 / 12 / 12.5` 并存的问题（存量代码中可见设置行主标签 `13.5`、副文案 `12.0` 这类零散小数值）。迁移后必须做到：

- 同一种语义文字只引用上表对应档位，不得再出现 11.5 / 12.5 / 13.5 等半档数值；
- 7 档之间不允许新增「中间档」；确有新语义需求时，先评审是否归入现有档位，再决定是否扩档。

---

## 3. 语义色（Semantic Colors）

> 源码：`crates/jiyin-ui/src/lib.rs`（`SemanticColors` 结构、`LIGHT_SEMANTIC` / `DARK_SEMANTIC` 两套基线、颜色计算辅助函数）。下列数值已与 lib.rs 源码核对一致；若有出入以源码为准。色值按 `0xRRGGBBAA` 打包；带透明度的文字 token，其 RGB 为基色，alpha 单独标注。

### 3.1 浅色主题（Light）

| Token | 基色 hex | Alpha | 用途 |
| --- | --- | --- | --- |
| `surface0` | `#FFFFFF` | 1.00 | 主背景（窗口 / 页面底色） |
| `surface1` | `#F6F6F7` | 1.00 | 次级表面（侧栏、面板底） |
| `surface2` | `#F2F2F4` | 1.00 | 三级表面（卡片、内嵌容器底） |
| `text_primary` | `#1C1C1E` | 1.00 | 主要可读文字 |
| `text_secondary` | `#1C1C1E` | ≈ 0.72（184/255） | 次要可读文字、行内说明 |
| `text_tertiary` | `#1C1C1E` | 82/255 ≈ 0.32 | **仅装饰**：占位、禁用辅助线、不可读元素 |
| `border` | `#E6E6E9` | 1.00 | 分隔线、卡片 / 控件描边 |
| `state_hover` | `#ECECEF` | 1.00 | 悬停态填充 |
| `state_pressed` | `#E2E2E6` | 1.00 | 按压态填充 |
| `state_selected` | `#FDECE9` | 1.00 | 选中态浅底（配 `accent_text` 图标 / 文字） |
| `accent_fill` | `#E8483F` | 1.00 | 强调填充：主色块、进度条、图标染色、按钮底色 |
| `accent_text` | `#BC2C24` | 1.00 | 强调文字：浅色主题下压在浅底上的红色文案 |
| `focus_ring` | `#E8483F` | 1.00 | 键盘焦点环（R4-5 焦点路径 token 化） |

### 3.2 深色主题（Dark）

| Token | 基色 hex | Alpha | 用途 |
| --- | --- | --- | --- |
| `surface0` | `#111113` | 1.00 | 主背景 |
| `surface1` | `#17171A` | 1.00 | 次级表面 |
| `surface2` | `#1E1E22` | 1.00 | 三级表面 |
| `text_primary` | `#F3F3F5` | 1.00 | 主要可读文字 |
| `text_secondary` | `#F3F3F5` | ≈ 0.72（184/255） | 次要可读文字 |
| `text_tertiary` | `#F3F3F5` | 82/255 ≈ 0.32 | **仅装饰**，不可承载可读文字 |
| `border` | `#2A2A2F` | 1.00 | 分隔线、描边 |
| `state_hover` | `#24242A` | 1.00 | 悬停态填充 |
| `state_pressed` | `#2C2C33` | 1.00 | 按压态填充 |
| `state_selected` | `#3A2422` | 1.00 | 选中态浅底 |
| `accent_fill` | `#FF6B61` | 1.00 | 强调填充 |
| `accent_text` | `#FF6B61` | 1.00 | 强调文字（深色主题与填充同色） |
| `focus_ring` | `#FF6B61` | 1.00 | 键盘焦点环 |

### 3.3 填充色与文字色分离

- **浅色主题**：`accent_fill = #E8483F`（填充 / 图标 / 进度条）与 `accent_text = #BC2C24`（压在浅底上的红色文案）是两个 token，不得混用。
- 原因：`#E8483F` 叠白底对比度约 3.87:1，不满足小字可读门槛；更深的 `#BC2C24` 叠 `surface0 / surface1 / surface2` 为 5.96 / 5.52 / 5.33:1，才允许承载红色文字。旧方案 `#D23A31` 在 `surface1 / surface2` 仅 4.43 / 4.28:1，不达 AA 4.5，已弃用。
- 反过来说，`accent_fill` 色块上若需要文字，应使用白色 / 深色对比文字，而不是 `accent_text`。

### 3.4 WCAG 对比度硬约束

| 约束项 | 要求 |
| --- | --- |
| `text_primary` 叠 `surface0 / surface1 / surface2` | ≥ 4.5:1 |
| `text_secondary` 叠 `surface0 / surface1 / surface2` | ≥ 4.5:1 |
| `accent_text` 叠 `surface0 / surface1 / surface2` | ≥ 4.5:1 |
| `text_tertiary`（alpha = 82/255 ≈ 0.32） | **不得承载任何可读文字**，仅用于装饰 / 占位 / 禁用弱化；测试上限按 ≤ 82（现有单测以 ≤ 0.34 × 255 ≈ 86 近似断言） |
| 深色主题「正在播放行 / 选中态」 | 必须单独核对弱 alpha 叠加后仍清晰可见 |

基线抽样复核（按 `composite_over` 整数四舍五入合成到表面色，再以 `relative_luminance` / `contrast_ratio` 实算，与源码 `semantic_text_contrast_meets_wcag_aa_on_both_themes` 断言同一套算法）：

| 组合 | 对比度（surface0 / surface1 / surface2） | 是否达标 |
| --- | --- | --- |
| 浅色 `text_primary` 叠 `#FFFFFF` / `#F6F6F7` / `#F2F2F4` | 17.01 / 15.75 / 15.22 | ✓ |
| 浅色 `text_secondary` 叠 `#FFFFFF` / `#F6F6F7` / `#F2F2F4` | 6.68 / 6.47 / 6.35 | ✓ |
| 浅色 `accent_text` `#BC2C24` 叠 `#FFFFFF` / `#F6F6F7` / `#F2F2F4` | 5.96 / 5.52 / 5.33 | ✓ |
| 深色 `text_primary` 叠 `#111113` / `#17171A` / `#1E1E22` | 17.02 / 16.14 / 14.99 | ✓ |
| 深色 `text_secondary` 叠 `#111113` / `#17171A` / `#1E1E22` | 9.21 / 8.84 / 8.40 | ✓ |
| 深色 `accent_text` `#FF6B61` 叠 `#111113` / `#17171A` / `#1E1E22` | 6.76 / 6.41 / 5.96 | ✓ |

> 上表数值按 `pack_rgba / composite_over / contrast_ratio` 源码实算；CI / 单测以源码内对比度断言为准。任何调整基线色值的改动，必须同时跑对比度断言并补截图。

### 3.5 颜色计算辅助函数

| 函数 | 职责 |
| --- | --- |
| `pack_rgba(r, g, b, a) -> u32` | 分量打包为 `0xRRGGBBAA` |
| `unpack_rgba(packed) -> (u8, u8, u8, u8)` | 解包分量 |
| `rgb_opaque(r, g, b) -> u32` | 由 RGB 分量生成不透明打包色（alpha = 255） |
| `composite_over(fg, bg) -> (u8, u8, u8)` | 前景（带 alpha）按 source-over 合成到背景上，返回最终 RGB；逐通道 `out = (fg·a + bg·(255-a) + 127)/255` 四舍五入 |
| `relative_luminance(rgb: (u8, u8, u8)) -> f64` | WCAG 相对亮度（sRGB 线性化后加权） |
| `contrast_ratio(a, b) -> f64` | 两色对比度 `(L1+0.05)/(L2+0.05)`，取大者为分子 |

对比度 / 语义色单测按 `semantic` 标签名分组，验证命令：

```text
cargo test -p jiyin-ui semantic
```

### 3.6 旧 Palette 遗留映射

存量 `Palette`（`background / sidebar / card / text / muted / faint / accent / line`）只作过渡保留。新语义 token 与旧字段的对应关系如下，迁移时按此对照，**不保留旧的错位映射**（如 `muted = hover`、`secondary = hover`、`button = press` 这类错位已在 R3-2 计划中明确删除）：

| 旧字段 | 新语义 token | 说明 |
| --- | --- | --- |
| `background` | `surface0` | 主背景 |
| `sidebar` | `surface1` | 次级表面 |
| `card` | `surface2` | 三级表面 |
| `text` | `text_primary` | 主要文字 |
| `line` | `border` | 描边 / 分隔线 |
| `accent` | `accent_fill` | 强调填充 |
| `muted` | `text_secondary` | 次要文字（旧 `muted` 纯色值退役，改用基色 + alpha） |
| `faint` | `text_tertiary` | 仅装饰（旧 `faint` 纯色值退役，改用基色 + alpha） |

---

## 4. 组件约定

> 源码目录：`crates/jiyin-ui/src/components/`（`icon_button / switch / field / row / card / collapse / tabs`）。规格符号与默认值以源码为准；本批组件为纯规格 + 单测，尚未接入 GPUI 渲染。

### 4.1 通用约束

- 组件的**高度、圆角、边框、内边距、间隙、命中区**只允许取自第 2 节 token 与本节规格常量，不得在组件外另写像素值。
- 组件只描述外观与规格，不私自持有主题之外的业务状态；交互回调由调用方注入。
- 自绘控件保持绝对少数：能用标准控件合理表达时，合并复用现有控件，不新增自绘制件。

#### 交互与取值硬约束（用户硬要求，所有控件通用）

- **拖动跟手**：滑杆 / 进度条 / 音量条等可拖动控件，按下后全程跟手；指针拖出控件或自身范围**不结束**拖动，必须按住到松开才结束。拖动中是独立交互语义「Drag」，**不属于**第 5 节六态（`ControlState`）之一。
- **百分比上限**：透明度（alpha / 不透明度）参数**硬限制 100%**；其它百分比类参数（间距、偏移、字号相对值等）允许突破 100%。
- **颜色配置方式**：颜色只提供预设色 + 色号（hex）输入，**不提供取色器**。

### 4.2 图标按钮（icon_button）

| 项 | 规格 |
| --- | --- |
| 规格结构 | `IconButtonSpec { label, active, disabled }` |
| 度量 | `IconButtonMetrics::DEFAULT`：尺寸 `32`、图标 `16`、圆角 `RADIUS_2`、命中区外扩 `hit_slop = SPACE_1` |
| 可访问名 | **`label` 为必填项**：一处传入，同时产出 `aria_label` 与 `tooltip`，不允许只填其一 |
| 覆盖目标 | 纯图标可点控件的 aria / tooltip 覆盖率 **100%**（含设置页、侧栏、播放栏、Now Playing、插件页） |
| 激活态 | 主色图标 + 主色浅底（对应 `state_selected` 底 / `accent_text` 图标），不使用实心红块（R4-4） |

> 存量代码现状：部分按钮只设 `aria_label`、部分只设 `tooltip`，两侧不一致。迁移到组件层后，可访问名与悬浮提示必须由同一个 `label` 派生。

### 4.3 开关（switch）

| 项 | 规格 |
| --- | --- |
| 规格结构 | `SwitchSpec { label, on, disabled }` |
| 轨道宽 / 高 | `TRACK_W = 36`、`TRACK_H = 20` |
| 滑块 | `KNOB = 16` |

### 4.4 数值输入框（field）

| 项 | 规格 |
| --- | --- |
| 规格结构 | `FieldSpec { label, value, width }` |
| 默认宽度 | `DEFAULT_WIDTH = 96`（固定宽度，不随数值长短伸缩） |
| 交互 | 统一为可编辑数值：可直接键入，也可配合步进；宽度固定，避免控件开合导致描述列文字重排、卡片跳动 |

### 4.5 设置行（row）

| 项 | 规格 |
| --- | --- |
| 规格结构 | `RowSpec` |
| 行高 | `DEFAULT_HEIGHT = 56.0` |
| 控件栏宽 | `DEFAULT_LABEL_WIDTH = 304.0`（固定控件栏，按钮 / 开关 / 输入框 morph 时描述列宽度不变） |
| 行内间隙 | `gap = SPACE_3` |
| 既有基线 | 存量 `CONTROL_RAIL_WIDTH = 304.`、`min_h 56.` 与本规格一致；迁移时只换取值来源，不改行高与栏宽 |

### 4.6 卡片（card）

| 项 | 规格 |
| --- | --- |
| 规格结构 | `CardSpec` |
| 圆角 | `RADIUS_3` |
| 内边距 | `padding = SPACE_4` |
| 控件间隙 | `gap = SPACE_3` |

### 4.7 折叠条（collapse）

| 项 | 规格 |
| --- | --- |
| 规格结构 | `CollapseSpec` |
| 标题铺满 | `HEADER_FILL = true`：标题左对齐、按钮 / 指示区域铺满整条头部 |
| 头部高度 | `header_height = 40` |
| 指示箭头 | `chevron = 16` |

### 4.8 标签页（tabs）

| 项 | 规格 |
| --- | --- |
| 规格结构 | `TabsSpec` |
| 状态 | `labels / selected / select / selected_label / indicator_x` |
| 约束 | 选中态指示条位置由 `indicator_x` 定位；标签宽度与间距取自间距 token |

### 4.9 规格速查

| 组件 | 规格结构 | 关键默认值 | 取值来源 |
| --- | --- | --- | --- |
| 图标按钮 | `IconButtonSpec` | 32 / 16 / `RADIUS_2` / `SPACE_1` | token + 本组件度量 |
| 开关 | `SwitchSpec` | 36 × 20，滑块 16 | 本组件常量 |
| 输入框 | `FieldSpec` | 宽 96 | 本组件常量 |
| 设置行 | `RowSpec` | 高 56，控件栏 304，gap `SPACE_3` | token + 本组件常量 |
| 卡片 | `CardSpec` | 圆角 `RADIUS_3`，padding `SPACE_4`，gap `SPACE_3` | token |
| 折叠条 | `CollapseSpec` | 头部 40，箭头 16，`HEADER_FILL` | 本组件常量 |
| 标签页 | `TabsSpec` | 选中指示条 `indicator_x` | token |

---

## 5. 控件状态矩阵

### 5.1 六种控件状态

`ControlState` 枚举：`Default / Hover / Pressed / Selected / Disabled / Focus`，配套 `ALL`、`name()`、`is_interactive()`。

| 状态 | 视觉来源 token（浅色 / 深色同一套语义名） | 视觉表现 | 可交互 |
| --- | --- | --- | --- |
| `Default` | `surface1 / surface2` + `text_primary / text_secondary` | 常规外观 | 是 |
| `Hover` | `state_hover` 填充 | 指针悬停 | 是 |
| `Pressed` | `state_pressed` 填充 | 按压中 | 是 |
| `Selected` | `state_selected` 底 + `accent_text` 图标 / 文字 | 选中 / 激活 | 是 |
| `Disabled` | `text_tertiary` 弱化（82/255 ≈ 0.32 alpha），无填充 | 禁用外观，不响应指针 | 否 |
| `Focus` | `focus_ring` 焦点环（外框描边），填充不变 | 键盘 Tab 聚焦 | 是 |

> 「Drag」（按住拖动中）是独立交互语义，用于滑杆 / 进度条 / 音量条等可拖动控件（见 4.1），不计入上述六态；六态只描述控件的视觉呈现与可交互性。

### 5.2 状态优先级

同一控件同时命中多个状态时，按以下优先级取高者渲染（左 > 右）：

```text
Disabled > Pressed > Hover > Focus > Selected > Default
```

- `Disabled` 压过一切：禁用态下不再叠加 hover / pressed / focus 填充。
- `Pressed` 高于 `Hover`：按住期间显示按压态，松手回到悬停态。
- `Focus` 只画焦点环，不改变填充；与 `Selected` 并存时保留选中底 + 焦点环。

### 5.3 深浅双主题核对表

| 状态 | 浅色填充 token | 深色填充 token | 文字 / 图标 token | 备注 |
| --- | --- | --- | --- | --- |
| Default | `surface1` / `surface2` | `surface1` / `surface2` | `text_primary` / `text_secondary` | 基线外观 |
| Hover | `state_hover` `#ECECEF` | `state_hover` `#24242A` | 继承 Default | 指针进入 |
| Pressed | `state_pressed` `#E2E2E6` | `state_pressed` `#2C2C33` | 继承 Default | 按住期间 |
| Selected | `state_selected` `#FDECE9` | `state_selected` `#3A2422` | `accent_text` | 主色浅底 + 主色图标 / 文字 |
| Disabled | 不叠加填充 | 不叠加填充 | `text_tertiary`（82/255 ≈ 0.32） | 不可点、不可聚焦 |
| Focus | `focus_ring` `#E8483F` 环 | `focus_ring` `#FF6B61` 环 | 继承所在态 | 仅键盘路径触发，不影响填充 |

### 5.4 自查页约定（R3-4）

- `dev` 路由下提供「状态矩阵」自查页：每个组件在六态 × 深浅两主题逐一过一遍，作为**新控件签约页**；该页面仅开发路由可见，不占正式导航。
- 新组件签约流程：先在自查页补齐六态两主题外观 → 核对对比度与优先级 → 再接入正式页面。
- 自查页同时用于回归：R3 收尾截取浅 / 深两主题设置页、播放栏、首页、Now Playing 对比图；R6 全量验收时状态矩阵页六态 × 深浅主题必须全过。

---

## 6. 本次交付范围与后续迁移

### 6.1 本批（R3-1 / R3-2 / R3-3）包含

- 新建 `tokens.rs`：间距 / 圆角 / 字号常量、档位数组、取档函数、`FontTier` 枚举及配套单测（值单调、边界、名称往返）。
- 语义色规格：`SemanticColors` 字段集、深浅两套基线、颜色打包 / 合成 / 对比度辅助函数与 `semantic` 分组单测。
- 组件层骨架：`ControlState` 与各组件规格结构（`IconButtonSpec / SwitchSpec / FieldSpec / RowSpec / CardSpec / CollapseSpec / TabsSpec`）及其默认度量，纯规格 + 单测。

### 6.2 本批**不包含**（不得在文档 / 验收中宣称已完成）

- 不接入 GPUI 渲染：组件规格尚未绘制到真实界面。
- 不改动存量调用方：设置页、播放栏、侧栏 / 首页、Now Playing、插件页的既有 `px(...)` 与硬编码色值均未替换。
- 不删除旧 `Palette` / `LIGHT` / `DARK`：遗留过渡真值仍在，待迁移完成后再退役。
- 不做视觉回归截图：截图对比属于后续迁移批次。

### 6.3 后续批次替换与验收路径

| 阶段 | 工作 | 验收 |
| --- | --- | --- |
| 接入组件层 | 把规格接到 GPUI 渲染，补齐组件内部六态外观 | 自查页六态 × 深浅主题可见；`cargo test -p jiyin-ui` 全绿 |
| 批次① 设置页 | `settings_window.rs / settings_page.rs` 改用 `RowSpec / FieldSpec / CollapseSpec / CardSpec` 与语义色 | 截图对比；行高 56、控件栏 304、数值框宽 96 不变；无半档字号 |
| 批次② 播放栏 | `player_bar.rs` 图标按钮改用 `IconButtonSpec`，`label` 一处派生 aria + tooltip | 84px 栏高与三栏结构不动；可访问名 / tooltip 无缺失 |
| 批次③ 侧栏 / 首页 | `sidebar.rs / home.rs` 间距与卡片换 token | 截图对比；卡片圆角 / 内边距一致 |
| 批次④ Now Playing | `now_playing.rs / detail.rs` 选中态、调节面板换语义色 | 深色主题选中行 / 正在播放行清晰；对比度断言通过 |
| 批次⑤ 插件页 | `plugins.rs` 卡片、折叠条、标签页换组件 | 截图对比；长文字卡片与安装面板规格一致 |
| 退役旧 Palette | 全部调用方迁移完成后，删除 `muted / faint` 等错位映射与旧常量 | 全局检索无旧字段引用；深浅主题切换无硬编码色残留 |

### 6.4 与 R4 的衔接

- R4-1 设置顶层分组重组：只改分组归属与导航层级，既有行内控件规范（304px 控件栏、56px 行高、统一折叠条、固定宽度数值框）保持不变。
- R4-4 播放栏图标按钮：激活态统一为主色图标 + 主色浅底，全部配 tooltip（含快捷键）。
- R4-5 键盘焦点路径：Tab 焦点环使用 `focus_ring` token；列表 ↑↓ 选中、Enter 播放、弹层焦点陷阱与 Esc 关闭不在本设计系统范围内，交互行为沿用基线。

---

## 7. 参考源码文件

| 文件 | 内容 |
| --- | --- |
| `crates/jiyin-ui/src/tokens.rs` | 间距 / 圆角 / 字号常量、`SPACING` / `RADII` / `space()` / `radius()`、`FontTier` 及单测 |
| `crates/jiyin-ui/src/lib.rs` | 旧 `Palette` / `LIGHT` / `DARK`（遗留过渡）；`SemanticColors`、`LIGHT_SEMANTIC` / `DARK_SEMANTIC` 基线、颜色打包 / 合成 / 对比度辅助函数及 `semantic` 分组单测；窗口 / 页面基础常量 |
| `crates/jiyin-ui/src/components/` | 公共组件规格（`icon_button / switch / field / row / card / collapse / tabs`），目录按需落地 |
| `crates/jiyin-ui/src/settings_window.rs` | 存量设置行（`CONTROL_RAIL_WIDTH = 304.`、`min_h 56.`）、折叠条头部、图标按钮私有实现，批次①迁移对照 |
| `crates/jiyin-ui/src/player_bar.rs` | 存量播放栏图标按钮（aria / tooltip 现状），批次②迁移对照 |
| `crates/jiyin-ui/src/now_playing.rs` | 存量选中态、音量 / 静音按钮与舞台调节面板，批次④迁移对照 |
| `crates/jiyin-ui/src/plugins.rs` | 存量卡片、折叠条、标签与更多按钮，批次⑤迁移对照 |
| `docs/REFACTOR_PLAN.md` | R3-1 / R3-2 / R3-3 / R3-4 与 R4 里程碑、风险回退与验收清单 |
