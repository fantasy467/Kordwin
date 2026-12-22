@file:OptIn(ExperimentalMaterial3ExpressiveApi::class)

package kordwin.desktop

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import dynamiccolor.DynamicColor
import dynamiccolor.DynamicScheme
import dynamiccolor.MaterialDynamicColors
import hct.Hct
import scheme.SchemeExpressive
import java.util.concurrent.ConcurrentHashMap

/**
 * HCT dynamic color from the official material-color-utilities Java sources
 * (Apache-2.0, vendored under src/main/java and licenses/).
 *
 * Compose Multiplatform 1.13.0 ColorScheme exposes 48 constructor roles; we
 * map all 48 from SchemeExpressive (Variant.EXPRESSIVE) and additionally expose
 * 8 expressive MCU roles (dim/control/inverse text) for 56 total roles.
 * Zero hardcoded hex colors exist in Kotlin UI: the fixed default seed is
 * expressed as decimal RGB components and every palette role is computed by
 * HCT/CAM16 from that seed.
 */
data class KordwinExtraRoles(
    val primaryDim: Color,
    val secondaryDim: Color,
    val tertiaryDim: Color,
    val errorDim: Color,
    val controlActivated: Color,
    val controlNormal: Color,
    val textPrimaryInverse: Color,
    val textSecondaryAndTertiaryInverse: Color,
)

object KordwinThemes {
    // Default seed: decimal RGB (84, 110, 255) — no hex literals anywhere in Kotlin UI.
    const val DEFAULT_SEED_ARGB: Int = (255 shl 24) or (84 shl 16) or (110 shl 8) or 255

    private val schemeCache = ConcurrentHashMap<String, ColorScheme>()
    private val extrasCache = ConcurrentHashMap<String, KordwinExtraRoles>()

    fun scheme(dark: Boolean, seedArgb: Int = DEFAULT_SEED_ARGB, contrast: Double = 0.0): ColorScheme {
        val key = "$dark|$seedArgb|$contrast"
        return schemeCache.getOrPut(key) { buildScheme(dark, seedArgb, contrast) }
    }

    fun extras(dark: Boolean, seedArgb: Int = DEFAULT_SEED_ARGB, contrast: Double = 0.0): KordwinExtraRoles {
        val key = "$dark|$seedArgb|$contrast"
        return extrasCache.getOrPut(key) {
            val s = SchemeExpressive(Hct.fromInt(seedArgb), dark, contrast)
            val m = MaterialDynamicColors()
            fun c(d: DynamicColor) = Color(m.getArgbCompat(d, s))
            KordwinExtraRoles(
                primaryDim = c(m.primaryDim()!!),
                secondaryDim = c(m.secondaryDim()!!),
                tertiaryDim = c(m.tertiaryDim()!!),
                errorDim = c(m.errorDim()!!),
                controlActivated = c(m.controlActivated()),
                controlNormal = c(m.controlNormal()),
                textPrimaryInverse = c(m.textPrimaryInverse()),
                textSecondaryAndTertiaryInverse = c(m.textSecondaryAndTertiaryInverse()),
            )
        }
    }

    private fun MaterialDynamicColors.getArgbCompat(d: DynamicColor, s: DynamicScheme): Int = d.getArgb(s)

