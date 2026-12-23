@file:OptIn(ExperimentalFoundationApi::class, ExperimentalMaterial3ExpressiveApi::class)

package kordwin.desktop

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.toComposeImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import java.nio.file.Files
import java.nio.file.Path
import java.util.concurrent.ConcurrentHashMap
import kotlin.coroutines.coroutineContext
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.jetbrains.skia.Image as SkiaImage

const val COVER_FAILURE_COOLDOWN_MS = 10_000L
const val COVER_MEMORY_CACHE_MAX = 96

fun coverRetryAllowed(
    lastFailureMs: Long?,
    nowMs: Long,
    cooldownMs: Long = COVER_FAILURE_COOLDOWN_MS,
): Boolean = lastFailureMs == null || nowMs - lastFailureMs >= cooldownMs

private class CoverMemoryCache(private val maxEntries: Int) {
    private val entries = object : LinkedHashMap<String, ImageBitmap>(64, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, ImageBitmap>?): Boolean =
            size > maxEntries
    }

    @Synchronized fun get(key: String): ImageBitmap? = entries[key]

    @Synchronized fun put(key: String, bitmap: ImageBitmap) {
        entries[key] = bitmap
    }
}

class CoverLoader(private val client: SidecarClient) {
    private val cache = CoverMemoryCache(COVER_MEMORY_CACHE_MAX)
    private val inFlight = ConcurrentHashMap<String, CompletableDeferred<ImageBitmap?>>()
    private val pathCache = ConcurrentHashMap<String, String>()
    private val failedAt = ConcurrentHashMap<String, Long>()

    suspend fun load(url: String?, size: String = "w226"): ImageBitmap? {
        if (url.isNullOrBlank()) return null
        val key = "$size|$url"
        cache.get(key)?.let { return it }
        val now = System.currentTimeMillis()
        if (!coverRetryAllowed(failedAt[key], now)) return null

        val existing = inFlight[key]
        if (existing != null) return awaitShared(existing)

        val gate = CompletableDeferred<ImageBitmap?>()
        val previous = inFlight.putIfAbsent(key, gate)
        if (previous != null) return awaitShared(previous)
        return try {
            val bitmap = withContext(Dispatchers.IO) { fetch(url, size, key) }
            if (bitmap != null) {
                cache.put(key, bitmap)
                failedAt.remove(key)
            } else {
                failedAt[key] = System.currentTimeMillis()
            }
            gate.complete(bitmap)
            bitmap
        } catch (e: CancellationException) {
            gate.complete(null)
            throw e
        } catch (_: Exception) {
            failedAt[key] = System.currentTimeMillis()
            gate.complete(null)
            null
        } finally {
            inFlight.remove(key, gate)
        }
    }

    private suspend fun awaitShared(gate: CompletableDeferred<ImageBitmap?>): ImageBitmap? =
        try {
            gate.await()
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            null
        }

    private suspend fun fetch(url: String, size: String, key: String): ImageBitmap? {
        coroutineContext.ensureActive()
        val path = resolveCoverPath(url, size, key) ?: return null
        coroutineContext.ensureActive()
        if (!Files.isRegularFile(path)) return null
        val bytes = Files.readAllBytes(path)
        coroutineContext.ensureActive()
        return runCatching { SkiaImage.makeFromEncoded(bytes).toComposeImageBitmap() }
            .getOrElse {
                pathCache.remove(key)
                null
            }
    }

    private suspend fun resolveCoverPath(url: String, size: String, key: String): Path? {
        val cached = pathCache[key]?.let { runCatching { Path.of(it) }.getOrNull() }
        if (cached != null && Files.isRegularFile(cached) && coverPathWithinDataDir(client.dataDir, cached)) {
            return cached
        } else if (cached != null) {
            pathCache.remove(key)
        }
        val res = client.callAsync(
            "media.cover",
            buildJsonObject {
                put("url", url)
                put("size", size)
            },
            30_000,
        )
        val pathStr = res.str("path") ?: return null
        val resolved = runCatching { Path.of(pathStr).toRealPath() }.getOrNull() ?: return null
        if (!coverPathWithinDataDir(client.dataDir, resolved)) return null
        if (!Files.isRegularFile(resolved)) return null
        pathCache[key] = resolved.toString()
        return resolved
    }
}

fun coverPathWithinDataDir(dataDir: Path, candidate: Path): Boolean = runCatching {
    candidate.toRealPath().startsWith(dataDir.toRealPath())
}.getOrDefault(false)

private sealed interface CoverLoadState {
    data object Loading : CoverLoadState
    data class Ready(val bitmap: ImageBitmap) : CoverLoadState
    data object Unavailable : CoverLoadState
}

@Composable
fun CoverArt(
    loader: CoverLoader?,
    url: String?,
    size: String = "w226",
    modifier: Modifier = Modifier,
    corner: Dp = 12.dp,
) {
    val shape = RoundedCornerShape(corner)
    val state by produceState<CoverLoadState>(initialValue = CoverLoadState.Loading, key1 = url, key2 = size, key3 = loader) {
        value = if (loader == null || url.isNullOrBlank()) {
            CoverLoadState.Unavailable
        } else {
            value = CoverLoadState.Loading
            val bmp = try {
                loader.load(url, size)
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                null
            }
            if (bmp != null) CoverLoadState.Ready(bmp) else CoverLoadState.Unavailable
        }
    }
    Box(
        modifier = modifier.clip(shape)
            .semantics {
                contentDescription = when (state) {
                    is CoverLoadState.Ready -> "专辑封面"
                    CoverLoadState.Loading -> "专辑封面加载中"
                    CoverLoadState.Unavailable -> "无封面"
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        when (val current = state) {
            is CoverLoadState.Ready -> Image(
                bitmap = current.bitmap,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
            )
            CoverLoadState.Loading -> Surface(
                modifier = Modifier.fillMaxSize(),
                shape = shape,
                color = MaterialTheme.colorScheme.surfaceContainerHighest,
                contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
            ) {
                Box(contentAlignment = Alignment.Center) {
                    LoadingIndicator(modifier = Modifier.size(22.dp))
                }
            }
            CoverLoadState.Unavailable -> Surface(
                modifier = Modifier.fillMaxSize(),
                shape = shape,
                color = MaterialTheme.colorScheme.surfaceContainerHighest,
                contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
            ) {
                Box(contentAlignment = Alignment.Center) {
                    SymbolIcon("music_note", size = 24.dp, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
}