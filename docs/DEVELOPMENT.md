# 开发与发布指南

## 1. 环境要求

| 组件 | 要求 |
| --- | --- |
| 操作系统 | Windows 10 / 11 x64 |
| Rust | stable，1.89 或更新（MSVC toolchain） |
| C/C++ 工具链 | Visual Studio Build Tools + Windows SDK |
| WebView2 Runtime | 仅重型舞台运行时需要（Win11 通常内置） |
| NSIS | 可选，仅在制作安装包时需要 `makensis` |
| Node.js | 仅开发 / 构建 `jiyin-tsc` 或重打 Folia 组件时需要 |

仓库 `vendor/` 已包含构建所需的 GPUI / WebView2 绑定源码；`Cargo.lock` 锁定依赖版本，请勿随意升级无关依赖。

## 2. 构建与测试

工作区 `default-members` **不包含** `jiyin-app` / `jiyin-ui`，构建应用时必须显式指定 `-p jiyin-app`：

```powershell
# 快速类型检查
cargo check --release -p jiyin-app

# Release 构建（fat LTO，耗时数分钟）
$env:CARGO_TARGET_DIR = "C:\Users\Administrator\Desktop\hczy\build\cargo-target"
cargo build --release -p jiyin-app
# 产物：build\cargo-target\release\jiyin-app.exe

# 单元测试
cargo test -p jiyin-core -p jiyin-plugin -p jiyin-player -p jiyin-ui
```

编码规范、模块边界、规模约束、热路径与性能内存要求、审查清单见 [docs/CODE_STANDARDS.md](CODE_STANDARDS.md)；重构自检提示词见 [docs/MAINTENANCE.md](MAINTENANCE.md)。

> 本机统一约定：项目根目录固定为纯 ASCII 路径 `C:\Users\Administrator\Desktop\hczy`（彻底避开 MSVC `windres` 不支持中文路径的问题，无需目录联接）。构建、打包、备份、归档各自使用项目内独立且被 `.gitignore` 忽略的目录，不再散落到其他位置：
> - `build\cargo-target\`：Cargo 构建缓存与产物；
> - `dist\`：打包输出的安装版 / 便携版 / `SHA256SUMS.txt`；
> - `backups\`：当前交付 `jiyin.exe` 与全部 `jiyin.rNN.bak.exe` 历史备份；
> - `archive\`：历史旧版源码、旧项目与日志归档。
>
> 推荐用 MSYS2 bash 构建：`export PATH=/mingw64/bin:$PATH; export CARGO_TARGET_DIR=/c/Users/Administrator/Desktop/hczy/build/cargo-target; export GPUI_SHADERS_DIR=C:/Users/Administrator/Desktop/hczy/build/cargo-target/release/build/gpui-fast-d3d11/11a34cd5905e2f06/out; cd /c/Users/Administrator/Desktop/hczy && cargo build --release -p jiyin-app`。`scripts/build-release.ps1` 默认从 `build\cargo-target\release\jiyin-app.exe` 取产物，并输出到 `dist\`。

## 3. 目录与数据

| 路径 | 用途 |
| --- | --- |
| `C:\Users\Administrator\Desktop\hczy\` | 唯一项目根目录（源码、文档、脚本，纯 ASCII） |
| `<项目>\build\cargo-target\` | 本机 Cargo 构建环境与缓存（不进 Git、不上传） |
| `<项目>\dist\` | 打包输出的安装版 / 便携版 / `SHA256SUMS.txt` |
| `<项目>\backups\` | 项目外的交付 exe 与全部历史版本备份（不进 Git、不上传） |
| `<项目>\archive\` | 历史旧版源码、旧备份项目与日志归档（仅本机，不进 Git） |
| `%APPDATA%\jiyin\` | 默认应用数据：`settings.json`、`plugins/`、`style-packs/`、`updates/` 等 |
| `%APPDATA%\jiyin\plugins\` | 音源 / 脚本插件安装目录 |
| `%APPDATA%\jiyin\style-packs\` | 默认样式包 / 舞台组件 / Folia 社区样式目录（可在设置中修改集中存储根目录） |
| 源码 `style-packs/` | 对外发布的 `.jpack` 与 `index.json`（上传 GitHub） |
| `packaging/` | NSIS 安装脚本、便携启动脚本、说明文本 |
| `scripts/build-release.ps1` | 一键生成安装版与纯净便携版 |

本地开发测试时可用环境变量避免污染正式数据：

- `JIYIN_DATA_DIR`：覆盖应用数据目录（便携启动脚本即使用该变量）；
- `JIYIN_STYLE_PACKS`：额外的本地样式包目录；
- 调试 Folia 舞台：`JIYIN_STAGE_DEBUG=1`、`JIYIN_DEBUG_HEAVY_STAGE=1`。

> 内部目录名 `jiyin`、URL 协议 `mygo-music://`、MCP 配置名 `jiyin-music` 等为兼容旧版本而保留；发布包内可执行文件名为 `红尘之音.exe`；对外项目名为红尘之音 / Hongchen Zhiyin。

