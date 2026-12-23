Kordwin Compose Desktop (P8-R4i)

安装（推荐）：
1. 运行 kordwin-cmp-r4i-setup.exe（jpackage Windows 安装器，默认安装到
   %LOCALAPPDATA%\Programs\Kordwin，支持覆盖升级；卸载不会删除用户数据）。
2. 安装/升级前请先退出旧版 egui Kordwin（含系统托盘）和旧 CMP 实例。
   旧 egui 使用 instance.lock，CMP sidecar 使用独立的 kordwin-cmp.lock，
   两者共享同一数据目录但建议迁移期间不要同时运行，避免争用缓存/登录态。
3. 便携包与安装器二选一：解压 kordwin-cmp-r4i-win.zip 后运行 Kordwin.exe
   （kordwin-sidecar.exe 必须与 Kordwin.exe 同目录）。

数据与隐私：
- 数据目录：%LOCALAPPDATA%\Kordwin（兼容旧版登录态、proxy.config、曲库缓存、
  图片缓存与日志）；安装/卸载/覆盖升级均不会删除该目录。
- UI 偏好文件：%LOCALAPPDATA%\Kordwin\cmp-ui-prefs.properties（UTF-8）。格式为
  `themeMode=light|dark|system`、`window=x,y,w,h`（物理像素）、`maximized=true|false`；
  主题切换与窗口移动/缩放/关闭均写入该文件（临时文件+原子替换，保存后读回校验；
  读写失败写 logs\cmp-ui.log，不再静默吞异常；首次启动会尝试从旧 java.util.prefs 迁移一次）。
  启动时读取并夹取到当前可见屏幕，日志记录 prefs loaded / window restored / theme applied。
- 播放桥：kordwin-sidecar.exe 入口必须把 `--bridge-window --bridge-url ... --bridge-relay ...`
  分发到 bridge_process 子进程模式；桥子进程不得进入 sidecar server、不得抢 kordwin-cmp.lock
  或向 stdout 写 JSON-RPC。
- 升级一致性：Windows 安装器自 R2a 起固定同一 upgradeUuid
  （1f7a5e6d-9c30-4b1d-8b6c-1d2f3a4b5c6d），后续版本覆盖安装沿用同一身份，
  不会出现两份安装；构建时由 verifyPackagingIdentity 打印/校验版本、APP_STAGE
  与 upgradeUuid。
- 所有网络、WebView2 登录/播放桥、代理(Egress)、Cookie 均由 kordwin-sidecar.exe 处理；
  所有出站强制经本地中继/Egress，零遥测。
- 日志：logs\cmp-ui.log、logs\kordwin.log、logs\bridge.log、logs\sidecar-stderr.log；
  cmp-ui.log 与 sidecar-stderr.log 单文件上限 2MB，超过后轮转为主文件+1 个 .1 备份
  （追加不无限增长、路径不变，轮转失败不崩溃）；日志不写 Cookie/密码/代理地址/完整 URL query，
  诊断导出包含当前日志与备份并继续脱敏。设置页可导出脱敏诊断 zip 并打开所在文件夹。
- 全局未捕获异常：写入脱敏后的 cmp-ui.log，并弹出中文错误对话框（复制日志路径/重试/退出），
  不静默闪退；sidecar 既有 panic hook 保留。
- 设置 → 网络与代理 先选连接方式（直连/系统/手动，三选一互斥），分流规则
  作为独立小节提供开关与列表增删；保存/测试连接保留，旧版保存的 proxy.config
  可回显，密码不回显且留空不修改。登录窗使用真实 WebView2 Google 登录与持久 profile。
- 设置主题/代理单选项使用官方 SingleChoiceSegmentedButtonRow + SegmentedButton（直接 onClick 回调）；
  点击后立即重算主题并写入偏好。
- 点歌队列：首页/探索混合卡片、详情、曲库、搜索统一按“所点曲目”过滤后的可播位置计算 start_index，
  不会因前面有无 videoId 的卡片而播错；日志 `play request` / `sidecar play_tracks` 仅记数量与 video_id。
- Google 风控页：播放桥发现 www.google.com/sorry... 时记录 `google_sorry_blocked`，不确认 load、
  取消 watchdog 重试并阻止 play/seek 等命令，UI 提示到「设置 → 账号与登录 → 登录」完成验证后重试。
- 设置信息架构：外观 → 账号与登录 → 网络与代理 → 诊断与连接 → 关于 Kordwin；
  连接详情中保留日志路径、复制路径、打开日志文件夹与重连，诊断包支持默认导出、
  选择目录导出、复制路径与打开所在文件夹。版本/阶段/构建号只在“关于”展示，
  sidecar 的 app.hello 与桌面构建共享根目录 APP_STAGE 与短提交号；`--version`
  输出同一版本号、阶段与构建号。CMP sidecar 入口必须分发 bridge child args，
  禁止在桥子进程里 boot sidecar/lock。

界面与功能：
- 键盘快捷键：Ctrl+K 聚焦顶栏搜索框并全选；Esc 关闭最上层覆盖层（快捷键帮助 > 设置子对话框 >
  队列 Sheet > 正在播放）或清空/退出搜索焦点；Space 播放/暂停、Ctrl+← 上一首、Ctrl+→ 下一首、
  Ctrl+M 静音（文本输入或弹窗打开时不拦截编辑/触发播放）；? 或顶栏帮助按钮打开官方“键盘快捷键”
  AlertDialog（Esc/点击外部关闭）。所有图标按钮/可点击卡片/底栏控制提供 Tooltip 与无障碍语义标签。
- 窗口状态：记住位置、尺寸、最大化状态并重启恢复；启动时按当前可见屏幕夹取越界窗口
  （拔掉副屏/改分辨率后不会跑出屏幕），最小窗口 960×640。
- 搜索与封面：搜索输入 300ms 防抖并丢弃过期响应（慢响应不覆盖新查询），空查询/无结果/
  加载/失败重试使用官方组件；封面在 IO 协程加载、同 URL 并发去重并做内存/磁盘缓存，
  失败显示官方形状+图标占位并有 10s 冷却防重试风暴，缺封面不塌陷、切换页面取消过期加载。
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
  网络与代理（三选一模式 + 独立分流规则）、诊断与连接（连接详情、日志路径/
  复制/打开文件夹/重连、诊断包默认导出、选择目录导出、复制路径/打开文件夹）、
  关于与开源许可证查看。

构建与渲染边界：
- 根目录 APP_STAGE 是唯一阶段源：crates/app/build.rs 注入 Rust KORDWIN_APP_STAGE，
  desktop/build.gradle.kts 生成 BuildInfo.kt（版本、STAGE、BUILD_ID、固定 UPGRADE_UUID）；
  CI 校验 sidecar 内嵌 stage、Kotlin 测试与安装器打包身份一致。
- 演示数据/离屏预览仅存在于独立 render sourceSet（desktop/src/render/kotlin），
  生产 jar/app-image 不包含 RenderData/RenderPreview/RenderRegistration 类与演示歌词；
  离屏渲染使用 `gradle -p desktop renderOffscreen --args="--render-dir <dir>"`，继续产出 36 张 PNG。
- 发布 app-image 裁剪 `runtime/bin/server/classes_nocoops.jsa`（64 位压缩指针默认使用
  `classes.jsa`，保留该文件）；CI 硬断言 `classes.jsa` 存在且 `classes_nocoops.jsa` 不存在。
  该裁剪用于满足 app-image ≤220MB 与冷启动目标，不改变 AOT ON 产物行为。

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