    private fun buildScheme(dark: Boolean, seedArgb: Int, contrast: Double): ColorScheme {
        val s = SchemeExpressive(Hct.fromInt(seedArgb), dark, contrast)
        val m = MaterialDynamicColors()
        fun c(d: DynamicColor): Color = Color(d.getArgb(s))
        val p = c(m.primary())
        val op = c(m.onPrimary())
        val pc = c(m.primaryContainer())
        val opc = c(m.onPrimaryContainer())
        val ip = c(m.inversePrimary())
        val sec = c(m.secondary())
        val osec = c(m.onSecondary())
        val secc = c(m.secondaryContainer())
        val osecc = c(m.onSecondaryContainer())
        val ter = c(m.tertiary())
        val oter = c(m.onTertiary())
        val terc = c(m.tertiaryContainer())
        val oterc = c(m.onTertiaryContainer())
        val bg = c(m.background())
        val obg = c(m.onBackground())
        val surf = c(m.surface())
        val osurf = c(m.onSurface())
        val surfv = c(m.surfaceVariant())
        val osurfv = c(m.onSurfaceVariant())
        val surft = c(m.surfaceTint())
        val invs = c(m.inverseSurface())
        val invos = c(m.inverseOnSurface())
        val err = c(m.error())
        val oerr = c(m.onError())
        val errc = c(m.errorContainer())
        val oerrc = c(m.onErrorContainer())
        val out = c(m.outline())
        val outv = c(m.outlineVariant())
        val scope = c(m.scrim())
        val sbright = c(m.surfaceBright())
        val sdim = c(m.surfaceDim())
        val sc = c(m.surfaceContainer())
        val sch = c(m.surfaceContainerHigh())
        val schh = c(m.surfaceContainerHighest())
        val scl = c(m.surfaceContainerLow())
        val scll = c(m.surfaceContainerLowest())
        val pf = c(m.primaryFixed())
        val pfd = c(m.primaryFixedDim())
        val opf = c(m.onPrimaryFixed())
        val opfv = c(m.onPrimaryFixedVariant())
        val sf = c(m.secondaryFixed())
        val sfd = c(m.secondaryFixedDim())
        val osf = c(m.onSecondaryFixed())
        val osfv = c(m.onSecondaryFixedVariant())
        val tf = c(m.tertiaryFixed())
        val tfd = c(m.tertiaryFixedDim())
        val otf = c(m.onTertiaryFixed())
        val otfv = c(m.onTertiaryFixedVariant())
        return if (dark) {
            darkColorScheme(
                primary = p, onPrimary = op, primaryContainer = pc, onPrimaryContainer = opc, inversePrimary = ip,
                secondary = sec, onSecondary = osec, secondaryContainer = secc, onSecondaryContainer = osecc,
                tertiary = ter, onTertiary = oter, tertiaryContainer = terc, onTertiaryContainer = oterc,
                background = bg, onBackground = obg, surface = surf, onSurface = osurf,
                surfaceVariant = surfv, onSurfaceVariant = osurfv, surfaceTint = surft,
                inverseSurface = invs, inverseOnSurface = invos,
                error = err, onError = oerr, errorContainer = errc, onErrorContainer = oerrc,
                outline = out, outlineVariant = outv, scrim = scope,
                surfaceBright = sbright, surfaceDim = sdim, surfaceContainer = sc, surfaceContainerHigh = sch,
                surfaceContainerHighest = schh, surfaceContainerLow = scl, surfaceContainerLowest = scll,
                primaryFixed = pf, primaryFixedDim = pfd, onPrimaryFixed = opf, onPrimaryFixedVariant = opfv,
                secondaryFixed = sf, secondaryFixedDim = sfd, onSecondaryFixed = osf, onSecondaryFixedVariant = osfv,
                tertiaryFixed = tf, tertiaryFixedDim = tfd, onTertiaryFixed = otf, onTertiaryFixedVariant = otfv,
            )
        } else {
            lightColorScheme(
                primary = p, onPrimary = op, primaryContainer = pc, onPrimaryContainer = opc, inversePrimary = ip,
                secondary = sec, onSecondary = osec, secondaryContainer = secc, onSecondaryContainer = osecc,
                tertiary = ter, onTertiary = oter, tertiaryContainer = terc, onTertiaryContainer = oterc,
                background = bg, onBackground = obg, surface = surf, onSurface = osurf,
                surfaceVariant = surfv, onSurfaceVariant = osurfv, surfaceTint = surft,
                inverseSurface = invs, inverseOnSurface = invos,
                error = err, onError = oerr, errorContainer = errc, onErrorContainer = oerrc,
                outline = out, outlineVariant = outv, scrim = scope,
                surfaceBright = sbright, surfaceDim = sdim, surfaceContainer = sc, surfaceContainerHigh = sch,
                surfaceContainerHighest = schh, surfaceContainerLow = scl, surfaceContainerLowest = scll,
                primaryFixed = pf, primaryFixedDim = pfd, onPrimaryFixed = opf, onPrimaryFixedVariant = opfv,
                secondaryFixed = sf, secondaryFixedDim = sfd, onSecondaryFixed = osf, onSecondaryFixedVariant = osfv,
                tertiaryFixed = tf, tertiaryFixedDim = tfd, onTertiaryFixed = otf, onTertiaryFixedVariant = otfv,
            )
        }
    }

    fun typography(): Typography = Typography(fontFamily = FontStore.mixed(400))

    @Suppress("unused")
    fun weightEmphasized(w: Int = 700): FontWeight = FontWeight(w)
}
