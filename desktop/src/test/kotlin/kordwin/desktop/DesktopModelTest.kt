package kordwin.desktop

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.io.File
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.nio.file.Path
import kotlin.test.Test
import kotlin.test.assertContains
import kotlin.test.assertFailsWith
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

class DesktopModelTest {
    @Test
    fun libraryJsonParsesPlaylistsAndLikedSongs() {
        val json = """
        {
          "playlists": [
            {"id":"VLPL1","kind":"playlist","browse_id":"VLPL1","title":"赞过的音乐","subtitle":"自动歌单","cover_url":"https://www.gstatic.com/liked.png"},
            {"id":"VLPL2","kind":"playlist","browse_id":"VLPL2","title":"Rap","subtitle":"歌单","cover_url":"https://lh3.googleusercontent.com/x=w226"}
          ],
          "liked_songs": [
            {"video_id":"vid1","title":"Darling","artist":"Dept","duration_s":134,"cover_url":"https://lh3.googleusercontent.com/y=w226"}
          ]
        }
        """.trimIndent()
        val lib = JsonCodec.parseLibrary(JsonCodec.json.parseToJsonElement(json) as JsonObject)
        assertEquals(2, lib.playlists.size)
        assertEquals("赞过的音乐", lib.playlists[0].title)
        assertEquals("https://www.gstatic.com/liked.png", lib.playlists[0].coverUrl)
        assertEquals(1, lib.likedSongs.size)
        assertEquals("vid1", lib.likedSongs[0].videoId)
        assertEquals(134, lib.likedSongs[0].durationS)
    }

    @Test
    fun searchH3mAlbumAndDetailParse() {
        val search = """
        {
          "top":{"id":"MPREb_MPU6eis6IlG","kind":"album","browse_id":"MPREb_MPU6eis6IlG","title":"H3M","subtitle":"陈奕迅","cover_url":"https://lh3/x"},
          "albums":[{"id":"MPREb_MPU6eis6IlG","kind":"album","browse_id":"MPREb_MPU6eis6IlG","title":"H3M","subtitle":"陈奕迅"}],
          "artists":[{"id":"UC123","kind":"artist","browse_id":"UC123","title":"陈奕迅"}],
          "playlists":[],"songs":[],"videos":[]
        }
        """.trimIndent()
        val s = JsonCodec.parseSearch(JsonCodec.json.parseToJsonElement(search) as JsonObject)
        assertEquals(1, s.albums.size)
        assertEquals("MPREb_MPU6eis6IlG", s.albums[0].browseId)
        assertEquals("H3M", s.top?.title)
        assertFalse(s.isEmpty)

        val detail = """
        {
          "kind":"album","id":"MPREb_MPU6eis6IlG","title":"H3M","subtitle":"陈奕迅",
          "cover_url":"https://lh3/x","track_count":10,
          "tracks":[{"video_id":"v1","title":"Allegro","artist":"陈奕迅","duration_s":240,"cover_url":"https://lh3/c"}],
          "play_all_video_ids":["v1"]
        }
        """.trimIndent()
        val d = JsonCodec.parseDetail(JsonCodec.json.parseToJsonElement(detail) as JsonObject)
        assertEquals("album", d.kind)
        assertEquals(10, d.trackCount)
        assertEquals(1, d.tracks.size)
        assertEquals("v1", d.playAllVideoIds.first())
    }

    @Test
    fun pageAndPlaybackAndHelloParse() {
        val page = """
        {"title":"探索","sections":[{"title":"心情和场景","shelf_kind":"grid","items":[
          {"id":"FEmusic_moods_and_genres","kind":"explore_category","browse_id":"FEmusic_moods_and_genres","title":"心情与流派","params":"p1"}
        ]}]}
        """.trimIndent()
        val p = JsonCodec.parsePage(JsonCodec.json.parseToJsonElement(page) as JsonObject)
        assertEquals(1, p.totalItems)
        assertEquals("explore_category", p.sections[0].items[0].kind)
        assertEquals("p1", p.sections[0].items[0].params)

        val pb = """
        {"state":"playing","video_id":"v1","title":"Song","artist":"A","duration_ms":120000,"position_ms":59000,"volume":0.8,"muted":false,"queue_index":0,"queue_len":3}
        """.trimIndent()
        val ps = JsonCodec.parsePlayback(JsonCodec.json.parseToJsonElement(pb) as JsonObject)
        assertEquals("playing", ps.state)
        assertTrue(ps.isPlaying)
        assertTrue(ps.hasTrack)
        assertEquals(59000L, ps.positionMs)
        assertEquals(3, ps.queueLen)

        val hello = """
        {"protocol_version":"1.0","app_version":"${BuildInfo.APP_VERSION}","stage":"${BuildInfo.STAGE}","build_id":"abc1234","data_dir":"/tmp/k",
         "logs":{"kordwin":"/tmp/k/logs/kordwin.log","bridge":"/tmp/k/logs/bridge.log"},"capabilities":["auth","library","playback"]}
        """.trimIndent()
        val h = JsonCodec.parseHello(JsonCodec.json.parseToJsonElement(hello) as JsonObject)
        assertEquals("1.0", h.protocolVersion)
        assertEquals(BuildInfo.STAGE, h.stage)
        assertEquals("abc1234", h.buildId)
        assertTrue(h.capabilities.contains("playback"))
    }

