Kordwin Compose Desktop (P8-R1)

启动：运行 Kordwin.exe（kordwin-sidecar.exe 必须位于同一目录）。
- 所有网络、WebView2 登录/播放桥、代理(Egress)、Cookie 均由 kordwin-sidecar.exe 处理。
- 数据目录：%LOCALAPPDATA%\Kordwin（兼容旧版登录态、曲库缓存、图片缓存与日志）。
- 界面：Compose Multiplatform 1.13.0 + org.jetbrains.compose.material3:material3:1.13.0
  + Material 3 Expressive 官方组件 + HCT 动态配色（material-color-utilities）。

字体与许可证：
- Material Symbols Outlined variable — Apache-2.0（licenses/MaterialSymbols-LICENSE.txt）
- Roboto Flex variable — SIL Open Font License 1.1（licenses/RobotoFlex-OFL.txt）
- material-color-utilities Java sources — Apache-2.0（licenses/MaterialColorUtilities-LICENSE.txt）
- 中文字体不随包分发，使用系统字体回退（Windows: Microsoft YaHei UI；Linux: Noto Sans CJK）。
- JNA — LGPL-2.1 / Apache-2.0（https://github.com/java-native-access/jna）
- kotlinx.serialization — Apache-2.0。
