package kordwin.desktop

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull

data class TrackItem(
    val id: String = "",
    val kind: String = "unknown",
    val browseId: String? = null,
    val videoId: String? = null,
    val title: String = "",
    val subtitle: String = "",
    val artist: String = "",
    val durationS: Int? = null,
    val coverUrl: String? = null,
    val params: String? = null,
    val pageType: String? = null,
    val icon: String? = null,
)

data class LibraryData(
    val playlists: List<TrackItem> = emptyList(),
    val likedSongs: List<TrackItem> = emptyList(),
    val albums: List<TrackItem> = emptyList(),
    val artists: List<TrackItem> = emptyList(),
    val songs: List<TrackItem> = emptyList(),
)

data class SearchData(
    val top: TrackItem? = null,
    val albums: List<TrackItem> = emptyList(),
    val artists: List<TrackItem> = emptyList(),
    val playlists: List<TrackItem> = emptyList(),
    val songs: List<TrackItem> = emptyList(),
    val videos: List<TrackItem> = emptyList(),
) {
    val isEmpty: Boolean
        get() = top == null && albums.isEmpty() && artists.isEmpty() &&
            playlists.isEmpty() && songs.isEmpty() && videos.isEmpty()
}

data class SectionData(
    val title: String = "",
    val shelfKind: String = "",
    val items: List<TrackItem> = emptyList(),
)

data class PageData(
    val title: String = "",
    val browseId: String? = null,
    val sections: List<SectionData> = emptyList(),
) {
    val totalItems: Int get() = sections.sumOf { it.items.size }
}

data class DetailData(
    val kind: String = "",
    val id: String = "",
    val title: String = "",
    val subtitle: String = "",
    val description: String? = null,
    val coverUrl: String? = null,
    val trackCount: Int = 0,
    val tracks: List<TrackItem> = emptyList(),
    val albums: List<TrackItem> = emptyList(),
    val singles: List<TrackItem> = emptyList(),
    val playlists: List<TrackItem> = emptyList(),
    val playAllVideoIds: List<String> = emptyList(),
)

data class PlaybackState(
    val state: String = "idle",
    val videoId: String? = null,
    val title: String = "",
    val artist: String = "",
    val coverUrl: String? = null,
    val durationMs: Long = 0L,
    val positionMs: Long = 0L,
    val volume: Float = 0.8f,
    val muted: Boolean = false,
    val error: String? = null,
    val queueIndex: Int? = null,
    val queueLen: Int = 0,
    val shuffle: Boolean = false,
    val repeat: String = "off",
) {
    val isPlaying: Boolean get() = state == "playing"
    val isPaused: Boolean get() = state == "paused"
    val isLoading: Boolean get() = state == "loading" || state == "buffering"
    val isError: Boolean get() = state == "error"
    val hasTrack: Boolean get() = !videoId.isNullOrEmpty()
}

data class QueueItem(
    val videoId: String = "",
    val title: String = "",
    val artist: String = "",
    val durationS: Int = 0,
    val coverUrl: String? = null,
)

data class QueueData(
    val items: List<QueueItem> = emptyList(),
    val index: Int? = null,
    val shuffle: Boolean = false,
    val repeat: String = "off",
)

data class LyricsData(
    val videoId: String = "",
    val status: String = "none",
    val text: String = "",
    val message: String = "",
) {
    val hasText: Boolean get() = status == "ok" && text.isNotBlank()
}

data class HelloInfo(
    val protocolVersion: String = "",
    val appVersion: String = "",
    val stage: String = "",
    val buildId: String = "",
    val dataDir: String = "",
    val kordwinLog: String = "",
    val bridgeLog: String = "",
    val cmpUiLog: String = "",
    val sidecarStderrLog: String = "",
    val logsDir: String = "",
    val capabilities: List<String> = emptyList(),
)

data class ProxyRule(val pattern: String = "", val action: String = "proxy")

