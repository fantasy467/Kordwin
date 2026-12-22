@file:OptIn(
    ExperimentalMaterial3Api::class,
    ExperimentalMaterial3ExpressiveApi::class,
    ExperimentalTextApi::class,
    InternalComposeUiApi::class,
)

package kordwin.spike

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ButtonGroup
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MotionScheme
import androidx.compose.material3.SplitButtonDefaults
import androidx.compose.material3.SplitButtonLayout
import androidx.compose.material3.ShortNavigationBar
import androidx.compose.material3.ShortNavigationBarItem
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.WideNavigationRail
import androidx.compose.material3.WideNavigationRailItem
import androidx.compose.material3.WideNavigationRailValue
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.expressiveLightColorScheme
import androidx.compose.material3.rememberWideNavigationRailState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.InternalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Canvas
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.drawscope.CanvasDrawScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.platform.LoadedFont
import androidx.compose.ui.text.platform.SystemFont
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Window
import androidx.compose.ui.window.application
import androidx.compose.ui.window.rememberWindowState
import kotlinx.coroutines.delay
import java.awt.Rectangle
import java.awt.Robot
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import javax.imageio.ImageIO
import kotlin.math.roundToInt
import org.jetbrains.skia.EncodedImageFormat

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

data class SpikeConfig(
    val page: String = "main",
    val theme: String = "light",
    val metricsOut: String? = null,
    val firstFrameOut: String? = null,
    val captureFile: String? = null,
    val renderDir: String? = null,
    val loadCovers: Int = 6,
    val holdSeconds: Int = 0,
    val smoke: Boolean = false,
    val windowWidth: Int = 1280,
    val windowHeight: Int = 860,
    val diagOut: String? = null,
)

fun parseConfig(args: Array<String>): SpikeConfig {
    var cfg = SpikeConfig()
    val valueKeys = setOf(
        "--page", "--theme", "--metrics-out", "--first-frame-out", "--window-capture",
        "--render-dir", "--load-covers", "--hold-seconds", "--window-width", "--window-height",
        "--diag-out",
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
            "--page" -> cfg.copy(page = value.ifBlank { "main" })
            "--theme" -> cfg.copy(theme = value.ifBlank { "light" })
            "--metrics-out" -> cfg.copy(metricsOut = value)
            "--first-frame-out" -> cfg.copy(firstFrameOut = value)
            "--window-capture" -> cfg.copy(captureFile = value)
            "--render-dir" -> cfg.copy(renderDir = value)
            "--load-covers" -> cfg.copy(loadCovers = (if (eq >= 0) value else value).toIntOrNull() ?: cfg.loadCovers)
            "--hold-seconds" -> cfg.copy(holdSeconds = value.toIntOrNull() ?: cfg.holdSeconds)
            "--window-width" -> cfg.copy(windowWidth = value.toIntOrNull() ?: 1280)
            "--window-height" -> cfg.copy(windowHeight = value.toIntOrNull() ?: 860)
            "--diag-out" -> cfg.copy(diagOut = value)
            "--smoke" -> cfg.copy(smoke = true)
            else -> cfg
        }
        i += 1
    }
    return cfg
}

// ---------------------------------------------------------------------------
// Fonts: official Material Symbols Outlined (variable) + Roboto Flex (variable)
// ---------------------------------------------------------------------------

object FontStore {
    val symbolsBytes: ByteArray by lazy { load("fonts/MaterialSymbolsOutlined.ttf") }
    val robotoBytes: ByteArray by lazy { load("fonts/RobotoFlex.ttf") }
    private val symbolsCache = ConcurrentHashMap<String, FontFamily>()
    private val robotoCache = ConcurrentHashMap<String, FontFamily>()
    private val mixedCache = ConcurrentHashMap<String, FontFamily>()

    private fun load(path: String): ByteArray =
        FontStore::class.java.classLoader.getResourceAsStream(path)?.use { it.readBytes() }
            ?: error("Missing bundled font: $path")

    /** Material Symbols variable axes: FILL 0..1, wght 100..700, opsz 20..48, GRAD -50..200. */
    fun symbols(fill: Float = 0f, wght: Int = 400, opsz: Float = 24f): FontFamily {
        val key = "$fill|$wght|$opsz"
        return symbolsCache.getOrPut(key) {
            val settings = FontVariation.Settings(
                FontVariation.Setting("FILL", fill),
                FontVariation.weight(wght),
                FontVariation.Setting("opsz", opsz),
            )
            val identity = "MaterialSymbolsOutlined|FILL=$fill|wght=$wght|opsz=$opsz"
            FontFamily(
                LoadedFont(
                    identity = identity,
                    getData = { symbolsBytes },
                    weight = FontWeight(wght),
                    style = FontStyle.Normal,
                    variationSettings = settings,
                )
            )
        }
    }

