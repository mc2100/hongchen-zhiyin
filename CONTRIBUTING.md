# 参与贡献

感谢愿意帮助红尘之音变得更好！在提交代码或插件资源前，请先阅读本说明、[docs/CODE_STANDARDS.md](docs/CODE_STANDARDS.md)（模块边界、规模约束、热路径禁令、性能内存规范与审查清单）、[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)、[docs/ATTRIBUTION.md](docs/ATTRIBUTION.md)。

## 报告问题

提交 Issue 时请尽量包含：

- 红尘之音版本（设置页 / Release 标签）与 Windows 版本；
- 复现步骤、期望行为与实际行为；
- 若涉及音源 / 美化 / 舞台插件：插件来源、id、版本与日志（请移除 Cookie / Token 等敏感信息）；
- 涉及 Folia 重型舞台时请注明使用的样式 id、是否中途切换、歌曲进度。

安全漏洞请不要公开提交 Issue，按 [SECURITY.md](SECURITY.md) 私下联系。

## 提交更改

1. Fork 仓库并从 `main` 创建分支。
2. 保持改动聚焦：一个 PR 只处理一个问题或一组紧密相关的功能。
3. Rust 代码请通过：
   ```powershell
   cargo check --release -p jiyin-app
   cargo test -p jiyin-core -p jiyin-plugin -p jiyin-player -p jiyin-ui
   ```
4. 不要提交 `target/`、`dist/`、`*.exe`、个人设置、`style-packs/folia-mods/`、WebView2 缓存或版本备份。
5. 修改插件 / 样式包 / Folia 兼容层时，同步更新对应文档（`docs/PLUGINS.md`、`docs/STYLE_PACKS.md`、`docs/FOLIA_STAGE.md`）。

## 代码与设计约定

- **规范基线**：模块边界与依赖方向、函数/文件规模、错误处理、热路径与性能内存约束、命名、测试与审查清单，统一按 [docs/CODE_STANDARDS.md](docs/CODE_STANDARDS.md) 执行；提交前对照其中第 10 节审查清单逐条自检。
- **兼容性从底层修复**：发现社区样式或插件不兼容时，优先修复共用桥接、资源服务与参数投影，不针对单个 id 写特判。
- **性能**：不可见时不渲染，图片按实际显示尺寸加载，避免在主线程做阻塞 I/O；缓存必须有界并有明确失效点。
- **UI**：复用既有控件与交互模式；子视图走只读快照 + `UiMessage` 回写；样式调整不能改变已确认的布局尺寸、锚定关系或导致滚动条 / 面板重叠。
- **错误处理**：生产路径禁止 `unwrap/expect/panic!`；下载、解压、安装失败必须回滚并清理临时资源。
- **许可**：新增代码默认以 AGPL-3.0-or-later 授权；引入第三方代码或素材必须兼容该许可证并保留原始版权声明。

## 发布样式包 / 社区插件

- 样式包：按 [docs/STYLE_PACKS.md](docs/STYLE_PACKS.md) 打包并更新 `style-packs/index.json`。
- 音源插件：按 [docs/PLUGINS.md](docs/PLUGINS.md) 编写 `plugin.json` 与导出函数，并在 GitHub 仓库添加 topic `mygo-music-plugin`。
- Folia 社区样式：由各自作者在 Folia 社区 / 仓库发布，红尘之音仅提供兼容加载与宿主参数。
