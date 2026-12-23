@file:OptIn(
    ExperimentalComposeUiApi::class,
    ExperimentalMaterial3ExpressiveApi::class,
)

package kordwin.desktop

import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Window
import androidx.compose.ui.window.WindowPlacement
import androidx.compose.ui.window.WindowPosition
import androidx.compose.ui.window.application
import androidx.compose.ui.window.rememberWindowState
import kotlinx.coroutines.delay
import java.awt.Dimension
import java.awt.GraphicsEnvironment
import java.io.File
import java.nio.file.Path
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.roundToInt
import org.jetbrains.skia.EncodedImageFormat

data class DesktopConfig(
    val smoke: Boolean = false,
    val renderDir: String? = null,
    val page: String = "main",
    val theme: String = "",
    val firstFrameOut: String? = null,
    val dataDir: String? = null,
    val sidecar: String? = null,
    val holdSeconds: Int = 0,
    val windowWidth: Int = 1280,
    val windowHeight: Int = 800,
    val windowsCapture: String? = null,
    val diagOut: String? = null,
)

fun parseConfig(args: Array<String>): DesktopConfig {
    var cfg = DesktopConfig()
    val valueKeys = setOf(
        "--render-dir", "--page", "--theme", "--first-frame-out", "--data-dir", "--sidecar",
        "--hold-seconds", "--window-width", "--window-height", "--window-capture", "--diag-out",
    )
    var i = 0
    while (i < args.size) {
        val arg = args[i]
        val eq = arg.indexOf('=')
        val key = if (eq >= 0) arg.substring(0, eq) else arg
        var value = if (eq >= 0) arg.substring(eq + 1) else ""
        if (eq < 0 && key in valueKeys && i + 1 < args.size && !args[i + 1].startsWith("--")) {
            value = args[i + 1]
            i += 1
        }
        cfg = when (key) {
            "--render-dir" -> cfg.copy(renderDir = value)
            "--page" -> cfg.copy(page = value.ifBlank { "main" })
            "--theme" -> cfg.copy(theme = value.trim())
            "--first-frame-out" -> cfg.copy(firstFrameOut = value)
            "--data-dir" -> cfg.copy(dataDir = value)
            "--sidecar" -> cfg.copy(sidecar = value)
            "--hold-seconds" -> cfg.copy(holdSeconds = value.toIntOrNull() ?: cfg.holdSeconds)
            "--window-width" -> cfg.copy(windowWidth = value.toIntOrNull() ?: cfg.windowWidth)
            "--window-height" -> cfg.copy(windowHeight = value.toIntOrNull() ?: cfg.windowHeight)
            "--window-capture" -> cfg.copy(windowsCapture = value)
            "--diag-out" -> cfg.copy(diagOut = value)
            "--smoke" -> cfg.copy(smoke = true)
            else -> cfg
        }
        i += 1
    }
    return cfg
}

private fun diag(cfg: DesktopConfig, line: String) {
    val path = cfg.diagOut ?: return
    runCatching {
        val f = File(path)
        f.parentFile?.mkdirs()
        f.appendText(line + "\n")
    }
}

@OptIn(ExperimentalComposeUiApi::class)
private fun installRenderPreview(): Boolean {
    if (RenderHooks.preview != null) return true
    val registration = System.getProperty("kordwin.render.registration") ?: return false
    return runCatching {
        val cls = Class.forName(registration)
        cls.getMethod("install").invoke(null)
        RenderHooks.preview != null
    }.getOrDefault(false)
}

