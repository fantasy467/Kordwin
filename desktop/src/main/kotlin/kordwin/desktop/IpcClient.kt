package kordwin.desktop

import com.sun.jna.Library
import com.sun.jna.Memory
import com.sun.jna.Native
import com.sun.jna.Pointer
import com.sun.jna.win32.StdCallLibrary
import java.io.BufferedReader
import java.io.BufferedWriter
import java.io.File
import java.io.InputStreamReader
import java.io.OutputStreamWriter
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.nio.file.Path
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put

enum class SidecarConnection {
    CONNECTING,
    CONNECTED,
    DISCONNECTED,
    RESTARTING,
    FAILED,
    NO_SIDECAR,
}

class SidecarException(val code: Int, message: String) : Exception(message)

fun defaultDataDir(): Path {
    val env = System.getenv("KORDWIN_DATA_DIR")?.takeIf { it.isNotBlank() }
    if (env != null) return Path.of(env)
    val os = System.getProperty("os.name").lowercase()
    if (os.contains("win")) {
        val local = System.getenv("LOCALAPPDATA")?.takeIf { it.isNotBlank() }
        if (local != null) return Path.of(local).resolve("Kordwin")
    }
    val xdg = System.getenv("XDG_DATA_HOME")?.takeIf { it.isNotBlank() }
    if (xdg != null) return Path.of(xdg).resolve("kordwin")
    val home = System.getProperty("user.home")
    return Path.of(home, ".local", "share", "kordwin")
}

fun isWindows(): Boolean = System.getProperty("os.name").lowercase().contains("win")

fun sidecarFileName(): String = if (isWindows()) "kordwin-sidecar.exe" else "kordwin-sidecar"

fun locateSidecar(override: Path? = null): Path? {
    val name = sidecarFileName()
    val candidates = mutableListOf<Path>()
    if (override != null) candidates.add(override)
    System.getenv("KORDWIN_SIDECAR")?.takeIf { it.isNotBlank() }?.let { candidates.add(Path.of(it)) }
    System.getProperty("kordwin.sidecar")?.takeIf { it.isNotBlank() }?.let { candidates.add(Path.of(it)) }
    System.getProperty("jpackage.app-path")?.takeIf { it.isNotBlank() }?.let {
        Path.of(it).parent?.resolve(name)?.let { p -> candidates.add(p) }
    }
    System.getProperty("compose.application.resources.dir")?.takeIf { it.isNotBlank() }?.let {
        Path.of(it).parent?.resolve(name)?.let { p -> candidates.add(p) }
    }
    runCatching {
        ProcessHandle.current().info().command().orElse("")?.takeIf { it.isNotBlank() }?.let { cmd ->
            var p: Path? = Path.of(cmd).parent
            repeat(5) {
                val d = p
                if (d != null) {
                    candidates.add(d.resolve(name))
                    p = d.parent
                }
            }
        }
        val code = Path.of(SidecarClient::class.java.protectionDomain.codeSource.location.toURI())
        var dir: Path? = if (Files.isDirectory(code)) code else code.parent
        repeat(6) {
            val d = dir
            if (d != null) {
                candidates.add(d.resolve(name))
                candidates.add(d.resolve("app").resolve(name))
                candidates.add(d.resolve("target").resolve("x86_64-pc-windows-gnu").resolve("release").resolve(name))
                candidates.add(d.resolve("target").resolve("release").resolve(name))
                dir = d.parent
            }
        }
    }
    Path.of(System.getProperty("user.dir")).let { cwd ->
        candidates.add(cwd.resolve(name))
        candidates.add(cwd.resolve("..").normalize().resolve("target/x86_64-pc-windows-gnu/release").resolve(name))
        candidates.add(cwd.resolve("..").normalize().resolve("target/release").resolve(name))
    }
    return candidates.firstOrNull { Files.isRegularFile(it) && Files.isExecutable(it) }
}

