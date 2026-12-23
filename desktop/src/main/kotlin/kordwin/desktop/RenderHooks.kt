package kordwin.desktop

import androidx.compose.runtime.Composable

/**
 * P8-R3: offscreen render entry point. Production builds never install a preview
 * implementation; the render source set registers [preview] only for dev/CI
 * render tasks, so demo fixtures and render-only composables stay out of the
 * shipped app jar.
 */
object RenderHooks {
    @Volatile
    var preview: (@Composable (page: String, dark: Boolean) -> Unit)? = null
}