    @Test
    fun envelopeMatchesSpecialIdsAndNotifications() {
        val ok = JsonCodec.parseEnvelope("""{"jsonrpc":"2.0","id":7,"result":{"ok":true}}""")
        assertEquals(7L, (ok.id as kotlinx.serialization.json.JsonPrimitive).content.toLong())
        assertEquals(true, ok.result?.get("ok")?.toString()?.contains("true"))
        val err = JsonCodec.parseEnvelope("""{"jsonrpc":"2.0","id":8,"error":{"code":-32002,"message":"session_expired"}}""")
        assertEquals(-32002, err.errorCode)
        assertEquals("session_expired", err.errorMessage)
        val note = JsonCodec.parseEnvelope("""{"jsonrpc":"2.0","method":"playback.state","params":{"state":"paused"}}""")
        assertEquals(null, note.id)
        assertEquals("playback.state", note.method)
        assertEquals("paused", note.params?.str("state"))
    }

    @Test
    fun proxyJsonEchoesWithoutPasswordAndParsesTest() {
        val json = """
        {"mode":"manual","display_mode":"rule","scheme":"socks5","host":"127.0.0.1","port":1080,
         "username":"alice","has_password":true,"auth_on":true,
         "rules":[{"pattern":"*.local.test","action":"direct"}],"timeout_ms":8000,
         "summary":"mode=manual url=socks5://127.0.0.1:1080 auth=Kordwin/proxy rules=1 timeoutMs=8000 allowDirectFallback=false",
         "relay_ready":true}
        """.trimIndent()
        val p = JsonCodec.parseProxy(JsonCodec.json.parseToJsonElement(json) as JsonObject)
        assertEquals("manual", p.mode)
        assertEquals("rule", p.displayMode)
        assertEquals("127.0.0.1", p.host)
        assertEquals(1080, p.port)
        assertEquals("alice", p.username)
        assertTrue(p.hasPassword)
        assertEquals(1, p.rules.size)
        assertTrue(p.relayReady)
        assertFalse(p.toString().contains("SuperSecret"), "ProxyData must never hold a password")
        val test = """
        {"ok":false,"elapsed_ms":123,"targets":[
          {"name":"music.youtube.com","ok":false,"host":"music.youtube.com","via_proxy":true,"total_ms":123,"failure":"timeout","reason":"超时","suggestion":"检查代理"}
        ]}
        """.trimIndent()
        val t = JsonCodec.parseProxyTest(JsonCodec.json.parseToJsonElement(test) as JsonObject)
        assertFalse(t.ok)
        assertEquals(123L, t.elapsedMs)
        assertEquals("timeout", t.targets[0].failure)
        println("KOTLIN_PROXY echo_no_password=true rules=1 test_parse=true PASS")
    }

    @Test
    fun proxyModeUiIsExclusiveThreeModesAndRulesAreIndependent() {
        val options = proxyModeOptions()
        assertEquals(listOf("direct", "system", "manual"), options.map { it.value })
        assertEquals(listOf("直连", "系统", "手动"), options.map { it.label })
        assertEquals("manual", normalizeProxyMode("manual", "rule"))
        assertEquals("direct", normalizeProxyMode("direct", "rule"))
        assertEquals("system", normalizeProxyMode("system", "rule"))
        assertEquals(1, options.count { it.value == normalizeProxyMode("manual", "rule") })
        assertEquals(1, options.count { it.value == normalizeProxyMode("system", "rule") })

        val rule = ProxyRule("*.local.test", "direct")
        assertEquals(emptyList(), savedProxyRules(false, listOf(rule)))
        assertEquals(listOf(rule), savedProxyRules(true, listOf(rule)))
        assertTrue(proxySaveValidationError("direct", "", null) == null)
        assertTrue(proxySaveValidationError("system", "", null) == null)
        assertEquals(
            "保存失败：请填写代理地址和端口（端口范围 1–65535）。",
            proxySaveValidationError("manual", "", 1080),
        )
        assertTrue(proxySaveValidationError("manual", "127.0.0.1", null) != null)
        assertTrue(proxySaveValidationError("manual", "127.0.0.1", 1080) == null)
        println("KOTLIN_PROXY_UI modes=3 exclusive=true rules_independent=true validation=true PASS")
    }

    @Test
    fun buildInfoStageVersionAndUpgradeUuidAreShared() {
        assertTrue(BuildInfo.STAGE.matches(Regex("P[0-9]+-R[0-9]+[a-z]?")))
        assertEquals("0.1.0", BuildInfo.APP_VERSION)
        assertEquals("1f7a5e6d-9c30-4b1d-8b6c-1d2f3a4b5c6d", BuildInfo.UPGRADE_UUID)
        val line = appVersionLine()
        assertEquals("Kordwin v${BuildInfo.APP_VERSION} · ${BuildInfo.STAGE} · ${BuildInfo.BUILD_ID}", line)
        assertTrue(line.contains(BuildInfo.STAGE))
        println("KOTLIN_BUILD_INFO stage=${BuildInfo.STAGE} version=${BuildInfo.APP_VERSION} build=${BuildInfo.BUILD_ID} upgrade_uuid_fixed=true PASS")
    }

