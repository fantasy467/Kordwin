Kordwin Windows 便携版 / 安装包说明
====================================

Kordwin 是一款第三方、非官方的 YouTube Music 桌面音乐播放器（原生 Rust / GPUI 单进程桌面应用）。

一、功能
- CirrusMusic 对齐的 M3E 界面：左侧导航、居中搜索顶栏、推荐歌单与 Top3 榜单、底部胶囊 MiniPlayer
- 全屏播放页：双栏封面/歌词、氛围背景、LRCLIB/YouTube Music/NetEase 多源歌词、点击跳转与滚动跟随
- 封面 flight 与面板裁剪放大展开/收起动画（可中断）
- 首页推荐、探索分类、搜索、曲库、歌单/专辑详情、队列、歌词、设置
- 播放/暂停、上一首/下一首、进度跳转、队列、音量与静音
- 托盘图标与菜单、关闭到托盘、全局媒体键、Windows SMTC 媒体控件
- 代理：直连/跟随系统/手动（HTTP 或 SOCKS5）、分流规则；诊断包导出（脱敏白名单，≤5MB）
- 界面字体跟随系统、亮/暗主题、减弱动效、中文本地化界面、零遥测

二、便携版使用
1. 解压便携包到任意目录。
2. 直接运行 kordwin.exe。数据写入当前用户的 %LOCALAPPDATA%\Kordwin。
3. 在 PowerShell 中运行 Get-FileHash .\kordwin.exe -Algorithm SHA256，与 SHA256SUMS.txt 对比。

三、安装版使用
1. 运行 kordwin-setup-<版本>.exe，按中文向导完成：欢迎 → 许可协议 → 选择目录（默认 %LOCALAPPDATA%\Programs\Kordwin，无需管理员权限）→ 安装选项（可选桌面快捷方式）→ 安装 → 完成。
2. 若检测到已安装旧版本，会提示覆盖升级仅替换程序文件并保留用户数据。
3. 静默安装/升级：kordwin-setup-<版本>.exe /S /D=目标目录（/D= 需放在最后，目录路径不加引号）
4. 静默卸载：uninstall.exe /S

四、卸载与数据目录
- 用户数据目录：%LOCALAPPDATA%\Kordwin（数据库 kordwin.db、登录态、日志 logs、更新下载 updates、代理配置等）。
- 覆盖升级不会删除或覆盖用户数据；卸载默认保留用户数据。
- 应用内登录窗口需要系统已安装的 WebView2（Windows 11 默认自带）。
- 不捆绑 JVM、sidecar 或遥测。
