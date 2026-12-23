@file:OptIn(
    ExperimentalMaterial3Api::class,
    ExperimentalMaterial3ExpressiveApi::class,
)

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
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.ShortNavigationBar
import androidx.compose.material3.ShortNavigationBarItem
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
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
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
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
// Navigation / route model
// ---------------------------------------------------------------------------

enum class NavDest(val id: String, val label: String, val icon: String) {
    Home("home", "首页", "home"),
    Explore("explore", "探索", "explore"),
    Library("library", "曲库", "library_music"),
    Settings("settings", "设置", "settings"),
}

sealed interface Page {
    data object Home : Page
    data object Explore : Page
    data object Library : Page
    data object Settings : Page
    data object Search : Page
    data class Detail(val kind: String, val id: String, val title: String) : Page
    data class ExploreCategory(val browseId: String, val title: String, val params: String?) : Page
}

// ---------------------------------------------------------------------------
// Root theme + shell
// ---------------------------------------------------------------------------

@Composable
fun KordwinRoot(
    client: SidecarClient?,
    forcedDark: Boolean? = null,
    renderPage: String? = null,
) {
    val systemDark = isSystemInDarkTheme()
    var themeMode by remember {
        mutableStateOf(
            when {
                forcedDark != null -> if (forcedDark) ThemeMode.Dark else ThemeMode.Light
                renderPage != null -> ThemeMode.Light
                else -> UiPrefs.loadThemeMode()
            }
        )
    }
    val dark = resolveDark(themeMode, forcedDark, systemDark)
    val scheme = remember(dark) { KordwinThemes.scheme(dark) }
    val typography = remember { KordwinThemes.typography() }
    LaunchedEffect(themeMode, dark) {
        if (forcedDark == null && renderPage == null) {
            UiPrefs.logEvent("theme applied dark=$dark mode=${themeMode.id}")
        }
    }
    MaterialExpressiveTheme(
        colorScheme = scheme,
        motionScheme = MotionScheme.expressive(),
        typography = typography,
    ) {
        Surface(modifier = Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
            val preview = RenderHooks.preview
            if (renderPage != null && preview != null) {
                preview(renderPage, dark)
            } else {
                KordwinShell(
                    client = client,
                    themeMode = themeMode,
                    systemDark = systemDark,
                    onThemeModeChange = {
                        UiPrefs.logEvent("theme click mode=${it.id}")
                        themeMode = it
                        UiPrefs.saveThemeMode(it)
                    },
                )
            }
        }
    }
}