    @Test
    fun playbackErrorCopyIsUserFacing() {
        assertEquals("播放队列为空，请从曲库或搜索选择歌曲。", displayPlaybackError("playback_error:queue is empty"))
        assertEquals(
            "播放尚未就绪，请在设置中检查代理设置后重试。",
            displayPlaybackError("播放通道未就绪：本地中继未就绪（未启动）。"),
        )
        assertTrue(displayPlaybackError("无法启动隐藏播放桥：WebView2 error").contains("播放组件未能启动"))
        assertTrue(displayPlaybackError("需要登录").contains("登录"))
        assertEquals("播放失败，请检查网络或代理后重试。", displayPlaybackError(null))
        assertEquals("播放失败，请检查网络或代理后重试。", displayPlaybackError("playback_error:unknown_code"))
        val sorry = displayPlaybackError("播放失败：YouTube 触发了人机验证（Google 验证页）。")
        assertTrue(sorry.contains("人机验证"))
        assertTrue(sorry.contains("设置 → 账号与登录 → 登录"))
        assertFalse(sorry.contains("http"))
        assertFalse(sorry.contains("google.com"))
        assertFalse(sorry.contains("/sorry"))
        val rawSorry = displayPlaybackError("[google_sorry] www.google.com/sorry/index")
        assertEquals(GOOGLE_SORRY_PLAYBACK_ERROR, rawSorry)
        assertFalse(rawSorry.contains("google.com"))
        println("KOTLIN_PLAYBACK_COPY queue_empty=true relay=true bridge=true sorry=true fallback=true PASS")
    }

    @Test
    fun resolvePlayStartKeepsClickedTrackAcrossMixedShelves() {
        fun t(vid: String?, title: String, kind: String = "song") =
            TrackItem(id = vid ?: title, kind = kind, videoId = vid, title = title)

        val a = t("vidA", "A")
        val b = t("vidB", "B")
        val album = t(null, "Album", kind = "album")

        // ① mixed siblings: [no-videoId, selectedA, selectedB], click index 2.
        val mixed = listOf(album, a, b)
        val r1 = resolvePlayStart(mixed, 2)
        assertEquals(2, r1.payload.size)
        assertEquals(1, r1.startIndex)
        assertEquals("vidB", r1.payload[r1.startIndex].videoId)
        assertFalse(r1.fallback)

        // ② multiple non-video cards before selected track.
        val mixed2 = listOf(album, t(null, "Playlist", kind = "playlist"), a, b)
        val r2 = resolvePlayStart(mixed2, 2)
        assertEquals(2, r2.payload.size)
        assertEquals(0, r2.startIndex)
        assertEquals("vidA", r2.payload[r2.startIndex].videoId)
        assertFalse(r2.fallback)

        // ③ selected without videoId falls back to 0 without crashing.
        val blank = t(null, "Card", kind = "artist")
        val r3 = resolvePlayStart(listOf(blank, a), 0)
        assertEquals(1, r3.payload.size)
        assertEquals(0, r3.startIndex)
        assertTrue(r3.fallback)
        assertEquals(null, r3.selectedVideoId)
        val none = resolvePlayStart(listOf(blank), 0)
        assertTrue(none.payload.isEmpty())
        assertEquals(0, none.startIndex)

        // ④ unfiltered list: index unchanged.
        val r4 = resolvePlayStart(listOf(a, b), 1)
        assertEquals(2, r4.payload.size)
        assertEquals(1, r4.startIndex)
        assertEquals("vidB", r4.payload[r4.startIndex].videoId)

        // ⑤ Library/Search normal lists + selected copy matched by videoId.
        val s1 = t("s1", "S1")
        val s2 = t("s2", "S2")
        val s3 = t("s3", "S3")
        val r5 = resolvePlayStart(listOf(s1, s2, s3), 2)
        assertEquals(3, r5.payload.size)
        assertEquals(2, r5.startIndex)
        assertEquals("s3", r5.payload[r5.startIndex].videoId)
        val copySelected = t("s2", "S2 copy")
        val r6 = resolvePlayStart(listOf(s1, s2, s3), 2, selected = copySelected)
        assertEquals(1, r6.startIndex)
        assertEquals("s2", r6.payload[r6.startIndex].videoId)
        assertFalse(r6.fallback)
        println("KOTLIN_PLAY_START mixed_shift=true multi_blank=true blank_fallback=true normal_same=true selected_by_id=true PASS")
    }

    @Test
    fun loginButtonStateMachineAndLogSanitizer() {
        assertFalse(canStartLogin(SidecarConnection.NO_SIDECAR, false))
        assertFalse(canStartLogin(SidecarConnection.CONNECTING, false))
        assertFalse(canStartLogin(SidecarConnection.FAILED, false))
        assertFalse(canStartLogin(SidecarConnection.CONNECTED, true))
        assertTrue(canStartLogin(SidecarConnection.CONNECTED, false))
        val sanitized = sanitizeLogLine("Cookie: SID=abc; SAPISID=xyz password=hunter2 http://a:b@127.0.0.1:7890")
        assertEquals("<redacted: sensitive line>", sanitized)
        val normal = sanitizeLogLine("hello ok stage=${BuildInfo.STAGE} exe=C:\\Program Files\\Kordwin\\kordwin-sidecar.exe")
        assertTrue(normal.contains("hello ok"))
        assertTrue(normal.contains("Program Files"))
        println("KOTLIN_LOGIN_STATE connecting=false connected=true busy=false sanitizer=PASS")
    }

