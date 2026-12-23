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
import java.io.RandomAccessFile
import java.nio.file.Files
import java.nio.file.Path
import java.text.SimpleDateFormat
import java.util.Date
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
        candidates.add(Path.of(it).resolve(name))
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

fun sanitizeLogLine(line: String): String {
    val lower = line.lowercase()
    val sensitive = listOf("cookie", "sapisid", "password", "passwd", "authorization", "secret", "token=", "apikey")
    if (sensitive.any { lower.contains(it) }) return "<redacted: sensitive line>"
    return line
        .replace(Regex("""[a-zA-Z][a-zA-Z0-9+.-]*://\S+"""), "<redacted-url>")
        .replace(Regex("""(?i)(proxy(?:_addr|_url|_host|_port)?|socks5_host|socks5_port)\s*[=:]\s*\S+"""), "<redacted-proxy>")
        .replace(Regex("""(?i)(Cookie|SAPISID|SID|HSID|SSID|APISID)\s*[=:]\s*[^;\s,]+"""), "<redacted-credential>")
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
    val failureDetail = MutableStateFlow<String?>(null)
    val lastExitCode = MutableStateFlow<Int?>(null)
    val stderrTail = MutableStateFlow<String?>(null)
    val exePath = MutableStateFlow<String?>(null)
    val cmpLogPath: Path get() = dataDir.resolve("logs").resolve("cmp-ui.log")
    val stderrLogPath: Path get() = dataDir.resolve("logs").resolve("sidecar-stderr.log")
    val logsDir: Path get() = dataDir.resolve("logs")
    private val logLock = Any()
    @Volatile private var stderrStartOffset = 0L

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
        uiLog("INFO", "manual reconnect requested")
        restarts.set(0)
        failureDetail.value = null
        lastExitCode.value = null
        stderrTail.value = null
        killCurrent()
        startAsync()
    }

    private fun uiLog(level: String, message: String) {
        synchronized(logLock) {
            runCatching {
                Files.createDirectories(logsDir)
                val ts = SimpleDateFormat("yyyy-MM-dd HH:mm:ss.SSS").format(Date())
                val safe = sanitizeLogLine(message.replace('\n', ' ').replace('\r', ' '))
                appendLogLine(cmpLogPath, "$ts [$level] $safe")
            }
        }
    }

    private fun readStderrTail(maxLines: Int = 16, maxChars: Int = 1800): String {
        val f = stderrLogPath.toFile()
        if (!f.isFile) return ""
        return runCatching {
            RandomAccessFile(f, "r").use { raf ->
                val start = stderrStartOffset.coerceAtMost(raf.length())
                raf.seek(start)
                val len = (raf.length() - start).coerceAtMost(64L * 1024L).toInt()
                val bytes = ByteArray(len)
                raf.readFully(bytes)
                val lines = String(bytes, StandardCharsets.UTF_8).split('\n')
                    .map { it.trimEnd('\r') }
                    .filter { it.isNotBlank() }
                    .map { sanitizeLogLine(it) }
                    .takeLast(maxLines)
                val joined = lines.joinToString(" | ")
                if (joined.length > maxChars) joined.takeLast(maxChars) else joined
            }
        }.getOrDefault("")
    }

    private fun spawnAndHandshake(isRestart: Boolean): Boolean {
        val exe = locateSidecar(sidecarOverride)
        if (exe == null) {
            connection.value = SidecarConnection.NO_SIDECAR
            failureDetail.value = "未找到 kordwin-sidecar 可执行文件 · 应用目录与当前工作目录均未发现 ${sidecarFileName()}"
            lastNotice.value = "未找到 kordwin-sidecar 可执行文件。下一步：重新安装完整包或检查应用目录。"
            uiLog("ERROR", "sidecar executable missing data_dir=${dataDir.toAbsolutePath()}")
            return false
        }
        exePath.value = exe.toAbsolutePath().toString()
        return try {
            Files.createDirectories(logsDir)
            rotateLogIfNeeded(stderrLogPath)
            stderrLog = stderrLogPath.toFile()
            stderrStartOffset = if (stderrLog!!.isFile) stderrLog!!.length() else 0L
            val pb = ProcessBuilder(exe.toAbsolutePath().toString(), "--data-dir", dataDir.toAbsolutePath().toString())
            pb.environment()["KORDWIN_DATA_DIR"] = dataDir.toAbsolutePath().toString()
            uiLog("INFO", "spawning sidecar exe=${exe.toAbsolutePath()} data_dir=${dataDir.toAbsolutePath()} stderr_log=$stderrLogPath restart=$isRestart")
            val p = pb.start()
            process = p
            job.assign(p)
            uiLog("INFO", "spawned pid=${p.pid()} job_object=${job.active}")
            writer = BufferedWriter(OutputStreamWriter(p.outputStream, StandardCharsets.UTF_8))
            Thread({ pumpStderr(p) }, "kordwin-sidecar-stderr").apply { isDaemon = true }.start()
            Thread({ readLoop(p) }, "kordwin-sidecar-stdout").apply { isDaemon = true }.start()
            val helloRes = callRaw("app.hello", buildJsonObject { }, 10_000)
            val info = JsonCodec.parseHello(helloRes)
            hello.value = info
            connection.value = SidecarConnection.CONNECTED
            lastNotice.value = null
            failureDetail.value = null
            lastExitCode.value = null
            stderrTail.value = null
            uiLog("INFO", "hello ok pid=${p.pid()} stage=${info.stage} protocol=${info.protocolVersion} build=${info.buildId}")
            true
        } catch (e: Exception) {
            if (!stopping.get()) {
                val p = process
                val code = runCatching {
                    when {
                        p == null -> lastExitCode.value
                        !p.isAlive -> p.exitValue()
                        else -> null
                    }
                }.getOrNull() ?: lastExitCode.value
                lastExitCode.value = code
                val tail = readStderrTail()
                stderrTail.value = tail
                val rawReason = sanitizeLogLine(e.message ?: "").trim()
                val lowerReason = rawReason.lowercase()
                val reason = when {
                    rawReason.contains("timeout:app.hello") -> "app.hello 握手超时（10 秒）"
                    code != null -> "sidecar 进程提前退出（退出码 $code）"
                    rawReason.contains("sidecar_disconnected") -> "sidecar 进程已退出"
                    lowerReason.contains("connection refused") || lowerReason.contains("failed to connect") -> "无法连接到本地服务"
                    lowerReason.contains("unknownhost") || lowerReason.contains("name or service not known") -> "无法解析服务器地址，请检查网络或代理"
                    rawReason.isBlank() -> "未知错误"
                    else -> rawReason.take(160)
                }
                val detail = buildString {
                    append("启动失败：$reason · 退出码=${code ?: "—"} · 日志=$cmpLogPath")
                    if (!exePath.value.isNullOrBlank()) append(" · 程序=${exePath.value}")
                    if (tail.isNotBlank()) append(" · stderr 尾部：$tail")
                }
                failureDetail.value = detail
                connection.value = SidecarConnection.FAILED
                lastNotice.value = "无法连接 Kordwin 后端：$reason。下一步：查看设置→后端与连接中的详情/日志，或点击重连。"
                uiLog("ERROR", "spawn/hello failed reason=$reason exit_code=${code ?: -1} log=$cmpLogPath")
            }
            killCurrent()
            false
        }
    }

    private fun pumpStderr(p: Process) {
        try {
            BufferedReader(InputStreamReader(p.errorStream, StandardCharsets.UTF_8)).use { reader ->
                while (true) {
                    val line = reader.readLine() ?: break
                    if (line.isBlank()) continue
                    appendLogLine(stderrLogPath, line) { stderrStartOffset = 0L }
                }
            }
        } catch (_: Exception) {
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
            val code = if (process === p) {
                process = null
                writer = null
                runCatching { if (!p.isAlive) p.exitValue() else null }.getOrNull()
            } else {
                null
            }
            if (!stopping.get() && code != null) {
                lastExitCode.value = code
                val tail = readStderrTail()
                stderrTail.value = tail
                if (failureDetail.value == null) {
                    failureDetail.value = "后端已退出（退出码 $code） · 日志=$cmpLogPath" +
                        if (tail.isNotBlank()) " · stderr 尾部：$tail" else ""
                }
                uiLog("ERROR", "sidecar exited exit_code=$code stderr_tail_len=${tail.length} log=$cmpLogPath")
            }
            failPending()
            if (!stopping.get()) {
                scheduleRestart()
            }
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
            if (failureDetail.value == null) {
                failureDetail.value = "后端自动重连 $MAX_RESTARTS 次失败 · 日志=$cmpLogPath"
            }
            uiLog("ERROR", "restart budget exhausted attempts=$MAX_RESTARTS log=$cmpLogPath")
            restarting.set(false)
            return
        }
        connection.value = SidecarConnection.RESTARTING
        Thread({
            var retryAgain = false
            try {
                runCatching { process?.waitFor(300, TimeUnit.MILLISECONDS) }
                Thread.sleep(400L * attempt)
                killCurrent()
                if (!stopping.get()) {
                    val ok = spawnAndHandshake(true)
                    if (!ok && !stopping.get()) {
                        retryAgain = attempt < MAX_RESTARTS
                        if (!retryAgain) {
                            connection.value = SidecarConnection.FAILED
                            lastNotice.value = "后端启动失败（已自动重试 $MAX_RESTARTS 次）。下一步：查看设置中的退出码/stderr 摘要，或点击重连。"
                        }
                    }
                }
            } finally {
                restarting.set(false)
            }
            if (retryAgain && !stopping.get()) scheduleRestart()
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
        uiLog("INFO", "closing cmp ui / stopping sidecar")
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
