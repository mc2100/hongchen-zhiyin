# 美化样式包（`.jpack`）与在线样式社区

红尘之音的进度条 / 音量条样式、音乐律动样式与重型舞台运行时使用统一的 `.jpack` 安装包与 GitHub 索引分发。应用只内嵌「极简圆角」「极简方条」两种基础条样式；**其余条样式与全部音乐律动均不内嵌**，由用户在「插件 → 美化」中按需下载。

## 1. 包类型与目录

内置目录定义在 `crates/jiyin-ui/src/style_pack.rs` 的 `CATALOG`：

| `kind` | 说明 | 示例 id |
| --- | --- | --- |
| `bar` | 进度条 / 音量条样式 | `bar-jelly`、`bar-wave`、`bar-wavem2`、`bar-mosaic`、`bar-segments`、`bar-glow`、`bar-bubbles`、`bar-aurora` |
| `rhythm` | 音乐律动样式 | `rhythm-bars`、`rhythm-wave`、`rhythm-dots`、`rhythm-pulse` |
| `stage` | 重型舞台运行时（WebView2 组件，体积较大） | `stage-folia` |

## 2. `.jpack` 格式

`.jpack` 是一个 zip 压缩包：

### 2.1 普通样式包（`bar` / `rhythm`）

最小包仅需根目录 `manifest.json`：

```json
{
  "schema": 1,
  "id": "bar-jelly",
  "name": "Liquid Jelly",
  "name_en": "Liquid Jelly",
  "name_zh": "液体果冻",
  "kind": "bar",
  "version": "1.0.0",
  "author": "红尘之音",
  "description": "Flowing liquid bar with foam, glare and feathering.",
  "description_zh": "流动液体条：气泡、水面辉光、多色流光与羽化边缘。",
  "min_app": "0.1.0"
}
```

> **实现说明（v0.1.0）**：条样式与律动的渲染内核目前编译在应用内，`.jpack` 负责声明能力、版本与安装 / 启用状态；安装包中的 `id` 必须存在于 `CATALOG`。新增第三种自定义样式需要同时在 `crates/jiyin-ui` 实现渲染内核并登记到 `CATALOG`，当前版本不会执行 `.jpack` 内的任意可执行代码。

### 2.2 重型舞台组件包（`stage-folia`）

`stage-folia.jpack` 是完整 WebView2 组件归档，根目录 `manifest.json`：

```json
{
  "id": "stage-folia",
  "name": "Folia Heavy Stage Runtime",
  "name_zh": "Folia 重型舞台运行时",
  "version": "1.0.0",
  "author": "Folia (unmodified renderer) + Hongchen Zhiyin host bridge",
  "kind": "stage",
  "component": true,
  "runtime": "webview2",
  "entry": "folia/index.html",
  "loader": "WebView2Loader.dll",
  "description": "...",
  "description_zh": "..."
}
```

包内必须包含：

```text
manifest.json
WebView2Loader.dll
folia/index.html
folia/...（Folia 原版构建产物）
```

安装时应用将其解压到 `<插件存储位置>/style-packs/stage-folia/`。只有 `manifest.json`、`WebView2Loader.dll` 与 `folia/index.html` 同时存在时才算安装完成；旧的仅有 `stage-folia.jpack` 文件的占位状态不会被视为已安装。

## 3. 在线索引 `index.json`

项目仓库的 [`style-packs/`](../style-packs) 目录同时承担 CDN 源站角色：

```text
style-packs/
├── index.json
├── bar-jelly.jpack
├── ...
├── rhythm-pulse.jpack
├── stage-folia.jpack
└── README.md
```

`index.json` 结构：

```json
{
  "schema": 1,
  "name": "Hongchen Zhiyin Style Packs",
  "packs": [
    {
      "id": "bar-jelly",
      "name": "Liquid Jelly",
      "name_en": "Liquid Jelly",
      "name_zh": "液体果冻",
      "kind": "bar",
      "version": "1.0.0",
      "author": "红尘之音",
      "description": "...",
      "description_zh": "...",
      "url": "https://github.com/mc2100/hongchen-zhiyin/blob/main/style-packs/bar-jelly.jpack"
    }
  ]
}
```

默认下载源：

```text
https://gcore.jsdelivr.net/gh/mc2100/hongchen-zhiyin@main/style-packs
```

应用会依次尝试：

1. `<source>/index.json` 读取索引（元素可为字符串 id 或带 `id` 的对象；只接受内置 `CATALOG` 已知的 id）；
2. 以索引中每项的 `url` 作为下载地址；没有 `url` 时使用 `<source>/<id>.jpack`；
3. 下载地址支持 `{id}` 模板占位符、直接文件链接、索引同目录 `<id>.jpack`，以及 GitHub 链接自动转换为可用的原始 / 镜像下载地址。

> 若修改 GitHub 仓库名或分支，请同步更新 `crates/jiyin-ui/src/style_pack.rs` 的 `DEFAULT_SOURCE` 并重新发版；用户也可在「设置 → 播放与背景 → 样式包下载源」中填写自定义镜像地址。

## 4. 本地存储布局

用户可在「设置 → 常规 → 插件集中存储位置」选择任意文件夹；未设置时使用 `%APPDATA%\jiyin`。

```text
<存储根目录>/style-packs/
├── *.jpack                 # 已安装的普通样式包（按 id 命名）
├── disabled.txt            # 已停用的样式 id（每行一个）
├── stage-folia/            # 已解压的重型舞台组件
├── folia-mods/             # Folia 社区样式插件（独立于 .jpack）
├── folia-mods-catalog.json # 社区样式索引缓存
├── .local-auto-v1          # 随程序本地样式包已自动导入的标记
└── .stage-folia-webview2/  # WebView2 运行缓存（可删除，自动重建）
```

修改存储位置时应用会：

1. 关闭正在运行的重型舞台；
2. 将旧目录中的已安装内容复制到新目录（跳过 `.stage-folia-webview2` 缓存）；
3. 切换安装根目录并重新扫描；
4. 若新目录缺失随程序附带的本地样式包，则按首次启动规则补齐（不覆盖已有项）。

## 5. 开发与发布流程

1. 在 `crates/jiyin-ui/src/style_pack.rs` 的 `CATALOG` 中登记样式元数据（或在现有 id 下调整资源）。
2. 在 `style-packs/` 生成对应 `<id>.jpack` 与更新 `index.json`。
3. 提交到 `main` 分支并推送。客户端「插件 → 美化」按索引展示卡片；已安装项在「插件 → 已安装 → 美化」中统一启用 / 停用 / 卸载。
4. 大型组件（如 `stage-folia.jpack`）需要保证 jsDelivr 单文件大小限制内（当前 12 MB，低于 20 MB 上限）；若未来超出，改用 GitHub Releases 资产地址并同步索引 `url`。

## 6. 注意事项

- 不要把用户本地已下载的 `folia-mods/`、`disabled.txt`、`.stage-folia-webview2/` 或本地设置提交到仓库。
- 不要手动修改已安装目录里的 `.jpack` 文件名；id 必须与 `manifest.json` 及 `CATALOG` 一致。
- 卸载重型舞台只移除 `stage-folia/` 与对应的 `.jpack` 安装状态，不会删除用户的普通样式包与 Folia 社区样式；是否保留社区样式由用户单独管理。
- 样式包索引解析与下载失败时，美化页会显示空态和错误信息，不会把未安装项当作可用。