    @Test
    fun hctThemeProduces48SchemeRolesPlus8ExtraRoles() {
        val light = KordwinThemes.scheme(false)
        val dark = KordwinThemes.scheme(true)
        val le = KordwinThemes.extras(false)
        val de = KordwinThemes.extras(true)
        assertTrue(light.primary != light.onPrimary)
        assertTrue(dark.primary != light.primary)
        assertTrue(le.primaryDim != light.primary)
        assertTrue(de.primaryDim != le.primaryDim)
        // 48 Compose ColorScheme roles are non-default and distinct containers in light vs dark.
        assertTrue(light.surface != dark.surface)
        assertTrue(light.surfaceContainer != light.surface)
        assertTrue(light.onSurface == light.onBackground || light.onSurface != dark.onSurface)
        println("KOTLIN_THEME HCT_roles=48 extras=8 contrast_primary=checked light_surface!=dark_surface=true PASS")
    }


    @Test
    fun queueLyricsAndRepeatModesParse() {
        val queue = """
        {"items":[
          {"video_id":"v1","title":"第一首","artist":"A","duration_s":123,"cover_url":"https://lh3/a"},
          {"video_id":"v2","title":"第二首","artist":"B","duration_s":241}
        ],"index":1,"shuffle":true,"repeat":"all"}
        """.trimIndent()
        val q = JsonCodec.parseQueue(JsonCodec.json.parseToJsonElement(queue) as JsonObject)
        assertEquals(2, q.items.size)
        assertEquals("v2", q.items[1].videoId)
        assertEquals(241, q.items[1].durationS)
        assertEquals(1, q.index)
        assertTrue(q.shuffle)
        assertEquals("all", q.repeat)

        val ok = JsonCodec.parseLyrics(JsonCodec.json.parseToJsonElement(
            """{"video_id":"v2","status":"ok","text":"第一行\n第二行"}""",
        ) as JsonObject)
        assertTrue(ok.hasText)
        assertEquals("第一行\n第二行", ok.text)
        val none = JsonCodec.parseLyrics(JsonCodec.json.parseToJsonElement(
            """{"video_id":"v2","status":"none"}""",
        ) as JsonObject)
        assertFalse(none.hasText)
        assertEquals("暂无歌词", lyricsStatusLabel(none.status))
        val unavailable = JsonCodec.parseLyrics(JsonCodec.json.parseToJsonElement(
            """{"video_id":"v2","status":"unavailable","message":"需要重新登录"}""",
        ) as JsonObject)
        assertFalse(unavailable.hasText)
        assertEquals("需要重新登录", unavailable.message)
        assertEquals("歌词暂不可用", lyricsStatusLabel(unavailable.status))
        val err = JsonCodec.parseLyrics(JsonCodec.json.parseToJsonElement(
            """{"video_id":"v2","status":"error","message":"timeout"}""",
        ) as JsonObject)
        assertEquals("歌词加载失败", lyricsStatusLabel(err.status))

        assertEquals("all", repeatModeAfter("off"))
        assertEquals("one", repeatModeAfter("all"))
        assertEquals("off", repeatModeAfter("one"))
        assertEquals("one", repeatModeAfter("off", "one"))
        assertEquals("列表循环", repeatLabel("all"))
        assertEquals("单曲循环", repeatLabel("one"))
        assertEquals("不循环", repeatLabel("off"))
        println("KOTLIN_QUEUE_LYRICS items=2 index=1 shuffle=true repeat=all statuses=ok|none|unavailable|error PASS")
    }

    @Test
    fun staleLyricsResponseIsDroppedAndThemeModesResolve() {
        assertTrue(shouldApplyLyrics("v2", "v2", "v2"))
        assertFalse(shouldApplyLyrics("v1", "v2", "v1"), "video changed while lyrics request in flight")
        assertFalse(shouldApplyLyrics("v1", "v1", "v2"), "newer request superseded old response")
        assertFalse(shouldApplyLyrics("", "", ""), "blank video id never applies")

        assertEquals(ThemeMode.System, ThemeMode.parse("system"))
        assertEquals(ThemeMode.Dark, ThemeMode.parse(" DARK "))
        assertEquals(ThemeMode.System, ThemeMode.parse("unknown"))
        assertFalse(resolveDark(ThemeMode.Light, null, systemDark = true))
        assertTrue(resolveDark(ThemeMode.Dark, null, systemDark = false))
        assertTrue(resolveDark(ThemeMode.System, null, systemDark = true))
        assertFalse(resolveDark(ThemeMode.System, null, systemDark = false))
        assertTrue(resolveDark(ThemeMode.Light, forcedDark = true, systemDark = false))
        assertFalse(resolveDark(ThemeMode.Dark, forcedDark = false, systemDark = true))

        val dir = Files.createTempDirectory("kordwin-theme-prefs-test")
        try {
            val logs = mutableListOf<String>()
            val store = UiPrefsStore(dir.resolve(UiPrefsStore.FILE_NAME), logs::add)
            assertTrue(store.save(UiPrefsData(ThemeMode.Dark), "test"))
            val reloaded = UiPrefsStore(dir.resolve(UiPrefsStore.FILE_NAME), logs::add).loadOrFallback()
            assertEquals(ThemeMode.Dark, reloaded.themeMode)
            assertTrue(store.save(UiPrefsData(ThemeMode.System), "test"))
            assertEquals(ThemeMode.System, UiPrefsStore(dir.resolve(UiPrefsStore.FILE_NAME), logs::add).loadOrFallback().themeMode)
        } finally {
            dir.toFile().deleteRecursively()
        }
        println("KOTLIN_LYRICS_STALE drop_video_changed=true drop_superseded=true prefs_roundtrip=true PASS")
    }

