Kordwin Compose Desktop (P8-R2b)

安装（推荐）：
1. 运行 kordwin-cmp-r2b-setup.exe（jpackage Windows 安装器，默认安装到
   %LOCALAPPDATA%\Programs\Kordwin，支持覆盖升级；卸载不会删除用户数据）。
2. 安装/升级前请先退出旧版 egui Kordwin（含系统托盘）和旧 CMP 实例。
   旧 egui 使用 instance.lock，CMP sidecar 使用独立的 kordwin-cmp.lock，
   两者共享同一数据目录但建议迁移期间不要同时运行，避免争用缓存/登录态。
3. 便携包与安装器二选一：解压 kordwin-cmp-r2b-win.zip 后运行 Kordwin.exe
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

界面与功能：
- Compose Multiplatform 1.13.0 + org.jetbrains.compose.material3:material3:1.13.0
  + Material 3 Expressive 官方组件 + HCT 动态配色（material-color-utilities）。
- 正在播放页：底部播放栏点击封面/标题打开；大封面、曲名/艺人、官方
  LinearWavyProgressIndicator 拖动 seek、上一首/播放暂停/下一首、随机/循环
  ToggleButton、音量/静音；Esc 或左上按钮返回。
- 播放队列：官方 ModalBottomSheet，列出封面/标题/艺人/时长、当前项指示，
  点击曲目经 playback.jump 切歌，空队列官方空态。
- 歌词：正在播放页展开/收起，经 sidecar lyrics.get 拉取真实歌词；显示加载、
  成功（可滚动）、暂无歌词、暂不可用与重试态，切歌自动更新并丢弃过期结果。
- 设置：外观（亮色/暗色/跟随系统，官方 ButtonGroup，保存本机偏好）、账号登录、
  网络与代理、后端与连接详情、诊断包（默认导出、另存为目录、复制路径/打开
  所在文件夹）、关于与开源许可证查看。

字体与许可证：
- Material Symbols Outlined variable（经 fontTools 子集化为 62 个实际使用图标，
  保留 FILL/GRAD/opsz/wght 可变轴，PUA 码点映射，约 86KB）— Apache-2.0
  （licenses/MaterialSymbols-LICENSE.txt）；构建脚本 desktop/scripts/build_symbol_subset.py，
  清单 desktop/src/main/resources/fonts/icons-used.txt。
- Roboto Flex variable — SIL Open Font License 1.1（licenses/RobotoFlex-OFL.txt）
- material-color-utilities Java sources — Apache-2.0（licenses/MaterialColorUtilities-LICENSE.txt）
- 中文字体不随包分发，使用系统字体回退（Windows: Microsoft YaHei UI；Linux: Noto Sans CJK）。
- JNA — LGPL-2.1 / Apache-2.0（https://github.com/java-native-access/jna）
- kotlinx.serialization — Apache-2.0。
