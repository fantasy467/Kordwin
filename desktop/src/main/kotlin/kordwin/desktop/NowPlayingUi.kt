@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)

package kordwin.desktop

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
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
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.FilledTonalToggleButton
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.rememberSliderState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlin.math.roundToInt

@Composable
fun NowPlayingPage(
    client: SidecarClient?,
    connected: Boolean,
    playback: PlaybackState,
    queue: QueueData?,
    lyrics: LyricsData?,
    lyricsLoading: Boolean,
    showLyrics: Boolean,
    onToggleLyrics: () -> Unit,
    onOpenQueue: () -> Unit,
    onRetryLyrics: () -> Unit,
    onClose: () -> Unit,
    loader: CoverLoader?,
    modifier: Modifier = Modifier,
) {
    val scope = rememberCoroutineScope()
    var actionError by remember { mutableStateOf<String?>(null) }

    fun cmd(method: String, params: JsonObject = buildJsonObject { }) {
        if (client == null || !connected) return
        scope.launch {
            runCatching { client.callAsync(method, params, 15_000) }
                .onFailure { actionError = friendlyError("播放控制失败", it) }
                .onSuccess { actionError = null }
        }
    }

    Surface(modifier = modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
        BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
            val twoPane = maxWidth >= 1040.dp
            Column(modifier = Modifier.fillMaxSize().padding(horizontal = if (twoPane) 32.dp else 18.dp, vertical = 14.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    AppTooltip("关闭正在播放（Esc）") {
                        IconButton(
                            onClick = onClose,
                            shapes = IconButtonDefaults.shapes(
                                shape = IconButtonDefaults.mediumRoundShape,
                                pressedShape = IconButtonDefaults.mediumPressedShape,
                            ),
                        ) { SymbolIcon("expand_more", size = 24.dp, contentDescription = "关闭正在播放") }
                    }
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            "正在播放",
                            style = MaterialTheme.typography.titleLargeEmphasized,
                            fontFamily = FontStore.roboto(700),
                        )
                        Text(
                            when {
                                playback.isError -> "播放错误"
                                playback.isLoading -> "正在加载音频…"
                                playback.hasTrack -> "${playback.artist.ifBlank { "未知艺人" }} · 来自真实播放会话"
                                else -> "队列为空"
                            },
                            style = MaterialTheme.typography.bodySmall,
                            fontFamily = FontStore.mixed(400),
                            color = if (playback.isError) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    FilledTonalButton(
                        onClick = onToggleLyrics,
                        shape = RoundedCornerShape(50),
                    ) {
                        SymbolIcon(if (showLyrics) "expand_less" else "lyrics", size = 18.dp)
                        Spacer(Modifier.width(6.dp))
                        Text(if (showLyrics) "收起歌词" else "歌词", fontFamily = FontStore.mixed(500))
                    }
                    FilledTonalButton(
                        onClick = onOpenQueue,
                        shape = RoundedCornerShape(50),
                    ) {
                        SymbolIcon("queue_music", size = 18.dp)
                        Spacer(Modifier.width(6.dp))
                        Text("队列 ${queue?.items?.size ?: playback.queueLen}", fontFamily = FontStore.mixed(500))
                    }
                }
                Spacer(Modifier.height(8.dp))

                val lyricsPanel: @Composable () -> Unit = {
                    LyricsPane(
                        lyrics = lyrics,
                        loading = lyricsLoading,
                        onRetry = onRetryLyrics,
                        modifier = Modifier.then(
                            if (twoPane) Modifier.width(400.dp).fillMaxHeight()
                            else Modifier.fillMaxWidth().heightIn(min = 220.dp, max = 360.dp),
                        ),
                    )
                }

                if (twoPane) {
                    Row(
                        modifier = Modifier.weight(1f).fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(28.dp),
                    ) {
                        Column(
                            modifier = Modifier.weight(1f).fillMaxHeight().verticalScroll(rememberScrollState()),
                            verticalArrangement = Arrangement.Center,
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            PlayerCore(
                                playback = playback,
                                connected = connected,
                                loader = loader,
                                maxCover = 300.dp,
                                actionError = actionError,
                                onCommand = ::cmd,
                            )
                        }
                        AnimatedVisibility(
                            visible = showLyrics,
                            enter = fadeIn() + slideInVertically { it / 12 },
                            exit = fadeOut() + slideOutVertically { it / 12 },
                        ) {
                            Surface(
                                shape = RoundedCornerShape(28.dp),
                                color = MaterialTheme.colorScheme.surfaceContainerLow,
                                modifier = Modifier.width(400.dp).fillMaxHeight(),
                            ) { lyricsPanel() }
                        }
                    }
                } else {
                    Column(
                        modifier = Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        PlayerCore(
                            playback = playback,
                            connected = connected,
                            loader = loader,
                            maxCover = 260.dp,
                            actionError = actionError,
                            onCommand = ::cmd,
                        )
                        AnimatedVisibility(
                            visible = showLyrics,
                            enter = fadeIn() + slideInVertically { it / 8 },
                            exit = fadeOut() + slideOutVertically { it / 8 },
                        ) {
                            Surface(
                                shape = RoundedCornerShape(24.dp),
                                color = MaterialTheme.colorScheme.surfaceContainerLow,
                                modifier = Modifier.fillMaxWidth().padding(top = 12.dp).heightIn(min = 220.dp, max = 360.dp),
                            ) { lyricsPanel() }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun PlayerCore(
    playback: PlaybackState,
    connected: Boolean,
    loader: CoverLoader?,
    maxCover: Dp,
    actionError: String?,
    onCommand: (String, JsonObject) -> Unit,
) {
    val hasTrack = playback.hasTrack
    val enabled = connected && hasTrack
    val durationMs = playback.durationMs.coerceAtLeast(1L)
    val liveProgress = (playback.positionMs.toFloat() / durationMs).coerceIn(0f, 1f)
    var dragProgress by remember(playback.videoId) { mutableStateOf<Float?>(null) }
    var waveWidth by remember { mutableStateOf(1) }
    var volume by remember(playback.volume) { mutableStateOf(playback.volume) }
    val shownProgress = dragProgress ?: liveProgress
    val paused = !playback.isPlaying
    val amplitude = if (paused || playback.state == "idle" || playback.isError) 0f else 1f
    val coverAnimated by animateFloatAsState(if (playback.isPlaying) 1f else 0f, label = "coverTint")

    Column(
        modifier = Modifier.widthIn(max = 560.dp).fillMaxWidth().padding(vertical = 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Surface(
            shape = RoundedCornerShape(32.dp),
            color = MaterialTheme.colorScheme.surfaceContainerHigh,
            tonalElevation = 1.dp,
            modifier = Modifier.size(maxCover),
        ) {
            CoverArt(
                loader,
                playback.coverUrl,
                size = "w544",
                modifier = Modifier.fillMaxSize(),
                corner = 32.dp,
            )
        }
        Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.fillMaxWidth()) {
            Text(
                playback.title.ifBlank { "未在播放" },
                style = MaterialTheme.typography.headlineSmallEmphasized,
                fontFamily = FontStore.mixed(700),
                color = MaterialTheme.colorScheme.onSurface,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                textAlign = TextAlign.Center,
            )
            Spacer(Modifier.height(4.dp))
            Text(
                when {
                    playback.isError -> playback.error ?: "播放失败：播放通道返回错误。下一步：检查代理/网络后重试。"
                    !hasTrack -> "从曲库、首页或搜索选择歌曲开始播放"
                    else -> playback.artist.ifBlank { "未知艺人" }
                },
                style = MaterialTheme.typography.titleMedium,
                fontFamily = FontStore.mixed(400),
                color = if (playback.isError) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                textAlign = TextAlign.Center,
            )
        }
        if (playback.isError && !actionError.isNullOrBlank()) {
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = MaterialTheme.colorScheme.errorContainer,
                contentColor = MaterialTheme.colorScheme.onErrorContainer,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(
                    actionError,
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                )
            }
        }
        Column(modifier = Modifier.fillMaxWidth()) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(42.dp)
                    .onSizeChanged { waveWidth = it.width.coerceAtLeast(1) }
                    .pointerInput(waveWidth, enabled, playback.videoId) {
                        detectTapGestures { off ->
                            if (enabled) {
                                val frac = (off.x / waveWidth).coerceIn(0f, 1f)
                                val secs = playback.durationMs * frac / 1000.0
                                onCommand("playback.seek", buildJsonObject { put("seconds", secs) })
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
                                    onCommand("playback.seek", buildJsonObject { put("seconds", secs) })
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
                    formatClock(shownMs),
                    style = MaterialTheme.typography.labelLarge.copy(
                        fontFamily = FontStore.roboto(500),
                        fontFeatureSettings = "tnum",
                    ),
                )
                Spacer(Modifier.weight(1f))
                Text(
                    formatClock(playback.durationMs),
                    style = MaterialTheme.typography.labelMedium.copy(
                        fontFamily = FontStore.roboto(400),
                        fontFeatureSettings = "tnum",
                    ),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceEvenly,
        ) {
            FilledTonalToggleButton(
                checked = playback.shuffle,
                onCheckedChange = { next ->
                    if (connected) onCommand("playback.set_shuffle", buildJsonObject { put("shuffle", next) })
                },
                enabled = connected,
            ) {
                SymbolIcon("shuffle", size = 19.dp)
                Spacer(Modifier.width(6.dp))
                Text("随机", fontFamily = FontStore.mixed(500))
            }
            AppTooltip("上一首（Ctrl+←）") {
                FilledTonalIconButton(
                    onClick = { onCommand("playback.prev", buildJsonObject { }) },
                    enabled = enabled,
                    shapes = IconButtonDefaults.shapes(
                        shape = IconButtonDefaults.mediumRoundShape,
                        pressedShape = IconButtonDefaults.mediumPressedShape,
                    ),
                ) { SymbolIcon("skip_previous", size = 24.dp, contentDescription = "上一首") }
            }
            AppTooltip(if (playback.isPlaying) "暂停（Space）" else "播放（Space）") {
                FilledTonalIconButton(
                    onClick = { onCommand("playback.play_pause", buildJsonObject { }) },
                    enabled = enabled,
                    modifier = Modifier.size(64.dp),
                    shapes = IconButtonDefaults.shapes(
                        shape = IconButtonDefaults.largeRoundShape,
                        pressedShape = IconButtonDefaults.largePressedShape,
                    ),
                ) {
                    when {
                        playback.isLoading -> LoadingIndicator(modifier = Modifier.size(26.dp))
                        playback.isPlaying -> SymbolIcon(
                            "pause",
                            size = 30.dp,
                            selected = true,
                            contentDescription = "暂停",
                        )
                        else -> SymbolIcon(
                            "play_arrow",
                            size = 30.dp,
                            selected = true,
                            contentDescription = "播放",
                        )
                    }
                }
            }
            AppTooltip("下一首（Ctrl+→）") {
                FilledTonalIconButton(
                    onClick = { onCommand("playback.next", buildJsonObject { }) },
                    enabled = enabled,
                    shapes = IconButtonDefaults.shapes(
                        shape = IconButtonDefaults.mediumRoundShape,
                        pressedShape = IconButtonDefaults.mediumPressedShape,
                    ),
                ) { SymbolIcon("skip_next", size = 24.dp, contentDescription = "下一首") }
            }
            FilledTonalToggleButton(
                checked = playback.repeat != "off",
                onCheckedChange = {
                    if (connected) {
                        val next = repeatModeAfter(playback.repeat)
                        onCommand("playback.set_repeat", buildJsonObject { put("repeat", next) })
                    }
                },
                enabled = connected,
            ) {
                SymbolIcon(if (playback.repeat == "one") "repeat_one" else "repeat", size = 19.dp)
                Spacer(Modifier.width(6.dp))
                Text(repeatLabel(playback.repeat), fontFamily = FontStore.mixed(500))
            }
        }
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            AppTooltip(if (playback.muted) "取消静音（Ctrl+M）" else "静音（Ctrl+M）") {
                FilledTonalIconButton(
                    onClick = {
                        if (connected) onCommand("playback.set_muted", buildJsonObject { put("muted", !playback.muted) })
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
                    if (connected) onCommand("playback.set_volume", buildJsonObject { put("volume", volume) })
                },
                modifier = Modifier.weight(1f).accessibleLabel("音量"),
                enabled = connected,
            )
            Text(
                "${(volume * 100).roundToInt()}%",
                style = MaterialTheme.typography.labelMedium.copy(
                    fontFamily = FontStore.roboto(500),
                    fontFeatureSettings = "tnum",
                ),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (playback.queueLen > 0 && playback.queueIndex != null) {
            Text(
                "队列位置 ${playback.queueIndex!! + 1} / ${playback.queueLen} · 随机 ${if (playback.shuffle) "开" else "关"} · ${repeatLabel(playback.repeat)}",
                style = MaterialTheme.typography.labelMedium,
                fontFamily = FontStore.mixed(400),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
internal fun LyricsPane(
    lyrics: LyricsData?,
    loading: Boolean,
    onRetry: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(modifier = modifier.fillMaxSize().padding(18.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
            SymbolIcon("lyrics", tint = MaterialTheme.colorScheme.primary)
            Spacer(Modifier.width(8.dp))
            Text(
                "歌词",
                style = MaterialTheme.typography.titleMediumEmphasized,
                fontFamily = FontStore.mixed(700),
                modifier = Modifier.weight(1f),
            )
            if (loading) LoadingIndicator(modifier = Modifier.size(20.dp))
        }
        Spacer(Modifier.height(10.dp))
        when {
            loading -> Column(
                modifier = Modifier.fillMaxSize(),
                verticalArrangement = Arrangement.Center,
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                LoadingIndicator(modifier = Modifier.size(36.dp))
                Spacer(Modifier.height(8.dp))
                Text(
                    "正在加载歌词…",
                    style = MaterialTheme.typography.bodyMedium,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            lyrics == null -> Column(
                modifier = Modifier.fillMaxSize(),
                verticalArrangement = Arrangement.Center,
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                SymbolIcon("lyrics", size = 38.dp, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.height(8.dp))
                Text(
                    "尚未加载歌词",
                    style = MaterialTheme.typography.bodyMedium,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            lyrics.hasText -> SelectionContainer {
                Column(
                    modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    lyrics.text.lines().forEach { line ->
                        Text(
                            line.ifBlank { " " },
                            style = MaterialTheme.typography.bodyLarge,
                            fontFamily = FontStore.mixed(400),
                            color = MaterialTheme.colorScheme.onSurface,
                        )
                    }
                }
            }
            else -> Column(
                modifier = Modifier.fillMaxSize(),
                verticalArrangement = Arrangement.Center,
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                SymbolIcon(
                    if (lyrics.status == "error") "error" else "lyrics",
                    size = 38.dp,
                    tint = if (lyrics.status == "error") MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(8.dp))
                Text(
                    lyricsStatusLabel(lyrics.status),
                    style = MaterialTheme.typography.titleSmallEmphasized,
                    fontFamily = FontStore.mixed(600),
                )
                if (lyrics.message.isNotBlank()) {
                    Spacer(Modifier.height(4.dp))
                    Text(
                        lyrics.message,
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontStore.mixed(400),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                    )
                }
                if (lyrics.status == "error" || lyrics.status == "unavailable") {
                    Spacer(Modifier.height(10.dp))
                    FilledTonalButton(onClick = onRetry, shape = RoundedCornerShape(50)) {
                        SymbolIcon("refresh", size = 18.dp)
                        Spacer(Modifier.width(6.dp))
                        Text("重试", fontFamily = FontStore.mixed(500))
                    }
                }
            }
        }
    }
}

@Composable
fun QueueSheetContent(
    queue: QueueData?,
    currentVideoId: String?,
    loading: Boolean,
    error: String?,
    onRetry: () -> Unit,
    onJump: (Int) -> Unit,
    onClose: () -> Unit,
    loader: CoverLoader?,
) {
    Column(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp).padding(bottom = 28.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
            SymbolIcon("queue_music", tint = MaterialTheme.colorScheme.primary)
            Spacer(Modifier.width(10.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    "播放队列",
                    style = MaterialTheme.typography.titleLargeEmphasized,
                    fontFamily = FontStore.mixed(700),
                )
                val q = queue
                Text(
                    if (q == null || q.items.isEmpty()) "队列为空"
                    else "${q.items.size} 首 · 随机 ${if (q.shuffle) "开" else "关"} · ${repeatLabel(q.repeat)}",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            AppTooltip("关闭队列（Esc）") {
                IconButton(
                    onClick = onClose,
                    shapes = IconButtonDefaults.shapes(
                        shape = IconButtonDefaults.smallRoundShape,
                        pressedShape = IconButtonDefaults.smallPressedShape,
                    ),
                ) { SymbolIcon("close", size = 20.dp, contentDescription = "关闭队列") }
            }
        }
        Spacer(Modifier.height(10.dp))
        when {
            loading && queue == null -> Column(
                modifier = Modifier.fillMaxWidth().padding(vertical = 36.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                LoadingIndicator(modifier = Modifier.size(36.dp))
                Spacer(Modifier.height(8.dp))
                Text("正在读取队列…", style = MaterialTheme.typography.bodyMedium, fontFamily = FontStore.mixed(400))
            }
            error != null && queue == null -> Column(
                modifier = Modifier.fillMaxWidth().padding(vertical = 28.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                SymbolIcon("error", size = 36.dp, tint = MaterialTheme.colorScheme.error)
                Spacer(Modifier.height(8.dp))
                Text("队列加载失败", style = MaterialTheme.typography.titleSmallEmphasized, fontFamily = FontStore.mixed(600))
                Spacer(Modifier.height(4.dp))
                Text(
                    error,
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                )
                Spacer(Modifier.height(10.dp))
                FilledTonalButton(onClick = onRetry, shape = RoundedCornerShape(50)) {
                    SymbolIcon("refresh", size = 18.dp)
                    Spacer(Modifier.width(6.dp))
                    Text("重试", fontFamily = FontStore.mixed(500))
                }
            }
            queue == null || queue.items.isEmpty() -> Column(
                modifier = Modifier.fillMaxWidth().padding(vertical = 36.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                SymbolIcon("queue_music", size = 40.dp, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.height(8.dp))
                Text("队列为空", style = MaterialTheme.typography.titleMediumEmphasized, fontFamily = FontStore.mixed(600))
                Spacer(Modifier.height(4.dp))
                Text(
                    "从曲库、首页或搜索选择歌曲后会出现在这里。",
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontStore.mixed(400),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            else -> LazyColumn(
                modifier = Modifier.fillMaxWidth().heightIn(max = 460.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                itemsIndexed(queue.items, key = { idx, item -> "${item.videoId}-$idx" }) { idx, item ->
                    val current = idx == (queue.index ?: -1) || (queue.index == null && item.videoId.isNotBlank() && item.videoId == currentVideoId)
                    Surface(
                        onClick = { if (!current) onJump(idx) },
                        modifier = Modifier.fillMaxWidth().accessibleLabel(
                            "${if (current) "正在播放，" else ""}${item.title.ifBlank { "未知曲目" }}，${item.artist.ifBlank { "未知艺人" }}",
                        ),
                        shape = RoundedCornerShape(16.dp),
                        color = if (current) MaterialTheme.colorScheme.secondaryContainer else MaterialTheme.colorScheme.surfaceContainerLow,
                        tonalElevation = 0.dp,
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Box(modifier = Modifier.width(24.dp), contentAlignment = Alignment.Center) {
                                if (current) {
                                    SymbolIcon("equalizer", size = 20.dp, tint = MaterialTheme.colorScheme.primary)
                                } else {
                                    Text(
                                        "${idx + 1}",
                                        style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                                        fontFamily = FontStore.roboto(500),
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                            }
                            CoverArt(loader, item.coverUrl, size = "w60", modifier = Modifier.size(44.dp), corner = 10.dp)
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    item.title.ifBlank { "未知曲目" },
                                    style = MaterialTheme.typography.bodyLargeEmphasized,
                                    fontFamily = FontStore.mixed(if (current) 700 else 500),
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    item.artist.ifBlank { "未知艺人" },
                                    style = MaterialTheme.typography.bodySmall,
                                    fontFamily = FontStore.mixed(400),
                                    color = if (current) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            if (item.durationS > 0) {
                                Text(
                                    formatClock(item.durationS * 1000L),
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
            }
        }
    }
}

internal fun formatClock(ms: Long): String {
    val total = (ms.coerceAtLeast(0L) / 1000L).toInt()
    val m = total / 60
    val s = total % 60
    return "$m:${s.toString().padStart(2, '0')}"
}