    /** Roboto Flex variable wght + optional GRAD; identity carries axes for cache isolation. */
    fun roboto(wght: Int = 400, grade: Int = 0): FontFamily {
        val key = "$wght|$grade"
        return robotoCache.getOrPut(key) {
            val settings = FontVariation.Settings(
                FontVariation.weight(wght),
                FontVariation.Setting("GRAD", grade.toFloat()),
            )
            val identity = "RobotoFlex|wght=$wght|GRAD=$grade"
            FontFamily(
                LoadedFont(
                    identity = identity,
                    getData = { robotoBytes },
                    weight = FontWeight(wght),
                    style = FontStyle.Normal,
                    variationSettings = settings,
                )
            )
        }
    }

    /** Roboto Flex first, system CJK font (Microsoft YaHei UI on Windows) as fallback in family. */
    fun mixed(wght: Int = 400): FontFamily {
        val key = "mixed|$wght"
        return mixedCache.getOrPut(key) {
            val roboto = LoadedFont(
                identity = "RobotoFlexCJK|wght=$wght",
                getData = { robotoBytes },
                weight = FontWeight(wght),
                style = FontStyle.Normal,
                variationSettings = FontVariation.Settings(FontVariation.weight(wght)),
            )
            val cjk = SystemFont("Microsoft YaHei UI", FontWeight(wght))
            FontFamily(roboto, cjk)
        }
    }
}

@Composable
private fun SymbolIcon(
    name: String,
    modifier: Modifier = Modifier,
    selected: Boolean = false,
    size: Dp = 24.dp,
    tint: Color = LocalContentColor.current,
) {
    val family = remember(selected) { FontStore.symbols(fill = if (selected) 1f else 0f) }
    Box(modifier = modifier.size(size), contentAlignment = Alignment.Center) {
        Text(
            text = name,
            fontFamily = family,
            fontSize = (size.value * 0.9f).sp,
            lineHeight = size.value.sp,
            color = tint,
            textAlign = TextAlign.Center,
            maxLines = 1,
        )
    }
}

// ---------------------------------------------------------------------------
// Offscreen render + window capture + metrics
// ---------------------------------------------------------------------------

@OptIn(ExperimentalComposeUiApi::class)
private fun renderOffscreen(outDir: File, cfg: SpikeConfig) {
    outDir.mkdirs()
    val scales = listOf(1.0f, 1.25f, 1.5f, 2.0f)
    for (theme in listOf("light", "dark")) {
        for (page in listOf("main", "fonts")) {
            for (scale in scales) {
                val w = (1280 * scale).roundToInt()
                val h = (860 * scale).roundToInt()
                val image = androidx.compose.ui.renderComposeScene(
                    width = w,
                    height = h,
                    density = Density(scale),
                    content = {
                        SpikeApp(
                            cfg = cfg.copy(page = page, theme = theme, renderDir = null),
                        )
                    },
                )
                val data = image.encodeToData(EncodedImageFormat.PNG)
                    ?: error("PNG encode failed")
                val pct = (scale * 100).roundToInt()
                File(outDir, "cmp-$page-$theme-${pct}pct.png").writeBytes(data.bytes)
            }
        }
    }
}

private fun captureWindow(win: java.awt.Window, out: File) {
    out.parentFile?.mkdirs()
    win.toFront()
    win.requestFocus()
    val bounds: Rectangle = win.bounds
    val image = Robot().createScreenCapture(bounds)
    ImageIO.write(image, "png", out)
    println("WINDOW_CAPTURE path=${out.absolutePath} bounds=${bounds.width}x${bounds.height}")
}

// ---------------------------------------------------------------------------
// App root
// ---------------------------------------------------------------------------

private fun appendDiag(cfg: SpikeConfig, line: String) {
    val path = cfg.diagOut ?: return
    runCatching {
        val f = File(path)
        f.parentFile?.mkdirs()
        f.appendText(line + "\n")
    }
}

