@file:OptIn(
    ExperimentalTextApi::class,
    InternalComposeUiApi::class,
)

package kordwin.desktop

import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.InternalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.platform.LoadedFont
import androidx.compose.ui.text.platform.SystemFont
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.concurrent.ConcurrentHashMap

/**
 * Official variable fonts bundled with the desktop app:
 *  - Material Symbols Outlined variable (Apache-2.0)
 *  - Roboto Flex variable (OFL 1.1)
 * Chinese text falls back to system fonts (Microsoft YaHei UI on Windows;
 * Noto Sans CJK/Noto Sans on Linux — not bundled, documented in README).
 */
object FontStore {
    val symbolsBytes: ByteArray by lazy { load("fonts/MaterialSymbolsOutlined.ttf") }
    val robotoBytes: ByteArray by lazy { load("fonts/RobotoFlex.ttf") }
    private val symbolsCache = ConcurrentHashMap<String, FontFamily>()
    private val robotoCache = ConcurrentHashMap<String, FontFamily>()
    private val mixedCache = ConcurrentHashMap<String, FontFamily>()

    private fun load(path: String): ByteArray =
        FontStore::class.java.classLoader.getResourceAsStream(path)?.use { it.readBytes() }
            ?: error("Missing bundled font: $path")

    /** Material Symbols variable axes: FILL 0..1, wght 100..700, opsz 20..48. */
    fun symbols(fill: Float = 0f, wght: Int = 400, opsz: Float = 24f): FontFamily {
        val key = "$fill|$wght|$opsz"
        return symbolsCache.getOrPut(key) {
            val settings = FontVariation.Settings(
                FontVariation.Setting("FILL", fill),
                FontVariation.weight(wght),
                FontVariation.Setting("opsz", opsz),
            )
            val identity = "MaterialSymbolsOutlined|FILL=$fill|wght=$wght|opsz=$opsz"
            FontFamily(
                LoadedFont(
                    identity = identity,
                    getData = { symbolsBytes },
                    weight = FontWeight(wght),
                    style = FontStyle.Normal,
                    variationSettings = settings,
                )
            )
        }
    }

    /** Roboto Flex variable wght + optional GRAD; identity carries axes for cache isolation. */
    fun roboto(wght: Int = 400, grade: Int = 0): FontFamily {
        val key = "$wght|$grade"
        return robotoCache.getOrPut(key) {
            val settings = FontVariation.Settings(
                FontVariation.weight(wght),
                FontVariation.Setting("GRAD", grade.toFloat()),
            )
            val identity = "RobotoFlex|wght=$wght|GRAD=$grade"
            FontFamily(
                LoadedFont(
                    identity = identity,
                    getData = { robotoBytes },
                    weight = FontWeight(wght),
                    style = FontStyle.Normal,
                    variationSettings = settings,
                )
            )
        }
    }

    /** Roboto Flex first, system CJK fonts as fallbacks (Windows YaHei UI, Linux Noto). */
    fun mixed(wght: Int = 400): FontFamily {
        val key = "mixed|$wght"
        return mixedCache.getOrPut(key) {
            val roboto = LoadedFont(
                identity = "RobotoFlexCJK|wght=$wght",
                getData = { robotoBytes },
                weight = FontWeight(wght),
                style = FontStyle.Normal,
                variationSettings = FontVariation.Settings(FontVariation.weight(wght)),
            )
            val cjk = listOf(
                SystemFont("Microsoft YaHei UI", FontWeight(wght)),
                SystemFont("Microsoft YaHei", FontWeight(wght)),
                SystemFont("Noto Sans CJK SC", FontWeight(wght)),
                SystemFont("Noto Sans SC", FontWeight(wght)),
            )
            FontFamily(listOf(roboto) + cjk)
        }
    }
}

@Composable
fun SymbolIcon(
    name: String,
    modifier: Modifier = Modifier,
    selected: Boolean = false,
    size: Dp = 24.dp,
    tint: Color = LocalContentColor.current,
    contentDescription: String? = null,
) {
    val family = remember(selected) { FontStore.symbols(fill = if (selected) 1f else 0f) }
    val glyph = remember(name) {
        ICON_CODEPOINTS[name]?.let { String(Character.toChars(it)) } ?: name
    }
    val a11y = Modifier.clearAndSetSemantics {
        if (!contentDescription.isNullOrBlank()) this.contentDescription = contentDescription
    }
    Box(modifier = modifier.then(a11y).size(size), contentAlignment = Alignment.Center) {
        Text(
            text = glyph,
            fontFamily = family,
            fontSize = (size.value * 0.9f).sp,
            lineHeight = size.value.sp,
            color = tint,
            textAlign = TextAlign.Center,
            maxLines = 1,
        )
    }
}