data class ProxyData(
    val mode: String = "direct",
    val displayMode: String = "direct",
    val scheme: String = "socks5",
    val host: String = "",
    val port: Int? = null,
    val username: String = "",
    val hasPassword: Boolean = false,
    val authOn: Boolean = false,
    val rules: List<ProxyRule> = emptyList(),
    val timeoutMs: Long = 8000,
    val summary: String = "",
    val relayReady: Boolean = false,
) {
    val isRuleMode: Boolean get() = rules.isNotEmpty() || displayMode == "rule"
}

data class DiagnosticTarget(
    val name: String = "",
    val ok: Boolean = false,
    val host: String = "",
    val viaProxy: Boolean = false,
    val totalMs: Long = 0,
    val httpStatus: Int? = null,
    val failure: String? = null,
    val reason: String = "",
    val suggestion: String = "",
)

data class ProxyTestData(
    val ok: Boolean = false,
    val elapsedMs: Long = 0,
    val targets: List<DiagnosticTarget> = emptyList(),
)

fun canStartLogin(connection: SidecarConnection, busy: Boolean): Boolean =
    connection == SidecarConnection.CONNECTED && !busy

data class ProxyModeOption(val value: String, val label: String)

fun proxyModeOptions(): List<ProxyModeOption> = listOf(
    ProxyModeOption("direct", "直连"),
    ProxyModeOption("system", "系统"),
    ProxyModeOption("manual", "手动"),
)

/** Select exactly one of the three user-facing modes; legacy display_mode "rule" never adds a fourth. */
fun normalizeProxyMode(mode: String?, displayMode: String? = null): String {
    if (mode == "direct" || mode == "system" || mode == "manual") return mode
    return if (displayMode == "system" || displayMode == "manual") displayMode else "direct"
}

fun savedProxyRules(enabled: Boolean, rules: List<ProxyRule>): List<ProxyRule> =
    if (enabled) rules else emptyList()

fun proxySaveValidationError(mode: String, host: String, port: Int?): String? {
    if (mode != "manual") return null
    if (host.isBlank() || port == null || port !in 1..65535) {
        return "保存失败：请填写代理地址和端口（端口范围 1–65535）。"
    }
    return null
}

const val GOOGLE_SORRY_PLAYBACK_ERROR =
    "播放失败：YouTube 触发了人机验证，请到设置 → 账号与登录 → 登录完成验证后重试，或更换代理网络后重试。"

data class ResolvedPlayStart(
    val payload: List<TrackItem>,
    val startIndex: Int,
    val selectedVideoId: String?,
    val fallback: Boolean,
)

/**
 * Resolve the playable payload + start index without losing the clicked item:
 * mixed shelves contain non-song cards (no videoId); filtering them out must
 * never shift the start index onto a different song. Prefer object identity,
 * then a unique/first matching videoId; selected without videoId falls back to 0.
 */
fun resolvePlayStart(
    tracks: List<TrackItem>,
    startIndex: Int,
    selected: TrackItem? = null,
): ResolvedPlayStart {
    val payload = tracks.filter { !it.videoId.isNullOrBlank() }
    if (payload.isEmpty()) return ResolvedPlayStart(emptyList(), 0, null, true)
    val target = selected ?: tracks.getOrNull(startIndex)
    val selectedVideoId = target?.videoId?.takeIf { it.isNotBlank() }
    val byIdentity = target?.let { t -> payload.indexOfFirst { it === t } } ?: -1
    val byVideoId = selectedVideoId?.let { id -> payload.indexOfFirst { it.videoId == id } } ?: -1
    val resolved = when {
        byIdentity >= 0 -> byIdentity
        byVideoId >= 0 -> byVideoId
        else -> 0
    }
    return ResolvedPlayStart(
        payload = payload,
        startIndex = resolved,
        selectedVideoId = selectedVideoId,
        fallback = byIdentity < 0 && byVideoId < 0,
    )
}

