Kordwin Compose Desktop (P8-R2a)

安装（推荐）：
1. 运行 kordwin-cmp-r2a-setup.exe（jpackage Windows 安装器，默认安装到
   %LOCALAPPDATA%\Programs\Kordwin，支持覆盖升级；卸载不会删除用户数据）。
2. 安装/升级前请先退出旧版 egui Kordwin（含系统托盘）和旧 CMP 实例。
   旧 egui 使用 instance.lock，CMP sidecar 使用独立的 kordwin-cmp.lock，
   两者共享同一数据目录但建议迁移期间不要同时运行，避免争用缓存/登录态。
3. 便携包与安装器二选一：解压 kordwin-cmp-r2a-win.zip 后运行 Kordwin.exe
   （kordwin-sidecar.exe 必须与 Kordwin.exe 同目录）。

数据与隐私：
- 数据目录：%LOCALAPPDATA%\Kordwin（兼容旧版登录态、proxy.config、曲库缓存、
  图片缓存与日志）；安装/卸载不会删除该目录。
- 所有网络、WebView2 登录/播放桥、代理(Egress)、Cookie 均由 kordwin-sidecar.exe 处理；
  所有出站强制经本地中继/Egress，零遥测。
- 日志：logs\cmp-ui.log、logs\kordwin.log、logs\bridge.log、logs\sidecar-stderr.log；
  日志不含 Cookie/密码/代理凭据。设置页可导出脱敏诊断 zip 并打开所在文件夹。
- 设置 → 网络与代理 可回显旧版保存的手动代理配置并修改保存；登录窗使用真实
  WebView2 Google 登录与持久 profile。

界面：
- Compose Multiplatform 1.13.0 + org.jetbrains.compose.material3:material3:1.13.0
  + Material 3 Expressive 官方组件 + HCT 动态配色（material-color-utilities）。

字体与许可证：
- Material Symbols Outlined variable — Apache-2.0（licenses/MaterialSymbols-LICENSE.txt）
- Roboto Flex variable — SIL Open Font License 1.1（licenses/RobotoFlex-OFL.txt）
- material-color-utilities Java sources — Apache-2.0（licenses/MaterialColorUtilities-LICENSE.txt）
- 中文字体不随包分发，使用系统字体回退（Windows: Microsoft YaHei UI；Linux: Noto Sans CJK）。
- JNA — LGPL-2.1 / Apache-2.0（https://github.com/java-native-access/jna）
- kotlinx.serialization — Apache-2.0。
