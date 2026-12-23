package kordwin.desktop

import java.awt.Component
import java.awt.Frame
import java.awt.KeyboardFocusManager
import java.io.File
import javax.swing.JFileChooser
import javax.swing.SwingUtilities
import javax.swing.UIManager

object FileDialogs {
    /**
     * Native-feeling folder picker from the official JDK Swing component on the
     * event dispatch thread. Returns an absolute directory path, or null if the
     * user cancelled.
     */
    fun chooseDirectory(title: String, initialDir: String?, owner: Component? = null): String? {
        var result: String? = null
        val run = Runnable {
            runCatching { UIManager.setLookAndFeel(UIManager.getSystemLookAndFeelClassName()) }
            val chooser = JFileChooser().apply {
                dialogTitle = title
                fileSelectionMode = JFileChooser.DIRECTORIES_ONLY
                isAcceptAllFileFilterUsed = false
                val start = initialDir?.let(::File)?.takeIf { it.isDirectory }
                if (start != null) currentDirectory = start
            }
            val realOwner: Component? = owner
                ?: KeyboardFocusManager.getCurrentKeyboardFocusManager().activeWindow
                ?: Frame.getFrames().firstOrNull { it.isVisible }
            val choice = chooser.showDialog(realOwner, "选择文件夹")
            if (choice == JFileChooser.APPROVE_OPTION) {
                result = chooser.selectedFile?.absolutePath
            }
        }
        if (SwingUtilities.isEventDispatchThread()) {
            run.run()
        } else {
            SwingUtilities.invokeAndWait(run)
        }
        return result
    }
}