@Composable
private fun KordwinShell(
    client: SidecarClient?,
    themeMode: ThemeMode,
    systemDark: Boolean,
    onThemeModeChange: (ThemeMode) -> Unit,
) {
    val scope = rememberCoroutineScope()
    val connection = client?.connection?.collectAsState()?.value ?: SidecarConnection.NO_SIDECAR
    val authState = client?.authState?.collectAsState()?.value ?: "anonymous"
    val liveLibrary = client?.library?.collectAsState()?.value
    val playback = client?.playback?.collectAsState()?.value ?: PlaybackState()
    val hello = client?.hello?.collectAsState()?.value
    val notice = client?.lastNotice?.collectAsState()?.value

    val loader = remember(client) { client?.let { CoverLoader(it) } }

    var libraryLoading by remember { mutableStateOf(false) }
    var libraryError by remember { mutableStateOf<String?>(null) }
    var libraryFetched by remember { mutableStateOf(false) }

    var page by remember { mutableStateOf<Page>(Page.Library) }
    var backStack by remember { mutableStateOf<List<Page>>(emptyList()) }
    fun openPage(next: Page) {
        if (next == page) return
        backStack = backStack + page
        page = next
    }
    fun goBack() {
        val prev = backStack.lastOrNull()
        backStack = backStack.dropLast(1)
        if (prev != null) page = prev
    }

    var searchQuery by remember { mutableStateOf("") }
    var searchData by remember { mutableStateOf<SearchData?>(null) }
    var searchLoading by remember { mutableStateOf(false) }
    var searchError by remember { mutableStateOf<String?>(null) }
    var lastSearchText by remember { mutableStateOf("") }
    var searchSeq by remember { mutableStateOf(0) }
    var searchFocused by remember { mutableStateOf(false) }
    var otherTextFocused by remember { mutableStateOf(false) }
    var searchFocusTick by remember { mutableStateOf(0) }
    var helpDialogOpen by remember { mutableStateOf(false) }
    var settingsDialogOpen by remember { mutableStateOf(false) }
    var settingsDialogCloseSignal by remember { mutableStateOf(0) }
    var playbackFeedback by remember { mutableStateOf<String?>(null) }
    var lastPlaybackAction by remember { mutableStateOf<ShortcutAction?>(null) }
    var loggingIn by remember { mutableStateOf(false) }
    var loginMessage by remember { mutableStateOf<String?>(null) }

    var nowPlayingOpen by remember { mutableStateOf(false) }
    var queueSheetOpen by remember { mutableStateOf(false) }
    var queueData by remember { mutableStateOf<QueueData?>(null) }
    var queueLoading by remember { mutableStateOf(false) }
    var queueError by remember { mutableStateOf<String?>(null) }
    var lyricsData by remember { mutableStateOf<LyricsData?>(null) }
    var lyricsLoading by remember { mutableStateOf(false) }
    var lyricsForVideo by remember { mutableStateOf<String?>(null) }
    var lyricsExpanded by remember { mutableStateOf(false) }
    val nowPlayingFocus = remember { FocusRequester() }
    val searchFocus = remember { FocusRequester() }
    val rootFocus = remember { FocusRequester() }
    val focusManager = LocalFocusManager.current
    val queueSheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)

    fun playbackCommand(method: String, params: JsonObject = buildJsonObject { }, action: ShortcutAction? = null) {
        if (client == null || connection != SidecarConnection.CONNECTED) {
            playbackFeedback = "播放控制失败：服务未连接。请在设置中重连后再试。"
            lastPlaybackAction = action
            return
        }
        lastPlaybackAction = action
        scope.launch {
            runCatching { client.callAsync(method, params, 15_000) }
                .onSuccess { playbackFeedback = null }
                .onFailure { playbackFeedback = friendlyError("播放控制失败", it) }
        }
    }

    fun performShortcut(action: ShortcutAction) {
        when (action) {
            ShortcutAction.FocusSearch -> {
                nowPlayingOpen = false
                queueSheetOpen = false
                helpDialogOpen = false
                settingsDialogOpen = false
                settingsDialogCloseSignal += 1
                focusManager.clearFocus()
                searchFocusTick += 1
            }
            is ShortcutAction.CloseOverlay -> when (action.layer) {
                OverlayLayer.HelpDialog -> helpDialogOpen = false
                OverlayLayer.SettingsDialog -> {
                    settingsDialogOpen = false
                    settingsDialogCloseSignal += 1
                }
                OverlayLayer.QueueSheet -> queueSheetOpen = false
                OverlayLayer.NowPlaying -> nowPlayingOpen = false
                OverlayLayer.None -> Unit
            }
            ShortcutAction.ClearSearchAndBlur -> {
                searchQuery = ""
                searchFocused = false
                focusManager.clearFocus()
            }
            ShortcutAction.BlurText -> {
                otherTextFocused = false
                searchFocused = false
                focusManager.clearFocus()
            }
            ShortcutAction.PlayPause -> playbackCommand("playback.play_pause", action = action)
            ShortcutAction.Previous -> playbackCommand("playback.prev", action = action)
            ShortcutAction.Next -> playbackCommand("playback.next", action = action)
            ShortcutAction.Mute -> playbackCommand(
                "playback.set_muted",
                buildJsonObject { put("muted", !playback.muted) },
                action,
            )
            ShortcutAction.ShowHelp -> helpDialogOpen = true
            ShortcutAction.None -> Unit
        }
    }

    fun fetchQueue() {
        if (client == null || connection != SidecarConnection.CONNECTED) return
        queueLoading = true
        queueError = null
        scope.launch {
            try {
                val res = client.callAsync("playback.get_queue", buildJsonObject { }, 15_000)
                queueData = JsonCodec.parseQueue(res)
            } catch (e: Exception) {
                queueError = friendlyError("队列读取失败", e)
            } finally {
                queueLoading = false
            }
        }
    }

    fun fetchLyrics(videoId: String, force: Boolean = false) {
        if (client == null || connection != SidecarConnection.CONNECTED) return
        if (videoId.isBlank()) {
            lyricsData = null
            lyricsForVideo = null
            lyricsLoading = false
            return
        }
        if (!force && lyricsForVideo == videoId && (lyricsData != null || lyricsLoading)) return
        lyricsForVideo = videoId
        lyricsData = null
        lyricsLoading = true
        scope.launch {
            try {
                val res = client.callAsync("lyrics.get", buildJsonObject { put("video_id", videoId) }, 30_000)
                val currentVideo = client.playback.value.videoId
                if (!shouldApplyLyrics(videoId, currentVideo, lyricsForVideo)) return@launch
                lyricsData = JsonCodec.parseLyrics(res)
                lyricsLoading = false
            } catch (e: Exception) {
                val currentVideo = client.playback.value.videoId
                if (!shouldApplyLyrics(videoId, currentVideo, lyricsForVideo)) return@launch
                lyricsData = LyricsData(
                    videoId = videoId,
                    status = "error",
                    text = "",
                    message = friendlyError("歌词加载失败", e),
                )
                lyricsLoading = false
            }
        }
    }

    fun jumpToQueueIndex(index: Int) {
        if (client == null || connection != SidecarConnection.CONNECTED) return
        scope.launch {
            runCatching { client.callAsync("playback.jump", buildJsonObject { put("index", index) }, 15_000) }
                .onFailure { queueError = friendlyError("切换队列曲目失败", it) }
            fetchQueue()
        }
    }

    fun runSearch(text: String) {
        val q = text.trim()
        if (q.isEmpty() || client == null || connection != SidecarConnection.CONNECTED) return
        lastSearchText = q
        val seq = searchSeq + 1
        searchSeq = seq
        searchLoading = true
        searchError = null
        searchData = null
        openPage(Page.Search)
        scope.launch {
            try {
                val res = client.callAsync("search.query", buildJsonObject { put("query", q) }, 30_000)
                if (!shouldApplySearchResult(seq, searchSeq, q, searchQuery)) return@launch
                searchData = JsonCodec.parseSearch(res)
                searchError = null
            } catch (e: Exception) {
                if (!shouldApplySearchResult(seq, searchSeq, q, searchQuery)) return@launch
                searchError = friendlyError("搜索失败", e)
            } finally {
                if (shouldApplySearchResult(seq, searchSeq, q, searchQuery)) searchLoading = false
            }
        }
    }

    fun loadLibrary(showSpinner: Boolean = true) {
        if (client == null || connection != SidecarConnection.CONNECTED || libraryLoading) return
        if (showSpinner) libraryLoading = true
        libraryError = null
        scope.launch {
            try {
                val res = client.callAsync("library.get", buildJsonObject { }, 30_000)
                client.library.value = JsonCodec.parseLibrary(res)
                libraryFetched = true
            } catch (e: SidecarException) {
                if (e.code == -32001) {
                    // anonymous: show login empty state, no error toast
                    libraryError = null
                } else if (e.code == -32002) {
                    libraryError = "登录已过期，请重新登录后重试。"
                } else {
                    libraryError = friendlyError("曲库加载失败", e)
                }
            } catch (e: Exception) {
                libraryError = friendlyError("曲库加载失败", e)
            } finally {
                libraryLoading = false
            }
        }
    }

    fun startLogin() {
        if (client == null) {
            loginMessage = "登录失败：未找到服务程序。请重新安装完整包。"
            return
        }
        if (connection != SidecarConnection.CONNECTED) {
            loginMessage = "登录失败：服务未连接。请先在设置中点击重连。"
            return
        }
        if (loggingIn) return
        loggingIn = true
        loginMessage = null
        scope.launch {
            try {
                val st = client.login(300_000)
                client.authState.value = st
                loginMessage = when (st) {
                    "authenticated" -> "登录成功，正在刷新曲库。"
                    "expired" -> "登录窗口已关闭，登录已过期。请重新登录。"
                    else -> "登录窗口已关闭，尚未登录。可以再次点击登录。"
                }
                if (st == "authenticated") loadLibrary(showSpinner = false)
            } catch (e: Exception) {
                loginMessage = friendlyError("登录未完成", e)
            } finally {
                loggingIn = false
            }
        }
    }

    LaunchedEffect(connection, authState) {
        if (client == null || connection != SidecarConnection.CONNECTED) return@LaunchedEffect
        runCatching {
            val st = client.callAsync("auth.status", buildJsonObject { }, 5_000).str("state") ?: "anonymous"
            client.authState.value = st
            if (st == "authenticated" && (client.library.value == null || !libraryFetched)) {
                loadLibrary()
            } else if (st != "authenticated") {
                libraryLoading = false
            }
        }
    }

    // Keep live playback position smooth by collecting notifications; also refresh library if updated.
    LaunchedEffect(liveLibrary) {
        if (liveLibrary != null) libraryFetched = true
    }

    // Search debounce on typing (Enter/submit invokes immediately too).
    LaunchedEffect(searchQuery) {
        val q = searchQuery.trim()
        if (q.isEmpty()) {
            searchSeq += 1
            searchLoading = false
            searchError = null
            searchData = null
            lastSearchText = ""
            return@LaunchedEffect
        }
        if (q == lastSearchText) return@LaunchedEffect
        delay(SEARCH_DEBOUNCE_MS)
        if (q == searchQuery.trim() && q != lastSearchText) runSearch(q)
    }

    LaunchedEffect(nowPlayingOpen, queueSheetOpen, playback.videoId, playback.queueIndex, connection) {
        if ((nowPlayingOpen || queueSheetOpen) && connection == SidecarConnection.CONNECTED) fetchQueue()
    }

    LaunchedEffect(nowPlayingOpen, lyricsExpanded, playback.videoId, connection) {
        if (!nowPlayingOpen) return@LaunchedEffect
        val vid = playback.videoId
        if (lyricsExpanded && connection == SidecarConnection.CONNECTED && !vid.isNullOrBlank()) {
            fetchLyrics(vid, force = false)
        } else if (vid.isNullOrBlank()) {
            lyricsData = null
            lyricsForVideo = null
            lyricsLoading = false
        } else if (lyricsForVideo != vid) {
            lyricsData = null
            lyricsForVideo = null
            lyricsLoading = false
        }
    }

    LaunchedEffect(nowPlayingOpen) {
        if (nowPlayingOpen) runCatching { nowPlayingFocus.requestFocus() }
    }

    LaunchedEffect(nowPlayingOpen, queueSheetOpen, helpDialogOpen, settingsDialogOpen) {
        if (!nowPlayingOpen && !queueSheetOpen && !helpDialogOpen && !settingsDialogOpen) {
            runCatching { rootFocus.requestFocus() }
        }
    }

    val motionScheme = MaterialTheme.motionScheme
    val overlayLayer = activeOverlay(nowPlayingOpen, queueSheetOpen, settingsDialogOpen, helpDialogOpen)
    val focusKind = when {
        searchFocused -> FocusKind.Search
        otherTextFocused -> FocusKind.OtherText
        else -> FocusKind.None
    }
    fun keyFrom(key: Key): ShortcutKey = when (key) {
        Key.K -> ShortcutKey.K
        Key.Escape -> ShortcutKey.ESCAPE
        Key.Spacebar -> ShortcutKey.SPACE
        Key.DirectionLeft -> ShortcutKey.LEFT
        Key.DirectionRight -> ShortcutKey.RIGHT
        Key.M -> ShortcutKey.M
        Key.Slash -> ShortcutKey.SLASH
        else -> ShortcutKey.OTHER
    }
    BoxWithConstraints(
        modifier = Modifier.fillMaxSize().onPreviewKeyEvent { ev ->
            if (ev.type != KeyEventType.KeyDown) {
                false
            } else {
                val action = resolveShortcut(
                    key = keyFrom(ev.key),
                    ctrl = ev.isCtrlPressed,
                    shift = ev.isShiftPressed,
                    focus = focusKind,
                    overlay = overlayLayer,
                )
                if (action == ShortcutAction.None) {
                    false
                } else {
                    performShortcut(action)
                    true
                }
            }
        },
    ) {
        val wide = maxWidth >= 900.dp
        Box(modifier = Modifier.fillMaxSize()) {
            Column(modifier = Modifier.fillMaxSize()) {
                TopBar(
                    query = searchQuery,
                    onQueryChange = { searchQuery = it },
                    onSearch = { runSearch(searchQuery) },
                    connection = connection,
                    onHelp = { helpDialogOpen = true },
                    searchFocus = searchFocus,
                    focusTick = searchFocusTick,
                    onSearchFocusChanged = { searchFocused = it },
                )
                val connIssue = connection == SidecarConnection.FAILED ||
                    connection == SidecarConnection.DISCONNECTED ||
                    connection == SidecarConnection.NO_SIDECAR
                if (connIssue || !loginMessage.isNullOrBlank()) {
                    Surface(
                        color = if (connIssue || loginMessage?.contains("失败") == true || loginMessage?.contains("未连接") == true)
                            MaterialTheme.colorScheme.errorContainer else MaterialTheme.colorScheme.secondaryContainer,
                        contentColor = if (connIssue || loginMessage?.contains("失败") == true || loginMessage?.contains("未连接") == true)
                            MaterialTheme.colorScheme.onErrorContainer else MaterialTheme.colorScheme.onSecondaryContainer,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            SymbolIcon(if (connIssue) "error" else "info", size = 18.dp)
                            val bannerText = if (connIssue) {
                                (notice ?: "服务连接失败。请在设置中查看连接详情并重连。") +
                                    if (client?.failureDetail?.value != null) " · ${client.failureDetail.value}" else ""
                            } else loginMessage ?: ""
                            Text(
                                bannerText,
                                style = MaterialTheme.typography.bodySmall,
                                fontFamily = FontStore.mixed(500),
                                modifier = Modifier.weight(1f),
                                maxLines = 3,
                                overflow = TextOverflow.Ellipsis,
                            )
                            TextButton(onClick = { openPage(Page.Settings) }) {
                                Text("查看设置", fontFamily = FontStore.mixed(500))
                            }
                        }
                    }
                }
                if (!connIssue && authState == "expired") {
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
                                "登录已过期，重新登录后曲库会自动刷新。",
                                style = MaterialTheme.typography.bodySmall,
                                fontFamily = FontStore.mixed(500),
                                modifier = Modifier.weight(1f),
                            )
                            TextButton(
                                onClick = { startLogin() },
                                enabled = canStartLogin(connection, loggingIn),
                            ) {
                                Text(if (loggingIn) "等待登录…" else "重新登录", fontFamily = FontStore.mixed(500))
                            }
                        }
                    }
                }
                if (!playbackFeedback.isNullOrBlank()) {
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
                                playbackFeedback ?: "",
                                style = MaterialTheme.typography.bodySmall,
                                fontFamily = FontStore.mixed(500),
                                modifier = Modifier.weight(1f),
                                maxLines = 3,
                                overflow = TextOverflow.Ellipsis,
                            )
                            TextButton(
                                onClick = {
                                    val retry = lastPlaybackAction
                                    if (retry != null) performShortcut(retry) else playbackFeedback = null
                                },
                            ) { Text("重试", fontFamily = FontStore.mixed(500)) }
                            IconButton(onClick = { playbackFeedback = null }) {
                                SymbolIcon("close", size = 18.dp, contentDescription = "关闭播放错误提示")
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
                                val selected = when (d) {
                                    NavDest.Home -> page is Page.Home
                                    NavDest.Explore -> page is Page.Explore || page is Page.ExploreCategory
                                    NavDest.Library -> page is Page.Library || page is Page.Search || page is Page.Detail
                                    NavDest.Settings -> page is Page.Settings
                                }
                                WideNavigationRailItem(
                                    selected = selected,
                                    onClick = { openPage(defaultPage(d)) },
                                    icon = { SymbolIcon(d.icon, selected = selected) },
                                    label = { Text(d.label, fontFamily = FontStore.mixed(500)) },
                                    railExpanded = true,
                                )
                            }
                        }
                    }
                    Box(modifier = Modifier.weight(1f).fillMaxHeight()) {
                        AnimatedContent(
                            targetState = page,
                            transitionSpec = {
                                fadeIn(animationSpec = motionScheme.defaultEffectsSpec<Float>()) togetherWith
                                    fadeOut(animationSpec = motionScheme.fastEffectsSpec<Float>())
                            },
                            label = "page",
                        ) { current ->
                            when (current) {
                                Page.Home -> HomePage(
                                    client = client,
                                    connection = connection,
                                    loader = loader,
                                    onOpenDetail = { kind, id, title -> openPage(Page.Detail(kind, id, title)) },
                                    onOpenCategory = { id, title, params -> openPage(Page.ExploreCategory(id, title, params)) },
                                    onPlayTrack = { track, queue, index -> playTracks(client, scope, queue, index, source = "home", selected = track) },
                                    contentPadding = if (wide) 24.dp else 12.dp,
                                    bottomPadding = if (wide) 132.dp else 188.dp,
                                )
                                Page.Explore -> ExplorePage(
                                    client = client,
                                    connection = connection,
                                    loader = loader,
                                    onBack = ::goBack,
                                    onOpenDetail = { kind, id, title -> openPage(Page.Detail(kind, id, title)) },
                                    onOpenCategory = { id, title, params -> openPage(Page.ExploreCategory(id, title, params)) },
                                    onPlayTrack = { track, queue, index -> playTracks(client, scope, queue, index, source = "explore", selected = track) },
                                    contentPadding = if (wide) 24.dp else 12.dp,
                                    bottomPadding = if (wide) 132.dp else 188.dp,
                                )
                                is Page.ExploreCategory -> ExplorePage(
                                    client = client,
                                    connection = connection,
                                    loader = loader,
                                    category = current,
                                    onBack = ::goBack,
                                    onOpenDetail = { kind, id, title -> openPage(Page.Detail(kind, id, title)) },
                                    onOpenCategory = { id, title, params -> openPage(Page.ExploreCategory(id, title, params)) },
                                    onPlayTrack = { track, queue, index -> playTracks(client, scope, queue, index, source = "explore_category", selected = track) },
                                    contentPadding = if (wide) 24.dp else 12.dp,
                                    bottomPadding = if (wide) 132.dp else 188.dp,
                                )
                                Page.Library -> LibraryPage(
                                    client = client,
                                    connection = connection,
                                    authState = authState,
                                    library = liveLibrary,
                                    loading = libraryLoading,
                                    error = libraryError,
                                    loader = loader,
                                    onLogin = { startLogin() },
                                    onRetry = { loadLibrary() },
                                    onOpenDetail = { kind, id, title -> openPage(Page.Detail(kind, id, title)) },
                                    onPlayTracks = { tracks, index -> playTracks(client, scope, tracks, index, source = "library") },
                                    contentPadding = if (wide) 24.dp else 12.dp,
                                    bottomPadding = if (wide) 132.dp else 188.dp,
                                )
                                Page.Search -> SearchPage(
                                    query = lastSearchText,
                                    data = searchData,
                                    loading = searchLoading,
                                    error = searchError,
                                    loader = loader,
                                    onRetry = { runSearch(searchQuery) },
                                    onOpenDetail = { kind, id, title -> openPage(Page.Detail(kind, id, title)) },
                                    onPlayTracks = { tracks, index -> playTracks(client, scope, tracks, index, source = "search") },
                                    contentPadding = if (wide) 24.dp else 12.dp,
                                    bottomPadding = if (wide) 132.dp else 188.dp,
                                )
                                is Page.Detail -> DetailPage(
                                    client = client,
                                    connection = connection,
                                    page = current,
                                    loader = loader,
                                    onBack = ::goBack,
                                    onOpenDetail = { kind, id, title -> openPage(Page.Detail(kind, id, title)) },
                                    onPlayTracks = { tracks, index -> playTracks(client, scope, tracks, index, source = "detail") },
                                    contentPadding = if (wide) 24.dp else 12.dp,
                                    bottomPadding = if (wide) 132.dp else 188.dp,
                                )
                                Page.Settings -> SettingsPage(
                                    client = client,
                                    connection = connection,
                                    hello = hello,
                                    authState = authState,
                                    themeMode = themeMode,
                                    systemDark = systemDark,
                                    onThemeModeChange = onThemeModeChange,
                                    notice = notice,
                                    loggingIn = loggingIn,
                                    loginMessage = loginMessage,
                                    onLogin = { startLogin() },
                                    onReconnect = { client?.reconnect() },
                                    contentPadding = if (wide) 24.dp else 12.dp,
                                    bottomPadding = if (wide) 132.dp else 188.dp,
                                    onTextInputFocus = { otherTextFocused = it },
                                    licenseCloseSignal = settingsDialogCloseSignal,
                                    onLicenseDialogChange = { settingsDialogOpen = it },
                                )
                            }
                        }
                    }
                }
                if (!wide) {
                    ShortNavigationBar {
                        NavDest.entries.forEach { d ->
                            val selected = when (d) {
                                NavDest.Home -> page is Page.Home
                                NavDest.Explore -> page is Page.Explore || page is Page.ExploreCategory
                                NavDest.Library -> page is Page.Library || page is Page.Search || page is Page.Detail
                                NavDest.Settings -> page is Page.Settings
                            }
                            ShortNavigationBarItem(
                                selected = selected,
                                onClick = { openPage(defaultPage(d)) },
                                icon = { SymbolIcon(d.icon, selected = selected) },
                                label = { Text(d.label, fontFamily = FontStore.mixed(500)) },
                            )
                        }
                    }
                }
            }
            FloatingPlaybar(
                client = client,
                loader = loader,
                playback = playback,
                onExpand = {
                    focusManager.clearFocus()
                    searchFocused = false
                    otherTextFocused = false
                    nowPlayingOpen = true
                },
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
            AnimatedVisibility(
                visible = nowPlayingOpen,
                enter = fadeIn(animationSpec = motionScheme.defaultEffectsSpec<Float>()) +
                    scaleIn(animationSpec = motionScheme.defaultSpatialSpec<Float>(), initialScale = 0.97f),
                exit = fadeOut(animationSpec = motionScheme.fastEffectsSpec<Float>()) +
                    scaleOut(animationSpec = motionScheme.fastSpatialSpec<Float>(), targetScale = 0.98f),
                modifier = Modifier.fillMaxSize(),
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .focusRequester(nowPlayingFocus)
                        .onPreviewKeyEvent { ev ->
                            if (ev.type == KeyEventType.KeyDown && ev.key == Key.Escape) {
                                nowPlayingOpen = false
                                true
                            } else {
                                false
                            }
                        }
                        .focusable(),
                ) {
                    NowPlayingPage(
                        client = client,
                        connected = connection == SidecarConnection.CONNECTED,
                        playback = playback,
                        queue = queueData,
                        lyrics = lyricsData,
                        lyricsLoading = lyricsLoading,
                        showLyrics = lyricsExpanded,
                        onToggleLyrics = { lyricsExpanded = !lyricsExpanded },
                        onOpenQueue = {
                            queueSheetOpen = true
                            fetchQueue()
                        },
                        onRetryLyrics = {
                            playback.videoId?.takeIf { it.isNotBlank() }?.let { fetchLyrics(it, force = true) }
                        },
                        onClose = { nowPlayingOpen = false },
                        loader = loader,
                    )
                }
            }
            if (queueSheetOpen) {
                ModalBottomSheet(
                    onDismissRequest = { queueSheetOpen = false },
                    sheetState = queueSheetState,
                    containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
                ) {
                    QueueSheetContent(
                        queue = queueData,
                        currentVideoId = playback.videoId,
                        loading = queueLoading,
                        error = queueError,
                        onRetry = { fetchQueue() },
                        onJump = { jumpToQueueIndex(it) },
                        onClose = { queueSheetOpen = false },
                        loader = loader,
                    )
                }
            }
            if (helpDialogOpen) {
                ShortcutHelpDialog(onDismiss = { helpDialogOpen = false })
            }
            Box(
                modifier = Modifier
                    .size(1.dp)
                    .focusRequester(rootFocus)
                    .focusable(),
            )
        }
    }
}

