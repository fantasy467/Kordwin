# Kordwin

Kordwin 是一个第三方、非官方的 YouTube Music 桌面音乐客户端（原生 Rust / GPUI，Windows 优先）。

> 当前版本：0.01。之后每次修改由 GitHub Actions 自动构建 Windows 安装包/便携包并发布 Release，版本号每次 +0.01。

## 功能

- **界面**：左侧导航、顶栏搜索、推荐歌单与榜单卡片、底部播放条；支持亮色与深色主题。
- **全屏播放页**：双栏封面与歌词布局、多源歌词获取、点击歌词跳转与滚动跟随、展开/收起动画。
- **组件**：按钮、分段选择、开关、搜索框、导航栏、加载指示、波浪进度条、音量条、菜单、对话框、提示条、输入框等采用 Material 3 Expressive 风格。
- **页面**：首页、探索、搜索、曲库、歌单/专辑详情、队列、歌词、设置。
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
