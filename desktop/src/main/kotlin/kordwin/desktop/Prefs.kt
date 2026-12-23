package kordwin.desktop

import java.nio.charset.StandardCharsets
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.StandardCopyOption
import java.nio.file.StandardOpenOption
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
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

data class UiPrefsData(
    val themeMode: ThemeMode = ThemeMode.System,
    val windowState: SavedWindowState? = null,
)

internal fun windowToken(state: SavedWindowState?): String =
    state?.let { "${it.geometry.x},${it.geometry.y},${it.geometry.width},${it.geometry.height}" } ?: "none"

internal fun encodeUiPrefs(data: UiPrefsData): String = buildString {
    appendLine("# Kordwin CMP UI preferences (UTF-8)")
    appendLine("themeMode=${data.themeMode.id}")
    val window = data.windowState
    if (window != null) {
        appendLine("window=${windowToken(window)}")
        appendLine("maximized=${window.maximized}")
    }
}

internal fun parseUiPrefs(text: String): UiPrefsData {
    var themeMode: ThemeMode? = null
    var geometry: WindowGeometry? = null
    var maximized = false
    for (rawLine in text.lineSequence()) {
        val line = rawLine.trim()
        if (line.isEmpty() || line.startsWith("#") || line.startsWith("!")) continue
        val eq = line.indexOf('=')
        if (eq <= 0) throw IllegalArgumentException("malformed prefs line")
        val key = line.substring(0, eq).trim()
        val value = line.substring(eq + 1).trim()
        when (key) {
            "themeMode" -> themeMode = when (value.lowercase(Locale.ROOT)) {
                "light" -> ThemeMode.Light
                "dark" -> ThemeMode.Dark
                "system" -> ThemeMode.System
                else -> throw IllegalArgumentException("invalid themeMode")
            }
            "window" -> {
                val parts = value.split(',').map { it.trim() }
                if (parts.size != 4) throw IllegalArgumentException("invalid window")
                val nums = parts.map { it.toIntOrNull() ?: throw IllegalArgumentException("invalid window") }
                if (nums[2] <= 0 || nums[3] <= 0) throw IllegalArgumentException("invalid window size")
                geometry = WindowGeometry(nums[0], nums[1], nums[2], nums[3])
            }
            "maximized" -> maximized = when (value.lowercase(Locale.ROOT)) {
                "true" -> true
                "false" -> false
                else -> throw IllegalArgumentException("invalid maximized")
            }
            else -> Unit // forward-compatible: ignore unknown keys
        }
    }
    val windowState = geometry?.let { SavedWindowState(it, maximized) }
    return UiPrefsData(themeMode ?: ThemeMode.System, windowState)
}

/**
 * File-backed UI preferences stored inside the app data dir. Writes are
 * atomic (temp + replace) and verified by re-reading; every success/failure is
 * reported through [log] (wired to logs/cmp-ui.log by [UiPrefs.init]).
 */
class UiPrefsStore(
    private val file: Path,
    private val log: (String) -> Unit = {},
) {
    companion object {
        const val FILE_NAME = "cmp-ui-prefs.properties"
    }

    fun filePath(): Path = file

    fun loadOrFallback(): UiPrefsData {
        if (!Files.isRegularFile(file)) return UiPrefsData()
        return try {
            parseUiPrefs(Files.readString(file, StandardCharsets.UTF_8))
        } catch (t: Throwable) {
            log(
                "prefs load failed path=${file.toAbsolutePath()} " +
                    "reason=${t::class.java.simpleName} fallback=default",
            )
            UiPrefsData()
        }
    }

    @Synchronized
    fun save(data: UiPrefsData, trigger: String): Boolean {
        var tmp: Path? = null
        return try {
            val parent = file.toAbsolutePath().parent
            if (parent != null) Files.createDirectories(parent)
            tmp = file.resolveSibling(file.fileName.toString() + ".tmp")
            Files.writeString(
                tmp,
                encodeUiPrefs(data),
                StandardCharsets.UTF_8,
                StandardOpenOption.CREATE,
                StandardOpenOption.TRUNCATE_EXISTING,
                StandardOpenOption.WRITE,
            )
            try {
                Files.move(
                    tmp,
                    file,
                    StandardCopyOption.ATOMIC_MOVE,
                    StandardCopyOption.REPLACE_EXISTING,
                )
            } catch (_: AtomicMoveNotSupportedException) {
                Files.move(tmp, file, StandardCopyOption.REPLACE_EXISTING)
            }
            val reread = parseUiPrefs(Files.readString(file, StandardCharsets.UTF_8))
            if (reread != data) {
                log(
                    "prefs verify failed path=${file.toAbsolutePath()} " +
                        "expected_theme=${data.themeMode.id} actual_theme=${reread.themeMode.id}",
                )
                return false
            }
            log(
                "prefs saved path=${file.toAbsolutePath()} themeMode=${data.themeMode.id} " +
                    "window=${windowToken(data.windowState)} max=${data.windowState?.maximized ?: false} " +
                    "trigger=$trigger",
            )
            true
        } catch (t: Throwable) {
            runCatching { tmp?.let { Files.deleteIfExists(it) } }
            log(
                "prefs save failed path=${file.toAbsolutePath()} " +
                    "reason=${t::class.java.simpleName} trigger=$trigger",
            )
            false
        }
    }
}