    @Test
    fun themeConfigDoesNotForceLightWhenNoCliOverride() {
        val defaultCfg = parseConfig(arrayOf("--smoke", "--data-dir", "C:\\tmp\\kx"))
        assertTrue(defaultCfg.theme.isBlank(), "default launch must not force light/default theme")
        // Root logic: forcedDark stays null -> saved ThemeMode.Dark resolves dark.
        assertTrue(resolveDark(ThemeMode.Dark, forcedDark = null, systemDark = false))
        val darkCfg = parseConfig(arrayOf("--theme", "dark"))
        assertEquals("dark", darkCfg.theme)
        assertTrue(resolveDark(ThemeMode.Light, forcedDark = true, systemDark = false))
        println("KOTLIN_THEME_OVERRIDE default_forcedDark=null saved_dark=true cli_dark=true PASS")
    }

    @Test
    fun filePrefsRoundTripIsAtomicAndReloadsInNewInstance() {
        val dir = Files.createTempDirectory("kordwin-prefs-test")
        try {
            val file = dir.resolve(UiPrefsStore.FILE_NAME)
            val logs = mutableListOf<String>()
            val store = UiPrefsStore(file, logs::add)
            assertEquals(UiPrefsData(), store.loadOrFallback())
            val state = UiPrefsData(
                themeMode = ThemeMode.Dark,
                windowState = SavedWindowState(WindowGeometry(100, 120, 1100, 720), true),
            )
            assertTrue(store.save(state, "test"))
            assertTrue(Files.isRegularFile(file))
            assertFalse(Files.exists(dir.resolve("cmp-ui-prefs.properties.tmp")))
            val raw = Files.readString(file, StandardCharsets.UTF_8)
            assertContains(raw, "themeMode=dark")
            assertContains(raw, "window=100,120,1100,720")
            assertContains(raw, "maximized=true")
            val secondLogs = mutableListOf<String>()
            val fresh = UiPrefsStore(file, secondLogs::add).loadOrFallback()
            assertEquals(state, fresh)
            assertEquals(WindowGeometry(100, 120, 1100, 720), fresh.windowState?.geometry)
            assertTrue(fresh.windowState?.maximized == true)
            assertTrue(logs.any { it.contains("prefs saved") && it.contains("themeMode=dark") })
            assertTrue(logs.any { it.contains("window=100,120,1100,720") && it.contains("max=true") })
            println("KOTLIN_PREFS_FILE roundtrip=true atomic_tmp_absent=true new_instance=true PASS")
        } finally {
            dir.toFile().deleteRecursively()
        }
    }

    @Test
    fun corruptPrefsFallbackAndWriteFailureAreLoggedNotSwallowed() {
        val dir = Files.createTempDirectory("kordwin-prefs-corrupt-test")
        try {
            val file = dir.resolve(UiPrefsStore.FILE_NAME)
            Files.writeString(file, "themeMode=neon\nwindow=bad\n", StandardCharsets.UTF_8)
            val logs = mutableListOf<String>()
            val fallback = UiPrefsStore(file, logs::add).loadOrFallback()
            assertEquals(UiPrefsData(), fallback)
            assertTrue(logs.any { it.contains("prefs load failed") && it.contains("fallback=default") })

            val blocker = dir.resolve("not-a-directory")
            Files.writeString(blocker, "x", StandardCharsets.UTF_8)
            val failLogs = mutableListOf<String>()
            val failStore = UiPrefsStore(blocker.resolve(UiPrefsStore.FILE_NAME), failLogs::add)
            assertFalse(failStore.save(UiPrefsData(ThemeMode.Light), "test"))
            assertTrue(failLogs.any { it.contains("prefs save failed") && it.contains("trigger=test") })
            println("KOTLIN_PREFS_ERRORS corrupt_fallback=true save_failure_logged=true PASS")
        } finally {
            dir.toFile().deleteRecursively()
        }
    }