fun main(args: Array<String>) {
    val cfg = parseConfig(args)
    spikeMetricsOut = cfg.metricsOut
    if (cfg.captureFile != null) {
        // GDI/Robot capture of a headless runner cannot read a D3D flip-model surface; use software Skia for captures.
        System.setProperty("skiko.renderApi", "SOFTWARE")
    }
    appendDiag(cfg, "DIAG_MAIN args=${args.joinToString(" ")} page=${cfg.page} theme=${cfg.theme} smoke=${cfg.smoke} firstFrameOut=${cfg.firstFrameOut}")
    if (cfg.renderDir != null) {
        renderOffscreen(File(cfg.renderDir!!), cfg)
        println("RENDER_DONE dir=${cfg.renderDir}")
        return
    }
    application {
        val windowState = rememberWindowState(width = cfg.windowWidth.dp, height = cfg.windowHeight.dp)
        Window(
            onCloseRequest = ::exitApplication,
            title = "Kordwin · Compose Multiplatform 1.13.0 · M3E Spike",
            state = windowState,
        ) {
            val win = window
            LaunchedEffect(Unit) {
                appendDiag(cfg, "DIAG_LAUNCHED_EFFECT_BEGIN")
                withFrameNanos { }
                val epoch = System.currentTimeMillis()
                // java.lang.ProcessHandle is in java.base; do NOT use java.lang.management here because
                // jlink runtime intentionally excludes the java.management module.
                val processStart = ProcessHandle.current().info().startInstant().map { it.toEpochMilli() }.orElse(0L)
                cfg.firstFrameOut?.let { path ->
                    val f = File(path)
                    f.parentFile?.mkdirs()
                    f.writeText(
                        "FIRST_FRAME epoch_ms=$epoch process_start_ms=$processStart cold_from_process_ms=${epoch - processStart}\n"
                    )
                }
                appendDiag(cfg, "DIAG_FIRST_FRAME_WRITTEN path=${cfg.firstFrameOut}")
                if (System.getProperty("compose.aot.training-run") == "true") {
                    delay(1200)
                    exitApplication()
                    return@LaunchedEffect
                }
                if (cfg.captureFile != null) {
                    win.isVisible = true
                    delay(2600)
                    runCatching { captureWindow(win, File(cfg.captureFile)) }
                        .onFailure { println("WINDOW_CAPTURE_FAILED ${it.message}") }
                    exitApplication()
                } else if (cfg.smoke) {
                    delay(1800)
                    exitApplication()
                }
            }
            if (cfg.holdSeconds > 0) {
                LaunchedEffect(Unit) {
                    delay(cfg.holdSeconds * 1000L)
                    if (cfg.captureFile == null && !cfg.smoke) exitApplication()
                }
            }
            SpikeApp(cfg = cfg)
        }
    }
}

@Composable
fun SpikeApp(cfg: SpikeConfig) {
    val dark = cfg.theme == "dark"
    val scheme: ColorScheme = if (dark) darkColorScheme() else expressiveLightColorScheme()
    MaterialExpressiveTheme(
        colorScheme = scheme,
        motionScheme = MotionScheme.expressive(),
    ) {
        Surface(modifier = Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
            SpikeShell(cfg = cfg, dark = dark)
        }
    }
}

data class Dest(val id: String, val label: String, val icon: String)

private val destinations = listOf(
    Dest("main", "首页", "home"),
    Dest("fonts", "字体", "typography"),
    Dest("controls", "控件", "widgets"),
    Dest("settings", "设置", "settings"),
)

