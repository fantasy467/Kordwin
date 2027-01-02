# Kordwin

Kordwin 是一个第三方、非官方的 YouTube Music 桌面音乐客户端（原生 Rust / GPUI，Windows 优先）：Material 3 Expressive 设计语言、CirrusMusic 组件与动效对齐、单进程音频、代理与零遥测。

> 当前版本：0.01。之后每次修改由 GitHub Actions 自动构建 Windows 安装包/便携包并发布 Release，版本号每次 +0.01。

## 功能

- **CirrusMusic 对齐的 M3E 界面**：左侧 NavigationRail、居中搜索顶栏、4 列推荐歌单大卡、3 列 Top3 榜单卡、底部胶囊 MiniPlayer。
- **全屏播放页与真实歌词**：双栏封面/歌词布局、氛围背景、LRCLIB/YouTube Music/NetEase 多源歌词、点击歌词跳转与滚动跟随、mini 封面 flight 与面板裁剪放大开合动画。
- **M3E 组件**：ConnectedButtonGroup、Button、Switch、SearchField、NavigationRail、LoadingIndicator、WavySeek、VolumeSlider、Menu、Dialog、Snackbar、ToolTip、CheckBox、RadioButton、TextField、CoverFlight、Reveal 等由 `atoms::m3e` canonical 层统一提供。
- **首页、探索、搜索、曲库、歌单/专辑详情、队列、设置**：搜索封面、歌曲/专辑/艺人/歌单分类、亮暗主题、减弱动效、界面字体跟随系统。
- **系统集成**：托盘、Windows SMTC 媒体控件、全局媒体键、代理与本地中继、诊断包导出（脱敏白名单）、自动更新（验签）。

## 下载

在 GitHub Releases 下载最新版本的 Windows 安装包、便携包与 `SHA256SUMS.txt`。

## 开发

```text
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release
```

- 仅支持从主分支构建；Windows 发布由 `.github/workflows/release.yml` 自动完成。
- 许可证：MIT；第三方组件声明见 `ATTRIBUTION.md` 与 `LICENSES/`。