/** Windows Job Object with JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE. No-op on other OSes. */
private interface Kernel32Job : StdCallLibrary {
    fun CreateJobObjectW(lpJobAttributes: Pointer?, lpName: Pointer?): Pointer?
    fun SetInformationJobObject(hJob: Pointer, infoClass: Int, lpInfo: Pointer, cb: Int): Boolean
    fun AssignProcessToJobObject(hJob: Pointer, hProcess: Pointer): Boolean
    fun OpenProcess(desiredAccess: Int, inheritHandle: Boolean, pid: Int): Pointer?
    fun CloseHandle(hObject: Pointer): Boolean
}

class WinJobObject {
    private val lib: Kernel32Job?
    private var handle: Pointer? = null

    init {
        if (isWindows()) {
            val loaded = runCatching { Native.load("kernel32", Kernel32Job::class.java) }.getOrNull()
            lib = loaded
            if (loaded != null) {
                val h = loaded.CreateJobObjectW(null, null)
                if (h != null) {
                    // JOBOBJECT_EXTENDED_LIMIT_INFORMATION on x64: LimitFlags at byte 16, size 144.
                    val mem = Memory(144)
                    mem.clear()
                    mem.setInt(16, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE)
                    val ok = loaded.SetInformationJobObject(
                        h,
                        JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                        mem,
                        144,
                    )
                    if (ok) handle = h else loaded.CloseHandle(h)
                }
            }
        } else {
            lib = null
        }
    }

    val active: Boolean get() = handle != null

    fun assign(process: Process): Boolean {
        val h = handle ?: return false
        val l = lib ?: return false
        val hp = l.OpenProcess(PROCESS_SET_QUOTA or PROCESS_TERMINATE, false, process.pid().toInt()) ?: return false
        return try {
            l.AssignProcessToJobObject(h, hp)
        } finally {
            l.CloseHandle(hp)
        }
    }

    fun close() {
        val h = handle ?: return
        handle = null
        lib?.CloseHandle(h)
    }

    private companion object {
        const val JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE = 8192
        const val JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS = 9
        const val PROCESS_SET_QUOTA = 256
        const val PROCESS_TERMINATE = 1
    }
}

