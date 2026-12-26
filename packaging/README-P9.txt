Kordwin P9-R15 便携版 / 安装包说明
====================================

Kordwin 是一款第三方、非官方的 YouTube Music 桌面音乐播放器（单进程原生桌面应用，无 JVM、无 sidecar、无常驻 WebView2）。

一、功能
- 首页推荐、探索分类、搜索（歌曲/专辑/艺人/歌单）、曲库（登录后同步歌单与赞过音乐）、详情页、歌词同步（时间轴或按时长平滑推进，自动滚动当前行）
- 单进程原生音频播放：播放/暂停、上一首/下一首、进度跳转、队列查看/跳转/移除/清空、音量与静音
- 圆角悬浮底栏、图标侧栏、亮/暗主题、减弱动效、界面字体跟随系统（兼容 noMeiryoUI）
- 托盘图标与菜单（显示/隐藏、播放暂停、上一首、下一首、退出）、关闭到托盘（默认开启，可在设置关闭）、全局媒体键、Windows SMTC 媒体控件
- 全局快捷键：Ctrl+K 搜索并全选、Esc 关闭浮层/清空焦点、Space 播放暂停、Ctrl+←/→ 上一首/下一首、Ctrl+M 静音、? 帮助
- 代理：直连/跟随系统/手动（HTTP 或 SOCKS5，主机与端口独立填写，用户名/密码仅存系统凭据，不回显已保存密码），分流规则；保存后浏览与音频取流同进程热更新
- 诊断包导出（仅当前 GPUI 日志与备份白名单、个人路径/Cookie 脱敏、总大小上限5MB）、启动时自动检查更新开关（默认关闭）、手动检查更新（Ed25519 验签 + SHA-256 校验）
- 中文本地化界面，零遥测

二、便携版使用
1. 解压 kordwin-p9-portable-win.zip 到任意目录。
2. 直接运行 kordwin.exe。数据仍写入当前用户的 %LOCALAPPDATA%\Kordwin。
3. 校验文件完整性：在 PowerShell 中运行 Get-FileHash .\kordwin.exe -Algorithm SHA256，与 SHA256SUMS.txt 对比。

三、安装版使用
1. 运行 kordwin-setup-p9-r15.exe，按中文向导完成：欢迎 → 许可协议 → 选择目录（默认 %LOCALAPPDATA%\Programs\Kordwin，无需管理员权限）→ 安装选项（可选桌面快捷方式）→ 安装 → 完成（可选立即运行）。
2. 若检测到已安装旧版本，会提示覆盖升级仅替换程序文件并保留用户数据。
3. 静默安装/升级：kordwin-setup-p9-r15.exe /S /D=目标目录（/D= 需放在最后，目录路径不加引号）
4. 静默卸载：uninstall.exe /S

四、卸载与数据目录
- 用户数据目录：%LOCALAPPDATA%\Kordwin（数据库 kordwin.db、登录态、日志 logs、更新下载 updates、代理配置等）。
- 覆盖升级不会删除或覆盖用户数据；卸载默认保留用户数据（交互式卸载会询问，默认选择「否」保留；静默卸载始终保留）。
- 安装器不内置 WebView2 Runtime；应用内登录窗口需要系统已安装的 WebView2（Windows 11 默认自带，Windows 10 通常已随系统更新安装）。不捆绑 JVM、sidecar 或遥测。

五、隐私
- 零遥测：不采集、不上报使用数据、设备标识或崩溃信息。
- 登录使用每次独立的临时 WebView2 配置目录与本机 SOCKS5 relay，严格按软件代理模式（直连/跟随系统/手动）出网；页面加载失败时在窗口内显示原因（仅代理模式枚举，不显示地址与凭据）并可重试/F5；关闭窗口立即退出，主程序退出或隐藏到托盘会结束登录组件并清理临时配置；仅在真实登录页加载完成且获得新鲜完整 Cookie、并通过服务端校验后才显示已登录。登录 Cookie 仅保存在本机（DPAPI 保护）；代理密码仅保存在 Windows 凭据管理器（不可用时降级为当前用户 DPAPI 加密文件）；日志与诊断包均脱敏，不包含账号凭据、Cookie、密码、搜索词或个人目录路径。
- 不绕过 Google 验证或风控；遇到验证时请按提示手动完成。

六、许可证
- Kordwin：MIT License。
- 第三方组件：GPUI / GPUI Kit / GPUI Component（Apache-2.0）、rquickjs（MIT）、Symphonia（MPL-2.0/Apache-2.0/MIT）、AccessKit（MIT/Apache-2.0）、yt-dlp-ejs（Unlicense/MIT/ISC，见 yt_solver_NOTICE.txt 与 yt_solver_UNLICENSE.txt）。
- 完整声明见 LICENSE.txt、yt_solver_NOTICE.txt、yt_solver_UNLICENSE.txt。