/** Read the old java.util.prefs node once for first-run migration. */
internal fun readLegacyPrefs(): UiPrefsData? {
    val n = Preferences.userRoot().node("kordwin-cmp")
    val themeRaw = n.get("theme_mode", "")
    val xRaw = n.get("window_x", "")
    val yRaw = n.get("window_y", "")
    val wRaw = n.get("window_w", "")
    val hRaw = n.get("window_h", "")
    val maxRaw = n.get("window_maximized", "")
    if (themeRaw.isBlank() && xRaw.isBlank() && yRaw.isBlank() && wRaw.isBlank() && hRaw.isBlank() && maxRaw.isBlank()) {
        return null
    }
    val window = runCatching {
        val x = xRaw.toIntOrNull() ?: return@runCatching null
        val y = yRaw.toIntOrNull() ?: return@runCatching null
        val w = wRaw.toIntOrNull() ?: return@runCatching null
        val h = hRaw.toIntOrNull() ?: return@runCatching null
        if (w <= 0 || h <= 0) return@runCatching null
        SavedWindowState(WindowGeometry(x, y, w, h), maxRaw.equals("true", ignoreCase = true))
    }.getOrNull()
    return UiPrefsData(ThemeMode.parse(themeRaw), window)
}

internal fun migrateLegacyPreferences(
    reader: () -> UiPrefsData?,
    store: UiPrefsStore,
    log: (String) -> Unit,
): UiPrefsData? {
    val legacy = runCatching(reader).getOrElse { e ->
        log("prefs migrate failed reason=${e::class.java.simpleName}")
        return null
    } ?: return null
    if (!store.save(legacy, "legacy-migrate")) {
        log("prefs migrate save failed; keeping defaults")
        return null
    }
    log(
        "prefs migrated source=java.util.prefs themeMode=${legacy.themeMode.id} " +
            "window=${windowToken(legacy.windowState)} max=${legacy.windowState?.maximized ?: false}",
    )
    return legacy
}

/** Process-wide preference facade used by Main/App; initialized once in Main. */
object UiPrefs {
    private val lock = Any()
    @Volatile private var store: UiPrefsStore? = null
    @Volatile private var current: UiPrefsData = UiPrefsData()
    @Volatile private var logger: ((String) -> Unit)? = null

    private fun timestamp(): String =
        runCatching { SimpleDateFormat("yyyy-MM-dd HH:mm:ss.SSS", Locale.US).format(Date()) }
            .getOrDefault("—")

    fun init(dataDir: Path) {
        synchronized(lock) {
            val logFile = dataDir.resolve("logs").resolve("cmp-ui.log")
            val sink: (String) -> Unit = { msg -> appendLogLine(logFile, "${timestamp()} [INFO] $msg") }
            val file = dataDir.resolve(UiPrefsStore.FILE_NAME)
            val existed = Files.exists(file)
            val s = UiPrefsStore(file, sink)
            store = s
            logger = sink
            current = if (existed) {
                s.loadOrFallback()
            } else {
                migrateLegacyPreferences(::readLegacyPrefs, s, sink) ?: UiPrefsData()
            }
            sink(
                "prefs loaded themeMode=${current.themeMode.id} window=${windowToken(current.windowState)} " +
                    "max=${current.windowState?.maximized ?: false} path=${file.toAbsolutePath()}",
            )
        }
    }

    fun logEvent(message: String) {
        val sink = logger
        if (sink != null) {
            sink(message)
        } else {
            System.err.println("UiPrefs not initialized: $message")
        }
    }

    fun loadThemeMode(): ThemeMode = current.themeMode

    fun saveThemeMode(mode: ThemeMode): Boolean = synchronized(lock) {
        current = current.copy(themeMode = mode)
        val s = store
        if (s == null) {
            System.err.println("UiPrefs not initialized; theme saved in memory only")
            false
        } else {
            s.save(current, "theme")
        }
    }

    fun loadWindowState(): SavedWindowState? = current.windowState

    fun saveWindowState(state: SavedWindowState): Boolean = synchronized(lock) {
        current = current.copy(windowState = state)
        val s = store
        if (s == null) {
            System.err.println("UiPrefs not initialized; window saved in memory only")
            false
        } else {
            s.save(current, "window")
        }
    }
}

fun resolveDark(themeMode: ThemeMode, forcedDark: Boolean?, systemDark: Boolean): Boolean =
    forcedDark ?: when (themeMode) {
        ThemeMode.Light -> false
        ThemeMode.Dark -> true
        ThemeMode.System -> systemDark
    }