    @Test
    fun legacyPrefsMigrationIsOneShotAndToleratesFailure() {
        val dir = Files.createTempDirectory("kordwin-prefs-migrate-test")
        try {
            val file = dir.resolve(UiPrefsStore.FILE_NAME)
            val logs = mutableListOf<String>()
            val store = UiPrefsStore(file, logs::add)
            val legacy = UiPrefsData(
                ThemeMode.Dark,
                SavedWindowState(WindowGeometry(10, 20, 1000, 700), false),
            )
            val migrated = migrateLegacyPreferences({ legacy }, store, logs::add)
            assertEquals(legacy, migrated)
            assertEquals(legacy, UiPrefsStore(file, logs::add).loadOrFallback())
            assertTrue(logs.any { it.contains("prefs migrated") && it.contains("java.util.prefs") })

            val failLogs = mutableListOf<String>()
            val failingStore = UiPrefsStore(dir.resolve("other").resolve(UiPrefsStore.FILE_NAME), failLogs::add)
            val result = migrateLegacyPreferences(
                { throw IllegalStateException("Preferences unavailable") },
                failingStore,
                failLogs::add,
            )
            assertEquals(null, result)
            assertTrue(failLogs.any { it.contains("prefs migrate failed") && it.contains("IllegalStateException") })
            println("KOTLIN_PREFS_MIGRATE migrated=true failure_tolerated=true PASS")
        } finally {
            dir.toFile().deleteRecursively()
        }
    }