private fun defaultPage(d: NavDest): Page = when (d) {
    NavDest.Home -> Page.Home
    NavDest.Explore -> Page.Explore
    NavDest.Library -> Page.Library
    NavDest.Settings -> Page.Settings
}

@Composable
fun BrandHeader() {
    Row(
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        SymbolIcon("graphic_eq", selected = true, tint = MaterialTheme.colorScheme.primary)
        Spacer(Modifier.width(8.dp))
        Column {
            Text(
                "Kordwin",
                style = MaterialTheme.typography.titleMediumEmphasized,
                fontFamily = FontStore.roboto(700),
            )
            Text(
                "音乐播放器",
                style = MaterialTheme.typography.labelSmall,
                fontFamily = FontStore.roboto(400),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
fun TopBar(
    query: String,
    onQueryChange: (String) -> Unit,
    onSearch: () -> Unit,
    connection: SidecarConnection,
    onHelp: () -> Unit,
    searchFocus: FocusRequester? = null,
    focusTick: Int = 0,
    onSearchFocusChanged: (Boolean) -> Unit = {},
) {
    var fieldValue by remember { mutableStateOf(TextFieldValue(query)) }
    LaunchedEffect(query) {
        if (fieldValue.text != query) {
            fieldValue = TextFieldValue(query, TextRange(query.length))
        }
    }
    LaunchedEffect(focusTick) {
        if (focusTick > 0 && searchFocus != null) {
            fieldValue = fieldValue.copy(selection = TextRange(0, fieldValue.text.length))
            runCatching { searchFocus.requestFocus() }
        }
    }
    Surface(color = MaterialTheme.colorScheme.surface, tonalElevation = 0.dp) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                "Kordwin",
                style = MaterialTheme.typography.headlineSmallEmphasized,
                fontFamily = FontStore.roboto(700),
                color = MaterialTheme.colorScheme.onSurface,
            )
            TextField(
                value = fieldValue,
                onValueChange = {
                    fieldValue = it
                    onQueryChange(it.text)
                },
                modifier = Modifier
                    .weight(1f)
                    .widthIn(max = 520.dp)
                    .then(if (searchFocus != null) Modifier.focusRequester(searchFocus) else Modifier)
                    .onFocusChanged { onSearchFocusChanged(it.isFocused) }
                    .accessibleLabel("搜索歌曲、专辑、艺人")
                    .onPreviewKeyEvent { ev ->
                        if (ev.type == KeyEventType.KeyDown && (ev.key == Key.Enter || ev.key == Key.NumPadEnter)) {
                            onSearch()
                            true
                        } else {
                            false
                        }
                    },
                singleLine = true,
                shape = RoundedCornerShape(50),
                textStyle = MaterialTheme.typography.bodyLarge.copy(fontFamily = FontStore.mixed(400)),
                placeholder = {
                    Text(
                        "搜索歌曲、专辑、艺人",
                        style = MaterialTheme.typography.bodyLarge,
                        fontFamily = FontStore.mixed(400),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                },
                leadingIcon = { SymbolIcon("search", size = 20.dp) },
                trailingIcon = {
                    if (query.isNotEmpty()) {
                        AppTooltip("清空搜索") {
                            IconButton(onClick = { onQueryChange("") }) {
                                SymbolIcon("close", size = 18.dp, contentDescription = "清空搜索")
                            }
                        }
                    }
                },
                colors = TextFieldDefaults.colors(
                    focusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                    unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                    disabledContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                    focusedIndicatorColor = Color.Transparent,
                    unfocusedIndicatorColor = Color.Transparent,
                    disabledIndicatorColor = Color.Transparent,
                    errorIndicatorColor = Color.Transparent,
                    cursorColor = MaterialTheme.colorScheme.primary,
                    focusedTextColor = MaterialTheme.colorScheme.onSurface,
                    unfocusedTextColor = MaterialTheme.colorScheme.onSurface,
                ),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { onSearch() }),
            )
            Spacer(Modifier.weight(0.01f))
            ConnectionChip(connection)
            AppTooltip("快捷键帮助（?）") {
                FilledTonalIconButton(
                    onClick = onHelp,
                    shapes = IconButtonDefaults.shapes(
                        shape = IconButtonDefaults.smallRoundShape,
                        pressedShape = IconButtonDefaults.smallPressedShape,
                    ),
                ) { SymbolIcon("help", size = 20.dp, contentDescription = "快捷键帮助") }
            }
        }
    }
}

@Composable
private fun ShortcutHelpDialog(onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        modifier = Modifier.onPreviewKeyEvent { ev ->
            if (ev.type == KeyEventType.KeyDown && ev.key == Key.Escape) {
                onDismiss()
                true
            } else {
                false
            }
        },
        title = {
            Text(
                "键盘快捷键",
                style = MaterialTheme.typography.titleLargeEmphasized,
                fontFamily = FontStore.mixed(700),
            )
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                shortcutHelpRows.forEach { row ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            row.keys,
                            style = MaterialTheme.typography.labelLarge.copy(
                                fontFamily = FontStore.roboto(600),
                                fontFeatureSettings = "tnum",
                            ),
                            color = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.width(92.dp),
                        )
                        Text(
                            row.description,
                            style = MaterialTheme.typography.bodyMedium,
                            fontFamily = FontStore.mixed(400),
                        )
                    }
                }
                Text(
                    "输入框聚焦时不会触发播放、切歌或帮助快捷键。",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) {
                Text("关闭", fontFamily = FontStore.mixed(500))
            }
        },
    )
}

@Composable
private fun ConnectionChip(connection: SidecarConnection) {
    val (label, icon) = when (connection) {
        SidecarConnection.CONNECTED -> "已连接" to "cloud_done"
        SidecarConnection.CONNECTING -> "连接中" to "sync"
        SidecarConnection.RESTARTING -> "重连中" to "sync_problem"
        SidecarConnection.DISCONNECTED -> "已断开" to "cloud_off"
        SidecarConnection.FAILED -> "未连接" to "error"
        SidecarConnection.NO_SIDECAR -> "未找到服务" to "error"
    }
    Surface(
        shape = RoundedCornerShape(50),
        color = if (connection == SidecarConnection.CONNECTED) {
            MaterialTheme.colorScheme.secondaryContainer
        } else {
            MaterialTheme.colorScheme.errorContainer
        },
        contentColor = if (connection == SidecarConnection.CONNECTED) {
            MaterialTheme.colorScheme.onSecondaryContainer
        } else {
            MaterialTheme.colorScheme.onErrorContainer
        },
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            SymbolIcon(icon, size = 16.dp)
            Text(label, style = MaterialTheme.typography.labelMedium, fontFamily = FontStore.mixed(500))
        }
    }
}

// ---------------------------------------------------------------------------
// Shared M3E state blocks / cards
// ---------------------------------------------------------------------------

@Composable
fun PageFrame(
    title: String,
    subtitle: String? = null,
    contentPadding: androidx.compose.ui.unit.Dp = 24.dp,
    bottomPadding: androidx.compose.ui.unit.Dp = 132.dp,
    leading: (@Composable () -> Unit)? = null,
    trailing: (@Composable () -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    Column(modifier = Modifier.fillMaxSize()) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(
                start = contentPadding, end = contentPadding, top = 8.dp, bottom = 8.dp,
            ),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (leading != null) {
                leading()
                Spacer(Modifier.width(8.dp))
            }
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    title,
                    style = MaterialTheme.typography.headlineMediumEmphasized,
                    fontFamily = FontStore.roboto(700),
                    color = MaterialTheme.colorScheme.onSurface,
                )
                if (!subtitle.isNullOrBlank()) {
                    Text(
                        subtitle,
                        style = MaterialTheme.typography.bodyMedium,
                        fontFamily = FontStore.mixed(400),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            if (trailing != null) trailing()
        }
        Box(modifier = Modifier.weight(1f).fillMaxWidth()) {
            Box(modifier = Modifier.fillMaxSize().padding(bottom = bottomPadding)) {
                content()
            }
        }
    }
}

