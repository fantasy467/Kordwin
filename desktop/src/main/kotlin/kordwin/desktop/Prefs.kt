package kordwin.desktop

import java.util.prefs.Preferences

enum class ThemeMode(val id: String, val label: String, val icon: String) {
    Light("light", "亮色", "light_mode"),
    Dark("dark", "暗色", "dark_mode"),
    System("system", "跟随系统", "brightness_auto"),
    ;

    companion object {
        fun parse(raw: String?): ThemeMode = when (raw?.trim()?.lowercase()) {
            "light" -> Light
            "dark" -> Dark
            "system" -> System
            else -> System
        }
    }
}

object UiPrefs {
    private const val NODE = "kordwin-cmp"
    private const val KEY_THEME_MODE = "theme_mode"

    private fun node(): Preferences = Preferences.userRoot().node(NODE)

    fun loadThemeMode(): ThemeMode = ThemeMode.parse(runCatching { node().get(KEY_THEME_MODE, ThemeMode.System.id) }.getOrNull())

    fun saveThemeMode(mode: ThemeMode) {
        runCatching {
            val n = node()
            n.put(KEY_THEME_MODE, mode.id)
            n.flush()
        }
    }
}

fun resolveDark(themeMode: ThemeMode, forcedDark: Boolean?, systemDark: Boolean): Boolean =
    forcedDark ?: when (themeMode) {
        ThemeMode.Light -> false
        ThemeMode.Dark -> true
        ThemeMode.System -> systemDark
    }
