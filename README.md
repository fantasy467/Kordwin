# Kordwin

Kordwin 是一个**第三方、非官方的 YouTube Music 桌面客户端**（原生 Rust / egui / wgpu 重写，Windows 优先）：Material 3 Expressive 设计语言、沉浸播放页，代理是一等公民，零遥测。

> 状态：早期测试版（v0.1.0 开发中），Windows 真机验证进行中，接口与行为仍可能变化。

## 功能

- **Material 3 Expressive 设计语言**：全应用纯 tonal 分层（仅靠 surface container 明度阶梯区分区域，无半透明磨砂叠加）、封面动态取色（从当前播放封面提取主色并生成 HCT 调色板，切歌时全部 56 个色彩角色经 Effect Spring 平滑过渡）、动态暗色（默认）/ 动态亮色 / tonal 高对比 + 减少动态叠加，可切换并持久化；对比度按 WCAG ≥4.5:1（高对比 ≥7:1）计算。
- **M3E 动效与组件**：自建帧驱动弹簧物理引擎（Spatial 自然回弹 / Effect 临界衰减，减少动态下瞬时到终态）；Wavy Progress 波浪进度条、多形态变形加载指示器、ButtonGroup、Split Button、Floating Toolbar、FAB Menu 与 Expressive Button / IconButton / Card 等组件覆盖全部页面，键盘可达并带 ≥2px 可见焦点环。
- **全页面覆盖**：自适应导航（Wide Navigation Rail / Short Navigation Bar）、首页、探索、搜索、曲库（匿名 / 已登录 / 会话过期）、歌单与专辑详情、正在播放页（大封面、Emphasized 曲名、音质 / 循环模式、音量 / 收藏 / 加入队列、失败 / 加载态）、歌词视图（纯文本滚动，当前行高亮）、队列抽屉与内嵌队列、设置（账号 / 播放 / 外观 / 网络与代理 / 关于）、首次引导欢迎页与快捷键帮助浮层。
- **排版与形状**：常规 + Emphasized 双字阶（Display / Headline / Title / Body / Label），运行时加载多字重无衬线并回退系统中文字体；胶囊、圆角矩形、Squircle、多边形徽章与非对称圆角组成的形状库。
- **系统集成**：托盘（含原生右键菜单）、Windows SMTC 媒体控件、媒体键（RegisterHotKey）、键盘全链路导航与快捷键帮助浮层。
- **代理是一等公民**：直连 / 跟随系统 / 手动三种模式，规则路由，本地中继（桥与登录窗页面流量零直连），内置网络诊断。
- **中英文界面**：中文默认，可在设置 · 外观即时切换（不重启、不丢状态）。
- **离线缓存与曲库**：封面 LRU 缓存、离线可查看的缓存首页与曲库。
- **自动更新（验签）**：Ed25519 签名清单 + SHA-256 校验；手动检查更新，自动检查默认关闭。
- **零遥测**：不包含任何统计/上报；诊断包与崩溃记录只在本机生成，需用户手动导出。

## 界面截图

以下截图来自 Xvfb + Mesa llvmpipe 的自动化冒烟渲染（非真实 Windows 桌面，仅用于功能与视觉回归）：

![首页 · 动态暗色](screenshots/home-dark.png)

![正在播放 · 播放入口与大号 Wavy 进度](screenshots/now-playing.png)

![外观设置 · 主题与动态取色](screenshots/appearance.png)

## 下载

从 GitHub Releases 下载最新 Pre-release：`kordwin-setup-<version>.exe`（安装版）、`kordwin-portable-win.zip`（便携版）、`kordwin-g3-win.zip`（G3 候选包）、`SHA256SUMS.txt`（校验和）；每个 Release 由 GitHub Actions 从对应 tag 自动构建。CI 构建产物也可在 Actions 的 workflow run 页面以 artifact（`kordwin-windows-x64`，保留 14 天）下载。

## 从源码构建

需要 Rust 1.99.1（见 `rust-toolchain.toml`）、`x86_64-pc-windows-gnu` target、mingw-w64、NSIS、p7zip（生成安装器 / G3 包时）以及 Linux 侧桌面依赖（GTK3 / libsoup3 / webkit2gtk-4.1 / libsqlite3 / OpenSSL，可用 `scripts/bootstrap-env.sh` 在 Ubuntu 上准备）。Linux 运行需要系统已安装中文字体（如 `fonts-noto-cjk` / `fonts-noto-core`），程序不打包字体文件。

```bash
cargo build --release
cargo run -p xtask -- portable-win   # out/kordwin-portable-win.zip
cargo run -p xtask -- setup-win      # out/kordwin-setup-0.1.0.exe（需 nsis）
cargo run -p xtask -- g3-win         # out/kordwin-g3-win.zip（需 setup + portable）
cargo build --target x86_64-pc-windows-gnu --release -p kordwin-app
```

Linux 上无显示器环境可用 Xvfb 跑测试：`xvfb-run -a cargo test --workspace`。

## 隐私与 Cookie

- 登录 Cookie 只保存在本机（Windows 使用当前用户 DPAPI 加密，位于 `%LOCALAPPDATA%\Kordwin\auth`），**永不上传**。
- 导出诊断包只收录白名单内的本地日志、性能报告与系统信息，**不含 Cookie、数据库、凭据、代理地址或更新私钥**。
- 更新检查只向配置的更新源 `GET` 清单，不携带任何用户标识或设备 ID。

## 免责声明

Kordwin 是独立的第三方开源项目，是**非官方**的 YouTube Music 客户端，与 YouTube、Google 及 Pear Desktop 官方没有任何关联，也未获其认可或背书。「YouTube Music」是 Google LLC 的商标，此处仅用于说明所兼容的服务。本项目仅供个人学习与自用，不提供内容下载或绕过付费/地区限制的能力；使用第三方服务时请遵守其服务条款。

## 致谢

inspired by pear-desktop (MIT)：本项目在行为与协议知识上参考了开源项目 pear-desktop，但代码为独立原生 Rust 重写。

## License

MIT（见 `LICENSE`）。