fun appVersionLine(): String =
    "Kordwin v${BuildInfo.APP_VERSION} · ${BuildInfo.STAGE} · ${BuildInfo.BUILD_ID}"

fun displayPlaybackError(raw: String?): String {
    val text = raw?.trim().orEmpty()
    if (text.isEmpty()) return "播放失败，请检查网络或代理后重试。"
    val lower = text.lowercase()
    return when {
        lower.contains("queue is empty") || text.contains("队列为空") ->
            "播放队列为空，请从曲库或搜索选择歌曲。"
        text.contains("本地中继未就绪") ->
            "播放尚未就绪，请在设置中检查代理设置后重试。"
        text.contains("隐藏播放桥") || lower.contains("webview2") ->
            "播放组件未能启动，请检查系统组件或重新安装完整包后重试。"
        lower.contains("google_sorry") || text.contains("人机验证") || text.contains("Google 验证页") ->
            GOOGLE_SORRY_PLAYBACK_ERROR
        text.contains("登录") || lower.contains("login") || lower.contains("not logged") ->
            "需要登录后才能播放，请先在设置中登录。"
        text.startsWith("播放失败") || (text.startsWith("播放") && !text.contains("playback_error:")) -> text
        else -> "播放失败，请检查网络或代理后重试。"
    }
}

data class Envelope(
    val id: JsonElement? = null,
    val method: String? = null,
    val result: JsonObject? = null,
    val params: JsonObject? = null,
    val errorCode: Int? = null,
    val errorMessage: String? = null,
)

object JsonCodec {
    val json = Json { ignoreUnknownKeys = true; isLenient = true }

    fun parseEnvelope(line: String): Envelope {
        val obj = json.parseToJsonElement(line).jsonObject
        val id = obj["id"]?.takeIf { it !is JsonNull }
        val err = obj["error"] as? JsonObject
        return Envelope(
            id = id,
            method = obj.str("method"),
            result = obj["result"] as? JsonObject,
            params = obj["params"] as? JsonObject,
            errorCode = err?.int("code"),
            errorMessage = err?.str("message"),
        )
    }

    fun parseTrack(obj: JsonObject): TrackItem = TrackItem(
        id = obj.str("id") ?: obj.str("browse_id") ?: obj.str("video_id") ?: "",
        kind = obj.str("kind") ?: "unknown",
        browseId = obj.str("browse_id"),
        videoId = obj.str("video_id"),
        title = obj.str("title") ?: "",
        subtitle = obj.str("subtitle") ?: "",
        artist = obj.str("artist") ?: obj.str("subtitle") ?: "",
        durationS = obj.int("duration_s"),
        coverUrl = obj.str("cover_url"),
        params = obj.str("params"),
        pageType = obj.str("page_type"),
        icon = obj.str("icon"),
    )

    fun parseTrackList(obj: JsonObject, key: String): List<TrackItem> =
        (obj["$key"] as? JsonArray)?.mapNotNull { (it as? JsonObject)?.let(::parseTrack) } ?: emptyList()

    fun parseLibrary(obj: JsonObject): LibraryData = LibraryData(
        playlists = parseTrackList(obj, "playlists"),
        likedSongs = parseTrackList(obj, "liked_songs"),
        albums = parseTrackList(obj, "albums"),
        artists = parseTrackList(obj, "artists"),
        songs = parseTrackList(obj, "songs"),
    )

    fun parseSearch(obj: JsonObject): SearchData = SearchData(
        top = (obj["top"] as? JsonObject)?.let(::parseTrack),
        albums = parseTrackList(obj, "albums"),
        artists = parseTrackList(obj, "artists"),
        playlists = parseTrackList(obj, "playlists"),
        songs = parseTrackList(obj, "songs"),
        videos = parseTrackList(obj, "videos"),
    )

