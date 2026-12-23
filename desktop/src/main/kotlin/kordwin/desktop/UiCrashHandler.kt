package kordwin.desktop

import java.awt.EventQueue
import java.awt.Toolkit
import java.awt.datatransfer.StringSelection
import java.nio.file.Path
import java.text.SimpleDateFormat
import java.util.Date
import java.util.concurrent.atomic.AtomicBoolean
import javax.swing.JOptionPane
import kotlin.system.exitProcess

fun formatCrashLogLine(threadName: String, throwable: Throwable): String {
    val ts = runCatching { SimpleDateFormat("yyyy-MM-dd HH:mm:ss.SSS").format(Date()) }.getOrDefault("—")
    val type = throwable::class.java.simpleName.ifBlank { "Throwable" }
    val message = sanitizeLogLine(throwable.message ?: "").take(240)
    val frames = throwable.stackTrace.take(6)
        .joinToString(" | ") { sanitizeLogLine(it.toString()) }
        .take(720)
    val thread = sanitizeLogLine(threadName).take(80)
    return "$ts [UNCAUGHT] thread=$thread type=$type msg=$message frames=$frames"
}

/**
 * Installs a process-wide uncaught exception handler for AWT/Compose threads:
 * writes a redacted line into cmp-ui.log and shows a readable error dialog with
 * the log path, copy-path / retry / exit actions.
 */
object UiCrashHandler {
    @Volatile private var logPath: Path? = null
    private val dialogShowing = AtomicBoolean(false)

    fun install(cmpLogPath: Path) {
        logPath = cmpLogPath
        Thread.setDefaultUncaughtExceptionHandler { thread, error -> handle(thread, error) }
    }

    fun handle(thread: Thread, error: Throwable) {
        val path = logPath
        runCatching {
            path?.let { appendLogLine(it, formatCrashLogLine(thread.name, error)) }
        }
        if (!dialogShowing.compareAndSet(false, true)) return
        val show = Runnable { showDialog(error, path) }
        if (EventQueue.isDispatchThread()) {
            runCatching { show.run() }
        } else {
            runCatching { EventQueue.invokeLater(show) }
        }
    }

    private fun showDialog(error: Throwable, path: Path?) {
        try {
            val type = error::class.java.simpleName.ifBlank { "Throwable" }
            val summary = sanitizeLogLine(error.message ?: "").take(200)
            val pathText = path?.toAbsolutePath()?.toString() ?: "不可用"
            val base = buildString {
                append("Kordwin 遇到未预期错误，应用没有静默退出。\n\n")
                append("错误：$type")
                if (summary.isNotBlank()) append("：$summary")
                append("\n日志（已脱敏）：$pathText\n\n")
                append("可以复制日志路径反馈问题，或重试继续使用；退出将关闭应用。")
            }
            val options = arrayOf("复制日志路径", "重试", "退出")
            while (true) {
                val choice = JOptionPane.showOptionDialog(
                    null,
                    base,
                    "Kordwin 发生错误",
                    JOptionPane.YES_NO_CANCEL_OPTION,
                    JOptionPane.ERROR_MESSAGE,
                    null,
                    options,
                    options[0],
                )
                when (choice) {
                    0 -> {
                        val copied = runCatching {
                            Toolkit.getDefaultToolkit().systemClipboard.setContents(
                                StringSelection(pathText),
                                null,
                            )
                        }.isSuccess
                        JOptionPane.showMessageDialog(
                            null,
                            if (copied) "已复制日志路径：$pathText" else "复制失败，请手动记录：$pathText",
                            "Kordwin",
                            JOptionPane.INFORMATION_MESSAGE,
                        )
                    }
                    1 -> {
                        dialogShowing.set(false)
                        return
                    }
                    2 -> {
                        exitProcess(1)
                    }
                    else -> {
                        dialogShowing.set(false)
                        return
                    }
                }
            }
        } catch (_: Throwable) {
            dialogShowing.set(false)
        }
    }
}