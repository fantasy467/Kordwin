package kordwin.desktop

/** Pixel geometry shared by AWT screen bounds and persisted preferences. */
data class WindowGeometry(val x: Int, val y: Int, val width: Int, val height: Int)

data class ScreenBounds(val x: Int, val y: Int, val width: Int, val height: Int)

data class SavedWindowState(val geometry: WindowGeometry, val maximized: Boolean)

const val MIN_WINDOW_WIDTH = 960
const val MIN_WINDOW_HEIGHT = 640
const val DEFAULT_WINDOW_WIDTH = 1280
const val DEFAULT_WINDOW_HEIGHT = 800

private fun intersectionArea(a: WindowGeometry, b: ScreenBounds): Long {
    val left = maxOf(a.x, b.x)
    val top = maxOf(a.y, b.y)
    val right = minOf(a.x.toLong() + a.width, b.x.toLong() + b.width)
    val bottom = minOf(a.y.toLong() + a.height, b.y.toLong() + b.height)
    if (right <= left || bottom <= top) return 0L
    return (right - left) * (bottom - top)
}

private fun distanceToScreenSquared(a: WindowGeometry, b: ScreenBounds): Long {
    val cx = a.x.toLong() * 2 + a.width
    val cy = a.y.toLong() * 2 + a.height
    val sx = b.x.toLong() * 2
    val sy = b.y.toLong() * 2
    val swx = b.x.toLong() * 2 + b.width * 2
    val swy = b.y.toLong() * 2 + b.height * 2
    val dx = when {
        cx < sx -> sx - cx
        cx > swx -> cx - swx
        else -> 0L
    }
    val dy = when {
        cy < sy -> sy - cy
        cy > swy -> cy - swy
        else -> 0L
    }
    return dx * dx + dy * dy
}

private fun chooseScreen(geometry: WindowGeometry, screens: List<ScreenBounds>): ScreenBounds {
    if (screens.size == 1) return screens.first()
    var best = screens.first()
    var bestIntersection = intersectionArea(geometry, best)
    if (bestIntersection > 0L) {
        for (i in 1 until screens.size) {
            val area = intersectionArea(geometry, screens[i])
            if (area > bestIntersection) {
                best = screens[i]
                bestIntersection = area
            }
        }
        return best
    }
    var bestDistance = distanceToScreenSquared(geometry, best)
    for (i in 1 until screens.size) {
        val dist = distanceToScreenSquared(geometry, screens[i])
        if (dist < bestDistance) {
            best = screens[i]
            bestDistance = dist
        }
    }
    return best
}

/**
 * Restores a saved window rectangle into the current desktop layout:
 * - null/invalid memory -> default 1280x800 centered on the first screen;
 * - too small -> at least MIN_WINDOW_WIDTH x MIN_WINDOW_HEIGHT;
 * - spanning/off-screen (monitor removed or resolution changed) -> pick the
 *   screen with the largest overlap (or nearest one), clamp size/position inside it.
 */
fun clampWindowGeometry(
    saved: WindowGeometry?,
    screens: List<ScreenBounds>,
    minWidth: Int = MIN_WINDOW_WIDTH,
    minHeight: Int = MIN_WINDOW_HEIGHT,
    defaultWidth: Int = DEFAULT_WINDOW_WIDTH,
    defaultHeight: Int = DEFAULT_WINDOW_HEIGHT,
): WindowGeometry {
    val valid = screens.filter { it.width > 0 && it.height > 0 }
    if (valid.isEmpty()) {
        val width = (saved?.width ?: defaultWidth).coerceAtLeast(minWidth)
        val height = (saved?.height ?: defaultHeight).coerceAtLeast(minHeight)
        val x = saved?.x ?: ((defaultWidth - width) / 2)
        val y = saved?.y ?: ((defaultHeight - height) / 2)
        return WindowGeometry(x, y, width, height)
    }
    val requested = saved?.let {
        WindowGeometry(it.x, it.y, it.width.coerceAtLeast(1), it.height.coerceAtLeast(1))
    }
    val target = if (requested == null) valid.first() else chooseScreen(requested, valid)
    val minW = minWidth.coerceAtLeast(1)
    val minH = minHeight.coerceAtLeast(1)
    val width = (requested?.width ?: defaultWidth).coerceAtLeast(minW).coerceAtMost(maxOf(minW, target.width))
    val height = (requested?.height ?: defaultHeight).coerceAtLeast(minH).coerceAtMost(maxOf(minH, target.height))
    val maxX = target.x + maxOf(0, target.width - width)
    val maxY = target.y + maxOf(0, target.height - height)
    val x = if (width >= target.width) target.x
    else (requested?.x ?: (target.x + (target.width - width) / 2)).coerceIn(target.x, maxX)
    val y = if (height >= target.height) target.y
    else (requested?.y ?: (target.y + (target.height - height) / 2)).coerceIn(target.y, maxY)
    return WindowGeometry(x, y, width, height)
}