    fun parsePage(obj: JsonObject): PageData = PageData(
        title = obj.str("title") ?: "",
        browseId = obj.str("browse_id"),
        sections = (obj["sections"] as? JsonArray)?.mapNotNull { el ->
            (el as? JsonObject)?.let { s ->
                SectionData(
                    title = s.str("title") ?: "",
                    shelfKind = s.str("shelf_kind") ?: "",
                    items = (s["items"] as? JsonArray)?.mapNotNull { (it as? JsonObject)?.let(::parseTrack) } ?: emptyList(),
                )
            }
        } ?: emptyList(),
    )

    fun parseDetail(obj: JsonObject): DetailData = DetailData(
        kind = obj.str("kind") ?: "",
        id = obj.str("id") ?: "",
        title = obj.str("title") ?: "",
        subtitle = obj.str("subtitle") ?: "",
        description = obj.str("description"),
        coverUrl = obj.str("cover_url"),
        trackCount = obj.int("track_count") ?: 0,
        tracks = parseTrackList(obj, "tracks"),
        albums = parseTrackList(obj, "albums"),
        singles = parseTrackList(obj, "singles"),
        playlists = parseTrackList(obj, "playlists"),
        playAllVideoIds = (obj["play_all_video_ids"] as? JsonArray)?.mapNotNull { it.jsonPrimitive.content } ?: emptyList(),
    )

    fun parsePlayback(obj: JsonObject): PlaybackState = PlaybackState(
        state = obj.str("state") ?: "idle",
        videoId = obj.str("video_id"),
        title = obj.str("title") ?: "",
        artist = obj.str("artist") ?: "",
        coverUrl = obj.str("cover_url"),
        durationMs = obj.long("duration_ms") ?: 0L,
        positionMs = obj.long("position_ms") ?: 0L,
        volume = (obj.double("volume") ?: 0.8).toFloat(),
        muted = obj.bool("muted") ?: false,
        error = obj.str("error"),
        queueIndex = obj.int("queue_index"),
        queueLen = obj.int("queue_len") ?: 0,
        shuffle = obj.bool("shuffle") ?: false,
        repeat = obj.str("repeat") ?: "off",
    )

    fun parseQueue(obj: JsonObject): QueueData = QueueData(
        items = (obj["items"] as? JsonArray)?.mapNotNull { el ->
            (el as? JsonObject)?.let { q ->
                QueueItem(
                    videoId = q.str("video_id") ?: "",
                    title = q.str("title") ?: "",
                    artist = q.str("artist") ?: "",
                    durationS = q.int("duration_s") ?: 0,
                    coverUrl = q.str("cover_url"),
                )
            }
        } ?: emptyList(),
        index = obj.int("index"),
        shuffle = obj.bool("shuffle") ?: false,
        repeat = obj.str("repeat") ?: "off",
    )

    fun parseLyrics(obj: JsonObject): LyricsData = LyricsData(
        videoId = obj.str("video_id") ?: "",
        status = obj.str("status") ?: "none",
        text = obj.str("text") ?: "",
        message = obj.str("message") ?: "",
    )

    fun parseHello(obj: JsonObject): HelloInfo {
        val logs = obj["logs"] as? JsonObject
        return HelloInfo(
            protocolVersion = obj.str("protocol_version") ?: "",
            appVersion = obj.str("app_version") ?: "",
            stage = obj.str("stage") ?: "",
            buildId = obj.str("build_id") ?: "",
            dataDir = obj.str("data_dir") ?: "",
            kordwinLog = logs?.str("kordwin") ?: "",
            bridgeLog = logs?.str("bridge") ?: "",
            cmpUiLog = logs?.str("cmp_ui") ?: "",
            sidecarStderrLog = logs?.str("sidecar_stderr") ?: "",
            logsDir = logs?.str("dir") ?: "",
            capabilities = (obj["capabilities"] as? JsonArray)?.mapNotNull { it.jsonPrimitive.content } ?: emptyList(),
        )
    }