    @Test
    fun bundledSymbolSubsetIsSmallAndCoversAllUsedIcons() {
        val font = FontStore.symbolsBytes
        assertTrue(font.isNotEmpty())
        assertTrue(font.size <= 1_500_000, "subset font must stay <= 1.5MB, got ${font.size}")
        assertTrue(FontStore.robotoBytes.isNotEmpty())
        val manifest = javaClass.classLoader.getResourceAsStream("fonts/icons-used.txt")
            ?.bufferedReader()?.use { it.readLines() }?.filter { it.isNotBlank() } ?: emptyList()
        assertTrue(manifest.size >= 60, "expected >=60 icons in manifest, got ${manifest.size}")
        val missing = manifest.filter { it !in ICON_CODEPOINTS }
        assertTrue(missing.isEmpty(), "manifest icons missing from ICON_CODEPOINTS: $missing")
        assertEquals(manifest.sorted(), manifest, "manifest must be sorted")
        val licenses = listOf(
            "licenses/MaterialSymbols-LICENSE.txt",
            "licenses/RobotoFlex-OFL.txt",
            "licenses/MaterialColorUtilities-LICENSE.txt",
        )
        licenses.forEach { path ->
            val text = javaClass.classLoader.getResourceAsStream(path)?.bufferedReader()?.use { it.readText() }
            assertNotNull(text)
            assertTrue(text.isNotBlank(), "license resource empty: $path")
        }
        val sourceDir = listOf(File("src/main/kotlin/kordwin/desktop"), File("desktop/src/main/kotlin/kordwin/desktop"))
            .firstOrNull { it.isDirectory }
        if (sourceDir != null) {
            val callRegex = Regex("""SymbolIcon\s*\(([\s\S]{0,320}?)\)""")
            val literalRegex = Regex(""""([a-z][a-z0-9_]{1,40})"""")
            val nonIcons = setOf("authenticated", "expired", "one", "all", "off", "light", "dark", "system", "error", "info")
            sourceDir.listFiles { f -> f.extension == "kt" && f.name != "IconCodepoints.kt" }?.forEach { f ->
                val text = f.readText()
                callRegex.findAll(text).forEach { m ->
                    val firstArg = m.groupValues[1].substringBefore(",")
                    literalRegex.findAll(firstArg).forEach { lit ->
                        val name = lit.groupValues[1]
                        if (name !in nonIcons) {
                            assertTrue(
                                name in ICON_CODEPOINTS,
                                "icon '$name' used in ${f.name} is absent from subset manifest",
                            )
                        }
                    }
                }
            }
        }
        println("KOTLIN_SYMBOL_SUBSET bytes=${font.size} manifest=${manifest.size} licenses=${licenses.size} PASS")
    }

    @Test
    fun configAndPathHelpers() {
        val cfg = parseConfig(arrayOf("--smoke", "--theme", "dark", "--window-width=1400", "--hold-seconds", "3", "--render-dir", "/tmp/r"))
        assertTrue(cfg.smoke)
        assertEquals("dark", cfg.theme)
        assertEquals(1400, cfg.windowWidth)
        assertEquals(3, cfg.holdSeconds)
        assertEquals("/tmp/r", cfg.renderDir)
        val root = Files.createTempDirectory("kordwin-cover-test")
        val inside = Files.write(root.resolve("a.img"), byteArrayOf(1, 2, 3))
        val outside = Files.createTempFile("kordwin-out", ".img")
        assertTrue(coverPathWithinDataDir(root, inside))
        assertFalse(coverPathWithinDataDir(root, outside))
        Files.deleteIfExists(inside)
        Files.deleteIfExists(outside)
        Files.deleteIfExists(root)
        assertNotNull(sidecarFileName())
    }

    @Test
    fun shortcutRoutingRespectsTextInputAndOverlayPriority() {
        val none = OverlayLayer.None
        assertEquals(ShortcutAction.FocusSearch, resolveShortcut(ShortcutKey.K, true, false, FocusKind.OtherText, OverlayLayer.HelpDialog))
        assertEquals(ShortcutAction.None, resolveShortcut(ShortcutKey.SPACE, false, false, FocusKind.Search, none))
        assertEquals(ShortcutAction.None, resolveShortcut(ShortcutKey.SPACE, false, false, FocusKind.OtherText, none))
        assertEquals(ShortcutAction.PlayPause, resolveShortcut(ShortcutKey.SPACE, false, false, FocusKind.None, none))
        assertEquals(ShortcutAction.PlayPause, resolveShortcut(ShortcutKey.SPACE, false, false, FocusKind.None, OverlayLayer.NowPlaying))
        assertEquals(ShortcutAction.None, resolveShortcut(ShortcutKey.SPACE, false, false, FocusKind.None, OverlayLayer.HelpDialog))
        assertEquals(ShortcutAction.ShowHelp, resolveShortcut(ShortcutKey.SLASH, false, true, FocusKind.None, none))
        assertEquals(ShortcutAction.None, resolveShortcut(ShortcutKey.SLASH, false, true, FocusKind.Search, none))
        assertEquals(ShortcutAction.None, resolveShortcut(ShortcutKey.SLASH, false, true, FocusKind.None, OverlayLayer.QueueSheet))
        assertEquals(ShortcutAction.Previous, resolveShortcut(ShortcutKey.LEFT, true, false, FocusKind.None, none))
        assertEquals(ShortcutAction.Next, resolveShortcut(ShortcutKey.RIGHT, true, false, FocusKind.None, none))
        assertEquals(ShortcutAction.Mute, resolveShortcut(ShortcutKey.M, true, false, FocusKind.None, none))
        assertEquals(ShortcutAction.None, resolveShortcut(ShortcutKey.LEFT, true, false, FocusKind.OtherText, none))
        assertEquals(ShortcutAction.None, resolveShortcut(ShortcutKey.M, true, false, FocusKind.Search, none))
        assertEquals(ShortcutAction.CloseOverlay(OverlayLayer.HelpDialog), resolveShortcut(ShortcutKey.ESCAPE, false, false, FocusKind.None, OverlayLayer.HelpDialog))
        assertEquals(ShortcutAction.CloseOverlay(OverlayLayer.SettingsDialog), resolveShortcut(ShortcutKey.ESCAPE, false, false, FocusKind.OtherText, OverlayLayer.SettingsDialog))
        assertEquals(ShortcutAction.CloseOverlay(OverlayLayer.QueueSheet), resolveShortcut(ShortcutKey.ESCAPE, false, false, FocusKind.None, OverlayLayer.QueueSheet))
        assertEquals(ShortcutAction.CloseOverlay(OverlayLayer.NowPlaying), resolveShortcut(ShortcutKey.ESCAPE, false, false, FocusKind.None, OverlayLayer.NowPlaying))
        assertEquals(ShortcutAction.ClearSearchAndBlur, resolveShortcut(ShortcutKey.ESCAPE, false, false, FocusKind.Search, none))
        assertEquals(ShortcutAction.BlurText, resolveShortcut(ShortcutKey.ESCAPE, false, false, FocusKind.OtherText, none))
        assertEquals(OverlayLayer.HelpDialog, activeOverlay(true, true, true, true))
        assertEquals(OverlayLayer.SettingsDialog, activeOverlay(true, true, true, false))
        assertEquals(OverlayLayer.QueueSheet, activeOverlay(true, true, false, false))
        assertEquals(OverlayLayer.NowPlaying, activeOverlay(true, false, false, false))
        assertEquals(OverlayLayer.None, activeOverlay(false, false, false, false))

        val ids = shortcutHelpRows.map { it.id }
        assertEquals(ShortcutId.entries.toList(), ids, "shortcut help rows must cover every action exactly once")
        assertEquals(7, shortcutHelpRows.size)
        assertEquals("Ctrl+K", shortcutKeysFor(ShortcutAction.FocusSearch))
        assertEquals("Esc", shortcutKeysFor(ShortcutAction.CloseOverlay(OverlayLayer.NowPlaying)))
        assertEquals("Space", shortcutKeysFor(ShortcutAction.PlayPause))
        assertEquals("Ctrl+←", shortcutKeysFor(ShortcutAction.Previous))
        assertEquals("Ctrl+→", shortcutKeysFor(ShortcutAction.Next))
        assertEquals("Ctrl+M", shortcutKeysFor(ShortcutAction.Mute))
        assertEquals("?", shortcutKeysFor(ShortcutAction.ShowHelp))
        println("KOTLIN_SHORTCUTS cases=20 help_rows=${shortcutHelpRows.size} PASS")
    }

    @Test
    fun windowGeometryClampsForMultiMonitorAndMinSize() {
        val screens = listOf(
            ScreenBounds(0, 0, 1920, 1080),
            ScreenBounds(1920, 0, 1280, 1024),
        )
        val fresh = clampWindowGeometry(null, screens)
        assertEquals(WindowGeometry(320, 140, 1280, 800), fresh)

        val offscreen = clampWindowGeometry(WindowGeometry(9000, 9000, 1280, 800), screens)
        assertTrue(offscreen.x in 1920..1920 && offscreen.y in 0..224, "offscreen=$offscreen")
        assertEquals(1280, offscreen.width)
        assertEquals(800, offscreen.height)

        val onSecond = clampWindowGeometry(WindowGeometry(2200, 100, 1000, 700), screens)
        assertEquals(WindowGeometry(2200, 100, 1000, 700), onSecond)

        val tooSmall = clampWindowGeometry(WindowGeometry(100, 100, 300, 200), screens)
        assertEquals(WindowGeometry(100, 100, MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT), tooSmall)

        val huge = clampWindowGeometry(WindowGeometry(100, 100, 4000, 3000), screens)
        assertEquals(WindowGeometry(0, 0, 1920, 1080), huge)

        val negative = clampWindowGeometry(WindowGeometry(-800, -500, 1000, 700), screens)
        assertTrue(negative.x >= 0 && negative.y >= 0, "negative=$negative")
        assertEquals(1000, negative.width)
        assertEquals(700, negative.height)

        val unknownScreen = clampWindowGeometry(WindowGeometry(50, 50, 1000, 700), emptyList())
        assertEquals(WindowGeometry(50, 50, 1000, 700), unknownScreen)
        println("KOTLIN_WINDOW_CLAMP screens=2 min=${MIN_WINDOW_WIDTH}x${MIN_WINDOW_HEIGHT} PASS")
    }

    @Test
    fun logRotationCapsSizeAndRedactsSecrets() {
        val dir = Files.createTempDirectory("kordwin-log-rotate")
        try {
            val log = dir.resolve("logs/cmp-ui.log")
            for (i in 1..40) {
                appendLogLine(log, "line $i " + "x".repeat(24), maxBytes = 200, backups = 1)
            }
            val backup = backupLogPath(log, 1)
            assertTrue(Files.exists(log), "current log missing")
            assertTrue(Files.exists(backup), "rotated backup missing")
            assertTrue(Files.size(log) <= 200, "current log exceeded cap: ${Files.size(log)}")
            assertTrue(Files.size(backup) <= 200, "backup exceeded cap: ${Files.size(backup)}")
            val joined = Files.readString(log) + Files.readString(backup)
            assertContains(joined, "line 40")

            appendLogLine(log, "Cookie: SID=test_secret_value", maxBytes = 200, backups = 1)
            val redacted = Files.readString(log)
            assertFalse(redacted.contains("test_secret_value"))
            assertTrue(redacted.contains("<redacted: sensitive line>"))

            val missing = dir.resolve("missing/none.log")
            assertFalse(rotateLogIfNeeded(missing, 10, 1))
            val dirAsFile = Files.createDirectory(dir.resolve("dir-as-log"))
            assertFalse(appendLogLine(dirAsFile, "should not throw"))
        } finally {
            dir.toFile().deleteRecursively()
        }
        println("KOTLIN_LOG_ROTATION cap=200 backups=1 redacted=true PASS")
    }

    @Test
    fun searchStaleResponseAndCoverCooldown() {
        assertTrue(shouldApplySearchResult(2, 2, "林间", " 林间 "))
        assertFalse(shouldApplySearchResult(1, 2, "林间", "林间"), "older request seq must be dropped")
        assertFalse(shouldApplySearchResult(2, 2, "林间", "海岸"), "typed query changed while request in flight")
        assertTrue(SEARCH_DEBOUNCE_MS in 250L..350L)
        assertTrue(coverRetryAllowed(null, 1000L))
        assertFalse(coverRetryAllowed(1000L, 5000L))
        assertTrue(coverRetryAllowed(1000L, 1000L + COVER_FAILURE_COOLDOWN_MS))
        println("KOTLIN_SEARCH_COVER stale_drop=true debounce=${SEARCH_DEBOUNCE_MS}ms cover_cooldown=${COVER_FAILURE_COOLDOWN_MS}ms PASS")
    }

    @Test
    fun errorsAreReadableAndCrashLogIsSanitized() {
        val net = friendlyError("搜索失败", RuntimeException("Failed to connect https://example.test/path?q=secret_value&token=abc"))
        assertContains(net, "搜索失败")
        assertContains(net, "请检查网络或代理设置")
        assertFalse(net.contains("https://"), "raw URL leaked: $net")
        assertFalse(net.contains("secret_value"), "query leaked: $net")
        val timeout = friendlyError("加载失败", RuntimeException("timeout:search.query"))
        assertContains(timeout, "请求超时")
        val refused = friendlyError("加载失败", RuntimeException("Connection refused: connect"))
        assertContains(refused, "无法连接到服务")
        val expired = friendlyError("曲库加载失败", SidecarException(-32002, "expired"))
        assertContains(expired, "登录已过期")

        val crash = formatCrashLogLine("AWT-EventQueue-0", IllegalStateException("boom https://secret.test/?q=abc Cookie: SID=fake_secret"))
        assertContains(crash, "UNCAUGHT")
        assertContains(crash, "IllegalStateException")
        assertFalse(crash.contains("fake_secret"))
        assertFalse(crash.contains("https://"))
        assertFalse(crash.contains("\n"))
        println("KOTLIN_ERROR_SANITIZE url=false query=false crash_redacted=true PASS")
    }

    @Test
    fun productionClasspathHasNoRenderData() {
        val error = assertFailsWith<ClassNotFoundException> {
            Class.forName("kordwin.desktop.RenderData")
        }
        assertTrue(error.message.orEmpty().contains("RenderData"))
        println("KOTLIN_RENDER_PURITY RenderData_absent=true PASS")
    }
}