## 4. 发布打包流程

### 4.1 版本号

- 版本定义在 workspace `Cargo.toml` 的 `[workspace.package].version`（当前 `0.1.0`）。
- Git tag 使用 `v<version>`，例如 `v0.1.0`。
- 自动更新器读取 `mc2100/hongchen-zhiyin` 的 GitHub Releases，并优先选择文件名同时包含 `setup` 与 `amd64` / `x64` 的 `.exe` 资产。

### 4.2 构建产物

先构建 release 主程序，再运行发布脚本：

```powershell
cargo build --release -p jiyin-app
powershell -ExecutionPolicy Bypass -File scripts\build-release.ps1
```

脚本会：

1. 创建临时工作目录，复制 `target\release\jiyin-app.exe` 并命名为 `红尘之音.exe`；
2. 生成 **纯净便携版**：只包含 `红尘之音.exe`、`LICENSE`、`README-portable.txt`、`红尘之音-portable.cmd`，**不包含** `packs/`、样式包、舞台组件、社区样式、缓存或设置；
3. 生成 **NSIS 安装版**：把同一份主程序、许可证与说明打进 `...-win-x64-Setup.exe`；
4. 输出到 `dist/`（已加入 `.gitignore`，不提交到仓库）。

资产命名约定：

- `HongChenZhiYin-v<version>-win-x64-Setup.exe`
- `HongChenZhiYin-v<version>-win-x64-portable.zip`

### 4.3 上传 GitHub Release

1. 确认 `style-packs/index.json` 与 `.jpack` 已更新并推送到 `main`。
2. 提交代码并打 tag：`git tag v0.1.0 && git push origin v0.1.0`。
3. 在 GitHub 创建同名 Release，上传 `dist/` 下的安装包与便携版，写好更新说明。
4. 校验纯净版：在**全新空目录**解压便携版，用干净数据目录启动，确认：
   - 插件页没有预装的美化 / 舞台插件；
   - 「插件 → 美化」两个折叠区能正常从 GitHub / jsDelivr 加载并下载安装；
   - 「插件 → 舞台」重型舞台组件卡片能下载并解压启用。

### 4.4 版本备份（强制）

- 所有本地版本备份与旧构建必须放在**项目仓库目录之外**的备份目录，禁止提交到 Git。
- 仓库内只保留源码、文档、发布用 `style-packs/` 与随源码构建的 `vendor/`；`dist/`、`target/`、`*.exe`、备份与参考仓库均由 `.gitignore` 排除。
- 每次覆盖本地交付 exe 前先在外部备份目录留存上一版可执行文件。

## 5. 修改注意事项

- **Folia 兼容从底层修复**：样式桥接、资源服务、参数投影应做通用修补，禁止针对单个社区样式 id 打补丁。
- **性能优先**：不可见 / 最小化时停止渲染；避免每次滚动或每帧重新解析 / 下载资源；图片按实际显示尺寸加载。
- **UI 规范**：设置页沿用现有标准控件，参数只在对应选项展开；折叠标题左对齐铺满；所有滚动区域预留滚动条槽，滚动条不得压住按钮或文字；弹层保留触发器锚定位置与层叠关系。
- **插件下载**：下载与解压前校验 manifest / 路径安全，失败时回滚临时目录并给出可读错误。
- **不要提交**：用户本地 `folia-mods/`、`disabled.txt`、`.stage-folia-webview2/`、`settings.json`、`*.exe`、`dist/`、`target/`、参考项目源码副本。
- **代码规范**：新代码的模块边界、函数/文件规模、错误处理、热路径禁令、缓存与内存约束、命名与测试要求，按 [docs/CODE_STANDARDS.md](CODE_STANDARDS.md) 执行；提交前对照该文档第 10 节审查清单逐项检查。