@OptIn(ExperimentalComposeUiApi::class)
private fun renderOffscreen(outDir: File, cfg: DesktopConfig): Boolean {
    if (!installRenderPreview()) {
        System.err.println("RENDER_PREVIEW_UNAVAILABLE: production runtime has no render fixtures; use Gradle task renderOffscreen (render source set) or dev run.")
        return false
    }
    outDir.mkdirs()
    val allScales = listOf(1.0f, 1.25f, 1.5f, 2.0f)
    val multiScalePages = setOf("main", "theme")
    val pages = listOf(
        "main", "home", "library", "search", "detail", "explore",
        "nowplaying", "queue", "lyrics", "settings", "error", "theme",
    )
    val themes = listOf("light", "dark")
    for (page in pages) {
        val scales = if (page in multiScalePages) allScales else listOf(1.0f)
        for (theme in themes) {
            for (scale in scales) {
                val w = (1280 * scale).roundToInt()
                val h = (800 * scale).roundToInt()
                val image = androidx.compose.ui.renderComposeScene(
                    width = w,
                    height = h,
                    density = Density(scale),
                    content = {
                        KordwinRoot(
                            client = null,
                            forcedDark = theme == "dark",
                            renderPage = page,
                        )
                    },
                )
                val data = image.encodeToData(EncodedImageFormat.PNG) ?: error("PNG encode failed")
                val pct = (scale * 100).roundToInt()
                File(outDir, "kordwin-$page-$theme-${pct}pct.png").writeBytes(data.bytes)
            }
        }
    }
    return true
}

private fun captureWindow(win: java.awt.Window, out: File) {
    out.parentFile?.mkdirs()
    win.toFront()
    win.requestFocus()
    val bounds = win.bounds
    val image = java.awt.Robot().createScreenCapture(bounds)
    javax.imageio.ImageIO.write(image, "png", out)
    println("WINDOW_CAPTURE path=${out.absolutePath} bounds=${bounds.width}x${bounds.height}")
}

private fun geometryToken(g: WindowGeometry): String = "${g.x},${g.y},${g.width},${g.height}"

private fun displayScaleFactor(): Float = runCatching {
    val device = GraphicsEnvironment.getLocalGraphicsEnvironment().defaultScreenDevice
    device.defaultConfiguration.defaultTransform.scaleX.toFloat().coerceAtLeast(0.5f)
}.getOrDefault(1f)

private fun screenBounds(): List<ScreenBounds> = runCatching {
    GraphicsEnvironment.getLocalGraphicsEnvironment().screenDevices
        .map { it.defaultConfiguration.bounds }
        .map { ScreenBounds(it.x, it.y, it.width, it.height) }
}.getOrDefault(emptyList())

