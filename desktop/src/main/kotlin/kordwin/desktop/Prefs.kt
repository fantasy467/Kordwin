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
    private const val KEY_WINDOW_X = "window_x"
    private const val KEY_WINDOW_Y = "window_y"
    private const val KEY_WINDOW_W = "window_w"
    private const val KEY_WINDOW_H = "window_h"
    private const val KEY_WINDOW_MAXIMIZED = "window_maximized"

    private fun node(): Preferences = Preferences.userRoot().node(NODE)

    fun loadThemeMode(): ThemeMode = ThemeMode.parse(runCatching { node().get(KEY_THEME_MODE, ThemeMode.System.id) }.getOrNull())

    fun saveThemeMode(mode: ThemeMode) {
        runCatching {
            val n = node()
            n.put(KEY_THEME_MODE, mode.id)
            n.flush()
        }
    }

    fun loadWindowState(): SavedWindowState? = runCatching {
        val n = node()
        val x = n.get(KEY_WINDOW_X, "").toIntOrNull() ?: return@runCatching null
        val y = n.get(KEY_WINDOW_Y, "").toIntOrNull() ?: return@runCatching null
        val w = n.get(KEY_WINDOW_W, "").toIntOrNull() ?: return@runCatching null
        val h = n.get(KEY_WINDOW_H, "").toIntOrNull() ?: return@runCatching null
        if (w <= 0 || h <= 0) return@runCatching null
        SavedWindowState(
            geometry = WindowGeometry(x, y, w, h),
            maximized = n.get(KEY_WINDOW_MAXIMIZED, "false").toBoolean(),
        )
    }.getOrNull()

    fun saveWindowState(state: SavedWindowState) {
        runCatching {
            val n = node()
            n.putInt(KEY_WINDOW_X, state.geometry.x)
            n.putInt(KEY_WINDOW_Y, state.geometry.y)
            n.putInt(KEY_WINDOW_W, state.geometry.width)
            n.putInt(KEY_WINDOW_H, state.geometry.height)
            n.putBoolean(KEY_WINDOW_MAXIMIZED, state.maximized)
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