@Composable
private fun ErrorState(
    title: String,
    message: String,
    onRetry: (() -> Unit)? = null,
) {
    Column(
        modifier = Modifier.fillMaxSize().padding(32.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        SymbolIcon("error", size = 44.dp, tint = MaterialTheme.colorScheme.error)
        Spacer(Modifier.height(10.dp))
        Text(title, style = MaterialTheme.typography.titleMediumEmphasized, fontFamily = FontStore.mixed(600))
        Spacer(Modifier.height(6.dp))
        Text(
            message,
            style = MaterialTheme.typography.bodyMedium,
            fontFamily = FontStore.mixed(400),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        if (onRetry != null) {
            Spacer(Modifier.height(12.dp))
            FilledTonalButton(onClick = onRetry, shape = RoundedCornerShape(50)) {
                SymbolIcon("refresh", size = 18.dp)
                Spacer(Modifier.width(6.dp))
                Text("重试", fontFamily = FontStore.mixed(500))
            }
        }
    }
}

@Composable
private fun LoadingState(label: String = "加载中…") {
    Column(
        modifier = Modifier.fillMaxSize(),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        LoadingIndicator(modifier = Modifier.size(48.dp))
        Spacer(Modifier.height(10.dp))
        Text(
            label,
            style = MaterialTheme.typography.bodyMedium,
            fontFamily = FontStore.mixed(400),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun EmptyState(
    icon: String,
    title: String,
    message: String,
    actionLabel: String? = null,
    onAction: (() -> Unit)? = null,
) {
    Column(
        modifier = Modifier.fillMaxSize().padding(32.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        SymbolIcon(icon, size = 44.dp, tint = MaterialTheme.colorScheme.primary)
        Spacer(Modifier.height(10.dp))
        Text(title, style = MaterialTheme.typography.titleMediumEmphasized, fontFamily = FontStore.mixed(600))
        Spacer(Modifier.height(6.dp))
        Text(
            message,
            style = MaterialTheme.typography.bodyMedium,
            fontFamily = FontStore.mixed(400),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        if (actionLabel != null && onAction != null) {
            Spacer(Modifier.height(12.dp))
            Button(onClick = onAction, shape = RoundedCornerShape(50)) {
                Text(actionLabel, fontFamily = FontStore.mixed(500))
            }
        }
    }
}

@Composable
private fun TrackRow(
    index: Int?,
    track: TrackItem,
    loader: CoverLoader?,
    onClick: () -> Unit,
) {
    Surface(
        onClick = onClick,
        modifier = Modifier.fillMaxWidth().padding(vertical = 2.dp)
            .accessibleLabel("${track.title}，${track.artist.ifBlank { track.subtitle }}"),
        shape = RoundedCornerShape(14.dp),
        color = MaterialTheme.colorScheme.surfaceContainerLow,
        tonalElevation = 0.dp,
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (index != null) {
                Text(
                    "${index + 1}",
                    style = MaterialTheme.typography.labelMedium,
                    fontFamily = FontStore.roboto(500),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.width(24.dp),
                )
            }
            CoverArt(loader, track.coverUrl, size = "w60", modifier = Modifier.size(44.dp), corner = 10.dp)
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    track.title,
                    style = MaterialTheme.typography.bodyLargeEmphasized,
                    fontFamily = FontStore.mixed(600),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    track.artist.ifBlank { track.subtitle },
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (track.durationS != null) {
                Text(
                    formatTime(track.durationS.toLong() * 1000L),
                    style = MaterialTheme.typography.labelMedium.copy(
                        fontFamily = FontStore.roboto(500),
                        fontFeatureSettings = "tnum",
                    ),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun TrackCard(
    track: TrackItem,
    loader: CoverLoader?,
    onClick: () -> Unit,
    width: androidx.compose.ui.unit.Dp = 156.dp,
) {
    Card(
        onClick = onClick,
        modifier = Modifier.width(width)
            .accessibleLabel("打开 ${track.title}，${track.subtitle.ifBlank { track.artist }}"),
        shape = RoundedCornerShape(18.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
    ) {
        Column(modifier = Modifier.padding(8.dp)) {
            CoverArt(
                loader,
                track.coverUrl,
                size = "w226",
                modifier = Modifier.fillMaxWidth().height(112.dp),
                corner = 14.dp,
            )
            Spacer(Modifier.height(8.dp))
            Text(
                track.title,
                style = MaterialTheme.typography.titleSmallEmphasized,
                fontFamily = FontStore.mixed(600),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                track.subtitle.ifBlank { track.artist },
                style = MaterialTheme.typography.bodySmall,
                fontFamily = FontStore.mixed(400),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

// ---------------------------------------------------------------------------
// Library
// ---------------------------------------------------------------------------

@Composable
fun LibraryPage(
    client: SidecarClient?,
    connection: SidecarConnection,
    authState: String,
    library: LibraryData?,
    loading: Boolean,
    error: String?,
    loader: CoverLoader?,
    onLogin: () -> Unit,
    onRetry: () -> Unit,
    onOpenDetail: (String, String, String) -> Unit,
    onPlayTracks: (List<TrackItem>, Int) -> Unit,
    contentPadding: androidx.compose.ui.unit.Dp,
    bottomPadding: androidx.compose.ui.unit.Dp,
) {
    PageFrame(
        title = "曲库",
        subtitle = when (authState) {
            "authenticated" -> "你的歌单与喜欢的歌曲"
            "expired" -> "登录已过期"
            else -> "登录后查看歌单与喜欢的歌曲"
        },
        contentPadding = contentPadding,
        bottomPadding = bottomPadding,
    ) {
        when {
            connection != SidecarConnection.CONNECTED -> ErrorState(
                title = "服务未连接",
                message = "请检查连接状态，或在设置中点击重连。",
            )
            authState != "authenticated" -> EmptyState(
                icon = "account_circle",
                title = if (authState == "expired") "登录已过期" else "登录 YouTube Music",
                message = if (authState == "expired") {
                    "登录已过期，请重新登录后刷新曲库。"
                } else {
                    "在登录窗口中完成 Google 登录，之后即可查看曲库并播放歌曲。"
                },
                actionLabel = if (authState == "expired") "重新登录" else "登录",
                onAction = onLogin,
            )
            error != null -> ErrorState(title = "曲库加载失败", message = error, onRetry = onRetry)
            loading && library == null -> LoadingState("正在加载曲库…")
            library == null -> ErrorState(
                title = "暂无曲库数据",
                message = "暂未获取到曲库内容。请点击重试。",
                onRetry = onRetry,
            )
            else -> LibraryContent(
                library = library,
                loader = loader,
                contentPadding = contentPadding,
                onOpenDetail = onOpenDetail,
                onPlayTracks = onPlayTracks,
            )
        }
    }
}

@Composable
private fun LibraryContent(
    library: LibraryData,
    loader: CoverLoader?,
    contentPadding: androidx.compose.ui.unit.Dp,
    onOpenDetail: (String, String, String) -> Unit,
    onPlayTracks: (List<TrackItem>, Int) -> Unit,
) {
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = contentPadding, vertical = 4.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        if (library.playlists.isNotEmpty()) {
            item {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        "你的歌单",
                        style = MaterialTheme.typography.titleLargeEmphasized,
                        fontFamily = FontStore.mixed(700),
                    )
                    Spacer(Modifier.width(8.dp))
                    Text(
                        "${library.playlists.size} 个",
                        style = MaterialTheme.typography.labelMedium,
                        fontFamily = FontStore.mixed(400),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            item {
                Row(
                    modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    library.playlists.forEach { pl ->
                        TrackCard(pl, loader, onClick = {
                            val id = pl.browseId ?: pl.id
                            if (id.isNotBlank()) onOpenDetail("playlist", id, pl.title)
                        })
                    }
                }
            }
        }
        if (library.likedSongs.isNotEmpty()) {
            item {
                Spacer(Modifier.height(8.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        "点赞的歌曲",
                        style = MaterialTheme.typography.titleLargeEmphasized,
                        fontFamily = FontStore.mixed(700),
                    )
                    Spacer(Modifier.width(8.dp))
                    Text(
                        "${library.likedSongs.size} 首",
                        style = MaterialTheme.typography.labelMedium,
                        fontFamily = FontStore.mixed(400),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            itemsIndexed(library.likedSongs, key = { i, t -> "liked-${t.videoId ?: i}" }) { i, t ->
                TrackRow(index = i, track = t, loader = loader, onClick = {
                    if (!t.videoId.isNullOrBlank()) onPlayTracks(library.likedSongs, i)
                })
            }
        }
        if (library.playlists.isEmpty() && library.likedSongs.isEmpty()) {
            item {
                EmptyState(
                    icon = "library_music",
                    title = "曲库为空",
                    message = "当前账号没有歌单或喜欢的歌曲。你可以在网页端添加歌单后刷新。",
                )
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Home / Explore
// ---------------------------------------------------------------------------

@Composable
private fun HomePage(
    client: SidecarClient?,
    connection: SidecarConnection,
    loader: CoverLoader?,
    onOpenDetail: (String, String, String) -> Unit,
    onOpenCategory: (String, String, String?) -> Unit,
    onPlayTrack: (TrackItem, List<TrackItem>, Int) -> Unit,
    contentPadding: androidx.compose.ui.unit.Dp,
    bottomPadding: androidx.compose.ui.unit.Dp,
) {
    var page by remember { mutableStateOf<PageData?>(null) }
    var loading by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    fun refresh() {
        if (client == null || connection != SidecarConnection.CONNECTED) return
        loading = true
        error = null
        scope.launch {
            try {
                val res = client.callAsync("home.get", buildJsonObject { }, 30_000)
                page = JsonCodec.parsePage(res)
            } catch (e: Exception) {
                error = friendlyError("首页加载失败", e)
            } finally {
                loading = false
            }
        }
    }
    LaunchedEffect(connection) { if (connection == SidecarConnection.CONNECTED && page == null && !loading) refresh() }
    PageFrame(title = "首页", subtitle = "根据你的口味挑选", contentPadding = contentPadding, bottomPadding = bottomPadding) {
        when {
            connection != SidecarConnection.CONNECTED -> ErrorState("服务未连接", "请检查连接状态，或在设置中点击重连。")
            loading && page == null -> LoadingState("正在加载推荐…")
            error != null -> ErrorState("首页加载失败", error!!, onRetry = ::refresh)
            page == null || page!!.totalItems == 0 -> EmptyState(
                icon = "home",
                title = "首页暂无推荐",
                message = "暂未获取到推荐内容。请刷新，或确认登录与代理状态。",
                actionLabel = "刷新",
                onAction = ::refresh,
            )
            else -> SectionsContent(
                page = page!!,
                loader = loader,
                contentPadding = contentPadding,
                onOpenDetail = onOpenDetail,
                onOpenCategory = onOpenCategory,
                onPlayTrack = onPlayTrack,
            )
        }
    }
}

@Composable
private fun ExplorePage(
    client: SidecarClient?,
    connection: SidecarConnection,
    loader: CoverLoader?,
    category: Page.ExploreCategory? = null,
    onBack: () -> Unit,
    onOpenDetail: (String, String, String) -> Unit,
    onOpenCategory: (String, String, String?) -> Unit,
    onPlayTrack: (TrackItem, List<TrackItem>, Int) -> Unit,
    contentPadding: androidx.compose.ui.unit.Dp,
    bottomPadding: androidx.compose.ui.unit.Dp,
) {
    val scope = rememberCoroutineScope()
    var page by remember(category ?: Page.Explore) { mutableStateOf<PageData?>(null) }
    var loading by remember(category ?: Page.Explore) { mutableStateOf(false) }
    var error by remember(category ?: Page.Explore) { mutableStateOf<String?>(null) }
    fun refresh() {
        if (client == null || connection != SidecarConnection.CONNECTED) return
        loading = true
        error = null
        scope.launch {
            try {
                val params = buildJsonObject {
                    if (category != null) {
                        put("browse_id", category.browseId)
                        if (!category.params.isNullOrBlank()) put("params", category.params)
                        put("title", category.title)
                    }
                }
                val res = client.callAsync("explore.get", params, 30_000)
                page = JsonCodec.parsePage(res)
            } catch (e: Exception) {
                error = friendlyError("探索加载失败", e)
            } finally {
                loading = false
            }
        }
    }
    LaunchedEffect(connection, category) {
        if (connection == SidecarConnection.CONNECTED && page == null && !loading) refresh()
    }
    PageFrame(
        title = category?.title ?: "探索",
        subtitle = if (category == null) "按分类、心情与流派发现音乐" else "探索分类",
        contentPadding = contentPadding,
        bottomPadding = bottomPadding,
        leading = if (category != null) {
            { AppTooltip("返回") { FilledTonalIconButton(onClick = onBack) { SymbolIcon("arrow_back", contentDescription = "返回") } } }
        } else null,
    ) {
        when {
            connection != SidecarConnection.CONNECTED -> ErrorState("服务未连接", "请检查连接状态，或在设置中点击重连。")
            loading && page == null -> LoadingState("正在加载探索内容…")
            error != null -> ErrorState("探索加载失败", error!!, onRetry = ::refresh)
            page == null || page!!.totalItems == 0 -> EmptyState(
                icon = "explore",
                title = "探索暂无内容",
                message = "暂未获取到探索内容。请点击刷新。",
                actionLabel = "刷新",
                onAction = ::refresh,
            )
            else -> SectionsContent(
                page = page!!,
                loader = loader,
                contentPadding = contentPadding,
                onOpenDetail = onOpenDetail,
                onOpenCategory = onOpenCategory,
                onPlayTrack = onPlayTrack,
            )
        }
    }
}

@Composable
fun SectionsContent(
    page: PageData,
    loader: CoverLoader?,
    contentPadding: androidx.compose.ui.unit.Dp,
    onOpenDetail: (String, String, String) -> Unit,
    onOpenCategory: (String, String, String?) -> Unit,
    onPlayTrack: (TrackItem, List<TrackItem>, Int) -> Unit,
) {
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = contentPadding, vertical = 4.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        page.sections.forEachIndexed { sIdx, sec ->
            if (sec.title.isNotBlank()) {
                item(key = "title-$sIdx") {
                    Text(
                        sec.title,
                        style = MaterialTheme.typography.titleLargeEmphasized,
                        fontFamily = FontStore.mixed(700),
                        modifier = Modifier.padding(top = 6.dp),
                    )
                }
            }
            item(key = "row-$sIdx") {
                Row(
                    modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(vertical = 2.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    sec.items.forEachIndexed { idx, item ->
                        TrackCard(item, loader, onClick = {
                            handleItemClick(item, sec.items, idx, onOpenDetail, onOpenCategory, onPlayTrack)
                        })
                    }
                }
            }
        }
    }
}

private fun handleItemClick(
    item: TrackItem,
    siblings: List<TrackItem>,
    index: Int,
    onOpenDetail: (String, String, String) -> Unit,
    onOpenCategory: (String, String, String?) -> Unit,
    onPlayTrack: (TrackItem, List<TrackItem>, Int) -> Unit,
) {
    val browse = item.browseId
    if (item.kind == "explore_category" || (browse != null && browse.startsWith("FEmusic_"))) {
        val id = browse ?: item.id
        if (id.isNotBlank()) onOpenCategory(id, item.title, item.params)
        return
    }
    when (item.kind) {
        "album", "playlist", "artist" -> {
            val id = browse ?: item.id
            if (id.isNotBlank()) onOpenDetail(item.kind, id, item.title)
        }
        else -> {
            if (!item.videoId.isNullOrBlank()) onPlayTrack(item, siblings, index)
            else if (browse != null) onOpenDetail("playlist", browse, item.title)
        }
    }
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

@Composable
fun SearchPage(
    query: String,
    data: SearchData?,
    loading: Boolean,
    error: String?,
    loader: CoverLoader?,
    onRetry: () -> Unit,
    onOpenDetail: (String, String, String) -> Unit,
    onPlayTracks: (List<TrackItem>, Int) -> Unit,
    contentPadding: androidx.compose.ui.unit.Dp,
    bottomPadding: androidx.compose.ui.unit.Dp,
) {
    PageFrame(
        title = "搜索",
        subtitle = if (query.isBlank()) "输入关键词后按回车" else "“$query” 的结果",
        contentPadding = contentPadding,
        bottomPadding = bottomPadding,
    ) {
        when {
            query.isBlank() -> EmptyState(
                icon = "search",
                title = "搜索 YouTube Music",
                message = "在顶栏输入歌曲、专辑或艺人名称，按回车开始搜索。",
            )
            loading && data == null -> LoadingState("正在搜索…")
            error != null -> ErrorState("搜索失败", error, onRetry = onRetry)
            data == null || data.isEmpty -> EmptyState(
                icon = "search_off",
                title = "没有找到结果",
                message = "没有找到与“$query”匹配的内容。换个关键词试试。",
            )
            else -> SearchContent(data, loader, contentPadding, onOpenDetail, onPlayTracks)
        }
    }
}

@Composable
private fun SearchContent(
    data: SearchData,
    loader: CoverLoader?,
    contentPadding: androidx.compose.ui.unit.Dp,
    onOpenDetail: (String, String, String) -> Unit,
    onPlayTracks: (List<TrackItem>, Int) -> Unit,
) {
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = contentPadding, vertical = 4.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        data.top?.let { top ->
            item {
                Text("热门结果", style = MaterialTheme.typography.titleLargeEmphasized, fontFamily = FontStore.mixed(700))
                Spacer(Modifier.height(4.dp))
                TrackCard(top, loader, onClick = {
                    when (top.kind) {
                        "album", "playlist", "artist" -> onOpenDetail(top.kind, top.browseId ?: top.id, top.title)
                        else -> if (!top.videoId.isNullOrBlank()) onPlayTracks(listOf(top), 0)
                    }
                }, width = 220.dp)
            }
        }
        val groups = listOf(
            "专辑" to data.albums,
            "艺人" to data.artists,
            "歌单" to data.playlists,
            "歌曲" to data.songs,
            "视频" to data.videos,
        )
        groups.forEach { (label, items) ->
            if (items.isNotEmpty()) {
                item {
                    Text(
                        "$label · ${items.size}",
                        style = MaterialTheme.typography.titleMediumEmphasized,
                        fontFamily = FontStore.mixed(700),
                        modifier = Modifier.padding(top = 8.dp),
                    )
                }
                if (label == "歌曲" || label == "视频") {
                    itemsIndexed(items, key = { i, t -> "$label-${t.videoId ?: i}" }) { i, t ->
                        TrackRow(i, t, loader, onClick = {
                            if (!t.videoId.isNullOrBlank()) onPlayTracks(items, i)
                            else t.browseId?.let { id -> onOpenDetail(t.kind.ifBlank { "playlist" }, id, t.title) }
                        })
                    }
                } else {
                    item {
                        Row(
                            modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(vertical = 2.dp),
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            items.forEach { t ->
                                TrackCard(t, loader, onClick = {
                                    val kind = t.kind.ifBlank { if (label == "专辑") "album" else if (label == "艺人") "artist" else "playlist" }
                                    val id = t.browseId ?: t.id
                                    if (id.isNotBlank()) onOpenDetail(kind, id, t.title)
                                })
                            }
                        }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Detail
// ---------------------------------------------------------------------------

@Composable
private fun DetailPage(
    client: SidecarClient?,
    connection: SidecarConnection,
    page: Page.Detail,
    loader: CoverLoader?,
    onBack: () -> Unit,
    onOpenDetail: (String, String, String) -> Unit,
    onPlayTracks: (List<TrackItem>, Int) -> Unit,
    contentPadding: androidx.compose.ui.unit.Dp,
    bottomPadding: androidx.compose.ui.unit.Dp,
) {
    val scope = rememberCoroutineScope()
    var detail by remember(page.kind, page.id) { mutableStateOf<DetailData?>(null) }
    var loading by remember(page.kind, page.id) { mutableStateOf(false) }
    var error by remember(page.kind, page.id) { mutableStateOf<String?>(null) }
    var shuffle by remember { mutableStateOf(false) }
    fun refresh() {
        if (client == null || connection != SidecarConnection.CONNECTED) return
        loading = true
        error = null
        scope.launch {
            try {
                val res = client.callAsync(
                    "detail.get",
                    buildJsonObject {
                        put("kind", page.kind)
                        put("id", page.id)
                    },
                    30_000,
                )
                detail = JsonCodec.parseDetail(res)
            } catch (e: Exception) {
                error = friendlyError("详情加载失败", e)
            } finally {
                loading = false
            }
        }
    }
    LaunchedEffect(connection, page.kind, page.id) {
        if (connection == SidecarConnection.CONNECTED && detail == null && !loading) refresh()
    }
    PageFrame(
        title = detail?.title?.ifBlank { page.title } ?: page.title,
        subtitle = detail?.subtitle?.takeIf { it.isNotBlank() },
        contentPadding = contentPadding,
        bottomPadding = bottomPadding,
        leading = { AppTooltip("返回") { FilledTonalIconButton(onClick = onBack) { SymbolIcon("arrow_back", contentDescription = "返回") } } },
    ) {
        when {
            connection != SidecarConnection.CONNECTED -> ErrorState("服务未连接", "请检查连接状态，或在设置中点击重连。")
            loading && detail == null -> LoadingState("正在加载详情…")
            error != null -> ErrorState("详情加载失败", error!!, onRetry = ::refresh)
            detail == null -> ErrorState("暂无详情内容", "暂未获取到该条目。请点击重试。", onRetry = ::refresh)
            else -> DetailContent(
                detail = detail!!,
                loader = loader,
                contentPadding = contentPadding,
                onOpenDetail = onOpenDetail,
                onPlayTracks = onPlayTracks,
            )
        }
    }
}


@Composable
fun DetailContent(
    detail: DetailData,
    loader: CoverLoader?,
    contentPadding: androidx.compose.ui.unit.Dp,
    onOpenDetail: (String, String, String) -> Unit,
    onPlayTracks: (List<TrackItem>, Int) -> Unit,
) {
    val d = detail
    val playable = d.tracks.filter { !it.videoId.isNullOrBlank() }
    var shuffle by remember { mutableStateOf(false) }
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = contentPadding, vertical = 4.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        item {
            Row(
                modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                CoverArt(loader, d.coverUrl, size = "w226", modifier = Modifier.size(164.dp), corner = 22.dp)
                Column(modifier = Modifier.weight(1f)) {
                    val meta = buildList {
                        if (d.trackCount > 0) add("${d.trackCount} 首")
                    }.joinToString(" · ")
                    if (meta.isNotBlank()) {
                        Text(
                            meta,
                            style = MaterialTheme.typography.labelMedium,
                            fontFamily = FontStore.roboto(500),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Spacer(Modifier.height(12.dp))
                    SplitButtonLayout(
                        leadingButton = {
                            SplitButtonDefaults.LeadingButton(
                                onClick = {
                                    if (playable.isNotEmpty()) {
                                        val start = if (shuffle) playable.indices.random() else 0
                                        onPlayTracks(playable, start)
                                    }
                                },
                                enabled = playable.isNotEmpty(),
                            ) {
                                SymbolIcon(if (shuffle) "shuffle" else "play_arrow", size = 20.dp)
                                Spacer(Modifier.width(6.dp))
                                Text(if (shuffle) "随机播放" else "播放全部", fontFamily = FontStore.mixed(500))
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
                }
            }
        }
        if (d.description != null) {
            item {
                Text(
                    d.description,
                    style = MaterialTheme.typography.bodyMedium,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(bottom = 6.dp),
                )
            }
        }
        if (playable.isNotEmpty()) {
            item {
                Text(
                    "曲目 · ${playable.size}",
                    style = MaterialTheme.typography.titleLargeEmphasized,
                    fontFamily = FontStore.mixed(700),
                )
            }
            itemsIndexed(playable, key = { i, t -> "${t.videoId ?: i}-$i" }) { i, t ->
                TrackRow(i, t, loader, onClick = { onPlayTracks(playable, i) })
            }
        } else {
            item {
                EmptyState(
                    icon = "music_off",
                    title = "暂无可播放曲目",
                    message = "该条目暂无可播放的歌曲。返回后可以试试其他条目。",
                )
            }
        }
        for ((label, list) in listOf("专辑" to d.albums, "单曲" to d.singles, "歌单" to d.playlists)) {
            if (list.isNotEmpty()) {
                item {
                    Text(label, style = MaterialTheme.typography.titleLargeEmphasized, fontFamily = FontStore.mixed(700))
                    Spacer(Modifier.height(4.dp))
                    Row(
                        modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        list.forEach { item ->
                            TrackCard(item, loader, onClick = {
                                val kind = item.kind.takeIf { it != "unknown" } ?: run {
                                    when { label == "专辑" -> "album"; label == "歌单" -> "playlist"; else -> "artist" }
                                }
                                val id = item.browseId ?: item.id
                                if (id.isNotBlank()) onOpenDetail(kind, id, item.title)
                            })
                        }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

/** Official M3 single-choice segmented row with direct onClick selection. */
@Composable
private fun ChoiceSegmentedRow(
    options: List<Pair<String, String>>,
    selected: String,
    onSelect: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    SingleChoiceSegmentedButtonRow(modifier = modifier) {
        options.forEachIndexed { index, (value, label) ->
            SegmentedButton(
                selected = selected == value,
                onClick = { onSelect(value) },
                shape = SegmentedButtonDefaults.itemShape(index = index, count = options.size),
                label = {
                    Text(
                        label,
                        fontFamily = FontStore.mixed(500),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                },
            )
        }
    }
}

@Composable
fun SettingsPage(
    client: SidecarClient?,
    connection: SidecarConnection,
    hello: HelloInfo?,
    authState: String,
    themeMode: ThemeMode,
    systemDark: Boolean,
    onThemeModeChange: (ThemeMode) -> Unit,
    notice: String?,
    loggingIn: Boolean,
    loginMessage: String?,
    onLogin: () -> Unit,
    onReconnect: () -> Unit,
    contentPadding: androidx.compose.ui.unit.Dp,
    bottomPadding: androidx.compose.ui.unit.Dp,
    previewProxy: ProxyData? = null,
    onTextInputFocus: (Boolean) -> Unit = {},
    licenseCloseSignal: Int = 0,
    onLicenseDialogChange: (Boolean) -> Unit = {},
) {
    val dark = resolveDark(themeMode, null, systemDark)
    val scope = rememberCoroutineScope()
    val failureDetail = client?.failureDetail?.collectAsState()?.value
    val lastExit = client?.lastExitCode?.collectAsState()?.value
    val stderrTail = client?.stderrTail?.collectAsState()?.value
    val exePath = client?.exePath?.collectAsState()?.value
    val cmpLogPath = hello?.cmpUiLog?.takeIf { it.isNotBlank() }
        ?: client?.cmpLogPath?.toString() ?: "—"
    val stderrLogPath = hello?.sidecarStderrLog?.takeIf { it.isNotBlank() }
        ?: client?.stderrLogPath?.toString() ?: "—"
    val logsDir = hello?.logsDir?.takeIf { it.isNotBlank() }
        ?: client?.logsDir?.toString() ?: dataDirFallback(hello, client)
    val dataDir = hello?.dataDir?.takeIf { it.isNotBlank() }
        ?: client?.dataDir?.toString() ?: "—"

    val failDetailText = failureDetail
    val stderrTailText = stderrTail
    val noticeText = notice
    var backendActionMsg by remember { mutableStateOf<String?>(null) }
    var proxy by remember { mutableStateOf<ProxyData?>(previewProxy) }
    var proxyLoading by remember { mutableStateOf(false) }
    var proxyLoadError by remember { mutableStateOf<String?>(null) }
    var proxyMode by remember { mutableStateOf(normalizeProxyMode(previewProxy?.mode, previewProxy?.displayMode)) }
    var proxyScheme by remember { mutableStateOf(previewProxy?.scheme ?: "socks5") }
    var proxyHost by remember { mutableStateOf(previewProxy?.host ?: "") }
    var proxyPort by remember { mutableStateOf(previewProxy?.port?.toString() ?: "1080") }
    var proxyUsername by remember { mutableStateOf(previewProxy?.username ?: "") }
    var proxyPassword by remember { mutableStateOf("") }
    var proxyAuthOn by remember { mutableStateOf(previewProxy?.authOn ?: false) }
    var proxyRules by remember { mutableStateOf<List<ProxyRule>>(previewProxy?.rules ?: emptyList()) }
    var rulesEnabled by remember { mutableStateOf(!previewProxy?.rules.isNullOrEmpty()) }
    var ruleInput by remember { mutableStateOf("") }
    var ruleAction by remember { mutableStateOf("proxy") }
    var proxyBusy by remember { mutableStateOf(false) }
    var proxyMsg by remember { mutableStateOf<String?>(null) }
    var proxyTestMsg by remember { mutableStateOf<String?>(null) }
    var diagBusy by remember { mutableStateOf(false) }
    var diagPath by remember { mutableStateOf<String?>(null) }
    var diagMsg by remember { mutableStateOf<String?>(null) }
    var diagDir by remember { mutableStateOf<String?>(null) }
    var licenseView by remember { mutableStateOf<Pair<LicenseEntry, String>?>(null) }

    LaunchedEffect(licenseView != null) {
        onLicenseDialogChange(licenseView != null)
    }
    LaunchedEffect(licenseCloseSignal) {
        if (licenseCloseSignal > 0 && licenseView != null) licenseView = null
    }
    DisposableEffect(Unit) {
        onDispose { onLicenseDialogChange(false) }
    }

    fun syncProxyForm(p: ProxyData) {
        proxy = p
        proxyMode = normalizeProxyMode(p.mode, p.displayMode)
        proxyScheme = p.scheme
        proxyHost = p.host
        proxyPort = p.port?.toString() ?: ""
        proxyUsername = p.username
        proxyPassword = ""
        proxyAuthOn = p.authOn
        proxyRules = p.rules
        rulesEnabled = p.rules.isNotEmpty()
    }

    fun loadProxy() {
        if (client == null || connection != SidecarConnection.CONNECTED) return
        proxyLoading = true
        proxyLoadError = null
        scope.launch {
            try {
                val res = client.callAsync("proxy.get", buildJsonObject { }, 8_000)
                syncProxyForm(JsonCodec.parseProxy(res))
            } catch (e: Exception) {
                proxyLoadError = friendlyError("读取网络与代理设置失败", e)
            } finally {
                proxyLoading = false
            }
        }
    }

    fun exportDiag(dir: String?) {
        if (client == null || connection != SidecarConnection.CONNECTED) {
            diagMsg = "服务未连接，暂时无法导出诊断包。请先重连。"
            return
        }
        diagBusy = true
        diagMsg = null
        scope.launch {
            try {
                val params = buildJsonObject {
                    if (!dir.isNullOrBlank()) put("dir", dir)
                }
                val res = client.callAsync("diag.export", params, 30_000)
                val zip = res.str("zip_path") ?: ""
                diagPath = zip
                diagMsg = "诊断包已导出：$zip"
            } catch (e: Exception) {
                diagMsg = friendlyError("导出诊断包失败", e)
            } finally {
                diagBusy = false
            }
        }
    }

    LaunchedEffect(connection, client) {
        if (connection == SidecarConnection.CONNECTED && client != null) loadProxy()
    }

    PageFrame(
        title = "设置",
        subtitle = "调整外观、账号与连接方式",
        contentPadding = contentPadding,
        bottomPadding = bottomPadding,
    ) {
        Column(
            modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState())
                .padding(horizontal = contentPadding),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            SettingsCard("外观") {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    SymbolIcon(
                        when (themeMode) {
                            ThemeMode.Light -> "light_mode"
                            ThemeMode.Dark -> "dark_mode"
                            ThemeMode.System -> "brightness_auto"
                        },
                        tint = MaterialTheme.colorScheme.primary,
                    )
                    Column(modifier = Modifier.weight(1f)) {
                        Text("主题模式", style = MaterialTheme.typography.titleMediumEmphasized, fontFamily = FontStore.mixed(600))
                        Text(
                            "切换后立即生效，并保存到本机偏好。",
                            style = MaterialTheme.typography.bodySmall,
                            fontFamily = FontStore.mixed(400),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Spacer(Modifier.height(8.dp))
                ChoiceSegmentedRow(
                    options = ThemeMode.entries.map { it.id to it.label },
                    selected = themeMode.id,
                    onSelect = { id ->
                        val mode = ThemeMode.parse(id)
                        if (themeMode != mode) onThemeModeChange(mode)
                    },
                    modifier = Modifier.fillMaxWidth(),
                )
            }

            SettingsCard("账号与登录") {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    SymbolIcon(
                        if (authState == "authenticated") "verified_user" else "account_circle",
                        tint = if (authState == "authenticated") MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            when (authState) {
                                "authenticated" -> "已登录"
                                "expired" -> "登录已过期"
                                else -> "未登录"
                            },
                            style = MaterialTheme.typography.titleMediumEmphasized,
                            fontFamily = FontStore.mixed(600),
                        )
                        Text(
                            when (authState) {
                                "authenticated" -> "已连接到你的 YouTube Music 账号。"
                                "expired" -> "登录已过期，请重新登录。"
                                else -> "登录后可查看歌单、喜欢的歌曲和推荐内容。"
                            },
                            style = MaterialTheme.typography.bodySmall,
                            fontFamily = FontStore.mixed(400),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    if (authState != "authenticated") {
                        FilledTonalButton(
                            onClick = onLogin,
                            enabled = canStartLogin(connection, loggingIn),
                            shape = RoundedCornerShape(50),
                        ) {
                            if (loggingIn) {
                                LoadingIndicator(modifier = Modifier.size(18.dp))
                            } else {
                                SymbolIcon("login", size = 18.dp)
                            }
                            Spacer(Modifier.width(6.dp))
                            Text(
                                when {
                                    loggingIn -> "登录中…"
                                    connection != SidecarConnection.CONNECTED -> "连接后可登录"
                                    authState == "expired" -> "重新登录"
                                    else -> "登录"
                                },
                                fontFamily = FontStore.mixed(500),
                            )
                        }
                    }
                }
                if (connection != SidecarConnection.CONNECTED) {
                    Spacer(Modifier.height(6.dp))
                    Text(
                        "服务未连接，暂时无法登录。请在下方“诊断与连接”中重连。",
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontStore.mixed(400),
                        color = MaterialTheme.colorScheme.error,
                    )
                }
                if (!loginMessage.isNullOrBlank()) {
                    Spacer(Modifier.height(6.dp))
                    Text(
                        loginMessage,
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontStore.mixed(500),
                        color = if (loginMessage.contains("失败") || loginMessage.contains("未完成") ||
                            loginMessage.contains("未连接") || loginMessage.contains("过期") ||
                            loginMessage.contains("尚未登录")
                        ) {
                            MaterialTheme.colorScheme.error
                        } else {
                            MaterialTheme.colorScheme.primary
                        },
                    )
                }
            }

            SettingsCard("网络与代理") {
                val pxy = proxy
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    SymbolIcon("lan", tint = MaterialTheme.colorScheme.primary)
                    val statusText = when {
                        pxy == null -> "正在读取网络设置…"
                        pxy.relayReady -> "网络设置已生效"
                        pxy.mode == "manual" -> "代理尚未就绪，请保存后重试"
                        else -> "未使用本地代理"
                    }
                    Text(
                        statusText,
                        style = MaterialTheme.typography.titleSmallEmphasized,
                        fontFamily = FontStore.mixed(600),
                        modifier = Modifier.weight(1f),
                    )
                    if (proxyLoading) LoadingIndicator(modifier = Modifier.size(22.dp))
                }
                val loadErrText = proxyLoadError
                if (loadErrText != null) {
                    Spacer(Modifier.height(8.dp))
                    Text(loadErrText, style = MaterialTheme.typography.bodySmall, fontFamily = FontStore.mixed(400), color = MaterialTheme.colorScheme.error)
                    Spacer(Modifier.height(6.dp))
                    OutlinedButton(onClick = { loadProxy() }, shape = RoundedCornerShape(50), enabled = connection == SidecarConnection.CONNECTED) {
                        Text("重试读取", fontFamily = FontStore.mixed(500))
                    }
                } else if (pxy != null) {
                    Spacer(Modifier.height(8.dp))
                    Text("连接方式", style = MaterialTheme.typography.bodySmall, fontFamily = FontStore.mixed(500))
                    Spacer(Modifier.height(6.dp))
                    ChoiceSegmentedRow(
                        options = proxyModeOptions().map { it.value to it.label },
                        selected = proxyMode,
                        onSelect = { proxyMode = it; proxyMsg = null },
                        modifier = Modifier.fillMaxWidth(),
                    )
                    if (proxyMode == "manual") {
                        Spacer(Modifier.height(10.dp))
                        ChoiceSegmentedRow(
                            options = listOf("socks5" to "SOCKS5", "http" to "HTTP", "https" to "HTTPS"),
                            selected = proxyScheme,
                            onSelect = { proxyScheme = it; proxyMsg = null },
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Spacer(Modifier.height(8.dp))
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            OutlinedTextField(
                                value = proxyHost,
                                onValueChange = { proxyHost = it; proxyMsg = null },
                                label = { Text("代理地址", fontFamily = FontStore.mixed(400)) },
                                singleLine = true,
                                modifier = Modifier.weight(1f).onFocusChanged { onTextInputFocus(it.isFocused) },
                            )
                            OutlinedTextField(
                                value = proxyPort,
                                onValueChange = { proxyPort = it.filter(Char::isDigit).take(5); proxyMsg = null },
                                label = { Text("端口", fontFamily = FontStore.mixed(400)) },
                                singleLine = true,
                                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                                modifier = Modifier.width(112.dp).onFocusChanged { onTextInputFocus(it.isFocused) },
                            )
                        }
                        Spacer(Modifier.height(8.dp))
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            Switch(
                                checked = proxyAuthOn,
                                onCheckedChange = { proxyAuthOn = it; proxyMsg = null },
                                modifier = Modifier.accessibleLabel("使用代理认证"),
                            )
                            Text("使用代理认证", style = MaterialTheme.typography.bodyMedium, fontFamily = FontStore.mixed(500))
                            if (pxy.hasPassword) {
                                Text(
                                    "已保存密码",
                                    style = MaterialTheme.typography.bodySmall,
                                    fontFamily = FontStore.mixed(400),
                                    color = MaterialTheme.colorScheme.primary,
                                )
                            }
                        }
                        if (proxyAuthOn) {
                            Spacer(Modifier.height(6.dp))
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                OutlinedTextField(
                                    value = proxyUsername,
                                    onValueChange = { proxyUsername = it; proxyMsg = null },
                                    label = { Text("用户名", fontFamily = FontStore.mixed(400)) },
                                    singleLine = true,
                                    modifier = Modifier.weight(1f).onFocusChanged { onTextInputFocus(it.isFocused) },
                                )
                                OutlinedTextField(
                                    value = proxyPassword,
                                    onValueChange = { proxyPassword = it; proxyMsg = null },
                                    label = { Text(if (pxy.hasPassword) "密码（留空不修改）" else "密码", fontFamily = FontStore.mixed(400)) },
                                    singleLine = true,
                                    visualTransformation = PasswordVisualTransformation(),
                                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                                    modifier = Modifier.weight(1f).onFocusChanged { onTextInputFocus(it.isFocused) },
                                )
                            }
                        }
                    }
                    Spacer(Modifier.height(10.dp))
                    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
                    Spacer(Modifier.height(10.dp))
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                "分流规则",
                                style = MaterialTheme.typography.titleMediumEmphasized,
                                fontFamily = FontStore.mixed(600),
                            )
                            Text(
                                "启用后，在所选连接方式的基础上按规则分流。",
                                style = MaterialTheme.typography.bodySmall,
                                fontFamily = FontStore.mixed(400),
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = rulesEnabled,
                            onCheckedChange = { rulesEnabled = it; proxyMsg = null },
                            modifier = Modifier.accessibleLabel("启用分流规则"),
                        )
                    }
                    Spacer(Modifier.height(6.dp))
                    if (proxyRules.isEmpty()) {
                        Text(
                            if (rulesEnabled) "暂无规则，请在下方添加。" else "暂无规则。",
                            style = MaterialTheme.typography.bodySmall,
                            fontFamily = FontStore.mixed(400),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    } else {
                        if (!rulesEnabled) {
                            Text(
                                "分流规则已关闭，保存后将清空规则。",
                                style = MaterialTheme.typography.bodySmall,
                                fontFamily = FontStore.mixed(400),
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        proxyRules.forEachIndexed { idx, rule ->
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                Text(
                                    rule.pattern,
                                    style = MaterialTheme.typography.bodyMedium,
                                    fontFamily = FontStore.mixed(400),
                                    modifier = Modifier.weight(1f),
                                )
                                Text(
                                    if (rule.action == "direct") "直连" else "走代理",
                                    style = MaterialTheme.typography.bodySmall,
                                    fontFamily = FontStore.mixed(500),
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                                TextButton(onClick = { proxyRules = proxyRules.filterIndexed { i, _ -> i != idx }; proxyMsg = null }) {
                                    Text("删除", fontFamily = FontStore.mixed(500))
                                }
                            }
                        }
                    }
                    Spacer(Modifier.height(4.dp))
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedTextField(
                            value = ruleInput,
                            onValueChange = { ruleInput = it },
                            label = { Text("域名规则（如 *.example.com）", fontFamily = FontStore.mixed(400)) },
                            singleLine = true,
                            modifier = Modifier.weight(1f).onFocusChanged { onTextInputFocus(it.isFocused) },
                        )
                        FilledTonalButton(
                            onClick = {
                                val pat = ruleInput.trim()
                                if (pat.isNotEmpty()) {
                                    proxyRules = proxyRules + ProxyRule(pat, ruleAction)
                                    ruleInput = ""
                                    rulesEnabled = true
                                    proxyMsg = null
                                }
                            },
                            enabled = ruleInput.isNotBlank(),
                            shape = RoundedCornerShape(50),
                        ) { Text("添加", fontFamily = FontStore.mixed(500)) }
                    }
                    Spacer(Modifier.height(6.dp))
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(
                            "命中后",
                            style = MaterialTheme.typography.bodySmall,
                            fontFamily = FontStore.mixed(400),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        ChoiceSegmentedRow(
                            options = listOf("proxy" to "走代理", "direct" to "直连"),
                            selected = ruleAction,
                            onSelect = { ruleAction = it },
                        )
                    }
                    Spacer(Modifier.height(10.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                        Button(
                            onClick = {
                                if (client == null || connection != SidecarConnection.CONNECTED) return@Button
                                val portNum = proxyPort.trim().toIntOrNull()
                                val validation = proxySaveValidationError(proxyMode, proxyHost.trim(), portNum)
                                if (validation != null) {
                                    proxyMsg = validation
                                    return@Button
                                }
                                proxyBusy = true
                                proxyMsg = null
                                proxyTestMsg = null
                                scope.launch {
                                    try {
                                        val params = buildJsonObject {
                                            put("mode", proxyMode)
                                            if (proxyMode == "manual") {
                                                put("scheme", proxyScheme)
                                                put("host", proxyHost.trim())
                                                if (portNum != null) put("port", portNum)
                                                put("username", proxyUsername.trim())
                                                if (proxyAuthOn && proxyPassword.isNotEmpty()) put("password", proxyPassword)
                                                put("auth_on", proxyAuthOn)
                                            }
                                            putJsonArray("rules") {
                                                savedProxyRules(rulesEnabled, proxyRules).forEach { r ->
                                                    addJsonObject {
                                                        put("pattern", r.pattern)
                                                        put("action", r.action)
                                                    }
                                                }
                                            }
                                        }
                                        val res = client.callAsync("proxy.set", params, 20_000)
                                        val p = JsonCodec.parseProxy(res)
                                        syncProxyForm(p)
                                        proxyMsg = if (p.relayReady) "已保存并生效" else "已保存"
                                    } catch (e: Exception) {
                                        proxyMsg = friendlyError("保存网络与代理设置失败", e)
                                    } finally {
                                        proxyBusy = false
                                    }
                                }
                            },
                            enabled = !proxyBusy && connection == SidecarConnection.CONNECTED,
                            shape = RoundedCornerShape(50),
                        ) {
                            if (proxyBusy) LoadingIndicator(modifier = Modifier.size(18.dp)) else SymbolIcon("save", size = 18.dp)
                            Spacer(Modifier.width(6.dp))
                            Text("保存并应用", fontFamily = FontStore.mixed(500))
                        }
                        OutlinedButton(
                            onClick = {
                                if (client == null || connection != SidecarConnection.CONNECTED) return@OutlinedButton
                                proxyBusy = true
                                proxyTestMsg = null
                                scope.launch {
                                    try {
                                        val res = client.callAsync("proxy.test", buildJsonObject { }, 30_000)
                                        val t = JsonCodec.parseProxyTest(res)
                                        val okCount = t.targets.count { it.ok }
                                        proxyTestMsg = "连接测试：${if (t.ok) "全部通过" else "部分失败"}（$okCount/${t.targets.size}，${t.elapsedMs}ms）" +
                                            t.targets.joinToString("") { x ->
                                                val status = x.httpStatus?.let { "，状态$it" } ?: ""
                                                "\n· ${x.name}：${if (x.ok) "通过" else "失败"}（${x.totalMs}ms$status）" +
                                                    if (!x.ok) " ${x.reason} ${x.suggestion}".trimEnd() else ""
                                            }
                                    } catch (e: Exception) {
                                        proxyTestMsg = friendlyError("连接测试失败", e)
                                    } finally {
                                        proxyBusy = false
                                    }
                                }
                            },
                            enabled = !proxyBusy && connection == SidecarConnection.CONNECTED,
                            shape = RoundedCornerShape(50),
                        ) {
                            SymbolIcon("network_check", size = 18.dp)
                            Spacer(Modifier.width(6.dp))
                            Text("测试连接", fontFamily = FontStore.mixed(500))
                        }
                    }
                    val pMsg = proxyMsg
                    if (!pMsg.isNullOrBlank()) {
                        Spacer(Modifier.height(6.dp))
                        Text(
                            pMsg,
                            style = MaterialTheme.typography.bodySmall,
                            fontFamily = FontStore.mixed(500),
                            color = if (pMsg.contains("失败")) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary,
                        )
                    }
                    val pTestMsg = proxyTestMsg
                    if (!pTestMsg.isNullOrBlank()) {
                        Spacer(Modifier.height(6.dp))
                        Text(
                            pTestMsg,
                            style = MaterialTheme.typography.bodySmall,
                            fontFamily = FontStore.mixed(400),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }

            SettingsCard("诊断与连接") {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    ConnectionChip(connection)
                    Text(
                        when (connection) {
                            SidecarConnection.CONNECTED -> "服务已连接"
                            SidecarConnection.CONNECTING -> "正在连接服务…"
                            SidecarConnection.RESTARTING -> "连接已断开，正在重连…"
                            SidecarConnection.DISCONNECTED -> "服务已断开"
                            SidecarConnection.FAILED -> "服务连接失败"
                            SidecarConnection.NO_SIDECAR -> "未找到服务程序"
                        },
                        style = MaterialTheme.typography.bodyMedium,
                        fontFamily = FontStore.mixed(400),
                        modifier = Modifier.weight(1f),
                    )
                    OutlinedButton(onClick = { backendActionMsg = null; onReconnect() }, shape = RoundedCornerShape(50)) {
                        SymbolIcon("refresh", size = 18.dp)
                        Spacer(Modifier.width(6.dp))
                        Text("重连", fontFamily = FontStore.mixed(500))
                    }
                }
                if (!noticeText.isNullOrBlank()) {
                    Spacer(Modifier.height(6.dp))
                    Text(noticeText, style = MaterialTheme.typography.bodySmall, fontFamily = FontStore.mixed(600), color = MaterialTheme.colorScheme.error)
                }
                if (!failDetailText.isNullOrBlank()) {
                    Spacer(Modifier.height(8.dp))
                    Surface(
                        color = MaterialTheme.colorScheme.surfaceContainerHighest,
                        shape = RoundedCornerShape(12.dp),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(modifier = Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Text("连接详情", style = MaterialTheme.typography.labelLarge, fontFamily = FontStore.mixed(600), color = MaterialTheme.colorScheme.error)
                            Text(
                                failDetailText,
                                style = MaterialTheme.typography.bodySmall,
                                fontFamily = FontStore.mixed(400),
                            )
                            if (lastExit != null) {
                                Text(
                                    "退出码：$lastExit",
                                    style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontStore.roboto(500), fontFeatureSettings = "tnum"),
                                )
                            }
                        }
                    }
                }
                Spacer(Modifier.height(8.dp))
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
                Spacer(Modifier.height(8.dp))
                Text(
                    "服务程序：${exePath ?: "—"}",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    "应用日志：$cmpLogPath",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    "服务日志：$stderrLogPath",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    "日志目录：$logsDir",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (!stderrTailText.isNullOrBlank()) {
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "最近错误：$stderrTailText",
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontStore.mixed(400),
                        color = MaterialTheme.colorScheme.error,
                    )
                }
                Spacer(Modifier.height(8.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    OutlinedButton(
                        onClick = {
                            copyTextToClipboard(cmpLogPath)
                            backendActionMsg = "已复制日志路径：$cmpLogPath"
                        },
                        shape = RoundedCornerShape(50),
                    ) {
                        SymbolIcon("content_copy", size = 18.dp)
                        Spacer(Modifier.width(6.dp))
                        Text("复制日志路径", fontFamily = FontStore.mixed(500))
                    }
                    OutlinedButton(
                        onClick = {
                            scope.launch {
                                backendActionMsg = openFolderForPath(client, logsDir)
                            }
                        },
                        shape = RoundedCornerShape(50),
                    ) {
                        SymbolIcon("folder_open", size = 18.dp)
                        Spacer(Modifier.width(6.dp))
                        Text("打开日志文件夹", fontFamily = FontStore.mixed(500))
                    }
                }
                val bMsg = backendActionMsg
                if (!bMsg.isNullOrBlank()) {
                    Spacer(Modifier.height(4.dp))
                    Text(
                        bMsg,
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontStore.mixed(400),
                        color = if (bMsg.contains("失败")) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary,
                    )
                }
                Spacer(Modifier.height(10.dp))
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
                Spacer(Modifier.height(10.dp))
                Text(
                    "诊断包",
                    style = MaterialTheme.typography.titleMediumEmphasized,
                    fontFamily = FontStore.mixed(600),
                )
                Spacer(Modifier.height(4.dp))
                Text(
                    "导出包含已脱敏日志与系统信息的压缩包，不包含账号凭据、密码或代理地址。",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(8.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                    Button(
                        onClick = { exportDiag(null) },
                        enabled = !diagBusy,
                        shape = RoundedCornerShape(50),
                    ) {
                        if (diagBusy) LoadingIndicator(modifier = Modifier.size(18.dp)) else SymbolIcon("clinical_notes", size = 18.dp)
                        Spacer(Modifier.width(6.dp))
                        Text("导出诊断包", fontFamily = FontStore.mixed(500))
                    }
                    OutlinedButton(
                        onClick = {
                            if (diagBusy) return@OutlinedButton
                            scope.launch {
                                val startDir = diagDir ?: dataDir.takeIf { it != "—" }
                                val chosen = withContext(Dispatchers.IO) {
                                    FileDialogs.chooseDirectory(
                                        title = "选择诊断包保存目录",
                                        initialDir = startDir,
                                    )
                                }
                                if (!chosen.isNullOrBlank()) {
                                    diagDir = chosen
                                    exportDiag(chosen)
                                }
                            }
                        },
                        enabled = !diagBusy,
                        shape = RoundedCornerShape(50),
                    ) {
                        SymbolIcon("folder", size = 18.dp)
                        Spacer(Modifier.width(6.dp))
                        Text("选择目录并导出…", fontFamily = FontStore.mixed(500))
                    }
                }
                if (!diagPath.isNullOrBlank()) {
                    Spacer(Modifier.height(6.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                        OutlinedButton(
                            onClick = { copyTextToClipboard(diagPath ?: ""); diagMsg = "已复制路径：$diagPath" },
                            shape = RoundedCornerShape(50),
                        ) { Text("复制路径", fontFamily = FontStore.mixed(500)) }
                        OutlinedButton(
                            onClick = {
                                scope.launch {
                                    diagMsg = openFolderForPath(client, diagPath ?: "")
                                }
                            },
                            shape = RoundedCornerShape(50),
                        ) { Text("打开所在文件夹", fontFamily = FontStore.mixed(500)) }
                    }
                }
                if (!diagDir.isNullOrBlank()) {
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "上次保存位置：$diagDir",
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontStore.mixed(400),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                val dMsg = diagMsg
                if (!dMsg.isNullOrBlank()) {
                    Spacer(Modifier.height(6.dp))
                    Text(
                        dMsg,
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontStore.mixed(400),
                        color = if (dMsg.contains("失败")) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            SettingsCard("关于 Kordwin") {
                val version = hello?.appVersion?.takeIf { it.isNotBlank() } ?: BuildInfo.APP_VERSION
                val stage = hello?.stage?.takeIf { it.isNotBlank() } ?: BuildInfo.STAGE
                val buildId = hello?.buildId?.takeIf { it.isNotBlank() } ?: BuildInfo.BUILD_ID
                Text(
                    "Kordwin v$version",
                    style = MaterialTheme.typography.titleLargeEmphasized,
                    fontFamily = FontStore.roboto(700),
                )
                Spacer(Modifier.height(4.dp))
                Text(
                    "构建：$stage · $buildId",
                    style = MaterialTheme.typography.bodyMedium.copy(
                        fontFamily = FontStore.roboto(500),
                        fontFeatureSettings = "tnum",
                    ),
                )
                Spacer(Modifier.height(4.dp))
                Text(
                    "数据目录：$dataDir",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    "日志目录：$logsDir",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(10.dp))
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
                Spacer(Modifier.height(10.dp))
                Text(
                    "开源许可证",
                    style = MaterialTheme.typography.titleMediumEmphasized,
                    fontFamily = FontStore.mixed(700),
                    color = MaterialTheme.colorScheme.primary,
                )
                Spacer(Modifier.height(4.dp))
                Licenses.entries.forEach { entry ->
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 2.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        SymbolIcon("description", size = 20.dp, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                        Column(modifier = Modifier.weight(1f)) {
                            Text(entry.title, style = MaterialTheme.typography.bodyMedium, fontFamily = FontStore.mixed(500))
                            Text(
                                "${entry.component} · ${entry.license}",
                                style = MaterialTheme.typography.bodySmall,
                                fontFamily = FontStore.mixed(400),
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        OutlinedButton(
                            onClick = { licenseView = entry to Licenses.loadText(entry) },
                            shape = RoundedCornerShape(50),
                        ) { Text("查看", fontFamily = FontStore.mixed(500)) }
                    }
                }
                Spacer(Modifier.height(6.dp))
                Text(
                    "界面字体与配色来自开源组件，许可证可在上方查看。",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(8.dp))
        }
    }
    val currentLicense = licenseView
    if (currentLicense != null) {
        val (entry, text) = currentLicense
        AlertDialog(
            onDismissRequest = { licenseView = null },
            modifier = Modifier.onPreviewKeyEvent { ev ->
                if (ev.type == KeyEventType.KeyDown && ev.key == Key.Escape) {
                    licenseView = null
                    true
                } else {
                    false
                }
            },
            title = {
                Text(
                    entry.title,
                    style = MaterialTheme.typography.titleLargeEmphasized,
                    fontFamily = FontStore.mixed(700),
                )
            },
            text = {
                Column(modifier = Modifier.heightIn(max = 420.dp).verticalScroll(rememberScrollState())) {
                    Text(
                        "${entry.component} · ${entry.license}",
                        style = MaterialTheme.typography.bodyMedium,
                        fontFamily = FontStore.mixed(500),
                        color = MaterialTheme.colorScheme.primary,
                    )
                    Spacer(Modifier.height(8.dp))
                    if (text.isBlank()) {
                        Text(
                            "未找到许可证文本，请查看安装目录中的 licenses 文件夹。",
                            style = MaterialTheme.typography.bodySmall,
                            fontFamily = FontStore.mixed(400),
                        )
                    } else {
                        SelectionContainer {
                            Text(
                                text,
                                style = MaterialTheme.typography.bodySmall,
                                fontFamily = FontStore.roboto(400),
                            )
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { licenseView = null }) {
                    Text("关闭", fontFamily = FontStore.mixed(500))
                }
            },
        )
    }
}

private fun dataDirFallback(hello: HelloInfo?, client: SidecarClient?): String {
    return hello?.dataDir?.takeIf { it.isNotBlank() } ?: client?.dataDir?.toString() ?: "—"
}

private fun copyTextToClipboard(text: String) {
    runCatching {
        Toolkit.getDefaultToolkit().systemClipboard.setContents(StringSelection(text), null)
    }
}

private suspend fun openFolderForPath(client: SidecarClient?, path: String): String {
    if (path.isBlank()) return "打开失败：没有可打开的路径。"
    if (client != null && client.connection.value == SidecarConnection.CONNECTED) {
        val res = runCatching {
            client.callAsync("diag.open_folder", buildJsonObject { put("path", path) }, 6_000)
        }
        if (res.isSuccess) return "已在文件管理器中打开：$path"
        val err = res.exceptionOrNull()?.message ?: "unknown"
        return "打开失败，请手动打开所在文件夹。"
    }
    val fallback = runCatching {
        val target = File(path)
        val dir = if (target.isDirectory) target else target.parentFile ?: target
        if (Desktop.isDesktopSupported()) Desktop.getDesktop().open(dir)
        else return "打开失败：当前系统不支持打开文件夹。"
        "已打开文件夹：${dir.absolutePath}"
    }
    return fallback.getOrElse { "打开失败：${it.message ?: "未知错误"}" }
}

@Composable
private fun SettingsCard(title: String, content: @Composable () -> Unit) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(20.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
    ) {
        Column(modifier = Modifier.padding(16.dp)) {
            Text(
                title,
                style = MaterialTheme.typography.titleMediumEmphasized,
                fontFamily = FontStore.mixed(700),
                color = MaterialTheme.colorScheme.primary,
            )
            Spacer(Modifier.height(10.dp))
            content()
        }
    }
}

// ---------------------------------------------------------------------------
// Floating playbar (HorizontalFloatingToolbar + Wavy Progress + Roboto tnum)
// ---------------------------------------------------------------------------

@Composable
fun FloatingPlaybar(
    client: SidecarClient?,
    loader: CoverLoader?,
    playback: PlaybackState,
    modifier: Modifier = Modifier,
    onExpand: () -> Unit = {},
    forceConnected: Boolean = false,
) {
    val scope = rememberCoroutineScope()
    val connected = forceConnected || client?.connection?.collectAsState()?.value == SidecarConnection.CONNECTED
    var dragProgress by remember(playback.videoId) { mutableStateOf<Float?>(null) }
    var waveWidth by remember { mutableStateOf(1) }
    var volume by remember(playback.volume) { mutableStateOf(playback.volume) }
    val durationMs = playback.durationMs.coerceAtLeast(1L)
    val liveProgress = (playback.positionMs.toFloat() / durationMs).coerceIn(0f, 1f)
    val shownProgress = dragProgress ?: liveProgress
    val paused = !playback.isPlaying
    val amplitude = if (paused || playback.state == "idle" || playback.isError) 0f else 1f
    val enabled = connected && playback.hasTrack

    fun cmd(method: String, params: JsonObject = buildJsonObject { }) {
        if (client == null) return
        scope.launch { runCatching { client.callAsync(method, params, 15_000) } }
    }

    HorizontalFloatingToolbar(
        expanded = true,
        modifier = modifier,
        colors = FloatingToolbarDefaults.standardFloatingToolbarColors(),
        shape = FloatingToolbarDefaults.ContainerShape,
    ) {
        CoverArt(
            loader,
            playback.coverUrl,
            size = "w60",
            modifier = Modifier.size(46.dp).clip(RoundedCornerShape(12.dp)).clickable(
                onClickLabel = "打开正在播放页",
                onClick = onExpand,
            ),
            corner = 12.dp,
        )
        Spacer(Modifier.width(10.dp))
        Column(
            modifier = Modifier.width(190.dp).clickable(
                onClickLabel = "打开正在播放页",
                onClick = onExpand,
            ),
        ) {
            Text(
                playback.title.ifBlank { "未在播放" },
                style = MaterialTheme.typography.titleSmallEmphasized,
                fontFamily = FontStore.mixed(600),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                when {
                    playback.isError -> displayPlaybackError(playback.error)
                    playback.state == "idle" && !playback.hasTrack -> "队列为空 · 从曲库或搜索选择歌曲"
                    else -> playback.artist.ifBlank { "—" }
                },
                style = MaterialTheme.typography.bodySmall,
                fontFamily = FontStore.mixed(400),
                color = if (playback.isError) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Spacer(Modifier.width(6.dp))
        AppTooltip("上一首（Ctrl+←）") {
            FilledTonalIconButton(
                onClick = { cmd("playback.prev") },
                enabled = enabled,
                shapes = IconButtonDefaults.shapes(
                    shape = IconButtonDefaults.smallRoundShape,
                    pressedShape = IconButtonDefaults.smallPressedShape,
                ),
            ) { SymbolIcon("skip_previous", size = 20.dp, contentDescription = "上一首") }
        }
        AppTooltip(
            when {
                playback.isError -> "重试播放（Space）"
                playback.isPlaying -> "暂停（Space）"
                else -> "播放（Space）"
            },
        ) {
            FilledTonalIconButton(
                onClick = { cmd("playback.play_pause") },
                enabled = enabled,
                shapes = IconButtonDefaults.shapes(
                    shape = IconButtonDefaults.smallRoundShape,
                    pressedShape = IconButtonDefaults.smallPressedShape,
                ),
            ) {
                when {
                    playback.isLoading -> LoadingIndicator(modifier = Modifier.size(22.dp))
                    playback.isError -> SymbolIcon("refresh", size = 20.dp, contentDescription = "重试播放")
                    playback.isPlaying -> SymbolIcon("pause", size = 22.dp, selected = true, contentDescription = "暂停")
                    else -> SymbolIcon("play_arrow", size = 22.dp, selected = true, contentDescription = "播放")
                }
            }
        }
        AppTooltip("下一首（Ctrl+→）") {
            FilledTonalIconButton(
                onClick = { cmd("playback.next") },
                enabled = enabled,
                shapes = IconButtonDefaults.shapes(
                    shape = IconButtonDefaults.smallRoundShape,
                    pressedShape = IconButtonDefaults.smallPressedShape,
                ),
            ) { SymbolIcon("skip_next", size = 20.dp, contentDescription = "下一首") }
        }
        Spacer(Modifier.width(8.dp))
        Column(modifier = Modifier.weight(1f).widthIn(min = 180.dp)) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(34.dp)
                    .onSizeChanged { waveWidth = it.width.coerceAtLeast(1) }
                    .pointerInput(waveWidth, enabled, playback.videoId) {
                        detectTapGestures { off ->
                            if (enabled) {
                                val frac = (off.x / waveWidth).coerceIn(0f, 1f)
                                val secs = (playback.durationMs * frac / 1000.0)
                                cmd("playback.seek", buildJsonObject { put("seconds", secs) })
                            }
                        }
                    }
                    .pointerInput(waveWidth, enabled, playback.videoId) {
                        detectHorizontalDragGestures(
                            onDragStart = { off ->
                                if (enabled) dragProgress = (off.x / waveWidth).coerceIn(0f, 1f)
                            },
                            onDragEnd = {
                                val target = dragProgress
                                dragProgress = null
                                if (enabled && target != null) {
                                    val secs = playback.durationMs * target / 1000.0
                                    cmd("playback.seek", buildJsonObject { put("seconds", secs) })
                                }
                            },
                            onDragCancel = { dragProgress = null },
                        ) { change, dragAmount ->
                            if (enabled) {
                                change.consume()
                                val cur = dragProgress ?: liveProgress
                                dragProgress = (cur + dragAmount / waveWidth).coerceIn(0f, 1f)
                            }
                        }
                    },
                contentAlignment = Alignment.Center,
            ) {
                LinearWavyProgressIndicator(
                    progress = { shownProgress },
                    modifier = Modifier.fillMaxWidth(),
                    amplitude = { amplitude },
                )
            }
            Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                val shownMs = (playback.durationMs * shownProgress).roundToInt().toLong()
                Text(
                    formatTime(shownMs),
                    style = MaterialTheme.typography.labelMedium.copy(
                        fontFamily = FontStore.roboto(500),
                        fontFeatureSettings = "tnum",
                    ),
                    color = MaterialTheme.colorScheme.onSurface,
                )
                Spacer(Modifier.width(6.dp))
                Text(
                    "/ ${formatTime(playback.durationMs)}",
                    style = MaterialTheme.typography.labelSmall.copy(
                        fontFamily = FontStore.roboto(400),
                        fontFeatureSettings = "tnum",
                    ),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.weight(1f))
                if (playback.isLoading) {
                    Text(
                        "正在加载播放…",
                        style = MaterialTheme.typography.labelSmall,
                        fontFamily = FontStore.mixed(400),
                        color = MaterialTheme.colorScheme.primary,
                    )
                }
            }
        }
        Spacer(Modifier.width(8.dp))
        AppTooltip(if (playback.muted) "取消静音（Ctrl+M）" else "静音（Ctrl+M）") {
            FilledTonalIconButton(
                onClick = {
                    val next = !playback.muted
                    cmd("playback.set_muted", buildJsonObject { put("muted", next) })
                },
                enabled = connected,
                shapes = IconButtonDefaults.shapes(
                    shape = IconButtonDefaults.smallRoundShape,
                    pressedShape = IconButtonDefaults.smallPressedShape,
                ),
            ) {
                SymbolIcon(
                    if (playback.muted) "volume_off" else "volume_up",
                    size = 20.dp,
                    contentDescription = if (playback.muted) "取消静音" else "静音",
                )
            }
        }
        val sliderState = rememberSliderState(value = volume, steps = 0)
        LaunchedEffect(playback.volume) {
            volume = playback.volume
            sliderState.value = playback.volume
        }
        Slider(
            state = sliderState,
            onValueChange = { volume = it },
            onValueChangeFinished = {
                cmd("playback.set_volume", buildJsonObject { put("volume", volume) })
            },
            modifier = Modifier.width(86.dp).accessibleLabel("音量"),
            enabled = connected,
        )
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

private fun playTracks(
    client: SidecarClient?,
    scope: kotlinx.coroutines.CoroutineScope,
    tracks: List<TrackItem>,
    startIndex: Int,
    source: String,
    selected: TrackItem? = null,
) {
    if (client == null) return
    val resolved = resolvePlayStart(tracks, startIndex, selected)
    val payload = resolved.payload
    if (payload.isEmpty()) return
    val start = resolved.startIndex.coerceIn(0, payload.size - 1)
    val startVideoId = payload[start].videoId ?: ""
    if (resolved.fallback) {
        UiPrefs.logEvent(
            "play request fallback reason=selected_without_video_id start=0 video_id=$startVideoId source=$source",
        )
    }
    UiPrefs.logEvent("play request count=${payload.size} start=$start video_id=$startVideoId source=$source")
    scope.launch {
        runCatching {
            client.callAsync(
                "playback.play_tracks",
                buildJsonObject {
                    putJsonArray("tracks") {
                        payload.forEach { t ->
                            addJsonObject {
                                put("video_id", t.videoId ?: "")
                                put("title", t.title)
                                put("artist", t.artist.ifBlank { t.subtitle })
                                put("duration_s", t.durationS ?: 0)
                                if (!t.coverUrl.isNullOrBlank()) put("cover_url", t.coverUrl)
                            }
                        }
                    }
                    put("start_index", start)
                },
                20_000,
            )
        }
    }
}

private fun formatTime(ms: Long): String {
    val total = (ms.coerceAtLeast(0L) / 1000L).toInt()
    val m = total / 60
    val s = total % 60
    return "$m:${s.toString().padStart(2, '0')}"
}

internal fun friendlyError(prefix: String, e: Throwable): String {
    if (e is SidecarException) {
        val msg = sanitizeLogLine(e.message ?: "").trim()
        return when {
            msg.contains("下一步") -> "$prefix：$msg"
            e.code == -32002 -> "$prefix：登录已过期，请重新登录后再试。"
            e.code == -32001 -> "$prefix：尚未登录，请先登录。"
            e.code == -32003 -> "$prefix：代理尚未就绪，请在设置中检查网络与代理。"
            e.code == -32000 -> "$prefix：请求超时，请检查网络或代理后重试。"
            e.code == -32099 -> "$prefix：服务已断开，请等待自动重连或在设置中重连。"
            else -> "$prefix：${msg.ifBlank { "未知错误" }}。"
        }
    }
    val original = e.message ?: ""
    val raw = sanitizeLogLine(original).trim()
    val lower = original.lowercase()
    val reason = when {
        original.isBlank() -> "未知错误，请稍后重试"
        lower.contains("timeout") || original.contains("超时") -> "请求超时，请检查网络或代理后重试"
        lower.contains("connection refused") || lower.contains("failed to connect") ||
            lower.contains("connectexception") || lower.contains("unreachable") ->
            "无法连接到服务，请检查网络或代理设置"
        lower.contains("unknownhost") || lower.contains("name or service not known") ||
            lower.contains("temporary failure in name resolution") ->
            "无法解析服务器地址，请检查网络或代理设置"
        lower.contains("sidecar_disconnected") || lower.contains("sidecar 进程") || lower.contains("sidecar进程") ->
            "服务已断开，请等待自动重连或在设置中重连"
        lower.contains("ssl") || lower.contains("handshake") || lower.contains("certificate") ->
            "安全连接失败，请检查网络或代理设置"
        lower.contains("invalid json") || lower.contains("unexpected") && lower.contains("json") ->
            "返回数据无法解析，请稍后重试"
        else -> "操作未完成，请稍后重试"
    }
    return "$prefix：$reason。"
}