fun main(args: Array<String>) {
    if (args.any { it == "--version" }) {
        println(appVersionLine())
        return
    }
    val cfg = parseConfig(args)
    if (cfg.windowsCapture != null) System.setProperty("skiko.renderApi", "SOFTWARE")
    diag(cfg, "DIAG_MAIN args=${args.joinToString(" ")} page=${cfg.page} theme=${cfg.theme} smoke=${cfg.smoke}")
    if (cfg.renderDir != null) {
        if (!renderOffscreen(File(cfg.renderDir), cfg)) kotlin.system.exitProcess(2)
        println("RENDER_DONE dir=${cfg.renderDir}")
        return
    }
    val dataDir = cfg.dataDir?.let { Path.of(it) } ?: defaultDataDir()
    // File-backed theme/window preferences live inside the app data dir; load
    // (or migrate old java.util.prefs) before any UI/window state is read.
    UiPrefs.init(dataDir)
    val sidecarOverride = cfg.sidecar?.let { Path.of(it) }
    val exe = locateSidecar(sidecarOverride)
    diag(cfg, "DIAG_SIDECAR path=${exe?.toAbsolutePath() ?: "missing"} data_dir=${dataDir.toAbsolutePath()}")
    UiCrashHandler.install(dataDir.resolve("logs").resolve("cmp-ui.log"))
    var clientRef: SidecarClient? = null
    application {
        val savedWindow = remember { UiPrefs.loadWindowState() }
        val screens = remember { screenBounds() }
        val scale = remember { displayScaleFactor() }
        val initialWindow = remember {
            val clamped = clampWindowGeometry(savedWindow?.geometry, screens)
            if (savedWindow == null && (cfg.windowWidth != DEFAULT_WINDOW_WIDTH || cfg.windowHeight != DEFAULT_WINDOW_HEIGHT)) {
                WindowGeometry(
                    clamped.x,
                    clamped.y,
                    cfg.windowWidth.coerceAtLeast(MIN_WINDOW_WIDTH),
                    cfg.windowHeight.coerceAtLeast(MIN_WINDOW_HEIGHT),
                )
            } else clamped
        }
        val initialMaximized = savedWindow?.maximized == true
        val windowState = rememberWindowState(
            position = WindowPosition((initialWindow.x / scale).dp, (initialWindow.y / scale).dp),
            width = (initialWindow.width / scale).dp,
            height = (initialWindow.height / scale).dp,
        )
        var windowRef by remember { mutableStateOf<java.awt.Window?>(null) }
        var lastNormalGeometry by remember { mutableStateOf(initialWindow) }
        fun persistWindowState(reason: String) {
            val maximized = windowState.placement == WindowPlacement.Maximized ||
                windowState.placement == WindowPlacement.Fullscreen
            val win = windowRef
            val geometry = if (!maximized && !windowState.isMinimized && win != null) {
                val b = win.bounds
                if (b.width >= MIN_WINDOW_WIDTH && b.height >= MIN_WINDOW_HEIGHT) {
                    WindowGeometry(b.x, b.y, b.width, b.height).also { lastNormalGeometry = it }
                } else lastNormalGeometry
            } else lastNormalGeometry
            val state = SavedWindowState(geometry, maximized)
            UiPrefs.logEvent("window save trigger=$reason geometry=${geometryToken(geometry)} max=$maximized")
            UiPrefs.saveWindowState(state)
        }
        val client = remember {
            if (exe == null) null else SidecarClient(dataDir, sidecarOverride)
        }
        clientRef = client
        DisposableEffect(Unit) {
            onDispose { client?.close() }
        }
        Window(
            onCloseRequest = {
                persistWindowState("close")
                client?.close()
                exitApplication()
            },
            title = "Kordwin",
            state = windowState,
        ) {
            val win = window
            windowRef = win
            LaunchedEffect(Unit) {
                val savedToken = savedWindow?.geometry?.let { geometryToken(it) } ?: "none"
                val clamped = savedWindow != null && (initialWindow != savedWindow.geometry)
                UiPrefs.logEvent(
                    "window restored saved=$savedToken geometry=${geometryToken(initialWindow)} " +
                        "clamped=$clamped max=$initialMaximized scale=$scale",
                )
                runCatching { win.minimumSize = Dimension(MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT) }
                if (initialMaximized) runCatching { windowState.placement = WindowPlacement.Maximized }
                withFrameNanos { }
                if (System.getProperty("compose.aot.training-run") == "true") {
                    delay(1200)
                    exitApplication()
                    return@LaunchedEffect
                }
                val epoch = System.currentTimeMillis()
                val start = ProcessHandle.current().info().startInstant().map { it.toEpochMilli() }.orElse(0L)
                cfg.firstFrameOut?.let { path ->
                    val f = File(path)
                    f.parentFile?.mkdirs()
                    f.writeText("FIRST_FRAME epoch_ms=$epoch process_start_ms=$start cold_from_process_ms=${epoch - start}\n")
                }
                diag(cfg, "DIAG_FIRST_FRAME epoch_ms=$epoch start_ms=$start")
                if (cfg.holdSeconds > 0) {
                    delay(cfg.holdSeconds * 1000L)
                    exitApplication()
                } else if (cfg.windowsCapture != null) {
                    win.isVisible = true
                    delay(2600)
                    runCatching { captureWindow(win, File(cfg.windowsCapture)) }
                    exitApplication()
                } else if (cfg.smoke) {
                    // P8-R2b: allow sidecar spawn + hello handshake and log flush.
                    delay(3500)
                    persistWindowState("smoke")
                    exitApplication()
                }
            }
            // Debounced save while moving/resizing so window memory survives
            // even if the native close callback arrives late or is bypassed.
            LaunchedEffect(windowState.placement, windowState.size, windowState.position) {
                if (windowState.placement == WindowPlacement.Floating && !windowState.isMinimized) {
                    runCatching { win.bounds }.getOrNull()?.let { b ->
                        if (b.width >= MIN_WINDOW_WIDTH && b.height >= MIN_WINDOW_HEIGHT) {
                            lastNormalGeometry = WindowGeometry(b.x, b.y, b.width, b.height)
                        }
                    }
                }
                delay(500)
                if (windowRef != null) persistWindowState("change")
            }
            KordwinRoot(
                client = client,
                forcedDark = when (cfg.theme) {
                    "dark" -> true
                    "light" -> false
                    else -> null
                },
                renderPage = null,
            )
        }
    }
    clientRef?.close()
}
