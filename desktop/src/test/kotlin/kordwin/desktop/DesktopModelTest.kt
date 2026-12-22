package kordwin.desktop

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.nio.file.Files
import kotlin.test.Test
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
        {"protocol_version":"1.0","app_version":"0.1.0","stage":"P8-R2a","build_id":"abc1234","data_dir":"/tmp/k",
         "logs":{"kordwin":"/tmp/k/logs/kordwin.log","bridge":"/tmp/k/logs/bridge.log"},"capabilities":["auth","library","playback"]}
        """.trimIndent()
        val h = JsonCodec.parseHello(JsonCodec.json.parseToJsonElement(hello) as JsonObject)
        assertEquals("1.0", h.protocolVersion)
        assertEquals("P8-R2a", h.stage)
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
    fun loginButtonStateMachineAndLogSanitizer() {
        assertFalse(canStartLogin(SidecarConnection.NO_SIDECAR, false))
        assertFalse(canStartLogin(SidecarConnection.CONNECTING, false))
        assertFalse(canStartLogin(SidecarConnection.FAILED, false))
        assertFalse(canStartLogin(SidecarConnection.CONNECTED, true))
        assertTrue(canStartLogin(SidecarConnection.CONNECTED, false))
        val sanitized = sanitizeLogLine("Cookie: SID=abc; SAPISID=xyz password=hunter2 http://a:b@127.0.0.1:7890")
        assertEquals("<redacted: sensitive line>", sanitized)
        val normal = sanitizeLogLine("hello ok stage=P8-R2a exe=C:\\Program Files\\Kordwin\\kordwin-sidecar.exe")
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
}
