# 红尘之音样式包发布目录

应用默认从本目录在线拉取美化插件索引：

- 索引：`https://gcore.jsdelivr.net/gh/mc2100/hongchen-zhiyin@main/style-packs/index.json`
- 插件包：`https://gcore.jsdelivr.net/gh/mc2100/hongchen-zhiyin@main/style-packs/<id>.jpack`

目录中的 `.jpack` 均为可离线导入的 zip 插件包：

- `bar-*.jpack`：进度条 / 音量条样式（应用内仅内嵌「极简圆角」「极简方条」）。
- `rhythm-*.jpack`：音乐律动样式（律动整体不在应用内内置）。
- `stage-folia.jpack`：Folia 重型舞台 WebView2 运行时组件，默认不安装，用户在
  「插件 → 舞台」中主动下载后才会解压挂载。

修改插件包后重新生成 `index.json` 并连同 `.jpack` 一起提交到 `main` 分支即可，
客户端无需发版即可在「插件 → 美化 / 舞台」看到更新。
