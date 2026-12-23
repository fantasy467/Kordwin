package kordwin.desktop

import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.StandardCopyOption
import java.nio.file.StandardOpenOption

const val LOG_MAX_BYTES: Long = 2L * 1024L * 1024L
const val LOG_BACKUP_COUNT: Int = 1

private val logWriteLock = Any()

fun backupLogPath(path: Path, index: Int): Path =
    path.resolveSibling(path.fileName.toString() + ".$index")

/**
 * Archives [path] to `.1` (and shifts older backups) when it exceeds [maxBytes].
 * Paths stay unchanged; failures are swallowed so logging never crashes the app.
 */
fun rotateLogIfNeeded(
    path: Path,
    maxBytes: Long = LOG_MAX_BYTES,
    backups: Int = LOG_BACKUP_COUNT,
): Boolean = runCatching {
    if (backups <= 0 || !Files.isRegularFile(path) || Files.size(path) <= maxBytes) return false
    val parent = path.toAbsolutePath().parent
    if (parent != null) Files.createDirectories(parent)
    for (i in backups downTo 2) {
        val src = backupLogPath(path, i - 1)
        val dst = backupLogPath(path, i)
        if (Files.exists(src)) Files.move(src, dst, StandardCopyOption.REPLACE_EXISTING)
    }
    Files.move(path, backupLogPath(path, 1), StandardCopyOption.REPLACE_EXISTING)
    true
}.getOrDefault(false)

fun appendLogLine(
    path: Path,
    rawLine: String,
    maxBytes: Long = LOG_MAX_BYTES,
    backups: Int = LOG_BACKUP_COUNT,
    onRotated: (() -> Unit)? = null,
): Boolean = synchronized(logWriteLock) {
    runCatching {
        val parent = path.toAbsolutePath().parent
        if (parent != null) Files.createDirectories(parent)
        val safe = sanitizeLogLine(rawLine.replace('\n', ' ').replace('\r', ' '))
        val existingSize = if (Files.isRegularFile(path)) Files.size(path) else 0L
        val projectedSize = existingSize + safe.toByteArray(StandardCharsets.UTF_8).size + 1L
        val rotated = if (projectedSize > maxBytes && existingSize > 0L) {
            rotateLogIfNeeded(path, 0L, backups)
        } else {
            false
        }
        if (rotated) runCatching { onRotated?.invoke() }
        Files.writeString(
            path,
            safe + "\n",
            StandardCharsets.UTF_8,
            StandardOpenOption.CREATE,
            StandardOpenOption.WRITE,
            StandardOpenOption.APPEND,
        )
        true
    }.getOrDefault(false)
}