@Composable
private fun SpikeShell(cfg: SpikeConfig, dark: Boolean) {
    var selected by remember { mutableStateOf(if (cfg.page == "fonts") "fonts" else "main") }
    BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val wide = maxWidth >= 900.dp
        Column(modifier = Modifier.fillMaxSize()) {
            Row(modifier = Modifier.weight(1f).fillMaxWidth()) {
                if (wide) {
                    val railState = rememberWideNavigationRailState(
                        initialValue = WideNavigationRailValue.Expanded,
                    )
                    WideNavigationRail(
                        state = railState,
                        modifier = Modifier.fillMaxHeight(),
                        header = {
                            Row(
                                modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                SymbolIcon("graphic_eq", selected = true, tint = MaterialTheme.colorScheme.primary)
                                Spacer(Modifier.width(8.dp))
                                Column {
                                    Text(
                                        "Kordwin",
                                        style = MaterialTheme.typography.titleMedium,
                                        fontFamily = FontStore.roboto(700),
                                    )
                                    Text(
                                        "CMP spike",
                                        style = MaterialTheme.typography.labelSmall,
                                        fontFamily = FontStore.roboto(400),
                                    )
                                }
                            }
                        },
                    ) {
                        destinations.forEach { d ->
                            val isSel = selected == d.id
                            WideNavigationRailItem(
                                selected = isSel,
                                onClick = { selected = d.id },
                                icon = { SymbolIcon(d.icon, selected = isSel) },
                                label = { Text(d.label, fontFamily = FontStore.mixed(500)) },
                                railExpanded = true,
                            )
                        }
                    }
                }
                Box(modifier = Modifier.weight(1f).fillMaxHeight()) {
                    when (selected) {
                        "fonts" -> FontsPage(dark)
                        "controls" -> ControlsPage(dark)
                        "settings" -> SettingsPage(dark)
                        else -> MainPage(cfg = cfg, dark = dark, onOpenFonts = { selected = "fonts" })
                    }
                }
            }
            if (!wide) {
                ShortNavigationBar {
                    destinations.forEach { d ->
                        val isSel = selected == d.id
                        ShortNavigationBarItem(
                            selected = isSel,
                            onClick = { selected = d.id },
                            icon = { SymbolIcon(d.icon, selected = isSel) },
                            label = { Text(d.label, fontFamily = FontStore.mixed(500)) },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun TopHeader(title: String, subtitle: String, dark: Boolean, trailing: @Composable () -> Unit = {}) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(bottom = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                title,
                style = MaterialTheme.typography.headlineSmall,
                fontFamily = FontStore.roboto(700),
            )
            Text(
                subtitle,
                style = MaterialTheme.typography.bodyMedium,
                fontFamily = FontStore.mixed(400),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        trailing()
        Spacer(Modifier.width(8.dp))
        Surface(
            shape = RoundedCornerShape(50),
            color = MaterialTheme.colorScheme.secondaryContainer,
            contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
        ) {
            Text(
                if (dark) "暗色 · darkColorScheme()" else "亮色 · expressiveLightColorScheme()",
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                style = MaterialTheme.typography.labelMedium,
                fontFamily = FontStore.mixed(500),
            )
        }
    }
}

@Composable
private fun DemoCard(
    title: String,
    modifier: Modifier = Modifier,
    subtitle: String? = null,
    content: @Composable () -> Unit,
) {
    Card(
        modifier = modifier,
        shape = RoundedCornerShape(24.dp),
        colors = CardDefaults.cardColors(
            containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
            contentColor = MaterialTheme.colorScheme.onSurface,
        ),
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
    ) {
        Column(modifier = Modifier.padding(16.dp)) {
            Text(
                title,
                style = MaterialTheme.typography.titleMedium,
                fontFamily = FontStore.mixed(600),
            )
            if (subtitle != null) {
                Text(
                    subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(top = 2.dp, bottom = 6.dp),
                )
            } else {
                Spacer(Modifier.height(8.dp))
            }
            content()
        }
    }
}

@Composable
private fun MainPage(cfg: SpikeConfig, dark: Boolean, onOpenFonts: () -> Unit) {
    var filter by remember { mutableStateOf("全部") }
    var shuffle by remember { mutableStateOf(true) }
    var progress by remember { mutableStateOf(0.42f) }
    var paused by remember { mutableStateOf(false) }
    var waveWidth by remember { mutableStateOf(1) }
    val initialCovers = remember {
        if (cfg.loadCovers in 1..19) generateCovers(cfg.loadCovers) else emptyList()
    }
    var covers by remember { mutableStateOf<List<ImageBitmap>>(initialCovers) }
    var loadedCount by remember { mutableStateOf(initialCovers.size) }

    LaunchedEffect(cfg.loadCovers) {
        if (cfg.loadCovers > 0 && covers.isEmpty()) {
            if (cfg.loadCovers >= 20) delay(700)
            covers = generateCovers(cfg.loadCovers)
            loadedCount = covers.size
        }
    }
    LaunchedEffect(paused) {
        while (!paused) {
            delay(220)
            progress = (progress + 0.008f).let { if (it >= 1f) 0.05f else it }
        }
    }

    Column(
        modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
    ) {
        TopHeader(
            title = "Compose Multiplatform 1.13.0 · Material 3 Expressive",
            subtitle = "空壳原型 spike · MaterialExpressiveTheme + MotionScheme.expressive() + 官方可变字体",
            dark = dark,
            trailing = {
                FilledTonalButton(
                    onClick = onOpenFonts,
                    shape = RoundedCornerShape(50),
                ) {
                    SymbolIcon("typography", size = 18.dp)
                    Spacer(Modifier.width(6.dp))
                    Text("字体验证页", fontFamily = FontStore.mixed(500))
                }
            },
        )

        Row(horizontalArrangement = Arrangement.spacedBy(14.dp), modifier = Modifier.fillMaxWidth()) {
            DemoCard(
                title = "ButtonGroup + ToggleButton",
                subtitle = "选中项由 M3 expressive MotionScheme 驱动宽度/形状变形",
                modifier = Modifier.weight(1f),
            ) {
                ButtonGroup(
                    overflowIndicator = { state ->
                        FilledTonalButton(
                            onClick = { state.show() },
                            shape = RoundedCornerShape(50),
                        ) { Text("更多", fontFamily = FontStore.mixed(500)) }
                    },
                ) {
                    toggleableItem(
                        checked = filter == "全部",
                        label = "全部",
                        onCheckedChange = { filter = "全部" },
                    )
                    toggleableItem(
                        checked = filter == "歌曲",
                        label = "歌曲",
                        onCheckedChange = { filter = "歌曲" },
                    )
                    toggleableItem(
                        checked = filter == "专辑",
                        label = "专辑",
                        onCheckedChange = { filter = "专辑" },
                    )
                    toggleableItem(
                        checked = filter == "歌单",
                        label = "歌单",
                        onCheckedChange = { filter = "歌单" },
                    )
                }
                Spacer(Modifier.height(8.dp))
                Text(
                    "当前筛选：$filter · ToggleButton 形状动画由官方组件提供",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            DemoCard(
                title = "SplitButtonLayout",
                subtitle = "Desktop 1.13.0 无 SplitButton 组件，用官方 SplitButtonLayout + Defaults 组合",
                modifier = Modifier.weight(1f),
            ) {
                SplitButtonLayout(
                    leadingButton = {
                        SplitButtonDefaults.LeadingButton(onClick = { }) {
                            SymbolIcon("play_arrow", size = 20.dp)
                            Spacer(Modifier.width(6.dp))
                            Text("播放全部", fontFamily = FontStore.mixed(500))
                        }
                    },
                    trailingButton = {
                        SplitButtonDefaults.TrailingButton(
                            checked = shuffle,
                            onCheckedChange = { shuffle = it },
                        ) {
                            SymbolIcon("shuffle", size = 20.dp)
                        }
                    },
                )
                Spacer(Modifier.height(8.dp))
                Text(
                    "随机播放：${if (shuffle) "开" else "关"} · leading shape ↔ trailing shape 独立形变",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }

        Spacer(Modifier.height(14.dp))

        Row(horizontalArrangement = Arrangement.spacedBy(14.dp), modifier = Modifier.fillMaxWidth()) {
            DemoCard(
                title = "LinearWavyProgressIndicator",
                subtitle = "相位流动 · 暂停时 amplitude→0 拉平；支持点击/横向拖拽 seek",
                modifier = Modifier.weight(1.6f),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    FilledTonalIconButton(
                        onClick = { paused = !paused },
                        shapes = IconButtonDefaults.shapes(shape = IconButtonDefaults.smallRoundShape, pressedShape = IconButtonDefaults.smallPressedShape),
                    ) {
                        SymbolIcon(if (paused) "play_arrow" else "pause", size = 20.dp)
                    }
                    Spacer(Modifier.width(12.dp))
                    Column(modifier = Modifier.weight(1f)) {
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(44.dp)
                                .onSizeChanged { waveWidth = it.width.coerceAtLeast(1) }
                                .pointerInput(waveWidth) {
                                    detectTapGestures { off ->
                                        progress = (off.x / waveWidth).coerceIn(0f, 1f)
                                    }
                                }
                                .pointerInput(waveWidth) {
                                    detectHorizontalDragGestures { change, dragAmount ->
                                        change.consume()
                                        progress = (progress + dragAmount / waveWidth).coerceIn(0f, 1f)
                                    }
                                },
                            contentAlignment = Alignment.Center,
                        ) {
                            LinearWavyProgressIndicator(
                                progress = { progress },
                                modifier = Modifier.fillMaxWidth(),
                                amplitude = { if (paused) 0f else 1f },
                            )
                        }
                        Row(modifier = Modifier.fillMaxWidth()) {
                            val total = 208
                            val cur = (progress * total).roundToInt().coerceIn(0, total)
                            Text(
                                "${cur / 60}:${(cur % 60).toString().padStart(2, '0')}",
                                style = MaterialTheme.typography.labelMedium.copy(
                                    fontFamily = FontStore.roboto(500),
                                    fontFeatureSettings = "tnum",
                                ),
                            )
                            Spacer(Modifier.weight(1f))
                            Text(
                                "${if (paused) "已暂停（拉平）" else "播放中（波动）"} · 3:28",
                                fontFamily = FontStore.mixed(400),
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }
            DemoCard(
                title = "LoadingIndicator",
                subtitle = "@ExperimentalMaterial3ExpressiveApi · 形状 morph",
                modifier = Modifier.weight(0.75f),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    LoadingIndicator(modifier = Modifier.size(56.dp))
                    Spacer(Modifier.width(12.dp))
                    Column {
                        Text(
                            "加载中",
                            style = MaterialTheme.typography.titleSmall,
                            fontFamily = FontStore.mixed(600),
                        )
                        Text(
                            "官方多边形 morph",
                            style = MaterialTheme.typography.bodySmall,
                            fontFamily = FontStore.mixed(400),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
            DemoCard(
                title = "Expressive Buttons / Shapes",
                subtitle = "FilledTonal + 圆角胶囊，纯 Material 组件",
                modifier = Modifier.weight(0.85f),
            ) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilledTonalButton(
                        onClick = { },
                        contentPadding = PaddingValues(horizontal = 14.dp, vertical = 8.dp),
                        shape = RoundedCornerShape(50),
                    ) { Text("播放", fontFamily = FontStore.mixed(500)) }
                    FilledTonalIconButton(
                        onClick = { },
                        shapes = IconButtonDefaults.shapes(shape = IconButtonDefaults.smallRoundShape, pressedShape = IconButtonDefaults.smallPressedShape),
                    ) { SymbolIcon("favorite", size = 20.dp) }
                    FilledTonalIconButton(
                        onClick = { },
                        shapes = IconButtonDefaults.shapes(shape = IconButtonDefaults.smallRoundShape, pressedShape = IconButtonDefaults.smallPressedShape),
                    ) { SymbolIcon("add", size = 20.dp) }
                }
            }
        }

        Spacer(Modifier.height(14.dp))

        DemoCard(
            title = "已加载封面（memory demo）",
            subtitle = "当前保留 ${loadedCount} 张 320×320 ARGB 封面位图（--load-covers=20 用于内存实测）",
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                covers.take(8).forEachIndexed { idx, bmp ->
                    Image(
                        bitmap = bmp,
                        contentDescription = "封面 ${idx + 1}",
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.size(74.dp).background(
                            MaterialTheme.colorScheme.surfaceContainerHighest,
                            RoundedCornerShape(16.dp),
                        ),
                    )
                }
                if (covers.isEmpty()) {
                    Text(
                        "未加载封面",
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontStore.mixed(400),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }

        Spacer(Modifier.height(12.dp))
        Text(
            "spike/cmp-shell · CMP 1.13.0 · org.jetbrains.compose.material3:material3:1.13.0 · 亮/暗主题由 MaterialExpressiveTheme 切换",
            style = MaterialTheme.typography.labelSmall,
            fontFamily = FontStore.mixed(400),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun ControlsPage(dark: Boolean) {
    Column(
        modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
    ) {
        TopHeader(
            title = "Expressive 控件验证",
            subtitle = "LoadingIndicator / Wavy Progress / SplitButton / ButtonGroup",
            dark = dark,
        )
        Row(horizontalArrangement = Arrangement.spacedBy(14.dp), modifier = Modifier.fillMaxWidth()) {
            DemoCard("Indeterminate LoadingIndicator", Modifier.weight(1f)) {
                Row(horizontalArrangement = Arrangement.spacedBy(18.dp), verticalAlignment = Alignment.CenterVertically) {
                    LoadingIndicator(modifier = Modifier.size(48.dp))
                    LoadingIndicator(modifier = Modifier.size(72.dp))
                }
            }
            DemoCard("Wavy Progress — flat / wavy", Modifier.weight(1.4f)) {
                LinearWavyProgressIndicator(progress = { 0.58f }, modifier = Modifier.fillMaxWidth())
                Spacer(Modifier.height(12.dp))
                LinearWavyProgressIndicator(
                    progress = { 0.58f },
                    modifier = Modifier.fillMaxWidth(),
                    amplitude = { 0f },
                )
            }
        }
    }
}

@Composable
private fun SettingsPage(dark: Boolean) {
    Column(modifier = Modifier.fillMaxSize().padding(20.dp)) {
        TopHeader(
            title = "主题与依赖信息",
            subtitle = "MaterialExpressiveTheme 亮/暗切换与版本锁",
            dark = dark,
        )
        DemoCard("依赖版本", Modifier.fillMaxWidth()) {
            val lines = listOf(
                "Compose Multiplatform 1.13.0（Desktop / Windows）",
                "org.jetbrains.compose.material3:material3:1.13.0（基于 Jetpack Material3 1.5.0）",
                "Kotlin 2.4.21 + Compose Compiler 插件 2.4.21",
                "Gradle 9.5.0 · JBR/Temurin 25 · jlink modules: java.base, java.desktop, java.logging, jdk.crypto.ec, java.prefs, jdk.unsupported",
                "字体：Material Symbols Outlined variable（Apache-2.0）+ Roboto Flex variable（OFL 1.1），中文字体用系统 Microsoft YaHei UI 回退",
                "颜色：亮色 expressiveLightColorScheme()；暗色 darkColorScheme()（Desktop 无 expressiveDarkColorScheme / 动态取色 API，正式版用 HCT 生成 56 角色写入 lightColorScheme/darkColorScheme）",
            )
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                lines.forEach { line ->
                    Text(
                        line,
                        style = MaterialTheme.typography.bodyMedium,
                        fontFamily = FontStore.mixed(400),
                    )
                }
            }
        }
    }
}

@Composable
private fun FontsPage(dark: Boolean) {
    val measurer = rememberTextMeasurer()
    val timeStrings = listOf("0:58", "0:59", "1:00")
    val tnumStyle = remember {
        TextStyle(
            fontFamily = FontStore.roboto(700),
            fontSize = 22.sp,
            fontFeatureSettings = "tnum",
        )
    }
    val propStyle = remember {
        TextStyle(
            fontFamily = FontStore.roboto(400),
            fontSize = 22.sp,
        )
    }
    val tnumWidths = remember { timeStrings.map { measurer.measure(it, tnumStyle).size.width } }
    val propWidths = remember { timeStrings.map { measurer.measure(it, propStyle).size.width } }
    val mixedSizes = listOf(12, 14, 16, 20)
    val mixedStyles = remember {
        mixedSizes.map { sp ->
            TextStyle(
                fontFamily = FontStore.mixed(500),
                fontSize = sp.sp,
                lineHeight = (sp * 1.45f).sp,
            )
        }
    }
    val mixedSample = "正在播放 Now Playing · 夜曲 0:42 / 3:34 · 键盘可达 · 150%"
    val mixedLayouts = remember { mixedStyles.map { measurer.measure(mixedSample, it) } }
    val mixedWidths = mixedLayouts.map { it.size.width }
    val mixedHeights = mixedLayouts.map { it.size.height }
    val metricsOut = remember { spikeMetricsOut }
    val metricsText = buildString {
        appendLine("ROBOTO_FLEX_TNUM_WIDTHS_PX ${tnumWidths.joinToString(",")}")
        appendLine("ROBOTO_FLEX_PROP_WIDTHS_PX ${propWidths.joinToString(",")}")
        appendLine("MIXED_LINE_WIDTHS_PX ${mixedWidths.joinToString(",")}")
        appendLine("MIXED_LINE_HEIGHTS_PX ${mixedHeights.joinToString(",")}")
        appendLine("MATERIAL_SYMBOLS_AXES FILL=0/1,wght=300/400/700,opsz=24")
        appendLine("METRICS_DONE")
    }

    LaunchedEffect(metricsOut, metricsText) {
        if (metricsOut != null) {
            val f = File(metricsOut)
            f.parentFile?.mkdirs()
            f.writeText(metricsText)
            println("FONT_METRICS_WRITTEN path=${f.absolutePath}")
        }
    }

    Column(
        modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
    ) {
        TopHeader(
            title = "字体验证 · Material Symbols + Roboto Flex",
            subtitle = "Skiko / Compose Desktop 可变轴、tnum 等宽数字、中英混排系统回退",
            dark = dark,
        )

        DemoCard(
            title = "① Material Symbols Outlined 可变字体",
            subtitle = "同一字体文件：FILL 轴 0→1、wght 300→700、opsz 24（Google 官方 Apache-2.0）",
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                horizontalArrangement = Arrangement.spacedBy(22.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                FontSample("FILL 0") {
                    Box(Modifier.size(44.dp), contentAlignment = Alignment.Center) {
                        Text("favorite", fontFamily = FontStore.symbols(fill = 0f), fontSize = 36.sp, lineHeight = 40.sp)
                    }
                }
                FontSample("FILL 1") {
                    Box(Modifier.size(44.dp), contentAlignment = Alignment.Center) {
                        Text(
                            "favorite",
                            fontFamily = FontStore.symbols(fill = 1f),
                            fontSize = 36.sp,
                            lineHeight = 40.sp,
                            color = MaterialTheme.colorScheme.primary,
                        )
                    }
                }
                FontSample("wght 300") {
                    Box(Modifier.size(44.dp), contentAlignment = Alignment.Center) {
                        Text("star", fontFamily = FontStore.symbols(fill = 1f, wght = 300), fontSize = 34.sp, lineHeight = 38.sp)
                    }
                }
                FontSample("wght 700") {
                    Box(Modifier.size(44.dp), contentAlignment = Alignment.Center) {
                        Text("star", fontFamily = FontStore.symbols(fill = 1f, wght = 700), fontSize = 34.sp, lineHeight = 38.sp)
                    }
                }
                FontSample("opsz 24") {
                    Box(Modifier.size(44.dp), contentAlignment = Alignment.Center) {
                        Text("search", fontFamily = FontStore.symbols(opsz = 24f), fontSize = 34.sp, lineHeight = 38.sp)
                    }
                }
                FontSample("opsz 48") {
                    Box(Modifier.size(44.dp), contentAlignment = Alignment.Center) {
                        Text("search", fontFamily = FontStore.symbols(opsz = 48f), fontSize = 34.sp, lineHeight = 38.sp)
                    }
                }
                FontSample("nav icons") {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                        listOf("home", "search", "library_music", "settings", "play_arrow", "pause", "shuffle").forEach {
                            Box(Modifier.size(26.dp), contentAlignment = Alignment.Center) {
                                Text(it, fontFamily = FontStore.symbols(), fontSize = 22.sp, lineHeight = 24.sp)
                            }
                        }
                    }
                }
            }
        }

        Spacer(Modifier.height(12.dp))

        DemoCard(
            title = "② Roboto Flex 可变字重 + fontFeatureSettings = \"tnum\"",
            subtitle = "0:58 → 0:59 → 1:00：等宽数字宽度一致，计时动态更新不抖动",
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                timeStrings.forEach { s ->
                    Surface(
                        shape = RoundedCornerShape(12.dp),
                        color = MaterialTheme.colorScheme.primaryContainer,
                        contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
                        modifier = Modifier.width(82.dp),
                    ) {
                        Text(
                            text = s,
                            modifier = Modifier.padding(vertical = 8.dp),
                            textAlign = TextAlign.Center,
                            style = tnumStyle,
                        )
                    }
                }
                Spacer(Modifier.width(12.dp))
                Column {
                    Text(
                        "tnum 宽度(px)：${tnumWidths.joinToString(" / ")}",
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontStore.mixed(400),
                    )
                    Text(
                        "默认比例数字宽度(px)：${propWidths.joinToString(" / ")}",
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontStore.mixed(400),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            Spacer(Modifier.height(6.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                timeStrings.forEach { s ->
                    Box(modifier = Modifier.width(82.dp), contentAlignment = Alignment.Center) {
                        Text(
                            text = s,
                            textAlign = TextAlign.Center,
                            style = propStyle,
                        )
                    }
                }
                Spacer(Modifier.width(12.dp))
                Text(
                    "Roboto Flex wght=400/700 · 可变字重直接生效",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }

        Spacer(Modifier.height(12.dp))

        DemoCard(
            title = "③ 中英混排：Roboto Flex + 系统 CJK 回退（Microsoft YaHei UI）",
            subtitle = "12 / 14 / 16 / 20sp：英文与中文基线对齐、行高正常、无裁字/豆腐块",
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                mixedSizes.forEachIndexed { idx, sp ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            "${sp}sp",
                            modifier = Modifier.width(40.dp),
                            fontFamily = FontStore.roboto(500),
                            fontSize = 11.sp,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Text(
                            mixedSample,
                            style = mixedStyles[idx],
                        )
                    }
                }
            }
            Spacer(Modifier.height(4.dp))
            Text(
                "行宽(px)：${mixedWidths.joinToString(" / ")} · 行高(px)：${mixedHeights.joinToString(" / ")}",
                style = MaterialTheme.typography.bodySmall,
                fontFamily = FontStore.mixed(400),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }

        Spacer(Modifier.height(10.dp))
        Text(
            "许可证：Material Symbols（Apache-2.0，google/material-design-icons）· Roboto Flex（OFL 1.1，googlefonts/roboto-flex）· 见 spike/cmp-shell/licenses/",
            style = MaterialTheme.typography.labelSmall,
            fontFamily = FontStore.mixed(400),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun FontSample(label: String, content: @Composable () -> Unit) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        content()
        Text(
            label,
            style = MaterialTheme.typography.labelSmall,
            fontFamily = FontStore.roboto(500),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

/** Set by main() before composition so FontsPage can write its measurements. */
var spikeMetricsOut: String? = null

private fun generateCovers(count: Int): List<ImageBitmap> {
    val size = 320
    return (0 until count).map { i ->
        val bmp = ImageBitmap(size, size)
        val canvas = Canvas(bmp)
        val hue1 = (i * 37) % 360
        val hue2 = (hue1 + 55) % 360
        CanvasDrawScope().draw(
            density = Density(1f),
            layoutDirection = LayoutDirection.Ltr,
            canvas = canvas,
            size = Size(size.toFloat(), size.toFloat()),
        ) {
            drawRect(
                brush = Brush.linearGradient(
                    colors = listOf(
                        Color.hsl(hue1.toFloat(), 0.55f, 0.46f),
                        Color.hsl(hue2.toFloat(), 0.50f, 0.24f),
                    ),
                    start = Offset(0f, 0f),
                    end = Offset(size.toFloat(), size.toFloat()),
                ),
            )
            drawCircle(
                color = Color.White.copy(alpha = 0.18f),
                radius = size * (0.18f + (i % 4) * 0.04f),
                center = Offset(size * 0.5f, size * 0.5f),
            )
            drawCircle(
                color = Color.Black.copy(alpha = 0.14f),
                radius = size * 0.12f,
                center = Offset(size * (0.28f + (i % 3) * 0.2f), size * 0.66f),
            )
        }
        bmp
    }
}
