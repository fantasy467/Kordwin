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
    MaterialExpressiveTheme(
        colorScheme = scheme,
        motionScheme = MotionScheme.expressive(),
        typography = typography,
    ) {
        Surface(modifier = Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
            when {
                renderPage == "theme" -> ThemeShowcasePage(dark)
                renderPage != null -> RenderPreviewPage(renderPage, dark)
                else -> KordwinShell(
                    client = client,
                    themeMode = themeMode,
                    systemDark = systemDark,
                    onThemeModeChange = {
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
    val queueSheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)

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
        searchLoading = true
        searchError = null
        openPage(Page.Search)
        scope.launch {
            try {
                val res = client.callAsync("search.query", buildJsonObject { put("query", q) }, 30_000)
                searchData = JsonCodec.parseSearch(res)
            } catch (e: Exception) {
                searchError = friendlyError("搜索失败", e)
            } finally {
                searchLoading = false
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
                    libraryError = "登录已过期。下一步：在设置页重新登录后重试。"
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
            loginMessage = "登录失败：未找到后端可执行文件。下一步：重新安装完整包。"
            return
        }
        if (connection != SidecarConnection.CONNECTED) {
            loginMessage = "登录失败：Kordwin 后端未连接。下一步：先在设置→后端与连接中点击重连。"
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
                    "expired" -> "登录窗已关闭，但会话仍已过期。下一步：重新打开登录窗完成 Google 登录。"
                    else -> "登录窗已关闭，当前仍未登录。下一步：可再次点击登录。"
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
        if (q.length < 2 || q == lastSearchText) return@LaunchedEffect
        delay(550)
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

    val motionScheme = MaterialTheme.motionScheme
    BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val wide = maxWidth >= 900.dp
        Box(modifier = Modifier.fillMaxSize()) {
            Column(modifier = Modifier.fillMaxSize()) {
                TopBar(
                    query = searchQuery,
                    onQueryChange = { searchQuery = it },
                    onSearch = { runSearch(searchQuery) },
                    connection = connection,
                    onHelp = { openPage(Page.Settings) },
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
                                (notice ?: "后端连接失败。下一步：在设置→后端与连接查看退出码/stderr 日志并重连。") +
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
                                    onPlayTrack = { track, queue, index -> playTracks(client, scope, queue, index) },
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
                                    onPlayTrack = { track, queue, index -> playTracks(client, scope, queue, index) },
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
                                    onPlayTrack = { track, queue, index -> playTracks(client, scope, queue, index) },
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
                                    onPlayTracks = { tracks, index -> playTracks(client, scope, tracks, index) },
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
                                    onPlayTracks = { tracks, index -> playTracks(client, scope, tracks, index) },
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
                                    onPlayTracks = { tracks, index -> playTracks(client, scope, tracks, index) },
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
                onExpand = { nowPlayingOpen = true },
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
private fun BrandHeader() {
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
                "M3 Expressive",
                style = MaterialTheme.typography.labelSmall,
                fontFamily = FontStore.roboto(400),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun TopBar(
    query: String,
    onQueryChange: (String) -> Unit,
    onSearch: () -> Unit,
    connection: SidecarConnection,
    onHelp: () -> Unit,
) {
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
                value = query,
                onValueChange = onQueryChange,
                modifier = Modifier.weight(1f).widthIn(max = 520.dp).onPreviewKeyEvent { ev ->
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
                        IconButton(onClick = { onQueryChange("") }) {
                            SymbolIcon("close", size = 18.dp)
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
            FilledTonalIconButton(
                onClick = onHelp,
                shapes = IconButtonDefaults.shapes(
                    shape = IconButtonDefaults.smallRoundShape,
                    pressedShape = IconButtonDefaults.smallPressedShape,
                ),
            ) { SymbolIcon("help", size = 20.dp) }
        }
    }
}

@Composable
private fun ConnectionChip(connection: SidecarConnection) {
    val (label, icon) = when (connection) {
        SidecarConnection.CONNECTED -> "在线" to "cloud_done"
        SidecarConnection.CONNECTING -> "连接中" to "sync"
        SidecarConnection.RESTARTING -> "重连中" to "sync_problem"
        SidecarConnection.DISCONNECTED -> "后端断开" to "cloud_off"
        SidecarConnection.FAILED -> "后端未连接" to "error"
        SidecarConnection.NO_SIDECAR -> "缺少后端" to "error"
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
private fun PageFrame(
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
        modifier = Modifier.fillMaxWidth().padding(vertical = 2.dp),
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
        modifier = Modifier.width(width),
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
private fun LibraryPage(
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
            "authenticated" -> "你的歌单与点赞的歌曲 · 全部来自真实 YouTube Music 会话"
            "expired" -> "登录已过期"
            else -> "登录后查看个人歌单与点赞歌曲"
        },
        contentPadding = contentPadding,
        bottomPadding = bottomPadding,
    ) {
        when {
            connection != SidecarConnection.CONNECTED -> ErrorState(
                title = "后端未连接",
                message = "Kordwin 后端正在连接或已断开。下一步：检查连接状态，或在设置中点击重连。",
            )
            authState != "authenticated" -> EmptyState(
                icon = "account_circle",
                title = if (authState == "expired") "登录已过期" else "登录 YouTube Music",
                message = if (authState == "expired") {
                    "当前会话已失效。下一步：重新登录后曲库会自动刷新。"
                } else {
                    "在 Kordwin 的 WebView2 登录窗完成 Google 登录，曲库与播放将使用同一持久会话。"
                },
                actionLabel = if (authState == "expired") "重新登录" else "登录",
                onAction = onLogin,
            )
            error != null -> ErrorState(title = "曲库加载失败", message = error, onRetry = onRetry)
            loading && library == null -> LoadingState("正在加载曲库与封面索引…")
            library == null -> ErrorState(
                title = "暂无曲库数据",
                message = "尚未从服务端取得曲库。下一步：点击重试。",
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
                        "${library.playlists.size} 个 · 封面经 Rust ImageCache / Egress 缓存",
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
                    message = "当前账号没有返回歌单或点赞歌曲。下一步：确认账号内容或在网页端添加歌单后刷新。",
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
    PageFrame(title = "首页", subtitle = "真实推荐流 · 来自 YTM browse home", contentPadding = contentPadding, bottomPadding = bottomPadding) {
        when {
            connection != SidecarConnection.CONNECTED -> ErrorState("后端未连接", "首页需要连接 Kordwin 后端。下一步：在设置中检查后端连接。")
            loading && page == null -> LoadingState("正在加载首页推荐…")
            error != null -> ErrorState("首页加载失败", error!!, onRetry = ::refresh)
            page == null || page!!.totalItems == 0 -> EmptyState(
                icon = "home",
                title = "首页暂无推荐",
                message = "服务端未返回首页内容。下一步：点击刷新，或确认登录与代理状态。",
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
        subtitle = if (category == null) "分类、心情与流派 · 真实 YTM 探索" else "探索分类",
        contentPadding = contentPadding,
        bottomPadding = bottomPadding,
        leading = if (category != null) {
            { FilledTonalIconButton(onClick = onBack) { SymbolIcon("arrow_back") } }
        } else null,
    ) {
        when {
            connection != SidecarConnection.CONNECTED -> ErrorState("后端未连接", "探索需要连接 Kordwin 后端。下一步：检查连接状态。")
            loading && page == null -> LoadingState("正在加载探索内容…")
            error != null -> ErrorState("探索加载失败", error!!, onRetry = ::refresh)
            page == null || page!!.totalItems == 0 -> EmptyState(
                icon = "explore",
                title = "探索暂无内容",
                message = "服务端未返回探索区块。下一步：点击刷新。",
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
private fun SectionsContent(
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
private fun SearchPage(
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
                message = "没有与“$query”匹配的内容。下一步：换一个关键词再试。",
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
        leading = { FilledTonalIconButton(onClick = onBack) { SymbolIcon("arrow_back") } },
    ) {
        when {
            connection != SidecarConnection.CONNECTED -> ErrorState("后端未连接", "详情需要连接 Kordwin 后端。下一步：检查连接状态。")
            loading && detail == null -> LoadingState("正在加载详情…")
            error != null -> ErrorState("详情加载失败", error!!, onRetry = ::refresh)
            detail == null -> ErrorState("暂无详情内容", "服务端未返回该条目。下一步：点击重试。", onRetry = ::refresh)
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
private fun DetailContent(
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
                        if (!d.id.isNullOrBlank()) add(d.id.take(32))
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
                    message = "该条目没有返回曲目列表。下一步：返回后尝试其他条目。",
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

@Composable
private fun SettingsPage(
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
    var proxyMode by remember { mutableStateOf(previewProxy?.mode ?: "direct") }
    var proxyScheme by remember { mutableStateOf(previewProxy?.scheme ?: "socks5") }
    var proxyHost by remember { mutableStateOf(previewProxy?.host ?: "") }
    var proxyPort by remember { mutableStateOf(previewProxy?.port?.toString() ?: "1080") }
    var proxyUsername by remember { mutableStateOf(previewProxy?.username ?: "") }
    var proxyPassword by remember { mutableStateOf("") }
    var proxyAuthOn by remember { mutableStateOf(previewProxy?.authOn ?: false) }
    var proxyRules by remember { mutableStateOf<List<ProxyRule>>(previewProxy?.rules ?: emptyList()) }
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

    fun syncProxyForm(p: ProxyData) {
        proxy = p
        proxyMode = p.mode
        proxyScheme = p.scheme
        proxyHost = p.host
        proxyPort = p.port?.toString() ?: ""
        proxyUsername = p.username
        proxyPassword = ""
        proxyAuthOn = p.authOn
        proxyRules = p.rules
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
                proxyLoadError = friendlyError("读取网络与代理配置失败", e)
            } finally {
                proxyLoading = false
            }
        }
    }

    fun exportDiag(dir: String?) {
        if (client == null || connection != SidecarConnection.CONNECTED) {
            diagMsg = "导出失败：Kordwin 后端未连接。下一步：先重连后端。"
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
        subtitle = "${hello?.stage ?: "P8-R2b"} · 外观、账号、网络与代理、诊断与许可证均使用真实后端/本地资源",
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
                            "当前：${themeMode.label} · 生效${if (dark) "暗色" else "亮色"} · 系统当前${if (systemDark) "暗色" else "亮色"}",
                            style = MaterialTheme.typography.bodySmall,
                            fontFamily = FontStore.mixed(400),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Spacer(Modifier.height(10.dp))
                ButtonGroup(
                    overflowIndicator = { state ->
                        FilledTonalButton(onClick = { state.show() }, shape = RoundedCornerShape(50)) {
                            Text("更多", fontFamily = FontStore.mixed(500))
                        }
                    },
                ) {
                    ThemeMode.entries.forEach { mode ->
                        toggleableItem(
                            checked = themeMode == mode,
                            label = mode.label,
                            onCheckedChange = { if (themeMode != mode) onThemeModeChange(mode) },
                        )
                    }
                }
                Spacer(Modifier.height(8.dp))
                Text(
                    "“跟随系统”通过 Compose isSystemInDarkTheme() 读取系统主题；切换立即生效并保存到本机偏好。配色由官方 material-color-utilities 的 HCT/CAM16 从种子色计算：Compose 48 个 ColorScheme 角色 + 8 个 Expressive 扩展角色（共 56 角色），切换不改变种子色。",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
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
                                "expired" -> "会话已过期"
                                else -> "未登录"
                            },
                            style = MaterialTheme.typography.titleMediumEmphasized,
                            fontFamily = FontStore.mixed(600),
                        )
                        Text(
                            "登录窗为真实 WebView2 Google 登录，与隐藏播放桥共用持久会话与本地中继；Cookie 不会进入日志或 IPC。",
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
                                    connection != SidecarConnection.CONNECTED -> "等待后端连接"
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
                        "后端未连接，登录按钮暂不可用。下一步：先在上方「后端与连接」点击重连。",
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
                        color = if (loginMessage.contains("失败") || loginMessage.contains("未完成") || loginMessage.contains("未连接"))
                            MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary,
                    )
                }
            }

            SettingsCard("网络与代理") {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    SymbolIcon("lan", tint = MaterialTheme.colorScheme.primary)
                    Column(modifier = Modifier.weight(1f)) {
                        Text("网络与代理", style = MaterialTheme.typography.titleMediumEmphasized, fontFamily = FontStore.mixed(600))
                        Text(
                            if (proxy?.relayReady == true) "本地中继已就绪 · 所有出站经 Egress/中继" else
                                if (proxy != null) "本地中继未就绪（直连或系统模式可能无中继）" else "读取已保存的代理配置…",
                            style = MaterialTheme.typography.bodySmall,
                            fontFamily = FontStore.mixed(400),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    if (proxyLoading) LoadingIndicator(modifier = Modifier.size(22.dp))
                }
                val loadErrText = proxyLoadError
                val pxy = proxy
                if (loadErrText != null) {
                    Spacer(Modifier.height(8.dp))
                    Text(loadErrText, style = MaterialTheme.typography.bodySmall, fontFamily = FontStore.mixed(400), color = MaterialTheme.colorScheme.error)
                    Spacer(Modifier.height(6.dp))
                    OutlinedButton(onClick = { loadProxy() }, shape = RoundedCornerShape(50), enabled = connection == SidecarConnection.CONNECTED) {
                        Text("重试读取", fontFamily = FontStore.mixed(500))
                    }
                } else if (pxy != null) {
                    Spacer(Modifier.height(10.dp))
                    Text("模式（直连 / 系统 / 手动；分流规则可叠加）", style = MaterialTheme.typography.bodySmall, fontFamily = FontStore.mixed(500))
                    Spacer(Modifier.height(6.dp))
                    ButtonGroup(
                        overflowIndicator = { state ->
                            FilledTonalButton(onClick = { state.show() }, shape = RoundedCornerShape(50)) {
                                Text("更多", fontFamily = FontStore.mixed(500))
                            }
                        },
                    ) {
                        toggleableItem(checked = proxyMode == "direct", label = "直连", onCheckedChange = { proxyMode = "direct"; proxyMsg = null })
                        toggleableItem(checked = proxyMode == "system", label = "系统", onCheckedChange = { proxyMode = "system"; proxyMsg = null })
                        toggleableItem(checked = proxyMode == "manual", label = "手动", onCheckedChange = { proxyMode = "manual"; proxyMsg = null })
                        toggleableItem(checked = pxy.displayMode == "rule", label = "规则", onCheckedChange = { if (proxyMode == "direct") proxyMode = "manual" })
                    }
                    if (pxy.mode == "manual" || proxyMode == "manual") {
                        Spacer(Modifier.height(10.dp))
                        ButtonGroup(
                            overflowIndicator = { state ->
                                FilledTonalButton(onClick = { state.show() }, shape = RoundedCornerShape(50)) {
                                    Text("更多", fontFamily = FontStore.mixed(500))
                                }
                            },
                        ) {
                            listOf("socks5" to "SOCKS5", "http" to "HTTP", "https" to "HTTPS").forEach { (k, label) ->
                                toggleableItem(checked = proxyScheme == k, label = label, onCheckedChange = { proxyScheme = k; proxyMsg = null })
                            }
                        }
                        Spacer(Modifier.height(8.dp))
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            OutlinedTextField(
                                value = proxyHost,
                                onValueChange = { proxyHost = it; proxyMsg = null },
                                label = { Text("代理地址（主机）", fontFamily = FontStore.mixed(400)) },
                                singleLine = true,
                                modifier = Modifier.weight(1f),
                            )
                            OutlinedTextField(
                                value = proxyPort,
                                onValueChange = { proxyPort = it.filter(Char::isDigit).take(5); proxyMsg = null },
                                label = { Text("端口", fontFamily = FontStore.mixed(400)) },
                                singleLine = true,
                                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                                modifier = Modifier.width(112.dp),
                            )
                        }
                        Spacer(Modifier.height(8.dp))
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            Switch(checked = proxyAuthOn, onCheckedChange = { proxyAuthOn = it; proxyMsg = null })
                            Text("代理认证", style = MaterialTheme.typography.bodyMedium, fontFamily = FontStore.mixed(500))
                            if (pxy.hasPassword) {
                                Text(
                                    "已保存密码（不回显）",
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
                                    modifier = Modifier.weight(1f),
                                )
                                OutlinedTextField(
                                    value = proxyPassword,
                                    onValueChange = { proxyPassword = it; proxyMsg = null },
                                    label = { Text(if (pxy.hasPassword) "密码（留空不修改）" else "密码", fontFamily = FontStore.mixed(400)) },
                                    singleLine = true,
                                    visualTransformation = PasswordVisualTransformation(),
                                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                                    modifier = Modifier.weight(1f),
                                )
                            }
                        }
                    }
                    Spacer(Modifier.height(10.dp))
                    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
                    Spacer(Modifier.height(10.dp))
                    Text(
                        "分流规则（当前 ${proxyRules.size} 条；默认按当前模式出站，命中规则时按 direct/proxy 行动）",
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontStore.mixed(500),
                    )
                    proxyRules.forEachIndexed { idx, rule ->
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(
                                "${rule.pattern} → ${if (rule.action == "direct") "直连" else "代理"}",
                                style = MaterialTheme.typography.bodyMedium,
                                fontFamily = FontStore.mixed(400),
                                modifier = Modifier.weight(1f),
                            )
                            TextButton(onClick = { proxyRules = proxyRules.filterIndexed { i, _ -> i != idx }; proxyMsg = null }) {
                                Text("删除", fontFamily = FontStore.mixed(500))
                            }
                        }
                    }
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedTextField(
                            value = ruleInput,
                            onValueChange = { ruleInput = it },
                            label = { Text("规则域名（如 *.example.com）", fontFamily = FontStore.mixed(400)) },
                            singleLine = true,
                            modifier = Modifier.weight(1f),
                        )
                        FilledTonalButton(
                            onClick = {
                                val pat = ruleInput.trim()
                                if (pat.isNotEmpty()) {
                                    proxyRules = proxyRules + ProxyRule(pat, ruleAction)
                                    ruleInput = ""
                                    proxyMsg = null
                                }
                            },
                            shape = RoundedCornerShape(50),
                        ) { Text("添加", fontFamily = FontStore.mixed(500)) }
                    }
                    Spacer(Modifier.height(4.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        listOf("proxy" to "代理", "direct" to "直连").forEach { (k, label) ->
                            TextButton(onClick = { ruleAction = k }) {
                                Text(
                                    (if (ruleAction == k) "● " else "○ ") + label,
                                    fontFamily = FontStore.mixed(if (ruleAction == k) 700 else 400),
                                    color = if (ruleAction == k) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }
                    }
                    Spacer(Modifier.height(6.dp))
                    Text(
                        "当前摘要：${pxy.summary}",
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontStore.mixed(400),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Spacer(Modifier.height(10.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                        Button(
                            onClick = {
                                if (client == null || connection != SidecarConnection.CONNECTED) return@Button
                                val portNum = proxyPort.trim().toIntOrNull()
                                if (proxyMode == "manual" && (proxyHost.isBlank() || portNum == null || portNum !in 1..65535)) {
                                    proxyMsg = "保存失败：手动模式需要填写主机与非空端口（1..65535）。下一步：补全后重试。"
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
                                                proxyRules.forEach { r ->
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
                                        proxyMsg = "保存成功并已应用 · 本地中继${if (p.relayReady) "已就绪" else "未就绪（直连/系统模式可能无需中继）"}"
                                    } catch (e: Exception) {
                                        proxyMsg = friendlyError("保存代理配置失败", e)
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
                                        proxyTestMsg = "网络探测：${if (t.ok) "全部通过" else "存在失败"}（$okCount/${t.targets.size}，${t.elapsedMs} ms）" +
                                            t.targets.joinToString("；") { x ->
                                                "\n· ${x.name}：${if (x.ok) "通过" else "失败"} ${x.totalMs}ms" +
                                                    (x.httpStatus?.let { " HTTP $it" } ?: "") +
                                                    if (!x.ok) " · ${x.reason} ${x.suggestion}" else ""
                                            }
                                    } catch (e: Exception) {
                                        proxyTestMsg = friendlyError("网络探测失败", e)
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
                            color = if (pMsg.contains("成功")) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error,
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

            SettingsCard("后端与连接") {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    ConnectionChip(connection)
                    Text(
                        when (connection) {
                            SidecarConnection.CONNECTED -> "kordwin-sidecar.exe 已连接（JSON-RPC 2.0 / NDJSON）"
                            SidecarConnection.CONNECTING -> "正在启动并连接 kordwin-sidecar.exe…"
                            SidecarConnection.RESTARTING -> "后端断开，正在自动重启…"
                            SidecarConnection.DISCONNECTED -> "后端已断开"
                            SidecarConnection.FAILED -> "后端启动/重试失败"
                            SidecarConnection.NO_SIDECAR -> "未找到 kordwin-sidecar.exe"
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
                            Text("失败详情", style = MaterialTheme.typography.labelLarge, fontFamily = FontStore.mixed(600), color = MaterialTheme.colorScheme.error)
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
                    "版本：Kordwin ${hello?.appVersion ?: "0.1.0"} · ${hello?.stage ?: "P8-R2b"} · ${hello?.buildId ?: "—"}",
                    style = MaterialTheme.typography.bodyMedium.copy(
                        fontFamily = FontStore.roboto(500),
                        fontFeatureSettings = "tnum",
                    ),
                )
                Text(
                    "协议：JSON-RPC ${hello?.protocolVersion ?: "1.0"} · 数据目录：$dataDir",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    "后端程序：${exePath ?: "—"}",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    "CMP 日志：$cmpLogPath",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    "Sidecar stderr：$stderrLogPath · 日志目录：$logsDir",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (!stderrTailText.isNullOrBlank()) {
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "stderr 尾部：$stderrTailText",
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontStore.mixed(400),
                        color = MaterialTheme.colorScheme.error,
                    )
                }
                Text(
                    "能力：${hello?.capabilities?.joinToString("、") ?: "—"}",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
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
                        color = MaterialTheme.colorScheme.primary,
                    )
                }
            }

            SettingsCard("诊断包") {
                Text(
                    "导出本地诊断 zip（包含脱敏的 kordwin.log、bridge.log、cmp-ui.log、sidecar-stderr.log 与系统信息；不含 Cookie/密码/代理地址）。零遥测，仅写入本地。",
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
                        Text("另存为目录…", fontFamily = FontStore.mixed(500))
                    }
                    if (!diagPath.isNullOrBlank()) {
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
                        "上次选择目录：$diagDir",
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
                val version = hello?.appVersion ?: "0.1.0"
                val stage = hello?.stage ?: "P8-R2b"
                val buildId = hello?.buildId ?: "—"
                Text(
                    "Kordwin v$version",
                    style = MaterialTheme.typography.titleLargeEmphasized,
                    fontFamily = FontStore.roboto(700),
                )
                Spacer(Modifier.height(4.dp))
                Text(
                    "阶段：$stage · build_id：$buildId · 提交：$buildId",
                    style = MaterialTheme.typography.bodyMedium.copy(
                        fontFamily = FontStore.roboto(500),
                        fontFeatureSettings = "tnum",
                    ),
                )
                Spacer(Modifier.height(4.dp))
                Text(
                    "协议：JSON-RPC ${hello?.protocolVersion ?: "1.0"}",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.roboto(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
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
                    "字体与配色均来自官方开源组件：Material Symbols Outlined（Apache-2.0，子集化保留可变轴与许可证）、Roboto Flex（OFL 1.1）、material-color-utilities（Apache-2.0）。旧版 egui 界面保留在仓库中，不作为 CMP 生产路径。零遥测。",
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
                            "未找到许可证文本资源，请查看安装目录 licenses/${entry.resource.substringAfterLast('/')}。",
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
    if (path.isBlank()) return "打开失败：路径为空。"
    if (client != null && client.connection.value == SidecarConnection.CONNECTED) {
        val res = runCatching {
            client.callAsync("diag.open_folder", buildJsonObject { put("path", path) }, 6_000)
        }
        if (res.isSuccess) return "已在文件管理器中打开：$path"
        val err = res.exceptionOrNull()?.message ?: "unknown"
        return "打开失败：$err。下一步：手动打开所在目录。"
    }
    val fallback = runCatching {
        val target = File(path)
        val dir = if (target.isDirectory) target else target.parentFile ?: target
        if (Desktop.isDesktopSupported()) Desktop.getDesktop().open(dir)
        else return "打开失败：当前系统不支持桌面打开。"
        "已打开目录：${dir.absolutePath}"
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
private fun FloatingPlaybar(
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
                    playback.isError -> playback.error ?: "播放失败：播放通道返回错误。下一步：检查代理/网络后重试。"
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
        FilledTonalIconButton(
            onClick = { cmd("playback.prev") },
            enabled = enabled,
            shapes = IconButtonDefaults.shapes(
                shape = IconButtonDefaults.smallRoundShape,
                pressedShape = IconButtonDefaults.smallPressedShape,
            ),
        ) { SymbolIcon("skip_previous", size = 20.dp) }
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
                playback.isError -> SymbolIcon("refresh", size = 20.dp)
                playback.isPlaying -> SymbolIcon("pause", size = 22.dp, selected = true)
                else -> SymbolIcon("play_arrow", size = 22.dp, selected = true)
            }
        }
        FilledTonalIconButton(
            onClick = { cmd("playback.next") },
            enabled = enabled,
            shapes = IconButtonDefaults.shapes(
                shape = IconButtonDefaults.smallRoundShape,
                pressedShape = IconButtonDefaults.smallPressedShape,
            ),
        ) { SymbolIcon("skip_next", size = 20.dp) }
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
        ) { SymbolIcon(if (playback.muted) "volume_off" else "volume_up", size = 20.dp) }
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
            modifier = Modifier.width(86.dp),
            enabled = connected,
        )
    }
}

// ---------------------------------------------------------------------------
// Theme showcase page (offscreen render target "theme"; pure HCT roles/fonts)
// ---------------------------------------------------------------------------

@Composable
private fun ThemeShowcasePage(dark: Boolean) {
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
private fun RenderPreviewPage(renderPage: String, dark: Boolean) {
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
private fun RenderQueuePreview(dark: Boolean) {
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
private fun RenderShellPreview(renderPage: String, dark: Boolean) {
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

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

private fun playTracks(
    client: SidecarClient?,
    scope: kotlinx.coroutines.CoroutineScope,
    tracks: List<TrackItem>,
    startIndex: Int,
) {
    if (client == null) return
    val payload = tracks.filter { !it.videoId.isNullOrBlank() }
    if (payload.isEmpty()) return
    val start = startIndex.coerceIn(0, payload.size - 1)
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

internal fun friendlyError(prefix: String, e: Throwable): String = when (e) {
    is SidecarException -> {
        val msg = e.message ?: ""
        when {
            msg.contains("下一步") -> "$prefix：$msg"
            e.code == -32002 -> "$prefix：登录已过期。下一步：在设置页重新登录后重试。"
            e.code == -32001 -> "$prefix：尚未登录。下一步：在设置页完成登录。"
            e.code == -32003 -> "$prefix：本地中继未就绪。下一步：在设置→网络与代理中保存手动代理后重试。"
            e.code == -32000 -> "$prefix：请求超时。下一步：检查代理与网络后重试。"
            e.code == -32099 -> "$prefix：后端已断开。下一步：等待自动重连或在设置中点击重连。"
            else -> "$prefix：${msg.ifBlank { "未知错误" }}。下一步：稍后重试或导出诊断日志。"
        }
    }
    else -> "$prefix：${e.message ?: "未知错误"}。下一步：稍后重试。"
}