    fun parseProxy(obj: JsonObject): ProxyData = ProxyData(
        mode = obj.str("mode") ?: "direct",
        displayMode = obj.str("display_mode") ?: obj.str("mode") ?: "direct",
        scheme = obj.str("scheme") ?: "socks5",
        host = obj.str("host") ?: "",
        port = obj.int("port"),
        username = obj.str("username") ?: "",
        hasPassword = obj.bool("has_password") ?: false,
        authOn = obj.bool("auth_on") ?: false,
        rules = (obj["rules"] as? JsonArray)?.mapNotNull { el ->
            (el as? JsonObject)?.let { r -> ProxyRule(r.str("pattern") ?: "", r.str("action") ?: "proxy") }
        } ?: emptyList(),
        timeoutMs = obj.long("timeout_ms") ?: 8000L,
        summary = obj.str("summary") ?: "",
        relayReady = obj.bool("relay_ready") ?: false,
    )

    fun parseProxyTest(obj: JsonObject): ProxyTestData = ProxyTestData(
        ok = obj.bool("ok") ?: false,
        elapsedMs = obj.long("elapsed_ms") ?: 0L,
        targets = (obj["targets"] as? JsonArray)?.mapNotNull { el ->
            (el as? JsonObject)?.let { t ->
                DiagnosticTarget(
                    name = t.str("name") ?: "",
                    ok = t.bool("ok") ?: false,
                    host = t.str("host") ?: "",
                    viaProxy = t.bool("via_proxy") ?: false,
                    totalMs = t.long("total_ms") ?: 0L,
                    httpStatus = t.int("http_status"),
                    failure = t.str("failure"),
                    reason = t.str("reason") ?: "",
                    suggestion = t.str("suggestion") ?: "",
                )
            }
        } ?: emptyList(),
    )
}

fun shouldApplyLyrics(requestedVideoId: String, currentVideoId: String?, activeRequestVideoId: String?): Boolean =
    requestedVideoId.isNotBlank() && requestedVideoId == currentVideoId && requestedVideoId == activeRequestVideoId

fun repeatModeAfter(current: String, action: String = "cycle"): String = when (action) {
    "cycle" -> when (current) {
        "off" -> "all"
        "all" -> "one"
        else -> "off"
    }
    "off", "all", "one" -> action
    else -> "off"
}

fun repeatLabel(repeat: String): String = when (repeat) {
    "all" -> "列表循环"
    "one" -> "单曲循环"
    else -> "不循环"
}

fun lyricsStatusLabel(status: String): String = when (status) {
    "ok" -> "歌词已加载"
    "none" -> "暂无歌词"
    "unavailable" -> "歌词暂不可用"
    "error" -> "歌词加载失败"
    "loading" -> "正在加载歌词…"
    else -> "尚未加载歌词"
}

fun JsonObject.str(key: String): String? =
    (this[key] as? kotlinx.serialization.json.JsonPrimitive)?.takeIf { it !is JsonNull }?.content

fun JsonObject.int(key: String): Int? =
    (this[key] as? kotlinx.serialization.json.JsonPrimitive)?.intOrNull

fun JsonObject.long(key: String): Long? =
    (this[key] as? kotlinx.serialization.json.JsonPrimitive)?.longOrNull

fun JsonObject.double(key: String): Double? =
    (this[key] as? kotlinx.serialization.json.JsonPrimitive)?.doubleOrNull

fun JsonObject.bool(key: String): Boolean? =
    (this[key] as? kotlinx.serialization.json.JsonPrimitive)?.booleanOrNull

const val SEARCH_DEBOUNCE_MS = 300L

fun shouldApplySearchResult(
    requestSeq: Int,
    latestSeq: Int,
    requestQuery: String,
    currentQuery: String,
): Boolean = requestSeq == latestSeq && requestQuery == currentQuery.trim()