class SidecarClient(
    val dataDir: Path = defaultDataDir(),
    private val sidecarOverride: Path? = null,
    private val autoStart: Boolean = true,
) {
    val connection = MutableStateFlow(SidecarConnection.CONNECTING)
    val hello = MutableStateFlow<HelloInfo?>(null)
    val authState = MutableStateFlow("anonymous")
    val library = MutableStateFlow<LibraryData?>(null)
    val playback = MutableStateFlow(PlaybackState())
    val lastNotice = MutableStateFlow<String?>(null)

    private val nextId = AtomicLong(1)
    private val pending = ConcurrentHashMap<Long, CompletableDeferred<JsonObject>>()
    private val stopping = AtomicBoolean(false)
    private val restarts = AtomicLong(0)
    private val restarting = AtomicBoolean(false)
    private val job = WinJobObject()
    @Volatile private var process: Process? = null
    @Volatile private var writer: BufferedWriter? = null
    @Volatile private var stderrLog: File? = null

    companion object {
        const val MAX_RESTARTS = 3
    }

    init {
        if (autoStart) startAsync()
    }

    fun startAsync() {
        if (stopping.get()) return
        connection.value = SidecarConnection.CONNECTING
        Thread({ spawnAndHandshake(false) }, "kordwin-sidecar-boot").apply { isDaemon = true }.start()
    }

    /** Manual reconnect from Settings: resets the automatic restart budget. */
    fun reconnect() {
        if (stopping.get()) return
        restarts.set(0)
        killCurrent()
        startAsync()
    }

    private fun spawnAndHandshake(isRestart: Boolean): Boolean {
        val exe = locateSidecar(sidecarOverride)
        if (exe == null) {
            connection.value = SidecarConnection.NO_SIDECAR
            lastNotice.value = "未找到 kordwin-sidecar 可执行文件。下一步：重新安装完整包或检查应用目录。"
            return false
        }
        return try {
            Files.createDirectories(dataDir.resolve("logs"))
            stderrLog = dataDir.resolve("logs").resolve("sidecar-stderr.log").toFile()
            val pb = ProcessBuilder(exe.toAbsolutePath().toString(), "--data-dir", dataDir.toAbsolutePath().toString())
            pb.environment()["KORDWIN_DATA_DIR"] = dataDir.toAbsolutePath().toString()
            pb.redirectError(ProcessBuilder.Redirect.appendTo(stderrLog))
            val p = pb.start()
            process = p
            job.assign(p)
            writer = BufferedWriter(OutputStreamWriter(p.outputStream, StandardCharsets.UTF_8))
            Thread({ readLoop(p) }, "kordwin-sidecar-stdout").apply { isDaemon = true }.start()
            val helloRes = callRaw("app.hello", buildJsonObject { }, 10_000)
            hello.value = JsonCodec.parseHello(helloRes)
            connection.value = SidecarConnection.CONNECTED
            lastNotice.value = null
            true
        } catch (e: Exception) {
            if (!stopping.get()) {
                connection.value = SidecarConnection.FAILED
                lastNotice.value = "无法连接 Kordwin 后端：${e.message ?: "未知错误"}。下一步：检查安装目录或点击重连。"
            }
            killCurrent()
            false
        }
    }

    private fun readLoop(p: Process) {
        try {
            val reader = BufferedReader(InputStreamReader(p.inputStream, StandardCharsets.UTF_8))
            while (true) {
                val line = reader.readLine() ?: break
                if (line.isBlank()) continue
                val frame = runCatching { JsonCodec.json.parseToJsonElement(line) as? JsonObject }.getOrNull() ?: continue
                val env = runCatching { JsonCodec.parseEnvelope(line) }.getOrNull() ?: continue
                val idVal = env.id
                if (idVal != null) {
                    val id = (idVal as? JsonPrimitive)?.longOrNull
                    if (id != null) {
                        pending.remove(id)?.complete(frame)
                    }
                } else if (env.method != null) {
                    dispatchNotification(env.method, env.params)
                }
            }
        } catch (_: Exception) {
        } finally {
            if (process === p) {
                process = null
                writer = null
            }
            failPending()
            if (!stopping.get()) scheduleRestart()
        }
    }

    private fun dispatchNotification(method: String, params: JsonObject?) {
        val obj = params ?: return
        when (method) {
            "playback.state" -> playback.value = JsonCodec.parsePlayback(obj)
            "auth.changed" -> obj.str("state")?.let { authState.value = it }
            "library.updated" -> library.value = JsonCodec.parseLibrary(obj)
        }
    }

    private fun scheduleRestart() {
        if (stopping.get()) return
        if (!restarting.compareAndSet(false, true)) return
        val attempt = restarts.incrementAndGet()
        if (attempt > MAX_RESTARTS) {
            connection.value = SidecarConnection.FAILED
            lastNotice.value = "后端已连续断开（自动重试 $MAX_RESTARTS 次失败）。下一步：在设置中点击重连。"
            restarting.set(false)
            return
        }
        connection.value = SidecarConnection.RESTARTING
        Thread({
            try {
                runCatching { process?.waitFor(300, TimeUnit.MILLISECONDS) }
                killCurrent()
                Thread.sleep(600)
                if (!stopping.get()) {
                    val ok = spawnAndHandshake(true)
                    if (!ok && !stopping.get()) {
                        connection.value = if (attempt >= MAX_RESTARTS) SidecarConnection.FAILED else SidecarConnection.DISCONNECTED
                    }
                }
            } finally {
                restarting.set(false)
            }
        }, "kordwin-sidecar-restart").apply { isDaemon = true }.start()
    }

    private fun failPending() {
        val keys = pending.keys.toList()
        for (k in keys) {
            pending.remove(k)?.completeExceptionally(SidecarException(-32099, "sidecar_disconnected"))
        }
    }

    private fun killCurrent() {
        val p = process
        process = null
        writer = null
        if (p != null) {
            runCatching { p.inputStream.close() }
            runCatching { p.outputStream.close() }
            runCatching { p.errorStream.close() }
            if (!p.waitFor(500, TimeUnit.MILLISECONDS)) {
                p.destroy()
                if (!p.waitFor(500, TimeUnit.MILLISECONDS)) p.destroyForcibly()
            }
        }
    }

    private fun sendLine(obj: JsonObject) {
        val w = writer ?: throw SidecarException(-32099, "sidecar_disconnected")
        synchronized(this) {
            w.write(obj.toString())
            w.write("\n")
            w.flush()
        }
    }

    private fun callRaw(method: String, params: JsonObject, timeoutMs: Long): JsonObject {
        val id = nextId.getAndIncrement()
        val deferred = CompletableDeferred<JsonObject>()
        pending[id] = deferred
        val frame = buildJsonObject {
            put("jsonrpc", "2.0")
            put("id", id)
            put("method", method)
            put("params", params)
        }
        try {
            sendLine(frame)
        } catch (e: Exception) {
            pending.remove(id)
            throw SidecarException(-32099, e.message ?: "sidecar_disconnected")
        }
        val resp = try {
            runBlocking { withTimeout(timeoutMs) { deferred.await() } }
        } catch (e: Exception) {
            pending.remove(id)
            throw SidecarException(-32000, "timeout:${method}")
        }
        val err = resp["error"] as? JsonObject
        if (err != null) {
            val code = err.int("code") ?: -32603
            val msg = err.str("message") ?: "rpc_error"
            throw SidecarException(code, msg)
        }
        return resp["result"] as? JsonObject ?: buildJsonObject { }
    }

    /** Blocking request; call from a worker/IO thread (or use callAsync in coroutines). */
    fun call(method: String, params: JsonObject = buildJsonObject { }, timeoutMs: Long = 20_000): JsonObject {
        if (connection.value != SidecarConnection.CONNECTED && method != "app.hello") {
            throw SidecarException(-32099, "sidecar_disconnected")
        }
        return callRaw(method, params, timeoutMs)
    }

    suspend fun callAsync(method: String, params: JsonObject = buildJsonObject { }, timeoutMs: Long = 20_000): JsonObject =
        withContext(Dispatchers.IO) { call(method, params, timeoutMs) }

    suspend fun login(timeoutMs: Long = 300_000): String = withContext(Dispatchers.IO) {
        val res = call("auth.login_open", buildJsonObject { }, timeoutMs)
        val st = res.str("state") ?: "anonymous"
        authState.value = st
        st
    }

    fun close() {
        if (!stopping.compareAndSet(false, true)) return
        runCatching {
            if (connection.value == SidecarConnection.CONNECTED) {
                val w = writer
                if (w != null) {
                    val frame = buildJsonObject {
                        put("jsonrpc", "2.0")
                        put("id", nextId.getAndIncrement())
                        put("method", "app.shutdown")
                        put("params", buildJsonObject { })
                    }
                    synchronized(this) {
                        w.write(frame.toString())
                        w.write("\n")
                        w.flush()
                    }
                }
            }
        }
        runCatching { writer?.close() }
        val p = process
        if (p != null) {
            if (!p.waitFor(2000, TimeUnit.MILLISECONDS)) {
                p.destroy()
                if (!p.waitFor(1000, TimeUnit.MILLISECONDS)) p.destroyForcibly()
            }
        }
        job.close()
        failPending()
        connection.value = SidecarConnection.DISCONNECTED
    }
}
