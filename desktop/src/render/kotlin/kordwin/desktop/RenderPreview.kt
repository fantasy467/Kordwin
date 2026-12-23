@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)

package kordwin.desktop

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonGroup
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.FloatingToolbarDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.HorizontalFloatingToolbar
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.MotionScheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.ShortNavigationBar
import androidx.compose.material3.ShortNavigationBarItem
import androidx.compose.material3.Slider
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.material3.rememberSliderState
import androidx.compose.material3.SplitButtonDefaults
import androidx.compose.material3.SplitButtonLayout
import androidx.compose.material3.Surface
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.WideNavigationRail
import androidx.compose.material3.WideNavigationRailItem
import androidx.compose.material3.WideNavigationRailValue
import androidx.compose.material3.rememberWideNavigationRailState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.Image
import androidx.compose.runtime.produceState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject
import kotlinx.serialization.json.putJsonArray
import kotlinx.serialization.json.addJsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlin.math.roundToInt
import java.awt.Desktop
import java.awt.Toolkit
import java.awt.datatransfer.StringSelection
import java.io.File

// ---------------------------------------------------------------------------
// Theme showcase page (offscreen render target "theme"; pure HCT roles/fonts)
// ---------------------------------------------------------------------------

@Composable
internal fun ThemeShowcasePage(dark: Boolean) {
    val scheme = MaterialTheme.colorScheme
    val extras = remember(dark) { KordwinThemes.extras(dark) }
    val roles: List<Pair<String, androidx.compose.ui.graphics.Color>> = listOf(
        "primary" to scheme.primary, "onPrimary" to scheme.onPrimary,
        "primaryContainer" to scheme.primaryContainer, "onPrimaryContainer" to scheme.onPrimaryContainer,
        "inversePrimary" to scheme.inversePrimary, "secondary" to scheme.secondary,
        "onSecondary" to scheme.onSecondary, "secondaryContainer" to scheme.secondaryContainer,
        "onSecondaryContainer" to scheme.onSecondaryContainer, "tertiary" to scheme.tertiary,
        "onTertiary" to scheme.onTertiary, "tertiaryContainer" to scheme.tertiaryContainer,
        "onTertiaryContainer" to scheme.onTertiaryContainer, "background" to scheme.background,
        "onBackground" to scheme.onBackground, "surface" to scheme.surface,
        "onSurface" to scheme.onSurface, "surfaceVariant" to scheme.surfaceVariant,
        "onSurfaceVariant" to scheme.onSurfaceVariant, "surfaceTint" to scheme.surfaceTint,
        "inverseSurface" to scheme.inverseSurface, "inverseOnSurface" to scheme.inverseOnSurface,
        "error" to scheme.error, "onError" to scheme.onError,
        "errorContainer" to scheme.errorContainer, "onErrorContainer" to scheme.onErrorContainer,
        "outline" to scheme.outline, "outlineVariant" to scheme.outlineVariant,
        "scrim" to scheme.scrim, "surfaceBright" to scheme.surfaceBright,
        "surfaceDim" to scheme.surfaceDim, "surfaceContainer" to scheme.surfaceContainer,
        "surfaceContainerHigh" to scheme.surfaceContainerHigh,
        "surfaceContainerHighest" to scheme.surfaceContainerHighest,
        "surfaceContainerLow" to scheme.surfaceContainerLow,
        "surfaceContainerLowest" to scheme.surfaceContainerLowest,
        "primaryFixed" to scheme.primaryFixed, "primaryFixedDim" to scheme.primaryFixedDim,
        "onPrimaryFixed" to scheme.onPrimaryFixed, "onPrimaryFixedVariant" to scheme.onPrimaryFixedVariant,
        "secondaryFixed" to scheme.secondaryFixed, "secondaryFixedDim" to scheme.secondaryFixedDim,
        "onSecondaryFixed" to scheme.onSecondaryFixed, "onSecondaryFixedVariant" to scheme.onSecondaryFixedVariant,
        "tertiaryFixed" to scheme.tertiaryFixed, "tertiaryFixedDim" to scheme.tertiaryFixedDim,
        "onTertiaryFixed" to scheme.onTertiaryFixed, "onTertiaryFixedVariant" to scheme.onTertiaryFixedVariant,
        "primaryDim" to extras.primaryDim, "secondaryDim" to extras.secondaryDim,
        "tertiaryDim" to extras.tertiaryDim, "errorDim" to extras.errorDim,
        "controlActivated" to extras.controlActivated, "controlNormal" to extras.controlNormal,
        "textPrimaryInverse" to extras.textPrimaryInverse,
        "textSecondaryAndTertiaryInverse" to extras.textSecondaryAndTertiaryInverse,
    )
    Column(
        modifier = Modifier.fillMaxSize().padding(24.dp).verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            "HCT 56 角色 · ${if (dark) "暗色" else "亮色"} · SchemeExpressive",
            style = MaterialTheme.typography.headlineMediumEmphasized,
            fontFamily = FontStore.roboto(700),
        )
        Text(
            "Kordwin · Compose Multiplatform 1.13.0 · org.jetbrains.compose.material3:material3:1.13.0 · MaterialExpressiveTheme + MotionScheme.expressive()",
            style = MaterialTheme.typography.bodyMedium,
            fontFamily = FontStore.mixed(400),
            color = scheme.onSurfaceVariant,
        )
        val rows = roles.chunked(8)
        rows.forEach { row ->
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                row.forEach { (name, color) ->
                    Column(modifier = Modifier.width(118.dp)) {
                        Surface(
                            color = color,
                            shape = RoundedCornerShape(12.dp),
                            modifier = Modifier.fillMaxWidth().height(34.dp),
                        ) {}
                        Text(
                            name,
                            style = MaterialTheme.typography.labelSmall,
                            fontFamily = FontStore.roboto(400),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
        HorizontalDivider(color = scheme.outlineVariant)
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            LoadingIndicator(modifier = Modifier.size(42.dp))
            ButtonGroup(
                overflowIndicator = { state ->
                    FilledTonalButton(onClick = { state.show() }, shape = RoundedCornerShape(50)) {
                        Text("更多", fontFamily = FontStore.mixed(500))
                    }
                },
            ) {
                toggleableItem(checked = true, label = "全部", onCheckedChange = {})
                toggleableItem(checked = false, label = "专辑", onCheckedChange = {})
                toggleableItem(checked = false, label = "歌单", onCheckedChange = {})
            }
            SplitButtonLayout(
                leadingButton = {
                    SplitButtonDefaults.LeadingButton(onClick = {}) {
                        SymbolIcon("play_arrow", size = 18.dp)
                        Spacer(Modifier.width(6.dp))
                        Text("播放全部", fontFamily = FontStore.mixed(500))
                    }
                },
                trailingButton = {
                    SplitButtonDefaults.TrailingButton(checked = false, onCheckedChange = {}) {
                        SymbolIcon("shuffle", size = 18.dp)
                    }
                },
            )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
            listOf("play_arrow" to false, "pause" to true, "favorite" to false, "favorite" to true, "search" to false, "library_music" to true, "settings" to false).forEach { (n, sel) ->
                SymbolIcon(n, selected = sel, size = 28.dp, tint = scheme.primary)
            }
            Text(
                "Roboto Flex tnum 0:58 / 0:59 / 1:00",
                style = MaterialTheme.typography.titleMedium.copy(
                    fontFamily = FontStore.roboto(600),
                    fontFeatureSettings = "tnum",
                ),
            )
            Text(
                "中英混排：音乐库 Library · 正在播放 Now Playing · 12/14/16/20 字号 不裁字",
                style = MaterialTheme.typography.bodyMedium,
                fontFamily = FontStore.mixed(500),
            )
        }
        Box(modifier = Modifier.fillMaxWidth().height(36.dp), contentAlignment = Alignment.Center) {
            LinearWavyProgressIndicator(
                progress = { 0.42f },
                modifier = Modifier.fillMaxWidth(),
                amplitude = { if (dark) 1f else 0.6f },
            )
        }
        Text(
            "离屏渲染截图（renderComposeScene，密度 100/125/150/200%，非 Windows OS 缩放）；字体：Material Symbols Apache-2.0、Roboto Flex OFL 1.1、material-color-utilities Apache-2.0。",
            style = MaterialTheme.typography.labelSmall,
            fontFamily = FontStore.mixed(400),
            color = scheme.onSurfaceVariant,
        )
    }
}

// ---------------------------------------------------------------------------
// Offscreen render preview (render-only paths; never used by production shell)
// ---------------------------------------------------------------------------

@Composable
internal fun RenderPreviewPage(renderPage: String, dark: Boolean) {
    when (renderPage) {
        "nowplaying" -> NowPlayingPage(
            client = null,
            connected = true,
            playback = RenderData.playback,
            queue = RenderData.queue,
            lyrics = null,
            lyricsLoading = false,
            showLyrics = false,
            onToggleLyrics = {},
            onOpenQueue = {},
            onRetryLyrics = {},
            onClose = {},
            loader = null,
        )
        "lyrics" -> NowPlayingPage(
            client = null,
            connected = true,
            playback = RenderData.playback,
            queue = RenderData.queue,
            lyrics = RenderData.lyrics,
            lyricsLoading = false,
            showLyrics = true,
            onToggleLyrics = {},
            onOpenQueue = {},
            onRetryLyrics = {},
            onClose = {},
            loader = null,
        )
        "queue" -> RenderQueuePreview(dark)
        else -> RenderShellPreview(renderPage, dark)
    }
}

@Composable
internal fun RenderQueuePreview(dark: Boolean) {
    Surface(modifier = Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surfaceContainerLowest) {
        Box(modifier = Modifier.fillMaxSize()) {
            Column(modifier = Modifier.padding(32.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    "正在播放 · 队列",
                    style = MaterialTheme.typography.headlineMediumEmphasized,
                    fontFamily = FontStore.roboto(700),
                )
                Text(
                    "队列使用官方 ModalBottomSheet 承载，点击曲目经 playback.jump 切换；当前项由 sidecar 返回的 index 指示。",
                    style = MaterialTheme.typography.bodyMedium,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Surface(
                modifier = Modifier.align(Alignment.BottomCenter).fillMaxWidth().widthIn(max = 760.dp),
                shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp),
                color = MaterialTheme.colorScheme.surfaceContainerLow,
                tonalElevation = 3.dp,
            ) {
                Column {
                    Box(modifier = Modifier.fillMaxWidth().padding(top = 12.dp, bottom = 6.dp), contentAlignment = Alignment.Center) {
                        Surface(
                            modifier = Modifier.width(36.dp).height(4.dp),
                            shape = RoundedCornerShape(50),
                            color = MaterialTheme.colorScheme.outlineVariant,
                        ) {}
                    }
                    QueueSheetContent(
                        queue = RenderData.queue,
                        currentVideoId = RenderData.playback.videoId,
                        loading = false,
                        error = null,
                        onRetry = {},
                        onJump = {},
                        onClose = {},
                        loader = null,
                    )
                }
            }
        }
    }
}

@Composable
internal fun RenderShellPreview(renderPage: String, dark: Boolean) {
    val connection = if (renderPage == "error") SidecarConnection.FAILED else SidecarConnection.CONNECTED
    val selectedDest = when (renderPage) {
        "home" -> NavDest.Home
        "explore" -> NavDest.Explore
        "settings" -> NavDest.Settings
        else -> NavDest.Library
    }
    val motionScheme = MaterialTheme.motionScheme
    BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val wide = maxWidth >= 900.dp
        Box(modifier = Modifier.fillMaxSize()) {
            Column(modifier = Modifier.fillMaxSize()) {
                TopBar(
                    query = if (renderPage == "search") "林间电台" else "",
                    onQueryChange = {},
                    onSearch = {},
                    connection = connection,
                    onHelp = {},
                )
                if (renderPage == "error") {
                    Surface(
                        color = MaterialTheme.colorScheme.errorContainer,
                        contentColor = MaterialTheme.colorScheme.onErrorContainer,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            SymbolIcon("error", size = 18.dp)
                            Text(
                                "后端连接失败。下一步：在设置→后端与连接查看退出码/stderr 日志并重连。",
                                style = MaterialTheme.typography.bodySmall,
                                fontFamily = FontStore.mixed(500),
                                modifier = Modifier.weight(1f),
                            )
                            TextButton(onClick = {}) {
                                Text("查看设置", fontFamily = FontStore.mixed(500))
                            }
                        }
                    }
                }
                Row(modifier = Modifier.weight(1f).fillMaxWidth()) {
                    if (wide) {
                        val railState = rememberWideNavigationRailState(WideNavigationRailValue.Expanded)
                        WideNavigationRail(
                            state = railState,
                            modifier = Modifier.fillMaxHeight(),
                            header = { BrandHeader() },
                        ) {
                            NavDest.entries.forEach { d ->
                                val selected = d == selectedDest
                                WideNavigationRailItem(
                                    selected = selected,
                                    onClick = {},
                                    icon = { SymbolIcon(d.icon, selected = selected) },
                                    label = { Text(d.label, fontFamily = FontStore.mixed(500)) },
                                    railExpanded = true,
                                )
                            }
                        }
                    }
                    Box(modifier = Modifier.weight(1f).fillMaxHeight()) {
                        val cp = if (wide) 24.dp else 12.dp
                        val bp = if (wide) 132.dp else 188.dp
                        when (renderPage) {
                            "main", "library" -> LibraryPage(
                                client = null,
                                connection = SidecarConnection.CONNECTED,
                                authState = "authenticated",
                                library = RenderData.library,
                                loading = false,
                                error = null,
                                loader = null,
                                onLogin = {},
                                onRetry = {},
                                onOpenDetail = { _, _, _ -> },
                                onPlayTracks = { _, _ -> },
                                contentPadding = cp,
                                bottomPadding = bp,
                            )
                            "home" -> {
                                PageFrame(
                                    title = "首页",
                                    subtitle = "真实推荐流 · 来自 YTM browse home",
                                    contentPadding = cp,
                                    bottomPadding = bp,
                                ) {
                                    SectionsContent(
                                        page = RenderData.home,
                                        loader = null,
                                        contentPadding = cp,
                                        onOpenDetail = { _, _, _ -> },
                                        onOpenCategory = { _, _, _ -> },
                                        onPlayTrack = { _, _, _ -> },
                                    )
                                }
                            }
                            "explore" -> {
                                PageFrame(
                                    title = "探索",
                                    subtitle = "分类、心情与流派 · 真实 YTM 探索",
                                    contentPadding = cp,
                                    bottomPadding = bp,
                                ) {
                                    SectionsContent(
                                        page = RenderData.explore,
                                        loader = null,
                                        contentPadding = cp,
                                        onOpenDetail = { _, _, _ -> },
                                        onOpenCategory = { _, _, _ -> },
                                        onPlayTrack = { _, _, _ -> },
                                    )
                                }
                            }
                            "search" -> SearchPage(
                                query = "林间电台",
                                data = RenderData.search,
                                loading = false,
                                error = null,
                                loader = null,
                                onRetry = {},
                                onOpenDetail = { _, _, _ -> },
                                onPlayTracks = { _, _ -> },
                                contentPadding = cp,
                                bottomPadding = bp,
                            )
                            "detail" -> {
                                PageFrame(
                                    title = RenderData.detail.title,
                                    subtitle = RenderData.detail.subtitle,
                                    contentPadding = cp,
                                    bottomPadding = bp,
                                    leading = { FilledTonalIconButton(onClick = {}) { SymbolIcon("arrow_back") } },
                                ) {
                                    DetailContent(
                                        detail = RenderData.detail,
                                        loader = null,
                                        contentPadding = cp,
                                        onOpenDetail = { _, _, _ -> },
                                        onPlayTracks = { _, _ -> },
                                    )
                                }
                            }
                            "settings" -> SettingsPage(
                                client = null,
                                connection = SidecarConnection.CONNECTED,
                                hello = RenderData.hello,
                                authState = "authenticated",
                                themeMode = if (dark) ThemeMode.Dark else ThemeMode.Light,
                                systemDark = dark,
                                onThemeModeChange = {},
                                notice = null,
                                loggingIn = false,
                                loginMessage = null,
                                onLogin = {},
                                onReconnect = {},
                                contentPadding = cp,
                                bottomPadding = bp,
                                previewProxy = RenderData.proxy,
                            )
                            "error" -> LibraryPage(
                                client = null,
                                connection = SidecarConnection.FAILED,
                                authState = "anonymous",
                                library = null,
                                loading = false,
                                error = null,
                                loader = null,
                                onLogin = {},
                                onRetry = {},
                                onOpenDetail = { _, _, _ -> },
                                onPlayTracks = { _, _ -> },
                                contentPadding = cp,
                                bottomPadding = bp,
                            )
                            else -> LibraryPage(
                                client = null,
                                connection = SidecarConnection.CONNECTED,
                                authState = "authenticated",
                                library = RenderData.library,
                                loading = false,
                                error = null,
                                loader = null,
                                onLogin = {},
                                onRetry = {},
                                onOpenDetail = { _, _, _ -> },
                                onPlayTracks = { _, _ -> },
                                contentPadding = cp,
                                bottomPadding = bp,
                            )
                        }
                    }
                }
                if (!wide) {
                    ShortNavigationBar {
                        NavDest.entries.forEach { d ->
                            val selected = d == selectedDest
                            ShortNavigationBarItem(
                                selected = selected,
                                onClick = {},
                                icon = { SymbolIcon(d.icon, selected = selected) },
                                label = { Text(d.label, fontFamily = FontStore.mixed(500)) },
                            )
                        }
                    }
                }
            }
            FloatingPlaybar(
                client = null,
                loader = null,
                playback = if (renderPage == "error") PlaybackState() else RenderData.playback,
                onExpand = {},
                forceConnected = renderPage != "error",
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .padding(
                        start = if (wide) 20.dp else 10.dp,
                        end = if (wide) 20.dp else 10.dp,
                        bottom = if (wide) 20.dp else 86.dp,
                    )
                    .widthIn(max = 1040.dp)
                    .fillMaxWidth()
                    .height(86.dp),
            )
        }
    }
}


/**
 * Registers the render-only preview composables. Loaded reflectively from
 * MainKt only when the render classpath is present (Gradle render source set).
 */
object RenderRegistration {
    @JvmStatic
    fun install() {
        RenderHooks.preview = { page, dark ->
            when {
                page == "theme" -> ThemeShowcasePage(dark)
                else -> RenderPreviewPage(page, dark)
            }
        }
    }
}
