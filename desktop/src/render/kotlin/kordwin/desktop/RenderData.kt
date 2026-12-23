package kordwin.desktop

/**
 * Static data used exclusively by the offscreen render target
 * (Main.kt --render-dir -> KordwinRoot(renderPage != null)).
 * It is never referenced by the production sidecar/IPC path.
 */
object RenderData {
    private fun track(
        id: String,
        title: String,
        artist: String,
        duration: Int,
        kind: String = "song",
        subtitle: String = "",
    ) = TrackItem(
        id = id,
        kind = kind,
        browseId = id,
        videoId = if (kind == "song") id else null,
        title = title,
        subtitle = subtitle.ifBlank { artist },
        artist = artist,
        durationS = duration,
        coverUrl = null,
    )

    private val songs = listOf(
        track("demo-track-01", "晨雾里的车站", "林间电台", 214),
        track("demo-track-02", "晚风与霓虹", "北岸乐队", 198),
        track("demo-track-03", "纸飞机航线", "小岛合唱团", 242),
        track("demo-track-04", "雨后的天台", "灰色容器", 186),
        track("demo-track-05", "星河慢车", "海岸线", 231),
        track("demo-track-06", "安静的午后", "日光室内乐", 205),
    )

    private val playlists = listOf(
        track("demo-pl-01", "每日灵感", "为你推荐", 0, "playlist", "30 首 · 私人歌单"),
        track("demo-pl-02", "深夜工作台", "Kordwin", 0, "playlist", "42 首 · 私人歌单"),
        track("demo-pl-03", "公路与海", "林间电台", 0, "playlist", "26 首 · 歌单"),
        track("demo-pl-04", "轻电子收藏", "北岸乐队", 0, "playlist", "18 首 · 歌单"),
    )

    private val albums = listOf(
        track("demo-al-01", "城市清晨", "林间电台", 0, "album", "2024 · 专辑"),
        track("demo-al-02", "海岸线", "海岸线", 0, "album", "2023 · 专辑"),
        track("demo-al-03", "纸飞机航线", "小岛合唱团", 0, "album", "2025 · 专辑"),
    )

    private val artists = listOf(
        track("demo-ar-01", "林间电台", "唱作人", 0, "artist", "120 万月听众"),
        track("demo-ar-02", "北岸乐队", "乐队", 0, "artist", "86 万月听众"),
        track("demo-ar-03", "海岸线", "乐队", 0, "artist", "64 万月听众"),
    )

    val library = LibraryData(
        playlists = playlists,
        likedSongs = songs,
        albums = albums,
        artists = artists,
        songs = songs,
    )

    val home = PageData(
        title = "首页",
        sections = listOf(
            SectionData(
                title = "为你推荐",
                shelfKind = "musicCarouselShelfRenderer",
                items = playlists,
            ),
            SectionData(
                title = "快速选听",
                shelfKind = "musicCarouselShelfRenderer",
                items = songs,
            ),
            SectionData(
                title = "新发行",
                shelfKind = "musicCarouselShelfRenderer",
                items = albums,
            ),
        ),
    )

    val explore = PageData(
        title = "探索",
        sections = listOf(
            SectionData(
                title = "心情与流派",
                shelfKind = "musicCarouselShelfRenderer",
                items = listOf(
                    track("FEmusic_moods_and_genres_category_pop", "流行", "分类", 0, "explore_category", "热门流行"),
                    track("FEmusic_moods_and_genres_category_rock", "摇滚", "分类", 0, "explore_category", "经典与独立"),
                    track("FEmusic_moods_and_genres_category_jazz", "爵士", "分类", 0, "explore_category", "深夜氛围"),
                    track("FEmusic_moods_and_genres_category_electronic", "电子", "分类", 0, "explore_category", "律动与合成器"),
                ),
            ),
            SectionData(
                title = "精选歌单",
                shelfKind = "musicCarouselShelfRenderer",
                items = playlists,
            ),
            SectionData(
                title = "热门艺人",
                shelfKind = "musicCarouselShelfRenderer",
                items = artists,
            ),
        ),
    )

    val search = SearchData(
        top = track("demo-al-01", "城市清晨", "林间电台", 0, "album", "专辑 · 2024"),
        albums = albums,
        artists = artists,
        playlists = playlists,
        songs = songs,
        videos = songs.take(2).map { it.copy(id = "${it.id}-video", kind = "video") },
    )

    val detail = DetailData(
        kind = "playlist",
        id = "VLPLdemoR2bPlaylist",
        title = "深夜工作台",
        subtitle = "Kordwin · 私人歌单",
        description = "专注与放松之间的平衡：独立流行、轻电子与室内乐。",
        coverUrl = null,
        trackCount = songs.size,
        tracks = songs,
        albums = albums.take(2),
        singles = songs.take(3),
    )

    val queue = QueueData(
        items = songs.map {
            QueueItem(
                videoId = it.videoId ?: "",
                title = it.title,
                artist = it.artist,
                durationS = it.durationS ?: 0,
                coverUrl = null,
            )
        },
        index = 1,
        shuffle = true,
        repeat = "all",
    )

    val playback = PlaybackState(
        state = "playing",
        videoId = "demo-track-02",
        title = "晚风与霓虹",
        artist = "北岸乐队",
        coverUrl = null,
        durationMs = 198_000L,
        positionMs = 78_000L,
        volume = 0.72f,
        muted = false,
        queueIndex = 1,
        queueLen = 6,
        shuffle = true,
        repeat = "all",
    )

    val lyrics = LyricsData(
        videoId = "demo-track-02",
        status = "ok",
        text = """晚风穿过霓虹的街
把未说完的话吹远
我们沿着海岸慢慢走
听见城市在身后睡去

灯光落在旧站台
列车带走今天的疲倦
如果明天依然很长
就把这首歌留给夜晚

晚风穿过霓虹的街
而你仍在我的身边""",
    )

    val proxy = ProxyData(
        mode = "manual",
        displayMode = "rule",
        scheme = "socks5",
        host = "127.0.0.1",
        port = 1080,
        username = "",
        hasPassword = true,
        authOn = true,
        rules = listOf(
            ProxyRule("*.googlevideo.com", "proxy"),
            ProxyRule("*.local", "direct"),
        ),
        timeoutMs = 8000L,
        summary = "手动 SOCKS5 127.0.0.1:1080 · 2 条规则",
        relayReady = true,
    )

    val hello = HelloInfo(
        protocolVersion = "1.0",
        appVersion = BuildInfo.APP_VERSION,
        stage = BuildInfo.STAGE,
        buildId = "render000",
        dataDir = "C:\\Users\\preview\\AppData\\Roaming\\Kordwin",
        cmpUiLog = "C:\\Users\\preview\\AppData\\Roaming\\Kordwin\\logs\\cmp-ui.log",
        sidecarStderrLog = "C:\\Users\\preview\\AppData\\Roaming\\Kordwin\\logs\\sidecar-stderr.log",
        logsDir = "C:\\Users\\preview\\AppData\\Roaming\\Kordwin\\logs",
        capabilities = listOf("library", "search", "home", "explore", "detail", "playback", "queue", "lyrics", "proxy", "diag", "media"),
    )
}
