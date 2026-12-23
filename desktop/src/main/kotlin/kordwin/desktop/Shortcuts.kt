package kordwin.desktop

enum class ShortcutKey { K, ESCAPE, SPACE, LEFT, RIGHT, M, SLASH, OTHER }

enum class FocusKind { None, Search, OtherText }

enum class OverlayLayer(val priority: Int) {
    None(0),
    NowPlaying(1),
    QueueSheet(2),
    SettingsDialog(3),
    HelpDialog(4),
}

sealed interface ShortcutAction {
    data object FocusSearch : ShortcutAction
    data class CloseOverlay(val layer: OverlayLayer) : ShortcutAction
    data object ClearSearchAndBlur : ShortcutAction
    data object BlurText : ShortcutAction
    data object PlayPause : ShortcutAction
    data object Previous : ShortcutAction
    data object Next : ShortcutAction
    data object Mute : ShortcutAction
    data object ShowHelp : ShortcutAction
    data object None : ShortcutAction
}

enum class ShortcutId { FocusSearch, CloseOverlay, PlayPause, Previous, Next, Mute, Help }

data class ShortcutHelpRow(val id: ShortcutId, val keys: String, val description: String)

val shortcutHelpRows: List<ShortcutHelpRow> = listOf(
    ShortcutHelpRow(ShortcutId.FocusSearch, "Ctrl+K", "聚焦顶栏搜索框并全选"),
    ShortcutHelpRow(ShortcutId.CloseOverlay, "Esc", "关闭最上层弹窗或退出输入框焦点"),
    ShortcutHelpRow(ShortcutId.PlayPause, "Space", "播放 / 暂停"),
    ShortcutHelpRow(ShortcutId.Previous, "Ctrl+←", "上一首"),
    ShortcutHelpRow(ShortcutId.Next, "Ctrl+→", "下一首"),
    ShortcutHelpRow(ShortcutId.Mute, "Ctrl+M", "静音切换"),
    ShortcutHelpRow(ShortcutId.Help, "?", "打开快捷键帮助"),
)

fun activeOverlay(
    nowPlayingOpen: Boolean,
    queueSheetOpen: Boolean,
    settingsDialogOpen: Boolean,
    helpDialogOpen: Boolean,
): OverlayLayer = when {
    helpDialogOpen -> OverlayLayer.HelpDialog
    settingsDialogOpen -> OverlayLayer.SettingsDialog
    queueSheetOpen -> OverlayLayer.QueueSheet
    nowPlayingOpen -> OverlayLayer.NowPlaying
    else -> OverlayLayer.None
}

/**
 * Pure key routing table for the shell. Text inputs keep their editing keys:
 * Space / arrows / '?' never fire playback or help while a text field is focused;
 * Ctrl+K stays global. Esc closes the highest open dialog/overlay first, then
 * clears/blurs the active input.
 */
fun resolveShortcut(
    key: ShortcutKey,
    ctrl: Boolean,
    shift: Boolean,
    focus: FocusKind,
    overlay: OverlayLayer,
): ShortcutAction {
    if (ctrl && !shift && key == ShortcutKey.K) return ShortcutAction.FocusSearch
    if (key == ShortcutKey.ESCAPE) {
        return when {
            overlay != OverlayLayer.None -> ShortcutAction.CloseOverlay(overlay)
            focus == FocusKind.Search -> ShortcutAction.ClearSearchAndBlur
            focus == FocusKind.OtherText -> ShortcutAction.BlurText
            else -> ShortcutAction.None
        }
    }
    if (focus == FocusKind.Search || focus == FocusKind.OtherText) return ShortcutAction.None
    if (overlay == OverlayLayer.QueueSheet ||
        overlay == OverlayLayer.SettingsDialog ||
        overlay == OverlayLayer.HelpDialog
    ) return ShortcutAction.None
    if (key == ShortcutKey.SLASH && shift && !ctrl) return ShortcutAction.ShowHelp
    if (key == ShortcutKey.SPACE && !ctrl && !shift) return ShortcutAction.PlayPause
    if (ctrl && !shift && key == ShortcutKey.LEFT) return ShortcutAction.Previous
    if (ctrl && !shift && key == ShortcutKey.RIGHT) return ShortcutAction.Next
    if (ctrl && !shift && key == ShortcutKey.M) return ShortcutAction.Mute
    return ShortcutAction.None
}

fun shortcutIdFor(action: ShortcutAction): ShortcutId? = when (action) {
    ShortcutAction.FocusSearch -> ShortcutId.FocusSearch
    is ShortcutAction.CloseOverlay, ShortcutAction.ClearSearchAndBlur, ShortcutAction.BlurText -> ShortcutId.CloseOverlay
    ShortcutAction.PlayPause -> ShortcutId.PlayPause
    ShortcutAction.Previous -> ShortcutId.Previous
    ShortcutAction.Next -> ShortcutId.Next
    ShortcutAction.Mute -> ShortcutId.Mute
    ShortcutAction.ShowHelp -> ShortcutId.Help
    ShortcutAction.None -> null
}

fun shortcutKeysFor(action: ShortcutAction): String? =
    shortcutIdFor(action)?.let { id -> shortcutHelpRows.firstOrNull { it.id == id }?.keys }